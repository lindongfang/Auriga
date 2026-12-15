#Requires -Version 7.4
# NPKG-008。请在独立 pwsh 进程中运行，要求可交互的 Windows 用户桌面。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$PeerTest,
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [ValidateSet('lock','identity','protocol')][string[]]$Cases = @('lock','identity','protocol'),
    [switch]$DisposableVm,
    [string]$RegisteredManifest,
    [string]$ManifestSha256
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

if (![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) { throw 'Interactive session required' }
$desktop = (Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri-desktop.exe')).FullName
$node = (Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri.exe')).FullName
$peer = (Get-Item -LiteralPath $PeerTest).FullName
$expectedText = '无法附着本机节点。请检查节点状态及版本，然后重试。'
$expectedDiagnostic = 'auri-desktop: ' + $expectedText
$installed = $null
if ($DisposableVm) {
    . "$PSScriptRoot/installation-observation.ps1" -DisposableVm
    . "$PSScriptRoot/maintenance-observation.ps1"
    $folder = (Get-Item -LiteralPath $ReleaseDir).FullName
    $installed = Read-AurigaInstalledReceipt $RegisteredManifest $ManifestSha256 $folder
} elseif ($RegisteredManifest -or $ManifestSha256) { throw 'Disposable VM required' }
if ($installed) {
    # 真实入口没有测试参数。每个快照只运行一类拒绝，默认数据根必须从未创建。
    $profileDir = [Environment]::GetFolderPath('LocalApplicationData')
    if ($Cases.Count -ne 1 -or !$profileDir -or $env:LOCALAPPDATA -ne $profileDir) { throw 'One case on a fresh profile required' }
    $defaultData = Join-Path $profileDir 'Auriga'
    if ([AurigaChecks.Installation]::ObjectId($defaultData,$true)) { throw 'Default data root already exists' }
    $registeredLink = (Get-AurigaMsiPaths $installed.kind.version).Link
}
New-AurigaTestRoot $EvidenceRoot
$owner = Join-Path $EvidenceRoot 'auri.exe'
[IO.File]::Copy($node,$owner,$false)
$sources = @{}
foreach ($path in $desktop,$node,$peer) { $sources[[IO.Path]::GetFileName($path)] = (Get-FileHash -LiteralPath $path).Hash }
if ((Get-FileHash -LiteralPath $owner).Hash -cne $sources['auri.exe']) { throw 'Wrong independent copy' }
$sources | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'inputs.json') -Encoding utf8NoBOM

function Confirm-AurigaDialog([Diagnostics.Process]$Child,[IntPtr]$Handle) {
    $window = [Windows.Automation.AutomationElement]::FromHandle($Handle)
    if ($window.Current.ProcessId -ne $Child.Id -or $window.Current.Name -cne 'Auriga' -or $window.Current.IsOffscreen) {
        throw 'Unexpected dialog owner, title or visibility'
    }
    # 某些 UIA 桥把原生 Static 和 Button 都报告成 Pane。按窗口类、可见性和内容核实。
    $match = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ClassNameProperty, 'Static')
    $texts = @($window.FindAll([Windows.Automation.TreeScope]::Descendants,$match) |
        Where-Object { $_.Current.Name.Length })
    if ($texts.Count -ne 1 -or $texts[0].Current.IsOffscreen -or $texts[0].Current.Name -cne $expectedText) {
        throw 'Expected one visible, fixed native diagnostic'
    }
    if (!$Child.CloseMainWindow()) { throw 'Could not dismiss the verified dialog' }
}

function Test-AurigaRejection([string]$Case,[string]$Directory,[bool]$Smoke,[Diagnostics.Process]$Server) {
    $data = if ($installed -and !$Smoke) { $defaultData } else { Join-Path $Directory 'isolated' }
    $lock = Join-Path $data 'host.lock'
    $created = [IO.File]::GetCreationTimeUtc($lock)
    if (!(Test-AurigaDataLock $lock)) { throw 'Missing lock before launch' }
    if ($Smoke) {
        $cmd = New-AurigaTestCommand $desktop @('--data-dir',$data,'--log-dir',(Join-Path $data 'logs'),'--smoke-exit-after-ready')
    } else {
        if ($installed) {
            Assert-AurigaInstalledPair (Get-AurigaPackageObservation) $installed $folder
            $shortcut = $registeredLink
        } else {
            $shortcut = Join-Path $Directory 'Auriga.lnk'
            New-AurigaShortcut $shortcut $desktop $data
        }
        $cmd = [Diagnostics.ProcessStartInfo]::new($shortcut)
        $cmd.UseShellExecute = $true
    }
    $before = $counter.Total()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $app = [Diagnostics.Process]::Start($cmd)
    try {
        if (!$counter.Includes($app) -or [AurigaChecks.ProcessCount]::Image($app) -ne $desktop) { throw 'Wrong launch' }
        $stamp = $app.StartTime.ToFileTimeUtc()
        if ($Smoke) {
            $errTask = $app.StandardError.ReadToEndAsync()
            $outTask = $app.StandardOutput.ReadToEndAsync()
        }
        $seen = [Collections.Generic.HashSet[long]]::new()
        $shownAt = $null
        $checks = 0
        do {
            $app.Refresh()
            if (!$app.HasExited) {
                $handle = $app.MainWindowHandle
                if ($handle -ne [IntPtr]::Zero -and $seen.Add($handle.ToInt64())) {
                    $shownAt = $clock.ElapsedMilliseconds
                    Confirm-AurigaDialog $app $handle
                }
            }
            if ($created -ne [IO.File]::GetCreationTimeUtc($lock) -or !(Test-AurigaDataLock $lock)) { throw 'Lock changed' }
            if ($Server -and $Server.HasExited) { throw 'Server exited' }
            $checks++
        } while (!$app.WaitForExit(25) -and $clock.ElapsedMilliseconds -lt 15000)
        if (!$app.HasExited) { throw 'Desktop failed to exit' }
        $ms = $clock.ElapsedMilliseconds
        $delta = $counter.Total() - $before
        if ($delta -ne 1 -or $app.ExitCode -ne 1) { throw "Unexpected process count or exit ($delta, $($app.ExitCode))" }
        if ($Smoke) {
            if ($seen.Count -or $errTask.Result.Trim() -cne $expectedDiagnostic -or $outTask.Result.Trim()) { throw 'Smoke diagnostic mismatch' }
        } elseif ($seen.Count -ne 1) { throw 'Expected a visible native rejection' }
        if ($Case -eq 'protocol') {
            $received = Join-Path $Directory 'hello'
            while (![IO.File]::Exists($received)) {
                if ($Server.WaitForExit(15) -or $clock.ElapsedMilliseconds -gt 15000) { throw 'Missing Hello / EOF' }
            }
            if ([int][IO.File]::ReadAllText($received) -ne $app.Id) { throw 'Peer mismatch' }
        }
        if ($Case -ne 'identity') {
            foreach ($file in 'control.db','transcript.db') {
                if (Test-Path -LiteralPath (Join-Path $data $file)) { throw 'Unexpected embedded data' }
            }
        }
        [ordered]@{
            installedShortcut=([bool]$installed -and !$Smoke)
            scenario=$Case; smoke=$Smoke; pid=$app.Id; createdUtcFileTime=$stamp.ToString()
            observedProcesses=$delta; lockObservations=$checks; lockHeld=$true
            dialogCount=$seen.Count; shownMs=$shownAt; visibleText=$(if (!$Smoke) { $expectedText })
            stderr=$(if ($Smoke) { $expectedDiagnostic }); elapsedMs=$ms; exitCode=$app.ExitCode
            helloPidVerifiedAndNoBusinessBytes=$(if ($Case -eq 'protocol') { $true })
        }
    } finally {
        if (!$app.HasExited -and [AurigaChecks.ProcessCount]::Image($app) -eq $desktop) {
            $until = $clock.ElapsedMilliseconds + 7000
            while (!$app.WaitForExit(40) -and $clock.ElapsedMilliseconds -lt $until) {
                $app.Refresh()
                if ($app.MainWindowTitle -ceq 'Auriga') { $null = $app.CloseMainWindow() }
            }
            if (!$app.HasExited) { throw "Test desktop $($app.Id) still open" }
        }
        $app.Dispose()
    }
}

function Invoke-AurigaRejection([string]$Case,[bool]$Smoke) {
    $dir = Join-Path $EvidenceRoot "$Case-$Smoke"
    New-AurigaTestRoot $dir
    $data = if ($installed -and !$Smoke) { $defaultData } else { Join-Path $dir 'isolated' }
    if (Test-Path -LiteralPath $data) { throw 'Existing data directory' }
    $lock = Join-Path $data 'host.lock'
    $holder = $null
    $server = $null
    try {
        if ($Case -eq 'lock') {
            [void][IO.Directory]::CreateDirectory($data)
            $holder = [IO.File]::Open($lock, 'CreateNew', 'ReadWrite', ([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
            $holder.Lock(0,1)
        } else {
            if ($Case -eq 'protocol') {
                $start = New-AurigaTestCommand $peer @('--ignored','--exact','attachment::npkg_008_protocol_peer','--nocapture')
                $start.Environment['AURIGA_TEST_NPKG_PEER'] = $dir
                $null = $start.Environment.Remove('AURIGA_TEST_NPKG_INSTALLED')
                if ($installed -and !$Smoke) { $start.Environment['AURIGA_TEST_NPKG_INSTALLED'] = '1' }
            } else {
                $start = New-AurigaTestCommand $owner @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
            }
            $server = [Diagnostics.Process]::Start($start)
            $serverOut = $server.StandardOutput.ReadToEndAsync()
            $serverErr = $server.StandardError.ReadToEndAsync()
            $clock = [Diagnostics.Stopwatch]::StartNew()
            do {
                if ($Case -eq 'protocol') {
                    if ([IO.File]::Exists((Join-Path $dir 'ready'))) { break }
                } else {
                    $original = Get-AurigaTestStatus $owner $data
                    if ($original -and $original.nodeId -and $original.identityFingerprint -and !$original.remoteGatewayEnabled -and !$original.activeSessions) { break }
                }
                if ($server.WaitForExit(50) -or $clock.ElapsedMilliseconds -gt 10000) { throw 'Server not ready' }
            } while ($true)
        }
        $record = Test-AurigaRejection $Case $dir $Smoke $server
        if ($server) {
            $record.serverPid = $server.Id
            $record.serverCreatedUtcFileTime = $server.StartTime.ToFileTimeUtc().ToString()
        }
        if ($Case -eq 'identity') {
            $after = Get-AurigaTestStatus $owner $data
            if ($server.HasExited -or $after.nodeId -cne $original.nodeId -or
                $after.identityFingerprint -cne $original.identityFingerprint -or
                $after.activeSessions -or $after.remoteGatewayEnabled) { throw 'Unexpected state after rejection' }
            $record.originalIdentityAndState = $true
        }
    } finally {
        if ($holder) { $holder.Dispose() }
        if ($server) {
            try {
                if ($Case -eq 'protocol') {
                    [IO.File]::WriteAllText((Join-Path $dir 'done'),'1')
                } elseif (!$server.HasExited) {
                    $null = & $owner stop --data-dir $data 2>$null
                }
                if (!$server.WaitForExit(15000)) { throw 'Server still running in test root' }
                if ($server.ExitCode -or ($Case -eq 'protocol' -and !$serverOut.Result.Contains('1 passed; 0 failed'))) {
                    throw 'Server did not complete checks'
                }
            } finally { $server.Dispose() }
        }
    }
    if (Test-AurigaDataLock $lock) { throw 'Lock not released' }
    $record.lockReacquired = $true
    $record | ConvertTo-Json -Compress | Tee-Object -FilePath (Join-Path $dir 'result.json')
}

$counter = [AurigaChecks.ProcessCount]::new()
try {
    foreach ($case in $Cases) {
        foreach ($smoke in $false,$true) { Invoke-AurigaRejection $case $smoke }
    }
} finally { $counter.Dispose() }
foreach ($path in $desktop,$node,$peer) {
    if ($sources[[IO.Path]::GetFileName($path)] -cne (Get-FileHash -LiteralPath $path).Hash) { throw 'Program changed' }
}
