#Requires -Version 7.4
# 只操作本轮创建的进程对象，或属于本轮作业且由隔离根管道核实的节点。
if (!('AurigaChecks.FileUsers' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'file-users.cs') }
if (!('AurigaChecks.TestEndpoint' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'test-endpoint.cs') }

function Assert-AurigaTestChild([Diagnostics.Process]$Child,[string]$Image,[long]$Created) {
    if (!$Child -or $Child.HasExited -or $Created -le 0 -or
        $Child.StartTime.ToFileTimeUtc() -ne $Created -or
        [AurigaChecks.ProcessCount]::Image($Child) -ne $Image -or
        ![AurigaChecks.FileUsers]::SameUser($Child)) { throw 'Unverified test process' }
}

function Stop-AurigaTestChild([Diagnostics.Process]$Child,[string]$Image,[long]$Created) {
    if (!$Child.HasExited) {
        Assert-AurigaTestChild $Child $Image $Created
        # 使用保留的进程句柄，不再按 PID 查找，也不扫描或结束同名进程。
        $Child.Kill()
    }
    if (!$Child.WaitForExit(2000)) { throw 'Unconfirmed test process exit' }
}

function Invoke-AurigaTestTool([Diagnostics.ProcessStartInfo]$Command,[int]$TimeoutMs,[switch]$AllowFailure) {
    if ($TimeoutMs -le 0 -or $Command.UseShellExecute -or ![IO.Path]::IsPathFullyQualified($Command.FileName)) {
        throw 'Invalid test tool or expired deadline'
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $child = [Diagnostics.Process]::Start($Command)
    try {
        $created = $child.StartTime.ToFileTimeUtc()
        $out = $child.StandardOutput.ReadToEndAsync()
        $err = $child.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        # 留给 PowerShell 停止管道的机会，进程与两条重定向流共用一个截止点。
        do {
            $remaining = $TimeoutMs - $clock.ElapsedMilliseconds
            if ($remaining -le 0) { throw 'Test tool timed out' }
            if (!$child.WaitForExit([int][Math]::Min(100L,$remaining))) { continue }
            $remaining = $TimeoutMs - $clock.ElapsedMilliseconds
            if ($remaining -le 0) { throw 'Test tool timed out' }
            if ([Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($out,$err),
                    [int][Math]::Min(100L,$remaining))) { break }
        } while ($true)
        if ($child.ExitCode) {
            if ($AllowFailure) { return }
            throw 'Test tool failed'
        }
        $out.GetAwaiter().GetResult()
    } finally {
        try {
            if (!$child.HasExited) { Stop-AurigaTestChild $child $Command.FileName $created }
        } catch { [Console]::Error.WriteLine('Test tool cleanup failed') }
        finally { $child.Dispose() }
    }
}

. "$PSScriptRoot/desktop-driver-processes.ps1"

function Initialize-AurigaTestRun($Trial) {
    $run = $Trial.Run
    if ($run.Nonce -cnotmatch '^[a-f0-9]{32}$' -or
        [IO.Path]::GetFileName($run.Root) -cne "npkg-$($run.Nonce)" -or
        $run.Data -cne (Join-Path $run.Root 'data') -or
        ![IO.Path]::IsPathFullyQualified($run.Root)) { throw 'Not a dedicated trial root' }
    foreach ($directory in $run.Root,$run.Data) {
        if ([IO.File]::GetAttributes($directory) -band [IO.FileAttributes]::ReparsePoint) { throw 'Redirected test root' }
    }
    Register-AurigaTestDrivers $Trial
    if (!$Trial['Scope'] -or $Trial.Scope.Data -cne $run.Data) {
        if ($Trial.Owner -or $Trial.App) { throw 'Previous trial still active' }
        if ([AurigaChecks.TestEndpoint]::Exists($run.Data) -or [IO.File]::Exists((Join-Path $run.Data 'host.lock'))) {
            throw 'Not an unused test root'
        }
        $Trial.Scope = @{ Data=$run.Data; Node=$Trial.Node; Desktop=$Trial.Desktop; AppTime=0L; OwnerTime=0L; Pending=$false }
    }
}

function Start-AurigaForegroundOwner($Trial,[Diagnostics.ProcessStartInfo]$Command) {
    Initialize-AurigaTestRun $Trial
    $scope = $Trial.Scope
    if ($Trial.Owner -or $Command.FileName -cne $scope.Node -or $Command.ArgumentList[4] -cne $scope.Data -or
        $Command.ArgumentList[3] -cne '--data-dir' -or [AurigaChecks.TestEndpoint]::Exists($scope.Data)) {
        throw 'Invalid foreground trial'
    }
    Confirm-AurigaDriverRestart $Trial
    $Trial.Owner = [Diagnostics.Process]::Start($Command)
    $scope.OwnerTime = $Trial.Owner.StartTime.ToFileTimeUtc()
    $Trial.Out = $Trial.Owner.StandardOutput.ReadToEndAsync()
    $Trial.Err = $Trial.Owner.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    Assert-AurigaTestChild $Trial.Owner $scope.Node $scope.OwnerTime
}

function Get-AurigaCleanupOwner($Trial) {
    $scope = $Trial.Scope
    if (!$scope.Pending -or !$scope.AppTime) { return }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ([AurigaChecks.TestEndpoint]::Exists($scope.Data)) {
            try { $server = [Diagnostics.Process]::GetProcessById([AurigaChecks.TestEndpoint]::Peer($scope.Data)) }
            catch { break }
            try {
                $created = $server.StartTime.ToFileTimeUtc()
                Assert-AurigaTestChild $server $scope.Node $created
                if (!$Trial.Counter.Includes($server) -or $created -lt $scope.AppTime -or
                    !(Test-AurigaDataLock (Join-Path $scope.Data 'host.lock'))) { throw 'Unexpected trial owner' }
                $Trial.Owner = $server
                $scope.OwnerTime = $created
                return
            } finally { if (!$Trial.Owner) { $server.Dispose() } }
        }
        [Threading.Thread]::Sleep(40)
    } while ($clock.ElapsedMilliseconds -lt 5000)
    # 启动途中卡在持锁和开放管道之间时，只核对当前作业内唯一持有本轮锁的节点。
    $lock = Join-Path $scope.Data 'host.lock'
    foreach ($id in $Trial.Counter.Members()) {
        if ($id -eq $PID) { continue }
        try { $server = [Diagnostics.Process]::GetProcessById($id) } catch { continue }
        try {
            if ($server.HasExited -or !$Trial.Counter.Includes($server) -or
                [AurigaChecks.ProcessCount]::Image($server) -ne $scope.Node) { continue }
            $created = $server.StartTime.ToFileTimeUtc()
            if ($created -lt $scope.AppTime -or !(Test-AurigaDataLock $lock)) { continue }
            Assert-AurigaTestChild $server $scope.Node $created
            [AurigaChecks.FileUsers]::RequireSingleHolder($lock,$server)
            $Trial.Owner = $server
            $scope.OwnerTime = $created
            return
        } catch { continue }
        finally { if (!$Trial.Owner) { $server.Dispose() } }
    }
    throw 'No verified owner for failed launch'
}

