#Requires -Version 7.4
# NPKG-007 额外实机组。仅在操作者本人启用回环并逐次授权的隔离根使用。
function Wait-AurigaWitnessGateway([bool]$Enabled) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($trial.Owner.HasExited -or $trial.App.HasExited -or
            !(Test-AurigaDataLock (Join-Path $trial.Run.Data 'host.lock'))) { throw 'Witness lost original run' }
        $status = Get-AurigaTestStatus $trial.Node $trial.Run.Data
        if (!$status -or $status.nodeId -cne $trial.Status.nodeId -or
            $status.identityFingerprint -cne $trial.Status.identityFingerprint -or
            $status.keyProtection -cne $trial.Status.keyProtection) { throw 'Witness node changed' }
        if ($status.remoteGatewayEnabled -and $status.remoteListenAddr -cnotmatch '^127\.0\.0\.1:[1-9]\d{0,4}$') {
            throw 'Only a dedicated loopback listener is allowed'
        }
        if ($status.remoteGatewayEnabled -eq $Enabled) { return }
    } while (!$trial.Owner.WaitForExit(750) -and $clock.Elapsed.TotalSeconds -lt 85)
    throw 'Manual gateway change not confirmed'
}

function Send-AurigaPairingPipe($Client) {
    # 配对信息只经过匿名管道，命令行、PowerShell 字符串、证据和日志均不接收。
    $issue = New-AurigaTestCommand $trial.Node @('remote','pairing-code','--data-dir',$trial.Run.Data,'--json')
    $issuer = [Diagnostics.Process]::Start($issue)
    try {
        $created = $issuer.StartTime.ToFileTimeUtc()
        $err = $issuer.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $copy = $issuer.StandardOutput.BaseStream.CopyToAsync($Client.StandardInput.BaseStream)
        if (!$issuer.WaitForExit(5000) -or $issuer.ExitCode -or
            ![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($copy,$err),2000)) { throw 'Pairing pipe failed' }
        $Client.StandardInput.Close()
    } finally {
        try { if (!$issuer.HasExited) { Stop-AurigaTestChild $issuer $trial.Node $created } }
        finally { $issuer.Dispose() }
    }
}

function Read-AurigaWitnessLine([int]$LimitMs) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $read = $trial.Witness.Process.StandardOutput.ReadLineAsync()
    do {
        $remaining = $LimitMs - $timer.ElapsedMilliseconds
        if ($remaining -le 0 -or $trial.Owner.HasExited -or $trial.App.HasExited) { throw 'Witness disconnected or timed out' }
    } while (!$read.Wait([int][Math]::Min(100L,$remaining)))
    $line = $read.GetAwaiter().GetResult()
    if (!$line -or $line.Length -gt 1024) { throw 'Invalid witness line' }
    $line
}

function Confirm-AurigaWitnessStep([string]$Expected,[int]$LimitMs=12000) {
    if ((Read-AurigaWitnessLine $LimitMs) -cne $Expected) { throw 'Missing or reordered live frame' }
    Write-AurigaCheckpoint @{event='witness'; phase=$Expected}
}

function Start-AurigaWitness {
    Assert-AurigaOwner
    $handle = [IO.File]::Open($SharedObserver,'Open','Read','Read')
    try {
        $sha = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($handle))
        if ($sha -ne $SharedObserverSha256) { throw 'Unexpected witness binary' }
        Write-AurigaCheckpoint @{event='witness'; phase='await-manual-loopback'; sha256=$sha}
        [Console]::Error.WriteLine('请在真实终端核对本轮隔离根，在该根启用 127.0.0.1:0 回环。配对请求提交后请本人核对设备和公钥指纹。')
        Wait-AurigaWitnessGateway $true
        $info = New-AurigaTestCommand $SharedObserver @('--observe-shared',$trial.Run.Root)
        $info.RedirectStandardInput = $true
        $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
        $info.StandardErrorEncoding = $null
        $info.RedirectStandardError = $false
        $child = [Diagnostics.Process]::Start($info)
        $trial.Witness = @{Process=$child; Created=$child.StartTime.ToFileTimeUtc()}
        Assert-AurigaTestChild $child $SharedObserver $trial.Witness.Created
        Send-AurigaPairingPipe $child
        Confirm-AurigaWitnessStep 'shared-ready' 90000
    } finally { $handle.Dispose() }
}

function Complete-AurigaWitness {
    $raw = Read-AurigaWitnessLine 12000
    try { $trial.Witness.Report = $raw | ConvertFrom-Json -AsHashtable }
    catch { throw 'Invalid terminal report' }
    Confirm-AurigaWitnessStep 'closed DeviceRevoked' 120000
    $child = $trial.Witness.Process
    if (!$child.WaitForExit(4000) -or $child.ExitCode -or !$child.StandardOutput.EndOfStream) { throw 'Witness did not exit cleanly' }
    [Console]::Error.WriteLine('本次设备已撤权。请在受信终端关闭该隔离根的回环网关。')
    Wait-AurigaWitnessGateway $false
    Assert-AurigaOwner
}

function Close-AurigaWitness {
    if (!$trial.Witness) { return }
    $child = $trial.Witness.Process
    try { if (!$child.HasExited) { Stop-AurigaTestChild $child $SharedObserver $trial.Witness.Created } }
    finally { $child.Dispose() }
}

function Confirm-AurigaWitnessHistory($Report,$First,$Second) {
    if ($Report.Count -ne 2 -or $First.rootSession -ceq $Second.rootSession -or
        $First.generation -ceq $Second.generation) { throw 'Expected two independent sessions' }
    foreach ($key in 'first','second') {
        $value = $Report[$key]
        $proof = if ($key -ceq 'first') { $First } else { $Second }
        if ($value.Count -ne 4 -or $value.rootSession -cnotmatch '^[0-9a-f]{64}$' -or
            $value.generation -cnotmatch '^[0-9a-f]{64}$' -or
            $value.primaryTurn -isnot [long] -or $value.primaryEndSeq -isnot [long] -or
            $value.rootSession -cne $proof.rootSession -or $value.generation -cne $proof.generation -or
            $value.primaryTurn -ne $proof.primaryTurn -or $value.primaryEndSeq -ne $proof.primaryEndSeq -or
            $value.primaryEndSeq -ne $proof.seq) { throw 'Live and offline turns disagree' }
    }
}
