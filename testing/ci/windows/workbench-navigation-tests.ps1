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
        if ($this.State.Mode -eq 'slowPattern') { [Threading.Thread]::Sleep(7100) }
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
    $state = @{ Mode=$Mode; Visits=0; Rows=0; Delay=0; Headers=0; Selected=$Mode -in 'current','slowFirst' }
    $ui = [pscustomobject]@{State=$state; Current=@{ProcessId=7; NativeWindowHandle=41}}
    $app = [pscustomobject]@{Id=7; MainWindowHandle=[IntPtr]41; HasExited=$false}
    $app | Add-Member ScriptMethod Refresh { }
    $app | Add-Member ScriptMethod WaitForExit { param($Ms) [Threading.Thread]::Sleep($Ms); $false }
    $state.App = $app
    $ui | Add-Member ScriptMethod FindAll {
        param($Scope,$Condition)
        $s = $this.State
        if ($Scope -ne [Windows.Automation.TreeScope]::Descendants) { throw 'Outside trial' }
        if ($Condition.Value -eq 'conv-title') {
            $s.Headers++
            if ($s.Mode -eq 'slowFirst' -or ($s.Mode -eq 'slowBefore' -and $s.Headers -eq 3) -or
                ($s.Mode -eq 'slowMatch' -and $s.Selected)) { [Threading.Thread]::Sleep(7100) }
            if ($s.Mode -eq 'windowBefore' -and $s.Headers -eq 3) { $this.Current.NativeWindowHandle++ }
            if ($s.Selected) {
                if ($s.Mode -eq 'windowMatch') { $this.Current.NativeWindowHandle++ }
                if ($s.Mode -eq 'processMatch') { $this.Current.ProcessId++ }
                if ($s.Mode -eq 'exitMatch') { $s.App.HasExited = $true }
            }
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
        if ($s.Mode -eq 'slowRows') { [Threading.Thread]::Sleep(7100) }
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
    $elapsed = [Diagnostics.Stopwatch]::StartNew()
    $bound = @{App=$app; Root=$ui; ProcessId=7; Handle=41}
    try { Select-AurigaConversation @{UI=$ui; App=$app; WindowIdentity=$bound} 'NpkgFirst' }
    catch { $failure = $_.Exception.Message }
    if ($failure -cne $ErrorText -or $state.Visits -ne $Visits -or (!$failure -and !$state.Selected)) {
        throw "Unexpected navigation ($Mode, visits=$($state.Visits), error=$failure)"
    }
    if ($Mode -in 'replace','transient' -and $state.Rows -lt 2) { throw 'Row not refreshed' }
    if ($Mode -eq 'auto' -and $state.Rows -ne 1) { throw 'Automatic selection not observed' }
    if ($Mode -clike 'slow*' -and $elapsed.ElapsedMilliseconds -lt 7000) { throw 'Delay was not exercised' }
    "navigation=$Mode invokes=$Visits refused=$([bool]$failure) elapsedMs=$($elapsed.ElapsedMilliseconds)"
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
Test-Nav windowBefore 0 'Window no longer available'
foreach ($mode in 'windowMatch','processMatch','exitMatch') {
    Test-Nav $mode 1 'Window no longer available'
}
# 模拟单次同步调用越过七秒。允许它返回，不采信逾期结果，也不再导航。
foreach ($mode in 'invalid','slowFirst','slowRows','slowPattern','slowBefore') {
    Test-Nav $mode 0 'Workbench control deadline exceeded'
}
Test-Nav slowMatch 1 'Workbench control deadline exceeded'
