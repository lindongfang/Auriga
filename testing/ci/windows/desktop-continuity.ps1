#Requires -Version 7.4
# NPKG-007，实际普通桌面与独立节点。每个场景用全新的合成根。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$AcpMock,
    [Parameter(Mandatory)][string]$CodexMock,
    [Parameter(Mandatory)][string]$NodeJs,
    [Parameter(Mandatory)][string]$NodeJsSha256,
    [Parameter(Mandatory)][string]$NodeJsVersion,
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [Parameter(Mandatory)][ValidateSet('active','approval','shared')][string]$Scenario,
    [string]$SharedObserver,
    [string]$SharedObserverSha256,
    [switch]$DisposableVm,
    [string]$RegisteredManifest,
    [string]$ManifestSha256,
    [ValidateSet('upgrade','repair','remove')][string]$Maintenance,
    [ValidateSet('interactive','silent')][string]$MaintenanceUi
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"
. "$PSScriptRoot/desktop-drivers.ps1"
. "$PSScriptRoot/desktop-observer-runtime.ps1"
. "$PSScriptRoot/desktop-model.ps1"
. "$PSScriptRoot/desktop-witness.ps1"
. "$PSScriptRoot/workbench-controls.ps1"
if (![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) { throw 'Interactive session required' }
$installed = $null
if ($DisposableVm) {
    . "$PSScriptRoot/installation-observation.ps1" -DisposableVm
    . "$PSScriptRoot/maintenance-observation.ps1"
    $folder = (Get-Item -LiteralPath $ReleaseDir).FullName
    $installed = Read-AurigaInstalledReceipt $RegisteredManifest $ManifestSha256 $folder
} elseif ($RegisteredManifest -or $ManifestSha256) { throw 'Disposable VM required' }
if (($Maintenance -or $MaintenanceUi) -and !($installed -and $Maintenance -and $MaintenanceUi)) {
    throw 'Maintenance requires a verified installation, operation and UI mode'
}
if (($SharedObserver -or $SharedObserverSha256) -and
    ($Scenario -ne 'shared' -or $SharedObserver -cnotmatch '^[a-zA-Z]:[\\/]' -or
     $SharedObserverSha256 -notmatch '^[a-f0-9]{64}$')) { throw 'Expected a separate shared run with verified observer' }
$observer = New-AurigaObserver $NodeJs $NodeJsSha256 $NodeJsVersion
New-AurigaTestRoot $EvidenceRoot
$trial = @{
    Node=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri.exe')).FullName
    Desktop=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri-desktop.exe')).FullName
    Run=(New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock)
    Owner=$null; App=$null; UI=$null; Status=$null
    Witness=$null; Tasks=@{}; Log=(Join-Path $EvidenceRoot 'progress.jsonl')
}
$driver = if ($Scenario -eq 'shared') { 'codex' } else { 'agy' }
$labels = @(switch ($Scenario) {
    active { 'acp-hold' }
    approval { 'acp-approval' }
    shared { 'codex-a'; 'codex-b' }
})
$titles = @{ 'acp-hold'='NpkgActive'; 'acp-approval'='NpkgApproval'; 'codex-a'='NpkgFirst'; 'codex-b'='NpkgSecond' }

function Write-AurigaCheckpoint([hashtable]$Facts) {
    $Facts.scenario = $Scenario
    $Facts.at = [DateTime]::UtcNow.ToString('o')
    $Facts | ConvertTo-Json -Compress | Tee-Object -FilePath $trial.Log -Append
}

function Confirm-AurigaDriverStage([string]$Stage) {
    Assert-AurigaDriverConfig $trial.Run
    $proof = Get-AurigaDriverProof $trial -Stopped:($Stage -in 'stopped','finished')
    $counts = Invoke-AurigaObserver $observer @('--drivers',$trial.Run.Root,$Scenario,$Stage,
        ($proof | ConvertTo-Json -Compress -Depth 5))
    if ($Stage -eq 'catalog') {
        Write-AurigaCheckpoint @{event='catalog-processes'; starts=$proof.starts}
        $acp = @($proof.starts | Where-Object { $_.driver -eq 'agy' })
        $codex = @($proof.starts | Where-Object { $_.driver -eq 'codex' })
        if ($acp.Count -ne 1 -or $codex.Count -ne 1 -or !$acp[0].exited -or $codex[0].exited) {
            throw 'Unexpected catalog process lifecycle'
        }
    }
    Write-AurigaCheckpoint @{event='drivers'; phase=$Stage; agyProcesses=$counts.agy; codexProcesses=$counts.codex
        catalogProbes=$counts.probes; modelLists=$counts.lists; environmentMatches=$true; directoriesMatch=$true
        jobTotal=$proof.total; jobObserved=$proof.received; checkedLaunches=$proof.starts.Length
        liveDrivers=@($proof.starts | Where-Object { !$_.exited }).Count}
}

function Start-AurigaTestNode {
    $data = $trial.Run.Data
    $info = New-AurigaTestCommand $trial.Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
    Start-AurigaForegroundOwner $trial $info
    if ([AurigaChecks.ProcessCount]::Image($trial.Owner) -ne $trial.Node) { throw 'Wrong node image' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $state = Get-AurigaTestStatus $trial.Node $data
        if ($state -and $state.nodeId -and $state.identityFingerprint -and !$state.remoteGatewayEnabled) { break }
        if ($trial.Owner.WaitForExit(50) -or $clock.ElapsedMilliseconds -gt 12000) { throw 'Node not ready' }
    } while ($true)
    if (!$trial.Status) { $trial.Status = $state }
    Assert-AurigaOwner
    Write-AurigaCheckpoint @{ event='node'; pid=$trial.Owner.Id; created=$trial.Owner.StartTime.ToFileTimeUtc().ToString()
        nodeSha256=(Get-FileHash $trial.Node).Hash; desktopSha256=(Get-FileHash $trial.Desktop).Hash
        protection=$state.keyProtection; remote=$state.remoteGatewayEnabled }
}

function Assert-AurigaOwner {
    $data = $trial.Run.Data
    if ($trial.Owner.HasExited -or !(Test-AurigaDataLock (Join-Path $data 'host.lock'))) { throw 'Original node or lock lost' }
    $state = Get-AurigaTestStatus $trial.Node $data
    if (!$state -or $state.nodeId -cne $trial.Status.nodeId -or
        $state.identityFingerprint -cne $trial.Status.identityFingerprint -or
        $state.keyProtection -cne $trial.Status.keyProtection -or $state.remoteGatewayEnabled) { throw 'Changed node identity' }
    Assert-AurigaDriverConfig $trial.Run
}

function Stop-AurigaTestNode {
    Stop-AurigaForegroundOwner $trial
}

function Wait-AurigaReceipt([string]$Event,[string]$Label,[string]$Stage='') {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $events = @(Read-AurigaDriverEvents $trial.Run $driver)
        $found = @($events | Where-Object {
            $_.event -ceq $Event -and $_['label'] -ceq $Label -and (!$Stage -or $_['stage'] -ceq $Stage)
        })
        if ($found.Count -gt 1) { throw "Duplicate $Event $Label $Stage" }
        if ($found.Count -eq 1) { return $found[0] }
        if ($trial.Owner.WaitForExit(50) -or $timer.ElapsedMilliseconds -gt 12000) { throw "Missing $Event $Label $Stage" }
    } while ($true)
}

