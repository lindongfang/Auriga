#Requires -Version 7.4
# IVS-016. Only known successful, already stopped, synthetic vue-upgrade.ps1 runs.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $RunParent,
    [Parameter(Mandatory)][string] $FreshScope,
    [Parameter(Mandatory)][string] $ExpectedHashes,
    [Parameter(Mandatory)][string] $Worker,
    [Parameter(Mandatory)][string] $WorkerSha256,
    [string] $PasteScope,
    [string] $PasteHashes
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$stage = 'preconditions'
$locks = [Collections.Generic.List[IO.FileStream]]::new()
$process = $null
$exit = 2

function Assert-IvrPath([string] $Path, [bool] $IsDirectory) {
    if ($Path -notmatch '^[a-zA-Z]:[\\/]' -or $Path.Substring(2).Contains(':') -or
        $Path -match '(?:^|[\\/])\.{1,2}(?:[\\/]|$)' -or
        $Path -match '[. ](?:[\\/]|$)') { throw 'local absolute path required' }
    $full = [IO.Path]::GetFullPath($Path)
    $item = Get-Item -LiteralPath $full -Force
    if ($IsDirectory -ne ($item -is [IO.DirectoryInfo])) { throw 'unexpected path type' }
    if (!$IsDirectory -and $item.LinkType) { throw 'linked file' }
    while ($item) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'reparse point' }
        $item = if ($item -is [IO.DirectoryInfo]) { $item.Parent } else { $item.Directory }
    }
}

function Assert-IvrPrivateRoot([string] $Path) {
    Assert-IvrPath $Path $true
    $acl = Get-Acl -LiteralPath $Path
    $type = [Security.Principal.SecurityIdentifier]
    $rules = @($acl.GetAccessRules($true, $true, $type))
    if (!$acl.AreAccessRulesProtected -or $acl.GetOwner($type) -ne $sid -or !$rules.Count) {
        throw 'unexpected root owner or inherited access'
    }
    foreach ($rule in $rules) {
        if ($rule.IdentityReference -ne $sid -or $rule.AccessControlType -ne 'Allow') {
            throw 'not a private test root'
        }
    }
}

