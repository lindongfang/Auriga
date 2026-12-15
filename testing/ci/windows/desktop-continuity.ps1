#Requires -Version 7.4
# NPKG-007，实际普通桌面与独立节点。每个场景用全新的合成根。
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDir,
    [Parameter(Mandatory)][string]$AcpMock,
    [Parameter(Mandatory)][string]$CodexMock,
    [Parameter(Mandatory)][string]$EvidenceRoot,
    [Parameter(Mandatory)][ValidateSet('active','approval','shared')][string]$Scenario,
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
New-AurigaTestRoot $EvidenceRoot
$trial = @{
    Node=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri.exe')).FullName
    Desktop=(Get-Item -LiteralPath (Join-Path $ReleaseDir 'auri-desktop.exe')).FullName
    Run=(New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock)
    Owner=$null; App=$null; UI=$null; Status=$null
    Tasks=@{}; Log=(Join-Path $EvidenceRoot 'progress.jsonl')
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

function Start-AurigaTestNode {
    $data = $trial.Run.Data
    $info = New-AurigaTestCommand $trial.Node @('daemon','start','--foreground','--data-dir',$data,'--log-dir',(Join-Path $data 'logs'))
    $trial.Owner = [Diagnostics.Process]::Start($info)
    $trial.Out = $trial.Owner.StandardOutput.ReadToEndAsync()
    $trial.Err = $trial.Owner.StandardError.ReadToEndAsync()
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
    if (!$trial.Owner.HasExited) { $null = & $trial.Node stop --data-dir $trial.Run.Data 2>$null }
    if (!$trial.Owner.WaitForExit(15000) -or $trial.Owner.ExitCode -or (Test-AurigaDataLock (Join-Path $trial.Run.Data 'host.lock'))) {
        throw 'Node did not stop cleanly'
    }
    $trial.Owner.Dispose()
    $trial.Owner = $null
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
    $raw = & node --no-warnings "$PSScriptRoot/desktop-timeline.mjs" $trial.Run.Root $Label $task.Receipt.native
    if ($LASTEXITCODE) { throw "Inconsistent history $Label" }
    $proof = $raw | ConvertFrom-Json
    if ($proof.receipts -ne $Inputs -or $proof.inputs -ne $Inputs -or $proof.complete -ne $Inputs -or
        $proof.approvals -ne [int]($Label -eq 'acp-approval') -or
        $proof.resumeReply -ne ($Inputs -eq 2) -or $proof.selectedOnce -ne ($Label -eq 'acp-approval')) {
        throw 'Unexpected dispatch or approval count'
    }
    if ($task.Proof -and ($proof.rootSession -cne $task.Proof.rootSession -or
            $proof.generation -cne $task.Proof.generation -or $proof.run -cne $task.Proof.run -or
            $proof.seq -le $task.Proof.seq)) { throw 'Restored history or first run changed' }
    $task.Proof = $proof
    Write-AurigaCheckpoint @{event='history'; label=$Label; inputs=$proof.inputs; receipts=$proof.receipts; seq=$proof.seq
        approvals=$proof.approvals; complete=$proof.complete; selectedOnce=$proof.selectedOnce; ordered=$true; singleGeneration=$true}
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
    New-AurigaConversation $trial $titles[$Label] $driver
    Send-AurigaSyntheticPrompt $trial $Label
    $method = if ($driver -eq 'agy') { 'session/prompt' } else { 'turn/start' }
    $first = Wait-AurigaReceipt $method $Label
    if (!$first.oneText -or !$first.noOverrides) { throw 'Unexpected prompt' }
    $trial.Tasks[$Label] = @{Receipt=$first; Proof=$null}
    Assert-AurigaTurn $Label 'started'
    $null = Wait-AurigaControl $trial "*$Label-started*"
    if ($Label -eq 'acp-approval') {
        $null = Wait-AurigaControl $trial 'Allow once' '*tl-approval-btn*'
    }
}

function Confirm-AurigaEnd([string]$Label,[bool]$Cancelled) {
    $task = $trial.Tasks[$Label]
    $done = Wait-AurigaReceipt 'terminal' $Label
    if ($done.cancel -ne $Cancelled -or $done.turn -cne $task.Receipt.turn -or $done.native -cne $task.Receipt.native) { throw 'Wrong terminal' }
    $null = Wait-AurigaControl $trial '提示词输入框' 'awc-textarea'
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        $state = $trial.UI.FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'发送'))
        if (@($state | Where-Object {$_.Current.ClassName -ceq 'awc-btn awc-btn-primary'}).Count -eq 1) { break }
        if ($trial.App.WaitForExit(50) -or $deadline.ElapsedMilliseconds -gt 8000) { throw 'Terminal not visible' }
    } while ($true)
    Write-AurigaCheckpoint @{event='terminal'; label=$Label; cancelled=$Cancelled; idleComposer=$true}
}

