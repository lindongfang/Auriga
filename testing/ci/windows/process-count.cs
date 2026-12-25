// 本次 pwsh 的匿名作业和同步启动屏障。无资源限制或终止标志。
using System;
using System.ComponentModel;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
namespace AurigaChecks {
    public sealed partial class ProcessCount : IDisposable {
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
            return Image(child.Handle);
        }
        static string Image(IntPtr handle) {
            uint size = 32768;
            var buffer = new System.Text.StringBuilder((int)size);
            if (!QueryFullProcessImageNameW(handle,0,buffer,ref size))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return buffer.ToString();
        }
        readonly SafeFileHandle job;
        public ProcessCount() : this(false) { }
        public ProcessCount(bool observeDrivers) {
            job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
            if (job.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error());
            try {
                if (observeDrivers) Observe();
                if (!AssignProcessToJobObject(job,GetCurrentProcess()))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
            } catch {
                Dispose();
                throw;
            }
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
        public void Dispose() {
            try { CloseObserver(); }
            finally { job.Dispose(); }
        }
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
