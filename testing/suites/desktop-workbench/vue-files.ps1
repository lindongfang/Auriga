# IVW-023 本机文件组。仅由校验制品并建立新根的 vue-upgrade.ps1 -Mode Files 调用。
function Initialize-FileRepository {
  $script:step='files-fixture'
  if ($Mode -ne 'Files' -or $RealCodex -or $LocalGateway -or !$ExpectedHashes -or $sourceKind -ne 'mock' -or
      $runName -cnotmatch '^vi-[a-f0-9]{16}$' -or $dir -ne (Join-Path $RunParent $runName) -or
      $workspace -ne (Join-Path $dir 'workspace') -or $data -ne (Join-Path $dir 'data') -or
      $childEnv.HOME -ne (Join-Path $dir 'profile') -or $childEnv.USERPROFILE -ne $childEnv.HOME -or
      $childEnv.WEBVIEW2_USER_DATA_FOLDER -ne (Join-Path $data 'webview-profile') -or
      $driver -ne (Join-Path $dir 'bin/mock_codex_app_server.exe') -or
      $childEnv.CODEX_HOME -ne (Join-Path $dir 'codex') -or $childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or
      $childEnv.AURIGA_MOCK_CODEX_MODE -cne 'normal' -or $childEnv.AURIGA_MOCK_CODEX_LOG -ne $script:wire) {
    throw 'isolated file fixture required'
  }
  foreach ($path in $dir,$workspace,$data,$childEnv.HOME,$childEnv.CODEX_HOME) { Assert-PlainPath $path }
  if (@(Get-ChildItem -LiteralPath $workspace -Force).Count) { throw 'fresh workspace required' }
  Assert-Artifact Driver $driver
  $childEnv.AURIGA_MOCK_EMIT_BIG_DIFF_ON_TURN='1'
  $childEnv.GIT_TEMPLATE_DIR=New-RunDirectory 'empty-template'
  Invoke-FixtureGit init --quiet -b main
  Invoke-FixtureGit config --local core.autocrlf false
  $folder=New-RunDirectory 'workspace/src'
  Assert-PlainPath $folder
  $script:fileRelative='src/generated_big.rs'
  $script:fileWitness=Join-Path $workspace $script:fileRelative
  $utf8=[Text.UTF8Encoding]::new($false)
  # 第一份提交对应受控补丁的新增行。第二份为 HEAD，磁盘上另留未提交的实时行。
  foreach ($side in 'history','baseline','live') {
    if ($side -eq 'history') { $text='y' * 20000 }
    else {
      Assert-PlainPath $script:fileWitness
      $head="file-check`n$side-2<img src=x>`nthree`nfour`n$side-5`n"
      $rows=(('z' * 255)+"`n") * 1023
      $text=($head+$rows).PadRight(256KB-1,'q')+"界-$side-tail`n"
      if ($utf8.GetByteCount($text) -le 256KB -or $utf8.GetByteCount($text) -gt 512KB -or
          $utf8.GetByteCount($text.Substring(0,$text.IndexOf('界'))) -ne 256KB-1) { throw 'fixture size' }
    }
    [IO.File]::WriteAllText($script:fileWitness,$text,$utf8)
    if ($side -eq 'live') { break }
    Invoke-FixtureGit add $script:fileRelative
    Invoke-FixtureGit -c user.name=Fixture -c user.email=fixture@example.invalid commit --quiet --no-gpg-sign -m $side
    if ((Invoke-FixtureGit rev-parse "HEAD:$script:fileRelative") -cne
        (Invoke-FixtureGit hash-object $script:fileRelative)) { throw 'fixture checkout' }
  }
  $script:fileHash=(Get-FileHash -LiteralPath $script:fileWitness).Hash
  $script:fileMtime=(Get-Item -LiteralPath $script:fileWitness).LastWriteTimeUtc.Ticks
  $script:fileHead=Invoke-FixtureGit rev-parse HEAD
  Assert-FileRepository
}

function Assert-FileRepository {
  Assert-PlainPath $script:fileWitness
  $base=Invoke-FixtureGit rev-parse "HEAD:$script:fileRelative"
  if ((Get-FileHash -LiteralPath $script:fileWitness).Hash -cne $script:fileHash -or
      (Get-Item -LiteralPath $script:fileWitness).LastWriteTimeUtc.Ticks -ne $script:fileMtime -or
      (Invoke-FixtureGit branch --show-current) -cne 'main' -or (Invoke-FixtureGit rev-parse HEAD) -cne $script:fileHead -or
      (Invoke-FixtureGit rev-list --count HEAD) -ne '2' -or (Invoke-FixtureGit rev-parse ":$script:fileRelative") -cne $base -or
      (Invoke-FixtureGit rev-parse "HEAD^:$script:fileRelative") -ceq $base -or
      (@(Invoke-FixtureGit status --porcelain --untracked-files=all) -join ',') -cne " M $script:fileRelative") {
    throw 'unexpected workspace writes'
  }
}

