#Requires -Version 7.4
# BR-05 独占测试作业，须先加载 desktop-observation.ps1。禁止在产品中代用户确认。
if (!('AurigaChecks.WebViewNotice' -as [type])) {
    Add-Type -Path "$PSScriptRoot/webview-observation.cs"
}

function Confirm-AurigaWebViewDirectoryError(
    $Counter, [Diagnostics.Process]$App, [string]$Desktop, [long]$Created,
    [string]$Browser, [string]$DataRoot, [Diagnostics.Stopwatch]$Clock, [hashtable]$Info
) {
    if (!$Clock.IsRunning -or $App.HasExited -or
        ![AurigaChecks.WebViewNotice]::CanConfirm($Clock.ElapsedMilliseconds, [bool]$Info['nativeNotice'])) { return }
    $notice = $null
    foreach ($seen in $Counter.ObservedProcesses()) {
        if ($seen.Pid -eq $App.Id -or $seen.Program -ne $Browser -or $seen.Created -lt $Created -or $seen.Exited) { continue }
        $found = [AurigaChecks.WebViewNotice]::Find($seen.Pid, $DataRoot)
        if (!$found) { continue }
        if ($notice) { throw 'Ambiguous WebView directory notice' }
        $notice = $found
        $owner = $seen
    }
    if (!$notice) { return }

    $process = [Diagnostics.Process]::GetProcessById($owner.Pid)
    try {
        Assert-AurigaTestChild $App $Desktop $Created
        Assert-AurigaTestChild $process $Browser $owner.Created
        if (!$Counter.Includes($App) -or !$Counter.Includes($process) -or $owner.Exited) {
            throw 'WebView directory dialog outside test job'
        }
        $parent = $process.Parent
        try {
            if (!$parent -or $parent.Id -ne $App.Id -or $parent.StartTime.ToFileTimeUtc() -ne $Created) {
                throw 'Unexpected WebView parent'
            }
        } finally { if ($parent) { $parent.Dispose() } }
        $notice.Confirm($DataRoot, $Clock)
        $Info.nativeNotice = @{
            sent=$true; ms=$Clock.ElapsedMilliseconds; pid=$owner.Pid; created=$owner.Created
            hwnd=$notice.Window.ToInt64(); marker=$true
        }
        return $Info.nativeNotice
    } finally { $process.Dispose() }
}

function Stop-AurigaExpiredBrowser($Counter, [string]$Browser, $Seen, $Audit) {
    $process = $null
    $attempted = $false
    try {
        if ($Seen.Exited) { $Audit.goneBeforeStop++; return }
        $process = [Diagnostics.Process]::GetProcessById($Seen.Pid)
        Assert-AurigaTestChild $process $Browser $Seen.Created
        if (!$Counter.Includes($process) -or $Seen.Program -ne $Browser) { throw 'Unexpected browser identity' }
        if ($Seen.Exited) { $Audit.goneBeforeStop++; return }
        $attempted = $true
        $Audit.attempted++
        $process.Kill()
        $Audit.returned++
        if (!$process.WaitForExit(2000) -or !$Seen.Exited) { throw 'Unconfirmed browser exit' }
        $Audit.goneAfterStop++
    } catch {
        if (!$attempted -and $Seen.Exited) { $Audit.goneBeforeStop++ }
        else { $Audit.unverified++ }
    } finally {
        if ($process) { $process.Dispose() }
    }
}

function Wait-AurigaWebViewExit($Counter, [string]$Browser, [long]$Created, [hashtable]$Info) {
    $start = [DateTime]::UtcNow.ToFileTimeUtc()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $deadline = $start + 3000L * [TimeSpan]::TicksPerMillisecond
    $audit = $Info.exitAudit = [ordered]@{
        elapsed=0; observedAtFirstRead=-1; liveAtDeadline=0; attempted=0; returned=0
        goneBeforeStop=0; goneAfterStop=0; unverified=0; late=$false; ledger=@()
    }
    # Snapshot 会等待作业通知。先独立核实时退出，最后再对账，不用冻结值决定清理对象。
    do {
        $live = @($Counter.ObservedProcesses() | Where-Object {
            $_.Program -eq $Browser -and $_.Created -ge $Created -and !$_.Exited
        })
        if ($audit.observedAtFirstRead -lt 0) { $audit.observedAtFirstRead = $live.Count }
        if ($clock.ElapsedMilliseconds -ge 3000) { break }
        if (!$live.Count) {
            # 防止仍在途的创建通知产生假空集。对账完成后再取一次原句柄。
            try { $null = $Counter.Snapshot() } catch { $audit.unverified++ }
            if (!($Counter.ObservedProcesses() | Where-Object {
                $_.Program -eq $Browser -and $_.Created -ge $Created -and !$_.Exited
            })) { break }
        }
        [Threading.Thread]::Sleep([int][Math]::Clamp(3000L - $clock.ElapsedMilliseconds, 1L, 40L))
    } while ($true)
    $audit.elapsed = $clock.ElapsedMilliseconds
    $children = @($Counter.ObservedProcesses() | Where-Object {
        $_.Program -eq $Browser -and $_.Created -ge $Created
    })
    $Info.browserPids = @($children | ForEach-Object { $_.Pid })
    foreach ($child in $children) {
        $end = $child.ExitFileTime
        if (!$end -or $child.ExitedAfter($deadline)) {
            $audit.late = $true
            $audit.liveAtDeadline++
            Stop-AurigaExpiredBrowser $Counter $Browser $child $audit
            $end = $child.ExitFileTime
        }
        $audit.ledger += [ordered]@{
            pid=$child.Pid; created=$child.Created; exitFileTime=$end
            exitMs=if ($end) { ($end - $start) / [TimeSpan]::TicksPerMillisecond }
        }
    }
    if ($audit.attempted) { $Info.forcedBrowser = $true }
    if ($audit.late -or $audit.unverified) { throw 'WebView browser exit not verified' }
}
