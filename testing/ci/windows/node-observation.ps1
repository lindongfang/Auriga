#Requires -Version 7.4
# NPKG-007。独立的测试进程通过本机管理握手读取内核对端，不向桌面添加测试参数。
if (!('AurigaChecks.FileUsers' -as [type])) { Add-Type -Path (Join-Path $PSScriptRoot 'file-users.cs') }

function Get-AurigaEndpointProcess($Trial,[switch]$Exited) {
    $cmd = New-AurigaTestCommand $Trial.Peer @('startup::npkg_007_observe_daemon','--ignored','--exact','--nocapture','--test-threads=1')
    $cmd.Environment['AURIGA_TEST_NPKG_PEER'] = $Trial.Run.Root
    $cmd.Environment['AURIGA_TEST_NPKG_NODE'] = $Trial.Node
    $null = $cmd.Environment.Remove('AURIGA_TEST_NPKG_EXITED')
    if ($Exited) { $cmd.Environment['AURIGA_TEST_NPKG_EXITED'] = '1' }
    $probe = [Diagnostics.Process]::Start($cmd)
    try {
        $out = $probe.StandardOutput.ReadToEndAsync()
        $err = $probe.StandardError.ReadToEndAsync()
        if (!$probe.WaitForExit(12000) -or $probe.ExitCode) { throw 'Independent node observation failed' }
        $text = $out.GetAwaiter().GetResult()
        if ($Exited) {
            if (!$text.Contains('NPKG-007 exited endpoint=false reacquired=true released=true')) { throw 'No exit proof' }
            return
        }
        if ($text -notmatch 'NPKG-007 pid=([1-9][0-9]*) created=([1-9][0-9]*) protocol=([0-9]+)') { throw 'No server identity' }
        $server = [Diagnostics.Process]::GetProcessById([int]$Matches[1])
        $Trial.Protocol = [uint32]$Matches[3]
        if ($server.StartTime.ToFileTimeUtc() -ne [long]$Matches[2] -or
            [AurigaChecks.ProcessCount]::Image($server) -ne $Trial.Node -or
            ![AurigaChecks.FileUsers]::SameUser($server)) {
            $server.Dispose()
            throw 'Unexpected kernel peer'
        }
        $server
    } finally { $probe.Dispose() }
}

function Assert-AurigaDaemon($Trial,[switch]$CheckFiles) {
    $found = Get-AurigaEndpointProcess $Trial
    if ($Trial.Owner) {
        try {
            if ($Trial.Owner.HasExited -or $Trial.Owner.Id -ne $found.Id -or $Trial.Owner.StartTime -ne $found.StartTime) {
                throw 'The owner changed during the trial'
            }
        } finally { $found.Dispose() }
    } else { $Trial.Owner = $found }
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
    Assert-AurigaDaemon $Trial
    $null = & $Trial.Node stop --data-dir $Trial.Run.Data 2>$null
    if ($LASTEXITCODE -or !$Trial.Owner.WaitForExit(15000) -or $Trial.Owner.ExitCode -or
        (Get-AurigaTestStatus $Trial.Node $Trial.Run.Data)) { throw 'No confirmed owner exit' }
    Get-AurigaEndpointProcess $Trial -Exited
    $Trial.Owner.Dispose()
    $Trial.Owner = $null
}
