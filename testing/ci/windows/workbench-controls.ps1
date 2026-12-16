#Requires -Version 7.4
# 仅定位已核对映像、进程和窗口句柄之下的 WebView2 控件。无全局按键或剪贴板操作。
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

function Wait-AurigaControl($Trial,[string]$Name,[string]$Class='*',[int]$Limit=7000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $selector = if ($Name.Contains('*')) {
        [Windows.Automation.Condition]::TrueCondition
    } else {
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Name)
    }
    do {
        if ($Trial.App.HasExited -or $Trial.UI.Current.ProcessId -ne $Trial.App.Id) { throw 'Window no longer available' }
        try {
            $all = $Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector)
            $matches = @($all | Where-Object {
                $item = $_.Current
                $item.Name -clike $Name -and $item.ClassName -clike $Class -and $item.IsEnabled -and !$item.IsOffscreen
            })
            if ($matches.Count -eq 1) { return $matches[0] }
        } catch [Windows.Automation.ElementNotAvailableException] { }
        $null = $Trial.App.WaitForExit(35)
    } while ($clock.ElapsedMilliseconds -lt $Limit)
    throw "Control unavailable or ambiguous ($Name / $Class)"
}

function Invoke-AurigaButton($Trial,[string]$Name,[string]$Class='*') {
    $button = Wait-AurigaControl $Trial $Name $Class
    if ($button.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Expected button' }
    try { $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    catch { throw "Invoke failed ($Name / $Class)" }
}

function Set-AurigaInput($Trial,[string]$Class,[string]$Text) {
    $box = Wait-AurigaControl $Trial '*' $Class
    if ($box.Current.ControlType -ne [Windows.Automation.ControlType]::Edit) { throw 'Expected editable control' }
    $field = $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $field.SetValue($Text)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $latest = Wait-AurigaControl $Trial '*' $Class
        if ($latest.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ceq $Text) { return }
        $null = $Trial.App.WaitForExit(40)
    } while ($clock.ElapsedMilliseconds -lt 3000)
    throw "Input changed in $Class"
}

function Open-AurigaWorkbench($Trial) {
    if ($Trial.App -and !$Trial.App.HasExited) { throw 'An earlier workbench is still open' }
    Initialize-AurigaTestRun $Trial
    if ($Trial.Scope.Desktop -cne $Trial.Desktop) { throw 'Desktop changed' }
    $launch = New-AurigaTestCommand $Trial.Desktop @('--data-dir',$Trial.Run.Data,'--log-dir',(Join-Path $Trial.Run.Data logs))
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
        if ($app.MainWindowHandle -ne [IntPtr]::Zero -and $app.MainWindowTitle -ceq 'Auriga Workbench') { break }
        if ($app.WaitForExit(20) -or $time.ElapsedMilliseconds -gt 10000) { throw 'Missing main window' }
    } while ($true)
    $Trial.UI = [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    $null = Wait-AurigaControl $Trial '新建' 'aw-sidebar-new-btn'
    $Trial.ReadyMs = $time.ElapsedMilliseconds
    $Trial.Started = $time
}

function New-AurigaConversation($Trial,[string]$Title,[string]$Driver) {
    Invoke-AurigaButton $Trial '新建' 'aw-sidebar-new-btn'
    $null = Wait-AurigaControl $Trial '新建项目会话' 'aw-modal-content'
    $Trial.InteractionMs = $Trial.Started.ElapsedMilliseconds
    Set-AurigaInput $Trial 'aw-modal-input' $Title
    Set-AurigaInput $Trial 'aw-modal-input is-mono' $Trial.Run.Workspace
    $entry = if ($Driver -eq 'agy') { 'Antigravity' } else { 'Codex' }
    # 配置返回后列表可能整体换行。只重新定位这个本地单选项，先查结果，再决定是否仍需选择。
    for ($attempt=0; $attempt -lt 2; $attempt++) {
        $chip = Wait-AurigaControl $Trial $entry 'aw-modal-chip*'
        try {
            if ($chip.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Invalid driver selector' }
            if ($chip.Current.ClassName -ceq 'aw-modal-chip is-active') { break }
            if ($chip.Current.ClassName -cne 'aw-modal-chip') { throw 'Ambiguous driver state' }
            $chip.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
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

function Select-AurigaConversation($Trial,[string]$Title) {
    # 初始化时工作台可能已经选中此会话，同时替换侧栏行。先看实际标题。
    # 只允许重新定位导航按钮。发送、审批、停止等命令不能按此方式重试。
    $match = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Title)
    for ($attempt=0; $attempt -lt 2; $attempt++) {
        $active = @($Trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$match) |
            Where-Object { $_.Current.ClassName -ceq 'conv-title' -and !$_.Current.IsOffscreen })
        if ($active.Count -eq 1) { return }
        $row = Wait-AurigaControl $Trial "*$Title*" 'aw-thread-select-btn'
        if ($row.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Missing navigation button' }
        try {
            $row.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            break
        } catch {
            if ($attempt -gt 0 -or $Trial.App.WaitForExit(100)) { throw 'Session selection unavailable' }
        }
    }
    $null = Wait-AurigaControl $Trial $Title 'conv-title'
}

function Send-AurigaSyntheticPrompt($Trial,[ValidateSet('acp-hold','acp-approval','acp-resume','codex-a','codex-b','codex-resume')][string]$Label) {
    Set-AurigaInput $Trial 'awc-textarea' "npkg-$Label"
    Invoke-AurigaButton $Trial '发送' 'awc-btn awc-btn-primary'
}

function Close-AurigaBusyWindow($Trial) {
    $app = $Trial.App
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
    if ($app.HasExited -or !$app.CloseMainWindow()) { throw 'Cancelled close did not leave a usable window' }
    $null = Wait-AurigaControl $Trial '后台仍有活跃任务或待决审批' 'kobalte-dialog-title'
    Invoke-AurigaButton $Trial '仍要关闭窗口' 'desktop-button*'
    if (!$app.WaitForExit(8000) -or $app.ExitCode) { throw 'Confirmed close failed' }
    $app.Dispose()
    $Trial.App = $null
    $Trial.UI = $null
}

function Close-AurigaIdleWindow($Trial) {
    $app = $Trial.App
    if (!$app.CloseMainWindow() -or !$app.WaitForExit(8000) -or $app.ExitCode) { throw 'Idle close failed' }
    $app.Dispose()
    $Trial.App = $null
    $Trial.UI = $null
}
