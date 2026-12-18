# 由 vue-upgrade.ps1 调用。mock 只发合成文本并验证协议；真实分支限预先授权的专用测试环境。
function Wait-Editable {
  Set-Field '消息正文' 'unsent'
  $null=Find-Control '发送' 'Button' 30
  Set-Field '消息正文' ''
  Assert-Driver
}


function Request-SyntheticApproval([string]$Text,[string]$Decision,[string]$Result) {
  $script:step='synthetic-approval'
  if ($RealCodex -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne 'approval_suspend') { throw 'mock only' }
  Set-Field '消息正文' $Text
  Press-Button '发送'
  $null=Find-Marker '终端命令执行'
  $null=Find-Control $Decision 'Button'
  Assert-Driver
  Assert-Artifact Driver $driver
  $actions=@(Read-Controls | Where-Object { $_.Current.Name -eq $Decision -and $_.Current.IsEnabled })
  if ($actions.Count -ne 1) { throw 'ambiguous approval' }
  $actions[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Marker $Result
  $null=Find-Marker 'resumed-after-approval'
  Wait-Editable
}

function Test-MockApproval {
  if ($phase -ne 'resume') {
    Request-SyntheticApproval 'decision one' '拒绝并中断回合' '已裁决 · 拒绝并中断回合'
    Request-SyntheticApproval 'decision two' '取消本轮' '已取消'
    if ($Mode -eq 'RestartApproval') { return }
  }
  $null=Find-Marker '已裁决 · 拒绝并中断回合'
  $null=Find-Marker '已取消'
  Request-SyntheticApproval 'decision three' '允许本次' '已裁决 · 允许本次'
}

function Invoke-TestPicker([string]$Selection) {
  if (!$IsolatedMachine -or $Mode -ne 'Attachments') { throw 'isolated picker only' }
  $params=@('-NoProfile','-File',"$PSScriptRoot/vue-picker.ps1",'-AppId',$app.Id,
            '-StartTicks',$app.StartTime.Ticks,'-Run',$dir,'-Selection',$Selection)
  Invoke-FixtureProcess "$PSHOME/pwsh.exe" $params
}

function Select-TestFile([string]$Path) {
  $leaf=Split-Path -Leaf $Path
  if ($Mode -eq 'Paste') {
    if ($RealCodex -or $leaf -notin 'oversize.txt','note.txt','card.png','only.png') { throw 'invalid paste fixture' }
    Press-Button "QA 粘贴 $leaf"
  } else {
    Press-Button '添加附件'
    Invoke-TestPicker $leaf
  }
  if ($leaf -eq 'oversize.txt') { $null=Find-Marker '不超过 16 MiB' }
  else { $null=Find-Control "$leaf 移除附件" 'Button' }
}

function Assert-BlobCount([int]$Expected) {
  $deadline=[DateTime]::UtcNow.AddSeconds(12)
  do {
    Start-Sleep -Milliseconds 300
    $count=0
    if (Test-Path -LiteralPath "$data/blobs") {
      Assert-PlainPath "$data/blobs"
      $count=@(Get-ChildItem -LiteralPath "$data/blobs" -Recurse -File).Count
    }
    if ($count -eq $Expected) { return }
  } while ([DateTime]::UtcNow -lt $deadline)
  throw 'blob count mismatch'
}

# 仅使用本场受控粘贴样本。退出桌面而保持宿主、驱动和数据目录不变。
function Test-PasteReattach {
  if ($Mode -ne 'Paste' -or $RealCodex) { throw 'controlled paste required' }
  $script:step='unclaimed-before-close'
  $script:firstSent=Get-PasteSent
  Assert-BlobCount 1
  $formal=@(Get-ChildItem -LiteralPath "$data/blobs" -Recurse -File)
  if ($formal.Count -ne 1) { throw 'expected one claimed note' }
  Select-TestFile "$dir/only.png"
  Assert-BlobCount 2
  $prior=@(Get-ChildItem -LiteralPath "$data/blobs" -Recurse -File | Where-Object { $_.FullName -ne $formal[0].FullName })
  if ($prior.Count -ne 1) { throw 'expected one pending image' }
  Assert-Driver
  $script:step='reattach-with-attachment'
  if (!$app.CloseMainWindow() -or !$app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'idle close with unsent image failed' }
  $app.Dispose()
  $script:app=$null
  Assert-Driver
  Start-FixtureWindow
  Press-Button $second
  $null=Find-Marker '已附加 1 个附件'
  if (Read-Controls | Where-Object { $_.Current.Name -ceq 'only.png 移除附件' }) { throw 'old draft crossed window' }
  # 不等待旧清理，不重试上传。新附件仍通过工作台的可见发送操作提交。
  Select-TestFile "$dir/card.png"
  Assert-Driver
  Assert-BlobCount 2
  if ((Test-Path -LiteralPath $prior[0].FullName) -or !(Test-Path -LiteralPath $formal[0].FullName)) {
    throw 'unexpected owner cleanup'
  }
  Write-Host 'PASS IVW-018 same host and driver, old draft removed, formal kept, fresh staged'
}

function Test-FileInput {
  $script:step='oversize-attachment'
  Assert-Driver
  if ($Mode -eq 'Attachments') {
    $big=[IO.File]::Create("$dir/oversize.txt")
    try { $big.SetLength(16MB+1) } finally { $big.Dispose() }
  }
  Select-TestFile "$dir/oversize.txt"
  Assert-BlobCount 0
  Write-Host 'PASS size limit'
  if ($Mode -eq 'Paste') {
    $script:step='preview-text-only'
    Press-Button 'QA 粘贴 literal.txt'
    $null=Find-Control 'literal.txt 移除附件' 'Button'
    Assert-BlobCount 1
    if (Read-Controls | Where-Object { $_.Current.Name -match 'IVS005_PREVIEW_ONLY|关闭附件预览' }) {
      throw 'preview before explicit choice'
    }
    Press-Button '预览附件 literal.txt'
    $literal=Find-Control '<svg><title>IVS005_PREVIEW_ONLY</title></svg>'
    if ($literal.Current.IsOffscreen -or $literal.Current.BoundingRectangle.IsEmpty) { throw 'hidden preview text' }
    Press-Button '关闭附件预览'
    $null=Find-Control 'QA 纯文本预览成功'
    Press-Button 'literal.txt 移除附件'
    Assert-BlobCount 0
    if (Read-Controls | Where-Object {
      $_.Current.Name -match 'IVS005_PREVIEW_ONLY|关闭附件预览|预览附件 literal\.txt|literal\.txt 移除附件'
    }) { throw 'preview still present' }
    Write-Host 'PASS Paste explicit text-only preview, closed and released'
  }
  $script:step='remove-attachment'
  $note="$dir/note.txt"
  if ($Mode -eq 'Attachments') {
    $token='TXT'+[guid]::NewGuid().ToString('N').Substring(0,7).ToUpperInvariant()
    Set-Content -LiteralPath $note -Encoding utf8NoBOM -Value "Reply only with $token and do not use tools."
  }
  Select-TestFile $note
  Assert-BlobCount 1
  $chip=Find-Control 'note.txt 移除附件' 'Button'
  $chip.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Assert-BlobCount 0
  # 专用粘贴面板中的样本按钮常驻，工作台中的附件、预览和移除控件必须全部消失。
  $remaining=@(Read-Controls | Where-Object {
    $_.Current.Name -like '*note.txt*' -and !($Mode -eq 'Paste' -and $_.Current.Name -ceq 'QA 粘贴 note.txt')
  })
  if ($remaining.Count) { throw 'attachment not released' }
  Write-Host 'PASS remove'
  $script:step='attachment-only'
  Select-TestFile $note
  Press-Button '发送'
  if ($RealCodex) { $null=Find-Control $token '' 75 } else { $null=Find-Marker 'ok-pid=' }
  Wait-Editable
  Write-Host 'PASS attachment only'
  $script:step='image-attachments'
  if ($Mode -eq 'Attachments') {
    Add-Type -AssemblyName System.Drawing
    $digits=[string](Get-Random -Minimum 100000 -Maximum 999999)
    $other=[string](Get-Random -Minimum 100000 -Maximum 999999)
    while ($other -eq $digits) { $other=[string](Get-Random -Minimum 100000 -Maximum 999999) }
    $bitmap=[System.Drawing.Bitmap]::new(600,160)
    $graphics=[System.Drawing.Graphics]::FromImage($bitmap)
    $font=[System.Drawing.Font]::new('Consolas',70)
    try {
      $graphics.Clear([System.Drawing.Color]::White)
      $graphics.DrawString($digits,$font,[System.Drawing.Brushes]::Black,24,10)
      $bitmap.Save("$dir/card.png",[System.Drawing.Imaging.ImageFormat]::Png)
      $graphics.Clear([System.Drawing.Color]::White)
      $graphics.DrawString($other,$font,[System.Drawing.Brushes]::Black,24,10)
      $bitmap.Save("$dir/only.png",[System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $font.Dispose(); $graphics.Dispose(); $bitmap.Dispose() }
  }
  if ($Mode -eq 'Paste') { Test-PasteReattach }
  else { Select-TestFile "$dir/card.png" }
  if ($RealCodex) { Set-Field '消息正文' 'For this and the next image, reply only with the six digits in that image. Do not use tools.' }
  else { Set-Field '消息正文' 'Check image' }
  Press-Button '发送'
  if ($RealCodex) { $null=Find-Control $digits '' 75 }
  Wait-Editable
  Select-TestFile "$dir/only.png"
  Press-Button '发送'
  if ($RealCodex) { $null=Find-Control $other '' 75 }
  Wait-Editable
  Press-Button '返回列表'
  Press-Button $second
  if ($RealCodex) {
    $null=Find-Control $token
    $null=Find-Control $digits
    $null=Find-Control $other
  } else {
    $null=Find-Marker '已附加 1 个附件'
    $null=Find-Marker 'Check image'
    $null=Find-Marker 'ok-pid='
  }
  if ($Mode -eq 'Paste') { $script:nextSent=Get-PasteSent }
  Write-Host 'PASS image and history'
}


function Get-TestThread([string]$Checkpoint) {
  if (!$RealCodex -or !$IsolatedMachine) { throw 'isolated live run only' }
  $state=Invoke-State interaction @($Checkpoint,'isolated')
  $sessions=Join-Path $childEnv.CODEX_HOME 'sessions'
  Assert-PlainPath $sessions
  $files=@(Get-ChildItem -LiteralPath $sessions -Recurse -File -Filter '*.jsonl' | Where-Object {
    if ($_.BaseName -match '([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$') {
      $bytes=[Text.Encoding]::UTF8.GetBytes($Matches[1])
      [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)) -eq $state.thread
    }
  })
  if ($files.Count -ne 1) { throw 'test thread missing' }
  Assert-PlainPath $files[0].FullName
  return $files[0].FullName
}

function Test-IsolatedApproval {
  if ($phase -eq 'resume') { $null=Find-Control 'READY' }
  else { Assert-Driver }
  Set-Field '消息正文' "This is an approval UI test. Request explicit user approval using the shell tool's require_escalated option for exactly this harmless PowerShell command: Write-Output 71529 . Use no other tools, no prefix rule, no retries. If declined reply only DECLINED. If successful reply only EXECUTED."
  Press-Button '发送'
  $null=Find-Control '宿主已接收' '' 60
  $null=Find-Marker '终端命令执行' '' 50
  Assert-Driver
  $null=Find-Control '允许本次' 'Button'
  Press-Button '拒绝并中断回合'
  $null=Find-Marker '已裁决 · 拒绝并中断回合'
  Wait-Editable
  Write-Host 'PASS decline'
  Set-Field '消息正文' "Request explicit approval again using require_escalated for exactly Write-Output 82914 in PowerShell. This tests cancellation. No prefix rule or other tools. No retries."
  Press-Button '发送'
  $null=Find-Control '取消本轮' 'Button' 60
  Assert-Driver
  Press-Button '取消本轮'
  $null=Find-Marker '已取消'
  Wait-Editable
  Write-Host 'PASS cancel'
}

function Read-TestEvents([string]$file) {
  foreach ($line in (Get-Content -LiteralPath $file -Encoding utf8)) {
    if (!$line) {continue}
    try { $event=ConvertFrom-Json -InputObject $line -AsHashtable -Depth 100 }
    catch { throw 'incomplete native record' }
    if ($event.type -eq 'session_meta' -and $event.payload.cwd -ne $workspace) { throw 'workspace mismatch' }
    if ($event.type -eq 'turn_context' -and $event.payload.model -cne $Model) { throw 'model mismatch' }
    $event.payload
  }
}

function Test-IsolatedOneApproval {
  $null=Find-Marker '已裁决 · 拒绝并中断回合'
  $null=Find-Marker '已取消'
  $prior=@(Read-TestEvents $thread)
  Set-Field '消息正文' 'For the final UI test request explicit approval via require_escalated once for exactly Write-Output 39487 in PowerShell. No prefix rule or other tools. If successful reply only TOOLPASS. Do not retry.'
  Press-Button '发送'
  $null=Find-Control '允许本次' 'Button' 60
  Assert-Driver
  Start-Sleep -Seconds 2
  $current=@(Read-TestEvents $thread | Select-Object -Skip $prior.Count)
  $tools=@($current | Where-Object { $_.type -in 'function_call','custom_tool_call' })
  # 仅接受这条固定、无副作用的命令。额外参数、前缀授权或多个调用均不放行。
  $format='^text\(await tools\.exec_command\(\{cmd:"Write-Output 39487",sandbox_permissions:"require_escalated",justification:"[a-zA-Z0-9 ,.?''-]+"\}\)\);?\s*$'
  if ($tools.Count -ne 1 -or $tools[0].name -cne 'exec' -or $tools[0].input -cnotmatch $format) {
    Press-Button '取消本轮'
    throw "unverified call cancelled, tool count=$($tools.Count)"
  }
  $actions=@(Read-Controls | Where-Object { $_.Current.Name -eq '允许本次' -and $_.Current.IsEnabled })
  if ($actions.Count -ne 1) { throw 'ambiguous selection' }
  $actions[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Marker '已裁决 · 允许本次'
  $null=Find-Control 'TOOLPASS' '' 60
  Wait-Editable
  Write-Host 'PASS one-time approval'
}

function Assert-Interaction {
  $file=Get-TestThread $Mode
  $events=@(Read-TestEvents $file)
  $tools=@($events | Where-Object { $_.type -in 'function_call','custom_tool_call' })
  if ($Mode -in 'Approval','RestartApproval') {
    $outputs=@($events | Where-Object { $_.type -eq 'custom_tool_call_output' })
    if ($file -ne $thread -or $tools.Count -ne 3 -or $outputs.Count -ne 3) { throw 'native approval count mismatch' }
    for ($i=0; $i -lt 3; $i++) {
      $out=$outputs[$i]
      if (!$out.call_id -or $out.call_id -ne $tools[$i].call_id) { throw 'native tool ID mismatch' }
      $text=if ($out.output -is [string]) { $out.output } else { ($out.output | ForEach-Object { $_.text }) -join '' }
      if (($i -lt 2 -and $text -notmatch 'reject|cancel|declin|aborted') -or
          ($i -eq 2 -and $text -notmatch '\b39487\b')) { throw 'native approval result mismatch' }
    }
  } else {
    $parts=@($events | Where-Object { $_['role'] -eq 'user' } | ForEach-Object { $_.content })
    $note=(Get-Content "$dir/note.txt" -Raw).Trim()
    $url='data:image/png;base64,'+[Convert]::ToBase64String([IO.File]::ReadAllBytes("$dir/card.png"))
    $only='data:image/png;base64,'+[Convert]::ToBase64String([IO.File]::ReadAllBytes("$dir/only.png"))
    $n=$parts.Count
    if ($tools.Count -or $n -lt 6 -or $parts[$n-6].text -cne '已附加 1 个附件' -or
        !$parts[$n-5].text.TrimEnd().EndsWith($note) -or
        $parts[$n-4].text -cne 'For this and the next image, reply only with the six digits in that image. Do not use tools.' -or
        $parts[$n-3].type -ne 'input_image' -or $parts[$n-3].image_url -cne $url -or
        $parts[$n-2].text -cne '已附加 1 个附件' -or
        $parts[$n-1].type -ne 'input_image' -or $parts[$n-1].image_url -cne $only) {
      throw 'native attachment mismatch'
    }
  }
  Write-Host 'PASS native input and persisted events'
}

function Test-IsolatedResume {
    if ($phase -eq 'real') {
      Assert-Driver
      Set-Field '消息正文' "Remember the code $code for the next turn. Reply with only the word AURIGAOK. Do not use tools."
      Press-Button '发送'
      $null=Find-Control '宿主已接收' '' 60
      Write-Host 'PASS host accepted'
      Assert-Driver
      $null=Find-Control 'AURIGAOK' '' 75
      Set-Field '消息正文' 'unsent'
      $null=Find-Control '发送' 'Button' 30
      Set-Field '消息正文' ''
      Press-Button '返回列表'
      Press-Button $second
      $null=Find-Control 'AURIGAOK'
      Assert-Driver
    } elseif ($phase -eq 'resume') {
      $null=Find-Control 'AURIGAOK'
      Set-Field '消息正文' 'Reply only with the exact code I asked you to remember in the previous turn. Do not use tools.'
      Press-Button '发送'
      $null=Find-Control $code '' 75
      Assert-Driver
      Write-Host 'PASS recalled after restart'
      Set-Field '消息正文' 'Write 200 numbered lines about clouds. Do not use tools.'
      $null=Find-Control '发送' 'Button' 30
      Press-Button '发送'
      $stop=Find-Control '停止' 'Button'
      $stop.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
      $null=Find-Control '已请求停止'
      Set-Field '消息正文' 'unsent'
      $null=Find-Control '发送' 'Button' 30
      Assert-Driver
      Write-Host 'PASS stop returned to editable'
    }
}

function Test-Interaction {
  $script:step='interaction'
  if ($Mode -in 'Attachments','Paste') { Test-FileInput; return }
  if (!$RealCodex) { Test-MockApproval; return }
  if ($Mode -eq 'Resume') { Test-IsolatedResume; return }
  if ($Mode -eq 'RestartApproval') {
    if ($phase -eq 'real') { Test-IsolatedApproval }
    else { Test-IsolatedOneApproval }
  } elseif ($phase -eq 'resume') {
    Test-IsolatedApproval
    Test-IsolatedOneApproval
  } else {
    Assert-Driver
    Set-Field '消息正文' 'Reply only READY. Do not use tools.'
    Press-Button '发送'
    $null=Find-Control 'READY' '' 120
    Wait-Editable
  }
}

function Test-InteractionSequence {
  if ($Mode -eq 'Resume') {
    $code='CHECK'+[guid]::NewGuid().ToString('N').Substring(0,8).ToUpperInvariant()
    Invoke-Phase real Candidate
    $original=Invoke-State upgrade @('real')
    Invoke-Phase resume Candidate
    $resumed=Invoke-State upgrade @('resume')
    if ($resumed.node -ne $original.node -or $resumed.sessions -ne $original.sessions) { throw 'thread changed' }
    return
  }
  Invoke-Phase $(if ($RealCodex) { 'real' } else { 'mock' }) Candidate
  if ($RealCodex) {
    if ($Mode -in 'Approval','RestartApproval') {
      $checkpoint=if ($Mode -eq 'Approval') { 'pending' } else { 'restartPending' }
      $thread=Get-TestThread $checkpoint
      Invoke-Phase resume Candidate
    }
    Assert-Interaction
  } else {
    if ($Mode -eq 'RestartApproval') {
      $before=Invoke-State interaction @('restartPending','mock')
      Invoke-Phase resume Candidate
    }
    $after=Invoke-State interaction @($Mode,'mock')
    if ($Mode -eq 'RestartApproval' -and ($before.node -ne $after.node -or $before.session -ne $after.session)) {
      throw 'approval restart identity mismatch'
    }
  }
}
