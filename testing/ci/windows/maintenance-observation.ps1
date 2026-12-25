#Requires -Version 7.4
# NPKG-010/011。供桌面脚本调用。只读取隔离机安装证据，不调用安装器。
function Assert-AurigaInstalledPair($Snapshot,$Receipt,[string]$ReleaseDir) {
    $entry = $Receipt.PSObject.Properties['workbench']
    if (!$entry -or $entry.Value -isnot [string] -or $entry.Value -cne 'vue') { throw 'Unexpected workbench' }
    $previous = $Receipt.kind.version -ceq '0.0.1'
    $installed = if ($previous) { $Snapshot.old } else { $Snapshot.candidate }
    $other = if ($previous) { $Snapshot.candidate } else { $Snapshot.old }
    $paths = Get-AurigaMsiPaths $installed.version
    if ($Receipt.development -isnot [bool] -or $Receipt.development -or $Receipt.kind.trial -cne 'ordinary' -or
        $installed.product -cne $Receipt.release.code -or $installed.version -cne $Receipt.kind.version -or
        $installed.product -cne ($Snapshot.family -join ',') -or $Snapshot.pendingRenameValues -or
        $Snapshot.maintenance.root -or $Snapshot.maintenance.journal -or $installed.user -cne '5' -or
        $installed.machine -or $installed.managed -or !$installed.correctVersion -or !$installed.correctPath -or
        $installed.package -cne $Receipt.kind.code -or !$installed.files.folder -or
        $paths.Folder -ne $ReleaseDir -or !$installed.files.Link.id -or !$installed.files.Link.target -or
        !$installed.files.Link.noArguments -or !$installed.files.Link.workDir -or
        $other.machine -or $other.managed -or $other.user -or $other.files.Link.id) { throw 'Unexpected installation' }
    foreach ($key in 'Node','Desktop') {
        if ($installed[$key].state -ne 3 -or !$installed[$key].present -or !$installed[$key].correctPath -or
            !$installed.files[$key].id -or $Receipt.payload.$key -cnotmatch '^[0-9a-f]{64}$' -or
            $installed.files[$key].sha256 -ne $Receipt.payload.$key -or $other[$key].present -or
            $other[$key].state -notin -1,2 -or $other.files[$key].id) { throw "Unexpected registered $key" }
    }
}

function Read-AurigaInstalledReceipt([string]$Manifest,[string]$Digest,[string]$Folder) {
    if (!$DisposableVm -or $Digest -notmatch '^[0-9A-Fa-f]{64}$' -or
        (Get-FileHash -LiteralPath $Manifest).Hash -ne $Digest) { throw 'Verified manifest and disposable VM required' }
    $receipt = Get-Content -LiteralPath $Manifest -Raw -Encoding utf8 | ConvertFrom-Json
    Assert-AurigaInstalledPair (Get-AurigaPackageObservation) $receipt $Folder
    $receipt
}

# 只保存白名单动作、固定提示和行号。原始日志留在隔离机私有目录。
function Read-AurigaInstallerEvents([string]$Path) {
    $actions = 'Au(?:Check|Prepare|Recover|Enter|Files|Rollback|Written|Retired|Commit|Finish|BeforeEnter|BeforeRetire|BeforeCommit|FailBeforeRemoval|FailAfterRemoval)|Install(?:Initialize|Execute|Finalize)|RemoveExistingProducts'
    $count = 0
    foreach ($line in [IO.File]::ReadLines($Path)) {
        $count++
        if ($line -cmatch ("(?:^|\s)($actions)\.\s*(?:Return value|返回值)\s*(\d+)[.。]?\s*$")) {
            [ordered]@{ line=$count; event=$Matches[1]; result=[int]$Matches[2] }
        } elseif ($line -cmatch 'Auriga preflight blocked: (identity|paths|registration|restart|unknown|node-busy|desktop-busy)\. Maintenance cancelled\.') {
            [ordered]@{ line=$count; event='preflight'; reason=$Matches[1] }
        } elseif ($line -cmatch 'Auriga maintenance blocked\. Close both programs') {
            [ordered]@{ line=$count; event='blocked' }
        } elseif ($line -cmatch 'Auriga trial ready: (BeforeEnter|BeforeRetire|BeforeCommit|BeforeCleanup)\b') {
            [ordered]@{ line=$count; event=$Matches[1] }
        } elseif ($line -cmatch 'Auriga (maintenance marker acquired|rollback cleanup completed|commit verified|finalized cleanup completed|verified cleanup completed)\.') {
            [ordered]@{ line=$count; event=$Matches[1] }
        }
    }
}

