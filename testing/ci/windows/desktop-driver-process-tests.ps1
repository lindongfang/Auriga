#Requires -Version 7.4
# NPKG-007 的反例。用本次直接启动的外置程序检查观察器，无窗口、无安装、无真实驱动。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [Parameter(Mandatory)][string]$Node,
    [Parameter(Mandatory)][string]$AcpMock,
    [Parameter(Mandatory)][string]$CodexMock
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
. "$PSScriptRoot/desktop-drivers.ps1"
New-AurigaTestRoot $EvidenceRoot
$Node = (Get-Item -LiteralPath $Node).FullName

function New-TestTrial {
    $trial = @{
        Run=(New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock)
        Node=$Node; Desktop=$null; App=$null; Owner=$null
    }
    Initialize-AurigaTestRun $trial
    $trial
}

function Assert-Refused([scriptblock]$Action,[string]$Expected) {
    try { $null = & $Action } catch {
        if ($_.Exception.Message -cne $Expected) { throw }
        return
    }
    throw "Missing refusal ($Expected)"
}

function Start-Direct($Run,[string]$Kind,[string[]]$Parameters) {
    $info = New-AurigaTestCommand $Run.Programs[$Kind] $Parameters
    $info.RedirectStandardInput = $true
    $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $info.WorkingDirectory = $Run.Workspace
    if ($Kind -eq 'codex') {
        $info.WorkingDirectory = Join-Path $Run.Data 'runtime/codex-empty-cwd'
        foreach ($folder in (Join-Path $Run.Data 'runtime'),$info.WorkingDirectory) {
            if (![IO.Directory]::Exists($folder)) { New-AurigaTestRoot $folder }
        }
    }
    [Diagnostics.Process]::Start($info)
}

function Release-Direct([Diagnostics.Process]$Child) {
    try {
        if (!$Child.HasExited) {
            $Child.StandardInput.Close()
            if (!$Child.WaitForExit(2000)) {
                Stop-AurigaTestChild $Child $Child.StartInfo.FileName $Child.StartTime.ToFileTimeUtc()
                throw 'Direct process needed emergency cleanup'
            }
        }
    } finally { $Child.Dispose() }
}

function Test-Unreported([string]$Kind,[string[]]$Parameters) {
    $trial = New-TestTrial
    try {
        $child = Start-Direct $trial.Run $Kind $Parameters
        try {
            $child.StandardInput.Close()
            if (!$child.WaitForExit(4000) -or $child.ExitCode -or
                @(Read-AurigaDriverEvents $trial.Run $Kind).Count) { throw 'Expected silent standby' }
            $proof = $trial.Counter.Snapshot()
            if ($proof.Drivers.Length -ne 1 -or !$proof.Drivers[0].Exited -or
                $proof.Drivers[0].Pid -ne $child.Id -or
                $proof.Drivers[0].Created -ne $child.StartTime.ToFileTimeUtc()) { throw 'Short process not observed' }
            Assert-Refused { Get-AurigaDriverProof $trial } 'Unreported driver launch'
            "unreported=$Kind arguments=$($Parameters.Length) exited=true records=0 refused=true"
        } finally { Release-Direct $child }
        Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver audit or exit)'
    } finally { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
}

function Read-Reply($Child) {
    $line = $Child.StandardOutput.ReadLineAsync()
    if (!$line.Wait(3000) -or !$line.Result) { throw 'Missing ACP reply' }
    $line.Result | ConvertFrom-Json
}

function Send-Request($Child,[int]$Number,[string]$Method,$Parameters) {
    $request = @{jsonrpc='2.0';id=$Number;method=$Method;params=$Parameters}
    $Child.StandardInput.WriteLine(($request | ConvertTo-Json -Compress -Depth 6))
}

