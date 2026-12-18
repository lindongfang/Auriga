# 由 vue-upgrade.ps1 -Mode Loop 调用，桌面与节点使用真实独立程序，驱动只收发合成数据。
function Test-NativeLoop {
  if ($RealCodex -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'approval_suspend') { throw 'mock only' }
  Assert-Driver
  Write-Host 'PASS candidate window, standalone node, mock driver, cold history'
  foreach ($file in 'demo.ts','large.ts') {
    $script:step="file-$file"
    Press-Button '文件'
    Press-Button $file
    $null=Find-Control '新版第 1 行'
    if ($file -eq 'large.ts') { $null=Find-Control '下一页' 'Button' }
    Press-Button '关闭协作区'
    Write-Host "PASS native read $file"
  }
  $script:step='plan'
  Press-Button '任务'
  $null=Find-Marker '暂无任务'
  Press-Button '关闭协作区'
  Write-Host 'PASS task view'
  Request-SyntheticApproval 'approval check' '允许本次' '已裁决 · 允许本次'
  $script:step='unfollow'
  Press-Button '工作区详情'
  Press-Button '停止跟随'
  $null=Find-Control '跟随' 'Button'
  Press-Button '工作区详情'
  Write-Host 'PASS approve once, unfollow'
  $script:step='reopen'
  Press-Button '返回列表'
  Press-Button $second
  $null=Find-Marker 'resumed-after-approval'
  Assert-Driver
  Write-Host 'PASS reopened history'
  $script:step='interrupt'
  Set-Field '消息正文' 'interrupt check'
  Press-Button '发送'
  $null=Find-Control '允许本次' 'Button'
  Assert-Driver
  Press-Button '停止'
  Wait-Editable
  if (Read-Controls | Where-Object { $_.Current.Name -eq '允许本次' -and $_.Current.IsEnabled }) {
    throw 'approval still active'
  }
  Write-Host 'PASS interrupt and ready'
}

