# 通过 vue-upgrade.ps1 -Mode Config 运行。两次冷启动共用私有根，第一组留下可回看的普通历史。
function Assert-ConfigCold {
  Assert-TestDaemon
  if (@(Get-TestDrivers).Count -or (Get-Item -LiteralPath $wire).Length -ne $configWireStart -or
      (Get-Item -LiteralPath $configMeta).Length -ne $configMetaStart) { throw 'unexpected driver activity' }
}

function Assert-ConfigProbe {
  Assert-Driver
  $frames=@(Get-Content -LiteralPath $wire -Encoding utf8 | Select-Object -Skip $configFramesStart)
  if ($frames.Count -ne 3) { throw 'probe size changed' }
  $methods=foreach ($line in $frames) {
    $fields=$line.Split([char]9,2)
    if ($fields.Count -ne 2 -or $fields[0] -ne [string]$driverProcess.Id) { throw 'unexpected driver process' }
    (ConvertFrom-Json -InputObject $fields[1]).method
  }
  if (($methods -join ',') -cne 'initialize,initialized,model/list') { throw 'unexpected driver discovery' }
}

function Open-ConfigForm([switch]$Unknown) {
  Press-Button '新建会话'
  Press-Button 'Codex'
  $label=if ($Unknown) { '运行配置' } else { 'gpt-5.4' }
  $null=Find-Marker $label
  $options=@(Read-Controls | Where-Object {
    $_.Current.Name.Contains($label) -and $_.Current.IsEnabled -and
    $_.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)
  })
  if ($options.Count -ne 1) { throw 'configuration disclosure unavailable' }
  $options[0].GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  $null=Find-Control 'workspace-write' 'Button'
  $null=Find-Marker 'danger-full-access（高危）' 'Button'
  $defaults=@(Read-Controls | Where-Object {
    $_.Current.Name -eq '跟随驱动' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button'
  })
  if ($defaults.Count -ne $(if ($Unknown) { 1 } else { 2 })) { throw 'incorrect option groups' }
  foreach ($item in $defaults) {
    if ($item.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -ne 'On') {
      throw 'old selection reused'
    }
  }
  if ($Unknown) {
    if (Read-Controls | Where-Object { $_.Current.Name -match '^(模型|推理强度|gpt-5\.4.*|codex-b03-preview)$' }) {
      throw 'synthetic or stale model list'
    }
  } else {
    foreach ($name in 'gpt-5.4','gpt-5.4-mini','codex-b03-preview') { $null=Find-Control $name 'Button' }
  }
}

function New-ConfigSession([string]$Name,[string]$Folder) {
  Set-Field '工作目录' $Folder
  Set-Field '会话标题' $Name
  Press-Button '确认新建会话'
  $null=Find-Control $Name 'Button' 60
  Press-Button $Name
  $null=Find-Control '暂无历史消息'
  Assert-Driver
}

function Set-ConfigChoice([string]$Label,[string]$Before,[string]$After) {
  $size=(Get-Item -LiteralPath $wire).Length
  Press-Button "$Label · $Before"
  Press-Button $After
  $null=Find-Control "$Label · $After" 'Button'
  # 运行配置在 Codex 句柄上修改，本次操作本身没有下行 RPC。
  if ((Get-Item -LiteralPath $wire).Length -ne $size) { throw 'unexpected RPC on selection' }
}

function Send-ConfigTurn([string]$Text) {
  Assert-Driver
  Set-Field '消息正文' $Text
  Assert-Field '消息正文' $Text
  Press-Button '发送'
  $null=Find-Marker ($Text.Trim()) 'Text'
  $null=Find-Marker 'ok-pid='
  Wait-Editable
}

function Test-ConfigChoices {
  $script:step='config-create-probe'
  Open-ConfigForm
  Assert-ConfigProbe
  Press-Button 'gpt-5.4-mini'
  Assert-Selected 'gpt-5.4-mini'
  Press-Button '取消'
  $script:step='config-create-hot'
  Open-ConfigForm
  Assert-ConfigProbe
  Press-Button 'gpt-5.4-mini'
  Assert-Selected 'gpt-5.4-mini'
  New-ConfigSession $second $workspace
  Assert-ConfigProbe
  Write-Host 'PASS config cold and hot form, cancelled choice cleared, no premature native thread'

  $script:step='config-initial'
  Send-ConfigTurn 'ConfigInitial'
  $null=Find-Control '模型 · gpt-5.4-mini' 'Button'
  $script:step='config-effort'
  Set-ConfigChoice '推理强度' '默认' 'medium'
  Send-ConfigTurn '  ConfigEffort  '
  # VCFG-003 要求主动选回默认，再发送普通下一轮。
  Set-ConfigChoice '推理强度' 'medium' '默认'
  Send-ConfigTurn 'ConfigPlain'
  $script:step='config-model-change'
  Set-ConfigChoice '模型' 'gpt-5.4-mini' 'codex-b03-preview'
  Send-ConfigTurn 'ConfigModel'
  Set-ConfigChoice '模型' 'codex-b03-preview' 'gpt-5.4'
  Send-ConfigTurn 'ConfigReset'

  $script:step='config-other-session'
  Set-ConfigChoice '推理强度' '默认' 'low'
  Press-Button '返回列表'
  Open-ConfigForm
  foreach ($name in 'gpt-5.4-mini','gpt-5.4','read-only','workspace-write') {
    Press-Button $name
    Assert-Selected $name
  }
  New-ConfigSession 'VueConfigOther' $configOther
  Send-ConfigTurn 'ConfigOther'
  $null=Find-Control '推理强度 · 默认' 'Button'
  $null=Find-Control '模型 · gpt-5.4' 'Button'
  $script:step='config-permission'
  Set-ConfigChoice '权限模式' 'workspace-write' 'read-only'
  Send-ConfigTurn 'ConfigReadOnly'
  Set-ConfigChoice '权限模式' 'read-only' 'workspace-write'
  Send-ConfigTurn 'ConfigPermissionDefault'
  Assert-Driver
}

