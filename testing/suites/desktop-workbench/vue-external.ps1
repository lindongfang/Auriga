# IVW-016 / VEXT-001 至 003。只接入本轮可丢弃的原生线程和工作目录。
function Test-ExternalWindow {
  if ($RealCodex -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'normal') { throw 'controlled threads required' }
  # 先明确发一轮，保留受管理的对照会话及其原始历史。
  $script:step='external-before'
  Set-Field '消息正文' 'ManagedControl'
  Press-Button '发送'
  $null=Find-Marker 'ok-pid='
  Wait-Editable
  $script:step='external-pages'
  $menu=Find-Marker '目录更多 · ' 'Button'
  Press-Button $menu.Current.Name
  Press-Button '浏览 / 导入外部会话…'
  $null=Find-Marker '会话一' 'Button'
  Press-Button '加载更多'
  $item=Find-Marker '第二页摘要' 'Button'
  $null=Find-Marker '会话一' 'Button'
  Press-Button $item.Current.Name
  $script:step='external-preview'
  $null=Find-Control '外部会话 · 只读预览'
  $null=Find-Control '历史问题'
  $null=Find-Control '历史回答'
  $null=Find-Control '登记并接管' 'Button'
  Assert-Driver
  if ($Mode -eq 'ExternalPreview') {
    Press-Button '返回列表'
    # 浏览时已退出原选择，返回列表后显式重开对照会话。
    $script:step='external-reopen'
    Press-Button $second
    $null=Find-Marker 'ManagedControl'
    $null=Find-Marker 'ok-pid='
    Assert-Driver
    return
  }
  $script:step='external-adopt'
  if ($Mode -eq 'ExternalRegister') {
    Press-Button '登记并接管'
    $null=Find-Control '暂无历史消息'
  } elseif ($Mode -eq 'ExternalSend') {
    Set-Field '接管消息正文' 'SendThisOnly'
    Press-Button '发送并接管'
    $null=Find-Marker 'SendThisOnly'
    $null=Find-Marker 'ok-pid='
  } else { throw 'unknown external operation' }
  $script:step='external-confirm'
  Wait-Editable
  if (@(Read-Controls | Where-Object { $_.Current.Name -in '外部会话 · 只读预览','历史问题','历史回答' }).Count) {
    throw 'preview leaked into managed view'
  }
  Press-Button $second
  $null=Find-Marker 'ManagedControl'
  Assert-Driver
}
