// Windows 本机通道的独立存活检查。只由专用测试进程使用，不信任命令输出的进程号。
using System;
using System.ComponentModel;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace AurigaChecks {
    public static class TestEndpoint {
        [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
        static extern bool WaitNamedPipeW(string path, uint milliseconds);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetNamedPipeServerProcessId(SafePipeHandle pipe, out uint pid);

        // 与平台 LocalOwnerEndpoint::for_data_dir 对同一原始参数的 UTF-8 字节计算相同的短标签。
        static string Name(string root) {
            if (!System.IO.Path.IsPathFullyQualified(root)) throw new ArgumentException("Test root required");
            ulong hash = 0xcbf29ce484222325UL;
            foreach (byte value in Encoding.UTF8.GetBytes(root))
                hash = unchecked((hash ^ value) * 0x100000001b3UL);
            return "auriga-" + hash.ToString("x16");
        }
        public static bool Exists(string root) {
            if (WaitNamedPipeW(@"\\.\pipe\" + Name(root), 1)) return true;
            int error = Marshal.GetLastWin32Error();
            if (error == 2) return false;
            if (error == 121 || error == 231) return true; // busy
            throw new Win32Exception(error);
        }
        public static int Peer(string root) {
            using var stream = new NamedPipeClientStream(".", Name(root), PipeDirection.InOut);
            stream.Connect(250);
            if (!GetNamedPipeServerProcessId(stream.SafePipeHandle, out uint pid) || pid == 0)
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return checked((int)pid);
        }
    }
}
