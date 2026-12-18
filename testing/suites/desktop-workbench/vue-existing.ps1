# IVS-016。调用方只传同一对程序，两个模式各自从空白合成根开始。
function Get-LocalDigest([string]$Value) {
  return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Value))).ToLowerInvariant()
}

# 每次启动均以真实主窗句柄和本轮同用户节点核实锁、端点、身份及制品，含 Paste 热附着。
function Assert-LocalWindow {
  Assert-AurigaTestChild $app "$bin\auri-desktop.exe" $app.StartTime.ToFileTimeUtc()
  Assert-AurigaTestChild $daemon "$bin\auri.exe" $daemon.StartTime.ToFileTimeUtc()
  $window=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
  if ($window.Current.ProcessId -ne $app.Id -or [AurigaChecks.TestEndpoint]::Peer($data) -ne $daemon.Id -or
      !(Test-AurigaDataLock (Join-Path $data 'host.lock'))) { throw 'local owner mismatch' }
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('status','--json')+$cliArgs) -Capture
  $status=$raw | ConvertFrom-Json -AsHashtable
  if (!$status.nodeId -or $status.remoteGatewayEnabled -ne $false -or $status.identityFingerprint -notmatch '^[a-f0-9]{64}$') {
    throw 'unexpected local node'
  }
  $current=@{owner=Get-LocalDigest $status.nodeId;fingerprint=Get-LocalDigest $status.identityFingerprint}
  if (!$script:localHostProof) { $script:localHostProof=$current }
  if ($current.owner -cne $script:localHostProof.owner -or $current.fingerprint -cne $script:localHostProof.fingerprint) {
    throw 'changed local identity'
  }
  Write-Host "TRACE $phase main=1 owner=1 locked=1"
}

function Get-ConfigStamp {
  $path=Join-Path $data 'harness-config.json'
  if (!(Test-Path -LiteralPath $path)) { return 'absent' }
  Assert-PlainPath $path
  return (Get-FileHash -LiteralPath $path).Hash + (Get-Item -LiteralPath $path).LastWriteTimeUtc.Ticks
}

function Get-DriverStamp {
  $file=$childEnv.AURIGA_MOCK_CODEX_PID_FILE
  Assert-PlainPath $file
  Assert-PlainPath $script:wire
  return (Get-FileHash -LiteralPath $script:wire).Hash + (Get-FileHash -LiteralPath $file).Hash +
    (Get-Item -LiteralPath $file).LastWriteTimeUtc.Ticks
}

function Assert-BrowseOnly {
  Assert-TestDaemon
  if (@(Get-TestDrivers).Count -or (Get-DriverStamp) -cne $originalWire) { throw 'unexpected cold driver activity' }
}

function Test-ReadingWidth([string]$Value, [switch]$Change) {
  Press-Button '设置'
  Press-Button '外观'
  if ($Change) { Press-Button $Value }
  Assert-Selected $Value
  Press-Button '节点连接'
  $null=Find-Control '停止本机宿主' 'Button'
  Press-Button '关闭设置'
}

function Test-RecentFolder {
  # 显式打开创建表单才允许按需列模型，不提交表单。
  Press-Button '新建会话'
  $summary=Find-Control '最近工作目录'
  $summary.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  $null=Find-Control $workspace 'Button'
  $controls=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name -eq $workspace
  })
  if ($controls.Count -ne 1) { throw 'missing or duplicate recent directory' }
  $controls[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Assert-Field '工作目录' $workspace
  $null=Find-Control 'Codex' 'Button'
  Press-Button '取消'
}

function Test-FreshWindow {
  if ($phase -eq 'fresh') {
    $script:step='fresh-defaults'
    $null=Find-Control '暂无会话'
    Assert-Selected '目录'
    Test-ReadingWidth '780 px'
    if (@(Get-TestDrivers).Count -or (Test-Path -LiteralPath $childEnv.AURIGA_MOCK_CODEX_PID_FILE) -or
        (Test-Path -LiteralPath $script:wire)) { throw 'unexpected startup traffic' }
    $script:step='fresh-write'
    New-CandidateSession
    Press-Button $second
    $null=Find-Control '暂无历史消息'
    Set-Field '消息正文' 'CandidateRound'
    Assert-Driver
    Press-Button '发送'
    $null=Find-Marker 'ok-pid='
    Wait-Editable
    Press-Button '返回列表'
    $script:step='fresh-preferences'
    Press-Button '会话'
    Assert-Selected '会话'
    Test-ReadingWidth '720 px' -Change
  } elseif ($phase -eq 'reopen') {
    $script:step='reopen-preferences'
    Assert-Selected '会话'
    Test-ReadingWidth '720 px'
    $script:step='reopen-history'
    Press-Button $second
    $null=Find-Marker 'CandidateRound'
    $null=Find-Marker 'ok-pid='
    Press-Button '返回列表'
    Assert-BrowseOnly
  } else { throw 'unknown fresh phase' }
  $script:step='recent-folder'
  Test-RecentFolder
  Write-Host "PASS $phase preferences=3 owner=1"
}

function Get-PasteSent {
  Press-Button 'QA Paste inspect'
  $status=Find-Marker 'QA Paste sent ' 'Button'
  if ($status.Current.Name -cnotmatch '^QA Paste sent ([a-f0-9]{64})$') { throw 'missing paste receipt' }
  return $Matches[1]
}

