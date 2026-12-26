#Requires -Version 7.4
# NPKG-008, 011 开发对照。只在全新测试目录复制同版映像，不调用安装服务。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$EvidenceRoot
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
if (![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) { throw 'Interactive session required' }
New-AurigaTestRoot $EvidenceRoot
$versions = @('0.0.1','0.1.0')
$marker = Join-Path $EvidenceRoot '.auriga-msi-D123A397-459B-41C3-B2FA-033DFFF938EE'
$inputs = @{}
$hashes = @{}
foreach ($name in 'auri.exe','auri-desktop.exe') {
    $inputs[$name] = (Get-Item -LiteralPath (Join-Path $ReleaseDir $name)).FullName
    $hashes[$name] = (Get-FileHash -LiteralPath $inputs[$name]).Hash
}
$hashes | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'inputs.json') -Encoding utf8NoBOM
$programs = @{}
foreach ($version in $versions) {
    $path = Join-Path $EvidenceRoot "Programs/Auriga/$version"
    [void][IO.Directory]::CreateDirectory($path)
    foreach ($name in $inputs.Keys) { [IO.File]::Copy($inputs[$name],(Join-Path $path $name),$false) }
    $programs[$version] = $path
}

function Assert-AurigaWriteAccess([string]$Image,[bool]$Expected) {
    $accessible = $false
    try {
        $handle = [IO.File]::Open($Image,'Open','Write',([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
        $handle.Dispose()
        $accessible = $true
    } catch [IO.IOException] {
        if (($_.Exception.HResult -band 65535) -ne 32) { throw }
    }
    if ($accessible -ne $Expected) { throw 'Unexpected image sharing mode' }
}

function Test-AurigaInstallationBlock([string]$Phase,[string]$Version,[string[]]$Entries) {
    $active = [Collections.Generic.List[object]]::new()
    $commands = [Collections.Generic.List[object]]::new()
    try {
        foreach ($entry in $Entries) {
            $data = Join-Path $EvidenceRoot "untouched-$Phase-$Version-$entry"
            $argsRoot = @('--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
            if ($entry -eq 'node') {
                $bin = Join-Path $programs[$Version] 'auri.exe'
                $cmd = New-AurigaTestCommand $bin (@('daemon','start','--foreground') + $argsRoot)
            } else {
                $bin = Join-Path $programs[$Version] 'auri-desktop.exe'
                if ($entry -eq 'desktop') {
                    $cmd = New-AurigaTestCommand $bin $argsRoot
                } else {
                    $link = Join-Path $EvidenceRoot "$Phase-$Version.lnk"
                    New-AurigaShortcut $link $bin $data
                    $cmd = [Diagnostics.ProcessStartInfo]::new($link)
                    $cmd.UseShellExecute = $true
                }
            }
            $task = @{ start=$cmd; data=$data; bin=$bin; entry=$entry }
            if ($entry -eq 'shortcut') { $commands.Insert(0,$task) } else { $commands.Add($task) }
        }
        # 各工作线程同时起跑，进程还活着时立即查映像。随后独立检查生存区间。
        $children = [Diagnostics.Process[]]::new($commands.Count)
        $images = [string[]]::new($commands.Count)
        try {
            if ($commands.Count -eq 1) {
                $children[0] = [Diagnostics.Process]::Start($commands[0].start)
                $images[0] = [AurigaChecks.ProcessCount]::Image($children[0])
            } else {
                [AurigaChecks.EntryGroup]::Start([Diagnostics.ProcessStartInfo[]]$commands.start,$children,$images,[string[]]$commands.bin)
            }
        } finally {
            # 其他启动失败时也保留已经成功启动的对象供下方 finally 回收。
            for ($i=0; $i -lt $commands.Count; $i++) {
                if ($children[$i]) {
                    $commands[$i].app = $children[$i]
                    $active.Add($commands[$i])
                }
            }
        }
        if ($active.Count -ne $commands.Count) { throw 'Missing process' }
        for ($i=0; $i -lt $commands.Count; $i++) {
            if ($images[$i] -ne $commands[$i].bin) { throw 'Unexpected program image' }
        }
        foreach ($item in $active) {
            $app = $item.app
            if ($item.entry -ne 'shortcut') {
                $err = $app.StandardError.ReadToEndAsync()
                $out = $app.StandardOutput.ReadToEndAsync()
            }
            if (!$app.WaitForExit(5000) -or $app.ExitCode -ne 1) { throw 'Expected prompt maintenance refusal' }
            $elapsed = [Math]::Round(($app.ExitTime - $app.StartTime).TotalMilliseconds,3)
            if (Test-Path -LiteralPath $item.data) { throw 'Maintenance reached application data' }
            if ($item.entry -ne 'shortcut') {
                $expected = [IO.Path]::GetFileNameWithoutExtension($item.bin) + ': 安装维护尚未完成或无法确认安装状态。'
                if (![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($err,$out),1000) -or
                    $err.Result.Trim() -cne $expected -or $out.Result.Trim()) { throw 'Unexpected diagnostic' }
            }
            [ordered]@{ phase=$Phase; layout=$Version; entry=$item.entry; pid=$app.Id
                createdUtcFileTime=$app.StartTime.ToFileTimeUtc().ToString(); exitedUtcFileTime=$app.ExitTime.ToFileTimeUtc().ToString()
                verified=$true; exitCode=$app.ExitCode; elapsedMs=$elapsed; dataCreated=$false } | ConvertTo-Json -Compress
        }
        if ($active.Count -gt 1) {
            $latest = ($active.app.StartTime | Sort-Object | Select-Object -Last 1)
            $earliest = ($active.app.ExitTime | Sort-Object | Select-Object -First 1)
            if ($latest -ge $earliest) { throw 'Concurrent launches did not overlap' }
        }
    } finally {
        # 即使核对映像时失败，也要保持标识直到最后一个快捷方式进程完成入口检查。
        foreach ($item in $active) {
            try {
                if (!$item.app.WaitForExit(5000)) {
                    $item.created = $item.app.StartTime.ToFileTimeUtc()
                    Assert-AurigaTestChild $item.app $item.bin $item.created
                    if ($item.entry -eq 'node') {
                        Stop-AurigaNodeAndConfirm $item.app $item.bin $item.data $item.created
                    } else {
                        try { $null = $item.app.CloseMainWindow() }
                        finally {
                            if (!$item.app.WaitForExit(1000)) { Stop-AurigaTestChild $item.app $item.bin $item.created }
                        }
                    }
                }
            } catch { [Console]::Error.WriteLine('Maintenance rejection process cleanup failed') }
            finally { $item.app.Dispose() }
        }
    }
}

function Test-AurigaRunningFirst {
    $data = Join-Path $EvidenceRoot 'live'
    $node = Join-Path $programs[$versions[0]] 'auri.exe'
    $desktop = Join-Path $programs[$versions[0]] 'auri-desktop.exe'
    $selector = @('--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
    $owner = [Diagnostics.Process]::Start((New-AurigaTestCommand $node (@('daemon','start','--foreground')+$selector)))
    $shell = $null
    $observed = $false
    try {
        $ownerTime = $owner.StartTime.ToFileTimeUtc()
        $null = $owner.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
        $null = $owner.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            $status = Get-AurigaTestStatus $node $data ([int][Math]::Min(5000L,12000L-$timer.ElapsedMilliseconds))
            if ($status -and $status.nodeId -and $status.identityFingerprint -and !$status.remoteGatewayEnabled) { break }
            if ($owner.WaitForExit(50) -or $timer.ElapsedMilliseconds -gt 12000) { throw 'Node not ready' }
        } while ($true)
        Assert-AurigaWriteAccess $node $false
        Assert-AurigaWriteAccess $desktop $true
        $shell = [Diagnostics.Process]::Start((New-AurigaTestCommand $desktop $selector))
        $shellTime = $shell.StartTime.ToFileTimeUtc()
        $null = $shell.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
        $null = $shell.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $start = [Diagnostics.Stopwatch]::StartNew()
        do {
            $shell.Refresh()
            if ($shell.MainWindowHandle -ne [IntPtr]::Zero -and $shell.MainWindowTitle -match 'Auriga') { break }
            if ($shell.WaitForExit(25) -or $start.ElapsedMilliseconds -gt 12000) { throw 'Application window missing' }
        } while ($true)
        if ([AurigaChecks.ProcessCount]::Image($shell) -ne $desktop -or [AurigaChecks.ProcessCount]::Image($owner) -ne $node) { throw 'Unexpected image' }
        $lock = Join-Path $data 'host.lock'
        New-AurigaTestRoot $marker
        try {
            Assert-AurigaWriteAccess $node $false
            Assert-AurigaWriteAccess $desktop $false
            if (!(Test-AurigaDataLock $lock)) { throw 'Missing active owner' }
            Test-AurigaInstallationBlock 'active' $versions[1] @('node','desktop','shortcut')
            $live = Get-AurigaTestStatus $inputs['auri.exe'] $data
            if ($shell.HasExited -or $owner.HasExited -or $live.nodeId -cne $status.nodeId -or
                    $live.identityFingerprint -cne $status.identityFingerprint) { throw 'Lost running application' }
        } finally { [IO.Directory]::Delete($marker,$false) }
        if (!$shell.CloseMainWindow() -or !$shell.WaitForExit(10000) -or $shell.ExitCode) { throw 'Desktop close failed' }
        Assert-AurigaWriteAccess $desktop $true
        Assert-AurigaWriteAccess $node $false
        $later = Get-AurigaTestStatus $node $data
        if ($owner.HasExited -or $later.nodeId -cne $status.nodeId -or $later.identityFingerprint -cne $status.identityFingerprint) { throw 'Lost node after desktop close' }
        [ordered]@{phase='running-first'; owner=$owner.Id; desktop=$shell.Id; conflictBoth=$true; survived=$true;
            independentQuery=$true; oneOwnerAfterClose=$true} | ConvertTo-Json -Compress
        $observed = $true
    } finally {
        try {
            if ($shell -and !$shell.HasExited) {
                Assert-AurigaTestChild $shell $desktop $shellTime
                try { $null = $shell.CloseMainWindow() }
                finally {
                    if (!$shell.WaitForExit(1000)) { Stop-AurigaTestChild $shell $desktop $shellTime }
                }
            }
        } catch { [Console]::Error.WriteLine('Active desktop cleanup failed') }
        finally {
            try { Stop-AurigaNodeAndConfirm $owner $node $data $ownerTime }
            catch {
                if ($observed) { throw }
                [Console]::Error.WriteLine('Active node cleanup failed')
            } finally {
                if ($shell) { $shell.Dispose() }
                $owner.Dispose()
            }
        }
    }
    Assert-AurigaWriteAccess $node $true
}

$all = @('node','desktop','shortcut')
New-AurigaTestRoot $marker
try {
    foreach ($version in $versions) {
        foreach ($entry in $all) { Test-AurigaInstallationBlock 'single' $version @($entry) }
        Test-AurigaInstallationBlock 'concurrent' $version $all
    }
    foreach ($file in $inputs.Values) {
        $null = Invoke-AurigaTestTool (New-AurigaTestCommand $file @('--help')) 5000
    }
} finally { [IO.Directory]::Delete($marker,$false) }
[IO.File]::WriteAllText($marker,'unknown')
try { Test-AurigaInstallationBlock 'unknown' $versions[1] $all }
finally { [IO.File]::Delete($marker) }
Test-AurigaRunningFirst
foreach ($version in $versions) {
    foreach ($name in $inputs.Keys) {
        $file = Join-Path $programs[$version] $name
        if ((Get-FileHash -LiteralPath $file).Hash -cne $hashes[$name]) { throw 'Program changed' }
    }
}
'development layout checked, no installer operation'
