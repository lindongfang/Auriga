# IMB-014 / IVW-003。仅由 vue-upgrade.ps1 -Mode Receipts 调用。两份专用 WebView 共用合成节点。
function Select-ReceiptWindow([Diagnostics.Process]$Target) {
  $Target.Refresh()
  if ($Target.HasExited -or $Target.MainWindowHandle -eq [IntPtr]::Zero -or
      $Target.Path -ne (Join-Path $bin 'auri-desktop.exe')) { throw 'window not owned' }
  $item=[System.Windows.Automation.AutomationElement]::FromHandle($Target.MainWindowHandle)
  if ($item.Current.ProcessId -ne $Target.Id) { throw 'wrong process' }
  $script:app=$Target
}

function New-ReceiptSession([string]$Label,[string]$Folder,[string]$Initial) {
  $script:step='receipt-create'
  Open-ConfigForm
  Press-Button $Initial
  Assert-Selected $Initial
  New-ConfigSession $Label $Folder
  $script:step='receipt-turn'
  Send-ConfigTurn 'IM14Turn'
  $script:step='receipt-model'
  Press-Button "模型 · $Initial"
  Press-Button 'codex-b03-preview'
  $null=Find-Control '模型 · codex-b03-preview' 'Button'
  Press-Button '返回列表'
  $null=Find-Control $Label 'Button'
  Assert-Driver
}

function Submit-ReceiptRename([string]$From,[string]$To) {
  # 只允许点同一行紧邻的菜单。即使相邻会话重排，也必须在确认前核对原标题。
  $row=Find-Control $From 'Button'
  $menu=[System.Windows.Automation.TreeWalker]::ControlViewWalker.GetNextSibling($row)
  if (!$menu -or $menu.Current.Name -cne '会话行快捷菜单' -or !$menu.Current.IsEnabled -or
      $menu.Current.ControlType.ProgrammaticName -ne 'ControlType.Button') { throw 'target menu ambiguous' }
  if ($menu.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)) {
    $pattern=$menu.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($pattern.Current.ExpandCollapseState -ne 'Collapsed') { throw 'menu already open' }
    $pattern.Expand()
  } elseif ($menu.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsInvokePatternAvailableProperty)) {
    $menu.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  } else { throw 'menu has no accessible action' }
  Press-Button '重命名'
  Assert-Field '会话标题' $From
  Set-Field '会话标题' $To
  Assert-Field '会话标题' $To
  Press-Button '确认重命名'
}

function Assert-ReceiptTitle([string]$Label) {
  $null=Find-Control '会话已重命名'
  $null=Find-Control $Label 'Button'
  $rows=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name -cin 'IM14A','IM14B',$Label
  })
  if ($rows.Count -ne 1 -or $rows[0].Current.Name -cne $Label) { throw 'old title still visible' }
}

function Read-ReceiptProof([string]$Lane) {
  $script:step="receipt-proof-$Lane"
  Press-Button 'IM14 capture'
  $name=(Find-Marker 'IM14 proof ' 'Button').Current.Name
  if ($name -cnotmatch '^IM14 proof (left|right) ([01]) (-|IM14C[12]) ([1-9][0-9]{0,2}) ([0-9a-f]{64})$') {
    throw 'missing proof'
  }
  $count=[int]$Matches[4]
  $nodeHash=$Matches[5]
  $title=if ($Lane -eq 'left') { $finalTitle } else { '-' }
  if ($Matches[1] -cne $Lane -or [int]$Matches[2] -ne [int]$cold -or $Matches[3] -cne $title -or
      ($evidence.node -and $evidence.node -cne $nodeHash)) { throw 'different node, lane or phase' }
  $evidence.node=$nodeHash
  $items=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name.StartsWith('IM14 id ')
  })
  if ($items.Count -ne $count) { throw 'missing commands' }
  $writes=0
  foreach ($item in $items) {
    if ($item.Current.Name -cnotmatch '^IM14 id ([a-z_]+) ([0-9a-f]{64}) ([0-9a-f]{64}) (-|[0-9a-f]{64})$') { throw 'bad digest' }
    $action=$Matches[1]
    $request=$Matches[2]
    $seed=$Matches[3]
    $target=$Matches[4]
    if (!$evidence.all.Add($request) -or !$evidence.seeds.Add($seed)) { throw 'repeated random request' }
    if ($target -ne '-') {
      $writes++
      $evidence.commits.Add($request,"$action $target")
    }
  }
  $expected=if ($Lane -eq 'left') { 4 } elseif ($cold) { 6 } else { 5 }
  if ($writes -ne $expected) { throw 'mutation count changed' }
  Write-Host "TRACE receipt lane=$Lane commands=$count mutations=$writes"
}

