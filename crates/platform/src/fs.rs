//! 跨平台只读文件系统原语（共享删除打开与卷可用空间探测）。
//!
//! - `open_readonly_share_delete`：供 `auriga-blob` 协议处理器及并发读/删文件场景使用（Windows 下显式允许
//!   `FILE_SHARE_READ | FILE_SHARE_DELETE`；Unix 下基于标准只读文件描述符）；
//! - `available_disk_space_bytes`：基于三平台系统原生接口（Windows `GetDiskFreeSpaceExW`、
//!   Unix `libc::statvfs`）查询目标路径所在卷对当前普通用户的可用字节数。

pub mod controlled;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use crate::error::PlatformError;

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

/// 查询目标路径所在磁盘卷对当前普通用户的可用剩余字节数。
///
/// 若 `path` 指向尚未创建的子目录，将沿 [`Path::ancestors`] 自动回溯至首个已存在的目录探测，
/// 全程只读、绝不创建任何新目录。
///
/// # Errors
///
/// 当输入路径为空、包含空字符/空字节、没有任何可访问的存在祖先目录，或底层操作系统查询失败时，
/// 返回语义化 [`PlatformError`]。
pub fn available_disk_space_bytes(path: &Path) -> Result<u64, PlatformError> {
    if path.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "探测可用磁盘空间时输入路径不能为空",
        });
    }

    // 在回溯祖先之前先拦截内部空字节/空字符，防止合法父目录掩盖非法路径。
    validate_no_interior_nul(path)?;

    let target_dir = path
        .ancestors()
        .find(|candidate| !candidate.as_os_str().is_empty() && candidate.is_dir())
        .ok_or(PlatformError::InvalidPath {
            context: "探测可用磁盘空间时未找到任何已存在的祖先目录",
        })?;

    query_available_space_platform(target_dir)
}

#[cfg(windows)]
fn validate_no_interior_nul(path: &Path) -> Result<(), PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    if path.as_os_str().encode_wide().any(|unit| unit == 0) {
        return Err(PlatformError::InvalidPath {
            context: "探测可用磁盘空间时路径包含非法空字符",
        });
    }
    Ok(())
}

#[cfg(unix)]
fn validate_no_interior_nul(path: &Path) -> Result<(), PlatformError> {
    use std::os::unix::ffi::OsStrExt;
    if path.as_os_str().as_bytes().contains(&0) {
        return Err(PlatformError::InvalidPath {
            context: "探测可用磁盘空间时路径包含非法空字节",
        });
    }
    Ok(())
}

#[cfg(windows)]
fn query_available_space_platform(dir: &Path) -> Result<u64, PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(PlatformError::InvalidPath {
            context: "探测可用磁盘空间时路径包含非法空字符",
        });
    }
    wide.push(0);

    let mut free_bytes_available: u64 = 0;
    // SAFETY: `wide` 为以 `\0` 结尾的 UTF-16 目录路径，`free_bytes_available` 指向有效可写 `u64`，
    // 其余两个输出参数按 Win32 API 文档允许传空指针。
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free_bytes_available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(PlatformError::io(
            "调用 GetDiskFreeSpaceExW 查询可用磁盘空间",
            io::Error::last_os_error(),
        ));
    }
    Ok(free_bytes_available)
}