function Test-PasteCold {
  $script:step='paste-cold-history'
  Assert-BrowseOnly
  Press-Button $second
  $null=Find-Marker '已附加 1 个附件'
  $null=Find-Marker 'Check image'
  $null=Find-Marker 'ok-pid='
  Press-Button 'QA Paste inspect'
  # 先以主窗实际收到的节点和历史页核对同一会话及代次，再经本轮主窗 UIA 交接三个 ID。
  $null=Find-Control "QA Paste ready $($before.opened)" 'Button'
  Assert-LocalWindow
  Assert-BrowseOnly
  $script:step='paste-cold-read'
  Set-Field 'QA Paste ids' ($before.ids -join ',')
  Press-Button 'QA Paste read'
  $null=Find-Control 'QA Paste verified 3' 'Button' 55
  Assert-BrowseOnly
  Write-Host 'PASS Paste cold local_owner=1 history=1 reads=3 uploads=0 writes=0'
}

function Get-StoppedProof([string]$Name) {
  $script:step='verify-stop'
  if (!$app.HasExited -or $app.ExitCode -ne 0 -or !$daemon.HasExited -or $daemon.ExitCode -ne 0) {
    throw 'unclean exit'
  }
  Assert-AurigaTestOffline $data
  $path=Join-Path $data 'host.lock'
  Assert-PlainPath $path
  $guard=[IO.File]::Open($path,'Open','ReadWrite','None')
  try {
    $guard.Lock(0,1)
    Write-Host "PASS $Name stopped lock=1"
    $state=if ($Mode -eq 'Fresh') { Invoke-State upgrade @($Name) } else { Invoke-State interaction @('Paste','mock',$Name) }
    if ($state.owner -cne $script:localHostProof.owner -or $state.fingerprint -cne $script:localHostProof.fingerprint) {
      throw 'offline identity mismatch'
    }
    if ($Name -eq 'fresh') { Save-OfflineSnapshot }
    Write-Host "TRACE $Name turns=$($state.turns) requests=$($state.requests) probes=$($state.probes)"
    return $state
  } finally { $guard.Dispose() }
}

function Test-LocalSequence {
  if ($Mode -notin 'Fresh','Paste' -or $RealCodex -or $LocalGateway -or $sourceKind -ne 'mock' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $childEnv.WEBVIEW2_USER_DATA_FOLDER -ne (Join-Path $data 'webview-profile') -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or
      @(Get-ChildItem -LiteralPath $data,$logs -Force).Count) { throw 'isolated empty root required' }
  $script:localHostProof=$null
  $childEnv.AURIGA_MOCK_CODEX_PID_FILE=Join-Path $dir 'driver.pid'
  $initial=if ($Mode -eq 'Fresh') { 'fresh' } else { 'paste' }
  $again=if ($Mode -eq 'Fresh') { 'reopen' } else { 'cold' }
  Invoke-Phase $initial Candidate
  $before=Get-StoppedProof $initial
  $originalWire=Get-DriverStamp
  $originalConfig=Get-ConfigStamp
  if ($Mode -eq 'Fresh') {
    $script:step='fresh-backup'
    $cli=Join-Path $dir 'bin/Candidate/auri.exe'
    $backup=Join-Path $dir 'control.aurigabk'
    Assert-Artifact CandidateNode $cli
    Invoke-FixtureProcess $cli (@('backup','create','--output',$backup)+$cliArgs)
    Invoke-FixtureProcess $cli (@('backup','verify','--input',$backup)+$cliArgs)
    $backupHash=(Get-FileHash -LiteralPath $backup).Hash
    Write-Host "PASS fresh UI, identity, history and backup, events=$($before.count)"
  } elseif ($before.first -cne $script:firstSent -or $before.next -cne $script:nextSent -or
      $before.ids.Count -ne 3 -or $before.count -ne 9) { throw 'attachment ownership mismatch' }
  Assert-AurigaTestOffline $data
  Invoke-Phase $again Candidate
  $after=Get-StoppedProof $again
  if ((Get-ConfigStamp) -cne $originalConfig) { throw 'unexpected config write' }
  foreach ($key in 'node','archive','receipts','count','turns','opened') {
    if ($before.$key -cne $after.$key) { throw 'identity, history or business receipts changed' }
  }
  if ($Mode -eq 'Fresh') {
    if ($after.traffic -cne $before.traffic -and $after.beforeProbe -cne $before.traffic) {
      throw 'unexpected requests when reopening the recent directory form'
    }
    Assert-Artifact CandidateNode $cli
    Invoke-FixtureProcess $cli (@('backup','verify','--input',$backup)+$cliArgs)
    if ((Get-FileHash -LiteralPath $backup).Hash -cne $backupHash) { throw 'backup changed' }
    Write-Host "PASS reopen UI, identity, history and backup, events=$($after.count)"
  } else {
    if ((Get-DriverStamp) -cne $originalWire -or $before.traffic -cne $after.traffic -or
        $before.references -cne $after.references) { throw 'cold read changed references or driver' }
    Write-Host 'PASS Paste same identity, original references=3 events=9 new requests=0'
  }
}
