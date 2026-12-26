#Requires -Version 7.4
# IVS-009 / NPKG-007。普通 Vue 窗口，不带 --smoke-exit-after-ready。须单独启动 pwsh -NoProfile -File。
[CmdletBinding(DefaultParameterSetName='Timing')]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$AcpMock,
    [Parameter(Mandatory)][string]$CodexMock,
    [Parameter(Mandatory)][string]$PeerTest,
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [Parameter(ParameterSetName='Timing')]
    [Parameter(ParameterSetName='Recovery')]
    [Parameter(ParameterSetName='Continuity')]
    [switch]$Diagnostic,
    [Parameter(ParameterSetName='Recovery')][switch]$Recovery,
    [Parameter(ParameterSetName='Continuity')][ValidateSet('active','approval')][string]$Scenario
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($MyInvocation.InvocationName -eq '.' -or !$IsWindows -or
    ![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
    throw 'Use pwsh -NoProfile -File in a dedicated interactive Windows session'
}
if (![IO.Path]::IsPathFullyQualified($EvidenceRoot) -or (Test-Path -LiteralPath $EvidenceRoot)) {
    throw 'Missing fresh evidence root'
}
$parent = [IO.Path]::GetDirectoryName($EvidenceRoot)
if (!(Test-Path -LiteralPath $parent -PathType Container) -or
    ([IO.File]::GetAttributes($parent) -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe evidence parent' }

$ci = Join-Path $PSScriptRoot '../../ci/windows'
# 所有者探针也限本次测试区域。以下只影响本次独立的 pwsh 及其子进程。
$env:TMP = $env:TEMP = $parent
. "$ci/../windows-owner.ps1"
. "$ci/desktop-observation.ps1"
. "$ci/desktop-drivers.ps1"
. "$ci/node-observation.ps1"
. "$ci/desktop-model.ps1"
. "$ci/workbench-controls.ps1"
. "$ci/desktop-attach-metrics.ps1"
. "$PSScriptRoot/vue-window-timing-controls.ps1"
. "$PSScriptRoot/vue-window-timing-actions.ps1"
New-AurigaTestRoot $EvidenceRoot
$other = Join-Path $EvidenceRoot 'other'
New-AurigaTestRoot $other
$profileRoot = Join-Path $EvidenceRoot 'profile'
New-AurigaTestRoot $profileRoot
foreach ($sub in 'Local','Roaming','tmp','.codex') { New-AurigaTestRoot (Join-Path $profileRoot $sub) }

# 对端观测和清理也经统一工厂。保留原始四项非敏感环境，不能继承用户驱动、凭据或 WebView 参数。
$commandFactory = ${function:New-AurigaTestCommand}
function New-AurigaTestCommand([string]$Program,[string[]]$Parameters) {
    $spec = & $commandFactory $Program $Parameters
    $spec.WorkingDirectory = $profileRoot
    $spec.Environment.Clear()
    foreach ($key in 'PATH','PATHEXT','OS','PROCESSOR_ARCHITECTURE','SystemRoot','SystemDrive','windir',
             'ComSpec','ProgramFiles','ProgramFiles(x86)','ProgramW6432','ProgramData','NUMBER_OF_PROCESSORS') {
        $value = [Environment]::GetEnvironmentVariable($key)
        if ($value) { $spec.Environment[$key] = $value }
    }
    $spec.Environment['USERPROFILE'] = $spec.Environment['HOME'] = $profileRoot
    $spec.Environment['APPDATA'] = Join-Path $profileRoot 'Roaming'
    $spec.Environment['LOCALAPPDATA'] = Join-Path $profileRoot 'Local'
    $spec.Environment['TMP'] = $spec.Environment['TEMP'] = Join-Path $profileRoot 'tmp'
    $spec
}

$test = @{
    Node=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri.exe')).FullName
    Desktop=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri-desktop.exe')).FullName
    Peer=(Get-Item -LiteralPath $PeerTest).FullName
    Run=$null; Owner=$null; App=$null; Status=$null; UI=$null; Other=$other
}
$rounds = if ($Diagnostic) { 1 } else { 5 }
$archive = Join-Path $EvidenceRoot 'timings.jsonl'
$script:stage = 'inputs'
$script:sample = @{}
$script:misses = 0
$script:hotMisses = 0

function Start-VueSample([hashtable]$Identity) {
    $script:sample = $Identity
    # 准备阶段也可能失败。不能沿用上一轮或已关闭窗口的时间。
    foreach ($key in 'WindowMs','AutomationMs','ReadyMs','InteractionMs','Started') { $test.Remove($key) }
}

function Write-VueTiming([hashtable]$Facts) {
    $Facts.diagnostic = [bool]$Diagnostic
    $Facts.at = [DateTime]::UtcNow.ToString('o')
    $Facts | ConvertTo-Json -Compress | Tee-Object -FilePath $archive -Append
}

function Get-VueArtifacts {
    @{
        nodeSha256=(Get-FileHash -LiteralPath $test.Node).Hash
        desktopSha256=(Get-FileHash -LiteralPath $test.Desktop).Hash
        peerSha256=(Get-FileHash -LiteralPath $test.Peer).Hash
        acpSha256=(Get-FileHash -LiteralPath $AcpMock).Hash
        codexSha256=(Get-FileHash -LiteralPath $CodexMock).Hash
    }
}

function Assert-VueArtifacts {
    $actual = Get-VueArtifacts
    foreach ($key in $actual.Keys) {
        if ($actual[$key] -cne $expected[$key]) { throw 'Changed test artifact' }
    }
}

function Confirm-VueOwner {
    $script:stage = 'identity'
    Assert-AurigaDaemon $test -CheckFiles
    Assert-AurigaWindow $test
    Assert-AurigaTestChild $test.App $test.Desktop $test.Scope.AppTime
    if (!$test.Counter.Includes($test.App)) { throw 'Unexpected window process' }
    Assert-VueArtifacts
}

function Write-VueDriverProof([string]$Phase,[switch]$Stopped) {
    $proof = Get-AurigaDriverProof $test -Stopped:$Stopped
    if ($proof.received -ne $proof.total) { throw 'Incomplete job observation' }
    Write-VueTiming @{event='drivers'; phase=$Phase; jobTotal=$proof.total; jobObserved=$proof.received
        checkedLaunches=$proof.starts.Count; liveDrivers=@($proof.starts | Where-Object { !$_.exited }).Count}
}

function Stop-VueNode {
    $script:stage = 'shutdown'
    $id = $test.Owner.Id
    $created = $test.Owner.StartTime.ToFileTimeUtc().ToString()
    Stop-AurigaObservedNode $test
    if ($test['LastReceipt']) { Assert-VueDelivery $test.LastReceipt }
    Write-VueDriverProof 'stopped' -Stopped
    Write-VueTiming (@{event='exit'; pid=$id; created=$created; endpoint=$false; lockReleased=$true} + $script:sample)
}

function Wait-VueNode {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(Get-AurigaTestStatus $test.Node $test.Run.Data ([int][Math]::Min(5000L,12000L-$clock.ElapsedMilliseconds)))) {
        if (($test.Owner -and $test.Owner.WaitForExit(50)) -or ($test.App -and $test.App.WaitForExit(50)) -or
            $clock.ElapsedMilliseconds -gt 12000) { throw 'Missing node' }
    }
    Assert-AurigaDaemon $test -CheckFiles
    Write-VueTiming @{event='existing'; pid=$test.Owner.Id; created=$test.Owner.StartTime.ToFileTimeUtc().ToString()}
}

function Measure-VueWindow([string]$Group,[int]$Round) {
    Start-VueSample @{group=$Group; round=$Round}
    $script:stage = 'prepare'
    if ($Group -eq 'initial') {
        $test.Remove('LastReceipt')
        $test.Run = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
        $test.Status = $null
        if (Get-ChildItem -LiteralPath $test.Run.Data -Force | Where-Object Name -ne 'harness-config.json') {
            throw 'Not a fresh root'
        }
    }
    if ($Group -eq 'hot') { Assert-AurigaDaemon $test -CheckFiles }
    elseif ($test.Owner) { throw 'Old node still present' }
    elseif ($Group -eq 'cold') { Assert-AurigaTestOffline $test.Run.Data }
    if ($test['LastReceipt']) { Assert-VueDelivery $test.LastReceipt }
    $before = @(Get-VueSubmitted)
    $title = "Npkg$Group$Round"
    $test.Run.Workspace = Join-Path $test.Run.Root $title
    New-AurigaTestRoot $test.Run.Workspace
    $boundary = Get-AurigaLogBoundary $test.Run.Data
    Open-VueWindow $test -MeasureAttach:($Group -eq 'hot')
    New-VueConversation $test $title
    Confirm-VueOwner
    if ($Group -ne 'hot' -and $test.Owner.StartTime -lt $test.App.StartTime) { throw 'Already running' }
    if ($Group -ne 'initial') { $null = Wait-AurigaControl $test $test.PreviousTitle 'row' }
    $test.PreviousTitle = $title
    Send-VueTurn $test $title 'acp-resume'
    $receipt = Get-VueReceipt 'acp-resume' $before
    Confirm-VueTerminal $receipt $title
    Write-VueDriverProof 'accepted'
    Assert-AurigaWindow $test
    $coldCheck = if ($Group -ne 'hot') { $test.InteractionMs -le 1500.0 } else { $null }
    if ($coldCheck -eq $false) { $script:misses++ }
    $entry = @{event='window'; pid=$test.Owner.Id; created=$test.Scope.OwnerTime.ToString()
        desktopPid=$test.App.Id; desktopCreated=$test.Scope.AppTime.ToString(); sameUser=$true; exclusiveFiles=3
        version=$test.Status.productVersion; protocol=$test.Protocol; protection=$test.Status.keyProtection
        windowMs=$test.WindowMs; automationMs=$test.AutomationMs; enabledMs=$test.ReadyMs
        dialogMs=$test.InteractionMs; accepted=($before.Count+1); otherRootOffline=$true
        coldWithinBudget=$coldCheck; attachHandshakeMs=$null; attachHandshakeUpperBoundMs=($test.WindowMs+1)
        hotWithinBudget=$null; responseVisible=$true; driverPid=$receipt.processId; driverCreated=$receipt.createdTime
    } + $script:sample
    $script:stage = 'close'
    Close-AurigaIdleWindow $test
    Assert-AurigaDaemon $test
    Assert-VueDelivery $receipt
    $script:stage = 'attachment-time'
    Confirm-AurigaAttachTime $boundary $entry
    if ($entry.hotWithinBudget -eq $false) { $script:hotMisses++ }
    Write-VueTiming $entry
    if ($Group -ne 'hot' -or $Round -eq $rounds) { Stop-VueNode }
}

function Test-VueReconnect {
    $test.Run = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
    foreach ($choice in 'leave','reconnect') {
        Start-VueSample @{choice=$choice}
        Open-VueWindow $test
        Confirm-VueOwner
        Open-VueDialog $test
        foreach ($entry in 'Antigravity','Codex') { $null = Wait-AurigaControl $test $entry 'driver-pill' }
        Invoke-AurigaButton $test '取消' 'btn-secondary'
        $null = Wait-AurigaControl $test '新建会话' 'icon-btn'
        Write-VueDriverProof 'catalog'
        $old = $test.Scope.OwnerTime
        Stop-VueNode
        $script:stage = 'offline'
        $null = Wait-AurigaControl $test '重新连接宿主' 'btn-secondary'
        $null = Wait-AurigaControl $test '*本机宿主已断开*'
        if ($test.App.WaitForExit(500) -or (Get-AurigaTestStatus $test.Node $test.Run.Data)) { throw 'Automatic reconnect' }
        Get-AurigaEndpointProcess $test -Exited
        Write-VueTiming @{event='offline'; choice=$choice; desktop=$test.App.Id; automatic=$false}
        if ($choice -eq 'leave') {
            Close-AurigaIdleWindow $test
            Get-AurigaEndpointProcess $test -Exited
            Write-VueTiming @{event='leftOffline'; exited=$true; restart=$false}
            continue
        }
        $script:stage = 'reconnect'
        Confirm-AurigaDriverRestart $test
        $test.Scope.Pending = $true
        Invoke-AurigaButton $test '重新连接宿主' 'btn-secondary'
        Wait-VueNode
        Confirm-VueOwner
        if ($test.Scope.OwnerTime -eq $old) { throw 'Missing replacement node' }
        $title = 'NpkgAfterReattach'
        New-VueConversation $test $title
        Send-VueTurn $test $title 'acp-resume'
        $receipt = Get-VueReceipt 'acp-resume' @()
        Confirm-VueTerminal $receipt $title
        Write-VueTiming @{event='reconnected'; pid=$test.Owner.Id; created=$test.Scope.OwnerTime.ToString()
            desktop=$test.App.Id; sameIdentity=$true; received=1}
        Close-AurigaIdleWindow $test
        Assert-AurigaDaemon $test
        Stop-VueNode
    }
}

$completed = $false
try {
    $expected = Get-VueArtifacts
    $invalid = [Diagnostics.Process]::Start((New-AurigaTestCommand $test.Desktop @('--mode','remote-only','--data-dir',$other)))
    try {
        $stamp = $invalid.StartTime.ToFileTimeUtc()
        if (!$invalid.WaitForExit(5000) -or $invalid.ExitCode -ne 2 -or (Get-ChildItem -LiteralPath $other -Force)) {
            throw 'Removed --mode accepted'
        }
    } finally {
        try { if (!$invalid.HasExited) { Stop-AurigaTestChild $invalid $test.Desktop $stamp } }
        finally { $invalid.Dispose() }
    }
    Write-VueTiming (@{event='start'; modeExit=2; scenario=$Scenario; recovery=[bool]$Recovery} + $expected)
    if ($Recovery) { Test-VueReconnect }
    elseif ($Scenario) { Test-VueBusyWindow $Scenario }
    else {
        foreach ($kind in 'initial','cold','hot') {
            if ($kind -eq 'hot') {
                Start-VueSample @{group='hot'; preflight=$true}
                $script:stage = 'hot-preflight'
                $data = $test.Run.Data
                $info = New-AurigaTestCommand $test.Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
                Start-AurigaForegroundOwner $test $info
                Wait-VueNode
            }
            foreach ($round in 1..$rounds) { Measure-VueWindow $kind $round }
        }
    }
    Assert-VueArtifacts
    $completed = $true
} catch {
    # 只保留本次测量和脚本行号，不能回显控件内容、用户路径或协议实参。
    $fault = @{event='failed'; phase=$script:stage; type=$_.Exception.GetBaseException().GetType().Name}
    $fault.trace = @([regex]::Matches($_.ScriptStackTrace,'([a-z-]+\.ps1)[^\d\r\n]+(\d+)') |
        ForEach-Object { $_.Groups[1].Value+'@'+$_.Groups[2].Value })
    foreach ($key in 'WindowMs','AutomationMs','ReadyMs','InteractionMs') {
        if ($test.ContainsKey($key)) { $fault[$key] = $test[$key] }
    }
    Write-VueTiming ($fault + $script:sample)
    throw "Incomplete Vue window run ($script:stage)"
} finally {
    Close-AurigaTestRun $test -Failed:(!$completed)
}
if ($Recovery) {
    Write-VueTiming @{event='finished'; offlineClose=$true; explicitReconnect=$true; driverExitConfirmed=$true}
} elseif ($Scenario) {
    Write-VueTiming @{event='finished'; scenario=$Scenario; driverExitConfirmed=$true}
} else {
    Write-VueTiming @{event='finished'; groups=3; samplesPerGroup=$rounds; driverExitConfirmed=$true
        coldOverBudget=$script:misses; hotOverBudget=$script:hotMisses}
    if (!$Diagnostic -and ($script:misses -or $script:hotMisses)) { throw 'Window or hot attach exceeded budget' }
}
