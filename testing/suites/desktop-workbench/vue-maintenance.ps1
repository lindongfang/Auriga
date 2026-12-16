# 由 vue-upgrade.ps1 在全新 Maintenance 目录内调用。只操作当前窗口和它启动的本地宿主。
function Get-MaintenanceText {
  $parts=Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Text'
  } | ForEach-Object { $_.Current.Name }
  return (($parts -join ' ') -replace '\s+',' ').Trim()
}

function Format-MaintenanceBytes([long]$Bytes) {
  if ($Bytes -lt 0) { throw 'negative storage metric' }
  if ($Bytes -lt 1024) { return "$Bytes B" }
  $unit=0
  $size=[decimal]$Bytes
  while ($unit -lt 4 -and $size -ge 1024) { $size/=1024; $unit++ }
  $value=[Math]::Round($size,2,[MidpointRounding]::AwayFromZero)
  return $value.ToString('F2',[CultureInfo]::InvariantCulture)+' '+@('B','KiB','MiB','GiB','TiB')[$unit]
}

function Get-MaintenanceReport {
  Assert-TestDaemon
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('doctor','--json')+$cliArgs) -Capture
  $report=ConvertFrom-Json -InputObject $raw -AsHashtable
  if (!$report.lockActive -or !$report.dataDirOk -or $report.dataDir -ne $data -or $report.logDir -ne $logs -or
      $report.identityFingerprint -cne $target.identityFingerprint -or $report.storage.controlDbBytes -le 0 -or
      $report.storage.transcriptPageCount -le 0) { throw 'online host report mismatch' }
  return $report
}

function Assert-MaintenanceBill($Stats,[string]$Text) {
  $fields=[ordered]@{
    '控制数据库'='controlDbBytes'; '会话数据库'='transcriptDbBytes'; '写前日志 WAL'='transcriptWalBytes'
    '已用空间'='transcriptUsedBytes'; '空闲页空间'='transcriptFreelistBytes'; '每页'='transcriptPageSize'
    '子代理事件'='subagentEventsBytes'; '文件合计'='blobsTotalBytes'; '附件'='blobsAttachmentsBytes'
    '内联媒体'='blobsInlineMediaBytes'; '外置文本'='blobsOffloadedTextBytes'; '临时文件'='blobsEphemeralBytes'
  }
  $total=$Stats.controlDbBytes+$Stats.transcriptDbBytes+$Stats.transcriptWalBytes+$Stats.blobsTotalBytes
  if ($total -ne $Stats.aurigaManagedTotalBytes -or $total -le 0) { throw 'managed total inconsistent' }
  $null=Find-Marker "受管空间 · $(Format-MaintenanceBytes $total)"
  foreach ($name in $fields.Keys) {
    $script:step='bill-'+$fields[$name]
    $metric=$Stats[$fields[$name]]
    if ($null -eq $metric -or !$Text.Contains("$name $(Format-MaintenanceBytes $metric)")) {
      throw 'storage metric mismatch'
    }
  }
  $script:step='bill-pages'
  $auto=if ($Stats.autoCompactEnabled) { '已启用' } else { '已关闭' }
  $share=([decimal]$Stats.subagentShareBps/100).ToString([CultureInfo]::InvariantCulture)
  if (!$Text.Contains("空闲页 / 总页数 $($Stats.transcriptFreelistPages) / $($Stats.transcriptPageCount)") -or
      !$Text.Contains("子代理占比 $share%") -or
      !$Text.Contains("可折叠归档会话 $($Stats.eligibleArchivedSessions) 个，已结束子代理 $($Stats.eligibleSettledSubagents) 个。") -or
      !$Text.Contains("已折叠 $($Stats.alreadyCompactedItems) 条，自动瘦身$auto。")) { throw 'storage summary mismatch' }
}

function Test-MaintenanceStorage {
  $script:step='storage-before'
  Press-Button '存储空间'
  Press-Button '刷新账单'
  $null=Find-Control '冷态压缩瘦身' 'Button'
  $before=(Get-MaintenanceReport).storage
  Assert-MaintenanceBill $before (Get-MaintenanceText)
  $script:step='compact-cancel'
  Press-Button '冷态压缩瘦身'
  $null=Find-Marker '仅折叠冷态过程，保留主对话和图像附件。折叠的过程不可恢复。'
  Press-Button '取消'
  $null=Find-Control '冷态压缩瘦身' 'Button'
  if ((Get-MaintenanceText).Contains('已瘦身')) { throw 'unexpected compaction' }
  $script:step='compact-confirm'
  Assert-TestDaemon
  Press-Button '冷态压缩瘦身'
  Press-Button '确认瘦身'
  $null=Find-Marker '已瘦身' '' 45
  $null=Find-Control '冷态压缩瘦身' 'Button'
  $after=(Get-MaintenanceReport).storage
  $text=Get-MaintenanceText
  # approval_suspend 只生成受保护正文和裁决，不伪造超阈值工具事件来制造释放量。
  if ($before.eligibleArchivedSessions -ne 0 -or $before.alreadyCompactedItems -ne 0 -or
      $after.alreadyCompactedItems -ne 0 -or !$text.Contains('已瘦身 0 个会话、0 个子代理、0 条记录。') -or
      !$text.Contains('释放逻辑空间 0 B，清理 0 个文件（0 B），') -or
      $text -notmatch '回收 0 页，跳过 [01] 个活跃会话。') { throw 'unexpected compact result' }
  Assert-MaintenanceBill $after $text
  Write-Host 'PASS storage totals, 12 metrics and compact round trip (0 eligible items)'
}

