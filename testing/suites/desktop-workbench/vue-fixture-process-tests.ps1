#Requires -Version 7.4
# 只用内存中的合成输出，不启动桌面、宿主或驱动。
$ErrorActionPreference='Stop'
Set-StrictMode -Version 3
. "$PSScriptRoot/vue-fixture-process.ps1"

$node=(Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$dir=$PSScriptRoot
$childEnv=@{SystemRoot=$env:SystemRoot}
$Mode='OutputTest'
$encoding=[Console]::OutputEncoding.CodePage

$sample='process.stdout.write(JSON.stringify({label:"\u8bbe\u7f6e\u7ec4",enabled:false,count:3},null,2))'
$json=Invoke-FixtureProcess $node @('-e',$sample) -Capture
$report=ConvertFrom-Json -InputObject $json -AsHashtable
if ($report.label -cne '设置组' -or $report.enabled -ne $false -or $report.count -ne 3) {
  throw 'UTF-8 report changed'
}

$bad='process.stdout.write(Buffer.from([0x22,0xc3,0x28,0x22]))'
$rejected=$false
try { $null=Invoke-FixtureProcess $node @('-e',$bad) -Capture }
catch {
  if ($_.Exception.GetBaseException() -isnot [Text.DecoderFallbackException]) { throw }
  $rejected=$true
}
if (!$rejected) { throw 'invalid UTF-8 accepted' }
if ($null -ne (Invoke-FixtureProcess $node @('-e',$bad))) { throw 'discarded output surfaced' }
if ([Console]::OutputEncoding.CodePage -ne $encoding) { throw 'console encoding changed' }
Write-Host "PASS UTF-8 JSON, invalid bytes rejected, raw discard, console unchanged ($encoding)"
