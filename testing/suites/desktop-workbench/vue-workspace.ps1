# 由 vue-upgrade.ps1 -Mode Workspace 调用。传给 Git 的目录、配置与模板均归本次测试所有。
function Invoke-FixtureGit {
  $result=Invoke-FixtureProcess $git (@('-C',$workspace,'-c','core.quotePath=false')+$args) -Capture
  if ($result) { $result -split '\r?\n' }
}

function Initialize-WorkspaceFixture {
  $script:step='fixture-repository'
  $childEnv.GIT_TEMPLATE_DIR=New-RunDirectory 'empty-template'
  Invoke-FixtureGit init --quiet -b main
  Set-Content -LiteralPath "$workspace/sample.txt" -Encoding utf8NoBOM -Value 'alpha','beforeEdit','omega'
  Invoke-FixtureGit add sample.txt
  Invoke-FixtureGit -c user.name=Fixture -c user.email=fixture@example.invalid commit --quiet --no-gpg-sign -m seed
}

function Open-ArchiveAction {
  $null=Find-Control $second 'Button'
  Press-Button '会话行快捷菜单'
  $null=Find-Control '重命名' 'Button'
  # 侧栏和行菜单各有“归档”。仅派发菜单内的操作，不依赖 DOM 顺序。
  $buttons=@(Read-Controls | Where-Object {
    $_.Current.Name -eq '归档' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and
    !$_.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsTogglePatternAvailableProperty)
  })
  if ($buttons.Count -ne 1) { throw 'ambiguous archive action' }
  $buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Control '确认归档会话' 'Button'
}

function Wait-SessionRemoved {
  $limit=[DateTime]::UtcNow.AddSeconds(20)
  do {
    Start-Sleep -Milliseconds 300
    if (!(Read-Controls | Where-Object {
      $_.Current.Name -eq $second -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button'
    })) { return }
  } while ([DateTime]::UtcNow -lt $limit)
  throw 'session still in list'
}

function Set-TestCheckbox([string]$name) {
  $toggle=(Find-Control $name 'CheckBox').GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
  if ($toggle.Current.ToggleState -ne 'Off') { throw 'expected opt-in' }
  $toggle.Toggle()
}

function Assert-Draft {
  $draft=(Find-Control '消息正文' 'Edit').GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
  if ($draft.Current.Value -cne 'draftCheck') { throw 'draft changed' }
}

function Assert-NativeReview {
  $events=@(Read-TestEvents (Get-TestThread 'Review'))
  $types=@($events | Where-Object type -eq 'item_completed' | ForEach-Object { $_.item.type })
  $models=@($events | Where-Object type -eq 'thread_settings_applied' | ForEach-Object { $_.thread_settings.model })
  if (!$models.Count -or @($models | Where-Object { $_ -cne $Model }).Count -or
      ($types -match '^(Entered|Exited)ReviewMode$') -join ',' -cne 'EnteredReviewMode,ExitedReviewMode' -or
      @($events | Where-Object type -eq 'task_complete').Count -ne 1 -or
      @($events | Where-Object { $_.type -in 'function_call','custom_tool_call' }).Count) {
    throw 'native review lifecycle mismatch'
  }
  Write-Host 'PASS native review mode, model and completion'
}

