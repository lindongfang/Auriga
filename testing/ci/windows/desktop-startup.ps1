#Requires -Version 7.4
# NPKG-007。启动到可操作及完成首次交互，单列于 boot_t0 起算的 DESK-003 之外。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$AcpMock,
    [Parameter(Mandatory)][string]$CodexMock,
    [Parameter(Mandatory)][string]$PeerTest,
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [switch]$Diagnostic,
    [switch]$Recovery
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
. "$PSScriptRoot/desktop-drivers.ps1"
. "$PSScriptRoot/workbench-controls.ps1"
. "$PSScriptRoot/desktop-attach-metrics.ps1"
. "$PSScriptRoot/node-observation.ps1"
if (![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) { throw 'Interactive desktop required' }
New-AurigaTestRoot $EvidenceRoot
$other = Join-Path $EvidenceRoot 'other'
New-AurigaTestRoot $other
$test = @{
    Node=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri.exe')).FullName
    Desktop=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri-desktop.exe')).FullName
    Peer=(Get-Item -LiteralPath $PeerTest).FullName
    Run=$null; Owner=$null; App=$null; Status=$null; UI=$null; Other=$other
}
$rounds = if ($Diagnostic) { 1 } else { 5 }
$archive = Join-Path $EvidenceRoot 'timings.jsonl'
$script:misses = 0
$script:hotMisses = 0

function Write-AurigaTiming([hashtable]$Facts) {
    $Facts.diagnostic = [bool]$Diagnostic
    $Facts.at = [DateTime]::UtcNow.ToString('o')
    $Facts | ConvertTo-Json -Compress | Tee-Object -FilePath $archive -Append
}

function Start-AurigaRunningNode {
    $data = $test.Run.Data
    $info = New-AurigaTestCommand $test.Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
    Start-AurigaForegroundOwner $test $info
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(Get-AurigaTestStatus $test.Node $data ([int][Math]::Min(5000L,12000L-$clock.ElapsedMilliseconds)))) {
        if ($test.Owner.WaitForExit(50) -or $clock.ElapsedMilliseconds -gt 12000) { throw 'Missing foreground node' }
    }
    Assert-AurigaDaemon $test -CheckFiles
    Write-AurigaTiming @{event='existing'; pid=$test.Owner.Id; created=$test.Owner.StartTime.ToFileTimeUtc().ToString()}
}

