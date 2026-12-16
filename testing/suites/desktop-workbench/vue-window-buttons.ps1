# 只在 -Mode Lifecycle -WindowButtons 的受控候选中加载。只读原窗口的身份、状态和 DPI。
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class VueWindowInfo {
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    public static extern uint GetDpiForWindow(IntPtr window);
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    public static extern bool IsWindow(IntPtr window);
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    public static extern bool IsIconic(IntPtr window);
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    public static extern bool IsWindowVisible(IntPtr window);
}
'@

function Assert-VueWindowIdentity($Target,[switch]$NativeOnly) {
  if (![object]::ReferenceEquals($app,$Target.Process)) { throw 'desktop process replaced' }
  $app.Refresh()
  [uint32]$owner=0
  $thread=[VueWindowInfo]::GetWindowThreadProcessId($Target.Handle,[ref]$owner)
  if ($app.HasExited -or $app.Id -ne $Target.ProcessId -or ![VueWindowInfo]::IsWindow($Target.Handle) -or
      !$thread -or $thread -ne $Target.ThreadId -or $owner -ne $Target.ProcessId) {
    throw 'original window or owning thread changed'
  }
  # 主窗口枚举依赖可见性。离屏阶段固定原 HWND 和创建线程，绝不切换到枚举出的其他窗口。
  if ($NativeOnly) { return }
  $current=$Target.Root.Current
  if ($app.MainWindowHandle -ne $Target.Handle -or [VueWindowInfo]::IsIconic($Target.Handle) -or
      ![VueWindowInfo]::IsWindowVisible($Target.Handle) -or
      $current.ProcessId -ne $Target.ProcessId -or $current.NativeWindowHandle -ne $Target.Handle.ToInt64()) {
    Write-Host "TRACE window mainMatch=$($app.MainWindowHandle -eq $Target.Handle) pidMatch=$($current.ProcessId -eq $Target.ProcessId) hwndMatch=$($current.NativeWindowHandle -eq $Target.Handle.ToInt64())"
    throw 'candidate window changed'
  }
}

function Assert-VueWindowLayout($Target,$Document,$Group,$Buttons) {
  $dpi=[VueWindowInfo]::GetDpiForWindow($Target.Handle)
  if (!$dpi) { throw 'window DPI unavailable' }
  $scale=$dpi/96.0
  $page=$Document.Current.BoundingRectangle
  $dock=$Group.Current.BoundingRectangle
  # UIA 返回屏幕物理像素。以 WebView 文档边缘为基准，排除外窗边框。两个边界分别取整时允许相差 2 个物理像素。
  $tolerance=2
  Write-Host "TRACE window state=$($Target.Pattern.Current.WindowVisualState) dpi=$dpi width=$($dock.Width) rightGap=$($page.Right-$dock.Right) topGap=$($dock.Top-$page.Top)"
  if ($page.IsEmpty -or $dock.IsEmpty -or $page.Width -le $dock.Width -or $page.Height -le $dock.Height -or
      [Math]::Abs($page.Right-$dock.Right) -gt $tolerance -or [Math]::Abs($page.Top-$dock.Top) -gt $tolerance -or
      [Math]::Abs($dock.Width-102*$scale) -gt $tolerance) { throw 'incorrect upper right window control area' }
  $previous=$dock.Left
  for ($i=0;$i -lt 3;$i++) {
    $box=$Buttons[$i].Current.BoundingRectangle
    # WindowControls.vue 规定左留 10、按钮 26、间隔 3、右留 8 CSS 像素，三键按行居中。
    if ($box.IsEmpty -or $box.Left -le $previous -or $box.Right -ge $dock.Right -or
        $box.Top -lt $dock.Top -or $box.Bottom -gt $dock.Bottom -or
        [Math]::Abs($box.Width-26*$scale) -gt $tolerance -or [Math]::Abs($box.Height-26*$scale) -gt $tolerance -or
        [Math]::Abs($box.Left-$dock.Left-(10+29*$i)*$scale) -gt $tolerance -or
        [Math]::Abs($box.Top-$dock.Top-($dock.Height-$box.Height)/2) -gt $tolerance) {
      throw 'incorrect window button layout'
    }
    $previous=$box.Right
  }
}

