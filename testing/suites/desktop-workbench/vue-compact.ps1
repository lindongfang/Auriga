# IVW-023。只复用 Acp 的受控副本及 Maintenance 的账单比对，保留各自的原用例。
function Get-CompactTarget {
  $script:step='compact-target'
  if ($Mode -ne 'Compact' -or $RealCodex -or $LocalGateway -or
      !$ExpectedHashes -or $sourceKind -ne 'mock' -or $second -cne 'VueCheck' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $logs -ne (Join-Path $dir 'logs') -or
      $bin -ne (Join-Path $dir 'bin/Desktop') -or $workspace -ne (Join-Path $dir 'workspace') -or
      $driver -ne (Join-Path $dir 'bin/mock_acp_harness.exe') -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $childEnv.Contains('AURIGA_CODEX_APP_SERVER_CMD') -or $childEnv.AURIGA_MOCK_ACP_V2 -cne '1') {
    throw 'isolated ACP desktop required'
  }
  Assert-TestDaemon
  Assert-Artifact Node "$bin/auri.exe"
  Assert-Artifact Driver $driver
  $config=Join-Path $data 'harness-config.json'
  foreach ($path in $data,$logs,$workspace,$childEnv.HOME,$config) { Assert-PlainPath $path }
  $entries=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries
  if (!$entries.agy.enabled -or $entries.agy.source -cne 'declarative_acp' -or
      $entries.agy.customProgram -ne $driver -or @($entries.Values | Where-Object enabled).Count -ne 1) {
    throw 'unexpected compact fixture driver'
  }
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('status','--json')+$cliArgs) -Capture
  $status=ConvertFrom-Json -InputObject $raw -AsHashtable
  if (!$status.nodeId -or $status.remoteGatewayEnabled -ne $false -or
      $status.identityFingerprint -notmatch '^[a-f0-9]{64}$') { throw 'unexpected compact node' }
  if ($phase -eq 'compact-seed') { $script:compactNode=$status }
  if ($status.nodeId -cne $script:compactNode.nodeId -or
      $status.identityFingerprint -cne $script:compactNode.identityFingerprint) { throw 'node changed' }
  return $status
}

function Assert-CompactBill([bool]$Compacted) {
  $null=Find-Control '冷态压缩瘦身' 'Button' 45
  $stats=(Get-MaintenanceReport).storage
  # D-18：两个 tz-seg-* 仍被 raw_message 与 witness-raw_message-* 有效引用，外置与总文件字节按实保留，不得虚报清零。
  $expectedBytes=$seed.blobBytes
  Write-Host "TRACE compact eligible=$($stats.eligibleArchivedSessions) folded=$($stats.alreadyCompactedItems) offload=$($stats.blobsOffloadedTextBytes)"
  if ($stats.autoCompactEnabled -ne $false -or $stats.eligibleArchivedSessions -ne [int](!$Compacted) -or
      $stats.eligibleSettledSubagents -ne 0 -or $stats.alreadyCompactedItems -ne [int]$Compacted -or
      $stats.blobsOffloadedTextBytes -ne $expectedBytes -or $stats.blobsTotalBytes -ne $expectedBytes) {
    throw 'compact eligibility or offload mismatch'
  }
  Assert-MaintenanceBill $stats (Get-MaintenanceText)
}

function Test-CompactStorage {
  $script:step='compact-bill'
  Press-Button '设置'
  Press-Button '存储空间'
  Press-Button '刷新账单'
  if ($phase -eq 'compact-write') {
    Assert-CompactBill $false
    $script:step='compact-cancel'
    Press-Button '冷态压缩瘦身'
    $null=Find-Marker '仅折叠冷态过程，保留主对话和图像附件。折叠的过程不可恢复。'
    Press-Button '取消'
    Assert-CompactBill $false
    if ((Get-MaintenanceText).Contains('已瘦身')) { throw 'unexpected result after cancel' }
    $script:step='compact-confirm'
    Assert-TestDaemon
    Press-Button '冷态压缩瘦身'
    Press-Button '确认瘦身'
    $null=Find-Marker '已瘦身 1 个会话、0 个子代理、1 条记录。' '' 45
    # 确认后使用页面自己的刷新结果，不额外触发刷新来掩盖失败。
    Assert-CompactBill $true
    $script:step='compact-receipt'
    $text=Get-MaintenanceText
    if (!$text.Contains('已瘦身 1 个会话、0 个子代理、1 条记录。') -or
        !$text.Contains("释放逻辑空间 $(Format-MaintenanceBytes $seed.freed)，清理 0 个文件（0 B），") -or
        $text -notmatch '回收 \d+ 页，跳过 0 个活跃会话。') { throw 'unexpected compact receipt' }
    $script:step='compact-idempotent'
    Assert-TestDaemon
    Press-Button '冷态压缩瘦身'
    Press-Button '确认瘦身'
    $null=Find-Marker '已瘦身 0 个会话、0 个子代理、0 条记录。' '' 45
    Assert-CompactBill $true
    $idempotentText=Get-MaintenanceText
    if (!$idempotentText.Contains('已瘦身 0 个会话、0 个子代理、0 条记录。') -or
        !$idempotentText.Contains('释放逻辑空间 0 B，清理 0 个文件（0 B），') -or
        $idempotentText -notmatch '回收 0 页，跳过 0 个活跃会话。') { throw 'unexpected idempotent compact receipt' }
  } else {
    Assert-CompactBill $true
  }
  Press-Button '关闭设置'
}

