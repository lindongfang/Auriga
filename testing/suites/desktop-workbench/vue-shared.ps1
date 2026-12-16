# IVW-016。两扇普通窗口，各自独立的 WebView 配置目录，共用同一测试宿主。
function Invoke-SharedChoice([string]$Left,[string]$Right) {
  $gate=[Threading.Barrier]::new(2)
  try {
    $targets=@(
      @{ Id=$first.Id; Handle=$first.MainWindowHandle; Name=$Left },
      @{ Id=$peer.Id; Handle=$peer.MainWindowHandle; Name=$Right }
    )
    $records=@($targets | ForEach-Object -ThrottleLimit 2 -TimeoutSeconds 30 -Parallel {
      $ErrorActionPreference='Stop'
      $barrier=$using:gate
      $control=[System.Windows.Automation.AutomationElement]
      $window=$control::FromHandle($_.Handle)
      if ($window.Current.ProcessId -ne $_.Id) { throw 'window changed' }
      $name=[System.Windows.Automation.PropertyCondition]::new($control::NameProperty,$_.Name)
      $buttons=@($window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$name) |
        Where-Object { $_.Current.IsEnabled -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' })
      if ($buttons.Count -ne 1) { throw 'ambiguous action' }
      $pattern=$buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
      if (!$barrier.SignalAndWait(12000)) { throw 'action barrier timeout' }
      $begin=[Diagnostics.Stopwatch]::GetTimestamp()
      $pattern.Invoke()
      [pscustomobject]@{Begin=$begin; End=[Diagnostics.Stopwatch]::GetTimestamp()}
    })
    if ($records.Count -ne 2) { throw 'missing action' }
    $skew=[Math]::Abs($records[0].Begin-$records[1].Begin)*1000.0/[Diagnostics.Stopwatch]::Frequency
    $overlap=$records[0].Begin -lt $records[1].End -and $records[1].Begin -lt $records[0].End
    Write-Host "TRACE windows=2 ready=2 launchSkewMs=$([math]::Round($skew,3)) invokeOverlap=$overlap"
    if (!$overlap) { throw 'actions did not overlap' }
  } finally { $gate.Dispose() }
}

function Get-SharedField {
  $edit=Find-Control '消息正文' 'Edit'
  return $edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}

function Read-SharedDecision {
  $deadline=[DateTime]::UtcNow.AddSeconds(20)
  do {
    $shown=@(Read-Controls | Where-Object { $_.Current.Name -in '已裁决 · 允许本次','已裁决 · 拒绝并中断回合' })
    if ($shown.Count -eq 1) {
      if ($shown[0].Current.Name -eq '已裁决 · 允许本次') { return 'allow_once' }
      return 'reject_always'
    }
    Start-Sleep -Milliseconds 180
  } while ([DateTime]::UtcNow -lt $deadline)
  throw 'missing or ambiguous decision'
}

function Test-SharedDecision {
  $script:step='shared-approval'
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Control '允许本次' 'Button'
    $null=Find-Control '拒绝并中断回合' 'Button'
  }
  Invoke-SharedChoice '允许本次' '拒绝并中断回合'
  $script:step='shared-decision'
  $script:app=$first
  $script:choice=Read-SharedDecision
  $null=Find-Marker 'resumed-after-approval'
  $script:app=$peer
  if ((Read-SharedDecision) -ne $script:choice) { throw 'decision differs' }
  $null=Find-Marker 'resumed-after-approval'
  Write-Host 'PASS both windows agree on the same decision'
}

