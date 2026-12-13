//! 宿主启动和本机附着共用的目录布局。
#[cfg(all(test, target_os = "macos"))]
use auriga_platform::paths::read_cloud_backup_exclude_xattr;
use auriga_platform::{
    PlatformError,
    paths::{ensure_non_root_user, exclude_from_cloud_backup, resolve_os_default_dirs},
};
use std::{fs, path::PathBuf};

/// 跨平台宿主本地目录布局（双轨数据库物理分置，统一驻留本地应用数据目录）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostPaths {
    /// 宿主本地应用数据根目录。
    pub data_dir: PathBuf,
    /// 核心控制面数据库文件（`control.db`）。
    pub control_db: PathBuf,
    /// 结构化展示快照库文件（`transcript.db`）。
    pub transcript_db: PathBuf,
    /// 大体积二进制与长文本存储目录（`blobs/`）。
    pub blobs_dir: PathBuf,
    /// 数据目录独占锁文件（`host.lock`）。
    pub lock_file: PathBuf,
    /// 结构化轮转日志目录。
    pub log_dir: PathBuf,
}

impl HostPaths {
    /// 按当前操作系统的标准用户目录约定解析宿主数据与日志目录。
    ///
    /// - Windows：`%LOCALAPPDATA%\Auriga` 及 `%LOCALAPPDATA%\Auriga\logs`；
    /// - macOS：`~/Library/Application Support/Auriga` 及 `~/Library/Logs/Auriga`；
    /// - Linux：`$XDG_DATA_HOME/auriga`（回退 `~/.local/share/auriga`）及 `$XDG_STATE_HOME/auriga/logs`（回退 `~/.local/state/auriga/logs`）。
    ///
    /// # Errors
    ///
    /// 当当前进程以超级用户或系统服务账户运行、或标准用户目录环境变量缺失时返回错误。
    pub fn resolve_default() -> Result<Self, PlatformError> {
        ensure_non_root_user()?;
        let (data_dir, log_dir) = resolve_os_default_dirs()?;
        Self::build_verified(data_dir, log_dir)
    }

    /// 以显式数据目录与日志目录构造路径布局（主要用于测试环境隔离）。
    ///
    /// # Errors
    ///
    /// 当当前进程以超级用户或系统服务账户运行、或传入空路径时返回错误。
    pub fn from_data_dir(
        data_dir: impl Into<PathBuf>,
        log_dir: impl Into<PathBuf>,
    ) -> Result<Self, PlatformError> {
        ensure_non_root_user()?;
        Self::build_verified(data_dir.into(), log_dir.into())
    }

    fn build_verified(data_dir: PathBuf, log_dir: PathBuf) -> Result<Self, PlatformError> {
        if data_dir.as_os_str().is_empty() || log_dir.as_os_str().is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "宿主数据或日志目录不能为空",
            });
        }
        Ok(Self {
            control_db: data_dir.join("control.db"),
            transcript_db: data_dir.join("transcript.db"),
            blobs_dir: data_dir.join("blobs"),
            lock_file: data_dir.join("host.lock"),
            data_dir,
            log_dir,
        })
    }

    /// 确保持久化目录、日志目录及可排除云同步的占位目标已建立并写入云同步排除标记。
    ///
    /// macOS 下会为 `transcript_db` 与 `blobs_dir` 写入 `com.apple.metadata:com_apple_backup_excludeItem`；
    /// Windows 与 Linux 下仅创建必要目录结构且无副作用返回。
    ///
    /// # Errors
    ///
    /// 目录创建失败或云同步排除属性写入失败时返回错误。
    pub fn prepare_storage_dirs(&self) -> Result<(), PlatformError> {
        ensure_non_root_user()?;
        fs::create_dir_all(&self.data_dir)
            .map_err(|err| PlatformError::io("创建宿主数据目录", err))?;
        fs::create_dir_all(&self.blobs_dir)
            .map_err(|err| PlatformError::io("创建宿主 Blob 目录", err))?;
        fs::create_dir_all(&self.log_dir)
            .map_err(|err| PlatformError::io("创建宿主日志目录", err))?;
        exclude_from_cloud_backup(&self.blobs_dir)?;
        exclude_from_cloud_backup(&self.transcript_db)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
        std::env::temp_dir().join(format!(
            "auriga-paths-{label}-{}-{id:x}",
            std::process::id()
        ))
    }

    #[test]
    fn resolves_default_and_isolated_host_paths() {
        let Ok(default_paths) = HostPaths::resolve_default() else {
            unreachable!("普通用户环境下默认宿主路径必须解析成功");
        };
        assert_eq!(
            default_paths.control_db,
            default_paths.data_dir.join("control.db")
        );
        assert_eq!(
            default_paths.transcript_db,
            default_paths.data_dir.join("transcript.db")
        );
        assert_eq!(
            default_paths.blobs_dir,
            default_paths.data_dir.join("blobs")
        );
        assert_eq!(
            default_paths.lock_file,
            default_paths.data_dir.join("host.lock")
        );

        let root = unique_temp_dir("isolated");
        let data_dir = root.join("data");
        let log_dir = root.join("logs");
        let Ok(paths) = HostPaths::from_data_dir(&data_dir, &log_dir) else {
            unreachable!("隔离路径构造应当成功");
        };
        assert!(paths.prepare_storage_dirs().is_ok());
        assert!(paths.blobs_dir.is_dir());
        assert!(paths.log_dir.is_dir());
        assert!(HostPaths::from_data_dir("", &log_dir).is_err());
        assert!(HostPaths::from_data_dir(&data_dir, "").is_err());
        assert!(fs::write(&paths.transcript_db, b"existing").is_ok());
        assert!(paths.prepare_storage_dirs().is_ok());
        assert_eq!(
            fs::read(&paths.transcript_db).ok().as_deref(),
            Some(b"existing".as_slice())
        );

        #[cfg(target_os = "macos")]
        {
            assert!(paths.transcript_db.is_file());
            let Ok(blob_xattr) = read_cloud_backup_exclude_xattr(&paths.blobs_dir) else {
                unreachable!("macOS blobs_dir 必须写入云同步排除属性");
            };
            let Ok(db_xattr) = read_cloud_backup_exclude_xattr(&paths.transcript_db) else {
                unreachable!("macOS transcript_db 必须写入云同步排除属性");
            };
            assert!(blob_xattr.windows(17).any(|w| w == b"com.apple.backupd"));
            assert!(db_xattr.windows(17).any(|w| w == b"com.apple.backupd"));
        }

        let _ = fs::remove_dir_all(&root);
    }
}
