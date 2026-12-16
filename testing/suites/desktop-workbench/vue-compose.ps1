# 仅由 vue-upgrade.ps1 在本次合成会话中调用。所有输入和回读均走窗口控件。
function Get-ComposeMessage([string]$Tag) {
  return $Tag+'-BEGIN '+('春风' * 520)+' '+$Tag+'-MIDDLE "重读" \ '+('秋月' * 520)+' '+$Tag+'-END'
}

function Assert-ComposeField([string]$Name,[string]$Expected) {
  $edit=Find-Control $Name 'Edit' 25
  $value=$edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
  if (![string]::Equals($value,$Expected,[StringComparison]::Ordinal)) { throw 'message bytes changed' }
}

function Open-ComposeHistory([string]$Tag) {
  $script:step='compose-reopen'
  # 退出跟随，释放当前时间线后重新读取，避免把本轮实时全文当作历史详情。
  Press-Button '工作区详情'
  Press-Button '停止跟随'
  $null=Find-Control '跟随' 'Button'
  Press-Button '工作区详情'
  Press-Button '返回列表'
  Press-Button $second
  $script:step='compose-preview'
  $body=Get-ComposeMessage $Tag
  $size=[Text.Encoding]::UTF8.GetByteCount($body)
  if ($size -le 4096 -or $size -gt 16384) { throw 'wrong fixture size' }
  $null=Find-Control '展开正文' 'Button'
  $null=Find-Marker "$size 字节"
  $preview=(Find-Marker "$Tag-BEGIN" 'Text').Current.Name
  $visible=[Text.Encoding]::UTF8.GetByteCount($preview)
  if ($visible -gt 1024 -or !$body.StartsWith($preview,[StringComparison]::Ordinal) -or
      (Read-Controls | Where-Object { $_.Current.Name -like "*$Tag-MIDDLE*" -or $_.Current.Name -like "*$Tag-END*" })) {
    throw 'incorrect history preview'
  }
  $script:step='compose-expand'
  Press-Button '展开正文'
  $null=Find-Marker "读取完成 · $size 字节"
  $null=Find-Marker "$Tag-MIDDLE"
  $null=Find-Marker "$Tag-END"
  Press-Button '收起正文'
  Write-Host "PASS history preview=$visible detail=$size"
}

function Test-ComposeRevision {
  $original=Get-ComposeMessage 'First'
  Request-SyntheticApproval $original '允许本次' '已裁决 · 允许本次'
  Open-ComposeHistory 'First'
  $script:step='compose-edit'
  Press-Button '重新编辑'
  Assert-ComposeField '编辑正文' $original
  $edited=Get-ComposeMessage 'Edited'
  Set-Field '编辑正文' $edited
  Press-Button '下一步'
  $null=Find-Marker '磁盘文件保持不变'
  $null=Find-Control '确认重新发送' 'Button'
  Press-Button '返回编辑'
  Assert-ComposeField '编辑正文' $edited
  Press-Button '下一步'
  Assert-ComposeField '编辑正文' $edited

  # 新文件另在关停后复核，防止对话回退连带撤销第一轮之后的工作区变动。
  $script:step='compose-confirm-revert'
  $file=Join-Path $workspace 'compose-witness.txt'
  $null=New-Item -ItemType File -Path $file -Value 'preserve-after-first-turn'
  Assert-PlainPath $file
  $hash=(Get-FileHash -LiteralPath $file).Hash
  Assert-Driver
  Press-Button '确认重新发送'
  $script:step='compose-resend'
  $null=Find-Marker 'Edited-BEGIN'
  $null=Find-Control '允许本次' 'Button' 30
  Assert-Driver
  Assert-Artifact Driver $driver
  Press-Button '允许本次'
  $null=Find-Marker '已裁决 · 允许本次'
  $null=Find-Marker 'resumed-after-approval'
  Wait-Editable
  Open-ComposeHistory 'Edited'
  if (Read-Controls | Where-Object { $_.Current.Name -like '*First-BEGIN*' }) { throw 'original still visible' }
  Press-Button '重新编辑'
  Assert-ComposeField '编辑正文' $edited
  Press-Button '取消'
  Assert-PlainPath $file
  if ((Get-FileHash -LiteralPath $file).Hash -ne $hash) { throw 'workspace changed' }
  Write-Host 'PASS edit, confirmation, replacement history and unchanged file'
}

function Test-ComposeQueue {
  $script:step='queue-hold'
  Set-Field '消息正文' 'HoldApproval'
  Press-Button '发送'
  $null=Find-Control '允许本次' 'Button'
  $long=Get-ComposeMessage 'Queued'
  $index=0
  foreach ($message in $long,'QueuedSecond','QueuedThird') {
    $index++
    $script:step="queue-accept-$index"
    Set-Field '消息正文' $message
    Press-Button '排队'
    $null=Find-Control '停止' 'Button'
    Assert-ComposeField '消息正文' ''
  }
  $script:step='queue-capacity'
  Set-Field '消息正文' 'KeepDraft'
  $null=Find-Marker '排队已满，草稿已保留'
  $buttons=@(Read-Controls | Where-Object {
    $_.Current.Name -eq '排队' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button'
  })
  if ($buttons.Count -ne 1 -or $buttons[0].Current.IsEnabled) { throw 'queue still available' }
  Assert-ComposeField '消息正文' 'KeepDraft'
  $null=Find-Control '允许本次' 'Button'
  Assert-Driver
  $script:step='queue-stop'
  Set-Field '消息正文' ''
  Press-Button '停止'
  $null=Find-Marker '已取消（未派发）'
  Wait-Editable
  Open-ComposeHistory 'Queued'
  $script:step='queue-refill'
  $null=Find-Control '重新编辑未发送消息' 'Button'
  $items=@(Read-Controls | Where-Object {
    $_.Current.Name -eq '重新编辑未发送消息' -and $_.Current.IsEnabled
  })
  if ($items.Count -ne 3) { throw 'missing cancelled inputs' }
  $items[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Marker '已放回正文'
  Assert-ComposeField '消息正文' $long
  $null=Find-Control '发送' 'Button'
  Write-Host 'PASS held approval, three queued, fourth blocked, full first draft restored'
}

function Test-VueCompose {
  if ($RealCodex -or $Mode -notin 'Compose','Queue' -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'approval_suspend' -or
      $childEnv.AURIGA_HOST_TEST_MOCK_CODEX -ne '1' -or $workspace -ne (Join-Path $dir 'workspace')) {
    throw 'requires isolated synthetic fixture'
  }
  Assert-PlainPath $workspace
  Assert-Driver
  if ($Mode -eq 'Queue') { Test-ComposeQueue } else { Test-ComposeRevision }
  Assert-Driver
}