# 控制库在宿主存活时独占。退出后再把同一原生会话、命令回执和展示代际逐项对齐。
function Confirm-AurigaHistory([string]$Label,[int]$Inputs) {
    if ($trial.Owner -or $trial.App) { throw 'Offline comparison requires a clean stop' }
    $task = $trial.Tasks[$Label]
    $proof = Invoke-AurigaObserver $observer @($trial.Run.Root,$Label,$task.Receipt.native)
    if ($proof.receipts -ne $Inputs -or $proof.inputs -ne $Inputs -or $proof.complete -ne $Inputs -or
        $proof.approvals -ne [int]($Label -eq 'acp-approval') -or
        $proof.resumeReply -ne ($Inputs -eq 2) -or $proof.selectedOnce -ne ($Label -eq 'acp-approval')) {
        throw 'Unexpected dispatch or approval count'
    }
    if ($task.Proof -and ($proof.rootSession -cne $task.Proof.rootSession -or
            $proof.generation -cne $task.Proof.generation -or $proof.run -cne $task.Proof.run -or
            $proof.primaryTurn -ne $task.Proof.primaryTurn -or $proof.primaryEndSeq -ne $task.Proof.primaryEndSeq -or
            ($Inputs -eq 2 -and $proof.seq -le $task.Proof.seq) -or
            ($Inputs -eq 1 -and $proof.seq -ne $task.Proof.seq))) { throw 'Restored history or first run changed' }
    $task.Proof = $proof
    Write-AurigaCheckpoint @{event='history'; label=$Label; inputs=$proof.inputs; receipts=$proof.receipts; seq=$proof.seq
        approvals=$proof.approvals; complete=$proof.complete; selectedOnce=$proof.selectedOnce; ordered=$true; singleGeneration=$true
        primaryTurn=$proof.primaryTurn; primaryEndSeq=$proof.primaryEndSeq}
}

