param([switch]$RealCodex, [string]$Model, [switch]$Lifecycle, [switch]$WorkspaceCheck,
      [ValidatePattern('^[0-9a-fA-F]{64}$')][string]$StandaloneDesktopHash,
      [ValidateSet('Approval','RestartApproval','Attachments')][string]$Interaction)
$ErrorActionPreference='Stop'
if (!$IsWindows -or $MyInvocation.InvocationName -eq '.') { throw '请在 Windows 上使用 pwsh -File 独立运行' }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Set-Location (Join-Path $PSScriptRoot '../../..')
. "$PSScriptRoot/vue-native-controls.ps1"
if ($StandaloneDesktopHash) {
  if ($RealCodex -or $Model -or $Interaction -or $Lifecycle -or $WorkspaceCheck) {
    throw '单入口制品只用于模拟驱动的四阶段升级回退'
  }
  $release='testing/runs/vue-native-loop/target/release'
  if ((Get-FileHash "$release/auri-desktop.exe").Hash -ne $StandaloneDesktopHash) {
    throw '单入口 Release 桌面制品与受测版本不符'
  }
}
if ($WorkspaceCheck) {
  if ($Lifecycle -or $Interaction -or ($RealCodex -and !$Model) -or (!$RealCodex -and $Model)) {
    throw '工作区验收单独运行，真实审查须指定获准模型'
  }
  . "$PSScriptRoot/vue-workspace.ps1"
  if ($RealCodex) { . "$PSScriptRoot/vue-interaction.ps1" }
}
if ($Lifecycle) {
  if ($RealCodex -or $Interaction -or $Model) { throw '关窗验收仅使用隔离模拟驱动' }
  . "$PSScriptRoot/vue-lifecycle.ps1"
}
if ($Interaction) {
  if (!$RealCodex -or !$Model) { throw '交互验收需指定真实驱动与获准模型' }
  . "$PSScriptRoot/vue-interaction.ps1"
}
$relative="testing/runs/vue-upgrade-check/check-$(New-Guid)"
$dir=(New-Item -ItemType Directory -Path $relative).FullName
$root=$dir
$baseline='1bba6602b9892d7f8780f807bef446611061b2b6'
$versions=@('vue')
if (!$RealCodex -and !$Lifecycle -and !$WorkspaceCheck) {
  $null=New-Item -ItemType Directory "$root/old"
  git archive --format=tar -o "$root/old.tar" $baseline -- clients package.json Cargo.toml Cargo.lock crates patches
  if ($LASTEXITCODE) { throw '旧版导出失败' }
  tar -xf "$root/old.tar" -C "$root/old"
  if ($LASTEXITCODE) { throw '旧版解包失败' }
  npm --prefix "$root/old/clients" ci --offline --no-audit --no-fund *> "$root/install.log"
  if ($LASTEXITCODE) { throw '旧版锁定依赖离线安装失败' }
  npm --prefix "$root/old/clients" run build *> "$root/solid.log"
  if ($LASTEXITCODE) { throw '旧版构建失败' }
  $versions=@('old','vue')
}
if (!$StandaloneDesktopHash) {
  npm --prefix clients run build:candidate *> "$root/vue.log"
  if ($LASTEXITCODE) { throw 'Vue 构建失败' }
}
foreach ($version in $versions) {
  if ($version -eq 'vue' -and $StandaloneDesktopHash) {
    $dest=New-Item -ItemType Directory "$root/bin/vue"
    Copy-Item -LiteralPath "$release/auri.exe","$release/auri-desktop.exe" -Destination $dest
    Copy-Item -Path "$root/bin/old/mock_codex_app_server-*.exe" -Destination $dest
    if ((Get-FileHash "$dest/auri-desktop.exe").Hash -ne $StandaloneDesktopHash) { throw '复制后制品不匹配' }
    Write-Host "vue desktop sha256 $StandaloneDesktopHash"
    Write-Host "vue cli sha256 $((Get-FileHash "$dest/auri.exe").Hash)"
    continue
  }
  if ($version -eq 'old') {
    $manifest="$root/old/Cargo.toml"
    $target="testing/runs/vue-upgrade-check/target-$baseline"
    $dist='../../clients/apps/desktop-workbench/dist/web'
  } else {
    $manifest='Cargo.toml'
    $target='testing/runs/vue-native-loop/target'
    $dist='../../clients/apps/desktop-workbench/dist/vue-candidate'
  }
  $env:TAURI_CONFIG=ConvertTo-Json -Compress @{build=@{frontendDist=$dist}}
  $packages=if ($version -eq "old") { @("-p","auriga-host","--features","desktop-shell") } else { @("-p","auriga-node","-p","auriga-desktop") }
  $mock=@(cargo build --manifest-path $manifest --locked @packages --bin auri --bin auri-desktop `
      --test mock_codex_app_server --target-dir $target --message-format=json-render-diagnostics 2> "$root/$version-cargo.log" |
    ForEach-Object { ConvertFrom-Json $_ } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'mock_codex_app_server' } |
    Select-Object -ExpandProperty executable)
  if ($LASTEXITCODE -or $mock.Count -ne 1) { throw '桌面壳构建失败' }
  $dest=New-Item -ItemType Directory "$root/bin/$version"
  Copy-Item -LiteralPath "$target/debug/auri.exe","$target/debug/auri-desktop.exe" -Destination $dest
  if (!$RealCodex) { Copy-Item -LiteralPath $mock[0] -Destination $dest }
  Write-Host "$version desktop sha256 $((Get-FileHash "$dest/auri-desktop.exe").Hash)"
}
$workspace=(New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "auri-check-$(New-Guid)")).FullName
if ($WorkspaceCheck) { Initialize-WorkspaceFixture }
$env:WEBVIEW2_USER_DATA_FOLDER="$dir/webview"
$cliArgs=@('--data-dir',"$dir/data",'--log-dir',"$dir/logs")
$title='LegacyCheck'
$second='VueCheck'
$marker='HistoryCheck'
function Find-Marker([string]$text,[string]$kind='', [int]$seconds=20) {
  $deadline=[DateTime]::UtcNow.AddSeconds($seconds)
  do {
    Start-Sleep -Milliseconds 400
    $match=Read-Controls | Where-Object { $_.Current.Name -like "*$text*" -and (!$kind -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$kind") -and $_.Current.IsEnabled } | Select-Object -First 1
    if ($match) { return $match }
  } while ([DateTime]::UtcNow -lt $deadline)
  throw "missing marker $text"
}
function Open-Legacy([string]$label) {
  $button=Find-Marker $label 'Button'
  if ($button.Current.Name -like '*操作菜单*') { throw 'missing session button' }
  $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $null=Find-Control '提示词输入框' 'Edit'
}
function Assert-Driver {
  $parents=@(Get-CimInstance Win32_Process -Filter "Name='auri.exe' OR Name='auri-desktop.exe'" | Where-Object {$_.CommandLine -like "*$dir*"} |ForEach-Object ProcessId)
  $found=@(Get-CimInstance Win32_Process -Filter "Name='$(Split-Path $driver -Leaf)'" |Where-Object {$_.ParentProcessId -in $parents})
  if ($found.Count -ne 1 -or $found[0].ExecutablePath -ne $driver -or $found[0].CommandLine -notmatch 'app-server\s+--stdio\s*$') { throw 'driver not confirmed' }
  if ($script:driverId -and $script:driverId -ne $found[0].ProcessId) { throw 'driver pid changed' }
  $script:driverId=$found[0].ProcessId
}
function Assert-Selected([string]$name) {
  $control=Find-Control $name 'Button'
  $toggle=$control.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
  if ($toggle.Current.ToggleState -ne [System.Windows.Automation.ToggleState]::On) { throw "未恢复选择 $name" }
}
function Test-RecentFolder([string]$expected) {
  $summary=Find-Control '最近工作目录'
  $summary.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
  $control=@(Read-Controls | Where-Object {
    $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' -and $_.Current.Name -eq $expected
  })
  if ($control.Count -ne 1) { throw '未找到预期的最近目录' }
  $control[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  $edit=Find-Control '工作目录' 'Edit'
  if ($edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -ne $expected) {
    throw '最近目录未正确回填'
  }
}
function Invoke-Phase([string]$phase,[string]$version) {
  $bin="$root/bin/$version"
  $script:driverId=$null
  if ($RealCodex) {
    $driver=(Get-Command codex.exe).Source
    $env:AURIGA_HOST_TEST_MOCK_CODEX=$null
    $env:AURIGA_MOCK_CODEX_MODE=$null
  } else {
    $programs=@(Get-ChildItem "$bin/mock_codex_app_server-*.exe")
    if ($programs.Count -ne 1) {throw 'expected one mock driver'}
    $driver=$programs[0].FullName
    $env:AURIGA_HOST_TEST_MOCK_CODEX='1'
    $env:AURIGA_MOCK_CODEX_MODE=if ($Lifecycle) { 'approval_suspend' } else { 'normal' }
    $env:CODEX_HOME="$dir/codex"
    if ($WorkspaceCheck) { $env:AURIGA_MOCK_CODEX_LOG="$dir/mock.jsonl" }
  }
  $env:AURIGA_CODEX_APP_SERVER_CMD=$driver
  Write-Host "phase $phase"
  $app=Start-Process -FilePath "$bin/auri-desktop.exe" -ArgumentList ('--data-dir "{0}/data" --log-dir "{0}/logs"' -f $dir) -WindowStyle Hidden -PassThru -RedirectStandardError "$dir/$phase-error.log" -RedirectStandardOutput "$dir/$phase-out.log"
  try {
    Start-Sleep -Seconds 4
    if ($version -eq 'old') {
      if ($phase -eq 'seed') {
        Press-Button '状态优先级视图'
        Press-Button '设置'
        Press-Button '外观与排版'
        Press-Button '920px'
        Press-Button '关闭设置中心'
        Press-Button '新建'
        Set-Field '会话标题（可选）' $title
        Set-Field '项目工作区路径' $workspace
        Press-Button 'Codex'
        Press-Button '创建项目会话'
        Open-Legacy $title
        Set-Field '提示词输入框' $marker
        Assert-Driver
        Press-Button '发送'
      } else {
        Assert-Selected '状态优先级视图'
        $null=Find-Marker $second 'Button'
        Open-Legacy $title
      }
      $null=Find-Marker 'ok-pid='
    } else {
      Press-Button '管理会话'
      if (!$RealCodex -and !$Lifecycle -and !$WorkspaceCheck) {
        $upgrade=$phase -eq 'upgrade'
        Assert-Selected $(if ($upgrade) { '状态优先级' } else { '层级树' })
        if ($upgrade) { Press-Button '层级树' }
        Press-Button '设置'
        Press-Button '外观'
        Assert-Selected $(if ($upgrade) { '920 px' } else { '720 px' })
        if ($upgrade) { Press-Button '720 px' }
        Press-Button '关闭设置'
        Press-Button '新建会话'
        Test-RecentFolder $(if ($upgrade) { $workspace } else { $otherFolder })
        Press-Button '取消'
        Write-Host "PASS $phase reading width, sidebar and recent folder"
        $entry=Find-Control $title 'Button'
        $invoke=$entry.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        $watch=[System.Diagnostics.Stopwatch]::StartNew()
        $invoke.Invoke()
        do {
          $found=Read-Controls | Where-Object { $_.Current.Name -like '*ok-pid=*' -and !($_.Current.IsOffscreen) } | Select-Object -First 1
          if ($found) { break }
          Start-Sleep -Milliseconds 10
        } while ($watch.Elapsed.TotalSeconds -lt 20)
        if (!$found) { throw '未找到旧会话历史' }
        Write-Host "PASS $phase visible history via UI Automation $($watch.ElapsedMilliseconds) ms"
        Press-Button '返回列表'
      }
      if ($phase -in 'upgrade','real','lifecycle','workspace') {
        Press-Button '新建会话'
        Press-Button 'Codex'
        Set-Field '工作目录' $(if ($phase -eq 'upgrade') { $otherFolder } else { $workspace })
        Set-Field '会话标题' $second
        if ($Lifecycle) { Test-WorkspacePicker }
        if ($WorkspaceCheck -and !$RealCodex) {
          Set-TestCheckbox '使用独立工作树'
          Set-Field '新分支' 'codex/check'
        }
        if ($RealCodex -and $Model) {
          $expanders=@(Read-Controls | Where-Object {
            $_.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsExpandCollapsePatternAvailableProperty)
          })
          if ($expanders.Count -ne 1) { throw "模型设置展开控件数量 $($expanders.Count)" }
          $expanders[0].GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
          Press-Button $Model
          $null=Find-Marker $Model
        }
        Press-Button '确认新建会话'
      }
      $null=Find-Control $second 'Button' 60
      Press-Button $second
      if ($phase -ne 'resume') { $null=Find-Control '暂无历史消息' }
      if ($WorkspaceCheck) {
        if ($RealCodex) { Test-InlineReview } else { Test-ManagedWorkspace }
      } elseif ($Lifecycle) {
        Test-WindowLifecycle
      } elseif ($Interaction -eq 'RestartApproval') {
        if ($phase -eq 'real') { Test-ToolApproval }
        else { Test-OneApproval }
      } elseif ($phase -eq 'resume' -and $Interaction -eq 'Approval') {
        Test-ToolApproval
        Test-OneApproval
      } elseif ($Interaction -eq 'Approval') {
        Assert-Driver
        Set-Field '消息正文' 'Reply only READY. Do not use tools.'
        Press-Button '发送'
        $null=Find-Control 'READY' '' 120
        Wait-Editable
      } elseif ($Interaction -eq 'Attachments') {
        Test-FileInput
      } elseif ($phase -eq 'real') {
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
    Write-Host "PASS $phase"
  } catch {
    Write-Host "failed at line $($_.InvocationInfo.ScriptLineNumber) in $(Split-Path $_.InvocationInfo.ScriptName -Leaf)"
    throw
  } finally {
    $app.Refresh()
    if (!$app.HasExited) {
      if ($Interaction -eq 'Attachments') {
        & pwsh -NoProfile -File "$PSScriptRoot/vue-picker.ps1" -AppId $app.Id -Run $dir -File cancel
      }
      $null=$app.CloseMainWindow()
      $deadline=[DateTime]::UtcNow.AddSeconds(12)
      while ($version -eq 'vue' -and !$app.WaitForExit(1000) -and [DateTime]::UtcNow -lt $deadline) {
        $app.Refresh()
        if (!$app.HasExited -and $app.MainWindowHandle -ne [IntPtr]::Zero) {
          $win=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
          $all=$win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
          $names=@($all | ForEach-Object { $_.Current.Name })
          if ($names -contains '确认关闭窗口' -and $names -contains '确认关闭') {
            Press-Button '确认关闭'
            break
          }
        }
      }
      $null=$app.WaitForExit(10000)
    }
    & "$bin/auri.exe" @cliArgs daemon stop *> "$dir/$phase-stop.log"
    Start-Sleep -Seconds 2
    $left=@(Get-CimInstance Win32_Process -Filter "Name='auri.exe' OR Name='auri-desktop.exe' OR Name='$(Split-Path $driver -Leaf)'" | Where-Object {$_.CommandLine -like "*$dir*" -or $_.ProcessId -eq $script:driverId})
    if ($left.Count) { throw 'test process still active' }
  }
}
if ($WorkspaceCheck) {
  Invoke-Phase workspace vue
  if ($RealCodex) { Assert-NativeReview }
  else {
    node --experimental-sqlite "$PSScriptRoot/vue-upgrade-state.mjs" "$dir/data" workspace
    if ($LASTEXITCODE) { throw '工作树清理记录或审查历史异常' }
  }
  exit 0
}
if ($Lifecycle) {
  Invoke-Phase lifecycle vue
  exit 0
}
if ($RealCodex) {
  if ($Interaction) {
    Invoke-Phase real vue
    if ($Interaction -in 'Approval','RestartApproval') {
      $checkpoint=if ($Interaction -eq 'Approval') { 'pending' } else { 'restartPending' }
      $thread=Get-TestThread $checkpoint
      Invoke-Phase resume vue
    }
    Assert-Interaction
    exit 0
  }
  $code='CHECK'+[guid]::NewGuid().ToString('N').Substring(0,8).ToUpperInvariant()
  foreach ($phase in 'real','resume') {
    Invoke-Phase $phase vue
    $identity=node --experimental-sqlite "$PSScriptRoot/vue-upgrade-state.mjs" "$dir/data" $phase
    if ($LASTEXITCODE -or !$identity) { throw '原生会话或回合数量校验失败' }
    if ($phase -eq 'real') { $original=$identity }
    elseif ($identity -ne $original) { throw '恢复后会话身份变化' }
  }
  exit 0
}
$otherFolder=(New-Item -ItemType Directory (Join-Path $workspace 'additional')).FullName
foreach ($phase in 'seed','upgrade','rollback','repeat') {
  $version=if ($phase -in 'seed','rollback') { 'old' } else { 'vue' }
  Invoke-Phase $phase $version
  $state=node --experimental-sqlite "$PSScriptRoot/vue-upgrade-state.mjs" "$dir/data" $phase
  if ($LASTEXITCODE) { throw '数据库完整性或内容校验失败' }
  $state=ConvertFrom-Json $state
  if ($phase -eq 'seed') {
    $legacy=$state.legacy
    & "$root/bin/old/auri.exe" @cliArgs backup create --output "$dir/control.bak" *> "$dir/backup.log"
    if ($LASTEXITCODE) { throw '旧版控制库备份失败' }
  }
  if ($phase -eq 'upgrade') { $sessions=$state.sessions }
  if ($state.legacy -ne $legacy -or ($phase -ne 'seed' -and $sessions -ne $state.sessions)) {
    throw '会话身份或完整历史事件变化'
  }
  & "$root/bin/$version/auri.exe" @cliArgs backup verify --input "$dir/control.bak" *> "$dir/$phase-verify.log"
  if ($LASTEXITCODE) { throw '控制库备份校验失败' }
  Write-Host "PASS $phase databases and backup, events=$($state.count)"
}