function Assert-AurigaTestOffline([string]$Data) {
    if ([AurigaChecks.TestEndpoint]::Exists($Data) -or (Test-AurigaDataLock (Join-Path $Data 'host.lock'))) {
        throw 'Endpoint or data lock remains'
    }
}

function Stop-AurigaNodeAndConfirm([Diagnostics.Process]$Owner,[string]$Node,[string]$Data,[long]$Created) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $clean = $false
    Assert-AurigaTestChild $Owner $Node $Created
    # 直接创建时的参数仍与进程句柄相连。观察到的后台进程则只能用本轮管道确认。
    $direct = $false
    try {
        $arguments = $Owner.StartInfo.ArgumentList
        $direct = $Owner.StartInfo.FileName -ceq $Node -and $arguments.Count -eq 7 -and
            $arguments[0] -ceq 'daemon' -and $arguments[1] -ceq 'start' -and $arguments[2] -ceq '--foreground' -and
            $arguments[3] -ceq '--data-dir' -and $arguments[4] -ceq $Data
    } catch { $direct = $false }
    $confirmed = $false
    try {
        if ([AurigaChecks.TestEndpoint]::Peer($Data) -ne $Owner.Id) { throw 'Unexpected shutdown endpoint' }
        $confirmed = $true
        $null = Invoke-AurigaTestTool (New-AurigaTestCommand $Node @('stop','--data-dir',$Data)) 5000
        if (!$Owner.WaitForExit([int][Math]::Max(0L,15000L-$clock.ElapsedMilliseconds)) -or $Owner.ExitCode) {
            throw 'Test node did not stop cleanly'
        }
        Assert-AurigaTestOffline $Data
        $clean = $true
    } finally {
        if (!$clean -and !$direct -and !$confirmed -and !$Owner.HasExited) {
            try {
                [AurigaChecks.FileUsers]::RequireSingleHolder((Join-Path $Data 'host.lock'),$Owner)
                $confirmed = $true
            } catch { $confirmed = $false }
        }
        if (!$clean -and ($direct -or $confirmed)) {
            try {
                if (!$Owner.HasExited) { Stop-AurigaTestChild $Owner $Node $Created }
                Assert-AurigaTestOffline $Data
            } catch { [Console]::Error.WriteLine('Could not verify emergency node cleanup') }
        }
    }
}

