#Requires -Version 7.4
# 仅由 vue-window-timing.ps1 在独立 pwsh 中加载。沿用 CI 的计时起点、作业和控件身份检查。
function Open-VueWindow($Trial, [switch]$MeasureAttach) {
    $script:stage = 'window'
    # 原启动器只硬编码了一个 SolidJS 入口。把适配限定在这次调用，不替换其他控件查找。
    $lookup = ${function:Wait-AurigaControl}
    function Wait-AurigaControl($Trial,[string]$Name,[string]$Class) {
        if ($Name -cne '新建' -or $Class -cne 'aw-sidebar-new-btn') { throw 'Unexpected startup selector' }
        $button = & $lookup $Trial '新建会话' 'icon-btn'
        if ($button.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Missing create button' }
        $button
    }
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

# CI 的 Assert-AurigaAction 在实际写入、发送和批准前都调此处。不可用侧栏或任意正文代替详情标题。
function Get-AurigaCurrentConversation($Trial,[Diagnostics.Stopwatch]$Clock,[int]$Limit=7000) {
    Assert-AurigaWindow $Trial $Clock $Limit
    $selector = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'chat-title')
    $captions = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector) |
        Where-Object { !$_.Current.IsOffscreen })
    if ($captions.Count -gt 1) { throw 'Ambiguous session title' }
    $name = $null
    if ($captions.Count) {
        $entry = $captions[0].Current
        if (!$entry.IsEnabled -or $entry.IsOffscreen -or $entry.ClassName -cne 'chat-title') {
            throw [Windows.Automation.ElementNotAvailableException]::new()
        }
        $name = $entry.Name
        if (!$name) {
            $text = [Windows.Automation.PropertyCondition]::new(
                [Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Text)
            $children = @($captions[0].FindAll([Windows.Automation.TreeScope]::Descendants,$text) |
                Where-Object { !$_.Current.IsOffscreen })
            if ($children.Count -eq 1) { $name = $children[0].Current.Name }
        }
    }
    if (!$captions.Count -and $Trial['ExpectedTitle']) {
        # WebView2 可将 strong 折叠为无类名文本。要求唯一标题位于详情栏工作区控件正上方。
        $byName = [Windows.Automation.AutomationElement]::NameProperty
        $anchor = [Windows.Automation.PropertyCondition]::new($byName,'工作区详情')
        $scope = [Windows.Automation.TreeScope]::Descendants
        $buttons = @($Trial.UI.FindAll($scope,$anchor) | Where-Object {
            !$_.Current.IsOffscreen -and $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button
        })
        if ($buttons.Count -eq 1) {
            $point = $buttons[0].Current.BoundingRectangle
            $title = [Windows.Automation.PropertyCondition]::new($byName,$Trial.ExpectedTitle)
            $printed = @($Trial.UI.FindAll($scope,$title) | Where-Object {
                $text = $_.Current
                $box = $text.BoundingRectangle
                $text.ControlType -eq [Windows.Automation.ControlType]::Text -and !$text.IsOffscreen -and
                    $text.IsEnabled -and $box.Width -gt 0 -and $box.Height -gt 0 -and
                    $box.Left -ge $point.Left - $point.Height -and $box.Left -lt $point.Right -and
                    $box.Top -lt $point.Top -and $box.Bottom -ge $point.Top - $point.Height
            })
            if ($printed.Count -eq 1) { $name = $printed[0].Current.Name }
        }
    }
    Assert-AurigaWindow $Trial $Clock $Limit
    $name
}

function Select-VueConversation($Trial,[string]$Title) {
    $Trial.ExpectedTitle=$Title
    $script:stage = 'select-session'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $selector = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Title)
    $sent = $false
    do {
        try {
            if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
            if (!$sent) {
                $rows = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector) | Where-Object {
                    $_.Current.ClassName -cin 'row','row is-live' -and !$_.Current.IsOffscreen
                })
                if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
                if ($rows.Count -gt 1) { throw 'Ambiguous session button' }
                if ($rows.Count -and $rows[0].Current.IsEnabled) {
                    if ($rows[0].Current.ControlType -ne [Windows.Automation.ControlType]::Button -or
                        $rows[0].Current.Name -cne $Title) { throw 'Unexpected session control' }
                    $action = $rows[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
                    if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
                    Assert-AurigaWindow $Trial $clock
                    $sent = $true
                    $action.Invoke()
                }
            }
        } catch {
            if ($_.Exception.GetBaseException() -isnot [Windows.Automation.ElementNotAvailableException]) { throw }
        }
        if ($Trial.App.WaitForExit(35)) { throw 'Lost session window' }
    } while ($clock.ElapsedMilliseconds -lt 7000)
    $labels = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector) | ForEach-Object {
        $row = $_.Current
        @{ class=$(if ($row.ClassName -cmatch '^[A-Za-z -]{0,45}$') {$row.ClassName} else {'unknown'})
           kind=$row.ControlType.ProgrammaticName; visible=!$row.IsOffscreen; enabled=$row.IsEnabled }
    })
    $totals = @{}
    foreach ($candidate in 'chat-title','composer-input','row','row is-live','btn-primary','icon-btn') {
        $select=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,$candidate)
        $totals[$candidate]=$Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$select).Count
    }
    Write-VueTiming @{event='selection'; invoked=$sent; matching=$labels; counts=$totals}
    throw 'Session not visible before deadline'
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
    Select-VueConversation $Trial $Title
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
