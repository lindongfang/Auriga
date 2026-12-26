#Requires -Version 7.4
# 独占 pwsh 作业。以本脚本的直接子进程验证退出判据，不启动厂商驱动。
param([switch]$DialogFixture)
$ErrorActionPreference = 'Stop'
$root = 'C:\test\target\q1234abcd\' + ('x' * 270)
if ($DialogFixture) {
    Add-Type -AssemblyName System.Windows.Forms
    $result = [Windows.Forms.MessageBox]::Show(('Microsoft Edge 测试 ' + $root.Substring(0,259)), '无法创建数据目录')
    if ($result -ne 'OK') { exit 1 }
    exit 0
}
Set-StrictMode -Version Latest
. "$PSScriptRoot/../windows-owner.ps1"
. "$PSScriptRoot/desktop-observation.ps1"

$program = [Environment]::ProcessPath
$counter = [AurigaChecks.ProcessCount]::new($true)
$counter.RegisterDrivers($program, $program)
function Start-ExitFixture {
    $cmd = New-AurigaTestCommand $program @('-NoProfile','-NonInteractive','-Command',
        '[Console]::WriteLine("ready"); $null = [Console]::ReadLine()')
    $cmd.RedirectStandardInput = $true
    $child = [Diagnostics.Process]::Start($cmd)
    $null = $child.Handle
    $read = $child.StandardOutput.ReadLineAsync()
    if (!$read.Wait(5000) -or $read.Result -cne 'ready') { throw 'Missing fixture' }
    return $child
}
function Assert-Check([bool]$Condition, [string]$Name) {
    if (!$Condition) { throw "WebView observation failure ($Name)" }
    Write-Host "passed $Name"
}
try {
    $child = Start-ExitFixture
    $stamp = $child.StartTime.ToFileTimeUtc()
    $state = $counter.Snapshot().Drivers | Where-Object Created -eq $stamp
    $live = $counter.CleanupCandidates() | Where-Object Created -eq $stamp
    $child.StandardInput.Close()
    Assert-Check ($child.WaitForExit(3000) -and !$state.Exited -and $live.Exited) 'stale snapshot reproduced'
    $child.Dispose()

    . "$PSScriptRoot/webview-observation.ps1"
    $info = @{}
    Wait-AurigaWebViewExit $counter $program $stamp $info
    Assert-Check ($info.exitAudit.attempted -eq 0 -and !$info.exitAudit.late -and
        $info.exitAudit.ledger.Count -eq 1) 'live handle takes precedence'
    $expired = $live.ExitFileTime - 1
    Assert-Check ($live.ExitedAfter($expired)) 'late natural exit stays late'

    $title = '无法创建数据目录'
    $body = 'Microsoft Edge 无法访问 ' + $root.Substring(0,259)
    $match = [AurigaChecks.WebViewNotice]
    Assert-Check ($match::Matches($title,$body,$root,1,1)) 'verified directory error'
    Assert-Check (!$match::Matches('其他',$body,$root,1,1)) 'unknown title'
    Assert-Check (!$match::Matches($title,$body,$root.Replace('abcd','dcba'),1,1)) 'wrong data root'
    Assert-Check (!$match::Matches($title,$body,$root,1,0)) 'missing button'
    Assert-Check (!$match::Matches($title,$body,$root,1,2)) 'ambiguous button'
    Assert-Check (!$match::Matches($title,$body,$root,2,1)) 'ambiguous text'
    Assert-Check (!$match::Matches($title,$body.Substring(0,60),$root,1,1)) 'incomplete target'
    Assert-Check (!$match::CanConfirm(10000,$false) -and !$match::CanConfirm(10,$true)) 'late or repeated notice'

    $child = Start-ExitFixture
    try {
        $stamp = $child.StartTime.ToFileTimeUtc()
        $live = $counter.CleanupCandidates() | Where-Object Created -eq $stamp
        $audit = @{goneBeforeStop=0; attempted=0; returned=0; goneAfterStop=0; unverified=0}
        Stop-AurigaExpiredBrowser $counter ($program + '.other') $live $audit
        Assert-Check (!$live.Exited -and $audit.unverified -eq 1 -and !$audit.attempted) 'wrong identity not stopped'
        $info = @{}
        $failed = $false
        try { Wait-AurigaWebViewExit $counter $program $stamp $info }
        catch { if ($_.Exception.Message -cne 'WebView browser exit not verified') { throw }; $failed = $true }
        $audit = $info.exitAudit
        Assert-Check ($failed -and $audit.late -and $audit.attempted -eq 1 -and $audit.returned -eq 1 -and
            $audit.liveAtDeadline -eq 1 -and $info.forcedBrowser -and $live.Exited) 'real forced stop cannot pass'
        Stop-AurigaExpiredBrowser $counter $program $live $audit
        Assert-Check ($audit.goneBeforeStop -eq 1 -and $audit.attempted -eq 1) 'no second stop on stale candidate'
    } finally {
        $child.StandardInput.Close()
        $null = $child.WaitForExit(3000)
        $child.Dispose()
    }
    # 只在与本轮 WebView2 相同的简体中文交互桌面验证原生按钮。
    if ([Globalization.CultureInfo]::CurrentUICulture.Name -ne 'zh-CN') { throw 'zh-CN required for dialog fixture' }
    $app = [Diagnostics.Process]::GetCurrentProcess()
    $other = Start-ExitFixture
    $cmd = New-AurigaTestCommand $program @('-NoProfile','-NonInteractive','-File',$PSCommandPath,'-DialogFixture')
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $dialog = [Diagnostics.Process]::Start($cmd)
    $stamp = $dialog.StartTime.ToFileTimeUtc()
    try {
        $null = $dialog.Handle
        while (!$match::Find($dialog.Id,$root)) {
            if ($dialog.WaitForExit(30) -or $clock.ElapsedMilliseconds -ge 5000) { throw 'Fixture dialog not observed' }
        }
        $null = $counter.Snapshot()
        $params = @{Counter=$counter;Desktop=$program;Browser=$program;DataRoot=$root;Clock=$clock;Info=@{}}
        $rejected = $false
        try { Confirm-AurigaWebViewDirectoryError @params -App $other -Created $other.StartTime.ToFileTimeUtc() }
        catch { if ($_.Exception.Message -cne 'Unexpected WebView parent') { throw }; $rejected = $true }
        Assert-Check ($rejected -and !$dialog.HasExited -and !$params.Info.Count) 'wrong parent not clicked'
        $params.DataRoot = $root.Replace('abcd','dcba')
        $sent = Confirm-AurigaWebViewDirectoryError @params -App $app -Created $app.StartTime.ToFileTimeUtc()
        Assert-Check (!$sent -and !$dialog.HasExited) 'wrong root not clicked'
        $params.DataRoot = $root
        $sent = Confirm-AurigaWebViewDirectoryError @params -App $app -Created $app.StartTime.ToFileTimeUtc()
        Assert-Check ($sent.sent -and $sent.pid -eq $dialog.Id -and $dialog.WaitForExit(2000) -and
            $dialog.ExitCode -eq 0) 'confirmed own native directory dialog'
    } finally {
        if (!$dialog.HasExited) { Stop-AurigaTestChild $dialog $program $stamp }
        $other.StandardInput.Close()
        $null = $other.WaitForExit(3000)
        $other.Dispose()
        $app.Dispose()
        $dialog.Dispose()
    }

    $end = $counter.Snapshot()
    Assert-Check ($end.Total -eq $end.Received -and $counter.Members().Count -eq 1) 'job reconciled'
} finally {
    $counter.Dispose()
}
