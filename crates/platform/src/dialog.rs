//! Windows 桌面在主窗口建成前的固定提示。

use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};

/// 首次连接失败。只接受固定文案，不显示路径、连接内容或对端错误。
pub fn show_attachment_failure() {
    show_error("无法附着本机节点。请检查节点状态及版本，然后重试。");
}

/// 启动错误没有可用输出时，提示框只接受预定义阶段和系统码。
#[derive(Clone, Copy)]
pub enum StartupStage {
    Resolve,
    Log,
    Profile,
    Config,
    Build,
    Show,
}

pub fn show_startup_failure(stage: StartupStage, code: Option<i32>) {
    let label = match stage {
        StartupStage::Resolve => "无法解析启动目录",
        StartupStage::Log => "无法创建日志目录",
        StartupStage::Profile => "无法创建浏览器配置目录",
        StartupStage::Config => "无法加载桌面配置",
        StartupStage::Build => "无法创建主窗口",
        StartupStage::Show => "无法显示主窗口",
    };
    let message = match code {
        Some(code) if matches!(stage, StartupStage::Build | StartupStage::Show) => {
            format!("{label}。Windows 错误码 0x{code:08X}。")
        }
        Some(code) => format!("{label}。Windows 错误码 {code}。"),
        None => format!("{label}。"),
    };
    show_error(&message);
}

fn show_error(text: &str) {
    let title: Vec<u16> = "Auriga\0".encode_utf16().collect();
    let message: Vec<u16> = text.encode_utf16().chain([0]).collect();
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