function Stop-AurigaForegroundOwner($Trial) {
    $scope = $Trial.Scope
    if (!$Trial.Owner -or !$Trial.Counter.Includes($Trial.Owner) -or $scope.Data -cne $Trial.Run.Data) {
        throw 'Not the current trial owner'
    }
    try {
        Stop-AurigaNodeAndConfirm $Trial.Owner $scope.Node $scope.Data $scope.OwnerTime
        if ($Trial['DriverRuns']) { $null = Get-AurigaDriverProof $Trial -Stopped }
    } finally {
        if ($Trial.Owner.HasExited) {
            $Trial.Owner.Dispose()
            $Trial.Owner = $null
            $scope.OwnerTime = 0L
            $scope.Pending = $false
        }
    }
}

function Close-AurigaTestRun($Trial,[switch]$Failed) {
    $problems = [Collections.Generic.List[string]]::new()
    try {
        if ($Trial.App -and !$Trial.App.HasExited) {
            Assert-AurigaTestChild $Trial.App $Trial.Scope.Desktop $Trial.Scope.AppTime
            try { $null = $Trial.App.CloseMainWindow() }
            finally {
                if (!$Trial.App.WaitForExit(1000)) {
                    Stop-AurigaTestChild $Trial.App $Trial.Scope.Desktop $Trial.Scope.AppTime
                    $problems.Add('forced window exit')
                }
            }
        }
    } catch { $problems.Add('window cleanup') }
    finally {
        try {
            if (!$Trial.Owner -and $Trial['Scope']) { Get-AurigaCleanupOwner $Trial }
            if ($Trial.Owner) { Stop-AurigaForegroundOwner $Trial }
        } catch {
            if (!$Trial.Owner -and $Trial['DriverStopFailed']) { $problems.Add('driver at node exit') }
            else { $problems.Add('node cleanup') }
        }
        finally {
            try {
                if ($Trial['Scope'] -and [IO.File]::Exists((Join-Path $Trial.Scope.Data 'host.lock'))) {
                    Assert-AurigaTestOffline $Trial.Scope.Data
                }
            } catch { $problems.Add('endpoint or lock') }
            if ($Trial.App) { $Trial.App.Dispose(); $Trial.App = $null }
            if ($Trial.Owner) { $Trial.Owner.Dispose(); $Trial.Owner = $null }
            try { Close-AurigaTestDrivers $Trial $problems }
            catch { $problems.Add('driver cleanup') }
            if ($Trial['Counter']) {
                try { $Trial.Counter.Dispose() } catch { $problems.Add('process observer cleanup') }
                $Trial.Counter = $null
            }
        }
    }
    if ($problems.Count) {
        $message = 'Desktop emergency cleanup (' + ($problems -join ', ') + ')'
        if (!$Failed) { throw $message }
        [Console]::Error.WriteLine($message)
    }
}
