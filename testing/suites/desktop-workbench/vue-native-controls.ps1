function Read-Controls {
  $app.Refresh()
  if($app.HasExited){throw 'desktop exited'}
  if($app.MainWindowHandle -eq [IntPtr]::Zero){return}
  $win=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
  $win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
}
function Find-Control([string]$name,[string]$kind='', [int]$seconds=15) {
  $deadline=[DateTime]::UtcNow.AddSeconds($seconds)
  do {
    Start-Sleep -Milliseconds 300
    $items=@(Read-Controls)
    $el=$items | Where-Object {([string]$_.Current.Name).Trim() -eq $name -and (!$kind -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$kind") -and $_.Current.IsEnabled} | Select-Object -First 1
    if($el){return $el}
  }while([DateTime]::UtcNow -lt $deadline)
  throw "control unavailable ($kind)"
}
function Press-Button([string]$name) {
  $null=Find-Control $name 'Button'
  Start-Sleep -Milliseconds 350
  $el=Find-Control $name 'Button'
  if ($el.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsTogglePatternAvailableProperty)) {
    $el.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
  } elseif ($el.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsInvokePatternAvailableProperty)) {
    $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  } elseif ($el.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)) {
    $expansion=$el.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($expansion.Current.ExpandCollapseState -eq 'Expanded') { $expansion.Collapse() } else { $expansion.Expand() }
  } else { throw 'button has no accessible action' }
}
function Set-Field([string]$name,[string]$text) {
  $el=Find-Control $name 'Edit'
  $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($text)
}
