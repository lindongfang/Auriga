//! 非阻塞数据目录文件独占锁与伴随运行态端点元数据管理。

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::PlatformError;

/// 持有宿主数据目录独占锁的 RAII 守卫。
///
/// 锁句柄与操作系统文件锁绑定；一旦释放或持锁进程退出，操作系统内核自动回收独占锁。
/// 伴随端点元数据写入同目录辅助文件（仅在成功持锁后更新，防止竞争者破坏既有元数据，
/// 并在 Windows 上避免 `LockFileEx` 区域锁阻塞外部只读探测）。
impl std::fmt::Debug for DirectoryLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DirectoryLock([REDACTED])")
    }
}
pub struct DirectoryLock {
    pub(crate) lock_file: File,
    pub(crate) history: Vec<PathBuf>,
    lock_path: PathBuf,
    meta_path: PathBuf,
}

impl DirectoryLock {
    /// 计算与锁文件配套的伴随元数据文件路径（`<lock_path>.meta`）。
    #[must_use]
    pub fn metadata_path(lock_path: &Path) -> PathBuf {
        let mut os = lock_path.as_os_str().to_os_string();
        os.push(".meta");
        PathBuf::from(os)
    }

    /// 以非阻塞方式尝试获取 `lock_path` 的操作系统文件独占锁。
    ///
    /// 若传入 `metadata`，仅在成功获锁后才原子更新伴随元数据文件；
    /// 当锁已被其他存活进程持有时立即返回 [`PlatformError::LockContention`]。
    ///
    /// # Errors
    ///
    /// - 路径无效或父目录创建/打开失败时返回 [`PlatformError`]；
    /// - 锁已被占用时返回 [`PlatformError::LockContention`]。
    pub fn try_acquire(lock_path: &Path, metadata: Option<&str>) -> Result<Self, PlatformError> {
        Self::try_acquire_scoped(lock_path, metadata, Vec::new())
    }
    /// 在获取独占所有权时冻结逐项清理范围，借用锁不能追加授权。
    /// # Errors
    /// 范围不是普通相对分量或无法取得独占锁。
    pub fn try_acquire_scoped(
        lock_path: &Path,
        metadata: Option<&str>,
        history: Vec<PathBuf>,
    ) -> Result<Self, PlatformError> {
        if history.iter().any(|p| {
            !include_str!("../../history-scopes.txt")
                .lines()
                .any(|entry| p == Path::new(entry))
                || p.as_os_str().is_empty()
                || !p
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
        }) {
            return Err(PlatformError::InvalidPath {
                context: "无效清理范围",
            });
        }
        if lock_path.as_os_str().is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "锁文件路径不能为空",
            });
        }
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| PlatformError::io("创建锁文件父目录", err))?;
        }

        // 严禁在获取锁前使用 `truncate(true)` / `TRUNCATE_EXISTING`，否则会破坏现有宿主数据。
        let lock_file = open_lock_file_without_truncate(lock_path)?;
        try_lock_exclusive(&lock_file)?;

        let meta_path = Self::metadata_path(lock_path);
        if let Some(content) = metadata {
            write_metadata_atomic(&meta_path, content)?;
        }

        Ok(Self {
            history,
            lock_file,
            lock_path: lock_path.to_path_buf(),
            meta_path,
        })
    }

    /// 返回锁文件路径。
    #[must_use]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    /// 返回伴随元数据文件路径。
    #[must_use]
    pub fn meta_path(&self) -> &Path {
        &self.meta_path
    }

    /// 读取伴随端点元数据内容（文件不存在时返回 `Ok(None)`）。
    ///
    /// # Errors
    ///
    /// 读取文件发生非 `NotFound` I/O 错误时返回 [`PlatformError::Io`]。
    pub fn read_metadata(lock_path: &Path) -> Result<Option<String>, PlatformError> {
        let meta_path = Self::metadata_path(lock_path);
        match fs::read_to_string(&meta_path) {
            Ok(content) => Ok(Some(content)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(PlatformError::io("读取锁伴随元数据", err)),
        }
    }
}

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = unlock_exclusive(&self.lock_file);
    }
}

