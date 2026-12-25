#Requires -Version 5.1
# NPKG-010..013. Read-only. Use the disposable VM account, never a user's installation.
[CmdletBinding()]
param([switch]$DisposableVm)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($PSVersionTable.PSEdition -eq 'Core' -and !$IsWindows) { throw 'Windows required' }
if (![Environment]::Is64BitProcess) { throw 'x64 observer required' }
if (!('AurigaChecks.Installation' -as [type])) { Add-Type -Path "$PSScriptRoot/installation-state.cs" }

function Get-AurigaMsiPaths([string]$Version) {
    $dir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "Programs\Auriga\$Version"
    @{
        Folder=$dir; Node=(Join-Path $dir 'auri.exe'); Desktop=(Join-Path $dir 'auri-desktop.exe')
        Link=(Join-Path ([Environment]::GetFolderPath('Programs')) "Auriga $Version.lnk")
        Sentinel=(Join-Path $dir 'auriga-unmanaged-test.txt')
    }
}

function Get-AurigaInstalledFiles([hashtable]$Paths) {
    $facts = [ordered]@{ folder=[AurigaChecks.Installation]::ObjectId($Paths.Folder,$true) }
    foreach ($role in 'Node','Desktop','Link','Sentinel') {
        $file = $Paths[$role]
        $objectId = [AurigaChecks.Installation]::ObjectId($file,$false)
        $entry = [ordered]@{ id=$objectId; sha256=$null }
        if ($objectId) {
            $entry.sha256 = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            if ($role -eq 'Link') {
                $shell = New-Object -ComObject WScript.Shell
                $link = $shell.CreateShortcut($file)
                try {
                    $entry.target = $link.TargetPath -eq $Paths.Desktop
                    $entry.noArguments = [string]::IsNullOrEmpty($link.Arguments)
                    $entry.workDir = $link.WorkingDirectory.TrimEnd('\') -eq $Paths.Folder
                } finally {
                    $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($link)
                    $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
                }
            }
            if ($objectId -cne [AurigaChecks.Installation]::ObjectId($file,$false)) { throw 'File changed during observation' }
        }
        $facts[$role] = $entry
    }
    $facts.count = if ($facts.folder) { [IO.Directory]::GetFileSystemEntries($Paths.Folder).Length } else { 0 }
    $facts
}

function Get-AurigaRegistration($User,[string]$Version,[string]$Product,[string]$Node,[string]$Desktop) {
    $paths = Get-AurigaMsiPaths $Version
    $result = [ordered]@{
        version=$Version; product=$Product; files=(Get-AurigaInstalledFiles $paths)
        managed=[AurigaChecks.Installation]::Property($Product,1,'State')
        user=[AurigaChecks.Installation]::Property($Product,2,'State')
        machine=[AurigaChecks.Installation]::Property($Product,4,'State')
    }
    if ($result.user) {
        $result.package = [Guid]::ParseExact([AurigaChecks.Installation]::Property($Product,2,'PackageCode'),'B').ToString('B').ToUpperInvariant()
        $result.correctVersion = [AurigaChecks.Installation]::Property($Product,2,'VersionString') -ceq $Version
        $result.correctPath = [AurigaChecks.Installation]::Property($Product,2,'InstallLocation').TrimEnd('\') -eq $paths.Folder
    }
    $key = $User.OpenSubKey("Software\Auriga\Packages\$Version")
    try {
        foreach ($role in 'Node','Desktop') {
            $code = if ($role -eq 'Node') { $Node } else { $Desktop }
            $present = $null -ne $key -and $role -in $key.GetValueNames()
            $result[$role] = [ordered]@{
                state=[AurigaChecks.Installation]::Component($Product,$code)
                present=$present
                correctPath=($present -and $key.GetValueKind($role) -eq 'String' -and $key.GetValue($role) -eq $paths[$role])
            }
        }
    } finally { if ($key) { $key.Dispose() } }
    $result
}

function Get-AurigaMarkers([string]$Fence,$Record) {
    $root = [AurigaChecks.Installation]::ObjectId($Fence,$true)
    $result = [ordered]@{ root=$root; count=0; journal=$Record }
    if ($root) { $result.count = [IO.Directory]::GetFileSystemEntries($Fence).Length }
    if ($Record) {
        foreach ($role in 'Outer','Inner') {
            $marker = $Record.$role
            if ($marker) {
                $dir = Join-Path $Fence $marker
                $id = [AurigaChecks.Installation]::ObjectId($dir,$true)
                $count = if ($id) { [IO.Directory]::GetFileSystemEntries($dir).Length } else { 0 }
                $result[$role] = @{ id=$id; count=$count }
            }
        }
    }
    $result
}

function Get-AurigaPackageObservation {
    if (!$DisposableVm) { throw 'Disposable VM required' }
    $family = 'D123A397-459B-41C3-B2FA-033DFFF938EE'
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if (!$local -or ![Environment]::GetFolderPath('Programs')) { throw 'Known folders unavailable' }
    $user = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser','Registry64')
    try {
        $key = $user.OpenSubKey("Software\Auriga\Maintenance-$family")
        $record = $null
        if ($key) {
            try {
                if ($key.SubKeyCount -or $key.ValueCount -ne 1 -or $key.GetValueKind('Operation') -ne 'Binary') {
                    throw 'Unknown maintenance state'
                }
                $record = [AurigaChecks.Journal]::new($key.GetValue('Operation'),[Security.Principal.WindowsIdentity]::GetCurrent().User.Value)
            } finally { $key.Dispose() }
        }
        $pending = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager')
        try {
            $unclear = @($pending.GetValueNames() | Where-Object { $_ -in 'PendingFileRenameOperations','PendingFileRenameOperations2' }).Length
        } finally { $pending.Dispose() }
        foreach ($dir in 'Programs','Programs\Auriga') {
            $null = [AurigaChecks.Installation]::ObjectId((Join-Path $local $dir),$true)
        }
        [ordered]@{
            at=[DateTime]::UtcNow.ToString('o')
            pendingRenameValues=$unclear
            family=[AurigaChecks.Installation]::Related("{$family}")
            maintenance=(Get-AurigaMarkers (Join-Path $local ".auriga-msi-$family") $record)
            old=(Get-AurigaRegistration $user '0.0.1' '{532AF379-F2F7-48CB-BC22-100865B0915F}' '{3A875C35-0D58-401F-86E2-9963363D37F0}' '{15231ECC-7D2D-4E0F-80EE-ABF829161161}')
            candidate=(Get-AurigaRegistration $user '0.1.0' '{7EE0FE05-327C-45D8-B02D-4011C20832BA}' '{B08B59EB-D145-4C7C-BEFF-CF7B528C2D3A}' '{62F2458A-8D79-48A6-AA34-97CE28361EC3}')
        }
    } finally { $user.Dispose() }
}

if ($MyInvocation.InvocationName -ne '.') {
    Get-AurigaPackageObservation | ConvertTo-Json -Depth 9
}
