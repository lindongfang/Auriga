#Requires -Version 7.4
# 在内存中模拟取控件和调用对象期间的身份变化，不连接真实窗口。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/workbench-controls.ps1"

function New-ControlTrial([string]$Mode) {
    $app = [pscustomobject]@{ Id=7; HasExited=$false; MainWindowHandle=[IntPtr]41; NextHandle=[IntPtr]41 }
    $app | Add-Member ScriptMethod Refresh { $this.MainWindowHandle=$this.NextHandle }
    $root = [pscustomobject]@{ Mode=$Mode; Current=@{ProcessId=7; NativeWindowHandle=41}
        App=$app; Writes=0; Clicks=0; Value=''; Queries=0; Mutated=$false }
    $root | Add-Member ScriptMethod ReplaceWindow {
        $this.Mutated = $true
        $this.Current.NativeWindowHandle = 42
        if ($this.Mode -eq 'both') { $this.App.MainWindowHandle = $this.App.NextHandle = [IntPtr]42 }
    }
    $root | Add-Member ScriptMethod FindAll {
        param($Scope,$Condition)
        $this.Queries++
        $type = [Windows.Automation.ControlType]::Button
        $name = if ($Condition -is [Windows.Automation.PropertyCondition]) { $Condition.Value } else { '输入' }
        $class = switch ($name) {
            'conv-title' { 'conv-title' }
            '输入' { $type = [Windows.Automation.ControlType]::Edit; 'awc-textarea' }
            '发送' { 'awc-btn awc-btn-primary' }
            '停止' { 'awc-btn awc-btn-danger-solid' }
            'Allow once' { 'tl-approval-btn' }
            '新建' { 'aw-sidebar-new-btn' }
            '新建项目会话' { 'aw-modal-content' }
            default { throw 'Unexpected lookup' }
        }
        if ($name -eq 'conv-title') {
            $name = if ($this.Mode -eq 'wrongTitle') { 'NpkgOther' } else { 'NpkgTarget' }
        }
        $control = [pscustomobject]@{ Root=$this; Current=@{
            Name=$name; ClassName=$class; IsOffscreen=$false; IsEnabled=$true; ControlType=$type
        }}
        $control | Add-Member ScriptMethod GetCurrentPattern {
            param($Pattern)
            if (($this.Root.Mode -in 'pattern','both' -and
                $Pattern -eq [Windows.Automation.InvokePattern]::Pattern) -or
                ($this.Root.Mode -eq 'edit' -and $Pattern -eq [Windows.Automation.ValuePattern]::Pattern)) {
                $this.Root.ReplaceWindow()
            }
            if ($this.Root.Mode -eq 'readback' -and $this.Root.Writes -gt 0) { $this.Root.ReplaceWindow() }
            $this.Current.Value = $this.Root.Value
            $this
        }
        $control | Add-Member ScriptMethod SetValue { param($Value) $this.Root.Writes++; $this.Root.Value=$Value }
        $control | Add-Member ScriptMethod Invoke { $this.Root.Clicks++ }
        if ($this.Mode -eq 'find') { $this.ReplaceWindow() }
        if ($this.Mode -eq 'cached') { $this.App.NextHandle=[IntPtr]42; $this.Mutated=$true }
        if ($this.Mode -eq 'pid') { $this.Current.ProcessId++; $this.Mutated=$true }
        if ($this.Mode -eq 'exit') { $this.App.HasExited=$true; $this.Mutated=$true }
        $control
    }
    @{ App=$app; UI=$root; WindowIdentity=@{App=$app; Root=$root; ProcessId=7; Handle=41} }
}

function Test-WindowAction([string]$Action,[string]$Mode) {
    $trial = New-ControlTrial $Mode
    $errorText = ''
    try {
        switch ($Action) {
            'ready' { $null = Wait-AurigaControl $trial '新建' 'aw-sidebar-new-btn' }
            'dialog' { $null = Wait-AurigaControl $trial '新建项目会话' 'aw-modal-content' }
            'new' { Invoke-AurigaButton $trial '新建' 'aw-sidebar-new-btn' }
            'stop' { Invoke-AurigaButton $trial '停止' 'awc-btn awc-btn-danger-solid' 'NpkgTarget' }
            'approve' { Invoke-AurigaButton $trial 'Allow once' '*tl-approval-btn*' 'NpkgTarget' }
            'send' { Send-AurigaSyntheticPrompt $trial 'acp-resume' 'NpkgTarget' }
            default { throw 'Unknown test case' }
        }
    } catch { $errorText = $_.Exception.Message }
    $expected = switch ($Mode) {
        'normal' { '' }
        'wrongTitle' { 'Unexpected target conversation' }
        default { 'Window no longer available' }
    }
    $clicks = [int]($Mode -eq 'normal' -and $Action -notin 'ready','dialog')
    $writes = [int]($Action -eq 'send' -and $Mode -in 'normal','pattern','both','readback')
    if ($errorText -cne $expected -or !$trial.UI.Queries -or
        ($Mode -notin 'normal','wrongTitle' -and !$trial.UI.Mutated) -or
        $trial.UI.Clicks -ne $clicks -or $trial.UI.Writes -ne $writes) {
        throw "Window guard error ($Action/$Mode, writes=$($trial.UI.Writes), clicks=$($trial.UI.Clicks), $errorText)"
    }
    "case=$Action mode=$Mode writes=$writes clicks=$clicks refused=$([bool]$errorText)"
}

foreach ($action in 'ready','dialog','new','stop','approve','send') {
    foreach ($mode in 'normal','find','pid','exit','cached') { Test-WindowAction $action $mode }
    if ($action -in 'ready','dialog') { continue }
    foreach ($mode in 'pattern','both') { Test-WindowAction $action $mode }
    if ($action -ne 'new') { Test-WindowAction $action 'wrongTitle' }
}
Test-WindowAction send edit
Test-WindowAction send readback
