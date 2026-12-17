# IVS-005 / DCN-006 本机主窗分项。复用空根、独立节点、制品核对与退出后的双库校验。
# Solid 冷启主动列模型。另跑此对照，仅认可同一进程的首次目录探测，保留默认零启动检查。
function Assert-SolidCatalog {
  Assert-TestDaemon
  $stamp=$childEnv.AURIGA_MOCK_CODEX_PID_FILE
  Assert-PlainPath $stamp
  Assert-PlainPath $script:wire
  $idText=[IO.File]::ReadAllText($stamp)
  if ($idText -cnotmatch '^[1-9][0-9]*$') { throw 'unexpected catalog process' }
  $live=@(Get-TestDrivers)
  if ($live.Count -gt 1 -or ($live.Count -and $live[0].ProcessId -ne [int]$idText)) { throw 'other live driver' }
  $frames=@(Get-Content -LiteralPath $script:wire | ForEach-Object { (ConvertFrom-Json -InputObject $_ -AsHashtable).method })
  if (($frames -join ',') -cne 'initialize,initialized,model/list') { throw 'unexpected catalog traffic' }
  $hash=(Get-FileHash -LiteralPath $script:wire).Hash
  if ($null -eq $script:catalogPid) {
    $script:catalogPid=[int]$idText
    $script:catalogHash=$hash
    Write-Host 'TRACE BlobSolidCatalog initial model listing before file operations'
  }
  if ($script:catalogPid -ne [int]$idText -or $script:catalogHash -cne $hash) { throw 'catalog changed' }
}

function Invoke-BlobControl([string]$Name) {
  $script:step='blob-'+$Name.Split(' ')[0].ToLowerInvariant()
  try { $control=Find-Control "QA $Mode $Name" 'Button' 45 }
  catch {
    $errorName=Read-Controls | Where-Object { $_.Current.Name -cmatch "^QA $Mode FAIL blob-[a-z]+$" } | Select-Object -First 1
    if ($errorName) { Write-Host "TRACE $($errorName.Current.Name)" }
    throw
  }
  if ($control.Current.IsOffscreen -or $control.Current.BoundingRectangle.IsEmpty) { throw 'hidden main control' }
  if ($Mode -eq 'BlobSolidCatalog') { Assert-SolidCatalog } else { Assert-EmptyDriver }
  if ($Name -ne 'OK') {
    $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  }
}

function Test-MainBlob {
  $script:step='blob-isolation'
  if (!$blobWindow -or $RealCodex -or $LocalGateway -or !$ExpectedHashes -or $sourceKind -ne 'mock' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $childEnv.WEBVIEW2_USER_DATA_FOLDER -ne (Join-Path $data 'webview-profile') -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver) {
    throw 'isolated local fixture required'
  }
  $script:catalogPid=$null
  $initial=Get-EmptyIdentity
  $sha=[Security.Cryptography.SHA256]::Create()
  try { $digest=$sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($initial.nodeId)) } finally { $sha.Dispose() }
  $identity=[BitConverter]::ToString($digest).Replace('-','').Substring(0,16).ToLowerInvariant()
  Assert-BlobCount 0
  Invoke-BlobControl Stage
  try { Assert-BlobCount 3 } catch {
    $errorName=Read-Controls | Where-Object { $_.Current.Name -cmatch "^QA $Mode FAIL blob-[a-z]+$" } | Select-Object -First 1
    if ($errorName) { Write-Host "TRACE $($errorName.Current.Name)" }
    throw
  }
  Invoke-BlobControl "Read $identity"
  if ($Mode -eq 'BlobSolidCatalog') {
    $null=Find-Control 'QA Solid initial style failures 1'
    Write-Host 'FAILED-STARTUP inline-style CSP count=1'
  }
  $literal=Find-Control '<svg><title>窗边晨光</title></svg>'
  if ($literal.Current.IsOffscreen -or $literal.Current.BoundingRectangle.IsEmpty) { throw 'literal not visible' }
  Assert-BlobCount 3
  Invoke-BlobControl Release
  Write-Host "PASS $Mode local main, explicit reads, raster 200, SVG as text, large 413, first and tail 206, bounds 416"
  Invoke-BlobControl Check
  Assert-BlobCount 0
  Invoke-BlobControl OK
  $after=Get-EmptyIdentity
  if ($initial.nodeId -cne $after.nodeId -or $initial.identityFingerprint -cne $after.identityFingerprint) {
    throw 'main window changed node'
  }
  Write-Host "PASS $Mode unread WebView bytes across stage and release, next range 404 empty, independent object intact"
  if ($Mode -eq 'BlobSolidCatalog') { Write-Host 'PASS BlobSolidCatalog 11 local GETs, no unexpected resources or additional driver requests' }
  else { Write-Host "PASS $Mode 11 local GETs, no unexpected observed window resources or controlled driver" }
}
