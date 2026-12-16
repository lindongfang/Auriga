#Requires -Version 7.4
# 在本次验收的独立 pwsh 进程中点入。无名称、无资源限制或终止标志，仅累计自己和子进程。
# https://learn.microsoft.com/windows/win32/procthread/job-objects
if (!$IsWindows) { throw 'Windows desktop required' }
if (!('AurigaChecks.ProcessCount' -as [type])) {
    Add-Type -Path @("$PSScriptRoot/process-count.cs", "$PSScriptRoot/driver-processes.cs")
}

. "$PSScriptRoot/private-root.ps1"
. "$PSScriptRoot/desktop-cleanup.ps1"

function New-AurigaShortcut([string]$Path, [string]$Executable, [string]$DataRoot) {
    if (Test-Path -LiteralPath $Path) { throw 'Existing test shortcut' }
    $shell = New-Object -ComObject WScript.Shell
    try {
        $link = $shell.CreateShortcut($Path)
        $link.TargetPath = $Executable
        $link.WorkingDirectory = [IO.Path]::GetDirectoryName($Executable)
        $link.Arguments = '--data-dir "' + $DataRoot + '" --log-dir "' + (Join-Path $DataRoot logs) + '"'
        $link.Save()
    } finally {
        if ($link) { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($link) }
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
    }
}

function New-AurigaTestCommand([string]$Program, [string[]]$Parameters) {
    $start = [Diagnostics.ProcessStartInfo]::new($Program)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($value in $Parameters) { $start.ArgumentList.Add($value) }
    $start
}

function Get-AurigaTestStatus([string]$Node, [string]$DataRoot, [int]$TimeoutMs=5000) {
    $command = New-AurigaTestCommand $Node @('status','--data-dir',$DataRoot,'--json')
    $raw = Invoke-AurigaTestTool $command $TimeoutMs -AllowFailure
    if ($null -ne $raw) {
        if ([string]::IsNullOrWhiteSpace($raw)) { throw 'Empty status response' }
        try { $raw | ConvertFrom-Json -ErrorAction Stop } catch { throw 'Invalid status response' }
    }
}

function Test-AurigaDataLock([string]$Path) {
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $probe = [IO.File]::Open($Path, [IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,$share)
    try {
        try { $probe.Lock(0,1) } catch [IO.IOException] {
            if (($_.Exception.HResult -band 65535) -eq 33) { return $true }
            throw
        }
        $probe.Unlock(0,1)
        return $false
    } finally { $probe.Dispose() }
}
