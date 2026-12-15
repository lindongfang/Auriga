#Requires -Version 7.4
param([string]$Create)
$ErrorActionPreference = 'Stop'
function New-AurigaTestRoot([string]$Directory) {
    if (![IO.Path]::IsPathFullyQualified($Directory) -or (Test-Path -LiteralPath $Directory)) {
        throw 'Use a fresh, absolute test directory'
    }
    $parent = [IO.Path]::GetDirectoryName($Directory)
    if (![IO.Directory]::Exists($parent)) { throw 'Parent directory is missing' }
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetAccessRuleProtection($true, $false)
    $rule = [Security.AccessControl.FileSystemAccessRule]::new($sid, 'FullControl', 'ContainerInherit,ObjectInherit', 'None','Allow')
    $acl.AddAccessRule($rule)
    [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($Directory),$acl)
    $created = Get-Item -LiteralPath $Directory -Force
    if (($created.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-Acl -LiteralPath $Directory).GetOwner([Security.Principal.SecurityIdentifier]) -ne $sid -or
        @(Get-ChildItem -LiteralPath $Directory -Force).Count) { throw 'Unsafe test directory' }
}

if ($Create) {
    . "$PSScriptRoot/../windows-owner.ps1"
    New-AurigaTestRoot $Create
}
