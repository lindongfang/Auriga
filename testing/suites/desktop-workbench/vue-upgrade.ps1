<#
仅在 Windows 用 pwsh -NoProfile -File 运行。输入匹配的预制桌面与节点，不构建、不安装。
Upgrade 顺序为 d194c78e → 候选 → d194c78e → 同一候选。调用方核实受测提交与制品清单。
ExpectedHashes 为 JSON 对象，键为 BaselineDesktop、BaselineNode、CandidateDesktop、
CandidateNode、Driver。不执行旧版的模式省略 Baseline 两项。输出摘要供对照，不代替制品溯源。
生产程序可能按测试根保留独立 TPM 身份。系统文件选择器与真实驱动仅在独立测试环境运行。
真实驱动另需独立授权、预置专用 CodexHome、CodexPath 和模型，不能使用个人配置。
回退不兼容即停止，不覆盖或恢复任何数据。LocalGateway 可选，仅限隔离机上的 Lifecycle。
#>
param(
  [ValidateSet('ExternalPreview','ExternalRegister','ExternalSend','SharedApproval','SharedQueue','SharedQuestions','SharedChild','Empty','BlobSolid','BlobSolidCatalog','BlobVue','Receipts','Refresh','Handover','Concurrent','Compose','Queue','Frames','Maintenance','Compact','Latency','Acp','Config','Loop','Upgrade','Lifecycle','Workspace','Files','Approval','RestartApproval','Attachments','Paste','Resume')]
  [string]$Mode='Upgrade',
  [string]$BaselineDir, [string]$CandidateDir, [string]$MockPath, [string]$RunParent,
  [string]$ExpectedHashes, [switch]$IsolatedMachine, [switch]$LocalGateway, [switch]$WindowButtons, [switch]$SmokeExisting, [switch]$Overlap,
  [switch]$RealCodex, [string]$CodexPath, [string]$CodexHome, [string]$Model
)
if ($MyInvocation.InvocationName -eq '.') { throw '仅允许 pwsh -NoProfile -File' }
$ErrorActionPreference='Stop'
Set-StrictMode -Version 3
$script:phase='preflight'
$script:step='windows'
$script:hashes=@{}
$script:app=$null
$script:driverProcess=$null
$script:daemon=$null
$script:wire=$null
$useAcpFixture=$Mode -in 'Latency','Acp','Compact'
$blobWindow=$Mode -in 'BlobSolid','BlobSolidCatalog','BlobVue'

function Assert-PlainPath([string]$Path) {
  if ($Path -notmatch '^[a-zA-Z]:[\\/]' -or $Path.Substring(2).Contains(':')) { throw 'local path required' }
  $item=Get-Item -LiteralPath $Path -Force
  while ($item) {
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'links not allowed' }
    if ($item -is [IO.DirectoryInfo]) { $item=$item.Parent } else { $item=$item.Directory }
  }
}

function Register-Artifact([string]$Key,[string]$Path,[string]$CopyTo) {
  Assert-PlainPath $Path
  $hash=(Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
  if ($ExpectedHashes -and $expected[$Key] -ne $hash) { throw 'artifact digest mismatch' }
  $script:hashes[$Key]=$hash
  if ($CopyTo) {
    [IO.File]::Copy($Path,$CopyTo,$false)
    if ((Get-FileHash -LiteralPath $CopyTo).Hash -ne $hash) { throw 'copy mismatch' }
  }
  Write-Host "SHA256 $Key $hash"
}

function Assert-Artifact([string]$Key,[string]$Path) {
  Assert-PlainPath $Path
  if ((Get-FileHash -LiteralPath $Path).Hash -ne $script:hashes[$Key]) { throw 'artifact changed' }
}

function New-RunDirectory([string]$Name) {
  return (New-Item -ItemType Directory -Path (Join-Path $dir $Name)).FullName
}

function New-ProcessSpec([string]$File,[string[]]$Arguments) {
  $spec=[Diagnostics.ProcessStartInfo]::new($File)
  $spec.UseShellExecute=$false
  $spec.WorkingDirectory=$dir
  $spec.CreateNoWindow=$true
  $spec.WindowStyle='Hidden'
  $spec.RedirectStandardOutput=$true
  $spec.RedirectStandardError=$true
  $spec.Environment.Clear()
  foreach ($item in $childEnv.GetEnumerator()) { $spec.Environment[$item.Key]=$item.Value }
  foreach ($arg in $Arguments) { $spec.ArgumentList.Add($arg) }
  return $spec
}

function Invoke-FixtureProcess([string]$File,[string[]]$Arguments,[switch]$Capture,[int]$Timeout=45) {
  $process=[Diagnostics.Process]::Start((New-ProcessSpec $File $Arguments))
  try {
    $discard=$process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $output=if ($Capture) { $process.StandardOutput.ReadToEndAsync() }
            else { $process.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null) }
    if (!$process.WaitForExit(1000*$Timeout)) {
      $process.Kill()
      $null=$process.WaitForExit(5000)
      throw 'child timed out'
    }
    if (!$output.Wait(3000) -or !$discard.Wait(3000)) { throw 'child streams failed' }
    if ($process.ExitCode) {
      if ($Capture -and $output.Result -match '"position":"(vue-(?:interaction|upgrade|compose|maintenance|compact|files|latency|concurrent|acp|config|empty|shared|receipts|external)-state\.mjs:\d+:\d+)"') {
        Write-Host "TRACE assertion=$($Matches[1])"
      }
      if ($Mode -eq 'Config' -and $Capture -and
          $output.Result -match '"requestIds":(\[\[(?:[0-9,]|null){0,512}\],\[(?:[0-9,]|null){0,512}\]\])') {
        Write-Host "TRACE requestIds=$($Matches[1])"
      }
      if ($Mode -eq 'Acp' -and $Capture -and
          $output.Result -match '"acpCounts":(\[[0-9]{1,9}(?:,[0-9]{1,9}){0,19}\])') {
        Write-Host "TRACE acpCounts=$($Matches[1])"
      }
      throw 'child failed'
    }
    if ($Capture) { return $output.Result.TrimEnd() }
  } finally { $process.Dispose() }
}