function Measure-AurigaWindow([string]$Group,[int]$Round) {
    if ($Group -eq 'initial') {
        $test.Run = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
        $test.Status = $null
        if (Get-ChildItem -LiteralPath $test.Run.Data -Force | Where-Object Name -ne 'harness-config.json') { throw 'Not a fresh root' }
    }
    if ($Group -eq 'hot') { Assert-AurigaDaemon $test }
    elseif ($test.Owner) { throw 'Old node still present' }
    $observed = @(Read-AurigaDriverEvents $test.Run 'agy' | Where-Object event -eq 'session/prompt').Count
    $title = "Npkg$Group$Round"
    $test.Run.Workspace = Join-Path $test.Run.Root $title
    New-AurigaTestRoot $test.Run.Workspace
    $boundary = Get-AurigaLogBoundary $test.Run.Data
    Open-AurigaWorkbench $test -MeasureAttach:($Group -eq 'hot')
    New-AurigaConversation $test $title 'agy'
    Assert-AurigaDaemon $test -CheckFiles
    if ($Group -ne 'hot' -and $test.Owner.StartTime -lt $test.App.StartTime) { throw 'Already running' }
    if ($Group -ne 'initial') {
        # 逐轮观察上一轮的会话，避免更早的条目被滚到可见区之外。
        $null = Wait-AurigaControl $test "*$($test.PreviousTitle)*" 'aw-thread-select-btn'
    }
    $test.PreviousTitle = $title
    Send-AurigaSyntheticPrompt $test 'acp-resume' $title
    $null = Wait-AurigaControl $test '*acp-resume-started*'
    $records = @(Read-AurigaDriverEvents $test.Run 'agy')
    $all = @($records | Where-Object event -eq 'session/prompt')
    $done = @($records | Where-Object event -eq 'terminal')
    if ($all.Count -ne $observed+1 -or $done.Count -ne $all.Count -or
        @($all | Where-Object {!$_.noOverrides -or !$_.oneText}).Count -or
        @($done | Where-Object cancel).Count) { throw 'Wrong number of accepted turns' }
    Assert-AurigaWindow $test
    $entry = @{event='window'; group=$Group; round=$Round; pid=$test.Owner.Id
        created=$test.Owner.StartTime.ToFileTimeUtc().ToString(); desktopPid=$test.App.Id
        desktopCreated=$test.App.StartTime.ToFileTimeUtc().ToString(); sameUser=$true; exclusiveFiles=3
        version=$test.Status.productVersion; protocol=$test.Protocol; protection=$test.Status.keyProtection
        windowMs=$test.WindowMs; automationMs=$test.AutomationMs
        enabledMs=$test.ReadyMs; dialogMs=$test.InteractionMs; accepted=$all.Count; otherRootOffline=$true}
    Close-AurigaIdleWindow $test
    Assert-AurigaDaemon $test
    $entry.coldWithinBudget = if ($Group -ne 'hot') { $test.InteractionMs -le 1500.0 } else { $null }
    $entry.hotWithinBudget = $null
    $entry.attachHandshakeMs = $null
    Confirm-AurigaAttachTime $boundary $entry
    if ($entry.coldWithinBudget -eq $false) { $script:misses++ }
    if ($entry.hotWithinBudget -eq $false) { $script:hotMisses++ }
    Write-AurigaTiming $entry
    if ($Group -ne 'hot' -or $Round -eq $rounds) {
        Stop-AurigaObservedNode $test
        Write-AurigaTiming @{event='exit'; group=$Group; round=$Round; pid=$entry.pid; endpoint=$false; lockReleased=$true}
    }
}

function Wait-AurigaRecoveryCatalog {
    # “新建”早于驱动目录可用。在当前窗口读到本轮已配置的两个选项再关闭弹窗。
    # 不创建会话、不补发探测，也不把失联准备时间计入三组启动时间。
    Invoke-AurigaButton $test '新建' 'aw-sidebar-new-btn'
    $null = Wait-AurigaControl $test '新建项目会话' 'aw-modal-content'
    foreach ($entry in 'Antigravity','Codex') {
        $null = Wait-AurigaControl $test $entry 'aw-modal-chip*'
    }
    Invoke-AurigaButton $test '取消' 'aw-modal-btn'
    $null = Wait-AurigaControl $test '新建' 'aw-sidebar-new-btn'
    $proof = Get-AurigaDriverProof $test
    Write-AurigaTiming @{event='catalog'; observed=$proof.starts.Count}
}