function Confirm-AurigaReopen {
    foreach ($label in $labels) {
        $task = $trial.Tasks[$label]
        $first = $task.Receipt
        $records = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object { $_['native'] -ceq $first.native })
        if (@($records | Where-Object { $_.event -cin 'thread/resume','session/resume','session/load','terminal','turn/interrupt','session/cancel' }).Count -or
            @($records | Where-Object { $_.event -cin 'turn/start','session/prompt' }).Count -ne 1) { throw 'Unexpected automatic recovery or command' }
        Select-AurigaConversation $trial $titles[$label]
        $null = Wait-AurigaControl $trial "*$label-closed*"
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
        Invoke-AurigaButton $trial '停止' 'awc-btn awc-btn-danger-solid'
        Confirm-AurigaEnd 'codex-a' $true
        $cancel = @(Read-AurigaDriverEvents $trial.Run $driver | Where-Object event -eq 'turn/interrupt')
        if ($cancel.Count -ne 1 -or $cancel[0].turn -cne $one.turn -or $cancel[0].native -cne $one.native -or
            $cancel[0].processId -ne $two.processId) { throw 'Wrong cancellation' }
        Send-AurigaDriverStep $trial.Run 'codex-b' 'sibling-cancelled'
        Assert-AurigaTurn 'codex-b' 'sibling-cancelled'
        Select-AurigaConversation $trial $titles['codex-b']
        $null = Wait-AurigaControl $trial '*codex-b-sibling-cancelled*'
    }
    if ($Scenario -eq 'approval') {
        Invoke-AurigaButton $trial 'Allow once' '*tl-approval-btn*'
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
    Open-AurigaWorkbench $trial
    Select-AurigaConversation $trial $titles[$label]
    Send-AurigaSyntheticPrompt $trial $resume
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
    Assert-AurigaOwner
    Write-AurigaCheckpoint @{event='restored'; label=$label; method=$restored[0].event; observed='npkg-restored'
        sameNative=$true; unchangedConfig=$true; noOverrides=$true}
    Close-AurigaIdleWindow $trial
    Stop-AurigaTestNode
    Confirm-AurigaHistory $label 2
}

try {
    Start-AurigaTestNode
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
    Close-AurigaBusyWindow $trial
    Assert-AurigaOwner
    foreach ($label in $labels) {
        Send-AurigaDriverStep $trial.Run $label 'closed'
        Assert-AurigaTurn $label 'closed'
    }
    if ($Maintenance) { Wait-AurigaMaintenanceRejection $installed }
    Open-AurigaWorkbench $trial
    Write-AurigaCheckpoint @{event='reopen'; pid=$trial.App.Id; created=$trial.App.StartTime.ToFileTimeUtc().ToString()
        enabledMs=$trial.ReadyMs}
    Assert-AurigaOwner
    Confirm-AurigaReopen
    Complete-AurigaSyntheticTurns
    Close-AurigaIdleWindow $trial
    Assert-AurigaOwner
    Stop-AurigaTestNode
    foreach ($key in $labels) { Confirm-AurigaHistory $key 1 }
    if ($Scenario -ne 'approval') { Test-AurigaDriverRestore }
    Assert-AurigaDriverConfig $trial.Run
    foreach ($kind in 'agy','codex') { $null = @(Read-AurigaDriverEvents $trial.Run $kind) }
    Write-AurigaCheckpoint @{event='finished'; status='ok'}
} finally {
    try {
        if ($trial.App -and !$trial.App.HasExited) {
            $null = $trial.App.CloseMainWindow()
            if (!$trial.App.WaitForExit(1000) -and $trial.UI) {
                Invoke-AurigaButton $trial '仍要关闭窗口' 'desktop-button*'
                if (!$trial.App.WaitForExit(5000)) { throw 'Synthetic test window remains' }
            }
        }
    } finally {
        if ($trial.Owner) { Stop-AurigaTestNode }
    }
}
