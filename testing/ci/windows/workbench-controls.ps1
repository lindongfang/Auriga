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
    [Diagnostics.Stopwatch]$Clock=[Diagnostics.Stopwatch]::StartNew()) {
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
                $item.Name -clike $Name -and $item.ClassName -clike $Class -and $item.IsEnabled -and !$item.IsOffscreen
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

function Set-AurigaInput($Trial,[string]$Class,[string]$Text,[string]$Title='') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $box = Wait-AurigaControl $Trial '*' $Class -Clock $clock
    if ($box.Current.ControlType -ne [Windows.Automation.ControlType]::Edit) { throw 'Expected editable control' }
    $field = $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    Assert-AurigaAction $Trial $clock $Title
    $field.SetValue($Text)
    $clock.Restart()
    do {
        $latest = Wait-AurigaControl $Trial '*' $Class 3000 $clock
        $value = $latest.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
        Assert-AurigaWindow $Trial $clock 3000
        if ($value -ceq $Text) { return }
        $null = $Trial.App.WaitForExit(40)
    } while ($clock.ElapsedMilliseconds -lt 3000)
    throw "Input changed in $Class"
}

function Open-AurigaWorkbench($Trial, [switch]$MeasureAttach) {
    if ($Trial.App -and !$Trial.App.HasExited) { throw 'An earlier workbench is still open' }
    Initialize-AurigaTestRun $Trial
    foreach ($key in 'WindowIdentity','WindowMs','AutomationMs','ReadyMs','InteractionMs','Started') {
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
    $null = Wait-AurigaControl $Trial '新建' 'aw-sidebar-new-btn'
    Assert-AurigaWindow $Trial
    $Trial.ReadyMs = $time.ElapsedMilliseconds
    $Trial.Started = $time
}

function New-AurigaConversation($Trial,[string]$Title,[string]$Driver) {
    Invoke-AurigaButton $Trial '新建' 'aw-sidebar-new-btn'
    $null = Wait-AurigaControl $Trial '新建项目会话' 'aw-modal-content'
    Assert-AurigaWindow $Trial
    $Trial.InteractionMs = $Trial.Started.Elapsed.TotalMilliseconds
    Set-AurigaInput $Trial 'aw-modal-input' $Title
    Set-AurigaInput $Trial 'aw-modal-input is-mono' $Trial.Run.Workspace
    $entry = if ($Driver -eq 'agy') { 'Antigravity' } else { 'Codex' }
    # 配置返回后列表可能整体换行。只重新定位这个本地单选项，先查结果，再决定是否仍需选择。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    for ($attempt=0; $attempt -lt 2; $attempt++) {
        $chip = Wait-AurigaControl $Trial $entry 'aw-modal-chip*' -Clock $clock
        try {
            if ($chip.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Invalid driver selector' }
            if ($chip.Current.ClassName -ceq 'aw-modal-chip is-active') { break }
            if ($chip.Current.ClassName -cne 'aw-modal-chip') { throw 'Ambiguous driver state' }
            $action = $chip.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
            Assert-AurigaWindow $Trial $clock
            $action.Invoke()
            break
        } catch {
            $cause = $_.Exception.GetBaseException()
            if ($attempt -gt 0 -or $cause -isnot [Windows.Automation.ElementNotAvailableException] -or
                $Trial.App.WaitForExit(40)) { throw 'Driver selection failed' }
        }
    }
    $null = Wait-AurigaControl $Trial $entry 'aw-modal-chip is-active'
    Invoke-AurigaButton $Trial '创建项目会话' 'aw-modal-btn is-primary'
    $null = Wait-AurigaControl $Trial $Title 'conv-title'
}

function Get-AurigaCurrentConversation($Trial,[Diagnostics.Stopwatch]$Clock,[int]$Limit=7000) {
    Assert-AurigaWindow $Trial $Clock $Limit
    $caption = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ClassNameProperty,'conv-title')
    $visible = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$caption) |
        Where-Object { !$_.Current.IsOffscreen })
    if ($visible.Count -gt 1) { throw 'Ambiguous conversation heading' }
    $result = $null
    if ($visible.Count -eq 1) {
        $current = $visible[0].Current
        if ($current.ClassName -cne 'conv-title' -or $current.IsOffscreen -or !$current.IsEnabled) {
            throw [Windows.Automation.ElementNotAvailableException]::new()
        }
        $result = $current.Name
    }
    Assert-AurigaWindow $Trial $Clock $Limit
    $result
}

function Select-AurigaConversation($Trial,[string]$Title) {
    # 初始化可能自动选中会话并替换侧栏。只重新查找控件，导航至多调用一次。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $query = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ClassNameProperty,'aw-thread-select-btn')
    $name = '(?:^|\s)' + [regex]::Escape($Title) + '(?:\s|$)'
    $sent = $false
    do {
        try {
            if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
            if (!$sent) {
                $rows = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$query) |
                    Where-Object { !$_.Current.IsOffscreen -and $_.Current.Name -cmatch $name })
                if ((Get-AurigaCurrentConversation $Trial $clock) -ceq $Title) { return }
                if ($rows.Count -gt 1) { throw 'Ambiguous navigation button' }
                if ($rows.Count -eq 1) {
                    $item = $rows[0].Current
                    if ($item.IsEnabled -and !$item.IsOffscreen -and $item.ClassName -ceq 'aw-thread-select-btn' -and
                        $item.Name -cmatch $name -and $item.ControlType -eq [Windows.Automation.ControlType]::Button) {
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
    Set-AurigaInput $Trial 'awc-textarea' "npkg-$Label" $Title
    Invoke-AurigaButton $Trial '发送' 'awc-btn awc-btn-primary' $Title
}

function Close-AurigaBusyWindow($Trial) {
    $app = $Trial.App
    Assert-AurigaWindow $Trial
    if (!$app.CloseMainWindow()) { throw 'First close request failed' }
    $null = Wait-AurigaControl $Trial '后台仍有活跃任务或待决审批' 'kobalte-dialog-title'
    # Kobalte CloseButton 在 UI Automation 中的可访问名称为 Dismiss。
    Invoke-AurigaButton $Trial 'Dismiss' 'desktop-button'
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $shell = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'kobalte-dialog-content')
    while ($Trial.UI.FindFirst([Windows.Automation.TreeScope]::Descendants,$shell)) {
        if ($app.WaitForExit(40) -or $deadline.ElapsedMilliseconds -gt 4000) { throw 'Cancel did not dismiss the close guard' }
    }
    $null = Wait-AurigaControl $Trial '新建' 'aw-sidebar-new-btn'
    Assert-AurigaWindow $Trial
    if (!$app.CloseMainWindow()) { throw 'Cancelled close did not leave a usable window' }
    $null = Wait-AurigaControl $Trial '后台仍有活跃任务或待决审批' 'kobalte-dialog-title'
    Invoke-AurigaButton $Trial '仍要关闭窗口' 'desktop-button*'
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
