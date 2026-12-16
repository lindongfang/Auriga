# 与待审批的受控 Codex 并行使用声明式 ACP。只对本次新建的私有目录生效。
function Initialize-VueConcurrent {
  $script:otherTitle='Concurrent'
  $script:otherDriver=Join-Path $dir 'bin/vue-concurrent-acp.mjs'
  $script:otherPid=0
  $script:priorChunk=0
  $script:doneMarker=Join-Path $dir 'complete-stream'
  $script:counter=Join-Path $dir 'concurrent-progress.jsonl'
  Register-Artifact CounterProgram $node ''
  Register-Artifact CounterFixture "$PSScriptRoot/vue-concurrent-acp.mjs" $otherDriver
  if ($childEnv.AURIGA_CODEX_APP_SERVER_CMD -ne $driver -or $sourceKind -ne 'mock') { throw 'mock expected' }
  $entries=@{
    ivw=@{enabled=$true;source='declarative_acp';displayName='IVW Stream';customProgram=$node;customArgs=@($otherDriver)}
    codex=@{enabled=$true;source='builtin_plugin'}
    agy=@{enabled=$false}
    pi=@{enabled=$false}
  }
  $config=Join-Path $data 'harness-config.json'
  if (Test-Path -LiteralPath $config) { throw 'dedicated setup required' }
  [IO.File]::WriteAllText($config,(@{version=1;entries=$entries}|ConvertTo-Json -Depth 6 -Compress))
}

function Start-VueConcurrent {
  $script:step='parallel-create'
  Press-Button '返回列表'
  Press-Button '新建会话'
  Press-Button 'IVW Stream'
  Set-Field '工作目录' $workspace
  Set-Field '会话标题' $otherTitle
  Press-Button '确认新建会话'
  Press-Button $otherTitle
  $null=Find-Control '暂无历史消息'
  $script:step='parallel-send'
  Assert-Artifact CounterProgram $node
  Assert-Artifact CounterFixture $otherDriver
  Set-Field '消息正文' 'concurrent check'
  Press-Button '发送'
  $null=Find-Marker '0001|' 'Text' 30
}

function Confirm-VueConcurrent([int]$Page) {
  $script:step="parallel-progress-$Page"
  Assert-PlainPath $counter
  $last=@(Get-Content -LiteralPath $counter -Encoding utf8 | Where-Object { $_ -match '^\{.+\}$' })[-1] | ConvertFrom-Json
  if (!$last -or $last.state -cne 'stream' -or $last.accepted -ne 1 -or $last.chunks -le $script:priorChunk) {
    throw 'no fresh output'
  }
  $script:priorChunk=$last.chunks
  if (!$script:otherPid) { $script:otherPid=$last.pid }
  $owner=Get-CimInstance Win32_Process -Filter "ProcessId=$script:otherPid"
  if ($last.pid -ne $script:otherPid -or $owner.ExecutablePath -ne $node -or
      $owner.ParentProcessId -ne $script:daemon.Id -or !$owner.CommandLine.Contains($otherDriver)) {
    throw 'stream driver changed'
  }
  if ($Page) { Press-Button $otherTitle }
  $null=Find-Marker ("{0:D4}|" -f $script:priorChunk) 'Text' 20
  $null=Find-Control '停止' 'Button'
  Write-Host "TRACE parallel page=$Page chunks=$script:priorChunk driver=$script:otherPid"
  Press-Button '返回列表'
  Press-Button $second
}

function Complete-VueConcurrent {
  $script:step='parallel-finish'
  Assert-PlainPath $dir
  [IO.File]::Open($doneMarker,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write).Dispose()
  Press-Button '返回列表'
  Press-Button $otherTitle
  Wait-Editable
  $last=Get-Content -LiteralPath $counter -Encoding utf8 -Tail 1 | ConvertFrom-Json
  if ($last.state -cne 'done' -or $last.chunks -le $script:priorChunk -or $last.pid -ne $script:otherPid) {
    throw 'stream did not finish'
  }
  $null=Find-Marker ("{0:D4}|" -f $last.chunks) 'Text'
  Assert-Driver
  Write-Host "PASS parallel terminal chunks=$($last.chunks)"
}
