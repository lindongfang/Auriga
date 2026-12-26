# 仅由 vue-upgrade.ps1 -Mode Frames 调用。固定输入对应 mock_codex_app_server::browser_turn。
function Test-VueFrames {
  $gate=Join-Path $dir 'frames'
  if ($RealCodex -or $Mode -ne 'Frames' -or $childEnv.AURIGA_HOST_TEST_MOCK_CODEX -ne '1' -or
      $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'browser_transcript' -or $childEnv.AURIGA_BROWSER_GATE -ne $gate) {
    throw 'isolated transcript fixture required'
  }
  Assert-PlainPath $gate
  if (Get-ChildItem -LiteralPath $gate -Force | Where-Object { $_.Name -ne 'drivers' }) {
    throw 'frames gate must be fresh'
  }

  function Wait-FrameGate([int]$Number) {
    $script:step="frames-ready-$Number"
    $path=Join-Path $gate "ready-$Number"
    $end=[DateTime]::UtcNow.AddSeconds(45)
    while (!(Test-Path -LiteralPath $path -PathType Leaf)) {
      if ($script:driverProcess.HasExited -or [DateTime]::UtcNow -ge $end) { throw 'frame gate unavailable' }
      Start-Sleep -Milliseconds 100
    }
    Assert-PlainPath $path
    Assert-Driver
  }
  function Open-FrameGate([int]$Number) {
    Assert-PlainPath $gate
    $file=Join-Path $gate "go-$Number"
    if (!(Test-Path -LiteralPath $file)) {
      [IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write).Dispose()
    }
  }
  function Read-FrameHistory {
    # 退出显式跟随再重开，确保读取的是宿主持久记录中的详情引用。
    Press-Button '工作区详情'
    Press-Button '停止跟随'
    $null=Find-Control '跟随' 'Button'
    Press-Button '工作区详情'
    Press-Button '返回列表'
    Press-Button $second
  }
  function Test-FrameDetail([string]$Scope,[string]$Letter) {
    $script:step="frames-$Scope-detail"
    $tail="-$Scope-part-1-$Scope-part-2-$Scope-part-3"
    $length=2097152+[Text.Encoding]::UTF8.GetByteCount($tail)
    $null=Find-Marker "$length 字节"
    Press-Button '展开正文'
    # 展示库以 UTF-8 字符边界切段，“海”从字节偏移 65535 开始，完整保留在第二段。
    $null=Find-Marker "已读 65535 / $length 字节"
    Press-Button '继续读取'
    $null=Find-Marker "已读 131071 / $length 字节"
    $null=Find-Marker "海$Letter"
    Press-Button '完整展开'
    $null=Find-Marker "读取完成 · $length 字节" '' 45
    $null=Find-Marker $tail
    Write-Host "PASS frames scope=$Scope bytes=$length utf8-boundary=true tail=true"
  }

  $script:step='frames-send'
  $prompt='browser-transcript-stream'
  Assert-Driver
  try {
    Set-Field '消息正文' $prompt
    Press-Button '发送'
    Wait-FrameGate 0
    $script:step='frames-cold-history'
    Read-FrameHistory
    $null=Find-Marker '2097151 字节'
    Press-Button '展开正文'
    $null=Find-Marker '已读 65535 / 2097151 字节'
    Open-FrameGate 0
    Wait-FrameGate 1
    $script:step='frames-revision'
    $null=Find-Marker '总长度未知'
    $null=Find-Control '展开正文' 'Button'
    Write-Host 'PASS frames append invalidated open detail'
    foreach ($i in 1..3) {
      Open-FrameGate $i
      Wait-FrameGate ($i+1)
    }
    Open-FrameGate 4
    Wait-Editable
    $script:step='frames-final-history'
    Read-FrameHistory
    Test-FrameDetail 'main' 'A'
    # 主域已经完整展开，只有子域仍有“展开正文”和“继续读取”。
    $script:step='frames-child-open'
    Press-Button '子代理'
    # 面板挂载期间可能替换初始元素。只在拿到仍可操作的列表按钮后执行一次。
    $deadline=[DateTime]::UtcNow.AddSeconds(30)
    $pattern=$null
    $classes=@('agent','agent is-running') | ForEach-Object {
      [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ClassNameProperty,$_)
    }
    $class=[System.Windows.Automation.OrCondition]::new($classes[0],$classes[1])
    $invoke=[System.Windows.Automation.InvokePattern]::Pattern
    $root=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    $replaced=0
    do {
      Start-Sleep -Milliseconds 350
      $list=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$class)
      if ($list.Count -ne 1) { continue }
      $agent=$list[0]
      try {
        if (!$agent.Current.IsEnabled -or $agent.Current.IsOffscreen -or
            !([string]$agent.Current.Name).Trim().StartsWith('child · ')) { continue }
        if (!$agent.TryGetCurrentPattern($invoke,[ref]$pattern)) { $pattern=$null }
      } catch [System.Windows.Automation.ElementNotAvailableException] { $replaced++; $pattern=$null }
    } while (!$pattern -and [DateTime]::UtcNow -lt $deadline)
    Write-Host "TRACE visible list rows=$($list.Count) replaced=$replaced invokable=$([bool]$pattern)"
    if (!$pattern) { throw 'child delegation unavailable' }
    $pattern.Invoke()
    $script:step='frames-child-visible'
    $null=Find-Control '返回子代理列表' 'Button'
    Test-FrameDetail 'child' 'B'
    Assert-Driver
    $script:step='frames-delivery'
    $calls=Join-Path $gate 'calls'
    Assert-PlainPath $calls
    $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($prompt))).ToLowerInvariant()
    $lines=@(Get-Content -LiteralPath $calls -Encoding utf8)
    if ($lines.Count -ne 1 -or $lines[0] -cne "turn $hash") { throw 'unexpected native deliveries' }
    Write-Host 'PASS frames single synthetic turn, independent node, main and child history'
  } finally {
    # 界面断言失败也放行本轮受控驱动，不把暂停带入窗口和节点的退出检查。
    foreach ($i in 0..4) { Open-FrameGate $i }
  }
}
