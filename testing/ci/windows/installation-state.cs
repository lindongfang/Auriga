// Read-only observer for a disposable x64 test account. No configuration or repair APIs.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace AurigaChecks {
    public static class Installation {
        [DllImport("msi.dll", CharSet=CharSet.Unicode)]
        static extern uint MsiGetProductInfoEx(string product, string user, int context,
            string property, StringBuilder value, ref int length);
        [DllImport("msi.dll", CharSet=CharSet.Unicode)]
        static extern int MsiGetComponentPathEx(string product, string component, string user,
            int context, StringBuilder path, ref int length);
        [DllImport("msi.dll", CharSet=CharSet.Unicode)]
        static extern uint MsiEnumRelatedProducts(string family, uint reserved, uint index, StringBuilder product);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern SafeFileHandle CreateFile(string path, uint access, FileShare share,
            IntPtr security, FileMode disposition, uint flags, IntPtr template);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetFileInformationByHandle(SafeFileHandle file, out Information info);
        [StructLayout(LayoutKind.Sequential)]
        struct Information {
            public FileAttributes Attributes;
            public System.Runtime.InteropServices.ComTypes.FILETIME Created, Accessed, Written;
            public uint Volume, SizeHigh, SizeLow, Links, High, Low;
        }

        public static string[] Related(string family) {
            var result = new List<string>();
            var product = new StringBuilder(39);
            for (uint index = 0; index < 64; index++) {
                uint code = MsiEnumRelatedProducts(family, 0, index, product);
                if (code == 259) { result.Sort(StringComparer.Ordinal); return result.ToArray(); }
                if (code != 0) throw new Win32Exception((int)code);
                result.Add(product.ToString());
            }
            throw new InvalidDataException("Unexpected family size");
        }
        public static string Property(string product, int context, string property) {
            var value = new StringBuilder(1024);
            int count = value.Capacity;
            uint result = MsiGetProductInfoEx(product, null, context, property, value, ref count);
            if (result == 1605) return null; // ERROR_UNKNOWN_PRODUCT
            if (result != 0) throw new Win32Exception((int)result);
            return value.ToString();
        }
        // The key path is a registry location. Record state separately from image verification.
        public static int Component(string product, string component) {
            var value = new StringBuilder(1024);
            int count = value.Capacity;
            return MsiGetComponentPathEx(product, component, null, 2, value, ref count);
        }
        public static string ObjectId(string path, bool directory) {
            const uint readAttributes = 0x80, openReparsePoint = 0x00200000, backupSemantics = 0x02000000;
            using (var h = CreateFile(path, readAttributes, FileShare.ReadWrite | FileShare.Delete,
                    IntPtr.Zero, FileMode.Open, openReparsePoint | backupSemantics, IntPtr.Zero)) {
                if (h.IsInvalid) {
                    int code = Marshal.GetLastWin32Error();
                    if (code == 2 || code == 3) return null;
                    throw new Win32Exception(code);
                }
                Information info;
                if (!GetFileInformationByHandle(h, out info)) throw new Win32Exception(Marshal.GetLastWin32Error());
                if ((info.Attributes & FileAttributes.ReparsePoint) != 0 ||
                    ((info.Attributes & FileAttributes.Directory) != 0) != directory ||
                    (!directory && info.Links != 1)) throw new InvalidDataException("Unexpected object");
                return String.Format("{0:X8}-{1:X8}-{2:X8}", info.Volume, info.High, info.Low);
            }
        }
    }

    // Independently read the fixed-layout x64 registration. Never expose a SID or arbitrary text.
    public sealed class Journal {
        public uint Operation, Version, Phase, Remaining, Deleting;
        public string Family, Product, Package, Outer, Inner, RootId, OuterId, InnerId;
        public bool SameUser;
        public Image Before, After;

        public sealed class Image {
            public uint Version;
            public string Package, Node, Desktop;
            internal Image(byte[] b, int offset) {
                Version = BitConverter.ToUInt32(b, offset);
                Package = Code(b, offset + 4, Version == 0);
                Node = BitConverter.ToString(b, offset + 82, 32).Replace("-", "");
                Desktop = BitConverter.ToString(b, offset + 114, 32).Replace("-", "");
            }
        }
        static string Code(byte[] b, int offset, bool optional) {
            string s = Encoding.Unicode.GetString(b, offset, 78).TrimEnd('\0');
            if (optional && s.Length == 0) return "";
            Guid id;
            if (s.Length != 38 || !Guid.TryParseExact(s, "B", out id)) throw new InvalidDataException("Invalid code");
            return id.ToString("B").ToUpperInvariant();
        }
        static string Id(byte[] b, int offset) {
            return String.Format("{0:X8}-{1:X8}-{2:X8}", BitConverter.ToUInt32(b, offset),
                BitConverter.ToUInt32(b, offset + 4), BitConverter.ToUInt32(b, offset + 8));
        }
        public Journal(byte[] b, string sid) {
            if (b.Length != 1212 || BitConverter.ToUInt32(b, 0) != 0x41550101 || Code(b, 708, true) != "")
                throw new InvalidDataException("Unexpected journal layout");
            Operation = BitConverter.ToUInt32(b, 4);
            Version = BitConverter.ToUInt32(b, 8);
            Family = Code(b, 12, false);
            Product = Code(b, 90, false);
            Package = Code(b, 168, false);
            SameUser = Encoding.Unicode.GetString(b, 246, 384).TrimEnd('\0') == sid;
            Outer = Code(b, 630, false);
            Before = new Image(b, 788);
            After = new Image(b, 936);
            Inner = Code(b, 1084, true);
            RootId = Id(b, 1164);
            OuterId = Id(b, 1176);
            InnerId = Id(b, 1188);
            Phase = BitConverter.ToUInt32(b, 1200);
            Remaining = BitConverter.ToUInt32(b, 1204);
            Deleting = BitConverter.ToUInt32(b, 1208);
        }
    }
}
