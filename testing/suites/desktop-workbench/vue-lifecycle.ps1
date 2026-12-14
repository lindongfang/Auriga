# 由 vue-upgrade.ps1 -Lifecycle 调用。仅操作本次隔离目录中的桌面和宿主。
function Test-WorkspacePicker {
  $name='验收 workspace'
  $child=Join-Path $workspace $name
  $null=New-Item -ItemType Directory -Path (Join-Path $workspace 'existing')
  Press-Button '浏览文件夹'
  $null=Find-Control '选中 · existing' 'Button'
  Press-Button '新建文件夹'
  Set-Field '文件夹名称' 'existing'
  Press-Button '创建'
  $null=Find-Marker '同名文件或文件夹'
  Set-Field '文件夹名称' $name
  Press-Button '创建'
  $null=Find-Control "选中 · $name" 'Button'
  if (!(Test-Path -LiteralPath $child -PathType Container)) { throw 'new folder not on disk' }
  Press-Button '进入目录'
  $null=Find-Marker '暂无子目录'
  Press-Button '选择当前目录'
  $value=[System.Windows.Automation.ValuePattern]::Pattern
  $path=(Find-Control '工作目录' 'Edit').GetCurrentPattern($value).Current.Value
  $label=(Find-Control '会话标题' 'Edit').GetCurrentPattern($value).Current.Value
  if ($path -ne $child -or $label -cne $second) { throw 'incorrect new session fields' }
  Write-Host 'PASS duplicate rejected, folder created, path and title preserved'
}

function Get-TestDaemon {
  Get-CimInstance Win32_Process -Filter "Name='auri.exe'" | Where-Object {
    $_.ExecutablePath -eq (Join-Path $bin 'auri.exe' | Convert-Path) -and $_.CommandLine -like "*$dir*"
  }
}

function Request-Guard {
  Set-Field '消息正文' 'approval check'
  Press-Button '发送'
  $null=Find-Control '取消本轮' 'Button' 30
  Assert-Driver
  if (!$app.CloseMainWindow()) { throw 'close request failed' }
  $null=Find-Control '确认关闭窗口'
  $null=Find-Control '当前有 1 项运行中的任务，1 项待审批。'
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
  $first=@(Get-TestDaemon)
  if ($first.Count -ne 1) { throw 'missing isolated host' }
  Request-Guard
  Press-Button '取消'
  $null=Find-Control '取消本轮' 'Button'
  Assert-Driver
  Press-Button '取消本轮'
  $null=Find-Marker '已取消'
  $null=Find-Marker 'resumed-after-approval'
  Write-Host 'PASS cancelled close preserved the pending approval'
  Press-Button '返回列表'
  Press-Button '返回摘要'
  Press-Button '设置'
  Test-LocalGateway
  Press-Button '节点连接'
  Press-Button '停止本机宿主'
  Press-Button '取消'
  Assert-Driver
  Press-Button '停止本机宿主'
  Press-Button '确认停机'
  $null=Find-Control '重新连接宿主' 'Button' 30
  $deadline=[DateTime]::UtcNow.AddSeconds(15)
  while ((Get-TestDaemon) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 400 }
  if ((Get-TestDaemon) -or (Get-Process -Id $script:driverId -ErrorAction SilentlyContinue)) {
    throw 'old host or driver still running'
  }
  Write-Host 'PASS explicit stop and actual disconnect'
  $script:driverId=$null
  Press-Button '重新连接宿主'
  $null=Find-Control '管理会话' 'Button' 30
  $next=@(Get-TestDaemon)
  if ($next.Count -ne 1 -or $next[0].ProcessId -eq $first[0].ProcessId) { throw 'missing replacement host' }
  Press-Button '管理会话'
  Press-Button $second
  $null=Find-Marker 'resumed-after-approval'
  if (Get-CimInstance Win32_Process -Filter "Name='$(Split-Path $driver -Leaf)'" |
      Where-Object { $_.ParentProcessId -eq $next[0].ProcessId -and $_.ExecutablePath -eq $driver }) {
    throw 'browsing history started a driver'
  }
  Write-Host 'PASS reconnect and persisted history without starting driver'
  Request-Guard
  Press-Button '确认关闭'
  if (!$app.WaitForExit(15000)) { throw 'confirmed close failed' }
  $remaining=@(Get-TestDaemon)
  if ($remaining.Count -ne 1 -or $remaining[0].ProcessId -ne $next[0].ProcessId) {
    throw 'confirmed close stopped the host'
  }
  Write-Host 'PASS confirmed close kept host running'
}
