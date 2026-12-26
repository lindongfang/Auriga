#Requires -Version 7.4
# NPKG-010/011 报告校验器对照。仅使用临时模拟物，不执行安装或读取真实产品数据。
[CmdletBinding()]
param([Parameter(Mandatory)][string]$EvidenceRoot)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/private-root.ps1"
. "$PSScriptRoot/installation-observation.ps1"
. "$PSScriptRoot/maintenance-observation.ps1"

function Confirm-AurigaRefusal([scriptblock]$Action,[string]$Reason) {
    try { & $Action } catch {
        if ($_.Exception.Message -notlike $Reason) { throw }
        return
    }
    throw "Missing rejection $Reason"
}

New-AurigaTestRoot $EvidenceRoot
Confirm-AurigaRefusal { Get-AurigaPackageObservation } 'Disposable VM required'
$paths = @{
    Folder=$EvidenceRoot; Link=(Join-Path $EvidenceRoot 'trial.lnk')
    Node=(Join-Path $EvidenceRoot 'server.exe'); Desktop=(Join-Path $EvidenceRoot 'window.exe')
    Sentinel=(Join-Path $EvidenceRoot 'unmanaged.txt')
}
$absent = Get-AurigaInstalledFiles $paths
foreach ($key in 'Node','Desktop','Sentinel') { [IO.File]::WriteAllText($paths[$key],"fixture-$key") }
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($paths.Link)
$link.TargetPath = $paths.Desktop
$link.WorkingDirectory = $paths.Folder
$link.Save()
$observed = Get-AurigaInstalledFiles $paths
if ($absent.count -or $observed.count -ne 4 -or !$observed.Link.target -or !$observed.Link.noArguments -or
    !$observed.Link.workDir -or !$observed.Sentinel.id) { throw 'File observer mismatch' }
$fake = [Guid]::NewGuid().ToString('B')
if ([AurigaChecks.Installation]::Property($fake,2,'State') -or
    [AurigaChecks.Installation]::Related($fake).Length -ne 0 -or
    [AurigaChecks.Installation]::Component($fake,[Guid]::NewGuid().ToString('B')) -ne -1) {
    throw 'Unexpected result for nonexistent registration'
}

