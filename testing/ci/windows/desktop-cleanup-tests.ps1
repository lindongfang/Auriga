#Requires -Version 7.4
# 仅在空的专用测试目录中运行。无需桌面、管理员权限、安装操作或真实驱动。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [string]$Node,
    [switch]$Hold,
    [switch]$LockOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($Hold) {
    if ($LockOnly) {
        $lock = [IO.File]::Open((Join-Path $EvidenceRoot 'host.lock'),'CreateNew','ReadWrite',([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
        $lock.Lock(0,1)
    }
    $self = [Diagnostics.Process]::GetCurrentProcess()
    $token = "$($self.Id) $($self.StartTime.ToFileTimeUtc())"
    $file = [IO.File]::Open((Join-Path $EvidenceRoot 'worker'),'CreateNew','Write')
    try { $file.Write([Text.Encoding]::ASCII.GetBytes($token)) } finally { $file.Dispose() }
    [Threading.Thread]::Sleep(20000)
    if ($LockOnly) { $lock.Dispose() }
    return
}
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
New-AurigaTestRoot $EvidenceRoot
$Node = (Get-Item -LiteralPath $Node).FullName
$pwsh = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName

function New-CleanupTrial {
    $nonce = [Guid]::NewGuid().ToString('N')
    $root = Join-Path $EvidenceRoot "npkg-$nonce"
    New-AurigaTestRoot $root
    $data = Join-Path $root 'data'
    New-AurigaTestRoot $data
    $trial = @{ Node=$Node; Desktop=$pwsh; Owner=$null; App=$null; Run=@{ Root=$root; Nonce=$nonce; Data=$data } }
    Initialize-AurigaTestRun $trial
    $trial
}

function Start-CleanupTrial($Trial) {
    $data = $Trial.Run.Data
    $info = New-AurigaTestCommand $Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data logs))
    Start-AurigaForegroundOwner $Trial $info
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(Get-AurigaTestStatus $Node $data)) {
        if ($Trial.Owner.WaitForExit(25) -or $clock.ElapsedMilliseconds -ge 8000) { throw 'No trial owner' }
    }
    if ([AurigaChecks.TestEndpoint]::Peer($data) -ne $Trial.Owner.Id) { throw 'Unexpected owner' }
}

function New-HeldTool([string]$Directory) {
    New-AurigaTestCommand $pwsh @('-NoProfile','-NonInteractive','-File',$PSCommandPath,'-Hold','-EvidenceRoot',$Directory)
}

function Assert-WorkerExited([string]$Directory) {
    $identity = [IO.File]::ReadAllText((Join-Path $Directory 'worker')).Split(' ')
    try { $worker = [Diagnostics.Process]::GetProcessById([int]$identity[0]) } catch [ArgumentException] { return }
    try {
        if (!$worker.HasExited -and $worker.StartTime.ToFileTimeUtc() -eq [long]$identity[1]) { throw 'Test worker survived' }
    } finally { $worker.Dispose() }
}

$clock = [Diagnostics.Stopwatch]::StartNew()
try {
    $null = Invoke-AurigaTestTool (New-HeldTool $EvidenceRoot) 2000
    throw 'Hung command accepted'
} catch {
    if ($_.Exception.Message -cne 'Test tool timed out' -or $clock.ElapsedMilliseconds -ge 6000) { throw }
}
Assert-WorkerExited $EvidenceRoot
Write-Output 'hung-tool deadline=true reaped=true'

# 取消只送给独立的测试管道。不能用全局 Ctrl+C 干扰操作者或其他任务。
$folder = Join-Path $EvidenceRoot 'cancel'
New-AurigaTestRoot $folder
$pipeline = [PowerShell]::Create()
try {
    $null = $pipeline.AddScript({
        param($Directory,$Command)
        . (Join-Path $Directory 'desktop-observation.ps1')
        Invoke-AurigaTestTool $Command 15000
    }).AddArgument($PSScriptRoot).AddArgument((New-HeldTool $folder))
    $running = $pipeline.BeginInvoke()
    $clock.Restart()
    while (![IO.File]::Exists((Join-Path $folder 'worker'))) {
        if ($running.IsCompleted -or $clock.ElapsedMilliseconds -ge 5000) { throw 'No cancellation target' }
        [Threading.Thread]::Sleep(20)
    }
    $cancel = $pipeline.BeginStop($null,$null)
    if (!$cancel.AsyncWaitHandle.WaitOne(5000)) { throw 'Cancellation deadline expired' }
    $pipeline.EndStop($cancel)
    Assert-WorkerExited $folder
} finally { $pipeline.Dispose() }
Write-Output 'cancelled-pipeline tool-reaped=true'

