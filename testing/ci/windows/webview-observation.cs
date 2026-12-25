// 仅供独占的 Windows 实窗验收。只读指定进程的可见对话框，不保留标题、正文或路径。
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace AurigaChecks {
    public sealed class WebViewNotice {
        delegate bool Visit(IntPtr hwnd, IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumWindows(Visit callback, IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Visit callback, IntPtr data);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr hwnd);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int size);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int size);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint message, IntPtr w, IntPtr l);

        public int Pid { get; }
        public IntPtr Window { get; }
        readonly IntPtr button, label;
        WebViewNotice(int pid, IntPtr dialog, IntPtr button, IntPtr label) {
            Pid = pid;
            Window = dialog;
            this.button = button;
            this.label = label;
        }

        static string Text(IntPtr hwnd, bool className = false) {
            var buffer = new StringBuilder(1024);
            int length = className ? GetClassName(hwnd, buffer, buffer.Capacity) :
                GetWindowText(hwnd, buffer, buffer.Capacity);
            return length >= buffer.Capacity - 1 ? "" : buffer.ToString();
        }

        public static bool Matches(string title, string body, string root, int labels, int buttons) {
            if (labels != 1 || buttons != 1 || title != "无法创建数据目录" ||
                !body.StartsWith("Microsoft Edge", StringComparison.Ordinal) ||
                !System.IO.Path.IsPathFullyQualified(root)) return false;
            // 该版本的系统框最多给出 259 个路径码元。必须包含本轮独占目录的完整随机标记。
            string target = root + @"\webview-profile\EBWebView";
            string prefix = target.Substring(0, Math.Min(259, target.Length));
            return System.Text.RegularExpressions.Regex.IsMatch(prefix, @"\\target\\q[0-9a-f]{8}\\") &&
                body.EndsWith(prefix, StringComparison.Ordinal);
        }

        public static bool CanConfirm(long elapsed, bool previouslySent) {
            return !previouslySent && elapsed >= 0 && elapsed < 10000;
        }

        public static WebViewNotice Find(int pid, string root) {
            var dialogs = new List<IntPtr>();
            if (!EnumWindows((hwnd, _) => {
                GetWindowThreadProcessId(hwnd, out int owner);
                if (owner == pid && IsWindowVisible(hwnd) && Text(hwnd, true) == "#32770") dialogs.Add(hwnd);
                return true;
            }, IntPtr.Zero)) throw new InvalidOperationException("Cannot enumerate WebView dialogs");
            if (dialogs.Count == 0) return null;
            if (dialogs.Count != 1) throw new InvalidOperationException("Ambiguous WebView dialogs");
            var dialog = dialogs[0];
            if (!IsWindowEnabled(dialog)) return null;
            uint thread = GetWindowThreadProcessId(dialog, out int current);
            if (thread == 0 || current != pid) return null;
            var buttons = new List<IntPtr>();
            var labels = new List<IntPtr>();
            EnumChildWindows(dialog, (child, _) => {
                if (GetWindowThreadProcessId(child, out int owner) != thread || owner != pid ||
                    !IsWindowVisible(child)) return true;
                string cls = Text(child, true);
                if (cls == "Button") buttons.Add(child);
                if (cls == "Static" && Text(child).Length > 0) labels.Add(child);
                return true;
            }, IntPtr.Zero);
            if (buttons.Count != 1 || labels.Count != 1) return null;
            var button = buttons[0];
            if (!IsWindowEnabled(button) || GetDlgCtrlID(button) != 2 || Text(button) != "确定" ||
                !Matches(Text(dialog), Text(labels[0]), root, labels.Count, buttons.Count)) return null;
            return new WebViewNotice(pid, dialog, button, labels[0]);
        }

        public void Confirm(string root, Stopwatch clock) {
            var now = Find(Pid, root);
            if (now == null || now.Window != Window || now.button != button || now.label != label ||
                !CanConfirm(clock.ElapsedMilliseconds, false) ||
                !PostMessageW(button, 0x00F5, IntPtr.Zero, IntPtr.Zero)) // BM_CLICK
                throw new InvalidOperationException("Cannot confirm WebView directory error");
        }
    }
}