function Register-IvrInput([string] $Scope, [string] $Json, [bool] $Fresh) {
    if ($Scope -cnotmatch '^vi-[0-9a-f]{16}$') { throw 'synthetic scope required' }
    $dir = Join-Path $RunParent $Scope
    Assert-IvrPrivateRoot $dir
    $file = Join-Path $dir 'data/host.lock'
    Assert-IvrPath $file $false
    # No write access, no changes to host.lock or host.lock.meta. Hold until all reads finish.
    $locks.Add([IO.File]::Open($file, 'Open', 'Read', 'None'))
    $paths = @{
        CandidateDesktop = 'bin/Candidate/auri-desktop.exe'
        CandidateNode = 'bin/Candidate/auri.exe'
        Driver = 'bin/mock_codex_app_server.exe'
    }
    Assert-IvrPath (Join-Path $dir 'bin') $true
    Assert-IvrPath (Join-Path $dir 'bin/Candidate') $true
    if (@(Get-ChildItem -LiteralPath (Join-Path $dir 'bin') -Force).Count -ne 2 -or
        @(Get-ChildItem -LiteralPath (Join-Path $dir 'bin/Candidate') -Force).Count -ne 2) {
        throw 'unexpected program set'
    }
    if ($Fresh) {
        Assert-IvrPath (Join-Path $dir 'control.aurigabk') $false
        Assert-IvrPath (Join-Path $dir 'snapshot') $true
    } elseif ((Test-Path -LiteralPath (Join-Path $dir 'snapshot')) -or
              (Test-Path -LiteralPath (Join-Path $dir 'control.aurigabk'))) {
        throw 'incompatible paste scope'
    }
    $hashes = ConvertFrom-Json -InputObject $Json -AsHashtable -NoEnumerate
    if ($hashes -isnot [Collections.IDictionary] -or $hashes.Count -ne $paths.Count) { throw 'input count' }
    foreach ($key in $paths.Keys) {
        $hash = $hashes[$key]
        if ($hash -isnot [string] -or $hash -notmatch '^[0-9a-f]{64}$') { throw 'hash required' }
        $artifact = Join-Path $dir $paths[$key]
        Assert-IvrPath $artifact $false
        if ((Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash -ne $hash) {
            throw 'untrusted image'
        }
    }
    return $hashes
}

try {
    if (!$IsWindows -or $MyInvocation.InvocationName -eq '.' -or
        [bool]$PasteScope -ne [bool]$PasteHashes -or $PasteScope -eq $FreshScope) {
        throw 'unsupported invocation'
    }
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    Assert-IvrPath $RunParent $true
    $RunParent = (Get-Item -LiteralPath $RunParent).FullName
    if ($RunParent -eq [IO.Path]::GetPathRoot($RunParent)) { throw 'test parent required' }
    $stage = 'input-fresh'
    $inputs = Register-IvrInput $FreshScope $ExpectedHashes $true
    if ($PasteScope) {
        $stage = 'input-paste'
        $other = Register-IvrInput $PasteScope $PasteHashes $false
        if ($other.CandidateNode -ne $inputs.CandidateNode -or $other.Driver -ne $inputs.Driver -or
            $other.CandidateDesktop -eq $inputs.CandidateDesktop) {
            throw 'expected same node and driver, separate observation desktop'
        }
    }
    $stage = 'worker'
    Assert-IvrPath $Worker $false
    if ($Worker -notmatch '\.exe$' -or $WorkerSha256 -notmatch '^[0-9a-f]{64}$' -or
        (Get-FileHash -LiteralPath $Worker -Algorithm SHA256).Hash -ne $WorkerSha256) {
        throw 'worker digest'
    }
    $checker = Join-Path $PSScriptRoot 'restore.mjs'
    Assert-IvrPath $checker $false
    $node = (Get-Command node.exe -CommandType Application | Select-Object -First 1).Source

    $stage = 'new-private-root'
    . "$PSScriptRoot/../../../ci/windows/private-root.ps1"
    $scope = 'ivr-' + [Guid]::NewGuid().ToString('N')
    $work = Join-Path $RunParent $scope
    New-AurigaTestRoot $work
    Assert-IvrPrivateRoot $work
    Write-Host "RUN IVS-016 restore $scope"
    $spec = [Diagnostics.ProcessStartInfo]::new($node)
    $spec.UseShellExecute = $false
    $spec.WorkingDirectory = $work
    $spec.CreateNoWindow = $true
    $spec.WindowStyle = 'Hidden'
    $spec.RedirectStandardInput = $true
    $spec.RedirectStandardError = $true
    $spec.RedirectStandardOutput = $true
    $spec.Environment.Clear()
    foreach ($key in 'SystemRoot','windir','SystemDrive','ProgramFiles','ProgramFiles(x86)',
        'ProgramW6432','ProgramData','NUMBER_OF_PROCESSORS','PROCESSOR_ARCHITECTURE','PATHEXT') {
        $value = [Environment]::GetEnvironmentVariable($key)
        if ($value) { $spec.Environment[$key] = $value }
    }
    $spec.Environment['PATH'] = "$env:SystemRoot\System32;$env:SystemRoot"
    foreach ($name in 'tmp','profile','profile/Local','profile/Roaming','logs') {
        $null = New-Item -ItemType Directory -Path (Join-Path $work $name)
    }
    $spec.Environment['TEMP'] = Join-Path $work 'tmp'
    $spec.Environment['TMP'] = Join-Path $work 'tmp'
    $spec.Environment['HOME'] = Join-Path $work 'profile'
    $spec.Environment['USERPROFILE'] = Join-Path $work 'profile'
    $spec.Environment['LOCALAPPDATA'] = Join-Path $work 'profile/Local'
    $spec.Environment['APPDATA'] = Join-Path $work 'profile/Roaming'
    foreach ($param in @('--experimental-sqlite', $checker, $FreshScope, $Worker,
        $WorkerSha256, $inputs.CandidateNode, $PasteScope)) {
        $spec.ArgumentList.Add([string]$param)
    }
    $stage = 'restore-and-compare'
    $exit = 1
    $process = [Diagnostics.Process]::Start($spec)
    $process.StandardInput.Close()
    $discard = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $output = $process.StandardOutput.ReadToEndAsync()
    if (!$process.WaitForExit(420000)) {
        $process.Kill($true)
        if (!$process.WaitForExit(15000)) { throw 'reap' }
        throw 'timeout'
    }
    $null = $discard.GetAwaiter().GetResult()
    $result = $output.GetAwaiter().GetResult().Trim()
    if ($result -notmatch '^\{[A-Za-z0-9.":,{}\[\]_-]+\}$') { throw 'unclassified worker failure' }
    Write-Output $result
    if ($process.ExitCode -ne 0) { throw 'fixture mismatch' }
    Assert-IvrPrivateRoot $work
    $exit = 0
} catch {
    $line = $_.InvocationInfo.ScriptLineNumber
    [Console]::Error.WriteLine("IVS-016 restore blocked stage=$stage line=$line")
} finally {
    if ($process) {
        try {
            if (!$process.HasExited) { $process.Kill($true); $null = $process.WaitForExit(15000) }
        } finally { $process.Dispose() }
    }
    foreach ($lock in $locks) { $lock.Dispose() }
}
exit $exit
