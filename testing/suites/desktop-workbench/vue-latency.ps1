# 仅在隔离的 --observe-latency 窗口上执行。UIA 负责真实点击，不拿轮询耗时计算增量或首屏。
function Read-LatencyCounts {
  $spawn=$childEnv.MOCK_ACP_SPAWN_COUNT_FILE
  $counter=$childEnv.AURIGA_MOCK_COUNTERS_FILE
  Assert-PlainPath $spawn
  Assert-PlainPath $counter
  $lines=@(Get-Content -LiteralPath $spawn)
  if ($lines -notcontains "spawn:$($script:driverProcess.Id)") { throw 'driver not counted' }
  $tags=@(Get-Content -LiteralPath $counter)
  return @($lines.Count)+@('initialize','session_new','session_resume','session_load','wire_prompt','session_prompt' |
    ForEach-Object { $kind=$_; @($tags | Where-Object { $_ -ceq $kind }).Count })
}

function Save-LatencySamples($Evidence) {
  Press-Button 'R21-collect'
  $null=Find-Marker 'R21-meta' 'Button'
  $seen=[Collections.Generic.List[object]]::new()
  $invalid=$false
  foreach ($control in (Read-Controls)) {
    if ($control.Current.ControlType.ProgrammaticName -ne 'ControlType.Button') { continue }
    $name=$control.Current.Name
    # 独立分项只接受一次固定长度的摘要和 21 个分型数字。保留原始九整数行的含义。
    if ($name -cmatch '\AR21-(meta|row|sight) \[(-?[0-9]{1,16}(?:,-?[0-9]{1,16}){8})\]\z') {
      $row=[long[]]($Matches[2] -split ',')
      if ($Matches[1] -eq 'meta') {
        if ($Evidence.meta.Count) { $invalid=$true }
        else { $Evidence.meta=$row }
      } elseif ($Matches[1] -eq 'sight') { Write-Host "TRACE sight=$($row -join ',')" }
      else { $seen.Add($row) }
    } elseif ($name -cmatch '\AR21-identity ([0-9a-f]{64})\z' -and $null -eq $Evidence.identity) {
      $Evidence.identity=$Matches[1]
    } elseif ($name -cmatch '\AR21-end-types ([0-4]{21})\z' -and $null -eq $Evidence.endTypes) {
      $Evidence.endTypes=$Matches[1]
    } elseif ($name -match '\AR21-(identity|end-types|meta|row|sight)\b') {
      $invalid=$true
    }
  }
  # 拒绝重复或畸形分项，仍保存本轮已采集的时间与计数用于复核。
  if ($invalid) { $Evidence.identity=$null }
  $Evidence.rows=$seen.ToArray()
  $file=Join-Path $dir 'latency-samples.json'
  Assert-PlainPath $dir
  $json=ConvertTo-Json -InputObject $Evidence -Compress -Depth 6
  $stream=[IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
  try { $stream.Write([Text.Encoding]::UTF8.GetBytes($json)) } finally { $stream.Dispose() }
  if (!$Evidence.meta) { throw 'observer did not report' }
  $meta=$Evidence.meta
  $values=[Collections.Generic.List[long]]::new()
  $missing=0; $duplicates=0; $negative=0
  for ($n=0; $n -lt 21; $n++) {
    $hits=@($seen | Where-Object { $_[0] -eq 1 -and $_[1] -eq $n })
    if (!$hits.Count) { $missing++; Write-Host "TRACE seq=$n missing"; continue }
    $duplicates+=$hits.Count-1
    foreach ($item in $hits) {
      $delta=$item[6]-$item[5]
      if ($delta -lt 0) { $negative++ }
      if ($n) { $values.Add($delta) }
      Write-Host "TRACE seq=$n turn=$($item[2]) event=$($item[3]) sent_us=$($item[5]) received_us=$($item[6]) wall_us=$($item[7]) latency_us=$delta coalesced=$($item[8])"
    }
  }
  $p95='invalid'
  if (!$missing -and !$duplicates -and !$negative -and $values.Count -eq 20) {
    $values.Sort()
    $p95=$values[[int][Math]::Ceiling($values.Count*0.95)-1]
  }
  Write-Host "TRACE warmup_seq=0 samples=$($values.Count) p95_us=$p95 limit_us=50000 missing=$missing duplicates=$duplicates negative=$negative acks=$($meta[0]) faults=$($meta[1])"
  Write-Host "TRACE reopen_us=$($meta[2]) history_us=$($meta[3]) side_us=$($meta[4]) visible_us=$($meta[5]) next_frame_us=$($meta[6]) elapsed_us=$($meta[6]-$meta[2]) limit_us=200000 boundary=$($meta[7]) watermark=$($meta[8])"
  Write-Host "TRACE counts_before=$($Evidence.before -join ',') counts_after=$($Evidence.after -join ',') timeout=$($Evidence.timeout) history_marker=$($Evidence.historyMarker)"
  # 先正常退场，再由 vue-latency-state.mjs 核对双库、驱动实收和两条预算。超限和坏样本均保留。
}

function Test-VueLatency {
  $script:step='latency-isolation'
  if ($Mode -ne 'Latency' -or $sourceKind -ne 'mock' -or $RealCodex -or
      $LocalGateway -or $second -cne 'VueCheck' -or $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or
      $dir -ne (Join-Path $RunParent $runName) -or $data -ne (Join-Path $dir 'data') -or
      $driver -ne (Join-Path $dir 'bin/mock_acp_harness.exe') -or
      $childEnv.AURIGA_MOCK_COUNTERS_FILE -ne (Join-Path $dir 'latency-counters.log') -or
      $childEnv.MOCK_ACP_SPAWN_COUNT_FILE -ne (Join-Path $dir 'latency-spawn.log') -or
      $childEnv.AURIGA_MOCK_COUNT_DISPATCH -ne '1') { throw 'isolated ACP fixture required' }
  Assert-Artifact Driver $driver
  Assert-TestDaemon
  $config=Join-Path $data 'harness-config.json'
  Assert-PlainPath $config
  $entries=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries
  if ($entries.agy.customProgram -ne $driver -or $entries.agy.source -ne 'declarative_acp' -or
      !$entries.agy.enabled -or @($entries.Values | Where-Object enabled).Count -ne 1) { throw 'unexpected fixture driver' }
  $null=Find-Control 'R21-ready' 'Button'
  $evidence=[ordered]@{timeout=-1;historyMarker=0;before=@();after=@();meta=@();rows=@();identity=$null;endTypes=$null}
  for ($i=0; $i -lt 21; $i++) {
    $script:step="latency-prompt-$i"
    Set-Field '消息正文' "[MEASURE_CHUNK]$i"
    $send=Find-Control '发送' 'Button'
    $send.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    try { $null=Find-Control "R21-end-$($i+1)" 'Button' 5 }
    catch { $evidence.timeout=$i; break }
    if (!$i) { Assert-Driver }
  }
  if ($evidence.timeout -lt 0) {
    $script:step='latency-unfollow'
    Assert-Driver
    Press-Button '工作区详情'
    Press-Button '停止跟随'
    $null=Find-Control '跟随' 'Button'
    Press-Button '工作区详情'
    Press-Button '返回列表'
    $null=Find-Control $second 'Button'
    $script:step='latency-reopen'
    $evidence.before=@(Read-LatencyCounts)
    Press-Button 'R21-arm'
    Press-Button $second
    try {
      $null=Find-Control 'R21-snapshot' 'Button' 8
      $null=Find-Marker 'measure:20:' 'Text' 5
      $evidence.historyMarker=1
    } catch { $evidence.timeout=21 }
    $evidence.after=@(Read-LatencyCounts)
  }
  $script:step='latency-save'
  Save-LatencySamples $evidence
}