function Test-SharedQueue {
  $script:step='shared-last-slot'
  $script:app=$first
  Set-Field '消息正文' 'QueuedThirdA'
  $null=Find-Control '排队' 'Button'
  $script:app=$peer
  Set-Field '消息正文' 'QueuedThirdB'
  $null=Find-Control '排队' 'Button'
  Invoke-SharedChoice '排队' '排队'
  $script:step='shared-confirm'
  $until=[DateTime]::UtcNow.AddSeconds(15)
  do {
    $script:app=$first
    $a=Get-SharedField
    $script:app=$peer
    $b=Get-SharedField
  } while ($a -and $b -and [DateTime]::UtcNow -lt $until)
  if ($a -ceq '' -and $b -ceq 'QueuedThirdB') { $script:choice='A';$winner=$first;$other=$peer }
  elseif ($b -ceq '' -and $a -ceq 'QueuedThirdA') { $script:choice='B';$winner=$peer;$other=$first }
  else { throw 'ambiguous draft after concurrent inputs' }
  $script:app=$other
  # 这组有效的同时提交争用最后一格，队满返回 InvalidRequest。检查实际错误，不能以本地满队提示替代。
  $null=Find-Control '提交提示词失败'
  $queued=@(Read-Controls | Where-Object { $_.Current.Name -eq '排队' })
  if ($queued.Count -ne 1 -or $queued[0].Current.IsEnabled) { throw 'losing window must keep its blocked queue action' }
  $null=Find-Control '允许本次' 'Button'
  Assert-Driver
  $script:step='shared-cancel'
  $script:app=$winner
  Press-Button '停止'
  foreach ($window in $winner,$other) {
    $script:app=$window
    $null=Find-Marker '已取消（未派发）'
    $records=@(Read-Controls | Where-Object { $_.Current.Name -eq '重新编辑未发送消息' })
    $enabled=@($records | Where-Object { $_.Current.IsEnabled }).Count
    if ($records.Count -ne 3 -or $enabled -ne $(if ($window.Id -eq $winner.Id) { 3 } else { 0 })) {
      throw 'expected three cancelled messages, enabled only in the empty composer'
    }
  }
  Assert-ComposeField '消息正文' $(if ($script:choice -eq 'A') { 'QueuedThirdB' } else { 'QueuedThirdA' })
  Write-Host 'PASS shared queue accepted one last input, refused the other and kept its draft'
}

# 只在受控对端提供的合成问题上选择，不调用外部服务。
function Select-SharedAnswer([string]$Label) {
  $item=Find-Marker $Label 'Button'
  Press-Button $item.Current.Name
}

function Test-SharedQuestions {
  $script:step='shared-questions'
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Marker '已确认 0/2'
    Select-SharedAnswer 'Production'
    Press-Button '下一题'
    Select-SharedAnswer $(if ($window.Id -eq $first.Id) { '第一选项' } else { '第二选项' })
    $null=Find-Marker '已确认 2/2'
    $null=Find-Control '提交回答' 'Button'
  }
  $script:step='shared-submit'
  Invoke-SharedChoice '提交回答' '提交回答'
  $script:choice=''
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Marker 'codex-elicit-answered'
    $null=Find-Control '已回答'
    Press-Button '全部对照'
    $null=Find-Control 'Production'
    $options=@(Read-Controls | Where-Object { $_.Current.Name -in '第一选项','第二选项' })
    if ($options.Count -ne 1) { throw 'ambiguous selection' }
    $actual=if ($options[0].Current.Name -eq '第一选项') { 'A' } else { 'B' }
    if ($script:choice -and $script:choice -ne $actual) { throw 'answer mismatch' }
    $script:choice=$actual
    $null=Find-Control '取消本轮' 'Button'
  }
  $script:step='shared-cancel-after-answer'
  Press-Button '取消本轮'
  $null=Find-Control '已取消'
  $script:app=$first
  $null=Find-Control '已取消'
  Write-Host 'PASS multi-question decisions converged, subsequent approval cancelled'
}

function Assert-SharedReadOnly {
  # 同时核对子详情的待审批内容和主画布的唯一动作，防止子页尚未加载时空断言通过。
  $null=Find-Control '待审批 · 当前只读'
  $view=Find-Control '子代理对话'
  $rows=@($view.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition))
  $pending=@($rows | Where-Object { $_.Current.Name -eq '待审批 · 当前只读' })
  $actions=@($rows | Where-Object { $_.Current.Name -in '允许本次','拒绝并中断回合','取消本轮','跳过','提交回答' })
  if ($pending.Count -ne 1 -or $actions.Count) { throw 'child must have one read-only decision' }
  $null=Find-Control '允许本次' 'Button'
  if (@(Read-Controls | Where-Object { $_.Current.Name -eq '允许本次' }).Count -ne 1) { throw 'duplicated action' }
  Write-Host 'TRACE childPending=1 childActions=0 mainAllow=1'
}

