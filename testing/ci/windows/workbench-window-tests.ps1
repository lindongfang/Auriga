#Requires -Version 7.4
# 在内存中模拟取控件和调用对象期间的身份变化，不连接真实窗口。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/workbench-controls.ps1"
. "$PSScriptRoot/desktop-model.ps1"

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
        $name = if ($Condition -is [Windows.Automation.PropertyCondition]) { $Condition.Value } else { '消息正文' }
        $class = switch ($name) {
            'chat-title' { 'chat-title' }
            '消息正文' { $type = [Windows.Automation.ControlType]::Edit; 'composer-input' }
            '发送' { 'main' }
            '停止' { 'main stop' }
            'Allow once' { 'tone-allow' }
            '新建会话' { 'icon-btn' }
            default { throw 'Unexpected lookup' }
        }
        if ($name -eq '新建会话') {
            [pscustomobject]@{ Current=@{Name=$name; ClassName='modal medium'; IsOffscreen=$false; IsEnabled=$true;
                ControlType=[Windows.Automation.ControlType]::Window} }
        }
        if ($name -eq 'chat-title') {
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
            'ready' { $null = Wait-AurigaControl $trial '新建会话' 'icon-btn' -Kind ([Windows.Automation.ControlType]::Button) }
            'dialog' { $null = Wait-AurigaControl $trial '新建会话' 'modal medium' }
            'new' { Invoke-AurigaButton $trial '新建会话' 'icon-btn' }
            'stop' { Invoke-AurigaButton $trial '停止' 'main stop' 'NpkgTarget' }
            'approve' { Invoke-AurigaButton $trial 'Allow once' 'tone-allow' 'NpkgTarget' }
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

# WebView2 折叠标题标签时，仅接受详情按钮正上方的唯一标题，排除同名侧栏和消息正文。
function Test-PrintedHeading([string]$Mode) {
    $trial = New-ControlTrial $Mode
    $trial.ExpectedTitle = 'NpkgTarget'
    $trial.UI | Add-Member -Force ScriptMethod FindAll {
        param($Scope,$Condition)
        $button = [Windows.Automation.ControlType]::Button
        $text = [Windows.Automation.ControlType]::Text
        switch ($Condition.Value) {
            'chat-title' { return }
            '工作区详情' {
                if ($this.Mode -eq 'noAnchor') { return }
                $anchor = [pscustomobject]@{Current=@{
                    Name='工作区详情'; ControlType=$button; IsOffscreen=$false; IsEnabled=$true
                    BoundingRectangle=[Windows.Rect]::new(250,36,155,21)
                }}
                if ($this.Mode -eq 'twoAnchors') { $anchor }
                if ($this.Mode -eq 'dialog') { $anchor.Current.ControlType=[Windows.Automation.ControlType]::Window }
                $anchor
            }
            'NpkgTarget' {
                foreach ($row in @(@(70,18),@(272,145),@(272,18))) {
                    $item = [pscustomobject]@{Current=@{
                        Name='NpkgTarget'; ControlType=$text; IsOffscreen=$false; IsEnabled=$true
                        BoundingRectangle=[Windows.Rect]::new($row[0],$row[1],65,16)
                    }}
                    if ($row[0] -eq 272 -and $row[1] -eq 18) {
                        switch ($this.Mode) {
                            'sidebar' { return }
                            'offscreen' { $item.Current.IsOffscreen=$true }
                            'disabled' { $item.Current.IsEnabled=$false }
                            'button' { $item.Current.ControlType=$button }
                            'duplicate' { $item }
                            'replaced' { $this.ReplaceWindow() }
                        }
                    }
                    $item
                }
            }
            default { throw 'Unexpected lookup' }
        }
    }
    $errorText = ''
    try { Assert-AurigaAction $trial ([Diagnostics.Stopwatch]::StartNew()) $trial.ExpectedTitle }
    catch { $errorText = $_.Exception.Message }
    $expected = switch ($Mode) {
        'normal' { '' }
        'replaced' { 'Window no longer available' }
        default { 'Unexpected target conversation' }
    }
    if ($errorText -cne $expected) { throw "Printed heading guard error ($Mode, $errorText)" }
    "printedHeading mode=$Mode refused=$([bool]$errorText)"
}
foreach ($mode in 'normal','sidebar','offscreen','disabled','button','duplicate','noAnchor','twoAnchors','dialog','replaced') {
    Test-PrintedHeading $mode
}

# Vue 按钮的 caption 来自选中项。叠加普通控件名、选项、错误会话和子文本等反例。
function Test-ModelTrigger([string]$Caption,[string[]]$Values,[bool]$Expected,[string]$Class='selector',
    $Type=[Windows.Automation.ControlType]::Button,[bool]$Hidden=$false) {
    $item = [pscustomobject]@{ Values=$Values; Current=@{
        Name=$Caption; ClassName=$Class; ControlType=$Type; IsOffscreen=$Hidden
    }}
    $item | Add-Member ScriptMethod TryGetCurrentPattern { param($Kind,$Pattern) $false }
    $item | Add-Member ScriptMethod FindAll {
        param($Scope,$Condition)
        foreach ($name in $this.Values) { [pscustomobject]@{Current=@{IsOffscreen=$false; Name=$name}} }
    }
    if ((Test-AurigaModelTrigger $item 'codex-a' $false) -ne $Expected) { throw 'Incorrect model trigger decision' }
    "modelTrigger expected=$Expected"
}
Test-ModelTrigger '模型 · npkg-first' @() $true
Test-ModelTrigger '模型 · npkg-first' @('npkg-first') $true
Test-ModelTrigger '模型' @('npkg-first') $false
Test-ModelTrigger '模型 · npkg-second' @('npkg-first') $false
Test-ModelTrigger '模型 · npkg-first' @('npkg-second') $false
Test-ModelTrigger '模型 · npkg-first' @('npkg-first','npkg-second') $false
Test-ModelTrigger '模型 · npkg-first' @('npkg-first') $false 'select-menu'
Test-ModelTrigger '模型 · npkg-first' @() $false 'selector' ([Windows.Automation.ControlType]::Text)
Test-ModelTrigger '模型 · npkg-first' @() $false 'selector' ([Windows.Automation.ControlType]::Button) $true
