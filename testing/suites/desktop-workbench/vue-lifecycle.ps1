# 由 vue-upgrade.ps1 -Mode Lifecycle 调用。仅操作本次隔离目录中的桌面和宿主。
function Test-WorkspacePicker {
  $script:step='folder-picker'
  $name='验收 workspace'
  $child=Join-Path $workspace $name
  $null=New-Item -ItemType Directory -Path (Join-Path $workspace 'existing')
  Press-Button '浏览文件夹'
  $null=Find-Control 'existing' 'Button'
  Press-Button '新建文件夹'
  Set-Field '文件夹名称' 'existing'
  Press-Button '创建'
  $null=Find-Marker '同名文件或文件夹'
  Set-Field '文件夹名称' $name
  Press-Button '创建'
  $null=Find-Control $name 'Button'
  if (!(Test-Path -LiteralPath $child -PathType Container)) { throw 'new folder not on disk' }
  Press-Button '进入目录'
  $null=Find-Marker '无子目录，可直接选中当前目录'
  Press-Button '选中'
  $value=[System.Windows.Automation.ValuePattern]::Pattern
  $path=(Find-Control '工作目录' 'Edit').GetCurrentPattern($value).Current.Value
  $label=(Find-Control '会话标题' 'Edit').GetCurrentPattern($value).Current.Value
  if ($path -ne $child -or $label -cne $second) { throw 'incorrect new session fields' }
  Write-Host 'PASS duplicate rejected, folder created, path and title preserved'
}

function Request-Guard($WindowTarget=$null) {
  Set-Field '消息正文' 'approval check'
  Press-Button '发送'
  $null=Find-Control '取消本轮' 'Button' 30
  Assert-Driver
  if ($WindowTarget) {
    Invoke-VueWindowButton $WindowTarget 'Maximized' '关闭窗口'
  } elseif (!$app.CloseMainWindow()) { throw 'close request failed' }
  $null=Find-Control '确认关闭窗口'
  $null=Find-Control '当前有 1 项运行中的任务，1 项待审批。'
  if ($WindowTarget) { Assert-VueWindowIdentity $WindowTarget }
  $dialogs=@(Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭' })
  if ($dialogs.Count -ne 1) { throw 'expected one close action' }
}

function Test-LocalGateway {
  # 仅申请回环地址的临时端口，不读写系统剪贴板。
  $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
  try {
    $listener.Start()
    $address=$listener.LocalEndpoint.ToString()
  } finally { $listener.Stop() }
  Press-Button '网关服务'
  $null=Find-Control '开启网关' 'Button'
  Set-Field '监听地址' $address
  Press-Button '开启网关'
  $null=Find-Marker $address
  Press-Button '取消'
  Press-Button '开启网关'
  $null=Find-Marker $address
  Press-Button '确认开启'
  $null=Find-Marker "监听地址 $address"
  Press-Button '生成配对码'
  $null=Find-Control '复制配对码' 'Button'
  $null=Find-Marker '剩余'
  Press-Button '关闭网关'
  Press-Button '确认关闭'
  $null=Find-Control '开启网关' 'Button'
  if (Read-Controls | Where-Object { $_.Current.Name -eq '复制配对码' }) { throw 'stale pairing action' }
  Press-Button '信任设备'
  $null=Find-Marker '信任设备 · 0'
  Write-Host 'PASS loopback gateway, temporary pairing window and shutdown'
}


function Test-WindowLifecycle {
  $windowTarget=$null
  if ($WindowButtons) {
    $script:step='window-controls'
    . "$PSScriptRoot/vue-window-buttons.ps1"
    $windowTarget=Test-VueWindowButtons
  }
  $script:step='cancel-close'
  Request-Guard $windowTarget
  Press-Button '取消'
  $null=Find-Control '取消本轮' 'Button'
  if ($windowTarget) {
    Assert-VueWindowIdentity $windowTarget
    if (Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭' }) { throw 'close dialog remained after cancel' }
  }
  Assert-Driver
  Press-Button '取消本轮'
  $null=Find-Marker '已取消'
  $null=Find-Marker 'resumed-after-approval'
  Wait-Editable
  Write-Host 'PASS cancelled close preserved pending approval'

  $script:step='close-and-reattach'
  Request-Guard $windowTarget
  Press-Button '确认关闭'
  if (!$app.WaitForExit(15000)) { throw 'confirmed close failed' }
  Assert-Driver
  $app.Dispose()
  $script:app=$null
  Start-FixtureWindow
  Press-Button $second
  $null=Find-Control '取消本轮' 'Button' 30
  $null=Find-Marker '已取消'
  Assert-Driver
  Press-Button '取消本轮'
  Wait-Editable
  if (Read-Controls | Where-Object { $_.Current.Name -eq '取消本轮' }) { throw 'approval still active' }
  Write-Host 'PASS reattached to the same node and driver with the pending task'

  $script:step='idle-stop'
  Press-Button '返回列表'
  Press-Button '设置'
  if ($LocalGateway) { Test-LocalGateway }
  Press-Button '节点连接'
  Press-Button '停止本机宿主'
  Press-Button '取消'
  Assert-Driver
  Press-Button '停止本机宿主'
  Press-Button '确认停机'
  $null=Find-Control '重新连接宿主' 'Button' 30
  if (!$script:daemon.WaitForExit(15000) -or !$script:driverProcess.WaitForExit(15000) -or @(Get-TestDaemon).Count) {
    throw 'old node or driver still running'
  }
  $script:driverProcess.Dispose()
  $script:driverProcess=$null
  $script:daemon.Dispose()
  $script:daemon=$null
  $script:step='manual-reconnect'
  Press-Button '重新连接宿主'
  $null=Find-Control '新建会话' 'Button' 30
  Assert-TestDaemon
  Press-Button $second
  $null=Find-Marker 'resumed-after-approval'
  if (@(Get-TestDrivers).Count) { throw 'browsing history started a driver' }
  Write-Host 'PASS explicit stop, manual reconnect and history browsing without a new driver'
}