function Assert-AurigaTurn([string]$Label,[string]$Stage) {
    $task = $trial.Tasks[$Label]
    $seen = Wait-AurigaReceipt 'delta' $Label $Stage
    if ($seen.turn -cne $task.Receipt.turn -or $seen.native -cne $task.Receipt.native -or
        $seen.processId -ne $task.Receipt.processId -or $seen.createdTime -cne $task.Receipt.createdTime) { throw 'Driver turn changed' }
    Confirm-AurigaDriverProcess $trial.Run $driver $seen
    Write-AurigaCheckpoint @{event=$Stage; label=$Label; process=$seen.processId; created=$seen.createdTime
        turn=$seen.turn; sameNative=$true}
}

function Start-AurigaSyntheticTurn([string]$Label) {
    if ($Label -ceq 'codex-b') {
        $trial.Run.Workspace = Join-Path $trial.Run.Root 'workspace-b'
        New-AurigaTestRoot $trial.Run.Workspace
    }
    New-AurigaConversation $trial $titles[$Label] $driver
    if ($Label -ceq $labels[0]) { Confirm-AurigaDriverStage 'catalog' }
    Send-AurigaSyntheticPrompt $trial $Label $titles[$Label]
    $method = if ($driver -eq 'agy') { 'session/prompt' } else { 'turn/start' }
    $first = Wait-AurigaReceipt $method $Label
    if (!$first.oneText -or !$first.noOverrides) { throw 'Unexpected prompt' }
    $trial.Tasks[$Label] = @{Receipt=$first; Proof=$null}
    Assert-AurigaTurn $Label 'started'
    $null = Wait-AurigaControl $trial "*$Label-started*"
    Confirm-AurigaModel $trial $titles[$Label] $Label 'started'
    if ($Label -eq 'acp-approval') {
        $null = Wait-AurigaControl $trial 'Allow once' 'tone-allow' -Kind ([Windows.Automation.ControlType]::Button)
    }
}

function Confirm-AurigaEnd([string]$Label,[bool]$Cancelled) {
    $task = $trial.Tasks[$Label]
    $done = Wait-AurigaReceipt 'terminal' $Label
    if ($done.cancel -ne $Cancelled -or $done.turn -cne $task.Receipt.turn -or $done.native -cne $task.Receipt.native) { throw 'Wrong terminal' }
    $null = Wait-AurigaControl $trial '消息正文' 'composer-input' -Kind ([Windows.Automation.ControlType]::Edit)
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-AurigaWindow $trial $deadline 8000
        $state = $trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'发送'))
        $matches = @($state | Where-Object {
            $_.Current.ClassName -ceq 'main' -and !$_.Current.IsOffscreen -and
                $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button
        })
        Assert-AurigaWindow $trial $deadline 8000
        if ($matches.Count -eq 1) {
            if ((Get-AurigaCurrentConversation $trial $deadline 8000) -cne $titles[$Label]) { throw 'Wrong terminal conversation' }
            break
        }
        if ($trial.App.WaitForExit(50) -or $deadline.ElapsedMilliseconds -gt 8000) { throw 'Terminal not visible' }
    } while ($true)
    Write-AurigaCheckpoint @{event='terminal'; label=$Label; cancelled=$Cancelled; idleComposer=$true}
}

