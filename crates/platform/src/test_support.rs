//! 供跨包进程回收测试探测进程是否仍在运行。
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(windows)]
#[must_use]
pub fn is_os_pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: 仅以最小只读权限探测给定 PID 是否仍处于运行态。
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return false;
    }
    let mut code = 0_u32;
    // SAFETY: `h` 为有效进程句柄，`code` 为有效可写指针。
    let ok = unsafe { GetExitCodeProcess(h, &raw mut code) };
    // SAFETY: 立即关闭只读探测句柄。
    unsafe { CloseHandle(h) };
    ok != 0 && code == STILL_ACTIVE as u32
}

#[cfg(unix)]
#[must_use]
pub fn is_os_pid_alive(pid: u32) -> bool {
    let Ok(pid_i32) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: 信号 0 仅向内核探测 PID 是否存活。
    if unsafe { libc::kill(pid_i32, 0) != 0 } {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        // Linux `/proc/<pid>/stat` 第 3 列为单字符状态，僵尸态 `Z` / 死亡态 `X` 表示已终止等待收割。
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        if let Some(after_comm) = stat
            .rfind(')')
            .and_then(|idx| stat.get(idx + 1..))
            .map(str::trim_start)
            && matches!(after_comm.as_bytes().first().copied(), Some(b'Z' | b'X'))
        {
            return false;
        }
    }
    true
}

/// 创建拒绝共享的测试句柄，模拟 Windows 文件占用。
///
/// # Errors
/// 返回创建或独占打开文件时的系统错误。
#[cfg(windows)]
pub fn create_exclusive_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(0)
        .open(path)
}
