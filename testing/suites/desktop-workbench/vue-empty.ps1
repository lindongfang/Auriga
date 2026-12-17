# VSMS-008。仅在全新测试根观察普通视图。受控程序只作为不应被拉起的对照。
function Assert-EmptyDriver {
  Assert-TestDaemon
  if (@(Get-TestDrivers).Count -or (Test-Path -LiteralPath $childEnv.AURIGA_MOCK_CODEX_PID_FILE) -or
      (Test-Path -LiteralPath $script:wire)) { throw 'driver activity while browsing an empty host' }
}

function Get-EmptyIdentity {
  if ($Mode -eq 'BlobSolidCatalog') { Assert-SolidCatalog } else { Assert-EmptyDriver }
  Assert-Artifact CandidateNode "$bin/auri.exe"
  $raw=Invoke-FixtureProcess "$bin/auri.exe" (@('status','--json')+$cliArgs) -Capture
  $target=ConvertFrom-Json -InputObject $raw -AsHashtable
  if (!$target.nodeId -or $target.remoteGatewayEnabled -ne $false -or
      $target.identityFingerprint -notmatch '^[a-f0-9]{64}$') { throw 'unexpected empty node' }
  if ($Mode -eq 'BlobSolidCatalog') { Assert-SolidCatalog } else { Assert-EmptyDriver }
  return $target
}

function Test-EmptyView([string]$Text) {
  $item=Find-Control $Text
  if ($item.Current.IsOffscreen -or $item.Current.BoundingRectangle.IsEmpty) { throw 'empty state not visible' }
  $invalid=@(Read-Controls | Where-Object {
    $_.Current.Name -match '示例数据|只读预览 · 项目概览|正在读取列表|无法获取远程节点列表|确认新建会话|消息正文'
  })
  if ($invalid.Count) { throw 'unexpected fixture or editor' }
  Assert-EmptyDriver
}

function Test-EmptyCandidate {
  $script:step='empty-directory'
  Test-EmptyView '暂无会话'
  $initial=Get-EmptyIdentity
  $script:step='empty-switcher'
  Press-Button '切换节点'
  $null=Find-Control '筛选运行环境节点'
  $local=Find-Control '本机' 'Button'
  $null=Find-Control '在线'
  if ($local.Current.IsOffscreen) { throw 'missing local node' }
  Press-Button '切换节点'
  $script:step='empty-views'
  Press-Button '会话'
  Test-EmptyView '暂无活跃会话'
  Press-Button '归档'
  Test-EmptyView '暂无归档会话'
  Press-Button '目录'
  Test-EmptyView '暂无会话'
  $script:step='empty-management'
  Press-Button '设置'
  Press-Button '节点连接'
  $null=Find-Control '停止本机宿主' 'Button'
  Press-Button '关闭设置'
  Test-EmptyView '暂无会话'
  Write-Host 'PASS VSMS-008 local online, directory, priority, archive, settings'
  $script:step='empty-close'
  if (!$app.CloseMainWindow() -or !$app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'idle close failed' }
  $after=Get-EmptyIdentity
  if ($after.nodeId -cne $initial.nodeId -or $after.identityFingerprint -cne $initial.identityFingerprint) {
    throw 'empty host identity changed'
  }
  Write-Host 'PASS VSMS-008 same node answered after ordinary window closed'
}