function Test-OldSubscription([int]$Page,[int]$Expected) {
  Press-Button 'R02-key'
  $null=Find-Control '关闭设置' 'Button'
  if (@(Read-Controls | Where-Object { $_.Current.Name -eq '关闭设置' }).Count -ne 1) { throw 'settings shortcut' }
  Press-Button '关闭设置'
  $null=Find-Control '取消本轮' 'Button'
  if (!$app.CloseMainWindow()) { throw 'close request failed' }
  $null=Find-Control '确认关闭窗口'
  if (@(Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭' }).Count -ne 1) { throw 'expected one guard' }
  Press-Button '取消'
  $null=Find-Control '取消本轮' 'Button'
  if ($Page -eq 10) {
    # 先让新旧两页的会话订阅同时收到真实裁决及结束，再放行旧标识退订。
    Press-Button '允许本次'
    $null=Find-Marker 'resumed-after-approval'
    Wait-Editable
    if ($Expected -eq 4) {
      Complete-VueConcurrent
      Press-Button '返回列表'
      Press-Button $second
      $null=Find-Marker 'resumed-after-approval'
    }
  }
  Press-Button 'R02-release'
  $stats=Find-Marker 'R02-prior' 'Button' 30
  if ($stats.Current.Name -notmatch '^R02-prior (?:\d+ ){12}\d+$') { throw 'bad overlap result' }
  $values=@($stats.Current.Name.Split(' ')[1..13] | ForEach-Object { [int]$_ })
  $delayed=if ($Page -and $Page % 2 -eq 0) { $Expected } else { 0 }
  Write-Host "TRACE old page=$Page occupied=$($values[1]) live=$($values[2]) listeners=$($values[3]) guards=$($values[4]) unsubs=$($values[5]) stops=$($values[6]) delayed=$($values[7]) released=$($values[8]) old_frames=$($values[9]) errors=$($values[10]) old_deltas=$($values[11]) current_deltas=$($values[12])"
  if ($values[0] -ne $Page -or $values[1] -ne ($Expected+$delayed) -or $values[2] -ne $Expected -or
      $values[3] -ne 5 -or $values[4] -ne 1 -or $values[5] -ne ($Expected*[int]($Page -gt 0)) -or
      $values[6] -ne (5*[int]($Page -gt 0)) -or $values[7] -ne $delayed -or $values[8] -ne $delayed -or
      ($Page -eq 10 -and $values[9] -lt 1) -or $values[10] -ne 0) { throw 'incorrect release or listener count' }
}

function Test-Refresh([switch]$Handover,[switch]$Concurrent) {
  $base=if ($Concurrent) { 4 } else { 3 }
  $script:step='pending-before-refresh'
  if ($Concurrent) {
    # 冷建后，驱动可以到首条消息才出现。发送前核对隔离根及固定程序，已有进程仍必须同源。
    Assert-TestDaemon
    Assert-Artifact Driver $driver
    if ($sourceKind -ne 'mock' -or $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or
        $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'approval_suspend' -or
        $childEnv.CODEX_HOME -ne (Join-Path $dir 'codex')) { throw 'dedicated mock required' }
    if (@(Get-TestDrivers).Count) { Assert-Driver }
  } else { Assert-Driver }
  Set-Field '消息正文' 'refresh check'
  Press-Button '发送'
  $null=Find-Control '取消本轮' 'Button' 30
  Assert-Driver
  if ($Concurrent) { Start-VueConcurrent }
  $invalid=$false
  for ($i=0; $i -le 10; $i++) {
    $script:step="refresh-$i"
    if ($i) {
      Press-Button 'R02-next'
      $null=Find-Control 'R02-measure' 'Button' 20
      if (!$Concurrent) { Press-Button $second }
    }
    if ($Concurrent) { Confirm-VueConcurrent $i }
    $null=Find-Control '取消本轮' 'Button' 25
    Assert-Driver
    $choices=@(Read-Controls | Where-Object { $_.Current.Name -eq '取消本轮' -and $_.Current.IsEnabled })
    if ($choices.Count -ne 1) { throw 'duplicate approval' }
    if ($Handover) { Test-OldSubscription $i $base }
    Press-Button 'R02-measure'
    $result=Find-Marker 'R02-done' 'Button' 20
    if ($result.Current.Name -notmatch '^R02-done (\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)$') {
      throw 'bad measurement'
    }
    $row=$Matches
    if ($Handover) {
      $route=(Find-Marker 'R02-route' 'Button' 20).Current.Name
      if ($route -notmatch '^R02-route (?:\d+ ){9}\d+$') { throw 'bad route result' }
      $routing=@($route.Split(' ')[1..10] | ForEach-Object { [int]$_ })
      Write-Host "TRACE route page=$($routing[0]) raw=$($routing[1]) issued=$($routing[2]) direct=$($routing[3]) bridged=$($routing[4]) active_frames=$($routing[5]) delivered=$($routing[6]) stale=$($routing[7]) errors=$($routing[8]) boundary=$($routing[9])"
      if ($routing[0] -ne $i -or $routing[2] -ne 1 -or $routing[5] -lt 1 -or $routing[5] -ne $routing[6] -or
          $routing[7] -ne 0 -or $routing[8] -ne 0 -or $routing[9] -lt 1) { $invalid=$true }
    }
    Write-Host "TRACE page=$($row[1]) active=$($row[2]) free=$($row[3]) released=$($row[4]) valid=$($row[5]) pagehide=$($row[6]) scopes=$($row[7]) duplicate=$($row[8])"
    if ([int]$row[1] -ne $i -or [int]$row[2] -ne $base -or [int]$row[3] -ne (16-$base) -or
        [int]$row[3] -ne [int]$row[4] -or $row[5] -ne '1' -or [int]$row[6] -ne $i) { $invalid=$true }
  }
  if ($invalid) { throw 'refresh counts changed' }
  $script:step='resume-after-refresh'
  Assert-Driver
  if (!$Handover) { Press-Button '允许本次' }
  $null=Find-Marker 'resumed-after-approval'
  Wait-Editable
  if ($Concurrent -and !$Handover) { Complete-VueConcurrent }
  Write-Host 'PASS refresh ten times and continue approval on same processes'
}
