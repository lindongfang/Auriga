param([int]$DesktopPid,[string]$DesktopPath)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$gui=Get-Process -Id $DesktopPid
if ($gui.Path -ne $DesktopPath) {throw 'D18 path'}
$ae=[System.Windows.Automation.AutomationElement]
function Find-D18Control([string]$name) {
  $query=[System.Windows.Automation.PropertyCondition]::new($ae::NameProperty,"D18 $name")
  return $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$query)
}
$limit=[datetime]::UtcNow.AddSeconds(25)
do {
  Start-Sleep -Milliseconds 220
  $gui.Refresh()
  if ($gui.HasExited) {throw 'D18 GUI exit'}
  if ($gui.MainWindowHandle -ne 0) {
    $window=$ae::FromHandle($gui.MainWindowHandle)
    if ($window.Current.ProcessId -ne $DesktopPid) {throw 'changed desktop'}
    $button=Find-D18Control 'submit'
    if ($button) {break}
  }
} while ([datetime]::UtcNow -lt $limit)
if (!$button) {throw 'D18 QA controls not ready'}
$inputValue=(Find-D18Control 'request').GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
$outputValue=(Find-D18Control 'response').GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
$invoke=$button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
$parts=foreach ($i in 0..16) {
  (Find-D18Control ('part'+$i)).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
}
$prev=''
[Console]::WriteLine('ready')
while (($request=[Console]::ReadLine()) -ne $null) {
  if ($gui.HasExited) {throw 'D18 closed'}
  $inputValue.SetValue($request)
  $invoke.Invoke()
  $limit=[datetime]::UtcNow.AddSeconds(45)
  do {
    Start-Sleep -Milliseconds 40
    $answer=$outputValue.Current.Value
    if ($answer -and $answer -ne $prev) {break}
  } while ([datetime]::UtcNow -lt $limit)
  if (!$answer -or $answer -eq $prev) {throw 'D18 response timeout'}
  $prev=$answer
  $length=[int]($answer.Split("-")[1])
  $value=[Text.StringBuilder]::new()
  for ($i=0; $i*8000 -lt $length; $i++) {
    [void]$value.Append($parts[$i].Current.Value)
  }
  if ($value.Length -ne $length) {throw "D18 incomplete UIA result"}
  [Console]::WriteLine($value.ToString())
}
