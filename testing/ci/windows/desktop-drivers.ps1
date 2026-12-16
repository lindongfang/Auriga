#Requires -Version 7.4
# 仅供独立验收的新根，配合 desktop-observation.ps1 使用。
function Get-AurigaPublicEnvironmentHash([string]$Nonce) {
    # 与两份替身的白名单一致。只把本轮比较用的摘要交给替身。
    $fields = @($Nonce)
    foreach ($name in 'PATH','PATHEXT','OS','PROCESSOR_ARCHITECTURE') {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ([string]::IsNullOrEmpty($value)) { throw 'Missing public environment input' }
        $fields += $value
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($fields -join [char]0))
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
}

function New-AurigaDriverRun([string]$Parent,[string]$AcpMock,[string]$CodexMock) {
    $nonce = [Guid]::NewGuid().ToString('N')
    $root = Join-Path $Parent "npkg-$nonce"
    New-AurigaTestRoot $root
    $workspace = Join-Path $root 'workspace'
    $data = Join-Path $root 'data'
    New-AurigaTestRoot $workspace
    New-AurigaTestRoot $data
    $environment = Get-AurigaPublicEnvironmentHash $nonce
    $programs = @{}
    $entries = @{}
    $hashes = @{}
    foreach ($driver in 'agy','codex') {
        $source = if ($driver -eq 'agy') { $AcpMock } else { $CodexMock }
        $folder = Join-Path $root $driver
        New-AurigaTestRoot $folder
        $programs[$driver] = Join-Path $folder "npkg-$driver.exe"
        $hashes[$driver] = (Get-FileHash -LiteralPath $source).Hash
        [IO.File]::Copy($source,$programs[$driver],$false)
        if ((Get-FileHash -LiteralPath $programs[$driver]).Hash -cne $hashes[$driver]) { throw 'Wrong mock copy' }
        [IO.File]::WriteAllText((Join-Path $folder 'driver.txt'),"v1 $driver $nonce")
        [IO.File]::WriteAllText((Join-Path $folder 'environment.sha256'),$environment)
        $entries[$driver] = @{
            enabled=$true; customProgram=$programs[$driver]
            source=$(if ($driver -eq 'agy') { 'declarative_acp' } else { 'builtin_plugin' })
        }
    }
    $entries.pi = @{enabled=$false}
    $config = Join-Path $data 'harness-config.json'
    [IO.File]::WriteAllText($config,(@{version=1;entries=$entries}|ConvertTo-Json -Depth 6 -Compress))
    $hashes.config = (Get-FileHash -LiteralPath $config).Hash
    $hashes | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'hashes.json') -Encoding utf8NoBOM
    [pscustomobject]@{
        Root=$root; Data=$data; Workspace=$workspace; Programs=$programs
        Nonce=$nonce; Hashes=$hashes; Config=$config
    }
}

function Read-AurigaDriverEvents($Run,[ValidateSet('agy','codex')][string]$Driver) {
    $dir = Join-Path $Run.Root $Driver
    foreach ($file in Get-ChildItem -LiteralPath $dir -File -Filter 'events-*.jsonl') {
        # Windows 必须允许仍在运行的夹具继续写。最后一个换行之后的半条记录留待下次读取。
        $handle = [IO.File]::Open($file.FullName,'Open','Read',[IO.FileShare]::ReadWrite)
        try {
            $reader = [IO.StreamReader]::new($handle,[Text.Encoding]::UTF8)
            try { $lines = $reader.ReadToEnd().Split([char]10) } finally { $reader.Dispose() }
        } finally { $handle.Dispose() }
        for ($i=0; $i -lt $lines.Count-1; $i++) {
            $record = $lines[$i] | ConvertFrom-Json -AsHashtable
            if ($i -eq 0) {
                if ($record.event -cne 'launch' -or $record.driver -cne $Driver -or
                    $record.noTestOverrides -isnot [bool] -or !$record.noTestOverrides -or
                    $record.ipcStripped -isnot [bool] -or !$record.ipcStripped -or
                    $record.environmentMatches -isnot [bool] -or !$record.environmentMatches -or
                    !$record.cwd -or $record.created -cnotmatch '^[1-9][0-9]+$' -or
                    $file.Name -cne "events-$($record.pid)-$($record.created).jsonl") { throw 'Driver identity missing' }
                $launch = $record
            }
            if ($record.event -eq 'failed') { throw "Fixture $Driver failed" }
            $record.processId = $launch.pid
            $record.createdTime = $launch.created
            $record
        }
    }
}

function Confirm-AurigaDriverProcess($Run,[string]$Driver,$Record) {
    $process = Get-Process -Id $Record.processId
    try {
        if ($process.StartTime.ToFileTimeUtc().ToString() -cne $Record.createdTime -or
            [AurigaChecks.ProcessCount]::Image($process) -ne $Run.Programs[$Driver] -or
            (Get-FileHash -LiteralPath $Run.Programs[$Driver]).Hash -cne $Run.Hashes[$Driver]) {
            throw 'No matching live driver'
        }
        $loaded = @($process.Modules | ForEach-Object { $_.ModuleName })
        if (!$loaded.Count -or $loaded -match '^(vcruntime|msvcp|concrt|vcomp)[0-9].*\.dll$') {
            throw 'Unknown module list or development runtime loaded'
        }
    } finally { $process.Dispose() }
}

function Send-AurigaDriverStep($Run,
        [ValidateSet('acp-hold','acp-approval','codex-a','codex-b')][string]$Label,
        [ValidateSet('closed','reopened','sibling-cancelled','finish')][string]$Stage) {
    $driver = if ($Label.StartsWith('acp-')) { 'agy' } else { 'codex' }
    $path = Join-Path $Run.Root "$driver/$Label-$Stage"
    if (Test-Path -LiteralPath $path) { throw 'Duplicate fixture release' }
    $temp = Join-Path $Run.Root "$driver/step-$([guid]::NewGuid().ToString('N'))"
    [IO.File]::WriteAllText($temp,$Run.Nonce)
    [IO.File]::Move($temp,$path,$false)
}

function Assert-AurigaDriverConfig($Run) {
    if ((Get-FileHash -LiteralPath $Run.Config).Hash -cne $Run.Hashes.config) { throw 'Driver configuration was modified' }
    foreach ($driver in 'agy','codex') {
        if ((Get-FileHash -LiteralPath $Run.Programs[$driver]).Hash -cne $Run.Hashes[$driver]) { throw 'Driver changed' }
        $folder = Join-Path $Run.Root $driver
        if ([IO.File]::ReadAllText((Join-Path $folder 'driver.txt')) -cne "v1 $driver $($Run.Nonce)" -or
            [IO.File]::ReadAllText((Join-Path $folder 'environment.sha256')) -cne (Get-AurigaPublicEnvironmentHash $Run.Nonce)) {
            throw 'Driver observation inputs changed'
        }
    }
}
