#Requires -Version 7.0
# HINTG-006。同一运行时的三轮预热、六轮采样。只观察本脚本启动的测试进程。
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Windows only' }
if ((git rev-parse --show-toplevel) -ne $PWD.Path.Replace('\','/')) { throw 'Run at repository root' }
. ./testing/ci/windows-owner.ps1

# 限制查询权，只读取本次测试线程的描述。不能用相同编号替代已退出的线程。
# https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreaddescription
if (!('Auriga.CycleObserver' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
namespace Auriga {
    public static class CycleObserver {
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr OpenThread(uint access, bool inherit, uint id);
        [DllImport("kernel32.dll")] static extern uint GetProcessIdOfThread(IntPtr thread);
        [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr text);
        [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr ptr);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        public static string Name(uint process, uint id) {
            const uint ThreadQueryLimitedInformation = 0x0800;
            IntPtr thread = OpenThread(ThreadQueryLimitedInformation, false, id);
            if (thread == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
            try {
                if (GetProcessIdOfThread(thread) != process) throw new InvalidOperationException("Thread owner changed");
                IntPtr text;
                Marshal.ThrowExceptionForHR(GetThreadDescription(thread, out text));
                try { return Marshal.PtrToStringUni(text); }
                finally { LocalFree(text); }
            } finally { CloseHandle(thread); }
        }
    }
}
'@
}

function Get-CycleSample([Diagnostics.Process]$Child) {
    $Child.Refresh()
    $handles = $Child.HandleCount
    $workers = @{}
    $roles = @{}
    $keys = foreach ($thread in $Child.Threads) {
        $key = '{0}/{1}' -f $thread.Id, $thread.StartTime.ToUniversalTime().Ticks
        $name = [Auriga.CycleObserver]::Name($Child.Id, $thread.Id)
        if ($name -cmatch '^auriga-(proc-(spawner-\d+|reaper)|spawn-notify)$') {
            if ($workers.ContainsKey($name)) { throw 'Duplicate shared worker' }
            $workers[$name] = $key
        } else {
            $roles[$key] = switch -Regex ([string]$name) {
                '^$' { 'unnamed'; break }
                '^tokio-runtime-worker$' { 'runtime'; break }
                '^hintg-observer$' { 'observer'; break }
                '^auriga-' { 'other-auriga'; break }
                default { 'other' }
            }
        }
        $key
    }
    $names = $workers.Keys | Sort-Object
    if (($names -join ',') -cne 'auriga-proc-reaper,auriga-proc-spawner-0,auriga-proc-spawner-1,auriga-proc-spawner-2,auriga-proc-spawner-3,auriga-spawn-notify') {
        throw 'Incomplete shared thread sample'
    }
    $shared = $names | ForEach-Object { "$_=$($workers[$_])" }
    $extra = $roles.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Key)=$($_.Value)" }
    @{ Identities = @($keys | Sort-Object); Handles = $handles; Shared = $shared -join ','; Other = $extra -join ',' }
}

# 夹具按时间选取。核实 Cargo 报告的两个目标正是测试会使用的程序。
$targets = @('process_recovery', 'mock_acp_harness', 'mock_codex_app_server')
$build = cargo test --release --locked -p auriga-node --test process_recovery --test mock_acp_harness --test mock_codex_app_server --no-run --message-format=json-render-diagnostics
if ($LASTEXITCODE) { throw 'Build failed' }
$programs = @{}
foreach ($line in $build) {
    $m = ConvertFrom-Json -InputObject $line
    if ($m.reason -eq 'compiler-artifact' -and $m.executable -and $m.target.name -in $targets) {
        $programs[$m.target.name] = $m.executable
    }
}
if ($programs.Count -ne 3) { throw 'Missing test or fixture executable' }
$deps = Split-Path -Parent $programs.process_recovery
function Get-CyclePrograms {
    foreach ($name in $targets) {
        if ($name -ne 'process_recovery') {
            $files = @(Get-ChildItem -LiteralPath $deps -Filter "$name-*.exe" -File | Sort-Object LastWriteTimeUtc -Descending)
            if ($files[0].FullName -ne $programs[$name] -or
                ($files.Count -gt 1 -and $files[0].LastWriteTimeUtc -eq $files[1].LastWriteTimeUtc)) {
                throw "Unexpected or ambiguous $name build. Use a separate CARGO_TARGET_DIR."
            }
        }
        "$name=$((Get-FileHash -LiteralPath $programs[$name]).Hash)"
    }
}
$before = (Get-CyclePrograms) -join ' '
"commit=$(git rev-parse HEAD) rustc=$(rustc --version) $before"

$launch = [Diagnostics.ProcessStartInfo]::new($programs.process_recovery,
    '--ignored --exact hintg_006_process_resource_cycles --nocapture --test-threads=1')
$launch.WorkingDirectory = Join-Path $PWD 'crates/node'
$launch.UseShellExecute = $false
$launch.CreateNoWindow = $true
$launch.WindowStyle = 'Hidden'
$launch.RedirectStandardOutput = $true
$launch.RedirectStandardInput = $true
$child = [Diagnostics.Process]::Start($launch)
$complete = $false
$count = 0
$growth = $false
try {
    while ($true) {
        $line = $child.StandardOutput.ReadLineAsync()
        if (!$line.Wait(125000)) { throw 'Cycle timed out' }
        if ($null -eq $line.Result) { break }
        if ($line.Result -match 'HINTG-006 round=(\d+) drained=true unlocked=true$') {
            $n = [int]$Matches[1]
            if ($n -ne $count) { throw 'Unexpected cycle' }
            $sample = Get-CycleSample $child
            if ($n -eq 0) { $shared = $sample.Shared; "shared=$shared" }
            if ($shared -cne $sample.Shared) { throw 'Shared thread changed' }
            $delta = $new = 'warming'
            if ($n -eq 2) { $warm = $sample }
            if ($n -ge 2) {
                $delta = $sample.Handles - $warm.Handles
                $new = @($sample.Identities | Where-Object { $_ -notin $warm.Identities }).Count
                if ($delta -gt 0 -or $new) { $growth = $true }
            }
            "round=$n drained=true unlocked=true shared=6 threads=$($sample.Identities.Count) handles=$($sample.Handles) new=$new delta=$delta other=$($sample.Other)"
            $child.StandardInput.WriteLine([string]$n)
            $count++
        } elseif ($line.Result -match '^test result: ok\. 1 passed;') {
            $complete = $true
            $line.Result
        }
    }
    if (!$child.WaitForExit(15000) -or $child.ExitCode -ne 0 -or !$complete -or $count -ne 9) {
        throw 'Incomplete dual-driver shutdown test'
    }
} finally {
    $child.StandardInput.Close()
    if (!$child.WaitForExit(15000)) { $child.Kill(); [void]$child.WaitForExit(10000) }
    $child.Dispose()
}
if ($before -cne ((Get-CyclePrograms) -join ' ')) { throw 'Build changed during measurement' }
if ($growth) { throw 'Resources above warm baseline. Check individual rounds.' }
