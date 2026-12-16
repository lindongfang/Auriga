#Requires -Version 7.4
# 值只取已核对窗口下的当前会话及模型触发器。标题、日志、下拉候选均不作选中值。
function Test-AurigaModelValue([string]$Label,[bool]$Restored,[string[]]$Values) {
    $expected = if ($Restored) { 'npkg-restored' } else {
        switch -CaseSensitive ($Label) {
            'codex-a' { 'npkg-first' }
            'codex-b' { 'npkg-second' }
            'acp-hold' { 'npkg-default' }
            'acp-approval' { 'npkg-default' }
            default { throw 'Invalid synthetic model scope' }
        }
    }
    $null -ne $Values -and $Values.Count -eq 1 -and $Values[0] -ceq $expected
}

function Get-AurigaModelValues($Control) {
    $value = $null
    if ($Control.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$value)) {
        $selected = $value.Current.Value
        if ($selected) { return $selected }
    }
    # WebView2 对按钮型触发器也可能只暴露其内部静态文本。
    $text = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,
        [Windows.Automation.ControlType]::Text)
    foreach ($entry in $Control.FindAll([Windows.Automation.TreeScope]::Descendants,$text)) {
        if (!$entry.Current.IsOffscreen) { $entry.Current.Name }
    }
}

function Confirm-AurigaModel($Trial,[string]$Title,[string]$Label,[string]$Phase,[switch]$Restored) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $byClass = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'awc-select-trigger')
    $byTitle = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Title)
    $scope = [Windows.Automation.TreeScope]::Descendants
    do {
        if ($Trial.App.HasExited -or $Trial.UI.Current.ProcessId -ne $Trial.App.Id) { throw 'Window no longer available' }
        try {
            $heading = @($Trial.UI.FindAll($scope,$byTitle) | Where-Object {
                $_.Current.ClassName -ceq 'conv-title' -and !$_.Current.IsOffscreen
            })
            $controls = @($Trial.UI.FindAll($scope,$byClass) | Where-Object {
                $_.Current.Name.Contains('切换当前驱动模型') -and !$_.Current.IsOffscreen -and
                $_.Current.ControlType -in [Windows.Automation.ControlType]::Button,[Windows.Automation.ControlType]::ComboBox
            })
            if ($heading.Count -eq 1 -and $controls.Count -eq 1) {
                $selection = @(Get-AurigaModelValues $controls[0])
                if (Test-AurigaModelValue $Label $Restored $selection) {
                    Assert-AurigaDriverConfig $Trial.Run
                    Write-AurigaCheckpoint @{event='model'; phase=$Phase; label=$Label; selectedMatches=$true; unchangedConfig=$true}
                    return
                }
            }
        } catch [Windows.Automation.ElementNotAvailableException] { }
        $null = $Trial.App.WaitForExit(50)
    } while ($clock.ElapsedMilliseconds -lt 7000)
    throw "Missing, ambiguous or incorrect model selection ($Phase/$Label)"
}
