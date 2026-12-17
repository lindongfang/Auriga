#Requires -Version 7.4
# IVS-009 / NPKG-007。只读取本轮隔离日志，既有行和窗口出现时刻不用于推断热附着耗时。
function Read-AurigaTimingBytes([string]$Path) {
    if (!(Test-Path -LiteralPath $Path)) { return ,([byte[]]::new(0)) }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or $item.Length -gt 10MB -or
        $item.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        $item.Directory.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Invalid fixture log' }
    $stream = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite, Delete')
    try {
        if ($stream.Length -gt 10MB) { throw 'Oversized log' }
        $bytes = [byte[]]::new($stream.Length)
        $stream.ReadExactly($bytes, 0, $bytes.Length)
        return ,$bytes
    } finally { $stream.Dispose() }
}

function Get-AurigaLogBoundary([string]$Data) {
    $file = Join-Path $Data 'logs/auriga.log'
    $bytes = Read-AurigaTimingBytes $file
    $hash = [Security.Cryptography.SHA256]::HashData($bytes)
    return @{ File=$file; Offset=$bytes.Length; Prefix=[Convert]::ToHexString($hash) }
}

function Confirm-AurigaAttachTime($Boundary, [hashtable]$Sample) {
    $bytes = Read-AurigaTimingBytes $Boundary.File
    $offset = $Boundary.Offset
    if ($bytes.Length -lt $offset) { throw 'Truncated log' }
    $hasher = [Security.Cryptography.SHA256]::Create()
    try { $prefix = [Convert]::ToHexString($hasher.ComputeHash($bytes,0,$offset)) }
    finally { $hasher.Dispose() }
    if ($prefix -cne $Boundary.Prefix) { throw 'Changed log prefix' }
    $tail = [Text.Encoding]::UTF8.GetString($bytes, $offset, $bytes.Length - $offset)
    # 保留行尾，不能把被截断的 300.00001 当成有效的 300。边界处跨轮拼接的首行也不可信。
    $target = 'auriga_desktop::startup:'
    $lines = $tail -split '(?<=\n)'
    $added = @($lines | Where-Object { $_.Contains($target) })
    # 偏移可能落在标记中或其后。只重读横跨边界的这一行，不能让它算作静默或被后面的有效行掩盖。
    $joined = $false
    if ($offset -gt 0 -and $bytes.Length -gt $offset -and $bytes[$offset - 1] -ne 10) {
        $start = [Array]::LastIndexOf($bytes, [byte]10, $offset - 1) + 1
        $before = [Text.Encoding]::UTF8.GetString($bytes, $start, $offset - $start)
        $joined = ($before + $lines[0]).Contains($target)
    }
    if ($Sample.group -ne 'hot') {
        if ($joined -or $added.Count) { throw 'Unexpected attach diagnostic' }
        return
    }
    if ($joined -or $added.Count -ne 1 -or $added[0] -cnotmatch (
        '^\S+ +DEBUG auriga_desktop::startup: initial_attach desktop_pid=([1-9]\d*) ' +
        'attach_handshake_ms=(\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?)\r?\n\z'
    )) { throw 'Expected one attach diagnostic' }
    $value = [double]::Parse($Matches[2], [Globalization.CultureInfo]::InvariantCulture)
    if ($Matches[1] -cne [string]$Sample.desktopPid -or ![double]::IsFinite($value) -or
        $value -gt ($Sample.windowMs + 1)) { throw 'Invalid attach timing or desktop identity' }
    $Sample.attachHandshakeMs = $value
    $Sample.hotWithinBudget = $value -le 300
}