function Assert-AurigaBlocked([int]$ExitCode,[object[]]$Events,[string]$Expected='node-busy') {
    $failures = @($Events | Where-Object { $_.event -ceq 'AuCheck' -and $_.result -eq 3 })
    $messages = @($Events | Where-Object { $_.event -ceq 'preflight' })
    if ($ExitCode -ne 1603 -or $failures.Count -ne 1 -or !$messages.Count -or
        @($messages | Where-Object { $_.reason -cne $Expected -or $_.line -ge $failures[0].line }).Count -or
        $Events.Count -ne $messages.Count + 1) {
        throw 'Expected an explicit, pre-transaction maintenance refusal'
    }
}

function Wait-AurigaMaintenanceRejection($Receipt) {
    $before = Get-AurigaPackageObservation
    Assert-AurigaInstalledPair $before $Receipt $folder
    if ($Maintenance -ceq 'upgrade' -and $Receipt.kind.version -cne '0.0.1') { throw 'Old installation required' }
    $output = Join-Path $EvidenceRoot 'maintenance'
    New-AurigaTestRoot $output
    $result = Join-Path $output 'installer.exit'
    $log = Join-Path $output 'installer.log'
    $before | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath (Join-Path $output 'before.json') -Encoding utf8NoBOM
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Write-AurigaCheckpoint @{ event='awaiting-maintenance'; operation=$Maintenance; ui=$MaintenanceUi; pid=$trial.Owner.Id }
    $checks = 0
    while (![IO.File]::Exists($result)) {
        if ($trial.Owner.WaitForExit(250) -or $watch.ElapsedMilliseconds -gt 150000 -or
            !(Test-AurigaDataLock (Join-Path $trial.Run.Data 'host.lock'))) { throw 'Node lost or observation timeout' }
        $checks++
    }
    $exitText = [IO.File]::ReadAllText($result).Trim()
    if ($exitText -cnotmatch '^[0-9]{1,5}$') { throw 'Invalid installer result' }
    $events = @(Read-AurigaInstallerEvents $log)
    $events | ConvertTo-Json -AsArray | Set-Content -LiteralPath (Join-Path $output 'actions.json') -Encoding utf8NoBOM
    $after = Get-AurigaPackageObservation
    $after | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath (Join-Path $output 'after.json') -Encoding utf8NoBOM
    Assert-AurigaBlocked ([int]$exitText) $events
    Assert-AurigaInstalledPair $after $Receipt $folder
    foreach ($key in 'old','candidate') {
        if (($before[$key] | ConvertTo-Json -Depth 8 -Compress) -cne ($after[$key] | ConvertTo-Json -Depth 8 -Compress)) {
            throw "Installation changed during rejection ($key)"
        }
    }
    Assert-AurigaOwner
    foreach ($label in $labels) {
        $task = $trial.Tasks[$label]
        Confirm-AurigaDriverProcess $trial.Run $driver $task.Receipt
        if (@(Read-AurigaDriverEvents $trial.Run $driver | Where-Object {
            $_.event -ceq 'terminal' -and $_['label'] -ceq $label
        }).Count) { throw 'Turn ended before maintenance returned' }
    }
    Write-AurigaCheckpoint @{ event='maintenance-refused'; operation=$Maintenance; ui=$MaintenanceUi; pid=$trial.Owner.Id
        stage='AuCheck'; reason='node-busy'
        elapsedMs=$watch.ElapsedMilliseconds; lockChecks=$checks; installerExit=[int]$exitText; logSha256=(Get-FileHash -LiteralPath $log).Hash }
}