function Test-MaintenanceDrivers {
  $script:step='driver-list'
  Press-Button '智能体驱动'
  $null=Find-Control '编辑 codex' 'Button'
  $null=Find-Marker 'codex · 已启用'
  $id='vimaint'
  $config=Join-Path $data 'harness-config.json'
  if (Test-Path -LiteralPath $config) {
    Assert-PlainPath $config
    if ((Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries.Contains($id)) {
      throw 'test integration already exists'
    }
  }
  $script:step='driver-create-disabled'
  Assert-Artifact Driver $driver
  Press-Button '添加自定义驱动'
  $check=(Find-Control '启用驱动' 'CheckBox').GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
  if ($check.Current.ToggleState -eq 'On') { $check.Toggle() }
  Set-Field '驱动标识' $id
  Set-Field '显示名称' 'Maintenance fixture'
  Set-Field '程序路径' $driver
  Assert-Field '启动参数（JSON 字符串数组）' '[]'
  if ($check.Current.ToggleState -ne 'Off') { throw 'test driver must stay disabled' }
  Assert-TestDaemon
  Press-Button '保存驱动'
  $null=Find-Marker '配置已保存'
  $script:step='driver-readback'
  Press-Button '刷新驱动'
  $null=Find-Marker "$id · 已停用"
  Press-Button "编辑 $id"
  Assert-Field '驱动标识' $id
  Assert-Field '显示名称' 'Maintenance fixture'
  Assert-Field '程序路径' $driver
  Press-Button '取消'
  Assert-PlainPath $config
  $entries=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries
  $entry=$entries[$id]
  $active=@((Get-MaintenanceReport).harnesses | Where-Object { $_.harnessId -ceq $id })
  if ($entry.source -cne 'declarative_acp' -or $entry.enabled -ne $false -or $entry.customProgram -ne $driver -or
      $active.Count -ne 1 -or $active[0].enabled -ne $false -or $null -ne $active[0]['acpProbeOk']) {
    throw 'disabled integration mismatch'
  }
  $script:step='driver-remove'
  Press-Button "移除 $id"
  $null=Find-Marker "从本机集成列表移除 $id"
  Press-Button '取消'
  Press-Button "移除 $id"
  Press-Button '确认移除'
  $null=Find-Marker '已移除驱动'
  Press-Button '刷新驱动'
  $null=Find-Control '编辑 codex' 'Button'
  Assert-PlainPath $config
  $entries.Remove($id)
  $remaining=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries
  if (($remaining | ConvertTo-Json -Compress -Depth 8) -cne ($entries | ConvertTo-Json -Compress -Depth 8) -or
      (Get-MaintenanceText).Contains("$id ·") -or ((Get-MaintenanceReport).harnesses.harnessId -contains $id)) {
    throw 'unexpected driver list after removal'
  }
  Write-Host 'PASS disabled driver added, read back, cancelled removal, removed and refreshed'
}

function Test-MaintenanceDoctor {
  $script:step='diagnostic'
  Press-Button '运行诊断'
  Press-Button '运行健康自检'
  $null=Find-Marker '数据目录存在 · PATH 目录数'
  $report=Get-MaintenanceReport
  $null=Find-Marker "$($report.os) · $($report.arch)"
  $text=Get-MaintenanceText
  $keyring=if ($report.keyringAvailable) { '可用' } else { '不可用' }
  $degraded=if ($report.keyDegraded) { ' 保护已降级' } else { '' }
  if ($report.os -ne 'windows' -or $report.trustTamperedCount -ne 0 -or
      $text -notmatch '数据目录存在 · PATH 目录数 [1-9]\d*' -or
      !$text.Contains("密钥环$keyring · $($report.keyProtection)$degraded · 信任异常 0") -or
      !$text.Contains("日志级别 $($report.effectiveLogLevel)")) { throw 'diagnostic summary mismatch' }
  $script:step='diagnostic-drivers'
  if ($report.harnesses.harnessId -notcontains 'codex') { throw 'mock driver missing' }
  foreach ($entry in $report.harnesses) {
    $enabled=if ($entry.enabled) { '已启用' } else { '已停用' }
    $found=if ($entry.binaryFound) { '已发现程序' } else { '未发现程序' }
    if ($null -ne $entry['acpProbeOk'] -or !$text.Contains("$($entry.harnessId) · $enabled · $found · 未探测")) {
      throw 'driver diagnostic mismatch'
    }
  }
  $script:step='diagnostic-redaction'
  foreach ($sensitive in @($dir,$target.nodeId,$target.identityFingerprint,$report.localEndpoint,
                           $childEnv.PATH,'MaintenancePrivateTurn','resumed-after-approval')) {
    if ($sensitive -and $text.Contains($sensitive,[StringComparison]::OrdinalIgnoreCase)) { throw 'diagnostic leak' }
  }
  if ($text -match '[A-Z]:[\\/]|[a-f0-9]{64}|bearer |private key|token=|password=') { throw 'unredacted diagnostic' }
  Write-Host 'PASS online diagnostics, no probe and redacted visible report'
}

function Test-MaintenanceBackup {
  $script:step='backup-path-validation'
  Press-Button '数据备份'
  foreach ($invalid in @('relative.auribak','~/invalid.auribak')) {
    Set-Field '备份路径' $invalid
    Press-Button '生成备份'
    $null=Find-Marker '请输入包含文件名的绝对路径'
  }
  foreach ($path in @("$dir/relative.auribak","$dir/~/invalid.auribak","$dir/profile/invalid.auribak")) {
    if (Test-Path -LiteralPath $path) { throw 'invalid path accepted' }
  }
  $script:step='backup-create'
  $backup=Join-Path $dir 'maintenance.auribak'
  Assert-PlainPath $dir
  if (Test-Path -LiteralPath $backup) { throw 'backup already exists' }
  Set-Field '备份路径' $backup
  Assert-Field '备份路径' $backup
  Assert-TestDaemon
  Press-Button '生成备份'
  $null=Find-Marker '备份已生成' '' 45
  Assert-PlainPath $backup
  $script:step='backup-verify'
  Assert-Artifact CandidateNode "$bin/auri.exe"
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('backup','verify','--input',$backup,'--json')+$cliArgs) -Capture
  $manifest=ConvertFrom-Json -InputObject $raw -AsHashtable
  $size=(Get-Item -LiteralPath $backup).Length
  if ($manifest.format_version -ne 1 -or $manifest.product_version -cne $target.productVersion -or
      $manifest.node_id -cne $target.nodeId -or $manifest.identity_fingerprint -cne $target.identityFingerprint -or
      $manifest.control_schema_version -ne 9 -or $manifest.excludes_transcript_db -ne $true -or
      $manifest.control_db_bytes -le 0 -or $manifest.control_db_bytes -ge $size -or
      $manifest.control_db_sha256 -cnotmatch '^[a-f0-9]{64}$') { throw 'backup manifest mismatch' }
  $script:step='backup-readback'
  $null=Find-Marker "$backup · $(Format-MaintenanceBytes $size) · 数据版本 9"
  $null=Find-Marker "SHA-256 $($manifest.control_db_sha256)"
  $null=Find-Marker "身份指纹 $($manifest.identity_fingerprint)"
  $null=Find-Marker 'PowerShell 恢复命令'
  $null=Find-Marker "auri backup restore --input '$($backup.Replace("'","''"))'"
  Write-Host 'PASS backup verified with matching CLI and restore hint checked without restoring'
}