function Complete-HeldTurn($Child,$Workspace,[string]$Previous) {
    Send-Request $Child 1 'initialize' @{protocolVersion=2}
    if ((Read-Reply $Child).id -ne 1) { throw 'Expected ACP initialization' }
    if (!$Previous) { Send-Request $Child 2 'session/new' @{cwd=$Workspace;mcpServers=@()} }
    else { Send-Request $Child 2 'session/resume' @{cwd=$Workspace;sessionId=$Previous} }
    $native = (Read-Reply $Child).result.sessionId
    if (!$native -or ($Previous -and $Previous -cne $native)) { throw 'Unexpected native session' }
    Send-Request $Child 3 'session/prompt' @{sessionId=$native;prompt=@(@{type='text';text='npkg-acp-resume'})}
    if ((Read-Reply $Child).method -cne 'session/update' -or
        (Read-Reply $Child).result.stopReason -cne 'end_turn') { throw 'Expected ACP terminal' }
    $native
}

function Start-TestOwner($Trial) {
    $data = $Trial.Run.Data
    $info = New-AurigaTestCommand $Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data logs))
    Start-AurigaForegroundOwner $Trial $info
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(Get-AurigaTestStatus $Node $data)) {
        if ($Trial.Owner.WaitForExit(40) -or $clock.ElapsedMilliseconds -ge 12000) { throw 'No test owner' }
    }
}

function Complete-HeldCodex($Child,$Run,[string]$Previous) {
    function Send-Codex($Request) { $Child.StandardInput.WriteLine(($Request | ConvertTo-Json -Compress -Depth 7)) }
    Send-Codex @{id=1;method='initialize';params=@{clientInfo=@{name='test';version='1'}}}
    if ((Read-Reply $Child).id -ne 1) { throw 'Expected Codex initialization' }
    Send-Codex @{method='initialized'}
    if (!$Previous) { Send-Codex @{id=2;method='thread/start';params=@{cwd=$Run.Workspace}} }
    else {
        $workspace = Join-Path $Run.Root 'workspace-b'
        New-AurigaTestRoot $workspace
        Send-Codex @{id=2;method='thread/resume';params=@{cwd=$workspace;threadId=$Previous}}
    }
    $native = (Read-Reply $Child).result.thread.id
    if (!$native -or ($Previous -and $Previous -cne $native)) { throw 'Unexpected native thread' }
    Send-Codex @{id=3;method='model/list';params=@{}}
    if ((Read-Reply $Child).id -ne 3) { throw 'Missing Codex list' }
    Send-Codex @{id=4;method='turn/start';params=@{threadId=$native;input=@(@{type='text';text='npkg-codex-resume'})}}
    if ((Read-Reply $Child).id -ne 4 -or
        (Read-Reply $Child).method -cne 'turn/started' -or
        (Read-Reply $Child).method -cne 'item/agentMessage/delta' -or
        (Read-Reply $Child).params.turn.status -cne 'completed') { throw 'Expected Codex terminal' }
    $native
}

function Start-HeldDriver($Trial,$Children,[string]$Kind,[string]$Previous='') {
    $arguments = if ($Kind -eq 'agy') { 'acp' } else { 'app-server'; '--stdio' }
    $child = Start-Direct $Trial.Run $Kind $arguments
    $Children.Add($child)
    if ($Kind -eq 'agy') { Complete-HeldTurn $child $Trial.Run.Workspace $Previous }
    else { Complete-HeldCodex $child $Trial.Run $Previous }
}

