//! 三平台只写剪贴板原语封装边界（严格只写不读，零新增外部依赖，敏感缓冲写后清零）。
//!
//! - Windows：通过 Win32 `OpenClipboard` / `EmptyClipboard` / `SetClipboardData(CF_UNICODETEXT)`
//!   执行同步原子写入，精确感知外部进程独占锁定等系统拒绝，绝不调用任何剪贴板读取 API。
//! - macOS / Linux：桌面壳通过 `DesktopBootstrapState.native_clipboard_write = false` 显式回退至
//!   `WebView` 标准接口，避免引入常驻子进程或 GUI 库依赖；本模块提供统一跨平台错误类型与边界校验。

use std::fmt;

/// 单次写入系统剪贴板允许的最大 UTF-8 字节数（16 MiB），与临时载荷上限对齐。
pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// 剪贴板写入失败的脱敏分类（严禁包含任何剪贴板正文或原始系统异常文本）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipboardWriteError {
    /// 待写入正文超过安全字节上限。
    TooLarge,
    /// 主窗口未处于前台或句柄已失效，拒绝后台静默写入。
    Unfocused,
    /// 系统剪贴板正被其他进程独占，有界重试后仍无法打开。
    Busy,
    /// 底层系统清空、内存分配或提交失败。
    SystemFailed,
    /// 当前目标平台未启用宿主原生只写剪贴板原语。
    Unsupported,
}

impl ClipboardWriteError {
    /// 返回供 IPC 与前端统一归类的固定脱敏错误码。
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::TooLarge => "clipboard_too_large",
            Self::Unfocused => "clipboard_unfocused",
            Self::Busy => "clipboard_busy",
            Self::SystemFailed => "clipboard_write_failed",
            Self::Unsupported => "clipboard_unsupported",
        }
    }
}

impl fmt::Display for ClipboardWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ClipboardWriteError {}

/// Windows 剪贴板瞬时占用退避序列（毫秒）：覆盖系统剪贴板监听器短瞬打开，
/// 同时确保外部进程持续独占时在 ~60ms 内确定性失败。
#[cfg(any(windows, test))]
const OPEN_RETRY_DELAYS_MS: &[u64] = &[10, 20, 30];

#[cfg(any(windows, test))]
trait ClipboardBackend {
    fn open(&mut self) -> Result<(), ClipboardWriteError>;
    fn empty(&mut self) -> Result<(), ClipboardWriteError>;
    fn set_unicode(&mut self, utf16_nul: &[u16]) -> Result<(), ClipboardWriteError>;
    fn close(&mut self);
    fn sleep_ms(&mut self, ms: u64);
}

#[cfg(any(windows, test))]
fn write_with_backend<B: ClipboardBackend>(
    backend: &mut B,
    text: &str,
) -> Result<(), ClipboardWriteError> {
    use zeroize::Zeroize as _;

    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(ClipboardWriteError::TooLarge);
    }

    let mut utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let result = write_utf16_with_backend(backend, &utf16);
    utf16.zeroize();
    result
}

#[cfg(any(windows, test))]
fn write_utf16_with_backend<B: ClipboardBackend>(
    backend: &mut B,
    utf16_nul: &[u16],
) -> Result<(), ClipboardWriteError> {
    let mut attempt = 0_usize;
    loop {
        match backend.open() {
            Ok(()) => break,
            Err(ClipboardWriteError::Busy) => {
                let Some(&delay_ms) = OPEN_RETRY_DELAYS_MS.get(attempt) else {
                    return Err(ClipboardWriteError::Busy);
                };
                attempt += 1;
                backend.sleep_ms(delay_ms);
            }
            Err(other) => return Err(other),
        }
    }

    let write_res = backend
        .empty()
        .and_then(|()| backend.set_unicode(utf16_nul));
    backend.close();
    write_res
}

/// 判断给定 Windows 顶层主窗口句柄当前是否真实可见、未最小化且处于前台（含其 `WebView2` 子窗口）。
#[cfg(windows)]
#[must_use]
pub fn is_window_foreground_or_owned(hwnd: isize) -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsChild, IsIconic, IsWindow, IsWindowVisible,
    };

    if hwnd == 0 {
        return false;
    }
    let handle = hwnd as *mut c_void;
    // SAFETY: 仅向 Win32 窗口查询 API 传入调用方持有的窗口句柄，不解引用指针。
    unsafe {
        if IsWindow(handle) == 0 || IsWindowVisible(handle) == 0 || IsIconic(handle) != 0 {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        fg == handle || IsChild(handle, fg) != 0
    }
}

