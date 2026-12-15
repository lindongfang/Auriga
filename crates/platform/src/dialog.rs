//! Windows 桌面在主窗口建成前的固定提示。

use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};

/// 首次连接失败。只接受固定文案，不显示路径、连接内容或对端错误。
pub fn show_attachment_failure() {
    let title: Vec<u16> = "Auriga\0".encode_utf16().collect();
    let message: Vec<u16> = "无法附着本机节点。请检查节点状态及版本，然后重试。\0"
        .encode_utf16()
        .collect();
    // SAFETY: 两个以 NUL 结尾的 UTF-16 缓冲区在同步调用返回前均有效。此时还没有父窗口。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}
