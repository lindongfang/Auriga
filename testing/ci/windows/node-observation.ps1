#Requires -Version 7.4
# NPKG-007。独立的测试进程通过本机管理握手读取内核对端，不向桌面添加测试参数。
if (!('AurigaChecks.FileUsers' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'file-users.cs') }

function Get-AurigaEndpointProcess($Trial,[switch]$Exited) {
    $cmd = New-AurigaTestCommand $Trial.Peer @('startup::npkg_007_observe_daemon','--ignored','--exact','--nocapture','--test-threads=1')
    $cmd.Environment['AURIGA_TEST_NPKG_PEER'] = $Trial.Run.Root
    $cmd.Environment['AURIGA_TEST_NPKG_NODE'] = $Trial.Node
    $null = $cmd.Environment.Remove('AURIGA_TEST_NPKG_EXITED')
    if ($Exited) { $cmd.Environment['AURIGA_TEST_NPKG_EXITED'] = '1' }
    $text = Invoke-AurigaTestTool $cmd 12000
    if ($Exited) {
        if (!$text.Contains('NPKG-007 exited endpoint=false reacquired=true released=true')) { throw 'No exit proof' }
        return
    }
    if ($text -notmatch 'NPKG-007 pid=([1-9][0-9]*) created=([1-9][0-9]*) protocol=([0-9]+)') { throw 'No server identity' }
    $server = [Diagnostics.Process]::GetProcessById([int]$Matches[1])
    try {
        $Trial.Protocol = [uint32]$Matches[3]
        Assert-AurigaTestChild $server $Trial.Scope.Node ([long]$Matches[2])
        if (!$Trial.Counter.Includes($server)) { throw 'Unexpected kernel peer' }
        $server
    } catch { $server.Dispose(); throw }
}

function Assert-AurigaDaemon($Trial,[switch]$CheckFiles) {
    $found = Get-AurigaEndpointProcess $Trial
    if ($Trial.Owner) {
        try {
            if ($Trial.Owner.HasExited -or $Trial.Owner.Id -ne $found.Id -or $Trial.Owner.StartTime -ne $found.StartTime) {
                throw 'The owner changed during the trial'
            }
        } finally { $found.Dispose() }
    } else {
        $Trial.Owner = $found
        $Trial.Scope.OwnerTime = $found.StartTime.ToFileTimeUtc()
    }
    if ($Trial.App -and ($Trial.App.HasExited -or $Trial.App.Id -eq $Trial.Owner.Id -or
        [AurigaChecks.ProcessCount]::Image($Trial.App) -ne $Trial.Desktop -or
        ![AurigaChecks.FileUsers]::SameUser($Trial.App))) { throw 'Unexpected workbench process' }
    $state = Get-AurigaTestStatus $Trial.Node $Trial.Run.Data
    $pe = [Diagnostics.FileVersionInfo]::GetVersionInfo($Trial.Desktop)
    $version = "$($pe.FileMajorPart).$($pe.FileMinorPart).$($pe.FileBuildPart)"
    if (!$state -or !$state.nodeId -or !$state.identityFingerprint -or $state.remoteGatewayEnabled -or
        $state.keyProtection -eq 'unknown' -or $state.protocolVersion -ne $Trial.Protocol -or
        $state.productVersion -cne $version) { throw 'Status or version mismatch' }
    if (!$Trial.Status) { $Trial.Status = $state }
    if ($state.nodeId -cne $Trial.Status.nodeId -or $state.keyProtection -cne $Trial.Status.keyProtection -or
        $state.identityFingerprint -cne $Trial.Status.identityFingerprint) { throw 'Changed host identity' }
    if (!(Test-AurigaDataLock (Join-Path $Trial.Run.Data 'host.lock'))) { throw 'No lock' }
    if ($CheckFiles) {
        foreach ($file in 'host.lock','control.db','transcript.db') {
            [AurigaChecks.FileUsers]::RequireSingleHolder((Join-Path $Trial.Run.Data $file),$Trial.Owner)
        }
        if (Get-AurigaTestStatus $Trial.Node $Trial.Other) { throw 'Unexpected node at another root' }
        if (Get-ChildItem -LiteralPath $Trial.Other -Force -Filter '*.db') { throw 'Other root opened a database' }
    }
    Assert-AurigaDriverConfig $Trial.Run
}

function Stop-AurigaObservedNode($Trial) {
    Stop-AurigaForegroundOwner $Trial
    if (Get-AurigaTestStatus $Trial.Node $Trial.Run.Data) { throw 'No confirmed owner exit' }
    Get-AurigaEndpointProcess $Trial -Exited
    if ($Trial['DriverRuns']) { $null = Get-AurigaDriverProof $Trial -Stopped }
}
