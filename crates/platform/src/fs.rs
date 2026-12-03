//! 跨平台只读共享删除文件打开原语。
//!
//! 供 `auriga-blob` 协议处理器及并发读/删文件场景使用：Windows 下显式允许
//! `FILE_SHARE_READ | FILE_SHARE_DELETE`，避免只读打开期间阻塞删除或替换文件；
//! Unix 下基于标准只读文件描述符，天然支持已打开句柄在 `unlink` 后继续读完。

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// 以只读且允许并发读取与删除的模式打开指定路径文件。
///
/// - **Windows**：使用 `FILE_SHARE_READ | FILE_SHARE_DELETE` 打开只读句柄；
/// - **Linux / macOS**：常规只读打开（POSIX `unlink` 后既有描述符仍可无阻塞读完）。
///
/// # Errors
///
/// 文件不存在（`io::ErrorKind::NotFound`）、权限不足或底层打开失败时返回 [`io::Error`]。
pub fn open_readonly_share_delete(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        const FILE_SHARE_DELETE: u32 = 0x4;
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn open_readonly_share_delete_supports_reading_after_unlink_and_reports_not_found() {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        let dir =
            std::env::temp_dir().join(format!("auriga-fs-share-{}-{id:x}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());

        let missing = dir.join("missing.bin");
        let missing_err = open_readonly_share_delete(&missing).err();
        assert_eq!(
            missing_err.as_ref().map(io::Error::kind),
            Some(io::ErrorKind::NotFound)
        );

        let file_path = dir.join("sample.bin");
        let payload: Vec<u8> = (0..(160 * 1024))
            .map(|i| u8::try_from((i * 31 + 7) % 251).unwrap_or(0))
            .collect();
        assert!(std::fs::write(&file_path, &payload).is_ok());

        let Ok(mut file) = open_readonly_share_delete(&file_path) else {
            unreachable!("打开存在的样本文件必须成功");
        };

        let mut head = vec![0_u8; 32 * 1024];
        assert!(file.read_exact(&mut head).is_ok());
        assert_eq!(head.as_slice(), &payload[..32 * 1024]);

        // 保持句柄打开期间删除磁盘路径。
        assert!(
            std::fs::remove_file(&file_path).is_ok(),
            "保持共享删除只读句柄期间必须允许删除原磁盘文件"
        );

        let mut tail = Vec::new();
        assert!(file.read_to_end(&mut tail).is_ok());
        assert_eq!(tail.as_slice(), &payload[32 * 1024..]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