#[cfg(unix)]
fn query_available_space_platform(dir: &Path) -> Result<u64, PlatformError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path =
        CString::new(dir.as_os_str().as_bytes()).map_err(|_| PlatformError::InvalidPath {
            context: "探测可用磁盘空间时路径包含非法空字节",
        })?;

    // SAFETY: `libc::statvfs` 为 C POD 结构体，全零初始化后交由系统调用填充。
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path.as_ptr()` 为有效以 `\0` 结尾路径，`&raw mut stat` 指向有效可写结构体。
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &raw mut stat) };
    if rc != 0 {
        return Err(PlatformError::io(
            "调用 statvfs 查询可用磁盘空间",
            io::Error::last_os_error(),
        ));
    }

    // macOS 上 `libc::fsblkcnt_t` 为 `u32`，Linux 上为 `u64`；`f_frsize` 为 `c_ulong`（无符号），均无损宽化为 `u64`。
    #[allow(clippy::useless_conversion)]
    let avail_blocks = u64::from(stat.f_bavail);
    #[allow(clippy::useless_conversion)]
    let fragment_size = u64::from(stat.f_frsize);

    avail_blocks.checked_mul(fragment_size).ok_or_else(|| {
        PlatformError::io(
            "计算可用磁盘字节总数",
            io::Error::new(io::ErrorKind::InvalidData, "可用字节数乘法溢出"),
        )
    })
}

/// 判断路径是否为普通文件，在 Unix 上还需设置执行位。
#[must_use]
pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// 仅 Windows 的共享模式冲突，不包含拒绝访问、字节锁或其他删除错误。
#[must_use]
pub fn is_windows_sharing_violation(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(32)
}

#[test]
fn sharing_violation_is_not_the_remove_retry_policy() {
    for code in [2, 5, 32, 33, 145, 170, 1224] {
        assert_eq!(
            is_windows_sharing_violation(&io::Error::from_raw_os_error(code)),
            cfg!(windows) && code == 32
        );
    }
}

/// 判断删除时的系统错误是否允许在调用方预算内重试。
#[must_use]
pub fn is_transient_remove_io_error(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        if let Some(code) = err.raw_os_error() {
            // 5=ERROR_ACCESS_DENIED（Windows 删除竞争/扫描占锁常见返回）,
            // 32=ERROR_SHARING_VIOLATION, 33=ERROR_LOCK_VIOLATION,
            // 145=ERROR_DIR_NOT_EMPTY, 170=ERROR_BUSY, 1224=ERROR_USER_MAPPED_FILE
            if matches!(code, 5 | 32 | 33 | 145 | 170 | 1224) {
                return true;
            }
            return matches!(
                err.kind(),
                io::ErrorKind::DirectoryNotEmpty
                    | io::ErrorKind::ResourceBusy
                    | io::ErrorKind::ExecutableFileBusy
            );
        }
        matches!(
            err.kind(),
            io::ErrorKind::PermissionDenied
                | io::ErrorKind::DirectoryNotEmpty
                | io::ErrorKind::ResourceBusy
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::Interrupted
                | io::ErrorKind::ExecutableFileBusy
        )
    }

    #[cfg(not(windows))]
    {
        if let Some(code) = err.raw_os_error() {
            return code == libc::EBUSY
                || code == libc::ENOTEMPTY
                || code == libc::EAGAIN
                || code == libc::EWOULDBLOCK
                || code == libc::EINTR
                || code == libc::ETXTBSY;
        }
        matches!(
            err.kind(),
            io::ErrorKind::DirectoryNotEmpty
                | io::ErrorKind::ResourceBusy
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::Interrupted
                | io::ErrorKind::ExecutableFileBusy
        )
    }
}

#[cfg(all(test, unix))]
#[test]
fn classify_unix_delete_errors() {
    for code in [
        libc::EBUSY,
        libc::ENOTEMPTY,
        libc::EAGAIN,
        libc::EINTR,
        libc::ETXTBSY,
    ] {
        assert!(is_transient_remove_io_error(&io::Error::from_raw_os_error(
            code
        )));
    }
    assert!(!is_transient_remove_io_error(
        &io::Error::from_raw_os_error(libc::EACCES)
    ));
}

pub use controlled::{DirectoryIdentity, TreeCleanup};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn wgit_expired_cleanup_preserves_target() {
        let root = controlled::Directory::temporary("auri-b").unwrap();
        let fixture = root.directory().path().to_owned();
        drop(root);
        let base = &fixture.join("base");
        std::fs::create_dir(base).unwrap();
        let path = base.join("target");
        std::fs::create_dir(&path).unwrap();
        let parent = DirectoryIdentity::open(base).unwrap();
        let target = DirectoryIdentity::open(&path).unwrap();
        let mut budget = controlled::Budget::until(std::time::Instant::now());
        assert!(budget.check().is_err());
        assert_eq!(
            TreeCleanup::bind(&parent, &target, &path, &mut budget)
                .err()
                .unwrap()
                .kind,
            controlled::Kind::Budget
        );
        drop(target);
        drop(parent);
        let preserved = path.exists();
        if preserved {
            std::fs::remove_dir(&path).unwrap();
        }
        std::fs::remove_dir(base).unwrap();
        std::fs::remove_dir(fixture).unwrap();
        assert!(preserved);
    }
    #[test]
    fn wgit_ordinary_depth_budget() {
        let root = controlled::Directory::temporary("auri-depth").unwrap();
        let fixture = root.directory().path().to_owned();
        drop(root);
        let base = &fixture.join("base");
        std::fs::create_dir(base).unwrap();
        let path = base.join("ordinary");
        let deep = (0..34).fold(path.clone(), |p, _| p.join("d"));
        std::fs::create_dir_all(&deep).unwrap();
        let parent = DirectoryIdentity::open(base).unwrap();
        let target = DirectoryIdentity::open(&path).unwrap();
        let mut budget = controlled::Budget::default();
        let report = TreeCleanup::bind(&parent, &target, &path, &mut budget)
            .unwrap()
            .remove();
        let stopped =
            report.unknown_total && report.by_kind.contains_key(&controlled::Kind::Budget);
        drop(target);
        drop(parent);
        let preserved = deep.exists();
        if path.exists() {
            std::fs::remove_dir_all(&path).unwrap();
        }
        std::fs::remove_dir(base).unwrap();
        std::fs::remove_dir(fixture).unwrap();
        assert!(stopped && preserved);
    }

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

    #[test]
    fn plat_021_available_disk_space_bytes_handles_existing_ancestor_and_invalid_paths() {
        let id = crate::random::generate_host_boot_id().unwrap_or(2);
        let existing_dir =
            std::env::temp_dir().join(format!("auriga-plat021-{}-{id:x}", std::process::id()));
        assert!(std::fs::create_dir_all(&existing_dir).is_ok());

        // 1. 已存在目录应成功返回非零可用字节数。
        let direct_bytes = available_disk_space_bytes(&existing_dir);
        assert!(
            matches!(direct_bytes, Ok(bytes) if bytes > 0),
            "已存在目录必须返回非零可用空间：{direct_bytes:?}"
        );

        // 2. 尚未创建的多级子目录应沿 ancestors() 回溯至父目录且不创建任何目录。
        let uncreated_nested = existing_dir
            .join("uncreated-level-1")
            .join("uncreated-level-2");
        assert!(!uncreated_nested.exists());
        let nested_bytes = available_disk_space_bytes(&uncreated_nested);
        assert!(
            matches!(nested_bytes, Ok(bytes) if bytes > 0),
            "未建多级子目录应成功回溯祖先并返回非零可用空间：{nested_bytes:?}"
        );
        assert!(
            !existing_dir.join("uncreated-level-1").exists(),
            "探测过程不得在磁盘创建任何新目录"
        );

        // 3. 空路径与无存在祖先的非法路径必须返回结构化 PlatformError。
        assert!(
            matches!(
                available_disk_space_bytes(Path::new("")),
                Err(PlatformError::InvalidPath { .. })
            ),
            "空路径必须返回 InvalidPath"
        );

        let orphan_rel = Path::new("auriga-nonexistent-relative-root/nested/leaf");
        assert!(
            matches!(
                available_disk_space_bytes(orphan_rel),
                Err(PlatformError::InvalidPath { .. })
            ),
            "无任何存在祖先的相对路径必须返回 InvalidPath"
        );

        #[cfg(windows)]
        {
            // 在 Windows 查找一个确定未挂载的盘符以验证不存在根前缀报错。
            let missing_drive = ('Q'..='Z')
                .map(|letter| {
                    std::path::PathBuf::from(format!("{letter}:\\auriga-missing-vol\\sub"))
                })
                .find(|candidate| {
                    !candidate
                        .ancestors()
                        .any(|a| !a.as_os_str().is_empty() && a.exists())
                });
            if let Some(missing_path) = missing_drive {
                assert!(
                    matches!(
                        available_disk_space_bytes(&missing_path),
                        Err(PlatformError::InvalidPath { .. })
                    ),
                    "不存在的盘符路径必须返回 InvalidPath"
                );
            }
        }

        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            let mut bad_bytes = existing_dir.as_os_str().as_bytes().to_vec();
            bad_bytes.extend_from_slice(b"/bad\0leaf");
            let nul_path = Path::new(OsStr::from_bytes(&bad_bytes));
            assert!(
                matches!(
                    available_disk_space_bytes(nul_path),
                    Err(PlatformError::InvalidPath { .. })
                ),
                "含空字节的路径必须返回 InvalidPath"
            );
        }

        let _ = std::fs::remove_dir_all(&existing_dir);
    }
}

/// 在受信目录下逐级打开一个分片和一个普通文件，不跟随链接。
/// # Errors
/// 拒绝绝对路径、多级名称、链接、重解析点、非常规文件和打开失败。
pub fn open_sharded_file(root: &Path, shard: &str, name: &str) -> io::Result<File> {
    for part in [shard, name] {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let file = open_components(root, shard, name)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

#[cfg(unix)]
fn open_components(root: &Path, shard: &str, name: &str) -> io::Result<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::OpenOptionsExt;
    fn child(parent: &File, part: &str, flags: i32) -> io::Result<File> {
        let key = std::ffi::CString::new(part)?;
        // SAFETY: parent 和 NUL 结尾名称在调用期间有效，不传入 O_CREAT。
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                key.as_ptr(),
                flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat 成功后独占新描述符，所有权转交给 File。
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(root)?;
    let dir = child(&root, shard, libc::O_DIRECTORY)?;
    child(&dir, name, libc::O_NONBLOCK)
}

#[cfg(windows)]
fn open_components(root: &Path, shard: &str, name: &str) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_READ,
    };
    fn checked(path: &Path, directory: bool) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.read(true)
            .share_mode(if directory {
                FILE_SHARE_READ
            } else {
                FILE_SHARE_READ | FILE_SHARE_DELETE
            })
            .custom_flags(
                FILE_FLAG_OPEN_REPARSE_POINT
                    | if directory {
                        FILE_FLAG_BACKUP_SEMANTICS
                    } else {
                        0
                    },
            );
        let f = opts.open(path)?;
        let meta = f.metadata()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || meta.is_dir() != directory
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(f)
    }
    // 打开叶句柄前，两个目录句柄均禁止写入或替换。
    let _base = checked(root, true)?;
    let dir = root.join(shard);
    let _shard = checked(&dir, true)?;
    checked(&dir.join(name), false)
}

#[cfg(test)]
mod shard_tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn trns_040_shard_rejects_traversal_and_holds_verified_handle() -> io::Result<()> {
        let base = std::env::temp_dir().join(format!("auri-shard-{}", std::process::id()));
        std::fs::create_dir(&base)?;
        let dir = base.join("ab");
        std::fs::create_dir(&dir)?;
        std::fs::write(dir.join("abc"), b"first")?;
        let mut f = open_sharded_file(&base, "ab", "abc")?;
        std::fs::rename(dir.join("abc"), dir.join("prior"))?;
        std::fs::write(dir.join("abc"), b"second")?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"first");
        assert!(open_sharded_file(&base, "..", "abc").is_err());
        assert!(open_sharded_file(&base, "ab", "../abc").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("prior"), dir.join("link"))?;
            assert!(open_sharded_file(&base, "ab", "link").is_err());
            std::os::unix::fs::symlink(&dir, base.join("xx"))?;
            assert!(open_sharded_file(&base, "xx", "abc").is_err());
        }
        drop(f);
        std::fs::remove_dir_all(base)
    }
}
