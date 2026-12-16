#Requires -Version 7.4
# 只对导航判别做受控对照。真实窗口、模型及终态由 desktop-continuity.ps1 另验。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/workbench-controls.ps1"

function New-NavElement($State, [string]$Name, [string]$Class, $Type) {
    $element = [pscustomobject]@{ State=$State; Current=@{
        Name=$Name; ClassName=$Class; ControlType=$Type; IsEnabled=$true; IsOffscreen=$false
    }}
    $element | Add-Member ScriptMethod GetCurrentPattern {
        param($Pattern)
        if ($Pattern -ne [Windows.Automation.InvokePattern]::Pattern) { throw 'Unexpected pattern' }
        if ($this.State.Mode -eq 'replace' -and $this.State.Rows -eq 1) {
            throw [Windows.Automation.ElementNotAvailableException]::new()
        }
        $this
    }
    $element | Add-Member ScriptMethod Invoke {
        $this.State.Visits++
        if ($this.State.Mode -eq 'pending') { $this.State.Delay = 2 }
        else { $this.State.Selected = $true }
    }
    $element
}

function Test-Nav([string]$Mode,[int]$Visits,[string]$ErrorText='') {
    $state = @{ Mode=$Mode; Visits=0; Rows=0; Delay=0; Selected=$Mode -eq 'current' }
    $ui = [pscustomobject]@{State=$state; Current=@{ProcessId=7; NativeWindowHandle=41}}
    $app = [pscustomobject]@{Id=7; MainWindowHandle=[IntPtr]41; HasExited=$false}
    $app | Add-Member ScriptMethod WaitForExit { param($Ms) [Threading.Thread]::Sleep($Ms); $false }
    $ui | Add-Member ScriptMethod FindAll {
        param($Scope,$Condition)
        $s = $this.State
        if ($Scope -ne [Windows.Automation.TreeScope]::Descendants) { throw 'Outside trial' }
        if ($Condition.Value -eq 'conv-title') {
            if ($s.Delay -gt 0 -and (--$s.Delay) -eq 0) { $s.Selected = $true }
            $title = if ($s.Selected) { 'NpkgFirst' } else { 'NpkgSecond' }
            New-NavElement $s $title 'conv-title' ([Windows.Automation.ControlType]::Text)
            if ($s.Mode -eq 'headings') {
                New-NavElement $s 'NpkgFirst' 'conv-title' ([Windows.Automation.ControlType]::Text)
            }
            return
        }
        if ($Condition.Value -ne 'aw-thread-select-btn') { throw 'Unexpected selector' }
        $s.Rows++
        $kind = [Windows.Automation.ControlType]::Button
        if ($s.Mode -eq 'auto') { $s.Selected = $true }
        if ($s.Mode -eq 'window') { $this.Current.NativeWindowHandle++ }
        if ($s.Mode -eq 'process') { $this.Current.ProcessId++ }
        if ($s.Mode -eq 'invalid' -or ($s.Mode -in 'auto','transient' -and $s.Rows -eq 1)) {
            $kind = [Windows.Automation.ControlType]::Text
        }
        New-NavElement $s 'NpkgFirstExtra' 'aw-thread-select-btn' $kind
        New-NavElement $s 'NpkgFirst 5 min' 'aw-thread-select-btn' $kind
        if ($s.Mode -eq 'rows') { New-NavElement $s 'NpkgFirst' 'aw-thread-select-btn' $kind }
    }
    $failure = ''
    try { Select-AurigaConversation @{UI=$ui; App=$app} 'NpkgFirst' }
    catch { $failure = $_.Exception.Message }
    if ($failure -cne $ErrorText -or $state.Visits -ne $Visits -or (!$failure -and !$state.Selected)) {
        throw "Unexpected navigation ($Mode, visits=$($state.Visits), error=$failure)"
    }
    if ($Mode -in 'replace','transient' -and $state.Rows -lt 2) { throw 'Row not refreshed' }
    if ($Mode -eq 'auto' -and $state.Rows -ne 1) { throw 'Automatic selection not observed' }
    "navigation=$Mode invokes=$Visits refused=$([bool]$failure)"
}

Test-Nav current 0
Test-Nav auto 0
Test-Nav transient 1
Test-Nav replace 1
Test-Nav pending 1
Test-Nav rows 0 'Ambiguous navigation button'
Test-Nav headings 0 'Ambiguous conversation heading'
Test-Nav process 0 'Window no longer available'
Test-Nav window 0 'Window no longer available'
Test-Nav invalid 0 'Session selection unavailable'