function Invoke-State([string]$Script,[string[]]$Options) {
  $script:step='offline-state'
  $params=@('--experimental-sqlite',"$PSScriptRoot/vue-$Script-state.mjs",$dir)+$Options
  $result=Invoke-FixtureProcess $node $params -Capture
  if (!$result) { throw 'empty result' }
  return ConvertFrom-Json -InputObject $result
}

function Get-TestDaemon {
  $exe=Join-Path $bin 'auri.exe'
  $pattern='daemon\s+start\s+--foreground\s+--data-dir\s+"?'+[regex]::Escape($data)+'"?\s+--log-dir\s+"?'+[regex]::Escape($logs)+'"?\s*$'
  Get-CimInstance Win32_Process -Filter "Name='auri.exe'" | Where-Object {
    $_.ExecutablePath -eq $exe -and $_.CommandLine -match $pattern
  }
}

function Assert-TestDaemon {
  $hosts=@(Get-TestDaemon)
  if ($hosts.Count -ne 1) { throw 'expected one scoped node' }
  if (!$script:daemon) {
    if ($hosts[0].ParentProcessId -ne $app.Id) { throw 'unexpected daemon parent' }
    $script:daemon=Get-Process -Id $hosts[0].ProcessId
    $null=$script:daemon.Handle
  }
  if ($script:daemon.HasExited -or $script:daemon.Id -ne $hosts[0].ProcessId -or
      $script:daemon.Path -ne (Join-Path $bin 'auri.exe')) { throw 'node changed' }
}

function Get-TestDrivers {
  $leaf=Split-Path -Leaf $driver
  Get-CimInstance Win32_Process -Filter "Name='$leaf'" | Where-Object {
    $_.ExecutablePath -eq $driver -and $_.ParentProcessId -eq $script:daemon.Id
  }
}

function Assert-Driver {
  Assert-TestDaemon
  $found=@(Get-TestDrivers)
  $arguments=if ($useAcpFixture) { '\sacp\s*$' } else { 'app-server\s+--stdio\s*$' }
  if ($found.Count -ne 1 -or $found[0].CommandLine -notmatch $arguments) {
    $matching=@($found | Where-Object { $_.CommandLine -match $arguments }).Count
    Write-Host "TRACE unconfirmed driver count=$($found.Count) withExpectedArguments=$matching"
    throw 'unconfirmed driver'
  }
  if (!$script:driverProcess) {
    $script:driverProcess=Get-Process -Id $found[0].ProcessId
    $null=$script:driverProcess.Handle
  }
  if ($script:driverProcess.HasExited -or $script:driverProcess.Id -ne $found[0].ProcessId -or
      $script:driverProcess.Path -ne $driver) { throw 'driver changed' }
}

function Start-FixtureWindow {
  $script:step='desktop-launch'
  Assert-Artifact ($version+'Desktop') "$bin/auri-desktop.exe"
  Assert-Artifact ($version+'Node') "$bin/auri.exe"
  Assert-Artifact Driver $driver
  $spec=New-ProcessSpec "$bin/auri-desktop.exe" $cliArgs
  $script:app=[Diagnostics.Process]::Start($spec)
  $null=$app.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
  $null=$app.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
  $firstAction=if ($version -eq 'Baseline' -or $Mode -in 'BlobSolid','BlobSolidCatalog') { '新建' } else { '新建会话' }
  $null=Find-Control $firstAction 'Button' 60
  Assert-TestDaemon
}

