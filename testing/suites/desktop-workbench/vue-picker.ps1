# 仅供隔离 Windows 测试机上的 vue-upgrade.ps1 子进程调用。系统文件选择器可能写入账号最近位置。
param(
  [int]$AppId, [long]$StartTicks, [string]$Run,
  [ValidateSet('note.txt','card.png','only.png','oversize.txt','cancel')][string]$Selection
)
if ($MyInvocation.InvocationName -eq '.') { throw '独立子进程专用' }
$ErrorActionPreference='Stop'
Set-StrictMode -Version 3

function Assert-DialogProcess([int]$OwnerId) {
  for ($depth=0; $depth -le 4; $depth++) {
    if ($OwnerId -eq $AppId -and !$process.HasExited) { return }
    $child=Get-CimInstance Win32_Process -Filter "ProcessId=$OwnerId"
    if (!$child -or $child.Name -ne 'msedgewebview2.exe' -or $child.CreationDate -lt $process.StartTime) { break }
    $OwnerId=$child.ParentProcessId
  }
  throw 'dialog owner mismatch'
}

try {
  if (!$IsWindows -or !$Selection -or !$StartTicks -or $Run -notmatch '^[A-Za-z]:\\.+\\vi-[0-9a-f]{16}$') {
    throw 'missing scoped invocation'
  }
  Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
  $process=Get-Process -Id $AppId
  $null=$process.Handle
  if ($process.StartTime.Ticks -ne $StartTicks -or
      $process.Path -ne [IO.Path]::GetFullPath((Join-Path $Run 'bin/Candidate/auri-desktop.exe'))) {
    throw 'unexpected test window'
  }
  $opening=$Selection -ne 'cancel'
  $button=if ($opening) { '1' } else { '2' }
  $limit=[DateTime]::UtcNow.AddSeconds(12)
  do {
    $process.Refresh()
    if ($process.HasExited -or $process.MainWindowHandle -eq [IntPtr]::Zero) { throw 'window gone' }
    $win=[System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    if ($win.Current.ProcessId -ne $AppId) { throw 'wrong window' }
    $controls=$win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
    $fields=@($controls | Where-Object { $_.Current.AutomationId -eq '1148' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Edit' })
    $buttons=@($controls | Where-Object { $_.Current.AutomationId -eq $button -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' })
    if ($fields.Count -eq 1 -and $buttons.Count -eq 1) { break }
    if (!$opening -and !$fields.Count -and !$buttons.Count) { exit 0 }
    Start-Sleep -Milliseconds 400
  } while ([DateTime]::UtcNow -lt $limit)
  if ($fields.Count -ne 1 -or $buttons.Count -ne 1 -or
      $fields[0].Current.ProcessId -ne $buttons[0].Current.ProcessId) { throw 'missing scoped file controls' }
  Assert-DialogProcess $fields[0].Current.ProcessId
  if ($opening) {
    $file=Get-Item -LiteralPath (Join-Path $Run $Selection)
    if ($file.PSIsContainer -or $file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'not a fixture file' }
    $value=$fields[0].GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    $value.SetValue($file.FullName)
    if ($value.Current.Value -ne $file.FullName) { throw 'unexpected selection' }
  }
  Assert-DialogProcess $buttons[0].Current.ProcessId
  $buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
} catch {
  [Console]::Error.WriteLine('No matching isolated test picker')
  exit 1
}
