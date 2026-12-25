// 只观察本轮匿名作业。完成端口的加入消息不保证交付，须与累计创建数对账。
// https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-jobobject_associate_completion_port
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.Win32.SafeHandles;

namespace AurigaChecks {
    public sealed partial class ProcessCount {
        [StructLayout(LayoutKind.Sequential)]
        struct Association { internal IntPtr Key, Port; }
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern SafeFileHandle CreateIoCompletionPort(IntPtr file, IntPtr port, IntPtr key, uint threads);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool SetInformationJobObject(SafeFileHandle job, int type, ref Association info, int bytes);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetQueuedCompletionStatus(SafeFileHandle port, out uint message,
            out IntPtr key, out IntPtr process, uint wait);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern SafeProcessHandle OpenProcess(uint access, bool inherit, int pid);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetProcessTimes(SafeProcessHandle process, out long created, out long exit,
            out long kernel, out long user);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern uint WaitForSingleObject(SafeProcessHandle process, uint timeout);

        public sealed class DriverStart {
            internal readonly SafeProcessHandle handle;
            public string Program { get; }
            public int Pid { get; }
            public long Created { get; }
            public bool Exited {
                get {
                    switch (WaitForSingleObject(handle, 0)) {
                        case 0: return true;
                        case 258: return false;
                        default: throw new Win32Exception(Marshal.GetLastWin32Error());
                    }
                }
            }
            // 仅在原句柄已收到退出信号后读时间。不能用延迟轮询的时刻代替退出时刻。
            public long ExitFileTime {
                get {
                    if (!Exited) return 0;
                    if (!GetProcessTimes(handle, out long start, out long end, out _, out _) ||
                        start != Created || end < Created)
                        throw new InvalidOperationException("Invalid child exit identity");
                    return end;
                }
            }
            public bool ExitedAfter(long deadline) => ExitFileTime > deadline;
            internal DriverStart(SafeProcessHandle handle, string program, int pid, long created) {
                this.handle = handle;
                Program = program;
                Pid = pid;
                Created = created;
            }
        }
        // 到达检查点时即取状态。等待补齐进程加入通知时，不重读已核过的句柄来改判。
        public sealed class DriverState {
            public string Program { get; }
            public int Pid { get; }
            public long Created { get; }
            public bool Exited { get; }
            internal DriverState(DriverStart process) {
                Program = process.Program;
                Pid = process.Pid;
                Created = process.Created;
                Exited = process.Exited;
            }
        }
        public sealed class Launches {
            public uint Total { get; }
            public uint Received { get; }
            public DriverState[] Drivers { get; }
            internal Launches(uint total, uint received, DriverState[] drivers) {
                Total = total;
                Received = received;
                Drivers = drivers;
            }
        }

        readonly object gate = new object();
        readonly HashSet<string> images = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        readonly List<DriverStart> drivers = new List<DriverStart>();
        SafeFileHandle port;
        Thread reader;
        volatile bool stopping;
        uint received;
        bool incomplete;

        void Observe() {
            port = CreateIoCompletionPort(new IntPtr(-1),IntPtr.Zero,IntPtr.Zero,1);
            if (port.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error());
            var link = new Association { Key=new IntPtr(1), Port=port.DangerousGetHandle() };
            // JobObjectAssociateCompletionPortInformation，在第一个进程加入之前绑定。
            if (!SetInformationJobObject(job,7,ref link,Marshal.SizeOf<Association>()))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            reader = new Thread(Read) { IsBackground=true };
            reader.Start();
        }
        public void RegisterDrivers(string acp, string codex) {
            if (reader == null || !System.IO.Path.IsPathFullyQualified(acp) ||
                !System.IO.Path.IsPathFullyQualified(codex)) throw new InvalidOperationException("No driver observer");
            lock (gate) {
                images.Add(acp);
                images.Add(codex);
            }
        }
        void Read() {
            while (!stopping) {
                if (!GetQueuedCompletionStatus(port,out uint message,out IntPtr key,out IntPtr value,100)) {
                    if (Marshal.GetLastWin32Error() == 258) continue;
                    lock (gate) { incomplete = true; Monitor.PulseAll(gate); }
                    return;
                }
                if (message != 6) continue; // JOB_OBJECT_MSG_NEW_PROCESS
                bool verified = false;
                try {
                    if (key != new IntPtr(1)) throw new InvalidOperationException();
                    Capture(value.ToInt32());
                    verified = true;
                } catch (Exception) {
                    // 短进程已消失、无权核对或身份不明都不接受。继续观察后续进程以便收尾。
                }
                lock (gate) {
                    incomplete |= !verified;
                    received++;
                    Monitor.PulseAll(gate);
                }
            }
        }

        void Capture(int id) {
            // 先确认作业归属，再读映像。只保留专用副本的查询、同步句柄，不按名称操作其他进程。
            var handle = OpenProcess(0x00101000,false,id); // SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
            try {
                if (handle.IsInvalid || !IsProcessInJob(handle.DangerousGetHandle(),job,out bool included) || !included)
                    throw new InvalidOperationException("Unverified job member");
                string image = Image(handle.DangerousGetHandle());
                lock (gate) if (!images.Contains(image)) return;
                if (!GetProcessTimes(handle,out long created,out _,out _,out _) || created <= 0)
                    throw new InvalidOperationException("Missing driver identity");
                lock (gate) {
                    foreach (var item in drivers) {
                        if (item.Pid == id && item.Created == created) return;
                    }
                    drivers.Add(new DriverStart(handle,image,id,created));
                    handle = null;
                }
            } finally { handle?.Dispose(); }
        }

        // 非阻塞地取得本轮保留的查询句柄。与下面的创建数对账分别进行。
        public DriverStart[] ObservedProcesses() {
            lock (gate) return drivers.ToArray();
        }

        public Launches Snapshot() {
            if (reader == null) throw new InvalidOperationException("Driver observation is inactive");
            var clock = Stopwatch.StartNew();
            var states = new List<DriverState>();
            lock (gate) {
                while (true) {
                    while (states.Count < drivers.Count) states.Add(new DriverState(drivers[states.Count]));
                    uint total = Total();
                    if (incomplete || received > total) throw new InvalidOperationException("Unknown job process");
                    if (received == total && total > 0) return new Launches(total,received,states.ToArray());
                    if (clock.ElapsedMilliseconds >= 2000) throw new TimeoutException("Missing process notification");
                    Monitor.Wait(gate,25);
                }
            }
        }

        // 即使消息或审计失败也补查在场的进程。补查不得把受损的证据改判为通过。
        public DriverStart[] CleanupCandidates() {
            foreach (int id in Members()) {
                try { Capture(id); }
                catch (Exception) { lock (gate) incomplete = true; }
            }
            lock (gate) return drivers.ToArray();
        }
        void CloseObserver() {
            stopping = true;
            if (reader != null && reader.IsAlive && !reader.Join(2000))
                throw new TimeoutException("Driver observer did not exit");
            port?.Dispose();
            lock (gate) foreach (var item in drivers) item.handle.Dispose();
        }
    }
}