function Test-AurigaExplicitReconnect {
    $test.Run = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
    foreach ($choice in 'leave','reconnect') {
        Open-AurigaWorkbench $test
        Assert-AurigaDaemon $test -CheckFiles
        Wait-AurigaRecoveryCatalog
        $before = $test.Owner.StartTime.ToFileTimeUtc().ToString()
        $old = $test.Owner.Id
        Stop-AurigaObservedNode $test
        $null = Wait-AurigaControl $test '重新连接宿主' 'aw-settings-btn aw-settings-btn-primary'
        $null = Wait-AurigaControl $test '*后台宿主连接已断开*'
        if ($test.App.WaitForExit(500) -or (Get-AurigaTestStatus $test.Node $test.Run.Data)) { throw 'Unexpected exit or automatic reconnect' }
        Get-AurigaEndpointProcess $test -Exited
        Write-AurigaTiming @{event='offline'; choice=$choice; oldPid=$old; created=$before; desktop=$test.App.Id; automatic=$false}
        if ($choice -eq 'leave') {
            Close-AurigaIdleWindow $test
            Get-AurigaEndpointProcess $test -Exited
            Write-AurigaTiming @{event='leftOffline'; exited=$true; restart=$false}
            continue
        }
        Confirm-AurigaDriverRestart $test
        $test.Scope.Pending = $true
        Invoke-AurigaButton $test '重新连接宿主' 'aw-settings-btn aw-settings-btn-primary'
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while (!(Get-AurigaTestStatus $test.Node $test.Run.Data ([int][Math]::Min(5000L,9000L-$clock.ElapsedMilliseconds)))) {
            if ($test.App.WaitForExit(70) -or $clock.ElapsedMilliseconds -gt 9000) { throw 'Missing replacement host' }
        }
        Assert-AurigaDaemon $test -CheckFiles
        if ($test.Owner.StartTime.ToFileTimeUtc().ToString() -ceq $before) { throw 'Expected replacement' }
        New-AurigaConversation $test 'NpkgAfterReattach' 'agy'
        Send-AurigaSyntheticPrompt $test 'acp-resume' 'NpkgAfterReattach'
        $null = Wait-AurigaControl $test '*acp-resume-started*'
        $records = @(Read-AurigaDriverEvents $test.Run 'agy')
        if (@($records | Where-Object event -eq 'session/prompt').Count -ne 1 -or
            @($records | Where-Object event -eq 'terminal').Count -ne 1) { throw 'Missing or duplicate response' }
        Write-AurigaTiming @{event='reconnected'; pid=$test.Owner.Id; created=$test.Owner.StartTime.ToFileTimeUtc().ToString()
            desktop=$test.App.Id; sameIdentity=$true; received=1}
        Close-AurigaIdleWindow $test
        Assert-AurigaDaemon $test
        Stop-AurigaObservedNode $test
    }
}

$completed = $false
try {
    $invalid = [Diagnostics.Process]::Start((New-AurigaTestCommand $test.Desktop @('--mode','remote-only','--data-dir',$other)))
    try {
        $stamp = $invalid.StartTime.ToFileTimeUtc()
        if (!$invalid.WaitForExit(5000) -or $invalid.ExitCode -ne 2 -or (Get-ChildItem -LiteralPath $other -Force)) { throw 'Removed --mode accepted' }
    } finally {
        try { if (!$invalid.HasExited) { Stop-AurigaTestChild $invalid $test.Desktop $stamp } }
        catch { [Console]::Error.WriteLine('Invalid-mode desktop cleanup failed') }
        finally { $invalid.Dispose() }
    }
    Write-AurigaTiming @{event='start'; modeExit=2; nodeSha256=(Get-FileHash $test.Node).Hash
        desktopSha256=(Get-FileHash $test.Desktop).Hash; acpSha256=(Get-FileHash $AcpMock).Hash; codexSha256=(Get-FileHash $CodexMock).Hash}
    if ($Recovery) {
        Test-AurigaExplicitReconnect
    } else {
        foreach ($kind in 'initial','cold','hot') {
            if ($kind -eq 'hot') { Start-AurigaRunningNode }
            foreach ($round in 1..$rounds) { Measure-AurigaWindow $kind $round }
        }
    }
    $completed = $true
} finally {
    Close-AurigaTestRun $test -Failed:(!$completed)
}
if ($Recovery) {
    Write-AurigaTiming @{event='finished'; offlineClose=$true; explicitReconnect=$true; driverExitConfirmed=$true}
} else {
    Write-AurigaTiming @{event='finished'; groups=3; samplesPerGroup=$rounds; driverExitConfirmed=$true
        coldOverBudget=$script:misses; hotOverBudget=$script:hotMisses}
    if (!$Diagnostic -and ($script:misses -or $script:hotMisses)) { throw 'Window or hot attach exceeded budget' }
}
