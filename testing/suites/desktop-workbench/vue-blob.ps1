# IVS-005 / DCN-006 本机主窗分项。复用空根、独立节点、制品核对与退出后的双库校验。

function Invoke-BlobControl([string]$Name) {
  $script:step='blob-'+$Name.Split(' ')[0].ToLowerInvariant()
  try { $control=Find-Control "QA $Mode $Name" 'Button' 45 }
  catch {
    $errorName=Read-Controls | Where-Object { $_.Current.Name -cmatch "^QA $Mode FAIL blob-[a-z]+$" } | Select-Object -First 1
    if ($errorName) { Write-Host "TRACE $($errorName.Current.Name)" }
    throw
  }
  if ($control.Current.IsOffscreen -or $control.Current.BoundingRectangle.IsEmpty) { throw 'hidden main control' }
  Assert-EmptyDriver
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
  Write-Host "PASS $Mode 11 local GETs, no unexpected observed window resources or controlled driver"
}