function Stop-FixturePhase {
  $script:step='ordered-stop'
  $clean=$true
  try {
    if ($app -and !$app.HasExited) {
      if ($Mode -eq 'Attachments') { Invoke-TestPicker cancel }
      if (!$app.CloseMainWindow()) { $clean=$false }
      if (!$app.WaitForExit(2000)) {
        if (!$RealCodex -and @(Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭窗口' }).Count) {
          Press-Button '确认关闭'
        }
        if (!$app.WaitForExit(13000)) { $clean=$false }
      }
    }
  } catch { $clean=$false }
  try {
    if (@(Get-TestDaemon).Count) {
      Assert-TestDaemon
      Assert-Artifact ($version+'Node') "$bin/auri.exe"
      Invoke-FixtureProcess "$bin/auri.exe" (@('stop')+$cliArgs)
    }
    foreach ($process in @($script:daemon,$script:driverProcess,$app)) {
      if ($process -and !$process.WaitForExit(10000)) { $clean=$false }
    }
  } finally {
    # 只在失败清理时关闭本次实际持有句柄的进程，不能按进程名、旧 PID 或路径通配终止。
    foreach ($process in @($app,$script:daemon,$script:driverProcess)) {
      if ($process -and !$process.HasExited) {
        $clean=$false
        $process.Kill()
        $null=$process.WaitForExit(5000)
      }
    }
    if (!$clean -or @(Get-TestDaemon).Count -or ($script:daemon -and @(Get-TestDrivers).Count)) {
      throw 'ordered stop failed'
    }
  }
}

function Find-Marker([string]$Text,[string]$Kind='', [int]$Seconds=20) {
  $deadline=[DateTime]::UtcNow.AddSeconds($Seconds)
  do {
    Start-Sleep -Milliseconds 300
    $match=Read-Controls | Where-Object {
      ([string]$_.Current.Name).Contains($Text) -and $_.Current.IsEnabled -and
      (!$Kind -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$Kind")
    } | Select-Object -First 1
    if ($match) { return $match }
  } while ([DateTime]::UtcNow -lt $deadline)
  throw 'marker unavailable'
}

function Assert-Selected([string]$Name) {
  $control=Find-Control $Name 'Button'
  $toggle=$control.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
  if ($toggle.Current.ToggleState -ne 'On') { throw 'selection not restored' }
}

function Assert-Field([string]$Name,[string]$Expected) {
  $edit=Find-Control $Name 'Edit'
  if ($edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -ne $Expected) {
    throw 'field mismatch'
  }
}

function Open-Legacy {
  $button=Find-Marker $title 'Button'
  if ($button.Current.Name -like '*操作菜单*') { throw 'session not visible' }
  $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Control '提示词输入框' 'Edit'
}

function Get-LegacyWidth {
  # 旧版列宽按钮没有 aria-pressed，对照同一测试窗口实际输入框布局。
  Start-Sleep -Milliseconds 500
  $field=Find-Control '提示词输入框' 'Edit'
  $width=$field.Current.BoundingRectangle.Width
  if ($field.Current.IsOffscreen -or $width -le 0) { throw 'cannot measure width' }
  return $width
}

function Test-LegacyPhase {
  $script:step='legacy-window'
  $window=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
  if ($app.HasExited -or $window.Current.ProcessId -ne $app.Id) { throw 'legacy window identity mismatch' }
  $pattern=$window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
  if ($pattern.Current.CanMaximize) {
    $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Maximized)
  }
  $script:step='legacy-preferences'
  if ($phase -eq 'seed') {
    Press-Button '状态优先级视图'
    Assert-Selected '状态优先级视图'
    Press-Button '设置'
    Press-Button '外观与排版'
    Press-Button '720px'
    Press-Button '关闭设置中心'
    Press-Button '新建'
    Set-Field '会话标题（可选）' $title
    Set-Field '项目工作区路径' $workspace
    Press-Button 'Codex'
    Press-Button '创建项目会话'
    Open-Legacy
    $narrow=Get-LegacyWidth
    Press-Button '设置'
    Press-Button '外观与排版'
    Press-Button '920px'
    Press-Button '关闭设置中心'
    $script:legacyWidth=Get-LegacyWidth
    Write-Host "TRACE legacy composer small=$narrow large=$script:legacyWidth"
    if ($script:legacyWidth -le $narrow+10) { throw 'window too narrow to distinguish widths' }
    $script:step='legacy-send'
    Set-Field '提示词输入框' $marker
    Assert-Driver
    Press-Button '发送'
  } else {
    Assert-Selected '状态优先级视图'
    $null=Find-Marker $second 'Button'
    Press-Button '新建'
    Assert-Field '项目工作区路径' $workspace
    Press-Button '取消'
    Open-Legacy
    if ([Math]::Abs((Get-LegacyWidth)-$script:legacyWidth) -gt 2) { throw 'old reading width changed' }
  }
  $script:step='legacy-history'
  $null=Find-Marker 'ok-pid='
}

function Test-RecentFolder([string]$Expected) {
  $summary=Find-Control '最近工作目录'
  $summary.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  $null=Find-Control $Expected 'Button'
  $controls=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name -in @($workspace,$otherFolder)
  })
  if (!$controls.Count -or $controls[0].Current.Name -ne $Expected -or
      @($controls | Where-Object { $_.Current.Name -eq $Expected }).Count -ne 1) { throw 'missing recent folder' }
  $controls[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Assert-Field '工作目录' $Expected
}