function Test-ReceiptWindows {
  $cold=$phase -eq 'receipt-first'
  $finalTitle=if ($cold) { 'IM14C1' } else { 'IM14C2' }
  $profile=$childEnv.WEBVIEW2_USER_DATA_FOLDER
  $first=$app
  $peer=$null
  try {
    $script:step='receipt-observer'
    Select-ReceiptWindow $first
    $null=Find-Control 'IM14 capture' 'Button'
    if (!$cold) {
      foreach ($label in 'IM14C1','IM14D') { $null=Find-Control $label 'Button' }
      if (@(Get-TestDrivers).Count) { throw 'unexpected driver before new operation' }
    }
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=Join-Path $data 'peer-webview-profile'
    $script:app=$null
    Start-FixtureWindow
    $peer=$app
    if ($peer.Id -eq $first.Id -or $first.MainWindowHandle -eq $peer.MainWindowHandle) { throw 'same desktop' }
    Select-ReceiptWindow $peer
    $null=Find-Control 'IM14 capture' 'Button'
    if (!$cold) {
      foreach ($label in 'IM14C1','IM14D') { $null=Find-Control $label 'Button' }
      if (@(Get-TestDrivers).Count) { throw 'unexpected peer driver' }
    }
    Select-ReceiptWindow $first
    New-ReceiptSession 'IM14A' $workspace 'gpt-5.4-mini'
    Select-ReceiptWindow $peer
    $null=Find-Control 'IM14A' 'Button'
    New-ReceiptSession 'IM14P' $partner $(if ($cold) { 'gpt-5.4-mini' } else { 'gpt-5.4' })
    $script:step='receipt-delay'
    Select-ReceiptWindow $first
    $null=Find-Control 'IM14P' 'Button'
    Submit-ReceiptRename 'IM14A' 'IM14B'
    $null=Find-Control 'IM14 held'
    Select-ReceiptWindow $peer
    $script:step='receipt-newer'
    Submit-ReceiptRename 'IM14B' $finalTitle
    Assert-ReceiptTitle $finalTitle
    Select-ReceiptWindow $first
    $script:step='receipt-original'
    Assert-ReceiptTitle $finalTitle
    Select-ReceiptWindow $peer
    if ($cold) {
      $script:step='receipt-unavailable'
      Submit-ReceiptRename 'IM14P' 'IM14U'
      $null=Find-Control '操作结果未知，请先刷新原节点列表核对。'
      $null=Find-Control 'IM14U' 'Button'
      if (Read-Controls | Where-Object { $_.Current.Name -in '宿主拒绝了操作，请核对原节点。','会话已重命名' }) {
        throw 'unknown treated as success or rejection'
      }
      $script:step='receipt-disconnect'
      Submit-ReceiptRename 'IM14U' 'IM14D'
      $null=Find-Control 'IM14 dropped'
      Select-ReceiptWindow $first
      $null=Find-Control 'IM14D' 'Button'
      Assert-Driver
      Assert-Artifact CandidateNode "$bin/auri.exe"
      Invoke-FixtureProcess "$bin/auri.exe" (@('stop')+$cliArgs)
      if (!$script:daemon.WaitForExit(15000) -or !$script:driverProcess.WaitForExit(15000) -or
          @(Get-TestDaemon).Count) { throw 'test node did not stop' }
      $null=Find-Control '重新连接宿主' 'Button' 30
      Select-ReceiptWindow $peer
      $null=Find-Control '重新连接宿主' 'Button' 30
      $null=Find-Control '连接已变更，操作结果未知，请核对会话列表。'
    } else {
      $script:step='receipt-restart'
      Submit-ReceiptRename 'IM14P' 'IM14F'
      $null=Find-Control 'IM14F' 'Button'
      $null=Find-Control '会话已重命名'
      Assert-Driver
    }
    Read-ReceiptProof right
    Select-ReceiptWindow $first
    if (!$cold) {
      foreach ($label in 'IM14C1','IM14D','IM14C2','IM14F') { $null=Find-Control $label 'Button' }
    }
    Read-ReceiptProof left
  } finally {
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=$profile
    if (!$peer -and $app -and $app.Id -ne $first.Id) { $peer=$app }
    $script:app=$first
    if ($peer) {
      try {
        if (!$peer.HasExited) {
          Select-ReceiptWindow $peer
          if (!$peer.CloseMainWindow()) { throw 'peer close rejected' }
          if (!$peer.WaitForExit(2000)) {
            if (Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭窗口' }) { Press-Button '确认关闭' }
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
}

function Invoke-ReceiptSequence {
  if ($Mode -ne 'Receipts' -or $RealCodex -or !$ExpectedHashes -or $sourceKind -ne 'mock' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $data -ne (Join-Path $dir 'data') -or $childEnv.WEBVIEW2_USER_DATA_FOLDER -ne (Join-Path $data 'webview-profile') -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'b03_caps' -or $childEnv.AURIGA_HOST_TEST_MOCK_CODEX -ne '1' -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or
      $childEnv.AURIGA_MOCK_CODEX_THREAD_SEQ_FILE -ne (Join-Path $dir 'sequence') -or
      $childEnv.ContainsKey('AURIGA_MOCK_CODEX_LOG') -or $childEnv.ContainsKey('AURIGA_MOCK_CODEX_STDIN_LOG') -or
      @(Get-ChildItem -LiteralPath $data,$logs -Force).Count) { throw 'requires isolated fixture' }
  $partner=New-RunDirectory 'partner'
  $evidence=@{node=''; commits=@{}; all=[Collections.Generic.HashSet[string]]::new()
    seeds=[Collections.Generic.HashSet[string]]::new()}
  foreach ($name in 'receipt-first','receipt-restart') {
    Invoke-Phase $name Candidate
    # 宿主会回收托管驱动进程树。桌面与宿主须正常退出，另以实持句柄和路径检查驱动已回收。
    if (!$app.HasExited -or $app.ExitCode -ne 0 -or !$script:daemon.HasExited -or $script:daemon.ExitCode -ne 0 -or
        !$script:driverProcess.HasExited -or @(Get-TestDrivers).Count) { throw 'unclean fixture exit' }
    $state=Invoke-State receipts @($name)
    if ($state.node -cne $evidence.node -or $state.records.Count -ne $evidence.commits.Count) {
      throw 'offline confirmation count'
    }
    $checked=[Collections.Generic.HashSet[string]]::new()
    foreach ($record in $state.records) {
      if (!$checked.Add($record.request) -or $evidence.commits[$record.request] -cne $record.target) {
        throw 'request, operation or session mismatch'
      }
    }
    Write-Host "PASS $name windows=2 commands=$($evidence.all.Count) persistent=$($checked.Count) sessions=$($state.sessions) turns=$($state.turns)"
  }
}
