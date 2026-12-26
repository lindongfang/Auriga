#Requires -Version 7.4
# Windows Installer 要求非版本文件使用其原生 FileHash。只读核对，不执行文件。
param([Parameter(Mandatory)][string]$Node,[Parameter(Mandatory)][string]$Desktop)
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
try {
    $hash = $installer.FileHash($Node,0)
    try {
        $parts = @(1..4 | ForEach-Object { $hash.IntegerData($_) })
        [ordered]@{
            parts=$parts
            version=$installer.FileVersion($Desktop,$false)
            language=$installer.FileVersion($Desktop,$true)
        } | ConvertTo-Json -Compress
    } finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($hash) }
} finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer) }
