#Requires -Version 7.4
# 仅定位已核对映像、进程和窗口句柄之下的 WebView2 控件。无全局按键或剪贴板操作。
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

function Assert-AurigaWindow($Trial,[Diagnostics.Stopwatch]$Clock,[int]$Limit=7000) {
    $bound = $Trial['WindowIdentity']
    if (!$bound -or !$bound.Handle -or ![object]::ReferenceEquals($bound.App,$Trial.App) -or
        ![object]::ReferenceEquals($bound.Root,$Trial.UI)) { throw 'Window no longer available' }
    $window = $bound.Root.Current
    # Process 会缓存主窗口句柄，同一进程重建窗口后也须拒绝旧控件。
    $bound.App.Refresh()
    if ($window.ProcessId -ne $bound.ProcessId -or $window.NativeWindowHandle -ne $bound.Handle -or
        $bound.App.Id -ne $bound.ProcessId -or $bound.App.MainWindowHandle.ToInt64() -ne $bound.Handle -or
        $bound.App.HasExited) { throw 'Window no longer available' }
    if ($Clock -and $Clock.ElapsedMilliseconds -ge $Limit) { throw 'Workbench control deadline exceeded' }
}

function Assert-AurigaAction($Trial,[Diagnostics.Stopwatch]$Clock,[string]$Title) {
    if ($Title -and (Get-AurigaCurrentConversation $Trial $Clock) -cne $Title) {
        throw 'Unexpected target conversation'
    }
    Assert-AurigaWindow $Trial $Clock
}

function Wait-AurigaControl($Trial,[string]$Name,[string]$Class='*',[int]$Limit=7000,
    [Diagnostics.Stopwatch]$Clock=[Diagnostics.Stopwatch]::StartNew(),[Windows.Automation.ControlType]$Kind) {
    $selector = if ($Name.Contains('*')) {
        [Windows.Automation.Condition]::TrueCondition
    } else {
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Name)
    }
    do {
        Assert-AurigaWindow $Trial $Clock $Limit
        try {
            $all = $Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector)
            $matches = @($all | Where-Object {
                $item = $_.Current
                $item.Name -clike $Name -and $item.ClassName -clike $Class -and $item.IsEnabled -and !$item.IsOffscreen -and
                    (!$Kind -or $item.ControlType -eq $Kind)
            })
            Assert-AurigaWindow $Trial $Clock $Limit
            if ($matches.Count -eq 1) { return $matches[0] }
        } catch [Windows.Automation.ElementNotAvailableException] { }
        $null = $Trial.App.WaitForExit(35)
    } while ($Clock.ElapsedMilliseconds -lt $Limit)
    throw "Control unavailable or ambiguous ($Name / $Class)"
}

function Invoke-AurigaButton($Trial,[string]$Name,[string]$Class='*',[string]$Title='') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $button = Wait-AurigaControl $Trial $Name $Class -Clock $clock
    if ($button.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Expected button' }
    $action = $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
    Assert-AurigaAction $Trial $clock $Title
    try { $action.Invoke() }
    catch { throw "Invoke failed ($Name / $Class)" }
}

function Set-AurigaInput($Trial,[string]$Class,[string]$Text,[string]$Title='',[string]$Name='*') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $box = Wait-AurigaControl $Trial $Name $Class -Clock $clock
    if ($box.Current.ControlType -ne [Windows.Automation.ControlType]::Edit) { throw 'Expected editable control' }
    $field = $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    Assert-AurigaAction $Trial $clock $Title
    $field.SetValue($Text)
    $clock.Restart()
    do {
        $latest = Wait-AurigaControl $Trial $Name $Class 3000 $clock
        $value = $latest.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
        Assert-AurigaAction $Trial $clock $Title
        Assert-AurigaWindow $Trial $clock 3000
        if ($value -ceq $Text) { return }
        $null = $Trial.App.WaitForExit(40)
    } while ($clock.ElapsedMilliseconds -lt 3000)
    throw "Input changed in $Class"
}

