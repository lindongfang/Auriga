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

function Get-CycleRole([string]$Name) {
    # 仅输出已知角色。线程名可能来自运行时，不输出未知名称。
    switch -CaseSensitive -Regex ($Name) {
        '^$' { return 'unnamed' }
        '^tokio-(rt|runtime)-worker$' { return 'runtime' }
        '^hintg-observer$' { return 'observer' }
        '^acp-(stdin|stdout|stderr)$' { return "acp-$($Matches[1])" }
        '^auriga-codex-(stdin|stdout|stderr)$' { return "codex-$($Matches[1])" }
        '^(host-recovery|auriga-host-drain)$' { return 'host' }
        '^auriga-(control|transcript)-writer$' { return "$($Matches[1])-writer" }
        '^auriga-(local-ipc-accept|ipc-conn|blob-ingress-(accept|conn)|node-snapshot-sink)$' { return 'host-io' }
        '^auriga-' { return 'other-auriga' }
        default { return 'other' }
    }
}

function Compare-CycleSample($Baseline, $Current) {
    $delta = $Current.Handles - $Baseline.Handles
    $added = @($Current.Identities | Where-Object { $_ -notin $Baseline.Identities })
    @{ Added = $added; Delta = $delta; Growth = $delta -gt 0 -or $added.Count -gt 0 }
}

function Assert-CycleControls {
    $labels = @{
        'tokio-rt-worker' = 'runtime'; 'tokio-runtime-worker' = 'runtime'; 'hintg-observer' = 'observer'
        'acp-stdin' = 'acp-stdin'; 'acp-stdout' = 'acp-stdout'; 'acp-stderr' = 'acp-stderr'
        'auriga-codex-stdin' = 'codex-stdin'; 'auriga-codex-stdout' = 'codex-stdout'; 'auriga-codex-stderr' = 'codex-stderr'
        'host-recovery' = 'host'; 'auriga-host-drain' = 'host'; 'auriga-ipc-conn' = 'host-io'
        'auriga-control-writer' = 'control-writer'; 'auriga-transcript-writer' = 'transcript-writer'
        '' = 'unnamed'; 'unknown' = 'other'; 'auriga-unclassified' = 'other-auriga'
    }
    foreach ($pair in $labels.GetEnumerator()) {
        if ((Get-CycleRole $pair.Key) -cne $pair.Value) { throw 'Thread classification check failed' }
    }
    $baseline = @{ Identities = @('1/11','2/22'); Handles = 10 }
    $stable = Compare-CycleSample $baseline $baseline
    $added = Compare-CycleSample $baseline @{ Identities = @('1/11','2/22','3/33'); Handles = 10 }
    $replaced = Compare-CycleSample $baseline @{ Identities = @('1/11','2/33'); Handles = 9 }
    $handle = Compare-CycleSample $baseline @{ Identities = @('1/11','2/22'); Handles = 11 }
    if ($stable.Growth -or !$added.Growth -or !$replaced.Growth -or $replaced.Added[0] -cne '2/33' -or !$handle.Growth) {
        throw 'Resource comparison control failed'
    }
    "controls roles=$($labels.Count) stable=true added=true replaced=true handle=true"
}

Assert-CycleControls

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
            $roles[$key] = Get-CycleRole $name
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
        if ($programs.ContainsKey($m.target.name)) { throw 'Duplicate test or fixture executable' }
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
                $comparison = Compare-CycleSample $warm $sample
                $delta = $comparison.Delta
                $new = $comparison.Added.Count
                if ($comparison.Growth) { $growth = $true }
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
"unchanged=true rounds=$count growth=$growth"
if ($growth) { throw 'Resources above warm baseline. Check individual rounds.' }