function Test-VueMaintenance {
  $script:step='maintenance-isolation'
  if ($Mode -ne 'Maintenance' -or $version -ne 'Candidate' -or $RealCodex -or $LocalGateway -or
      $sourceKind -ne 'mock' -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'approval_suspend' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $logs -ne (Join-Path $dir 'logs') -or
      $bin -ne (Join-Path $dir 'bin/Candidate') -or $workspace -ne (Join-Path $dir 'workspace') -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $childEnv.CODEX_HOME -ne (Join-Path $dir 'codex')) { throw 'isolated fixture required' }
  foreach ($path in $data,$logs,$workspace,$childEnv.HOME,$childEnv.CODEX_HOME) { Assert-PlainPath $path }
  Assert-TestDaemon
  Assert-Artifact CandidateNode "$bin/auri.exe"
  Assert-Artifact Driver $driver
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('status','--json')+$cliArgs) -Capture
  $target=ConvertFrom-Json -InputObject $raw -AsHashtable
  if (!$target.nodeId -or $target.remoteGatewayEnabled -ne $false -or
      $target.identityFingerprint -notmatch '^[a-f0-9]{64}$') { throw 'unexpected target' }
  Request-SyntheticApproval 'MaintenancePrivateTurn' '允许本次' '已裁决 · 允许本次'
  $script:step='maintenance-archive'
  Press-Button '返回列表'
  Open-ArchiveAction
  Press-Button '确认归档会话'
  Wait-SessionRemoved
  Press-Button '设置'
  Test-MaintenanceDrivers
  Test-MaintenanceStorage
  Test-MaintenanceDoctor
  Test-MaintenanceBackup
  $script:step='maintenance-protected-history'
  Press-Button '关闭设置'
  Press-Button '归档'
  Press-Button $second
  $null=Find-Marker 'MaintenancePrivateTurn'
  $null=Find-Marker '已裁决 · 允许本次'
  $null=Find-Marker 'resumed-after-approval'
  Assert-TestDaemon
}