fn open_lock_file_without_truncate(lock_path: &Path) -> Result<File, PlatformError> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // 显式允许共享读写删除权限以便其他进程安全发起 LockFileEx 非阻塞试探而不报共享冲突。
        const SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(SHARE_ALL)
            .open(lock_path)
            .map_err(|err| PlatformError::io("打开数据目录锁文件", err))
    }

    #[cfg(unix)]
    {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .map_err(|err| PlatformError::io("打开数据目录锁文件", err))
    }
}

fn write_metadata_atomic(meta_path: &Path, content: &str) -> Result<(), PlatformError> {
    let mut tmp = meta_path.as_os_str().to_os_string();
    tmp.push(format!(".tmp.{}", std::process::id()));
    let tmp_path = PathBuf::from(tmp);
    fs::write(&tmp_path, content.as_bytes())
        .map_err(|err| PlatformError::io("写入临时元数据文件", err))?;
    if let Err(err) = fs::rename(&tmp_path, meta_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(PlatformError::io("替换锁伴随元数据文件", err));
    }
    Ok(())
}

#[cfg(windows)]
fn try_lock_exclusive(file: &File) -> Result<(), PlatformError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    // SAFETY: `OVERLAPPED` 为纯 POD C 结构体，全零初始化表示从文件偏移 0 开始加锁。
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let handle = file.as_raw_handle() as HANDLE;
    // SAFETY: `handle` 来自存活的 `File` 引用，`overlapped` 有效且生命周期覆盖本次同步调用。
    let ok = unsafe {
        LockFileEx(
            handle,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &raw mut overlapped,
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(i32::try_from(ERROR_LOCK_VIOLATION).unwrap_or(33)) {
        Err(PlatformError::LockContention {
            context: "另一宿主进程正持有该目录独占锁",
        })
    } else {
        Err(PlatformError::io("获取 Windows 文件独占锁", err))
    }
}

#[cfg(windows)]
fn unlock_exclusive(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::UnlockFileEx;
    use windows_sys::Win32::System::IO::OVERLAPPED;

    // SAFETY: 全零 `OVERLAPPED` 与加锁区域偏移一致。
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let handle = file.as_raw_handle() as HANDLE;
    // SAFETY: `handle` 为当前正在 Drop 的 `File` 有效句柄。
    let ok = unsafe { UnlockFileEx(handle, 0, 1, 0, &raw mut overlapped) };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(unix)]
fn try_lock_exclusive(file: &File) -> Result<(), PlatformError> {
    use std::os::unix::io::AsRawFd;

    let fd = file.as_raw_fd();
    // SAFETY: `fd` 来自存活的 `File` 引用，以非阻塞独占模式调用 `flock`。
    let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::WouldBlock || err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Err(PlatformError::LockContention {
            context: "另一宿主进程正持有该目录独占锁",
        })
    } else {
        Err(PlatformError::io("获取 Unix 文件独占锁", err))
    }
}