function Confirm-AurigaReopen {
    foreach ($label in $labels) {
        Select-AurigaConversation $trial $titles[$label]
        $null = Wait-AurigaControl $trial "*$label-closed*"
        Confirm-AurigaModel $trial $titles[$label] $label 'reopened'
        Send-AurigaDriverStep $trial.Run $label 'reopened'
        Assert-AurigaTurn $label 'reopened'
        $null = Wait-AurigaControl $trial "*$label-reopened*"
    }
}

function Complete-AurigaSyntheticTurns {
    if ($Scenario -eq 'shared') {
        $one = $trial.Tasks['codex-a'].Receipt
        $two = $trial.Tasks['codex-b'].Receipt
        Select-AurigaConversation $trial $titles['codex-a']
        if ($SharedObserver) { Start-AurigaWitness }
        else { Write-AurigaCheckpoint @{event='witness'; status='not-run'} }
        Invoke-AurigaButton $trial '停止' 'main stop' $titles['codex-a']
        Confirm-AurigaEnd 'codex-a' $true
        $cancel = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object event -eq 'turn/interrupt')
        if ($cancel.Count -ne 1 -or $cancel[0].turn -cne $one.turn -or $cancel[0].native -cne $one.native -or
            $cancel[0].processId -ne $two.processId) { throw 'Wrong cancellation' }
        if ($SharedObserver) { Confirm-AurigaWitnessStep 'shared-first' }
        Send-AurigaDriverStep $trial.Run 'codex-b' 'sibling-cancelled'
        Assert-AurigaTurn 'codex-b' 'sibling-cancelled'
        Select-AurigaConversation $trial $titles['codex-b']
        $null = Wait-AurigaControl $trial '*codex-b-sibling-cancelled*'
        if ($SharedObserver) { Confirm-AurigaWitnessStep 'shared-progress' }
    }
    if ($Scenario -eq 'approval') {
        Invoke-AurigaButton $trial 'Allow once' 'tone-allow' $titles['acp-approval']
        $clock = [Diagnostics.Stopwatch]::StartNew()
        do {
            $matched = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object event -eq 'approved')
            if ($matched.Count -eq 1 -and $matched[0].native -ceq $trial.Tasks['acp-approval'].Receipt.native) { break }
            if ($trial.App.WaitForExit(50) -or $clock.ElapsedMilliseconds -gt 6000) { throw 'Approval not delivered' }
        } while ($true)
    }
    $last = $labels[-1]
    Send-AurigaDriverStep $trial.Run $last 'finish'
    Confirm-AurigaEnd $last $false
    if ($SharedObserver) { Complete-AurigaWitness }
    foreach ($key in $labels) {
        $events = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object { $_['label'] -ceq $key -and $_.event -ceq 'terminal' })
        if ($events.Count -ne 1) { throw 'Terminal count' }
    }
}

function Test-AurigaDriverRestore {
    $label = $labels[-1]
    $task = $trial.Tasks[$label]
    $resume = if ($driver -eq 'agy') { 'acp-resume' } else { 'codex-resume' }
    Start-AurigaTestNode
    Confirm-AurigaDriverStage 'restart'
    Open-AurigaWorkbench $trial
    Select-AurigaConversation $trial $titles[$label]
    $null = Wait-AurigaControl $trial '消息正文' 'composer-input' -Kind ([Windows.Automation.ControlType]::Edit)
    Confirm-AurigaDriverStage 'reload'
    Send-AurigaSyntheticPrompt $trial $resume $titles[$label]
    $end = Wait-AurigaReceipt 'terminal' $resume
    $events = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object { $_['native'] -ceq $task.Receipt.native })
    $restored = @($events | Where-Object { $_.event -cin 'thread/resume','session/resume','session/load' })
    $sent = @($events | Where-Object { $_.event -cin 'turn/start','session/prompt' -and $_['label'] -ceq $resume })
    if ($end.cancel -or $end.native -cne $task.Receipt.native -or $restored.Count -ne 1 -or
        !$restored[0].noOverrides -or $restored[0].observedModel -cne 'npkg-restored' -or
        $sent.Count -ne 1 -or !$sent[0].noOverrides -or !$sent[0].oneText -or $sent[0].turn -cne $end.turn) {
        throw 'Wrong restore'
    }
    $null = Wait-AurigaControl $trial "*$resume-started*"
    Confirm-AurigaModel $trial $titles[$label] $label 'restored' -Restored
    Confirm-AurigaDriverStage 'restored'
    Assert-AurigaOwner
    Write-AurigaCheckpoint @{event='restored'; label=$label; method=$restored[0].event; selectedMatches=$true
        sameNative=$true; unchangedConfig=$true; noOverrides=$true}
    Close-AurigaIdleWindow $trial
    Stop-AurigaTestNode
    Confirm-AurigaDriverStage 'finished'
    Confirm-AurigaHistory $label 2
    if ($Scenario -eq 'shared') { Confirm-AurigaHistory 'codex-a' 1 }
}

