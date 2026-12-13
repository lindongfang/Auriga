$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
if (!$IsWindows -or $MyInvocation.InvocationName -eq '.') { throw '请在 Windows 上使用 pwsh -File 独立运行' }
Set-Location (Join-Path $PSScriptRoot '../../..')
$run=Join-Path (Get-Location) 'testing/runs/vue-native-loop'
npm --prefix clients run build:candidate
if ($LASTEXITCODE) { throw 'Vue 候选构建失败' }
$env:TAURI_CONFIG='{"build":{"frontendDist":"../../clients/apps/desktop-workbench/dist/vue-candidate"}}'
# 读取本次 Cargo 产物，避免选中上次编译留存的模拟驱动。
$mock=@(cargo build -p auriga-host --locked --features desktop-shell --bin auri-desktop --bin auri `
    --test mock_codex_app_server --target-dir "$run/target" --message-format=json-render-diagnostics |
  ForEach-Object { ConvertFrom-Json -InputObject $_ } |
  Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'mock_codex_app_server' } |
  Select-Object -ExpandProperty executable)
if ($LASTEXITCODE -or $mock.Count -ne 1 -or !(Test-Path -LiteralPath $mock[0] -PathType Leaf)) {
  throw '桌面壳或模拟驱动构建失败'
}
$mock=(Get-Item -LiteralPath $mock[0]).FullName
$bin="$run\target\debug"
$dir="$run\native-$(New-Guid)"
$workspace=Join-Path ([System.IO.Path]::GetTempPath()) ("auriga-check-"+(New-Guid))
New-Item -ItemType Directory -Path $dir,$workspace | Out-Null
Set-Content -LiteralPath "$workspace\demo.ts" -Value 'export const synthetic = 1;'
Set-Content -LiteralPath "$workspace\large.ts" -Value (("export const synthetic = '验证';"+[Environment]::NewLine) * 8000) -Encoding utf8
$env:AURIGA_CODEX_APP_SERVER_CMD=$mock
$env:AURIGA_HOST_TEST_MOCK_CODEX='1'
$env:AURIGA_MOCK_CODEX_MODE='approval_suspend'
$cliArgs=@('--data-dir',"$dir\data",'--log-dir',"$dir\logs")
$title="Vue-"+[guid]::NewGuid().ToString('N').Substring(0,8)
function Read-Controls {
  $app.Refresh()
  if($app.HasExited){throw 'desktop exited'}
  if($app.MainWindowHandle -eq [IntPtr]::Zero){return}
  $win=[System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
  $win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
}
function Find-Control([string]$name,[string]$kind='', [int]$seconds=15) {
  $deadline=[DateTime]::UtcNow.AddSeconds($seconds)
  do {
    Start-Sleep -Milliseconds 300
    $items=@(Read-Controls)
    $el=$items | Where-Object {([string]$_.Current.Name).Trim() -eq $name -and (!$kind -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$kind") -and $_.Current.IsEnabled} | Select-Object -First 1
    if($el){return $el}
  }while([DateTime]::UtcNow -lt $deadline)
  throw "control unavailable: $name"
}
function Press-Button([string]$name) {
  Write-Host "invoke $name"
  $null=Find-Control $name 'Button'
  Start-Sleep -Milliseconds 350
  $el=Find-Control $name 'Button'
  if ($el.GetCurrentPropertyValue([System.Windows.Automation.AutomationElement]::IsTogglePatternAvailableProperty)) {
    $el.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
  } else {$el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()}
}
function Set-Field([string]$name,[string]$text) {
  $el=Find-Control $name 'Edit'
  $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($text)
}
function Test-Driver {
  $hostIds=@(Get-CimInstance Win32_Process -Filter "Name='auri.exe' OR Name='auri-desktop.exe'" | Where-Object {$_.CommandLine -like "*$dir*"} | ForEach-Object {$_.ProcessId})
  $drivers=@(Get-CimInstance Win32_Process -Filter "Name='$(Split-Path $mock -Leaf)'" | Where-Object {$_.ParentProcessId -in $hostIds})
  if($drivers.Count -ne 1 -or $drivers[0].ExecutablePath -ne $mock){
    throw "无法确认模拟驱动，宿主数 $($hostIds.Count)，匹配进程数 $($drivers.Count)"
  }
  $script:ids+=@($drivers | ForEach-Object {$_.ProcessId})
  $native=@($drivers | Where-Object {$_.CommandLine -match 'app-server\s+--stdio\s*$'})
  if (!$native.Count) { throw '模拟驱动启动参数不符' }
}
$script:ids=@()
$app=Start-Process -FilePath "$bin\auri-desktop.exe" -ArgumentList ('--data-dir "{0}\data" --log-dir "{0}\logs"' -f $dir) -WindowStyle Hidden -PassThru -RedirectStandardError "$dir\error.log" -RedirectStandardOutput "$dir\out.log"
try {
  Start-Sleep -Seconds 5
  $null=Find-Control '暂无会话'
  Press-Button '管理会话'
  Press-Button '新建会话'
  Press-Button 'Codex'
  Set-Field '工作目录' $workspace
  Set-Field '会话标题' $title
  Press-Button '确认新建会话'
  Press-Button $title
  $null=Find-Control '暂无历史消息'
  Write-Host 'PASS create and cold read'
  Press-Button '文件'
  Press-Button 'demo.ts'
  $null=Find-Control '新版第 1 行'
  Press-Button '关闭协作区'
  Write-Host 'PASS native file read'
  Press-Button '文件'
  Press-Button 'large.ts'
  $null=Find-Control '新版第 1 行'
  $null=Find-Control '下一页' 'Button'
  Press-Button '关闭协作区'
  Write-Host 'PASS native large read'
  Press-Button '任务'
  $null=Find-Control '暂无任务清单'
  Press-Button '关闭协作区'
  Write-Host 'PASS native stage'
  Test-Driver
  Set-Field '消息正文' 'synthetic'
  Press-Button '发送'
  $null=Find-Control '宿主已接收' '' 75
  Write-Host 'PASS prompt accepted'
  $null=Find-Control '允许本次'
  Test-Driver
  Press-Button '允许本次'
  $null=Find-Control 'resumed-after-approval'
  $null=Find-Control '停止跟随'
  Write-Host 'PASS mock approval response'
  Press-Button '停止跟随'
  Press-Button '返回列表'
  Press-Button $title
  $null=Find-Control 'resumed-after-approval'
  Write-Host 'PASS history reopen'
  Test-Driver
  Set-Field '消息正文' 'synthetic'
  Press-Button '发送'
  $null=Find-Control '允许本次'
  Test-Driver
  Press-Button '停止'
  $null=Find-Control '已请求停止'
  Set-Field '消息正文' 'unsent'
  $null=Find-Control '发送' 'Button' 12
  Write-Host 'PASS stop'
} finally {
  $app.Refresh(); if (!$app.HasExited) {$null=$app.CloseMainWindow();if(!$app.WaitForExit(10000)){Write-Host 'desktop still active'}}
  & "$bin\auri.exe" @cliArgs daemon stop *> "$dir/stop.log"
  Start-Sleep -Seconds 2
  $left=@(Get-CimInstance Win32_Process -Filter "Name='auri.exe' OR Name='auri-desktop.exe' OR Name='$(Split-Path $mock -Leaf)'" | Where-Object {$_.CommandLine -like "*$dir*" -or $_.ProcessId -in $script:ids})
  if ($left.Count) { throw '本次测试进程未完全退出' }
}
