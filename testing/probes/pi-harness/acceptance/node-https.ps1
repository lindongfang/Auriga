param([switch]$Browser, [switch]$Controlled, [switch]$Live)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../../../..')).Path
$binary = Join-Path $root 'app/target/debug/acp-remote.exe'
$base = (New-Item -Force -ItemType Directory (Join-Path $root '.tmp')).FullName
$work = (New-Item -ItemType Directory (Join-Path $base ("pi-node-" + [Guid]::NewGuid()))).FullName
$node = $null
$key = [Security.Cryptography.RSA]::Create(2048)
try {
    $request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
        'CN=localhost', $key, [Security.Cryptography.HashAlgorithmName]::SHA256,
        [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $san = [Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
    $san.AddIpAddress([Net.IPAddress]::Loopback)
    $request.CertificateExtensions.Add($san.Build())
    $cert = $request.CreateSelfSigned([DateTimeOffset]::UtcNow.AddMinutes(-1), [DateTimeOffset]::UtcNow.AddHours(1))
    [IO.File]::WriteAllText("$work/node.pem", $cert.ExportCertificatePem())
    [IO.File]::WriteAllText("$work/key.pem", $key.ExportPkcs8PrivateKeyPem())
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    try { $port = $listener.LocalEndpoint.Port } finally { $listener.Stop() }
    $origin = "https://127.0.0.1:$port"
    $dir = $work.Replace('\','/')
    @(
        "data_dir = `"$dir/data`""
        "listen = `"127.0.0.1:$port`""
        "canonical_origin = `"$origin`""
        "tls_cert = `"$dir/node.pem`""
        "tls_key = `"$dir/key.pem`""
    ) | Set-Content -Encoding utf8NoBOM "$work/node.toml"
    $node = Start-Process $binary -WorkingDirectory $work -ArgumentList '--config node.toml daemon start' -PassThru -WindowStyle Hidden
    $ready = $false
    for ($i = 0; $i -lt 50 -and !$node.HasExited; $i++) {
        $html = & curl.exe --noproxy '*' --silent --fail --cacert "$work/node.pem" --max-time 2 "$origin/"
        if ($LASTEXITCODE -eq 0 -and ($html -match '<html')) { $ready = $true; break }
        Start-Sleep -Milliseconds 200
    }
    if (!$ready) { throw '节点 HTTPS 页面未就绪' }
    '{"httpsRoot":true}'
    if ($Browser -or $Controlled -or $Live) {
        $mode = if ($Live) { 'live' } elseif ($Controlled) { 'controlled' } else { 'pi' }
        $pin = [Convert]::ToBase64String([Security.Cryptography.SHA256]::HashData($key.ExportSubjectPublicKeyInfo()))
        node "$PSScriptRoot/browser.mjs" $work $origin $pin (Join-Path $root 'app/target/debug/pi-probe-pair.exe') $mode
        if ($LASTEXITCODE) { throw '同源 Web 验收失败' }
    }
} catch {
    $primary = $_
    throw
} finally {
    $failures = @()
    try {
        if ($node -and !$node.HasExited) {
            $stop = Start-Process $binary -WorkingDirectory $work -ArgumentList '--config node.toml daemon stop' -WindowStyle Hidden -PassThru
            if (!$stop.WaitForExit(10000)) { $stop.Kill($true); [void]$stop.WaitForExit(5000); throw '停止命令超时' }
        }
    } catch { $failures += $_ }
    try {
        if ($node -and !$node.WaitForExit(10000)) { $node.Kill($true); if (!$node.WaitForExit(5000)) { throw '节点强制终止后仍未在时限内退出' }; throw '节点正常关闭超时' }
    } catch { $failures += $_ }
    try { $key.Dispose() } catch { $failures += $_ }
    try {
        if ([IO.Path]::GetDirectoryName($work) -ne $base) { throw '临时目录越界' }
        for ($i = 0; ; $i++) {
            try { Remove-Item -LiteralPath $work -Recurse -Force; break }
            catch { if ($i -ge 5) { throw }; Start-Sleep -Milliseconds 200 }
        }
    } catch { $failures += $_ }
    if ($failures.Count) {
        $joined = ($failures | ForEach-Object { $_.Exception.Message }) -join '; '
        if ($primary) { Write-Warning "清理阶段发生 $($failures.Count) 项错误: $joined" }
        else { throw [AggregateException]::new("节点清理失败: $joined", [Exception[]]($failures | ForEach-Object { $_.Exception })) }
    }
}
