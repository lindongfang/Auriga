# IVW-013。由独立 pwsh 中的 vue-upgrade.ps1 调用，所有界面操作仅针对本轮候选窗口。
function Initialize-VueAcp {
  if ($Mode -ne 'Acp' -or $RealCodex -or $sourceKind -ne 'mock' -or $LocalGateway -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $workspace -ne (Join-Path $dir 'workspace') -or
      $driver -ne (Join-Path $dir 'bin/mock_acp_harness.exe') -or $childEnv.HOME -ne (Join-Path $dir 'profile') -or
      $childEnv.USERPROFILE -ne $childEnv.HOME -or $childEnv.Contains('AURIGA_CODEX_APP_SERVER_CMD')) {
    throw 'dedicated ACP root required'
  }
  Assert-Artifact Driver $driver
  Assert-PlainPath $workspace
  $config=Join-Path $data 'harness-config.json'
  Assert-PlainPath $config
  $entries=(Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).entries
  if ($entries.agy.customProgram -ne $driver -or !$entries.agy.enabled -or
      @($entries.Values | Where-Object enabled).Count -ne 1) { throw 'unexpected test integration' }
  if (!('AurigaChecks.ProcessCount' -as [type])) { . "$PSScriptRoot/../../ci/windows/desktop-observation.ps1" }
  foreach ($name in 'acp-stdin.log','acp-events.jsonl','acp-mode.json','acp-counts.log') {
    if (Test-Path -LiteralPath (Join-Path $dir $name)) { throw 'fresh fixture records required' }
  }
  $script:wire=Join-Path $dir 'acp-stdin.log'
  $childEnv.AURIGA_MOCK_ACP_STDIN_LOG=$script:wire
  $childEnv.AURIGA_MOCK_ACP_PROBE_LOG=Join-Path $dir 'acp-events.jsonl'
  $childEnv.AURIGA_MOCK_COUNTERS_FILE=Join-Path $dir 'acp-counts.log'
  $childEnv.AURIGA_MOCK_COUNT_DISPATCH='1'
  $childEnv.AURIGA_MOCK_ACP_B03_PROFILE='agy'
  $childEnv.AURIGA_MOCK_ACP_CAPS_IN_INIT='1'
  $childEnv.AURIGA_MOCK_ACP_PERSIST_MODE_FILE=Join-Path $dir 'acp-mode.json'
  $childEnv.AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE=$childEnv.AURIGA_MOCK_ACP_PERSIST_MODE_FILE
}

function Assert-AcpObservation([string]$Step,[int]$Starts,[int]$Live,[int]$Prompts) {
  $script:step=$Step
  $snapshot=$acpCounter.Snapshot()
  $log=$childEnv.AURIGA_MOCK_ACP_PROBE_LOG
  $events=@(if (Test-Path -LiteralPath $log) {
    Assert-PlainPath $log
    Get-Content -LiteralPath $log -Encoding utf8 | ForEach-Object { ConvertFrom-Json -InputObject $_ -AsHashtable }
  })
  $spawns=@($events | Where-Object { $_.event -ceq 'spawn' })
  $promptsSeen=@($events | Where-Object { $_.event -eq 'rpc' -and $_.method -eq 'session/prompt' }).Count
  $active=@($snapshot.Drivers | Where-Object { !$_.Exited })
  Write-Host "TRACE ACP step=$Step job=$($snapshot.Total) observed=$($snapshot.Received) launches=$($snapshot.Drivers.Length) live=$($active.Count) accepted=$promptsSeen"
  if ($snapshot.Total -ne $snapshot.Received -or $snapshot.Drivers.Length -ne $Starts -or
      $active.Count -ne $Live -or $spawns.Count -ne $Starts -or $promptsSeen -ne $Prompts) {
    throw 'unexpected ACP process or dispatch count'
  }
  foreach ($seen in $snapshot.Drivers) {
    if ($seen.Program -ne $driver -or @($spawns | Where-Object {
      $_.pid -eq $seen.Pid -and $_.created -eq $seen.Created
    }).Count -ne 1) { throw 'unmatched ACP process' }
  }
  if ($Live -and $active[0].Pid -ne $script:driverProcess.Id) { throw 'wrong session process' }
  if (!$Prompts -and ($events.Count -ne 2*$Starts -or
      @($events | Where-Object { $_.event -eq 'rpc' -and $_.method -ne 'initialize' }).Count)) {
    throw 'unexpected ACP operation before first prompt'
  }
}