function Test-CandidatePreferences {
  $script:step='candidate-preferences'
  $upgrade=$phase -eq 'upgrade'
  Assert-Selected $(if ($upgrade) { '会话' } else { '目录' })
  if ($upgrade) { Press-Button '目录' }
  Press-Button '设置'
  Press-Button '外观'
  Assert-Selected $(if ($upgrade) { '920 px' } else { '720 px' })
  if ($upgrade) { Press-Button '720 px' }
  Press-Button '关闭设置'
  Press-Button '新建会话'
  Test-RecentFolder $(if ($upgrade) { $workspace } else { $otherFolder })
  Press-Button '取消'
  $script:step='candidate-history'
  $entry=Find-Control $title 'Button'
  $watch=[Diagnostics.Stopwatch]::StartNew()
  $entry.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  do {
    $found=Read-Controls | Where-Object {
      $_.Current.Name -like '*ok-pid=*' -and !$_.Current.IsOffscreen
    } | Select-Object -First 1
    if ($found) { break }
    Start-Sleep -Milliseconds 50
  } while ($watch.Elapsed.TotalSeconds -lt 20)
  if (!$found) { throw 'legacy history unavailable' }
  Write-Host "PASS $phase visible history $($watch.ElapsedMilliseconds) ms"
  Press-Button '返回列表'
}

function New-CandidateSession {
  $script:step='create-session'
  Press-Button '新建会话'
  Press-Button $(if ($useAcpFixture) { 'Antigravity' } else { 'Codex' })
  Set-Field '工作目录' $(if ($phase -eq 'upgrade') { $otherFolder } else { $workspace })
  Set-Field '会话标题' $second
  if ($Mode -eq 'Lifecycle') { Test-WorkspacePicker }
  if ($Mode -eq 'Workspace' -and !$RealCodex) {
    Set-TestCheckbox '使用独立工作树'
    Set-Field '新分支' 'codex/check'
  }
  if ($RealCodex) {
    $summary=Find-Marker '运行配置'
    $summary.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Press-Button $Model
    Assert-Selected $Model
  }
  Press-Button '确认新建会话'
}

function Test-CandidatePhase {
  if ($Mode -eq 'Receipts') { Test-ReceiptWindows; return }
  if ($blobWindow) { Test-MainBlob; return }
  if ($Mode -eq 'Empty') { Test-EmptyCandidate; return }
  if ($Mode -eq 'Acp') { Test-VueAcp; return }
  if ($Mode -eq 'Compact') { Test-VueCompact; return }
  if ($Mode -eq 'Config') { Test-VueConfig; return }
  if ($Mode -eq 'Upgrade') { Test-CandidatePreferences }
  if ($phase -notin 'resume','repeat') { New-CandidateSession }
  $script:step='open-session'
  $null=Find-Control $second 'Button' 60
  Press-Button $second
  if ($phase -notin 'resume','repeat') { $null=Find-Control '暂无历史消息' }
  if ($Mode -in 'ExternalPreview','ExternalRegister','ExternalSend') { Test-ExternalWindow; return }
  if ($Mode -in 'SharedApproval','SharedQueue','SharedQuestions','SharedChild') { Test-SharedWindows; return }
  switch ($Mode) {
    'Workspace' {
      if ($RealCodex) { Test-InlineReview } else { Test-ManagedWorkspace }
    }
    'Lifecycle' { Test-WindowLifecycle }
    'Loop' { Test-NativeLoop }
    'Files' { Test-VueFiles }
    'Refresh' { Test-Refresh }
    'Concurrent' { Test-Refresh -Concurrent -Handover:$Overlap }
    'Handover' { Test-Refresh -Handover }
    'Compose' { Test-VueCompose }
    'Queue' { Test-VueCompose }
    'Frames' { Test-VueFrames }
    'Latency' { Test-VueLatency }
    'Maintenance' { Test-VueMaintenance }
    'Upgrade' {
      $script:step='candidate-turn'
      if ($phase -eq 'upgrade') {
        # 现行驱动在实际首轮才会绑定原生会话。用候选写入一轮，供旧版和再次升级回读。
        Set-Field '消息正文' 'CandidateRound'
        Assert-Driver
        Press-Button '发送'
      }
      $null=Find-Marker 'CandidateRound'
      $null=Find-Marker 'ok-pid='
      if ($phase -eq 'upgrade') { Wait-Editable }
    }
    default { Test-Interaction }
  }
}

function Invoke-Phase([string]$Name,[string]$version) {
  $script:phase=$Name
  $bin=Join-Path $dir "bin/$version"
  $script:app=$null
  $script:driverProcess=$null
  $script:daemon=$null
  Write-Host "BEGIN $Name $version"
  try {
    Start-FixtureWindow
    if ($version -eq 'Baseline') { Test-LegacyPhase } else { Test-CandidatePhase }
  } catch {
    $where=[IO.Path]::GetFileName($_.InvocationInfo.ScriptName)
    Write-Host "TRACE failed phase=$script:phase step=$script:step file=$where line=$($_.InvocationInfo.ScriptLineNumber)"
    throw
  } finally {
    $savedStep=$script:step
    Stop-FixturePhase
    $script:step=$savedStep
  }
}