function Test-ConfigUnknown {
  $script:step='config-history'
  Press-Button $second
  $null=Find-Marker 'ConfigReset' 'Text'
  $null=Find-Marker 'ok-pid='
  (Find-Control '消息正文' 'Edit').SetFocus()
  Set-Field '消息正文' 'ConfigDraft'
  Assert-Field '消息正文' 'ConfigDraft'
  Set-Field '消息正文' ''
  Press-Button '返回列表'
  Press-Button 'VueConfigOther'
  $null=Find-Marker 'ConfigPermissionDefault' 'Text'
  Press-Button '返回列表'
  Assert-ConfigCold
  Write-Host 'PASS config ordinary history, focus and draft without driver activity'
  $script:step='config-driver-probe'
  Press-Button '设置'
  Press-Button '智能体驱动'
  $null=Find-Control '编辑 codex' 'Button'
  Assert-ConfigProbe
  $script:step='config-unknown'
  Press-Button '刷新驱动'
  $null=Find-Control '刷新驱动' 'Button'
  Press-Button '关闭设置'
  Open-ConfigForm -Unknown
  Press-Button '取消'
  Assert-ConfigProbe
  Write-Host 'PASS config unsupported model discovery, cooldown and empty model options'
}

function Test-VueConfig {
  $script:step='config-ordinary'
  Assert-ConfigCold
  Press-Button '设置'
  Press-Button '外观'
  Assert-Selected '明亮白昼'
  Press-Button '深空黑'
  Assert-Selected '深空黑'
  Press-Button '关闭设置'
  Assert-ConfigCold
  Write-Host 'PASS config cold launch, settings and theme without driver activity'
  if ($phase -eq 'config-choices') { Test-ConfigChoices } else { Test-ConfigUnknown }
}

function Invoke-VueConfigSequence {
  $path=$script:wire
  # 入口的 finally 只应清理已经由本模式独占创建的实收文件。
  $script:wire=$null
  if ($Mode -ne 'Config' -or $RealCodex -or $sourceKind -ne 'mock' -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or
      $childEnv.AURIGA_HOST_TEST_MOCK_CODEX -ne '1' -or $childEnv.CODEX_HOME -ne (Join-Path $dir 'codex') -or
      $path -ne (Join-Path $dir 'mock.jsonl') -or $workspace -ne (Join-Path $dir 'workspace')) {
    throw 'isolated Codex fixture required'
  }
  $configOther=New-RunDirectory 'config-other'
  $configMeta=Join-Path $dir 'config-meta.log'
  [IO.File]::Open($path,[IO.FileMode]::CreateNew).Dispose()
  $script:wire=$path
  [IO.File]::Open($configMeta,[IO.FileMode]::CreateNew).Dispose()
  try {
    $childEnv.Remove('AURIGA_MOCK_CODEX_LOG')
    $childEnv.AURIGA_MOCK_CODEX_STDIN_LOG=$path
    $childEnv.AURIGA_MOCK_CODEX_META_LOG=$configMeta
    foreach ($name in 'config-choices','config-unknown') {
      $childEnv.AURIGA_MOCK_CODEX_MODE=if ($name -eq 'config-choices') { 'b03_caps' } else { 'normal' }
      $configWireStart=(Get-Item -LiteralPath $path).Length
      $configMetaStart=(Get-Item -LiteralPath $configMeta).Length
      $configFramesStart=@(Get-Content -LiteralPath $path -Encoding utf8).Count
      Invoke-Phase $name Candidate
    }
    $result=Invoke-State config @('config','mock')
    Write-Host "TRACE choices=$($result.requestIds[0] -join ',') unknown=$($result.requestIds[1] -join ',')"
    Write-Host "PASS config launches=$($result.launches) probes=$($result.probes) sessions=$($result.sessions) turns=$($result.turns) effort=$($result.effort)"
  } finally {
    Assert-PlainPath $configMeta
    Remove-Item -LiteralPath $configMeta -ErrorAction Stop
  }
}
