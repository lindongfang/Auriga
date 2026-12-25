// 只用 Restart Manager 查询本轮三个文件的持有者。绝不调用关停或重启接口。
// https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace AurigaChecks {
    public static class FileUsers {
        [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode, Pack=4)]
        struct Holder {
            internal uint pid, createdLow, createdHigh;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] internal string app;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] internal string service;
            internal uint type, status, session, restartable;
        }

        [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern int RmStartSession(out uint session, uint flags, StringBuilder key);
        [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern int RmRegisterResources(uint session, uint count, string[] files,
            uint apps, IntPtr processes, uint services, IntPtr names);
        [DllImport("rstrtmgr.dll", ExactSpelling=true)]
        static extern int RmGetList(uint session, out uint needed, ref uint used,
            [Out] Holder[] holders, out uint reboot);
        [DllImport("rstrtmgr.dll", ExactSpelling=true)]
        static extern int RmEndSession(uint session);
        [DllImport("advapi32.dll", SetLastError=true)]
        static extern bool OpenProcessToken(IntPtr process, uint access, out SafeAccessTokenHandle token);

        static void Check(int status) {
            if (status != 0) throw new Win32Exception(status);
        }

        public static bool SameUser(Process child) {
            if (!OpenProcessToken(child.Handle, 0x0008, out var token))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            using (token)
            using (var target = new WindowsIdentity(token.DangerousGetHandle()))
            using (var own = WindowsIdentity.GetCurrent())
            using (var current = Process.GetCurrentProcess())
                return target.User != null && target.User.Equals(own.User)
                    && child.SessionId == current.SessionId;
        }

        public static void RequireSingleHolder(string path, Process child) {
            Check(RmStartSession(out uint session, 0, new StringBuilder(33)));
            try {
                Check(RmRegisterResources(session, 1, new []{path}, 0, IntPtr.Zero, 0, IntPtr.Zero));
                var holders = new Holder[4];
                uint count = (uint)holders.Length;
                Check(RmGetList(session, out _, ref count, holders, out uint reboot));
                long created = ((long)holders[0].createdHigh << 32) | holders[0].createdLow;
                if (count != 1 || reboot != 0 || child.HasExited || holders[0].pid != child.Id ||
                        created != child.StartTime.ToFileTimeUtc())
                    throw new InvalidOperationException("Unexpected holder(s) for "
                        + System.IO.Path.GetFileName(path) + ", count=" + count + ", reboot=" + reboot);
            } finally { Check(RmEndSession(session)); }
        }
    }
}