function Test-VersionSequence {
  $backup=Join-Path $dir 'control.aurigabk'
  foreach ($name in 'seed','upgrade','rollback','repeat') {
    $version=if ($name -in 'seed','rollback') { 'Baseline' } else { 'Candidate' }
    $cli=Join-Path $dir "bin/$version/auri.exe"
    if ($name -ne 'seed') {
      $script:step='preflight-backup'
      Assert-Artifact ($version+'Node') $cli
      if ((Get-FileHash -LiteralPath $backup).Hash -ne $backupHash) { throw 'backup changed' }
      Invoke-FixtureProcess $cli (@('backup','verify','--input',$backup)+$cliArgs)
    }
    Invoke-Phase $name $version
    $state=Invoke-State upgrade @($name)
    if ($SmokeExisting -and $name -in 'seed','upgrade') {
      Measure-ExistingRoot $version
      $after=Invoke-State upgrade @($name)
      if ($after.node -ne $state.node -or $after.archive -ne $state.archive) { throw 'history changed after restart' }
    }
    if ($name -eq 'seed') {
      $seed=$state
      $script:step='create-and-verify-backup'
      Invoke-FixtureProcess $cli (@('backup','create','--output',$backup)+$cliArgs)
      Invoke-FixtureProcess $cli (@('backup','verify','--input',$backup)+$cliArgs)
      $backupHash=(Get-FileHash -LiteralPath $backup).Hash
      Save-OfflineSnapshot
    }
    if ($name -eq 'upgrade') { $archive=$state.archive }
    if ($state.node -ne $seed.node -or $state.legacy -ne $seed.legacy -or
        ($name -ne 'seed' -and $archive -ne $state.archive)) { throw 'node, sessions or history changed' }
    Write-Host "PASS $name UI, identity, history and backup, events=$($state.count)"
  }
}

function Copy-SnapshotFile([IO.FileInfo]$File,[string]$Target) {
  Assert-PlainPath $File.FullName
  [IO.File]::Copy($File.FullName,$Target,$false)
  if ((Get-FileHash -LiteralPath $File.FullName).Hash -ne (Get-FileHash -LiteralPath $Target).Hash) {
    throw 'snapshot mismatch'
  }
}