#[cfg(unix)]
fn unlock_exclusive(file: &File) -> io::Result<()> {
    use std::os::unix::io::AsRawFd;

    let fd = file.as_raw_fd();
    // SAFETY: `fd` 来自正在 Drop 的 `File` 有效描述符。
    let rc = unsafe { libc::flock(fd, libc::LOCK_UN) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const HELPER_LOCK_ENV: &str = "AURIGA_TEST_LOCK_HELPER_PATH";
    const HELPER_META_ENV: &str = "AURIGA_TEST_LOCK_HELPER_META";
    const HELPER_READY_ENV: &str = "AURIGA_TEST_LOCK_HELPER_READY";

    fn maybe_run_lock_helper() {
        if let Ok(target_lock) = std::env::var(HELPER_LOCK_ENV) {
            let meta = std::env::var(HELPER_META_ENV).ok();
            match DirectoryLock::try_acquire(Path::new(&target_lock), meta.as_deref()) {
                Ok(_guard) => {
                    if let Ok(ready_path) = std::env::var(HELPER_READY_ENV) {
                        let _ = fs::write(ready_path, b"ready");
                        std::thread::sleep(std::time::Duration::from_secs(30));
                    }
                    std::process::exit(0);
                }
                Err(PlatformError::LockContention { .. }) => std::process::exit(42),
                Err(_) => std::process::exit(99),
            }
        }
    }

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        std::env::temp_dir().join(format!("auriga-lock-{label}-{}-{id:x}", std::process::id()))
    }

    #[test]
    fn cross_process_lock_contention_and_reacquire() {
        maybe_run_lock_helper();

        let root = unique_temp_dir("contention");
        let lock_path = root.join("host.lock");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试二进制路径");
        };

        let Ok(guard_a) = DirectoryLock::try_acquire(&lock_path, Some("host-a")) else {
            unreachable!("首个持锁者必须抢锁成功");
        };
        assert_eq!(
            DirectoryLock::read_metadata(&lock_path)
                .ok()
                .flatten()
                .as_deref(),
            Some("host-a")
        );

        let Ok(contender) = Command::new(&exe)
            .arg("--exact")
            .arg("lock::tests::cross_process_lock_contention_and_reacquire")
            .arg("--nocapture")
            .env(HELPER_LOCK_ENV, &lock_path)
            .env(HELPER_META_ENV, "host-b")
            .status()
        else {
            unreachable!("拉起抢锁竞争子进程失败");
        };
        assert_eq!(
            contender.code(),
            Some(42),
            "持锁期间独立子进程必须立即返回 LockContention"
        );
        assert_eq!(
            DirectoryLock::read_metadata(&lock_path)
                .ok()
                .flatten()
                .as_deref(),
            Some("host-a"),
            "抢锁失败绝不能破坏原有伴随元数据"
        );

        drop(guard_a);

        let Ok(winner) = Command::new(&exe)
            .arg("--exact")
            .arg("lock::tests::cross_process_lock_contention_and_reacquire")
            .arg("--nocapture")
            .env(HELPER_LOCK_ENV, &lock_path)
            .env(HELPER_META_ENV, "host-b")
            .status()
        else {
            unreachable!("拉起释放后重抢子进程失败");
        };
        assert_eq!(winner.code(), Some(0), "锁释放后独立子进程必须抢锁成功");
        assert_eq!(
            DirectoryLock::read_metadata(&lock_path)
                .ok()
                .flatten()
                .as_deref(),
            Some("host-b")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reacquires_lock_after_holder_process_is_killed() {
        maybe_run_lock_helper();

        let root = unique_temp_dir("crash-recover");
        let lock_path = root.join("host.lock");
        let ready_path = root.join("crash-ready.txt");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试二进制路径");
        };

        let Ok(mut crash_holder) = Command::new(&exe)
            .arg("--exact")
            .arg("lock::tests::reacquires_lock_after_holder_process_is_killed")
            .arg("--nocapture")
            .env(HELPER_LOCK_ENV, &lock_path)
            .env(HELPER_META_ENV, "host-crashed")
            .env(HELPER_READY_ENV, &ready_path)
            .spawn()
        else {
            unreachable!("拉起持锁待终止子进程失败");
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !ready_path.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "等待持锁子进程就绪标志超时"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(matches!(
            DirectoryLock::try_acquire(&lock_path, Some("should-fail")),
            Err(PlatformError::LockContention { .. })
        ));
        assert!(crash_holder.kill().is_ok());
        assert!(crash_holder.wait().is_ok());

        let Ok(guard_after_crash) = DirectoryLock::try_acquire(&lock_path, Some("host-recovered"))
        else {
            unreachable!("持锁进程异常退出后必须可立即重抢锁");
        };
        assert_eq!(
            DirectoryLock::read_metadata(&lock_path)
                .ok()
                .flatten()
                .as_deref(),
            Some("host-recovered")
        );
        drop(guard_after_crash);

        let _ = fs::remove_dir_all(&root);
    }
}
