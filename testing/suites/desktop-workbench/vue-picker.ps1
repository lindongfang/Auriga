param([int]$AppId,[string]$Run,[ValidateSet('note.txt','card.png','only.png','oversize.txt','cancel')][string]$File)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$process=Get-Process -Id $AppId
if ($process.Path -ne (Join-Path $Run 'bin/vue/auri-desktop.exe' | Resolve-Path).Path) {
  throw 'unexpected test window'
}
$any=[System.Windows.Automation.Condition]::TrueCondition
$win=[System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,$any) |
  Where-Object { $_.Current.NativeWindowHandle -eq $process.MainWindowHandle.ToInt32() -and $_.Current.ProcessId -eq $AppId } |
  Select-Object -First 1
if (!$win) { throw 'test window not found' }
$desc=[System.Windows.Automation.TreeScope]::Descendants
$opening=$File -ne 'cancel'
$button=if ($opening) {'1'} else {'2'}
$limit=[DateTime]::UtcNow.AddSeconds(12)
do {
  $controls=$win.FindAll($desc,$any)
  $fields=@($controls | Where-Object { $_.Current.AutomationId -eq '1148' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Edit' })
  $buttons=@($controls | Where-Object { $_.Current.AutomationId -eq $button -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' })
  if ($fields.Count -eq 1 -and $buttons.Count -eq 1) { break }
  if (!$opening) { exit 0 }
  Start-Sleep -Milliseconds 400
} while ([DateTime]::UtcNow -lt $limit)
if ($fields.Count -ne 1 -or $buttons.Count -ne 1) { throw 'missing scoped file controls' }
if ($opening) {
  $path=(Get-Item -LiteralPath (Join-Path $Run $File)).FullName
  $value=$fields[0].GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
  $value.SetValue($path)
  if ($value.Current.Value -ne $path) { throw 'unexpected selection' }
}
$buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