$completed = $false
try {
    Write-AurigaCheckpoint @{event='observer'; version=$observer.Version; sha256=$observer.Sha256}
    Start-AurigaTestNode
    Confirm-AurigaDriverStage 'node'
    Open-AurigaWorkbench $trial
    foreach ($label in $labels) { Start-AurigaSyntheticTurn $label }
    if ($Scenario -eq 'shared') {
        $a = $trial.Tasks['codex-a'].Receipt
        $b = $trial.Tasks['codex-b'].Receipt
        if ($a.processId -ne $b.processId -or $a.createdTime -cne $b.createdTime -or $a.native -ceq $b.native -or $a.turn -ceq $b.turn) {
            throw 'Expected two distinct turns in one shared server'
        }
    }
    Write-AurigaCheckpoint @{event='window'; pid=$trial.App.Id; created=$trial.App.StartTime.ToFileTimeUtc().ToString()
        enabledMs=$trial.ReadyMs; lastDialogMs=$trial.InteractionMs}
    Confirm-AurigaDriverStage 'active'
    Close-AurigaBusyWindow $trial
    Assert-AurigaOwner
    foreach ($label in $labels) {
        Send-AurigaDriverStep $trial.Run $label 'closed'
        Assert-AurigaTurn $label 'closed'
    }
    if ($Maintenance) { Wait-AurigaMaintenanceRejection $installed }
    Confirm-AurigaDriverStage 'closed'
    Open-AurigaWorkbench $trial
    Write-AurigaCheckpoint @{event='reopen'; pid=$trial.App.Id; created=$trial.App.StartTime.ToFileTimeUtc().ToString()
        enabledMs=$trial.ReadyMs}
    Assert-AurigaOwner
    Confirm-AurigaReopen
    Confirm-AurigaDriverStage 'reopened'
    Complete-AurigaSyntheticTurns
    foreach ($label in $labels) {
        Select-AurigaConversation $trial $titles[$label]
        Confirm-AurigaModel $trial $titles[$label] $label 'completed'
    }
    Confirm-AurigaDriverStage 'completed'
    Close-AurigaIdleWindow $trial
    Assert-AurigaOwner
    Stop-AurigaTestNode
    Confirm-AurigaDriverStage 'stopped'
    foreach ($key in $labels) { Confirm-AurigaHistory $key 1 }
    if ($SharedObserver) {
        $first = $trial.Tasks['codex-a'].Proof
        $second = $trial.Tasks['codex-b'].Proof
        Confirm-AurigaWitnessHistory $trial.Witness.Report $first $second
        Write-AurigaCheckpoint @{event='witness'; phase='matched'; firstEnd=$first.primaryEndSeq; secondEnd=$second.primaryEndSeq}
    }
    if ($Scenario -ne 'approval') { Test-AurigaDriverRestore }
    Assert-AurigaDriverConfig $trial.Run
    foreach ($kind in 'agy','codex') { $null = @(Read-AurigaDriverEvents $trial.Run $kind) }
    $live = if ($SharedObserver) { 'matched' } elseif ($Scenario -eq 'shared') { 'not-run' } else { 'not-applicable' }
    $completed = $true
} finally {
    try { Close-AurigaWitness }
    finally { Close-AurigaTestRun $trial -Failed:(!$completed) }
}
Write-AurigaCheckpoint @{event='finished'; status='ok'; liveSubscription=$live; driverExitConfirmed=$true}
