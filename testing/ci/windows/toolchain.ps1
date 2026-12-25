#Requires -Version 7.4
# 查找本机 x64 MSVC 与 Windows SDK，不启动安装器或加载被检查的程序。
param([string]$VersionOf)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($VersionOf) {
    $item = [Diagnostics.FileVersionInfo]::GetVersionInfo($VersionOf)
    "$($item.FileMajorPart).$($item.FileMinorPart).$($item.FileBuildPart).$($item.FilePrivatePart)"
    return
}
$vswhere=Join-Path "${env:ProgramFiles(x86)}" 'Microsoft Visual Studio/Installer/vswhere.exe'
$vsroot=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vcTools=Join-Path $vsroot 'VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt'
$vct=([IO.File]::ReadAllText($vcTools)).Trim()
$vcbin=Join-Path $vsroot "VC/Tools/MSVC/$vct/bin/Hostx64/x64"
$dump=Join-Path $vcbin 'dumpbin.exe'

if (!$vsroot -or $vct -notmatch '^14\.\d+\.\d+$') { throw 'x64 MSVC needed' }
$sdk = (Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$kits = @(Get-ChildItem -LiteralPath (Join-Path $sdk Include) -Directory |
    Where-Object { $_.Name -match '^10\.0\.\d+\.\d+$' -and
        (Test-Path -LiteralPath (Join-Path $_.FullName 'um/msi.h')) -and
        (Test-Path -LiteralPath (Join-Path $sdk "Lib/$($_.Name)/um/x64/msi.lib")) } |
    Sort-Object { [Version]$_.Name } -Descending)
if (!$kits.Count) { throw 'Windows SDK required' }
$version = $kits[0].Name
$msvc = Join-Path $vsroot "VC/Tools/MSVC/$vct"
$npm = Join-Path (Split-Path (Get-Command npm.cmd -CommandType Application).Source) 'node_modules/npm/bin/npm-cli.js'
$tools = [ordered]@{
    cl=(Join-Path $vcbin cl.exe); link=(Join-Path $vcbin link.exe); dumpbin=$dump
    npm=$npm; makecab=(Join-Path $env:SystemRoot 'System32/makecab.exe')
    expand=(Join-Path $env:SystemRoot 'System32/expand.exe')
}
foreach ($file in $tools.Values) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw 'Required build tool not found' }
}
$tools.msvc = $vct
$tools.sdk = $version
$tools.include = @((Join-Path $msvc include),(Join-Path $sdk "Include/$version/ucrt"),
    (Join-Path $sdk "Include/$version/um"),(Join-Path $sdk "Include/$version/shared"))
$tools.lib = @((Join-Path $msvc lib/x64),(Join-Path $sdk "Lib/$version/ucrt/x64"),
    (Join-Path $sdk "Lib/$version/um/x64"))
$tools | ConvertTo-Json -Compress
