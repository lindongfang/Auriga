#Requires -Version 7.4
# 仅由 vue-window-timing.ps1 在独立 pwsh 中加载。沿用 CI 的计时起点、作业和控件身份检查。
function Open-VueWindow($Trial, [switch]$MeasureAttach) {
    $script:stage = 'window'
    Open-AurigaWorkbench $Trial -MeasureAttach:$MeasureAttach
}

function Open-VueDialog($Trial) {
    $script:stage = 'dialog'
    Invoke-AurigaButton $Trial '新建会话' 'icon-btn'
    $null = Wait-AurigaControl $Trial '新建会话' 'modal medium'
    Assert-AurigaWindow $Trial
    $Trial.InteractionMs = $Trial.Started.Elapsed.TotalMilliseconds
    $inputField = Wait-AurigaControl $Trial '工作目录' 'ui-input field-input mono'
    if ($inputField.Current.ControlType -ne [Windows.Automation.ControlType]::Edit) { throw 'Missing workspace field' }
}

function New-VueConversation($Trial,[string]$Title) {
    Open-VueDialog $Trial
    $script:stage = 'create-session'
    Set-AurigaInput $Trial 'ui-input field-input mono' $Trial.Run.Workspace
    Set-AurigaInput $Trial 'ui-input field-input' $Title
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $sent = $false
    do {
        $chip = Wait-AurigaControl $Trial 'Antigravity' 'driver-pill' -Clock $clock
        if ($chip.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Wrong driver selector' }
        $action = $chip.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
        $state = $action.Current.ToggleState
        Assert-AurigaWindow $Trial $clock
        if ($state -eq 'On') { break }
        if ($state -ne 'Off') { throw 'Ambiguous driver state' }
        if (!$sent) {
            $sent = $true
            $action.Toggle()
        }
        if ($Trial.App.WaitForExit(40)) { throw 'Window closed before driver selection' }
    } while ($true)
    Invoke-AurigaButton $Trial '确认新建会话' 'btn-primary'
    $script:stage = 'select-session'
    Select-AurigaConversation $Trial $Title
}

function Send-VueTurn($Trial,[string]$Title,[ValidateSet('acp-resume','acp-approval','acp-hold')][string]$Label) {
    $script:stage = 'send'
    Set-AurigaInput $Trial 'composer-input' "npkg-$Label" $Title
    Invoke-AurigaButton $Trial '发送' 'main' $Title
    $script:stage = 'visible-response'
    $null = Wait-AurigaControl $Trial "*$Label-started*"
    Assert-AurigaAction $Trial ([Diagnostics.Stopwatch]::StartNew()) $Title
}

function Wait-VueIdle($Trial,[string]$Title) {
    $script:stage = 'idle-composer'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $button = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'发送')
    do {
        Assert-AurigaWindow $Trial $clock
        # 空草稿的“发送”可见但禁用。不要为检查状态额外写一轮。
        $matches = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$button) | Where-Object {
            $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button -and
            $_.Current.ClassName -ceq 'main' -and !$_.Current.IsOffscreen
        })
        Assert-AurigaAction $Trial $clock $Title
        if ($matches.Count -eq 1) { return }
        if ($Trial.App.WaitForExit(40)) { throw 'Window exited during send' }
    } while ($clock.ElapsedMilliseconds -lt 7000)
    throw 'Missing idle composer'
}