function Open-AurigaWorkbench($Trial, [switch]$MeasureAttach) {
    if ($Trial.App -and !$Trial.App.HasExited) { throw 'An earlier workbench is still open' }
    Initialize-AurigaTestRun $Trial
    foreach ($key in 'WindowIdentity','ExpectedTitle','WindowMs','AutomationMs','ReadyMs','InteractionMs','Started') {
        $Trial.Remove($key)
    }
    if ($Trial.Scope.Desktop -cne $Trial.Desktop) { throw 'Desktop changed' }
    $launch = New-AurigaTestCommand $Trial.Desktop @('--data-dir',$Trial.Run.Data,'--log-dir',(Join-Path $Trial.Run.Data logs))
    if ($MeasureAttach) {
        if (!$Trial.Owner -or $Trial.Owner.HasExited) { throw 'Missing live node for timing' }
        # 只给本轮桌面进程选择该目标。已启动的节点和驱动不继承此设置。
        $launch.Environment['RUST_LOG'] = 'info,auriga_desktop::startup=debug'
    }
    if (!$Trial.Owner) { Confirm-AurigaDriverRestart $Trial }
    $time = [Diagnostics.Stopwatch]::StartNew()
    $Trial.App = [Diagnostics.Process]::Start($launch)
    $app = $Trial.App
    $Trial.Scope.AppTime = $app.StartTime.ToFileTimeUtc()
    $Trial.Scope.Pending = $true
    $Trial.AppOut = $app.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
    $Trial.AppErr = $app.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    if ([AurigaChecks.ProcessCount]::Image($app) -ne $Trial.Desktop) { throw 'Desktop image mismatch' }
    do {
        $app.Refresh()
        $handle = $app.MainWindowHandle
        if ($handle -ne [IntPtr]::Zero -and $app.MainWindowTitle -ceq 'Auriga Workbench') { break }
        if ($app.WaitForExit(20) -or $time.ElapsedMilliseconds -gt 10000) { throw 'Missing main window' }
    } while ($true)
    $Trial.WindowMs = $time.ElapsedMilliseconds
    $Trial.UI = [Windows.Automation.AutomationElement]::FromHandle($handle)
    $Trial.AutomationMs = $time.ElapsedMilliseconds
    $Trial.WindowIdentity = @{App=$app; ProcessId=$app.Id; Handle=$handle.ToInt64(); Root=$Trial.UI}
    $null = Wait-AurigaControl $Trial '新建会话' 'icon-btn' -Kind ([Windows.Automation.ControlType]::Button)
    Assert-AurigaWindow $Trial
    $Trial.ReadyMs = $time.ElapsedMilliseconds
    $Trial.Started = $time
}

function New-AurigaConversation($Trial,[string]$Title,[ValidateSet('agy','codex')][string]$Driver) {
    Invoke-AurigaButton $Trial '新建会话' 'icon-btn'
    $null = Wait-AurigaControl $Trial '新建会话' 'modal medium'
    Assert-AurigaWindow $Trial
    $Trial.InteractionMs = $Trial.Started.Elapsed.TotalMilliseconds
    Set-AurigaInput $Trial 'ui-input field-input mono' $Trial.Run.Workspace -Name '工作目录'
    Set-AurigaInput $Trial 'ui-input field-input' $Title -Name '会话标题'
    $entry = if ($Driver -eq 'agy') { 'Antigravity' } else { 'Codex' }
    # 驱动配置返回时按钮可能被替换。只读取新的实际选中状态，选择操作至多一次。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $sent = $false
    do {
        try {
            $chip = Wait-AurigaControl $Trial $entry 'driver-pill' -Clock $clock -Kind ([Windows.Automation.ControlType]::Button)
            $action = $chip.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
            $state = $action.Current.ToggleState
            Assert-AurigaWindow $Trial $clock
            if ($state -eq 'On') { break }
            if ($state -ne 'Off') { throw 'Ambiguous driver state' }
            if (!$sent) {
                $sent = $true
                $action.Toggle()
            }
        } catch {
            if ($_.Exception.GetBaseException() -isnot [Windows.Automation.ElementNotAvailableException]) { throw }
        }
        if ($Trial.App.WaitForExit(40)) { throw 'Window closed before driver selection' }
    } while ($true)
    Invoke-AurigaButton $Trial '确认新建会话' 'btn-primary'
    Select-AurigaConversation $Trial $Title
}

function Get-AurigaCurrentConversation($Trial,[Diagnostics.Stopwatch]$Clock,[int]$Limit=7000) {
    Assert-AurigaWindow $Trial $Clock $Limit
    $selector = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'chat-title')
    $captions = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector) |
        Where-Object { !$_.Current.IsOffscreen })
    if ($captions.Count -gt 1) { throw 'Ambiguous conversation heading' }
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