function Test-CompactConversation([bool]$Reopened) {
  $script:step='compact-conversation'
  $null=Find-Marker 'acp029-ansi-dup-delegation' 'Text'
  $null=Find-Marker 'ansi-dup-root-ok' 'Text'
  $null=Find-Marker 'ANSI Dup Child · 已完成'
  if ($Reopened) {
    $null=Find-Marker 'cold-compacted by auriga' 'Text'
    $script:step='compact-reopen-detail'
    $null=Find-Marker '65554 字节'
    Press-Button '展开正文'
    $null=Find-Marker '已读 65536 / 65554 字节' '' 30
    Press-Button '继续读取'
    $null=Find-Marker '读取完成 · 65554 字节' '' 30
    Press-Button '收起正文'
  }
  $script:step='compact-child'
  $cards=@(Read-Controls | Where-Object {
    $_.Current.IsEnabled -and $_.Current.Name.Contains('ANSI Dup Child') -and
    $_.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)
  })
  if ($cards.Count -ne 1) { throw 'unexpected child card count' }
  $pattern=$cards[0].GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
  if ($pattern.Current.ExpandCollapseState -eq 'Collapsed') { $pattern.Expand() }
  Press-Button '查看子代理'
  $null=Find-Control '子代理对话'
  $null=Find-Marker 'ansi-dup-child-ok' 'Text'
  Press-Button '关闭协作区'
}

function Test-VueCompact {
  $target=Get-CompactTarget
  switch ($phase) {
    'compact-seed' {
      New-WorkbenchSession
      Press-Button $second
      $null=Find-Control '暂无历史消息'
      $script:step='compact-prompt'
      Send-AcpPrompt 'acp029-ansi-dup-delegation' 'ansi-dup-root-ok'
      Test-CompactConversation $false
      $script:step='compact-archive'
      Press-Button '返回列表'
      Open-ArchiveAction
      Press-Button '确认归档会话'
      Wait-SessionRemoved
    }
    'compact-write' { Test-CompactStorage }
    'compact-reopen' {
      Test-CompactStorage
      $script:step='compact-reopen-history'
      Press-Button '归档'
      Press-Button $second
      Test-CompactConversation $true
    }
    default { throw 'unknown compact phase' }
  }
  Assert-TestDaemon
}

function Invoke-VueCompactSequence {
  $script:step='compact-fixture'
  Invoke-FixtureProcess $node @('-e',"if (!require('node:zlib').zstdDecompressSync) process.exit(1)")
  $inputLog=Join-Path $dir 'compact-stdin.log'
  $eventsLog=Join-Path $dir 'compact-events.jsonl'
  if ((Test-Path -LiteralPath $inputLog) -or (Test-Path -LiteralPath $eventsLog)) { throw 'fresh logs required' }
  $script:wire=$inputLog
  $childEnv.AURIGA_MOCK_ACP_STDIN_LOG=$inputLog
  $childEnv.AURIGA_MOCK_ACP_PROBE_LOG=$eventsLog
  $childEnv.AURIGA_MOCK_ACP_V2='1'
  try {
    # 每轮均先关闭本次实窗、停止独立节点，之后才允许只读核对双库。
    foreach ($name in 'compact-seed','compact-write','compact-reopen') {
      Invoke-Phase $name
      if (!$script:daemon.HasExited -or $script:daemon.ExitCode -ne 0 -or
          !$script:app.HasExited -or $script:app.ExitCode -ne 0) { throw 'fixture did not stop cleanly' }
      if ($name -eq 'compact-seed') { $sessionPid=$script:driverProcess.Id }
      $result=Invoke-State compact @($name,$sessionPid)
      if ($name -eq 'compact-seed') { $seed=$result }
      if ($result.protected -cne $seed.protected -or $result.traffic -cne $seed.traffic -or
          $result.originals -cne $seed.originals -or $result.blobFiles -ne $seed.blobFiles -or
          $result.blobBytes -ne $seed.blobBytes) {
        throw 'protected history, originals, shared blobs or ACP traffic changed'
      }
      if ($name -eq 'compact-write') { $written=$result }
      if ($name -eq 'compact-reopen' -and ($result.history -cne $written.history -or $result.compactedAtMs -ne $written.compactedAtMs)) {
        throw 'reopen changed history or compaction timestamp'
      }
      Write-Host "PASS $name prompts=1 replies=2 ends=2 raw=$($result.raw) folded=$($result.folded) textSegs=$($result.textSegments) origSegs=$($result.originalSegments) witnessSegs=$($result.witnessSegments) retainedBytes=$($result.blobBytes) retainedFiles=$($result.blobFiles)"
    }
    Write-Host "PASS IVW-023 compact sessions=1 tools=1 logical=$($seed.freed) physicalFiles=0 physicalBytes=0 retainedFiles=$($seed.blobFiles) retainedBytes=$($seed.blobBytes) idempotent=1 reopenDetail=65554"
  } finally {
    if (Test-Path -LiteralPath $eventsLog -PathType Leaf) {
      Assert-PlainPath $eventsLog
      Remove-Item -LiteralPath $eventsLog -ErrorAction Stop
    }
  }
}
