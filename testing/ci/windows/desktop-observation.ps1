#Requires -Version 7.4
# 在本次验收的独立 pwsh 进程中点入。无名称、无资源限制或终止标志，仅累计自己和子进程。
# https://learn.microsoft.com/windows/win32/procthread/job-objects
if (!$IsWindows) { throw 'Windows desktop required' }
if (!('AurigaChecks.ProcessCount' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
namespace AurigaChecks {
    public sealed class ProcessCount : IDisposable {
        [StructLayout(LayoutKind.Sequential)]
        struct Totals {
            internal long user, kernel, periodUser, periodKernel;
            internal uint faults, total, active, terminated;
        }
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern SafeFileHandle CreateJobObjectW(IntPtr security, IntPtr name);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool AssignProcessToJobObject(SafeFileHandle job, IntPtr process);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool QueryInformationJobObject(SafeFileHandle job, int type, out Totals info, int bytes, IntPtr returned);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool QueryInformationJobObject(SafeFileHandle job, int type, IntPtr info, int bytes, IntPtr returned);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool IsProcessInJob(IntPtr process, SafeFileHandle job, out bool included);
        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern bool QueryFullProcessImageNameW(IntPtr process, uint flags, System.Text.StringBuilder path, ref uint size);
        public static string Image(Process child) {
            uint size = 32768;
            var buffer = new System.Text.StringBuilder((int)size);
            if (!QueryFullProcessImageNameW(child.Handle,0,buffer,ref size))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return buffer.ToString();
        }
        readonly SafeFileHandle job;
        public ProcessCount() {
            job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
            if (job.IsInvalid || !AssignProcessToJobObject(job,GetCurrentProcess()))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        }
        public bool Includes(Process child) {
            bool included;
            if (!IsProcessInJob(child.Handle,job,out included))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return included;
        }
        public uint Total() {
            Totals totals;
            if (!QueryInformationJobObject(job,1,out totals,Marshal.SizeOf(typeof(Totals)),IntPtr.Zero))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return totals.total;
        }
        // JobObjectBasicProcessIdList。只查询本次独立 pwsh 的作业，列表截断时禁止猜测。
        public int[] Members() {
            const int capacity = 4096;
            int size = 8 + capacity * IntPtr.Size;
            IntPtr buffer = Marshal.AllocHGlobal(size);
            try {
                if (!QueryInformationJobObject(job,3,buffer,size,IntPtr.Zero))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                int count = Marshal.ReadInt32(buffer,4);
                if (count < 1 || count > capacity || count != Marshal.ReadInt32(buffer))
                    throw new InvalidOperationException("Incomplete process list");
                var ids = new int[count];
                for (int i=0; i<count; i++)
                    ids[i] = Marshal.ReadIntPtr(buffer,8+i*IntPtr.Size).ToInt32();
                return ids;
            } finally { Marshal.FreeHGlobal(buffer); }
        }
        public void Dispose() { job.Dispose(); }
    }

    public static class EntryGroup {
        public static void Start(ProcessStartInfo[] commands, Process[] children, string[] images, string[] expected) {
            using var ready = new CountdownEvent(commands.Length);
            using var gate = new ManualResetEventSlim();
            var pending = new List<Task>(commands.Length);
            var handoff = new object();
            bool accepting = true;
            try {
                for (int index = 0; index < commands.Length; index++) {
                    int i = index;
                    pending.Add(Task.Factory.StartNew(() => {
                        ready.Signal();
                        if (!gate.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException("Launch barrier");
                        var child = Process.Start(commands[i]) ??
                            throw new InvalidOperationException("No process returned");
                        lock (handoff) {
                            if (accepting) {
                                children[i] = child;
                                images[i] = ProcessCount.Image(child);
                                return;
                            }
                        }
                        // 创建晚于调用方截止时，仍由创建线程收回持有原始句柄的本次启动。
                        using (child) {
                            if (!child.HasExited && child.StartTime.ToFileTimeUtc() > 0 &&
                                String.Equals(ProcessCount.Image(child), expected[i], StringComparison.OrdinalIgnoreCase)) {
                                child.Kill();
                                if (!child.WaitForExit(2000)) throw new TimeoutException("Late launch cleanup");
                            }
                        }
                    }, TaskCreationOptions.LongRunning));
                }
                if (!ready.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException("Launch preparation");
            } finally {
                gate.Set();
                try {
                    if (!Task.WaitAll(pending.ToArray(), TimeSpan.FromSeconds(5)))
                        throw new TimeoutException("Launch");
                } finally { lock (handoff) { accepting = false; } }
            }
        }
    }
}
'@
}

. "$PSScriptRoot/private-root.ps1"
. "$PSScriptRoot/desktop-cleanup.ps1"

function New-AurigaShortcut([string]$Path, [string]$Executable, [string]$DataRoot) {
    if (Test-Path -LiteralPath $Path) { throw 'Existing test shortcut' }
    $shell = New-Object -ComObject WScript.Shell
    try {
        $link = $shell.CreateShortcut($Path)
        $link.TargetPath = $Executable
        $link.WorkingDirectory = [IO.Path]::GetDirectoryName($Executable)
        $link.Arguments = '--data-dir "' + $DataRoot + '" --log-dir "' + (Join-Path $DataRoot logs) + '"'
        $link.Save()
    } finally {
        if ($link) { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($link) }
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
    }
}

function New-AurigaTestCommand([string]$Program, [string[]]$Parameters) {
    $start = [Diagnostics.ProcessStartInfo]::new($Program)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($value in $Parameters) { $start.ArgumentList.Add($value) }
    $start
}

function Get-AurigaTestStatus([string]$Node, [string]$DataRoot, [int]$TimeoutMs=5000) {
    $command = New-AurigaTestCommand $Node @('status','--data-dir',$DataRoot,'--json')
    $raw = Invoke-AurigaTestTool $command $TimeoutMs -AllowFailure
    if ($null -ne $raw) {
        if ([string]::IsNullOrWhiteSpace($raw)) { throw 'Empty status response' }
        try { $raw | ConvertFrom-Json -ErrorAction Stop } catch { throw 'Invalid status response' }
    }
}

function Test-AurigaDataLock([string]$Path) {
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $probe = [IO.File]::Open($Path, [IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,$share)
    try {
        try { $probe.Lock(0,1) } catch [IO.IOException] {
            if (($_.Exception.HResult -band 65535) -eq 33) { return $true }
            throw
        }
        $probe.Unlock(0,1)
        return $false
    } finally { $probe.Dispose() }
}