function Test-InlineReview {
  Set-Field '消息正文' 'draftCheck'
  $script:step='native-review'
  if (!(Read-Controls | Where-Object { $_.Current.Name -eq '文件' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' })) {
    Press-Button '打开协作区'
  }
  Press-Button '文件'
  Press-Button '启动代码审查'
  Press-Button '自定义指令'
  Set-Field '审查指令' 'Review only this JavaScript change inline: add(a,b) now returns a-b instead of a+b. Do not call tools or read files. Report the arithmetic bug and include the exact marker SUMCHECK.'
  Press-Button '开始审查'
  if ($RealCodex) { $null=Find-Marker 'SUMCHECK' '' 120 }
  else { $null=Find-Marker 'inline-review-ok' }
  $null=Find-Control '发送' 'Button' 45
  Assert-Draft
  Assert-Driver
  Press-Button '关闭协作区'
  Write-Host 'PASS inline review and draft'
}

function Test-ManagedWorkspace {
  $script:step='linked-checkout'
  $entries=@(Invoke-FixtureGit worktree list --porcelain | Where-Object { $_ -like 'worktree *' })
  if ($entries.Count -ne 2) { throw 'missing linked checkout' }
  $tree=(Resolve-Path -LiteralPath $entries[1].Substring(9)).Path
  $managed=(Resolve-Path -LiteralPath "$dir/data/worktrees").Path
  Assert-PlainPath $tree
  if (!$tree.StartsWith($managed+'\',[StringComparison]::OrdinalIgnoreCase) -or
      (Invoke-FixtureProcess $git @('-C',$tree,'branch','--show-current') -Capture) -ne 'codex/check') { throw 'wrong checkout' }
  $file=Join-Path $tree 'sample.txt'
  if ((Get-Content -LiteralPath $file)[1] -ne 'beforeEdit') { throw 'wrong base' }
  Set-Field '消息正文' '@sample.txt:L2 read'
  Press-Button '发送'
  $null=Find-Marker 'ok-pid='
  Assert-Driver
  Press-Button '返回列表'
  $script:step='live-reference'
  Assert-PlainPath $file
  Set-Content -LiteralPath $file -Value 'alpha','afterEdit','omega'
  Press-Button $second
  Set-Field '消息正文' 'draftCheck'
  Press-Button '定位工作区文件 @sample.txt:L2'
  $null=Find-Marker '实时工作区'
  $null=Find-Control '新版第 2 行' 'Button'
  $null=Find-Marker '@sample.txt:L2 · 1 行'
  $null=Find-Marker 'afterEdit'
  $null=Find-Control '引用回对话' 'Button'
  Press-Button '关闭协作区'
  Assert-Draft
  Write-Host 'PASS live reference in managed checkout'
  Test-InlineReview
  $frames=@(Get-Content -LiteralPath $script:wire -Encoding utf8 | Where-Object { $_ -and !$_.StartsWith('UNSUBSCRIBED=') } |
    ForEach-Object { ConvertFrom-Json -InputObject $_ -Depth 100 })
  $reviews=@($frames | Where-Object method -eq 'review/start')
  if ($reviews.Count -ne 1 -or $reviews[0].params.target.type -ne 'custom' -or
      $reviews[0].params.target.instructions -cnotlike '*SUMCHECK*' -or
      @($frames | Where-Object method -eq 'turn/start').Count -ne 1) { throw 'wrong review dispatch' }
  $script:step='archive-and-restore'
  Press-Button '返回列表'
  Open-ArchiveAction
  Press-Button '确认归档会话'
  Wait-SessionRemoved
  Press-Button '归档'
  Press-Button $second
  if ((Get-Content -LiteralPath $file)[1] -ne 'afterEdit') { throw 'default archive lost changes' }
  Press-Button '恢复会话'
  Press-Button '确认恢复会话'
  # 恢复后客户端先返回活动列表。再进入归档确认旧行已消失，并在活动目录重新定位。
  $null=Find-Control $second 'Button'
  Press-Button '归档'
  $null=Find-Marker '暂无归档会话'
  Wait-SessionRemoved
  $script:step='managed-cleanup'
  Press-Button '目录'
  Open-ArchiveAction
  Set-TestCheckbox '同时清理受管工作树'
  $null=Find-Marker '不可撤销'
  Press-Button '确认归档会话'
  Wait-SessionRemoved
  $deadline=[DateTime]::UtcNow.AddSeconds(15)
  while ((Test-Path -LiteralPath $tree) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 350 }
  if ((Test-Path -LiteralPath $tree) -or (Get-Content -LiteralPath "$workspace/sample.txt")[1] -ne 'beforeEdit' -or
      @(Invoke-FixtureGit worktree list --porcelain | Where-Object { $_ -like 'worktree *' }).Count -ne 1 -or
      (Invoke-FixtureGit status --porcelain) -or (Invoke-FixtureGit branch --show-current) -ne 'main') {
    throw 'cleanup or base verification failed'
  }
  Write-Host 'PASS archive retained edits, restore and explicit cleanup preserved base'
}
