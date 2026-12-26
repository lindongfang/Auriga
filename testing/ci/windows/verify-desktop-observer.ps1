#Requires -Version 7.4
# 不打开桌面，验证运行时准入和读取模型后的判据。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$NodeJs,
    [Parameter(Mandatory)][string]$NodeJsSha256,
    [Parameter(Mandatory)][string]$NodeJsVersion
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/desktop-observation.ps1"
. "$PSScriptRoot/desktop-observer-runtime.ps1"
. "$PSScriptRoot/desktop-model.ps1"
. "$PSScriptRoot/desktop-witness.ps1"

function Assert-AurigaRuntimeRejected([string]$Program,[string]$Digest,[string]$Version,[string]$Expected) {
    try { $null = New-AurigaObserver $Program $Digest $Version }
    catch {
        if ($_.Exception.Message -cne $Expected) { throw 'Unexpected runtime rejection' }
        return
    }
    throw 'Unexpected runtime acceptance'
}

$before = [Environment]::GetEnvironmentVariable('PATH')
$observer = New-AurigaObserver $NodeJs $NodeJsSha256 $NodeJsVersion
Assert-AurigaRuntimeRejected 'node.exe' $NodeJsSha256 $NodeJsVersion 'Invalid observer runtime input'
Assert-AurigaRuntimeRejected $NodeJs '' $NodeJsVersion 'Invalid observer runtime input'
Assert-AurigaRuntimeRejected $NodeJs ('0' * 64) $NodeJsVersion 'Untrusted observer runtime'
Assert-AurigaRuntimeRejected $NodeJs $NodeJsSha256 'v0.0.0' 'Unexpected observer version'
if ([Environment]::GetEnvironmentVariable('PATH') -cne $before) { throw 'Observer changed PATH' }

$samples = @(
    @('acp-hold',$false,'npkg-default'), @('acp-approval',$false,'npkg-default'),
    @('codex-a',$false,'npkg-first'), @('codex-b',$false,'npkg-second'),
    @('acp-hold',$true,'npkg-restored'), @('codex-b',$true,'npkg-restored')
)
foreach ($sample in $samples) {
    $label,$restored,$expected = $sample
    if (!(Test-AurigaModelValue $label $restored @($expected))) { throw 'Expected model rejected' }
    $other = if ($expected -eq 'npkg-first') { 'npkg-second' } else { 'npkg-first' }
    if ((Test-AurigaModelValue $label $restored @()) -or
        (Test-AurigaModelValue $label $restored @('')) -or
        (Test-AurigaModelValue $label $restored @($other)) -or
        (Test-AurigaModelValue $label $restored @($expected,$other))) { throw 'Wrong or missing model accepted' }
}
if ((Test-AurigaModelValue 'acp-hold' $true @('npkg-default')) -or
    (Test-AurigaModelValue 'codex-b' $true @('npkg-second'))) { throw 'Stale model accepted after restore' }
# 实时帧由单独的受控宿主测试实收。此处只检验两份回执到离线证据的对应关系。
$accounts = @{
    first=@{rootSession=('a'*64); generation=('c'*64); primaryTurn=0; primaryEndSeq=5}
    second=@{rootSession=('b'*64); generation=('d'*64); primaryTurn=0; primaryEndSeq=6}
}
$first = $accounts.first + @{seq=5}
$second = $accounts.second + @{seq=6}
function Get-AurigaTestReport {
    $accounts | ConvertTo-Json -Depth 4 -Compress | ConvertFrom-Json -AsHashtable
}
Confirm-AurigaWitnessHistory (Get-AurigaTestReport) $first $second
$refused = 0
foreach ($mutate in @(
    { param($r) $r.first.rootSession = $r.second.rootSession }
    { param($r) $r.second.generation = $r.first.generation }
    { param($r) $r.second.primaryTurn = 1L }
    { param($r) $r.first.primaryEndSeq = 6L }
    { param($r) $r.first.primaryTurn = '0' }
    { param($r) $r.second.Remove('primaryTurn') }
    { param($r) $r.Remove('first') }
    { param($r) $r.third = $r.second }
)) {
    $report = Get-AurigaTestReport
    & $mutate $report
    try { Confirm-AurigaWitnessHistory $report $first $second }
    catch {
        if ($_.Exception.Message -cnotin 'Live and offline turns disagree','Expected two independent sessions') { throw }
        $refused++
        continue
    }
    throw 'Invalid terminal proof accepted'
}
[pscustomobject]@{ runtime=$observer.Version; pathUnchanged=$true; runtimeRefusals=4; modelMatches=6; modelRefusals=26
    matchedPairs=1; mismatchesRejected=$refused } |
    ConvertTo-Json -Compress