function Send-AcpPrompt([string]$Text,[string]$Marker) {
  Set-Field '消息正文' $Text
  Assert-Field '消息正文' $Text
  Press-Button '发送'
  $null=Find-Marker $Marker 'Text' 20
  Wait-Editable
}

function Test-AcpSettings {
  Press-Button '设置'
  Press-Button '外观'
  Press-Button '深海蓝灰'
  Assert-Selected '深海蓝灰'
  Press-Button '明亮白昼'
  Assert-Selected '明亮白昼'
  Press-Button '关闭设置'
}

function Test-AcpFirstSession {
  $script:step='acp-first-editor'
  Press-Button '新建会话'
  Press-Button 'Antigravity'
  Assert-Selected 'Antigravity'
  # 初始化已报告默认模型，RunOptions 的折叠标题显示模型标识。排除同名的静态文本节点。
  $script:step='acp-editor-summary'
  $null=Find-Marker 'gemini-3.1-pro'
  $summaries=@(Read-Controls | Where-Object {
    $_.Current.IsEnabled -and $_.Current.Name.Contains('gemini-3.1-pro') -and
    $_.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)
  })
  if ($summaries.Count -ne 1) { throw 'unexpected ACP configuration disclosure' }
  $summaries[0].GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  $script:step='acp-editor-choices'
  foreach ($name in 'gemini-3.1-pro','gemini-3.1-flash','Edit Mode','Plan Mode') {
    $null=Find-Control $name 'Button'
  }
  $defaults=@(Read-Controls | Where-Object {
    $_.Current.Name -ceq '跟随驱动' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button'
  })
  if ($defaults.Count -ne 2) { throw 'missing default ACP choices' }
  foreach ($item in $defaults) {
    if ($item.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -ne 'On') {
      throw 'unexpected explicit ACP choice'
    }
  }
  Press-Button '取消'
  Assert-AcpObservation 'acp-editor-probe' 2 0 0
  New-CandidateSession
  Press-Button $second
  $null=Find-Control '暂无历史消息'
  Assert-AcpObservation 'acp-create-no-start' 2 0 0

  $script:step='acp-ordinary'
  Send-AcpPrompt '  ACP first "原文"  ' 'safe-chunk-2'
  Send-AcpPrompt ' ACP second \sample ' 'ACP second'
  Assert-AcpObservation 'acp-two-prompts' 3 1 2

  $script:step='acp-single-model'
  Press-Button '模型 · gemini-3.1-pro'
  Press-Button 'gemini-3.1-flash'
  Press-Button '模型 · gemini-3.1-flash'
  Press-Button 'gemini-3.1-pro'
  $null=Find-Control '模型 · gemini-3.1-pro' 'Button'
  $script:step='acp-single-mode'
  Press-Button '权限模式 · Edit Mode'
  Press-Button 'Plan Mode'
  $null=Find-Control '权限模式 · Plan Mode' 'Button'
  Assert-Driver
  Assert-Artifact Driver $driver

  # 只有固定本地 ACP 测试程序产生该选项。先排队，再把数字型选项交回当前审批。
  $script:step='acp-approval'
  Set-Field '消息正文' '[PERM_ASK] ACP approval'
  Press-Button '发送'
  $null=Find-Control 'Allow Numeric 42' 'Button'
  Set-Field '消息正文' ' ACP queued '
  Press-Button '排队'
  Assert-Field '消息正文' ''
  Assert-AcpObservation 'acp-queued-not-dispatched' 3 1 3
  Assert-Driver
  $choices=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name -ceq 'Allow Numeric 42' -and
    $_.Current.IsEnabled
  })
  if ($choices.Count -ne 1) { throw 'ambiguous fixture approval' }
  $choices[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Marker 'perm-selected:num:42'
  $null=Find-Marker '已裁决 · Allow Numeric 42'
  $null=Find-Marker 'ACP queued' 'Text'
  Wait-Editable
  Assert-AcpObservation 'acp-queue-delivered' 3 1 4

  $script:step='acp-soft-cancel'
  Set-Field '消息正文' '[SLOW_CANCEL] ACP stop'
  Press-Button '发送'
  $null=Find-Marker 'started-work' 'Text'
  Press-Button '停止'
  Wait-Editable
  Assert-AcpObservation 'acp-stopped' 3 1 5
}