$source = [pscustomobject]@{
    workbench='vue'; development=$false
    kind=@{ version='0.0.1'; code=$fake; trial='ordinary' }
    payload=@{ node=$observed.Node.sha256.ToLowerInvariant(); desktop=$observed.Desktop.sha256.ToLowerInvariant() }
    release=@{ code=[Guid]::NewGuid().ToString('B') }
}
$valid = @{ state=3; present=$true; correctPath=$true }
$none = @{ state=-1; present=$false; correctPath=$false }
$snapshot = @{
    family=@($source.release.code); maintenance=@{root=$null;journal=$null}; pendingRenameValues=0
    old=@{ product=$source.release.code; version='0.0.1'; files=$observed; user='5'; machine=$null; managed=$null
        correctPath=$true; correctVersion=$true; package=$fake; Node=$valid; Desktop=$valid }
    candidate=@{ files=$absent; user=$null; machine=$null; managed=$null; Node=$none; Desktop=$none }
}
$installedDir = (Get-AurigaMsiPaths '0.0.1').Folder
Assert-AurigaInstalledPair $snapshot $source $installedDir
foreach ($alter in @(
    { $mutated.old.correctVersion=$false }, { $mutated.old.Node.state=2 }, { $mutated.old.machine='5' },
    { $mutated.old.files.Link.target=$false }, { $mutated.candidate.Desktop.present=$true },
    { $mutated.old.files.Desktop.sha256='0'*64 }, { $mutated.maintenance.root='leftover' },
    { $mutated.pendingRenameValues=1 }, { $mutated.old.package=[Guid]::NewGuid().ToString('B') }
)) {
    $mutated = $snapshot | ConvertTo-Json -Depth 9 | ConvertFrom-Json -AsHashtable
    & $alter
    Confirm-AurigaRefusal { Assert-AurigaInstalledPair $mutated $source $installedDir } 'Unexpected *'
}
$unmarked = $source | Select-Object -Property * -ExcludeProperty workbench
Confirm-AurigaRefusal { Assert-AurigaInstalledPair $snapshot $unmarked $installedDir } 'Unexpected workbench'
foreach ($entry in 'web','vue-preview','vue-candidate',$null) {
    $source.workbench = $entry
    Confirm-AurigaRefusal { Assert-AurigaInstalledPair $snapshot $source $installedDir } 'Unexpected workbench'
}
$source.workbench = 'vue'
$source.development = $true
Confirm-AurigaRefusal { Assert-AurigaInstalledPair $snapshot $source $installedDir } 'Unexpected installation'
$codec = [Text.Encoding]::Unicode
$bytes = [byte[]]::new(1212)
[BitConverter]::GetBytes([uint32]0x41550101).CopyTo($bytes,0)
$bytes[4]=2; $bytes[8]=2; $bytes[788]=1; $bytes[936]=2
$bytes[1200]=6; $bytes[1204]=3
foreach ($offset in 12,90,168,630,792,940,1084) {
    $codec.GetBytes([guid]::NewGuid().ToString('B')).CopyTo($bytes,$offset)
}
$codec.GetBytes('test-user').CopyTo($bytes,246)
$record = [AurigaChecks.Journal]::new($bytes,'test-user')
$marker = Join-Path $EvidenceRoot 'trial-marker'
$null = [IO.Directory]::CreateDirectory((Join-Path $marker $record.Outer))
$state = Get-AurigaMarkers $marker $record
if (!$record.SameUser -or $record.Before.Version -ne 1 -or $record.After.Version -ne 2 -or $record.Phase -ne 6 -or
    $record.Remaining -ne 3 -or $state.count -ne 1 -or !$state.Outer.id -or $state.Inner.id -or
    [AurigaChecks.Journal]::new($bytes,'other').SameUser) { throw 'Journal reader mismatch' }
$bytes[0]=0
Confirm-AurigaRefusal { [AurigaChecks.Journal]::new($bytes,'test-user') } '*Unexpected journal*'

$log = Join-Path $EvidenceRoot 'installer.log'
@('ignore TEST_SECRET', 'Auriga maintenance blocked. Close both programs',
  'Action ended 18:01:33: AuCheck. Return value 3.') | Set-Content -LiteralPath $log -Encoding Unicode
$events = @(Read-AurigaInstallerEvents $log)
Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 $events } 'Expected an explicit*'
foreach ($reason in 'identity','paths','registration','restart','unknown','desktop-busy','node-busy') {
    @('ignore TEST_SECRET', "Auriga preflight blocked: $reason. Maintenance cancelled.",
      'Action ended 18:01:33: AuCheck. Return value 3.') | Set-Content -LiteralPath $log -Encoding Unicode
    $events = @(Read-AurigaInstallerEvents $log)
    if ($reason -cne 'node-busy') {
        Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 $events } 'Expected an explicit*'
    }
    Assert-AurigaBlocked 1603 $events $reason
}
Assert-AurigaBlocked 1603 $events
if ($events.Count -ne 2 -or ($events | ConvertTo-Json) -match 'TEST_SECRET') { throw 'Unexpected log contents' }
Confirm-AurigaRefusal { Assert-AurigaBlocked 0 $events } 'Expected an explicit*'
Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 @($events[1]) } 'Expected an explicit*'
Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 ($events + @{event='preflight'; line=4; reason='node-busy'}) } 'Expected an explicit*'
Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 ($events + @{event='preflight'; line=1; reason='unknown'}) } 'Expected an explicit*'
Confirm-AurigaRefusal { Assert-AurigaBlocked 1603 ($events + @{event='InstallExecute'; line=4; result=1}) } 'Expected an explicit*'
'PASS synthetic installation, journal, maintenance refusal and redaction checks'