function Test-HeldAfterTerminal([string]$Kind,[string]$Phase) {
    $trial = New-TestTrial
    $children = [Collections.Generic.List[Diagnostics.Process]]::new()
    $other = $null
    try {
        $outside = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
        $arguments = if ($Kind -eq 'agy') { 'acp' } else { 'app-server'; '--stdio' }
        $other = Start-Direct $outside $Kind $arguments
        Start-TestOwner $trial
        $native = Start-HeldDriver $trial $children $Kind
        $expected = 1
        if ($Phase -eq 'finished') {
            # 只有正常停机的独立样本才允许进入恢复分支。恢复后另起一个活跃对照。
            $children[0].StandardInput.Close()
            if (!$children[0].WaitForExit(2000) -or $children[0].ExitCode) { throw 'First turn did not exit' }
            Stop-AurigaForegroundOwner $trial
            Start-TestOwner $trial
            $null = Start-HeldDriver $trial $children $Kind $native
            $null = Start-HeldDriver $trial $children $Kind
            $expected = 2
        }
        Assert-Refused { Stop-AurigaForegroundOwner $trial } 'Live test driver after shutdown'
        Assert-AurigaTestOffline $trial.Run.Data
        $proof = Get-AurigaDriverProof $trial
        if ($proof.starts.Count -ne $children.Count -or
            @($proof.starts | Where-Object { !$_.exited }).Count -ne $expected -or
            @(Read-AurigaDriverEvents $trial.Run $Kind | Where-Object event -eq 'terminal').Count -ne $children.Count) {
            throw 'Wrong count of held drivers'
        }
        Assert-Refused { Get-AurigaDriverProof $trial -Stopped } 'Live test driver after shutdown'
        Assert-Refused { Start-TestOwner $trial } 'Live test driver after shutdown'
        if ($trial.Owner) { throw 'Restart with held driver' }
        "driver=$Kind phase=$Phase terminal=$($children.Count) alive=$expected offline=true refused=true restart=false"
        Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver audit or exit)'
        if ($other.HasExited -or @($children | Where-Object { !$_.WaitForExit(100) }).Count) {
            throw 'Driver cleanup not confined to test run'
        }
        'afterClose=0 otherRootAlive=true'
    } finally {
        try { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
        finally {
            foreach ($child in $children) { Release-Direct $child }
            if ($other) { Release-Direct $other }
        }
    }
}

function Test-LateExit([string]$Kind,[switch]$Cleanup) {
    $trial = New-TestTrial
    $children = [Collections.Generic.List[Diagnostics.Process]]::new()
    $timer = [PowerShell]::Create()
    $ready = [Threading.ManualResetEventSlim]::new()
    $go = [Threading.ManualResetEventSlim]::new()
    try {
        Start-TestOwner $trial
        $null = Start-HeldDriver $trial $children $Kind
        $child = $children[0]
        # 单独测阶段审计和最终清理。仅停本次节点，跳过两者共用的前置停机审计。
        Stop-AurigaNodeAndConfirm $trial.Owner $Node $trial.Run.Data $trial.Scope.OwnerTime
        $trial.Owner.Dispose()
        $trial.Owner = $null
        $trial.Scope.Pending = $false
        $trial.Scope.OwnerTime = 0L
        $null = $timer.AddScript({
            param($Child,$Ready,$Go)
            $Ready.Set()
            if (!$Go.Wait(5000)) { throw 'Missing checkpoint' }
            if (!$Child.WaitForExit(650)) { $Child.StandardInput.Close(); 'released' }
            else { 'cleaned' }
        }).AddArgument($child).AddArgument($ready).AddArgument($go)
        $pending = $timer.BeginInvoke()
        if (!$ready.Wait(5000) -or $child.HasExited) { throw 'Not held at checkpoint' }
        $go.Set()
        if ($Cleanup) {
            Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver audit or exit)'
        } else {
            Assert-Refused { Get-AurigaDriverProof $trial -Stopped } 'Live test driver after shutdown'
        }
        if (!$pending.AsyncWaitHandle.WaitOne(4000)) { throw 'Missing delayed release' }
        $result = $timer.EndInvoke($pending)
        if ($timer.HadErrors -or $result.Count -ne 1 -or (!$Cleanup -and $result[0] -cne 'released') -or
            !$child.WaitForExit(2000)) { throw 'Delayed exit not confirmed' }
        if (!$Cleanup) {
            Assert-Refused { Start-TestOwner $trial } 'Previous driver shutdown audit failed'
            Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver audit or exit)'
        }
        "driver=$Kind cleanup=$([bool]$Cleanup) delayMs=650 result=$($result[0]) refused=true afterClose=0"
    } finally {
        $go.Set()
        try { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
        finally {
            $timer.Dispose()
            $ready.Dispose()
            $go.Dispose()
            foreach ($child in $children) { Release-Direct $child }
        }
    }
}