$a = New-CleanupTrial
$b = New-CleanupTrial
$passed = $false
try {
    $a.App = [Diagnostics.Process]::Start((New-HeldTool $a.Run.Root))
    $a.Scope.AppTime = $a.App.StartTime.ToFileTimeUtc()
    $a.Scope.Pending = $true
    Start-CleanupTrial $a
    Start-CleanupTrial $b
    foreach ($wrong in 'stamp','image','root') {
        $stamp = $a.Scope.OwnerTime
        $image = $a.Node
        $data = $a.Run.Data
        if ($wrong -eq 'stamp') { $stamp++ }
        if ($wrong -eq 'image') { $image = $pwsh }
        if ($wrong -eq 'root') { $data = $b.Run.Data }
        $rejected = $false
        try { Stop-AurigaNodeAndConfirm $a.Owner $image $data $stamp }
        catch { $rejected = $true }
        if (!$rejected -or $a.Owner.HasExited -or $b.Owner.HasExited) { throw 'Unsafe rejection' }
    }
    Write-Output 'same-pid-wrong-creation rejected=true wrong-image=true wrong-root=true both-alive=true'
    # 先模拟状态探针尚未交付 Owner 就被取消。必须独立用管道发现节点，保留原错误。
    $known = $a.Owner
    $a.Owner = $null
    $a.Scope.OwnerTime = 0L
    try {
        try { throw 'Synthetic cancellation' }
        finally { Close-AurigaTestRun $a -Failed }
    } catch {
        if ($_.Exception.Message -cne 'Synthetic cancellation') { throw }
    } finally {
        try {
            if (!$known.HasExited) {
                Stop-AurigaTestChild $known $a.Node $known.StartTime.ToFileTimeUtc()
                throw 'Original node remained'
            }
        } finally { $known.Dispose() }
    }
    Assert-WorkerExited $a.Run.Root
    Assert-AurigaTestOffline $a.Run.Data
    if ($b.Owner.HasExited -or !(Get-AurigaTestStatus $Node $b.Run.Data)) { throw 'Unrelated node changed' }
    Write-Output 'cancelled=true unclosable-window-reaped=true node-recovered=true other-root-live=true original-error=true'
    Stop-AurigaForegroundOwner $b
    Assert-AurigaTestOffline $b.Run.Data
    $passed = $true
} finally {
    try { if ($a.Counter) { Close-AurigaTestRun $a -Failed:(!$passed) } }
    finally { Close-AurigaTestRun $b -Failed:(!$passed) }
}
Write-Output 'both-offline=true locks-reacquired=true'

# 卡在已取得本次目录锁、尚未开放端点的启动阶段，不能依赖状态命令或管道定位。
$c = New-CleanupTrial
$c.Scope.Node = $pwsh
$c.Scope.AppTime = [DateTime]::UtcNow.ToFileTimeUtc()
$c.Scope.Pending = $true
$cmd = New-HeldTool $c.Run.Data
$cmd.ArgumentList.Add('-LockOnly')
$held = [Diagnostics.Process]::Start($cmd)
try {
    $created = $held.StartTime.ToFileTimeUtc()
    $clock.Restart()
    while (![IO.File]::Exists((Join-Path $c.Run.Data 'worker'))) {
        if ($held.WaitForExit(25) -or $clock.ElapsedMilliseconds -ge 5000) { throw 'No stalled owner' }
    }
    if (!$c.Counter.Includes($held) -or !(Test-AurigaDataLock (Join-Path $c.Run.Data 'host.lock'))) { throw 'Not stalled' }
    Close-AurigaTestRun $c -Failed
    if (!$held.HasExited -or $clock.ElapsedMilliseconds -ge 12000) { throw 'Stalled owner survived' }
    Assert-AurigaTestOffline $c.Run.Data
} finally {
    try { if (!$held.HasExited) { Stop-AurigaTestChild $held $pwsh $created } }
    finally { $held.Dispose() }
}
Write-Output 'pre-bind-stall owned-lock=true reaped=true'
