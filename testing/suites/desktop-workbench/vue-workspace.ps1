# 仅供 vue-upgrade.ps1 -WorkspaceCheck 调用，所有写入均限本次合成仓库。
function Invoke-FixtureGit {
  git -C $workspace @args
  if ($LASTEXITCODE) { throw 'fixture git failed' }
}

function Initialize-WorkspaceFixture {
  if ($env:GIT_DIR -or $env:GIT_WORK_TREE -or $env:GIT_INDEX_FILE -or $env:GIT_COMMON_DIR) {
    throw 'unexpected git overrides'
  }
  Invoke-FixtureGit init --quiet -b main
  Set-Content -LiteralPath "$workspace/sample.txt" -Value 'alpha','beforeEdit','omega'
  Invoke-FixtureGit add sample.txt
  Invoke-FixtureGit -c user.name=Fixture -c user.email=fixture@example.invalid commit --quiet --no-gpg-sign -m seed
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
  $entries=@(Invoke-FixtureGit worktree list --porcelain | Where-Object { $_ -like 'worktree *' })
  if ($entries.Count -ne 2) { throw 'missing linked checkout' }
  $tree=(Resolve-Path -LiteralPath $entries[1].Substring(9)).Path
  $managed=(Resolve-Path -LiteralPath "$dir/data/worktrees").Path
  if (!$tree.StartsWith($managed+'\',[StringComparison]::OrdinalIgnoreCase) -or
      (git -C $tree branch --show-current) -ne 'codex/check') { throw 'wrong checkout' }
  $file=Join-Path $tree 'sample.txt'
  if ((Get-Content -LiteralPath $file)[1] -ne 'beforeEdit') { throw 'wrong base' }
  Set-Field '消息正文' '@sample.txt:L2 read'
  Press-Button '发送'
  $null=Find-Marker 'ok-pid='
  Assert-Driver
  Press-Button '返回列表'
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
  $wire=@(Get-Content "$dir/mock.jsonl" | ForEach-Object { ConvertFrom-Json $_ })
  $reviews=@($wire | Where-Object method -eq 'review/start')
  if ($reviews.Count -ne 1 -or $reviews[0].params.target.type -ne 'custom' -or
      $reviews[0].params.target.instructions -cnotlike '*SUMCHECK*' -or
      @($wire | Where-Object method -eq 'turn/start').Count -ne 1) { throw 'wrong review dispatch' }
  Press-Button '归档'
  Press-Button '确认归档会话'
  Press-Button '已归档'
  Press-Button $second
  if ((Get-Content -LiteralPath $file)[1] -ne 'afterEdit') { throw 'default archive lost changes' }
  Press-Button '恢复会话'
  Press-Button '确认恢复会话'
  Press-Button $second
  Press-Button '归档'
  Set-TestCheckbox '同时清理受管工作树'
  $null=Find-Marker '不可撤销'
  Press-Button '确认归档会话'
  $null=Find-Control '已归档' 'Button'
  $deadline=[DateTime]::UtcNow.AddSeconds(15)
  while ((Test-Path -LiteralPath $tree) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 350 }
  if ((Test-Path -LiteralPath $tree) -or
      @(Invoke-FixtureGit worktree list --porcelain | Where-Object { $_ -like 'worktree *' }).Count -ne 1 -or
      (Invoke-FixtureGit status --porcelain) -or (Invoke-FixtureGit branch --show-current) -ne 'main') {
    throw 'cleanup or base verification failed'
  }
  Write-Host 'PASS archive retained edits, restore and explicit cleanup preserved base'
}