function Select-AurigaConversation($Trial,[string]$Title) {
    # 初始化可能自动选中会话并替换侧栏。只重新查找控件，导航至多调用一次。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $Trial.ExpectedTitle = $Title
    $query = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Title)
    $sent = $false
    do {
        try {
            if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
            if (!$sent) {
                $rows = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$query) |
                    Where-Object { !$_.Current.IsOffscreen -and $_.Current.Name -ceq $Title -and
                        $_.Current.ClassName -cin 'row','row is-live' })
                if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
                if ($rows.Count -gt 1) { throw 'Ambiguous navigation button' }
                if ($rows.Count -eq 1) {
                    $item = $rows[0].Current
                    if ($item.IsEnabled -and !$item.IsOffscreen -and $item.ClassName -cin 'row','row is-live' -and
                        $item.Name -ceq $Title -and $item.ControlType -eq [Windows.Automation.ControlType]::Button) {
                        $action = $rows[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
                        if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
                        Assert-AurigaWindow $Trial $clock
                        $sent = $true
                        $action.Invoke()
                    }
                }
            }
        } catch {
            if ($_.Exception.GetBaseException() -isnot [Windows.Automation.ElementNotAvailableException]) { throw }
        }
        if ($Trial.App.WaitForExit(35)) { throw 'Window no longer available' }
    } while ($clock.ElapsedMilliseconds -lt 7000)
    throw 'Workbench control deadline exceeded'
}

function Send-AurigaSyntheticPrompt($Trial,[ValidateSet('acp-hold','acp-approval','acp-resume','codex-a','codex-b','codex-resume')][string]$Label,
    [string]$Title) {
    if (!$Title) { throw 'Missing target conversation' }
    Set-AurigaInput $Trial 'composer-input' "npkg-$Label" $Title -Name '消息正文'
    Invoke-AurigaButton $Trial '发送' 'main' $Title
}

function Close-AurigaBusyWindow($Trial) {
    $app = $Trial.App
    $active = $Trial.Tasks.Count
    $approvals = [int]$Trial.Tasks.ContainsKey('acp-approval')
    foreach ($choice in '取消','确认关闭') {
        Assert-AurigaAction $Trial ([Diagnostics.Stopwatch]::StartNew()) $Trial.ExpectedTitle
        if (!$app.CloseMainWindow()) { throw 'Busy close request failed' }
        $null = Wait-AurigaControl $Trial '确认关闭窗口' 'modal'
        $null = Wait-AurigaControl $Trial "当前有 $active 项运行中的任务，$approvals 项待审批。"
        if ($choice -eq '取消') {
            Invoke-AurigaButton $Trial '取消' 'btn-secondary'
            $deadline = [Diagnostics.Stopwatch]::StartNew()
            $dialog = [Windows.Automation.PropertyCondition]::new(
                [Windows.Automation.AutomationElement]::NameProperty,'确认关闭窗口')
            while ($Trial.UI.FindFirst([Windows.Automation.TreeScope]::Descendants,$dialog)) {
                Assert-AurigaWindow $Trial $deadline 4000
                if ($app.WaitForExit(40)) { throw 'Cancel did not dismiss the close guard' }
            }
            Assert-AurigaWindow $Trial $deadline 4000
            $null = Wait-AurigaControl $Trial '新建会话' 'icon-btn' -Kind ([Windows.Automation.ControlType]::Button)
            if ($approvals) { $null = Wait-AurigaControl $Trial 'Allow once' 'tone-allow' -Kind ([Windows.Automation.ControlType]::Button) }
        } else {
            Invoke-AurigaButton $Trial '确认关闭' 'btn-danger'
        }
    }
    if (!$app.WaitForExit(8000) -or $app.ExitCode) { throw 'Confirmed close failed' }
    $app.Dispose()
    $Trial.App = $null
    $Trial.UI = $null
    $Trial.WindowIdentity = $null
}

function Close-AurigaIdleWindow($Trial) {
    $app = $Trial.App
    Assert-AurigaWindow $Trial
    if (!$app.CloseMainWindow() -or !$app.WaitForExit(8000) -or $app.ExitCode) { throw 'Idle close failed' }
    $app.Dispose()
    $Trial.App = $null
    $Trial.UI = $null
    $Trial.WindowIdentity = $null
}
