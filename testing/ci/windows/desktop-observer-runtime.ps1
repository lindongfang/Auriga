#Requires -Version 7.4
# 观察器独立使用外部核准的运行时。整个调用期间持有该文件的只读句柄。
function Invoke-AurigaObserver($Runtime,[string[]]$Parameters) {
    if (![IO.Path]::IsPathFullyQualified($Runtime.Program) -or $Runtime.Program -cnotmatch '^[a-zA-Z]:[\\/]' -or
        $Runtime.Sha256 -notmatch '^[a-f0-9]{64}$' -or $Runtime.Version -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') {
        throw 'Invalid observer runtime input'
    }
    try {
        $handle = [IO.File]::Open($Runtime.Program,'Open','Read','Read')
    } catch { throw 'Observer runtime unavailable' }
    try {
        $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($handle))
        if ($digest -ne $Runtime.Sha256) { throw 'Untrusted observer runtime' }
        $info = New-AurigaTestCommand $Runtime.Program (@('--no-warnings',"$PSScriptRoot/desktop-timeline.mjs") + $Parameters)
        # 只隔离观察器的可选脚本加载入口，工作台和节点不继承这里的设置。
        foreach ($name in 'NODE_OPTIONS','NODE_PATH') { $null = $info.Environment.Remove($name) }
        $raw = Invoke-AurigaTestTool $info 12000
        try { $result = $raw | ConvertFrom-Json } catch { throw 'Invalid observer response' }
        if ($result.runtime -cne $Runtime.Version) { throw 'Unexpected observer version' }
        $result
    } finally { $handle.Dispose() }
}

function New-AurigaObserver([string]$Program,[string]$Sha256,[string]$Version) {
    $runtime = @{Program=$Program; Sha256=$Sha256; Version=$Version}
    $ready = Invoke-AurigaObserver $runtime @('--check-runtime')
    if ($ready.sqlite -ne $true) { throw 'Missing observer database support' }
    $runtime
}