/// 同步向系统剪贴板写入纯文本，并在返回前清零传入的字符串缓冲区（严格只写不读）。
///
/// # Errors
///
/// 同 [`write_text_with_owner`]。
pub fn write_owned_text_with_owner(
    owner_hwnd: Option<isize>,
    mut text: String,
) -> Result<(), ClipboardWriteError> {
    use zeroize::Zeroize as _;

    let result = write_text_with_owner(owner_hwnd, &text);
    text.zeroize();
    result
}

/// 同步向系统剪贴板写入纯文本（严格只写不读）。
///
/// Windows 上要求传入有效的主窗口句柄 `owner_hwnd`（符合 Win32 `OpenClipboard` + `EmptyClipboard`
/// + `SetClipboardData` 规范）。非 Windows 平台校验长度上限后返回 [`ClipboardWriteError::Unsupported`]。
///
/// # Errors
///
/// 内容超限、窗口句柄无效、系统剪贴板被独占、底层系统写入失败或当前平台未启用时返回脱敏分类错误。
pub fn write_text_with_owner(
    owner_hwnd: Option<isize>,
    text: &str,
) -> Result<(), ClipboardWriteError> {
    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(ClipboardWriteError::TooLarge);
    }
    #[cfg(windows)]
    {
        win32::write_text(owner_hwnd, text)
    }
    #[cfg(not(windows))]
    {
        let _ = owner_hwnd;
        Err(ClipboardWriteError::Unsupported)
    }
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    use std::ptr;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{
        ERROR_INVALID_WINDOW_HANDLE, GetLastError, GlobalFree, HGLOBAL,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

    use super::{ClipboardBackend, ClipboardWriteError, write_with_backend};

    /// Win32 标准剪贴板格式：`CF_UNICODETEXT`。
    const CF_UNICODETEXT: u32 = 13;

    struct GlobalMemGuard {
        handle: HGLOBAL,
    }

    impl GlobalMemGuard {
        fn disarm(mut self) -> HGLOBAL {
            let handle = self.handle;
            self.handle = ptr::null_mut();
            handle
        }
    }

    impl Drop for GlobalMemGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: 仅在 `SetClipboardData` 尚未成功接管所有权时释放由本模块 `GlobalAlloc` 分配的句柄。
                unsafe {
                    let _ = GlobalFree(self.handle);
                }
            }
        }
    }

    struct Win32ClipboardBackend {
        owner: *mut c_void,
    }

    impl ClipboardBackend for Win32ClipboardBackend {
        fn open(&mut self) -> Result<(), ClipboardWriteError> {
            // SAFETY: `self.owner` 已通过 `IsWindow` 校验；`OpenClipboard` 仅尝试获取当前窗口站剪贴板锁。
            let opened = unsafe { OpenClipboard(self.owner) };
            if opened != 0 {
                return Ok(());
            }
            // SAFETY: 紧随失败的 Win32 调用读取线程最后错误码。
            let code = unsafe { GetLastError() };
            if code == ERROR_INVALID_WINDOW_HANDLE {
                Err(ClipboardWriteError::Unfocused)
            } else {
                Err(ClipboardWriteError::Busy)
            }
        }

        fn empty(&mut self) -> Result<(), ClipboardWriteError> {
            // SAFETY: 仅在同线程成功调用 `OpenClipboard` 后调用 `EmptyClipboard`。
            let ok = unsafe { EmptyClipboard() };
            if ok != 0 {
                Ok(())
            } else {
                Err(ClipboardWriteError::SystemFailed)
            }
        }

        fn set_unicode(&mut self, utf16_nul: &[u16]) -> Result<(), ClipboardWriteError> {
            let byte_len = utf16_nul
                .len()
                .checked_mul(std::mem::size_of::<u16>())
                .ok_or(ClipboardWriteError::TooLarge)?;
            // SAFETY: 分配可移动全局内存块用于 `SetClipboardData(CF_UNICODETEXT, hmem)`。
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) };
            if handle.is_null() {
                return Err(ClipboardWriteError::SystemFailed);
            }
            let guard = GlobalMemGuard { handle };

            // SAFETY: `guard.handle` 为刚分配的非空 `HGLOBAL`。
            let locked = unsafe { GlobalLock(guard.handle) };
            if locked.is_null() {
                return Err(ClipboardWriteError::SystemFailed);
            }
            // SAFETY: `locked` 指向至少 `byte_len` 字节的可写缓冲区，`utf16_nul` 与其不重叠。
            unsafe {
                ptr::copy_nonoverlapping(utf16_nul.as_ptr(), locked.cast::<u16>(), utf16_nul.len());
                let _ = GlobalUnlock(guard.handle);
            }

            // SAFETY: 同线程已持剪贴板锁且已清空，传入刚解锁的 `HGLOBAL`；仅当返回非空时系统接管内存所有权。
            let committed = unsafe { SetClipboardData(CF_UNICODETEXT, guard.handle) };
            if committed.is_null() {
                return Err(ClipboardWriteError::SystemFailed);
            }
            let _ = guard.disarm();
            Ok(())
        }

        fn close(&mut self) {
            // SAFETY: 与成功配对的 `OpenClipboard` 在同一线程成对释放。
            unsafe {
                let _ = CloseClipboard();
            }
        }

        fn sleep_ms(&mut self, ms: u64) {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }

    pub(super) fn write_text(
        owner_hwnd: Option<isize>,
        text: &str,
    ) -> Result<(), ClipboardWriteError> {
        let Some(raw) = owner_hwnd.filter(|&h| h != 0) else {
            return Err(ClipboardWriteError::Unfocused);
        };
        let owner = raw as *mut c_void;
        // SAFETY: 仅查询窗口句柄有效性，不解引用指针。
        if unsafe { IsWindow(owner) } == 0 {
            return Err(ClipboardWriteError::Unfocused);
        }
        let mut backend = Win32ClipboardBackend { owner };
        write_with_backend(&mut backend, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        busy_attempts: usize,
        fail_empty: bool,
        fail_set: bool,
        open_calls: usize,
        empty_calls: usize,
        close_calls: usize,
        slept_ms: Vec<u64>,
        written_utf16: Option<Vec<u16>>,
    }

    impl FakeBackend {
        fn new() -> Self {
            Self {
                busy_attempts: 0,
                fail_empty: false,
                fail_set: false,
                open_calls: 0,
                empty_calls: 0,
                close_calls: 0,
                slept_ms: Vec::new(),
                written_utf16: None,
            }
        }
    }

    impl ClipboardBackend for FakeBackend {
        fn open(&mut self) -> Result<(), ClipboardWriteError> {
            self.open_calls += 1;
            if self.open_calls <= self.busy_attempts {
                return Err(ClipboardWriteError::Busy);
            }
            Ok(())
        }

        fn empty(&mut self) -> Result<(), ClipboardWriteError> {
            self.empty_calls += 1;
            if self.fail_empty {
                return Err(ClipboardWriteError::SystemFailed);
            }
            Ok(())
        }

        fn set_unicode(&mut self, utf16_nul: &[u16]) -> Result<(), ClipboardWriteError> {
            if self.fail_set {
                return Err(ClipboardWriteError::SystemFailed);
            }
            self.written_utf16 = Some(utf16_nul.to_vec());
            Ok(())
        }

        fn close(&mut self) {
            self.close_calls += 1;
        }

        fn sleep_ms(&mut self, ms: u64) {
            self.slept_ms.push(ms);
        }
    }

    #[test]
    fn writes_exact_utf16_with_nul_for_multibyte_emoji_and_long_text() {
        let mut backend = FakeBackend::new();
        let sample = format!("  开头中文🚀\n{}\n结尾空白  ", "a".repeat(70_000));
        write_with_backend(&mut backend, &sample).expect("write ok");
        assert_eq!(backend.open_calls, 1);
        assert_eq!(backend.empty_calls, 1);
        assert_eq!(backend.close_calls, 1);
        assert!(backend.slept_ms.is_empty());

        let written = backend.written_utf16.expect("written");
        assert_eq!(written.last().copied(), Some(0));
        let decoded = String::from_utf16(&written[..written.len() - 1]).expect("valid utf16");
        assert_eq!(decoded, sample);
    }

    #[test]
    fn retries_transient_busy_then_succeeds() {
        let mut backend = FakeBackend::new();
        backend.busy_attempts = 2;
        write_with_backend(&mut backend, "recovered").expect("retry should succeed");
        assert_eq!(backend.open_calls, 3);
        assert_eq!(backend.slept_ms, vec![10, 20]);
        assert_eq!(backend.close_calls, 1);
    }

    #[test]
    fn rejects_persistent_exclusive_lock_without_touching_clipboard_or_leaking_text() {
        let mut backend = FakeBackend::new();
        backend.busy_attempts = 10;
        let err = write_with_backend(&mut backend, "SECRET_CLIPBOARD_MARKER_007")
            .expect_err("exclusive lock must fail");
        assert_eq!(err, ClipboardWriteError::Busy);
        assert_eq!(err.code(), "clipboard_busy");
        assert_eq!(backend.open_calls, OPEN_RETRY_DELAYS_MS.len() + 1);
        assert_eq!(backend.empty_calls, 0);
        assert_eq!(backend.close_calls, 0);
        assert!(backend.written_utf16.is_none());
        assert!(!err.to_string().contains("SECRET_CLIPBOARD_MARKER_007"));
        assert!(!format!("{err:?}").contains("SECRET_CLIPBOARD_MARKER_007"));
    }

    #[test]
    fn always_closes_clipboard_when_empty_or_set_fails() {
        for fail_empty in [true, false] {
            let mut backend = FakeBackend::new();
            backend.fail_empty = fail_empty;
            backend.fail_set = !fail_empty;
            let err = write_with_backend(&mut backend, "payload").expect_err("must fail");
            assert_eq!(err, ClipboardWriteError::SystemFailed);
            assert_eq!(backend.open_calls, 1);
            assert_eq!(backend.close_calls, 1);
        }
    }

    #[test]
    fn rejects_oversized_text_before_opening_clipboard() {
        let mut backend = FakeBackend::new();
        let huge = "x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1);
        let err = write_with_backend(&mut backend, &huge).expect_err("too large");
        assert_eq!(err, ClipboardWriteError::TooLarge);
        assert_eq!(backend.open_calls, 0);
        assert_eq!(backend.close_calls, 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_returns_unsupported() {
        assert_eq!(
            write_text_with_owner(None, "hello"),
            Err(ClipboardWriteError::Unsupported)
        );
    }

    /// 真实 Win32 跨线程剪贴板独占测试：
    /// 仅持锁（绝不清空、绝不读取、绝不覆盖用户现有剪贴板），确认真实 `OpenClipboard` 独占时
    /// `write_text_with_owner` 确定性返回 `Busy` 且系统剪贴板序列号严格不变。
    #[cfg(windows)]
    #[test]
    fn win32_real_exclusive_lock_returns_busy_without_modifying_clipboard() {
        use std::ffi::c_void;
        use std::sync::mpsc;
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardSequenceNumber, OpenClipboard,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE,
        };

        struct TempHwnd(*mut c_void);
        impl Drop for TempHwnd {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    // SAFETY: 销毁当前线程创建的临时仅消息窗口。
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        fn create_message_window() -> TempHwnd {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let title: Vec<u16> = "auriga-clip-test\0".encode_utf16().collect();
            // SAFETY: 使用系统内置 STATIC 类创建离屏 HWND_MESSAGE 仅消息窗口，不显示任何界面。
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    title.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null(), "CreateWindowExW(HWND_MESSAGE) failed");
            TempHwnd(hwnd)
        }

        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), &'static str>>();
        let (release_tx, release_rx) = mpsc::channel::<()>();

        let locker = std::thread::spawn(move || {
            let lock_win = create_message_window();
            // SAFETY: 仅调用 `OpenClipboard` 获取系统剪贴板锁，不调用 Empty/Get/SetClipboardData，零修改用户内容。
            let ok = unsafe { OpenClipboard(lock_win.0) };
            if ok == 0 {
                let _ = ready_tx.send(Err("无法在测试线程获取初始剪贴板锁"));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            let _ = release_rx.recv();
            // SAFETY: 与本线程成功配对的 `OpenClipboard` 成对释放。
            unsafe {
                let _ = CloseClipboard();
            }
            drop(lock_win);
        });

        let lock_res = ready_rx.recv().expect("locker thread ready");
        let seq_before = unsafe { GetClipboardSequenceNumber() };

        if lock_res.is_ok() {
            let writer_win = create_message_window();
            let err =
                write_text_with_owner(Some(writer_win.0 as isize), "SENSITIVE_WIN32_LOCK_SENTINEL")
                    .expect_err("held lock must reject write");
            let seq_after = unsafe { GetClipboardSequenceNumber() };
            assert_eq!(err, ClipboardWriteError::Busy);
            assert_eq!(seq_after, seq_before, "剪贴板被锁定时绝不得发生任何修改");
            assert!(!err.to_string().contains("SENSITIVE_WIN32_LOCK_SENTINEL"));
        }

        let _ = release_tx.send(());
        locker.join().expect("join locker thread");

        // 另验证无效/空句柄拒绝
        assert_eq!(
            write_text_with_owner(None, "x"),
            Err(ClipboardWriteError::Unfocused)
        );
        assert_eq!(
            write_text_with_owner(Some(0), "x"),
            Err(ClipboardWriteError::Unfocused)
        );
        assert!(!is_window_foreground_or_owned(0));
    }
}
