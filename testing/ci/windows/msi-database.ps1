#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Create','Read')][string]$Task,
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][string]$Data
)
$ErrorActionPreference = 'Stop'
Add-Type -Path (Join-Path $PSScriptRoot 'msi-database.cs')
if ($Task -eq 'Create') {
    [AurigaChecks.MsiDatabase]::Create($Path,$Data)
} else {
    [AurigaChecks.MsiDatabase]::Read($Path,$Data)
}
