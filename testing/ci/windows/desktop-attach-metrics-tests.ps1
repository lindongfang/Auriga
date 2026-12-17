#Requires -Version 7.4
# 一份孤立的合成日志，覆盖跨轮、截断、错位和边界。无需启动桌面或节点。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/desktop-attach-metrics.ps1"
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/private-root.ps1"

$root = Join-Path ([IO.Path]::GetTempPath()) ("auriga-timing-" + [guid]::NewGuid().ToString('N'))
$folder = Join-Path $root logs
$file = Join-Path $folder auriga.log
$line = "2026-12-17T00:00:00Z DEBUG auriga_desktop::startup: initial_attach desktop_pid=123 attach_handshake_ms="
$script:checks = 0

function Assert-Rejected([string]$Text, [string]$Reason) {
    [IO.File]::WriteAllText($file, $Text)
    try { Confirm-AurigaAttachTime $boundary $sample }
    catch {
        if ($_.Exception.Message -cne $Reason) { throw }
        $script:checks++
        return
    }
    throw 'Unexpected timing acceptance'
}

New-AurigaTestRoot $root
try {
    New-AurigaTestRoot $folder
    $sample = @{desktopPid=123; windowMs=450; group='initial'}
    $boundary = Get-AurigaLogBoundary $root
    Confirm-AurigaAttachTime $boundary $sample
    $old = $line + "200`n"
    Assert-Rejected $old 'Unexpected attach diagnostic'
    $boundary = Get-AurigaLogBoundary $root
    $sample.group = 'hot'
    Assert-Rejected '' 'Truncated log'
    Assert-Rejected ($old.Replace('200','201')) 'Changed log prefix'
    $missing = 'Expected one attach diagnostic'
    $invalid = 'Invalid attach timing or desktop identity'
    Assert-Rejected $old $missing
    Assert-Rejected ($old * 3) $missing
    Assert-Rejected ($old + $old.Replace('pid=123','pid=456')) $invalid
    Assert-Rejected ($old + $line + "640`n") $invalid
    Assert-Rejected ($old + $line + "1e999`n") $invalid
    foreach ($bad in '-10','NaN','0,8','2.4 extra') { Assert-Rejected ($old + $line + $bad + "`n") $missing }
    Assert-Rejected ($old + $line + '300') $missing
    Assert-Rejected ($old + $line + "300`r") $missing
    Assert-Rejected ($old + $old + $line + '300') $missing
    foreach ($end in "`n","`r`n") {
        foreach ($ms in '0','299.99999','300','300.00001') {
            [IO.File]::WriteAllText($file, $old + "other line`n" + $line + $ms + $end)
            Confirm-AurigaAttachTime $boundary $sample
            if ($sample.attachHandshakeMs -ne [double]$ms -or $sample.hotWithinBudget -ne ([double]$ms -le 300)) {
                throw 'Incorrect attach time or rounding'
            }
            $script:checks++
        }
    }
    [IO.File]::WriteAllText($file, 'partial')
    $boundary = Get-AurigaLogBoundary $root
    Assert-Rejected ('partial' + $old) $missing
    # 偏移落在标记中或其后时，不能把跨轮的记录藏在另一条有效计时之前，也不能算默认静默。
    foreach ($prefix in $line, $line.Substring(0, $line.IndexOf('::startup:'))) {
        [IO.File]::WriteAllText($file, $prefix)
        $boundary = Get-AurigaLogBoundary $root
        Assert-Rejected ($old + $old) $missing
        $sample.group = 'initial'
        [IO.File]::WriteAllText($file, $prefix)
        Confirm-AurigaAttachTime $boundary $sample
        Assert-Rejected $old 'Unexpected attach diagnostic'
        $sample.group = 'hot'
    }
    [IO.File]::WriteAllText($file, $old + 'partial')
    $boundary = Get-AurigaLogBoundary $root
    [IO.File]::WriteAllText($file, $old + "partial other line`n" + $old)
    Confirm-AurigaAttachTime $boundary $sample
    if ($sample.attachHandshakeMs -ne 200) { throw 'Lost valid timing after unrelated line' }
    $script:checks++
    Write-Host "PASS $script:checks timing checks and default silence"
} finally {
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    if (Test-Path -LiteralPath $folder) { [IO.Directory]::Delete($folder) }
    [IO.Directory]::Delete($root)
}