function Wait-VueWindowButtons($Target,[string]$State) {
  $scope=[Windows.Automation.TreeScope]::Descendants
  $type=[Windows.Automation.AutomationElement]::ControlTypeProperty
  $document=[Windows.Automation.PropertyCondition]::new($type,[Windows.Automation.ControlType]::Document)
  $group=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'窗口控制')
  $button=[Windows.Automation.PropertyCondition]::new($type,[Windows.Automation.ControlType]::Button)
  $middle=if ($State -eq 'Maximized') { '还原窗口' } else { '最大化窗口' }
  $names=@('最小化窗口',$middle,'关闭窗口')
  $clock=[Diagnostics.Stopwatch]::StartNew()
  do {
    Start-Sleep -Milliseconds 200
    Assert-VueWindowIdentity $Target -NativeOnly
    if ([VueWindowInfo]::IsIconic($Target.Handle) -or ![VueWindowInfo]::IsWindowVisible($Target.Handle)) {
      $actual='Offscreen'
      continue
    }
    $actual=$Target.Pattern.Current.WindowVisualState.ToString()
    if ($actual -ne $State) { continue }
    Assert-VueWindowIdentity $Target
    try {
      $pages=@($Target.Root.FindAll($scope,$document) | Where-Object { !$_.Current.IsOffscreen })
      if ($pages.Count -ne 1) { continue }
      $groups=@($pages[0].FindAll($scope,$group) | Where-Object {
        !$_.Current.IsOffscreen -and $_.Current.ControlType -eq [Windows.Automation.ControlType]::Group
      })
      if ($groups.Count -ne 1) { continue }
      $actions=@($groups[0].FindAll($scope,$button))
      if ($actions.Count -ne 3) { continue }
      $found=@{}
      for ($i=0;$i -lt 3;$i++) {
        $current=$actions[$i].Current
        if (!$current.IsEnabled -or $current.IsOffscreen -or $current.Name -cne $names[$i]) { break }
        $found[$names[$i]]=$actions[$i]
      }
      if ($found.Count -ne 3) { continue }
      Assert-VueWindowIdentity $Target
      Assert-VueWindowLayout $Target $pages[0] $groups[0] $actions
      return $found
    } catch [Windows.Automation.ElementNotAvailableException] {
      # 尺寸切换时 WebView 可重建子树。仅在已核实身份的同一窗口下重新取控件，不重发动作。
    }
  } while ($clock.Elapsed.TotalSeconds -lt 10)
  Write-Host "TRACE window expected=$State actual=$actual"
  throw 'native window state or Vue buttons unavailable'
}

function Invoke-VueWindowButton($Target,[string]$Before,[string]$Name) {
  $buttons=Wait-VueWindowButtons $Target $Before
  $invoke=$buttons[$Name].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
  Assert-VueWindowIdentity $Target
  if ($Target.Pattern.Current.WindowVisualState.ToString() -ne $Before) { throw 'window changed before action' }
  $invoke.Invoke()
}

function Wait-VueWindowMinimized($Target) {
  $clock=[Diagnostics.Stopwatch]::StartNew()
  do {
    Start-Sleep -Milliseconds 200
    Assert-VueWindowIdentity $Target -NativeOnly
    $iconic=[VueWindowInfo]::IsIconic($Target.Handle)
    try { $state=$Target.Pattern.Current.WindowVisualState.ToString() }
    catch [Windows.Automation.ElementNotAvailableException] { $state='Unavailable' }
    if ($iconic -and $state -eq 'Minimized') { break }
  } while ($clock.Elapsed.TotalSeconds -lt 10)
  $main=$app.MainWindowHandle
  Write-Host "TRACE window state=$state iconic=$iconic visible=$([VueWindowInfo]::IsWindowVisible($Target.Handle)) mainZero=$($main -eq [IntPtr]::Zero) mainMatch=$($main -eq $Target.Handle)"
  try {
    $current=$Target.Root.Current
    Write-Host "TRACE window uiaPidMatch=$($current.ProcessId -eq $Target.ProcessId) uiaHwndMatch=$($current.NativeWindowHandle -eq $Target.Handle.ToInt64())"
  } catch [Windows.Automation.ElementNotAvailableException] { Write-Host 'TRACE window UIA root unavailable while offscreen' }
  if (!$iconic -or $state -ne 'Minimized') { throw 'same native window did not minimize' }
}