function Save-OfflineSnapshot {
  # CLI 备份只覆盖控制库。关停后单留展示库、对象和本次 WebView 的本机偏好，不复制密钥。
  $script:step='offline-snapshot'
  $snapshot=New-RunDirectory 'snapshot'
  Copy-SnapshotFile (Get-Item -LiteralPath "$data/transcript.db") "$snapshot/transcript.db"
  if (Test-Path -LiteralPath "$data/transcript.db-wal") {
    Copy-SnapshotFile (Get-Item -LiteralPath "$data/transcript.db-wal") "$snapshot/transcript.db-wal"
  }
  $prefs=Get-ChildItem -LiteralPath "$data/webview-profile" -Recurse -Directory -Filter leveldb -Force |
    Where-Object { $_.Parent.Name -eq 'Local Storage' }
  if (@($prefs).Count -ne 1) { throw 'preference store unavailable' }
  foreach ($folder in @($prefs.FullName,"$data/blobs")) {
    if (!(Test-Path -LiteralPath $folder -PathType Container)) { continue }
    Assert-PlainPath $folder
    foreach ($file in (Get-ChildItem -LiteralPath $folder -File -Force -Recurse)) {
      $relative=[IO.Path]::GetRelativePath($data,$file.FullName)
      $target=Join-Path $snapshot $relative
      $null=[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
      Copy-SnapshotFile $file $target
    }
  }
}

try {
  if (!$IsWindows -or $PSVersionTable.PSVersion.Major -lt 7 -or ![Environment]::UserInteractive) {
    throw 'requires Windows interactive pwsh'
  }
  Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
  . "$PSScriptRoot/vue-native-controls.ps1"
  if ($Mode -eq 'Empty' -or $blobWindow) { . "$PSScriptRoot/vue-empty.ps1" }
  if ($blobWindow) { . "$PSScriptRoot/vue-blob.ps1" }
  if ($Mode -in 'ExternalPreview','ExternalRegister','ExternalSend') { . "$PSScriptRoot/vue-external.ps1" }
  . "$PSScriptRoot/vue-lifecycle.ps1"
  . "$PSScriptRoot/vue-native-loop.ps1"
  . "$PSScriptRoot/vue-workspace.ps1"
  if ($Mode -eq 'Files') { . "$PSScriptRoot/vue-files.ps1" }
  . "$PSScriptRoot/vue-interaction.ps1"
  if ($Mode -in 'Compose','Queue','SharedApproval','SharedQueue','SharedQuestions','SharedChild') { . "$PSScriptRoot/vue-compose.ps1" }
  if ($Mode -in 'SharedApproval','SharedQueue','SharedQuestions','SharedChild') { . "$PSScriptRoot/vue-shared.ps1" }
  if ($Mode -eq 'Frames') { . "$PSScriptRoot/vue-frames.ps1" }
  if ($Mode -eq 'Concurrent') { . "$PSScriptRoot/vue-concurrent.ps1" }
  if ($Mode -in 'Acp','Compact') { . "$PSScriptRoot/vue-acp.ps1" }
  if ($Mode -in 'Config','Receipts') { . "$PSScriptRoot/vue-config.ps1" }
  if ($Mode -eq 'Receipts') { . "$PSScriptRoot/vue-receipts.ps1" }
  if ($Mode -eq 'Latency') { . "$PSScriptRoot/vue-latency.ps1" }
  if ($Mode -in 'Maintenance','Compact') { . "$PSScriptRoot/vue-maintenance.ps1" }
  if ($Mode -eq 'Compact') { . "$PSScriptRoot/vue-compact.ps1" }
  if (!('CiObjectOwner' -as [type])) { . "$PSScriptRoot/../../ci/windows-owner.ps1" }
  . "$PSScriptRoot/../../ci/windows/private-root.ps1"
  if ($Overlap -and $Mode -ne 'Concurrent') { throw 'overlap requires concurrent mode' }
  if ($SmokeExisting) {
    if ($Mode -ne 'Upgrade' -or $RealCodex) { throw 'existing smoke requires controlled upgrade' }
    . "$PSScriptRoot/../../ci/windows/desktop-observation.ps1"
    . "$PSScriptRoot/vue-existing.ps1"
  }
  $script:step='isolated-test-root'
  Assert-PlainPath $RunParent
  $RunParent=(Get-Item -LiteralPath $RunParent).FullName
  if (!(Test-Path -LiteralPath $RunParent -PathType Container) -or $RunParent -eq [IO.Path]::GetPathRoot($RunParent)) {
    throw 'dedicated test root required'
  }
  $script:step='driver-options'
  if ($Mode -eq 'Receipts' -and !$ExpectedHashes) { throw 'receipt checks require verified artifacts' }
  if ($blobWindow -and !$ExpectedHashes) { throw 'main blob checks require verified artifacts' }
  if ($Mode -eq 'Compact' -and !$ExpectedHashes) { throw 'compact requires verified artifacts' }
  if ($WindowButtons -and ($Mode -ne 'Lifecycle' -or $RealCodex)) { throw 'window checks need a controlled lifecycle' }
  if ($LocalGateway -and ($Mode -ne 'Lifecycle' -or !$IsolatedMachine)) { throw 'gateway needs isolated lifecycle' }
  if ($Mode -eq 'Attachments' -and !$IsolatedMachine) { throw 'system picker requires isolated Windows account' }
  if ($RealCodex) {
    if (!$IsolatedMachine -or !$ExpectedHashes -or !$Model -or $MockPath -or $Mode -notin 'Workspace','Attachments','Approval','RestartApproval','Resume') {
      throw 'real engine requires separate isolated test authorization'
    }
    foreach ($path in $CodexPath,$CodexHome) {
      Assert-PlainPath $path
      if (!([IO.Path]::GetFullPath($path)).StartsWith($RunParent+'\',[StringComparison]::OrdinalIgnoreCase)) {
        throw 'real fixture outside dedicated test root'
      }
    }
    if ((Split-Path -Leaf $CodexPath) -ne 'codex.exe' -or !(Test-Path -LiteralPath $CodexHome -PathType Container) -or
        (Test-Path -LiteralPath "$CodexHome/sessions")) { throw 'fresh isolated driver home required' }
  } elseif ($useAcpFixture) {
    if ($CodexPath -or $CodexHome -or $Model -or $MockPath -notmatch '[\\/]mock_acp_harness(?:-[0-9a-f]+)?\.exe$') {
      throw 'mock_acp_harness required'
    }
  } elseif ($Mode -eq 'Resume' -or $CodexPath -or $CodexHome -or $Model -or
           $MockPath -notmatch '[\\/]mock_codex_app_server(?:-[0-9a-f]+)?\.exe$') {
    throw 'mock_codex_app_server required'
  }
  $node=(Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
  $git=Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($Mode -eq 'Files' -and !$ExpectedHashes) { throw 'file checks require verified artifacts' }
  if (!$git -and $Mode -in 'Workspace','Files') { throw 'git required for workspace fixture' }
  $script:step='fresh-root'
  $runName='vi-'+[Guid]::NewGuid().ToString('N').Substring(0,16)
  $dir=Join-Path $RunParent $runName
  New-AurigaTestRoot $dir
  Write-Host "RUN $runName $Mode"
  $data=New-RunDirectory data
  $logs=New-RunDirectory logs
  $workspace=New-RunDirectory workspace
  $cliArgs=@('--data-dir',$data,'--log-dir',$logs)
  $title='LegacyCheck'
  $second='VueCheck'
  $marker='HistoryCheck'
  $script:step='input-artifacts'
  $expected=if ($ExpectedHashes) { ConvertFrom-Json -InputObject $ExpectedHashes -AsHashtable } else { @{} }
  $pairs=@{Candidate=$CandidateDir}
  if ($Mode -eq 'Upgrade') { $pairs.Baseline=$BaselineDir }
  foreach ($key in $pairs.Keys) {
    $source=$pairs[$key]
    Assert-PlainPath $source
    $dest=New-RunDirectory "bin/$key"
    Register-Artifact ($key+'Desktop') "$source/auri-desktop.exe" "$dest/auri-desktop.exe"
    Register-Artifact ($key+'Node') "$source/auri.exe" "$dest/auri.exe"
  }
  if ($Mode -eq 'Upgrade' -and $script:hashes.BaselineDesktop -eq $script:hashes.CandidateDesktop) {
    throw 'old and candidate desktop are identical'
  }
  $childEnv=@{}
  foreach ($key in 'SystemRoot','SystemDrive','windir','ComSpec','ProgramFiles','ProgramFiles(x86)','ProgramW6432',
                   'ProgramData','NUMBER_OF_PROCESSORS','PROCESSOR_ARCHITECTURE','PATHEXT') {
    $value=[Environment]::GetEnvironmentVariable($key)
    if ($value) { $childEnv[$key]=$value }
  }
  $childEnv.PATH="$env:SystemRoot\System32;$env:SystemRoot;$PSHOME"
  if ($git) {
    $git=$git.Source
    $childEnv.PATH+=';'+(Split-Path -Parent $git)
  }
  $childEnv.HOME=New-RunDirectory profile
  $childEnv.USERPROFILE=$childEnv.HOME
  $childEnv.APPDATA=New-RunDirectory 'profile/Roaming'
  $childEnv.LOCALAPPDATA=New-RunDirectory 'profile/Local'
  $childEnv.TEMP=New-RunDirectory tmp
  $childEnv.TMP=$childEnv.TEMP
  $childEnv.WEBVIEW2_USER_DATA_FOLDER=Join-Path $data 'webview-profile'
  $childEnv.GIT_CONFIG_NOSYSTEM='1'
  $childEnv.GIT_CONFIG_GLOBAL=Join-Path $dir 'gitconfig'
  $childEnv.GIT_TERMINAL_PROMPT='0'
  $childEnv.GIT_CEILING_DIRECTORIES=$dir
  if ($RealCodex) {
    $driver=(Get-Item -LiteralPath $CodexPath).FullName
    Register-Artifact Driver $driver ''
    $childEnv.CODEX_HOME=(Get-Item -LiteralPath $CodexHome).FullName
    $sourceKind='isolated'
  } elseif ($useAcpFixture) {
    $driver=Join-Path $dir 'bin/mock_acp_harness.exe'
    Register-Artifact Driver $MockPath $driver
    $config=Join-Path $data 'harness-config.json'
    if (Test-Path -LiteralPath $config) { throw 'setup requires empty root' }
    $entries=@{
      agy=@{enabled=$true;source='declarative_acp';customProgram=$driver}
      codex=@{enabled=$false}
      pi=@{enabled=$false}
    }
    [IO.File]::WriteAllText($config,(@{version=1;entries=$entries}|ConvertTo-Json -Depth 5 -Compress))
    if ($Mode -eq 'Latency') {
      $childEnv.AURIGA_MOCK_COUNTERS_FILE=Join-Path $dir 'latency-counters.log'
      $childEnv.AURIGA_MOCK_COUNT_DISPATCH='1'
      $childEnv.MOCK_ACP_SPAWN_COUNT_FILE=Join-Path $dir 'latency-spawn.log'
    }
    $sourceKind='mock'
  } else {
    $driver=Join-Path $dir 'bin/mock_codex_app_server.exe'
    Register-Artifact Driver $MockPath $driver
    $childEnv.CODEX_HOME=New-RunDirectory codex
    $childEnv.AURIGA_HOST_TEST_MOCK_CODEX='1'
    $childEnv.AURIGA_MOCK_CODEX_MODE=if ($Mode -in 'Loop','Refresh','Handover','Concurrent','Compose','Queue','Maintenance','Lifecycle','Approval','RestartApproval','SharedApproval','SharedQueue') {
      'approval_suspend'
    } elseif ($Mode -eq 'SharedQuestions') { 'elicit_happy'
    } elseif ($Mode -eq 'SharedChild') { 'subagent_diagnostics'
    } elseif ($Mode -eq 'Frames') {
      $childEnv.AURIGA_BROWSER_GATE=New-RunDirectory 'frames'
      'browser_transcript'
    } else { 'normal' }
    if ($Mode -eq 'Receipts') { $childEnv.AURIGA_MOCK_CODEX_MODE='b03_caps' }
    if ($Mode -in 'Upgrade','Receipts') {
      $childEnv.AURIGA_MOCK_CODEX_THREAD_SEQ_FILE=Join-Path $dir 'sequence'
    } else {
      $script:wire=Join-Path $dir 'mock.jsonl'
      $childEnv.AURIGA_MOCK_CODEX_LOG=$script:wire
    }
    $sourceKind='mock'
  }
  if (!$useAcpFixture) { $childEnv.AURIGA_CODEX_APP_SERVER_CMD=$driver }
  if ($Mode -eq 'Acp') { Initialize-VueAcp }
  if ($Mode -eq 'Concurrent') { Initialize-VueConcurrent }
  $script:step='node-sqlite'
  Invoke-FixtureProcess $node @('--experimental-sqlite','-e',"require('node:sqlite')")
  if ($Mode -eq 'Workspace' -and !$RealCodex) { Initialize-WorkspaceFixture }
  if ($Mode -eq 'Empty' -or $blobWindow) {
    if (@(Get-ChildItem -LiteralPath $data,$logs -Force).Count) { throw 'empty roots required' }
    $childEnv.AURIGA_MOCK_CODEX_PID_FILE=Join-Path $dir 'driver.pid'
    Invoke-Phase $Mode Candidate
    if (!$script:daemon.HasExited -or $script:daemon.ExitCode -ne 0) { throw 'node did not stop cleanly' }
    $result=Invoke-State empty @($Mode)
    if ($result.empty -ne $true) { throw 'missing empty state evidence' }
    if ($blobWindow) {
      if ($result.cleaned -ne $true) { throw 'missing blob cleanup evidence' }
      if ($Mode -eq 'BlobSolidCatalog') {
        if (!$result.catalog -or $result.catalog -ne $script:catalogPid) { throw 'catalog receipt missing' }
        Write-Host 'PASS BlobSolidCatalog one initial model listing, no additional requests, sessions, transcripts, leases or remaining files'
      } else { Write-Host "PASS $Mode explicit stop, no controlled driver, sessions, transcripts, leases or remaining files" }
    } else { Write-Host 'PASS VSMS-008 explicit stop, no controlled driver, sessions, transcripts or blobs' }
  } elseif ($Mode -eq 'Upgrade') {
    $otherFolder=New-RunDirectory additional
    Test-VersionSequence
  } elseif ($Mode -in 'ExternalPreview','ExternalRegister','ExternalSend') {
    Invoke-Phase $Mode Candidate
    $proof=Invoke-State external @($Mode)
    Write-Host "PASS $Mode sessions=$($proof.sessions) pages=$($proof.pages) previews=$($proof.previews) resumed=$($proof.resumed) turns=$($proof.turns)"
  } elseif ($Mode -in 'SharedApproval','SharedQueue','SharedQuestions','SharedChild') {
    Invoke-Phase $Mode Candidate
    $null=Invoke-State shared @($Mode,$script:choice)
    Write-Host "PASS $Mode real two-window verdict, persisted history and single delivery"
  } elseif ($Mode -in 'Compose','Queue') {
    Invoke-Phase $Mode Candidate
    $null=Invoke-State compose @($Mode,'mock')
    Write-Host "PASS $Mode stored state and driver delivery"
  } elseif ($Mode -eq 'Receipts') {
    Invoke-ReceiptSequence
  } elseif ($Mode -eq 'Config') {
    Invoke-VueConfigSequence
  } elseif ($Mode -eq 'Acp') {
    Invoke-VueAcpSequence
  } elseif ($Mode -eq 'Compact') {
    Invoke-VueCompactSequence
  } elseif ($Mode -eq 'Latency') {
    Invoke-Phase latency Candidate
    $null=Invoke-State latency @('latency')
    Write-Host 'PASS latency and offline ACP delivery'
  } elseif ($Mode -eq 'Frames') {
    Invoke-Phase frames Candidate
  } elseif ($Mode -eq 'Maintenance') {
    Invoke-Phase maintenance Candidate
    $null=Invoke-State maintenance @('maintenance')
    Write-Host 'PASS maintenance state and persisted controls'
  } elseif ($Mode -eq 'Concurrent') {
    Invoke-Phase parallel Candidate
    $null=Invoke-State concurrent @('parallel')
    Write-Host 'PASS parallel streams, single delivery and complete offline history'
  } elseif ($Mode -in 'Refresh','Handover') {
    Invoke-Phase $Mode Candidate
    $null=Invoke-State interaction @('Refresh','mock')
    Write-Host 'PASS one turn, one approval, no resend'
  } elseif ($Mode -eq 'Loop') {
    Set-Content -LiteralPath "$workspace/demo.ts" -Value 'export const synthetic = 1;' -Encoding utf8NoBOM
    Set-Content -LiteralPath "$workspace/large.ts" -Value (("export const synthetic = '验证';"+[Environment]::NewLine) * 8000) -Encoding utf8NoBOM
    Invoke-Phase loop Candidate
    $null=Invoke-State interaction @('Loop','mock')
    Write-Host 'PASS two turns, exact input, approval and interrupt, offline state'
  } elseif ($Mode -eq 'Lifecycle') {
    Invoke-Phase lifecycle Candidate
    $null=Invoke-State interaction @('Lifecycle','mock')
  } elseif ($Mode -eq 'Files') {
    Initialize-FileRepository
    Invoke-Phase files Candidate
    Assert-FileRepository
    $proof=Invoke-State files @('mock')
    if ($proof.turns -ne 1 -or $proof.patches -ne 1) { throw 'missing offline file evidence' }
    Write-Host 'PASS files read only, one persisted patch, one explicit delivery'
  } elseif ($Mode -eq 'Workspace') {
    Invoke-Phase workspace Candidate
    if ($RealCodex) { Assert-NativeReview }
    else { $null=Invoke-State upgrade @('workspace') }
  } else {
    Test-InteractionSequence
  }
  Write-Host "PASS $Mode driver=$sourceKind"
} catch {
  $status=if ($script:phase -eq 'preflight') { 'NOT-RUN' } else { 'FAIL' }
  $trace=[regex]::Matches($_.ScriptStackTrace,'(vue-[a-z-]+\.ps1)[^\d\r\n]+(\d+)') | ForEach-Object {
    $_.Groups[1].Value+'@'+$_.Groups[2].Value
  }
  $category=$_.Exception.GetBaseException().GetType().Name
  [Console]::Error.WriteLine("$status $Mode phase=$script:phase step=$script:step error=$category trace=$($trace -join ',')")
  if ($status -eq 'NOT-RUN') { exit 2 }
  exit 1
} finally {
  if ($script:wire -and (Test-Path -LiteralPath $script:wire -PathType Leaf)) {
    Assert-PlainPath $script:wire
    Remove-Item -LiteralPath $script:wire -ErrorAction Stop
  }
}