function Test-VueAcp {
  if ($version -ne 'Candidate' -or $Mode -ne 'Acp' -or $second -cne 'VueCheck') { throw 'unexpected ACP target' }
  switch ($phase) {
    'acp-catalog' {
      Assert-AcpObservation 'acp-cold' 0 0 0
      Test-AcpSettings
      Assert-AcpObservation 'acp-settings' 0 0 0
      Press-Button '设置'
      Press-Button '智能体驱动'
      $null=Find-Control '编辑 agy' 'Button'
      Assert-AcpObservation 'acp-settings-probe' 1 0 0
      Press-Button '刷新驱动'
      $null=Find-Control '编辑 agy' 'Button'
      Press-Button '关闭设置'
      Assert-AcpObservation 'acp-settings-cached' 1 0 0
    }
    'acp-create' {
      Assert-AcpObservation 'acp-create-cold' 1 0 0
      Test-AcpFirstSession
    }
    'acp-resume' {
      Assert-AcpObservation 'acp-restart-cold' 3 0 5
      Test-AcpSettings
      Press-Button $second
      $null=Find-Marker '已裁决 · Allow Numeric 42'
      $null=Find-Marker 'started-work' 'Text'
      Assert-AcpObservation 'acp-history-without-wakeup' 3 0 5
      if ((Get-FileHash -LiteralPath $script:wire).Hash -cne $priorWire) { throw 'unexpected ACP traffic' }
      $script:step='acp-resume-prompt'
      Send-AcpPrompt '  ACP resumed  ' 'ACP resumed'
      $null=Find-Control '权限模式 · Plan Mode' 'Button'
      Assert-AcpObservation 'acp-resumed' 4 1 6

      # 同一会话恢复后，新驱动再次使用数字请求号 9001。特意改选另一项，检查旧卡和旧审计未被覆盖。
      $script:step='acp-resumed-approval'
      Set-Field '消息正文' '[PERM_ASK] ACP after restart'
      Assert-Field '消息正文' '[PERM_ASK] ACP after restart'
      Press-Button '发送'
      $null=Find-Control 'Allow Once' 'Button'
      Assert-AcpObservation 'acp-repeated-request-number' 4 1 7
      Assert-Driver
      Press-Button 'Allow Once'
      $null=Find-Marker 'perm-selected:str:allow_once'
      $null=Find-Marker '已裁决 · Allow Once'
      Wait-Editable
      Assert-AcpObservation 'acp-resumed-approved' 4 1 7
    }
    default { throw 'unknown ACP phase' }
  }
}

function Invoke-VueAcpSequence {
  $script:step='acp-job-observer'
  $acpCounter=[AurigaChecks.ProcessCount]::new($true)
  try {
    # 通用作业观察器为双轨预留两个映像，当前只登记本轮这一件。
    $acpCounter.RegisterDrivers($driver,$driver)
    Invoke-Phase acp-catalog Candidate
    Assert-AcpObservation 'acp-catalog-exit' 1 0 0
    Invoke-Phase acp-create Candidate
    Assert-AcpObservation 'acp-create-exit' 3 0 5
    Assert-PlainPath $script:wire
    $priorWire=(Get-FileHash -LiteralPath $script:wire).Hash
    Invoke-Phase acp-resume Candidate
    Assert-AcpObservation 'acp-final-exit' 4 0 7
    $result=Invoke-State acp @('acp')
    Write-Host "PASS ACP probes=$($result.probes) prompts=$($result.prompts) settings=$($result.settings) approvals=$($result.approvals) cancellations=$($result.cancellations) resumes=$($result.resumes)"
  } finally {
    $acpCounter.Dispose()
    # 原始输入由入口统一清理。这个伴随文件同样含本轮合成正文和路径，仅供本次脱敏核对。
    $log=Join-Path $dir 'acp-events.jsonl'
    if (Test-Path -LiteralPath $log -PathType Leaf) {
      Assert-PlainPath $log
      Remove-Item -LiteralPath $log -ErrorAction Stop
    }
  }
}