function Test-OwnerCleanup([string]$Kind) {
    $trial = New-TestTrial
    $children = [Collections.Generic.List[Diagnostics.Process]]::new()
    try {
        Start-TestOwner $trial
        $null = Start-HeldDriver $trial $children $Kind
        Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver at node exit, driver audit or exit)'
        Assert-AurigaTestOffline $trial.Run.Data
        if ($trial.Owner -or !$children[0].WaitForExit(100)) { throw 'Incomplete owner cleanup' }
        "driver=$Kind ownerAtCleanup=true firstLiveRefused=true offline=true afterClose=0"
    } finally {
        try { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
        finally { foreach ($child in $children) { Release-Direct $child } }
    }
}

function Test-StartAfterStop([string]$Kind) {
    $trial = New-TestTrial
    $children = [Collections.Generic.List[Diagnostics.Process]]::new()
    try {
        Start-TestOwner $trial
        Stop-AurigaForegroundOwner $trial
        $null = Start-HeldDriver $trial $children $Kind
        $children[0].StandardInput.Close()
        if (!$children[0].WaitForExit(2000) -or $children[0].ExitCode) { throw 'Unexpected driver exit' }
        Assert-Refused { Start-TestOwner $trial } 'New test driver after shutdown'
        if ($trial.Owner) { throw 'Restart with post-stop launch' }
        Assert-Refused { Close-AurigaTestRun $trial } 'Desktop emergency cleanup (driver audit or exit)'
        "driver=$Kind postStopLaunch=1 exited=true restart=false refused=true"
    } finally {
        try { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
        finally { foreach ($child in $children) { Release-Direct $child } }
    }
}

function Test-InterruptedCleanup([switch]$Cancel) {
    $trial = New-TestTrial
    $child = Start-Direct $trial.Run 'agy' @('acp')
    $pipeline = [PowerShell]::Create()
    $ready = [Threading.ManualResetEventSlim]::new()
    try {
        $null = Complete-HeldTurn $child $trial.Run.Workspace ''
        if ($child.HasExited) { throw 'Not held' }
        if ($Cancel) {
            # 只停止本次独立管道，保留原始进程句柄在外部核实。
            $null = $pipeline.AddScript({
                param($Directory,$Trial,$Ready)
                $ErrorActionPreference = 'Stop'
                . (Join-Path $Directory 'desktop-observation.ps1')
                . (Join-Path $Directory 'desktop-drivers.ps1')
                try {
                    $Ready.Set()
                    Start-Sleep -Seconds 15
                } finally { Close-AurigaTestRun $Trial -Failed }
            }).AddArgument($PSScriptRoot).AddArgument($trial).AddArgument($ready)
            $running = $pipeline.BeginInvoke()
            if (!$ready.Wait(4000) -or $running.IsCompleted) { throw 'No cancellation target' }
            $stop = $pipeline.BeginStop($null,$null)
            if (!$stop.AsyncWaitHandle.WaitOne(10000)) { throw 'Cancellation cleanup timed out' }
            $pipeline.EndStop($stop)
        } else {
            Assert-Refused {
                try { throw 'Original observation failure' }
                finally { Close-AurigaTestRun $trial -Failed }
            } 'Original observation failure'
        }
        if ($trial.Counter -or !$child.WaitForExit(100)) { throw 'Interrupted cleanup lost test driver' }
        "interrupted=true cancelled=$([bool]$Cancel) reaped=true"
    } finally {
        try { if ($trial.Counter) { Close-AurigaTestRun $trial -Failed } }
        finally {
            $ready.Dispose()
            $pipeline.Dispose()
            Release-Direct $child
        }
    }
}

foreach ($kind in 'agy','codex') {
    Test-Unreported $kind @()
    Test-Unreported $kind @('unexpected')
    Test-HeldAfterTerminal $kind stopped
    Test-HeldAfterTerminal $kind finished
    Test-LateExit $kind
    Test-LateExit $kind -Cleanup
    Test-OwnerCleanup $kind
    Test-StartAfterStop $kind
}
Test-InterruptedCleanup
Test-InterruptedCleanup -Cancel