# 每次在同一原生窗口按名称查找，等待目标状态，不依赖前台窗口或全局输入。
function Wait-FileControl([string]$Name,[switch]$Text) {
  $clock=[Diagnostics.Stopwatch]::StartNew()
  $names=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Name)
  do {
    $app.Refresh()
    if ($app.HasExited -or $app.MainWindowHandle -ne $script:fileWindow) { throw 'file window changed' }
    $root=[Windows.Automation.AutomationElement]::FromHandle($script:fileWindow)
    if ($root.Current.ProcessId -ne $app.Id) { throw 'file window owner changed' }
    try {
      $found=@($root.FindAll([Windows.Automation.TreeScope]::Descendants,$names) | Where-Object {
        $_.Current.IsEnabled -and ($Text -or $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button)
      })
      if ($found.Count -eq 1) { return $found[0] }
      if ($found.Count -gt 1) { throw 'ambiguous file control' }
    } catch [Windows.Automation.ElementNotAvailableException] {
      # WebView 切换详情时会替换子树。只重新查找，绝不重派上个动作。
    }
    Start-Sleep -Milliseconds 150
  } while ($clock.Elapsed.TotalSeconds -lt 25)
  throw 'file control not ready'
}

function Invoke-FileButton([string]$Name) {
  $item=Wait-FileControl $Name
  if ($item.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::IsTogglePatternAvailableProperty)) {
    $item.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
  } elseif ($item.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::IsInvokePatternAvailableProperty)) {
    $item.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
  } else {
    $pattern=$item.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($pattern.Current.ExpandCollapseState -eq 'Expanded') { $pattern.Collapse() } else { $pattern.Expand() }
  }
}

function Confirm-FileObservation([string]$Point) {
  $script:step="files-check-$Point"
  Invoke-FileButton "QA $Point"
  try { $null=Wait-FileControl "QA $Point OK" }
  catch {
    $failure=Read-Controls | Where-Object { $_.Current.Name -cmatch '^QA files-[a-z]+$' } | Select-Object -First 1
    if ($failure -and $failure.Current.Name -cmatch '^QA (files-[a-z]+)$') { Write-Host "TRACE $($Matches[1])" }
    throw
  }
}

function Test-VueFiles {
  $script:step='files-observer'
  Assert-TestDaemon
  Assert-Artifact Driver $driver
  Assert-Artifact CandidateDesktop "$bin/auri-desktop.exe"
  $app.Refresh()
  $script:fileWindow=$app.MainWindowHandle
  if ($version -ne 'Candidate' -or $script:fileWindow -eq [IntPtr]::Zero) { throw 'candidate required' }
  # 普通候选没有就绪控件，绝不在其中触发任何复制。
  $null=Wait-FileControl 'QA Files ready'
  $script:step='files-prompt'
  Set-Field '消息正文' 'FileCheck'
  Invoke-FileButton '发送'
  $null=Find-Marker 'ok-pid='
  Wait-Editable
  Assert-FileRepository

  # 停止跟随后再进入，避免把缓存的实时增量当成宿主历史页。
  $script:step='files-history-page'
  Invoke-FileButton '工作区详情'
  Invoke-FileButton '停止跟随'
  $null=Wait-FileControl '跟随'
  Invoke-FileButton '工作区详情'
  Invoke-FileButton '返回列表'
  Invoke-FileButton $second
  $null=Find-Marker '本轮变更'
  Set-Field '消息正文' 'draftCheck'
  $cards=@(Read-Controls | Where-Object {
    $_.Current.IsEnabled -and $_.Current.Name.Contains('本轮变更') -and
    $_.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)
  })
  if ($cards.Count -ne 1) { throw 'expected one persisted diff card' }
  $pattern=$cards[0].GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern)
  if ($pattern.Current.ExpandCollapseState -eq 'Collapsed') { $pattern.Expand() }
  $script:step='files-history-copy'
  Invoke-FileButton "审阅快照 · $script:fileRelative"
  Invoke-FileButton '新版第 1 行'
  $single="@$script:fileRelative" + ':L1'
  $range="@$script:fileRelative" + ':L2-L5'
  $null=Wait-FileControl "$single · 1 行" -Text
  Invoke-FileButton '复制选区'
  $null=Wait-FileControl '已复制' -Text
  Confirm-FileObservation History
  Assert-FileRepository
  Write-Host 'PASS history reloaded, one complete 20001-byte patch, selected copy in memory, no workspace reads'

  $script:step='files-live-source'
  Invoke-FileButton '引用回对话'
  Invoke-FileButton $single
  $null=Wait-FileControl "$single · 1 行" -Text
  Confirm-FileObservation Source
  $script:step='files-live-select'
  Invoke-FileButton 'Split'
  $null=Wait-FileControl '下一处变更'
  Invoke-FileButton '新版第 5 行'
  $null=Wait-FileControl ("@$script:fileRelative" + ':L5 · 1 行') -Text
  Confirm-FileObservation Shift
  $null=Wait-FileControl "$range · 4 行" -Text
  Invoke-FileButton '复制选区'
  $null=Wait-FileControl '已复制' -Text
  Confirm-FileObservation Split
  Assert-FileRepository
  Write-Host 'PASS current and base, two 206 ranges per side, headers, exact bytes, split UTF-8, reversed selection'

  $script:step='files-live-cite'
  Set-Field '追问问题' 'ExplainCheck'
  Invoke-FileButton '追问选区'
  Invoke-FileButton $range
  $null=Wait-FileControl "$range · 4 行" -Text
  Confirm-FileObservation Locate
  Invoke-FileButton '关闭协作区'
  $null=Wait-FileControl '打开协作区'
  Confirm-FileObservation Finish
  Assert-Driver
  Assert-FileRepository
  Write-Host 'PASS two draft references, focus, follow-up, exact live range reopened, no additional prompt'
}
