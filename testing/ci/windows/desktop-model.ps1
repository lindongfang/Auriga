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

# Vue 的按钮无障碍名含当前显示值。只接受这个触发器，若还公开了值或子文本，两者必须一致。
function Test-AurigaModelTrigger($Control,[string]$Label,[bool]$Restored) {
    $item = $Control.Current
    if ($item.ClassName -cne 'selector' -or $item.IsOffscreen -or
        $item.ControlType -ne [Windows.Automation.ControlType]::Button -or
        !$item.Name.StartsWith('模型 · ',[StringComparison]::Ordinal)) { return $false }
    $selected = $item.Name.Substring('模型 · '.Length)
    if (!(Test-AurigaModelValue $Label $Restored @($selected))) { return $false }
    $values = @(Get-AurigaModelValues $Control)
    $values.Count -eq 0 -or (Test-AurigaModelValue $Label $Restored $values)
}

function Confirm-AurigaModel($Trial,[string]$Title,[string]$Label,[string]$Phase,[switch]$Restored) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $byClass = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'selector')
    $scope = [Windows.Automation.TreeScope]::Descendants
    do {
        Assert-AurigaWindow $Trial $clock
        try {
            Assert-AurigaAction $Trial $clock $Title
            $controls = @($Trial.UI.FindAll($scope,$byClass) | Where-Object {
                $_.Current.Name.StartsWith('模型 · ',[StringComparison]::Ordinal) -and !$_.Current.IsOffscreen -and
                $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button
            })
            if ($controls.Count -eq 1 -and (Test-AurigaModelTrigger $controls[0] $Label $Restored)) {
                Assert-AurigaDriverConfig $Trial.Run
                Assert-AurigaAction $Trial $clock $Title
                Write-AurigaCheckpoint @{event='model'; phase=$Phase; label=$Label; selectedMatches=$true; unchangedConfig=$true}
                return
            }
        } catch [Windows.Automation.ElementNotAvailableException] { }
        if ($Trial.App.WaitForExit(50)) { throw 'Window no longer available' }
    } while ($clock.ElapsedMilliseconds -lt 7000)
    throw "Missing, ambiguous or incorrect model selection ($Phase/$Label)"
}
