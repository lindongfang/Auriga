function Wait-Editable {
  Set-Field '消息正文' 'unsent'
  $null=Find-Control '发送' 'Button' 30
  Set-Field '消息正文' ''
  Assert-Driver
}

function Test-ToolApproval {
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

function Select-TestFile([string]$path) {
  Press-Button '添加附件'
  Start-Sleep -Milliseconds 900
  & pwsh -NoProfile -File "$PSScriptRoot/vue-picker.ps1" -AppId $app.Id -Run $dir -File (Split-Path $path -Leaf)
  if ($LASTEXITCODE) { throw 'unable to select synthetic attachment' }
  if ($path -like '*oversize.txt') { $null=Find-Marker '不超过 16 MiB' }
  else { $null=Find-Marker (Split-Path $path -Leaf) 'Button' }
}

function Test-FileInput {
  Assert-Driver
  $big=[IO.File]::Create("$dir/oversize.txt")
  try { $big.SetLength(16MB+1) } finally { $big.Dispose() }
  Select-TestFile "$dir/oversize.txt"
  if (Get-ChildItem "$dir/data/blobs" -Recurse -File) {throw 'oversized file uploaded'}
  Write-Host 'PASS size limit'
  $token='TXT'+[guid]::NewGuid().ToString('N').Substring(0,7).ToUpperInvariant()
  $note="$dir/note.txt"
  Set-Content -LiteralPath $note -Encoding utf8NoBOM -Value "Reply only with $token and do not use tools."
  Select-TestFile $note
  if (@(Get-ChildItem "$dir/data/blobs" -Recurse -File).Count -ne 1) {throw 'missing upload'}
  $chip=Find-Marker 'note.txt' 'Button'
  $chip.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep -Milliseconds 800
  if ((Read-Controls | Where-Object { $_.Current.Name -like '*note.txt*' }) -or
      (Get-ChildItem "$dir/data/blobs" -Recurse -File)) {throw 'attachment not released'}
  Write-Host 'PASS remove'
  Select-TestFile $note
  Press-Button '发送'
  $null=Find-Control $token '' 75
  Wait-Editable
  Write-Host 'PASS attachment only'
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
  Select-TestFile "$dir/card.png"
  Set-Field '消息正文' 'For this and the next image, reply only with the six digits in that image. Do not use tools.'
  Press-Button '发送'
  $null=Find-Control $digits '' 75
  Wait-Editable
  Select-TestFile "$dir/only.png"
  Press-Button '发送'
  $null=Find-Control $other '' 75
  Wait-Editable
  Press-Button '返回列表'
  Press-Button $second
  $null=Find-Control $token
  $null=Find-Control $digits
  $null=Find-Control $other
  Write-Host 'PASS image and history'
}

function Get-TestThread([string]$mode) {
  $id=node --experimental-sqlite "$PSScriptRoot/vue-interaction-state.mjs" $dir $mode
  if ($LASTEXITCODE -or !$id) { throw 'test transcript mismatch' }
  $homeDir=if ($env:CODEX_HOME) { $env:CODEX_HOME } else { "$HOME/.codex" }
  $logs=@(Get-ChildItem -LiteralPath "$homeDir/sessions" -Recurse -File -Filter "*-$id.jsonl")
  if ($logs.Count -ne 1) { throw 'test thread missing' }
  return $logs[0].FullName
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

function Test-OneApproval {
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
  $file=Get-TestThread $Interaction
  $events=@(Read-TestEvents $file)
  $tools=@($events | Where-Object { $_.type -in 'function_call','custom_tool_call' })
  if ($Interaction -in 'Approval','RestartApproval') {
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
    $parts=@($events | Where-Object { $_.role -eq 'user' } | ForEach-Object { $_.content })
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