function Restore-VueWindowForCleanup($Target) {
  # 仅异常路径。即使原 UIA 子树已失效，也只从绑定的同一 PID、线程和 HWND 取回可见窗口供有序清理。
  Assert-VueWindowIdentity $Target -NativeOnly
  if (![VueWindowInfo]::IsIconic($Target.Handle) -and [VueWindowInfo]::IsWindowVisible($Target.Handle)) { return }
  $root=[Windows.Automation.AutomationElement]::FromHandle($Target.Handle)
  $pattern=$root.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern)
  Assert-VueWindowIdentity $Target -NativeOnly
  $pattern.SetWindowVisualState([Windows.Automation.WindowVisualState]::Normal)
  $clock=[Diagnostics.Stopwatch]::StartNew()
  do {
    Start-Sleep -Milliseconds 200
    Assert-VueWindowIdentity $Target -NativeOnly
    if (![VueWindowInfo]::IsIconic($Target.Handle) -and [VueWindowInfo]::IsWindowVisible($Target.Handle) -and
        $app.MainWindowHandle -eq $Target.Handle) {
      Write-Host 'TRACE original window restored for cleanup'
      return
    }
  } while ($clock.Elapsed.TotalSeconds -lt 5)
  throw 'original window unavailable for cleanup'
}

function Test-VueWindowButtons {
  if (!$WindowButtons -or $Mode -ne 'Lifecycle' -or $version -ne 'Candidate' -or $RealCodex) {
    throw 'window checks require the controlled candidate'
  }
  Assert-TestDaemon
  $app.Refresh()
  $handle=$app.MainWindowHandle
  if ($app.HasExited -or $handle -eq [IntPtr]::Zero) { throw 'missing desktop window' }
  [uint32]$owner=0
  $thread=[VueWindowInfo]::GetWindowThreadProcessId($handle,[ref]$owner)
  if (!$thread -or $owner -ne $app.Id) { throw 'desktop window owner mismatch' }
  $root=[Windows.Automation.AutomationElement]::FromHandle($handle)
  $target=@{
    Process=$app; ProcessId=$app.Id; ThreadId=$thread; Handle=$handle; Root=$root
    Pattern=$root.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern)
  }
  Assert-VueWindowIdentity $target
  if ($target.Pattern.Current.WindowVisualState -eq [Windows.Automation.WindowVisualState]::Normal) {
    Invoke-VueWindowButton $target 'Normal' '最大化窗口'
  }
  $script:step='window-restore'
  Invoke-VueWindowButton $target 'Maximized' '还原窗口'
  $script:step='window-maximize'
  Invoke-VueWindowButton $target 'Normal' '最大化窗口'
  $script:step='window-minimize'
  $recovered=$false
  try {
    Invoke-VueWindowButton $target 'Maximized' '最小化窗口'
    Wait-VueWindowMinimized $target
    $script:step='window-recover'
    Assert-VueWindowIdentity $target -NativeOnly
    $target.Pattern.SetWindowVisualState([Windows.Automation.WindowVisualState]::Maximized)
    $null=Wait-VueWindowButtons $target 'Maximized'
    $recovered=$true
  } finally {
    if (!$recovered) {
      try { Restore-VueWindowForCleanup $target } catch { Write-Host 'TRACE original window cleanup recovery failed' }
    }
  }
  Assert-TestDaemon
  Write-Host 'PASS same candidate window restored, maximized, minimized and recovered with 102 CSS px controls'
  return $target
}