function Open-SharedChildHistory {
  # 旧窗口已收到实时子事件。另一窗口只读主首屏与索引，按原规则显式展开固定样本的第一项。
  $script:step='shared-child-history'
  $null=Find-Control '查看子代理' 'Button'
  $delegations=@(Read-Controls | Where-Object { $_.Current.Name -eq '查看子代理' -and $_.Current.IsEnabled })
  if ($delegations.Count -ne 2) { throw 'missing test delegations' }
  $delegations[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Assert-SharedReadOnly
  Press-Button '关闭协作区'
  $script:step='shared-child-on-main'
}

function Test-SharedChild {
  $script:step='shared-child-source'
  $script:app=$first
  Press-Button '查看来源子代理'
  Assert-SharedReadOnly
  Press-Button '关闭协作区'
  $script:step='shared-child-approval'
  Invoke-SharedChoice '允许本次' '拒绝并中断回合'
  $script:choice=''
  foreach ($window in $first,$peer) {
    $script:app=$window
    $actual=Read-SharedDecision
    if ($script:choice -and $script:choice -ne $actual) { throw 'child decision mismatch' }
    $script:choice=$actual
    $null=Find-Control 'Continue?'
    $null=Find-Control '跳过' 'Button'
  }
  $script:step='shared-skip-child'
  Press-Button '跳过'
  $null=Find-Control '已跳过'
  $script:app=$first
  $null=Find-Control '已跳过'
  Write-Host 'PASS child source view, approval and skipped question converged'
}

function Test-SharedWindows {
  $cases=@{SharedApproval='approval_suspend';SharedQueue='approval_suspend';SharedChild='subagent_diagnostics';SharedQuestions='elicit_happy'}
  if ($RealCodex -or !$cases.ContainsKey($Mode) -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne $cases[$Mode]) {
    throw 'requires controlled approval'
  }
  $script:step='shared-hold'
  Set-Field '消息正文' 'HoldApproval'
  Press-Button '发送'
  $ready=if ($Mode -eq 'SharedQuestions') { '下一题' } else { '允许本次' }
  $null=Find-Control $ready 'Button'
  Assert-Driver
  if ($Mode -eq 'SharedQueue') {
    $script:step='shared-first-two'
    foreach ($body in (Get-ComposeMessage 'Queued'),'QueuedSecond') {
      Set-Field '消息正文' $body
      Press-Button '排队'
      $null=Find-Control '停止' 'Button'
      Assert-ComposeField '消息正文' ''
    }
  }
  $first=$app
  $profile=$childEnv.WEBVIEW2_USER_DATA_FOLDER
  $peer=$null
  try {
    $script:app=$null
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=Join-Path $data 'peer-webview-profile'
    Start-FixtureWindow
    $peer=$app
    if ($first.HasExited -or $peer.Id -eq $first.Id) { throw 'missing peer process' }
    Assert-Driver
    $script:step='shared-open'
    Press-Button $second
    if ($Mode -eq 'SharedChild') { Open-SharedChildHistory }
    $null=Find-Control $ready 'Button'
    switch ($Mode) {
      'SharedQueue' { Test-SharedQueue }
      'SharedChild' { Test-SharedChild }
      'SharedQuestions' { Test-SharedQuestions }
      'SharedApproval' { Test-SharedDecision }
    }
    Assert-Driver
  } finally {
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=$profile
    if (!$peer -and $app -and $app.Id -ne $first.Id) { $peer=$app }
    $script:app=$first
    if ($peer) {
      try {
        if (!$peer.HasExited) {
          $script:app=$peer
          $null=$peer.CloseMainWindow()
          if (!$peer.WaitForExit(2000)) {
            if (@(Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭窗口' }).Count) { Press-Button '确认关闭' }
            if (!$peer.WaitForExit(13000)) { throw 'peer close failed' }
          }
        }
        if ($peer.ExitCode -ne 0) { throw 'abnormal peer exit' }
      } finally {
        $script:app=$first
        if (!$peer.HasExited) { $peer.Kill(); $null=$peer.WaitForExit(5000) }
        $peer.Dispose()
      }
    }
  }
  Assert-Driver
}
