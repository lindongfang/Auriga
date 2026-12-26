#Requires -Version 7.4
# 单独核实本轮专用替身。驱动没有进入受控模式、没有写 launch 时也在作业记录内。
function Register-AurigaTestDrivers($Trial) {
    $run = $Trial.Run
    $observe = $null -ne $run.PSObject.Properties['Programs'] -or
        ($run -is [hashtable] -and $run.ContainsKey('Programs'))
    if (!$Trial['Counter']) { $Trial.Counter = [AurigaChecks.ProcessCount]::new($observe) }
    if (!$observe) { return }
    Assert-AurigaDriverConfig $run
    foreach ($kind in 'agy','codex') {
        $path = $run.Programs[$kind]
        if ($path -cne (Join-Path $run.Root "$kind/npkg-$kind.exe") -or
            ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -or
            ([IO.File]::GetAttributes((Split-Path $path)) -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected driver location'
        }
    }
    if (!$Trial['DriverRuns']) { $Trial.DriverRuns = @{} }
    $Trial.Counter.RegisterDrivers($run.Programs.agy,$run.Programs.codex)
    $Trial.DriverRuns[$run.Nonce] = $run
}

function Get-AurigaDriverProof($Trial,[switch]$Stopped) {
    $snapshot = $Trial.Counter.Snapshot()
    if ($Stopped) {
        foreach ($seen in $snapshot.Drivers) {
            if (!$seen.Exited) {
                $Trial.DriverStopFailed = $true
                throw 'Live test driver after shutdown'
            }
        }
        if ($null -ne $Trial['StoppedDriverCount'] -and $Trial.StoppedDriverCount -ne $snapshot.Drivers.Length) {
            $Trial.DriverStopFailed = $true
            throw 'New test driver after shutdown'
        }
        if ($Trial['DriverStopFailed']) { throw 'Previous driver shutdown audit failed' }
    }

    $current = $Trial.Run
    $starts = [Collections.Generic.List[object]]::new()
    $count = 0
    foreach ($run in $Trial.DriverRuns.Values) {
        Assert-AurigaDriverConfig $run
        foreach ($kind in 'agy','codex') {
            $logs = [Collections.Generic.HashSet[string]]::new()
            foreach ($event in (Read-AurigaDriverEvents $run $kind)) {
                if ($event.event -ceq 'launch' -and !$logs.Add("$($event.processId)-$($event.createdTime)")) {
                    throw 'Duplicate driver launch'
                }
            }
            foreach ($seen in $snapshot.Drivers) {
                if ($seen.Program -ne $run.Programs[$kind]) { continue }
                if (!$logs.Remove("$($seen.Pid)-$($seen.Created)")) { throw 'Unreported driver launch' }
                $count++
                if ($run.Nonce -ceq $current.Nonce) {
                    $starts.Add(@{driver=$kind;pid=$seen.Pid;created=$seen.Created.ToString();exited=$seen.Exited})
                } elseif (!$seen.Exited) { throw 'Driver survived a previous run' }
            }
            if ($logs.Count) { throw 'Missing process creation evidence' }
        }
    }
    if ($count -ne $snapshot.Drivers.Length) { throw 'Unknown driver root' }
    if ($Stopped) { $Trial.StoppedDriverCount = $count }
    @{total=$snapshot.Total; received=$snapshot.Received; starts=$starts.ToArray()}
}

function Confirm-AurigaDriverRestart($Trial) {
    if (!$Trial['DriverRuns']) { return }
    $null = Get-AurigaDriverProof $Trial -Stopped
    $Trial.Remove('StoppedDriverCount')
}

function Close-AurigaTestDrivers($Trial,$Problems) {
    if (!$Trial['DriverRuns']) { return }
    try {
        $null = Get-AurigaDriverProof $Trial -Stopped
        return
    } catch { $Problems.Add('driver audit or exit') }
    # 原审计或配置断言失败仍要收尾。只用原句柄证明未退出的本轮专用副本。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    foreach ($seen in $Trial.Counter.CleanupCandidates()) {
        if ($seen.Exited) { continue }
        if ($clock.ElapsedMilliseconds -ge 5000) { throw 'Driver cleanup budget exhausted' }
        $child = $null
        try {
            $verified = $false
            foreach ($run in $Trial.DriverRuns.Values) {
                foreach ($kind in 'agy','codex') {
                    if ($run.Programs[$kind] -eq $seen.Program -and
                        (Get-FileHash -LiteralPath $seen.Program).Hash -ceq $run.Hashes[$kind]) { $verified = $true }
                }
            }
            if (!$verified) { throw 'Unknown driver copy' }
            $child = [Diagnostics.Process]::GetProcessById($seen.Pid)
            if (!$Trial.Counter.Includes($child) -or $seen.Exited) { throw 'Unexpected process identity' }
            Stop-AurigaTestChild $child $seen.Program $seen.Created
            if (!$seen.Exited) { throw 'Original driver exit not confirmed' }
        } catch { if (!$seen.Exited) { $Problems.Add('unconfirmed driver cleanup') } }
        finally { if ($child) { $child.Dispose() } }
    }
}
