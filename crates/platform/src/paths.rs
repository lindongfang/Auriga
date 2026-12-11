//! 三平台宿主本地数据/日志目录解析、macOS 云同步排除、路径规范化与非特权账户校验。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::PlatformError;

/// Windows 内置系统服务账户 SID 列表（严禁以系统服务身份运行个人宿主）。
#[cfg(any(windows, test))]
const FORBIDDEN_WINDOWS_SERVICE_SIDS: &[(&str, &str)] = &[
    ("S-1-5-18", "NT AUTHORITY\\SYSTEM (S-1-5-18)"),
    ("S-1-5-19", "NT AUTHORITY\\LOCAL SERVICE (S-1-5-19)"),
    ("S-1-5-20", "NT AUTHORITY\\NETWORK SERVICE (S-1-5-20)"),
];

/// macOS `com.apple.metadata:com_apple_backup_excludeItem` 属性的标准二进制 plist（`"com.apple.backupd"`）。
#[cfg(target_os = "macos")]
const MACOS_BACKUP_EXCLUDE_XATTR: &[u8] = b"com.apple.metadata:com_apple_backup_excludeItem\0";
#[cfg(target_os = "macos")]
const MACOS_BACKUP_EXCLUDE_PLIST: &[u8] = &[
    b'b', b'p', b'l', b'i', b's', b't', b'0', b'0', 0x5f, 0x10, 0x11, b'c', b'o', b'm', b'.', b'a',
    b'p', b'p', b'l', b'e', b'.', b'b', b'a', b'c', b'k', b'u', b'p', b'd', 0x08, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1c,
];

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

fn resolve_os_default_dirs() -> Result<(PathBuf, PathBuf), PlatformError> {
    #[cfg(windows)]
    {
        let base = env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or(PlatformError::InvalidPath {
                context: "环境变量 LOCALAPPDATA 未设置",
            })?;
        let data_dir = base.join("Auriga");
        let log_dir = data_dir.join("logs");
        Ok((data_dir, log_dir))
    }

    #[cfg(target_os = "macos")]
    {
        let home = env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or(PlatformError::InvalidPath {
                context: "环境变量 HOME 未设置",
            })?;
        let data_dir = home.join("Library/Application Support/Auriga");
        let log_dir = home.join("Library/Logs/Auriga");
        Ok((data_dir, log_dir))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let data_base = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local/share")))
            .ok_or(PlatformError::InvalidPath {
                context: "无法确定 XDG_DATA_HOME 或 HOME 目录",
            })?;
        let state_base = env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".local/state")))
            .ok_or(PlatformError::InvalidPath {
                context: "无法确定 XDG_STATE_HOME 或 HOME 目录",
            })?;
        Ok((data_base.join("auriga"), state_base.join("auriga/logs")))
    }
}

/// 为指定存储目标标记排除操作系统云同步与自动备份。
///
/// - macOS：若目标尚未创建则先创建（目录或占位文件，见 `design.md`），再写入
///   `com.apple.metadata:com_apple_backup_excludeItem` 二进制 plist 扩展属性；
/// - Windows / Linux：无额外扩展属性，直接返回 `Ok(())`。
///
/// # Errors
///
/// 目标占位创建或 macOS 扩展属性写入失败时返回 [`PlatformError::Io`]。
pub fn exclude_from_cloud_backup(path: &Path) -> Result<(), PlatformError> {
    if path.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "云同步排除目标路径不能为空",
        });
    }

    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        if !path.exists() {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|err| PlatformError::io("创建云同步排除父目录", err))?;
            }
            if path.extension().is_some() {
                let _file = fs::OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(false)
                    .open(path)
                    .map_err(|err| PlatformError::io("创建云同步排除占位文件", err))?;
            } else {
                fs::create_dir_all(path)
                    .map_err(|err| PlatformError::io("创建云同步排除目标目录", err))?;
            }
        }

        let c_path =
            CString::new(path.as_os_str().as_bytes()).map_err(|_| PlatformError::InvalidPath {
                context: "路径包含空字节",
            })?;
        // SAFETY: `c_path` 与 `MACOS_BACKUP_EXCLUDE_XATTR` 均是以 `\0` 结尾的合法 C 字符串，
        // `MACOS_BACKUP_EXCLUDE_PLIST` 为只读静态字节切片且长度与其完全匹配。
        let rc = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                MACOS_BACKUP_EXCLUDE_XATTR.as_ptr().cast::<libc::c_char>(),
                MACOS_BACKUP_EXCLUDE_PLIST.as_ptr().cast::<libc::c_void>(),
                MACOS_BACKUP_EXCLUDE_PLIST.len(),
                0,
                0,
            )
        };
        if rc != 0 {
            return Err(PlatformError::io(
                "写入 macOS 云同步排除扩展属性",
                std::io::Error::last_os_error(),
            ));
        }
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Ok(())
    }
}

/// 读取指定路径上的 macOS 云同步排除扩展属性字节（仅 macOS 可用，用于核验与测试）。
///
/// # Errors
///
/// 扩展属性不存在或系统调用失败时返回错误。
#[cfg(target_os = "macos")]
pub fn read_cloud_backup_exclude_xattr(path: &Path) -> Result<Vec<u8>, PlatformError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path =
        CString::new(path.as_os_str().as_bytes()).map_err(|_| PlatformError::InvalidPath {
            context: "路径包含空字节",
        })?;
    // SAFETY: 首次传入空指针与 0 长度查询属性大小，随后分配足额缓冲区读回完整属性字节。
    let len = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            MACOS_BACKUP_EXCLUDE_XATTR.as_ptr().cast::<libc::c_char>(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    if len < 0 {
        return Err(PlatformError::io(
            "查询 macOS 云同步排除扩展属性长度",
            std::io::Error::last_os_error(),
        ));
    }
    let buf_len = usize::try_from(len).map_err(|_| PlatformError::InvalidPath {
        context: "扩展属性长度非法",
    })?;
    let mut buf = vec![0_u8; buf_len];
    if buf_len > 0 {
        // SAFETY: `buf` 长度等于上一步内核返回的字节数，指针有效且可写。
        let read_len = unsafe {
            libc::getxattr(
                c_path.as_ptr(),
                MACOS_BACKUP_EXCLUDE_XATTR.as_ptr().cast::<libc::c_char>(),
                buf.as_mut_ptr().cast::<libc::c_void>(),
                buf.len(),
                0,
                0,
            )
        };
        if read_len < 0 {
            return Err(PlatformError::io(
                "读取 macOS 云同步排除扩展属性内容",
                std::io::Error::last_os_error(),
            ));
        }
        let actual = usize::try_from(read_len).unwrap_or(0);
        buf.truncate(actual);
    }
    Ok(buf)
}

/// 跨平台物理工作区路径规范化：
/// - 支持本机 `~` 与 `~/...`（或 Windows `~\\...`）用户主目录前缀展开；
/// - 解析不存在的目录时返回错误；
/// - 消除相对段与系统符号链接（如 macOS `/var` → `/private/var`）；
/// - Windows 下剥离非 UNC 的 `\\?\` 扩展长路径前缀并将盘符字母规范为大写。
///
/// # Errors
///
/// 当输入路径为空、无法解析用户主目录、路径不存在或系统规范化失败时返回错误。
pub fn canonicalize_workspace_path(path: &Path) -> Result<PathBuf, PlatformError> {
    if path.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "工作区路径不能为空",
        });
    }
    let expanded = expand_tilde_path(path)?;
    let canonical = fs::canonicalize(&expanded)
        .map_err(|err| PlatformError::io("规范化工作区物理路径", err))?;

    #[cfg(windows)]
    {
        Ok(normalize_windows_canonical_path(&canonical))
    }

    #[cfg(not(windows))]
    {
        Ok(canonical)
    }
}

/// 解析当前操作系统登录用户的标准主目录路径（失败时返回 `None`）。
#[must_use]
pub fn resolve_user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(profile) = env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(profile));
        }
        if let (Some(mut drive), Some(path)) = (
            env::var_os("HOMEDRIVE").filter(|v| !v.is_empty()),
            env::var_os("HOMEPATH").filter(|v| !v.is_empty()),
        ) {
            drive.push(path);
            return Some(PathBuf::from(drive));
        }
        env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    #[cfg(not(windows))]
    {
        env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

/// 将路径前缀中的 `~` 或 `~/`（含 Windows `~\\`）展开为当前用户主目录。
///
/// 不展开 `~otheruser` 形式，避免产生非预期用户目录解析语义；不含 `~` 前缀时原样返回。
///
/// # Errors
///
/// 当路径需要展开 `~` 前缀但无法解析当前用户主目录时返回 [`PlatformError::InvalidPath`]。
pub fn expand_tilde_path(path: &Path) -> Result<PathBuf, PlatformError> {
    let Some(raw) = path.to_str() else {
        return Ok(path.to_path_buf());
    };
    if raw == "~" {
        return resolve_user_home_dir().ok_or(PlatformError::InvalidPath {
            context: "无法解析当前用户主目录以展开 ~ 路径前缀",
        });
    }
    let Some(after_tilde) = raw.strip_prefix('~') else {
        return Ok(path.to_path_buf());
    };
    if !after_tilde.starts_with('/') && !after_tilde.starts_with('\\') {
        return Ok(path.to_path_buf());
    }
    let home = resolve_user_home_dir().ok_or(PlatformError::InvalidPath {
        context: "无法解析当前用户主目录以展开 ~ 路径前缀",
    })?;
    let tail = after_tilde.trim_start_matches(['/', '\\']);
    if tail.is_empty() {
        return Ok(home);
    }
    let mut out = home;
    for seg in tail.split(['/', '\\']).filter(|s| !s.is_empty()) {
        out.push(seg);
    }
    Ok(out)
}

/// 枚举当前宿主操作系统可用的根目录入口（Windows 为盘符根目录列表，Unix 为 `["/"]`）。
#[must_use]
pub fn list_host_root_dirs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

        // SAFETY: `GetLogicalDrives` 为无参数只读 Win32 API，返回 26 位盘符可用掩码。
        let mask = unsafe { GetLogicalDrives() };
        let mut roots = Vec::new();
        for idx in 0_u32..26_u32 {
            if (mask & (1_u32 << idx)) == 0 {
                continue;
            }
            let letter = char::from(b'A' + u8::try_from(idx).unwrap_or(0));
            let root = PathBuf::from(format!("{letter}:\\"));
            if fs::metadata(&root).is_ok_and(|meta| meta.is_dir()) {
                roots.push(root);
            }
        }
        roots
    }

    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

#[cfg(any(windows, test))]
pub(crate) fn normalize_windows_canonical_path(canonical: &Path) -> PathBuf {
    let raw = canonical.to_string_lossy();
    let stripped = if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc_tail}")
    } else if let Some(drive_tail) = raw.strip_prefix(r"\\?\") {
        drive_tail.to_owned()
    } else {
        raw.into_owned()
    };

    let bytes = stripped.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let mut chars: Vec<char> = stripped.chars().collect();
        chars[0] = chars[0].to_ascii_uppercase();
        PathBuf::from(chars.into_iter().collect::<String>())
    } else {
        PathBuf::from(stripped)
    }
}

/// 校验当前进程未以超级用户或内置系统服务账户身份运行。
///
/// # Errors
///
/// - Unix：`geteuid() == 0` 时返回 [`PlatformError::RootUserForbidden`]；
/// - Windows：当前进程 Token SID 属于 `S-1-5-18`、`S-1-5-19` 或 `S-1-5-20` 时返回 [`PlatformError::RootUserForbidden`]。
pub fn ensure_non_root_user() -> Result<(), PlatformError> {
    #[cfg(unix)]
    {
        // SAFETY: `geteuid()` 为无参数只读 POSIX 系统调用，不会失败或产生未定义行为。
        let euid = unsafe { libc::geteuid() };
        validate_unix_euid(euid)
    }

    #[cfg(windows)]
    {
        let sid = crate::ipc::current_os_user_id()?;
        validate_windows_sid(&sid)
    }
}

#[cfg(any(unix, test))]
pub(crate) fn validate_unix_euid(euid: u32) -> Result<(), PlatformError> {
    if euid == 0 {
        Err(PlatformError::RootUserForbidden {
            identity: "root (uid=0)".to_owned(),
        })
    } else {
        Ok(())
    }
}

#[cfg(any(windows, test))]
pub(crate) fn validate_windows_sid(sid: &str) -> Result<(), PlatformError> {
    let trimmed = sid.trim();
    for &(forbidden_sid, label) in FORBIDDEN_WINDOWS_SERVICE_SIDS {
        if trimmed.eq_ignore_ascii_case(forbidden_sid) {
            return Err(PlatformError::RootUserForbidden {
                identity: label.to_owned(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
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

    #[test]
    fn rejects_root_and_windows_service_accounts() {
        assert!(ensure_non_root_user().is_ok());
        assert!(matches!(
            validate_unix_euid(0),
            Err(PlatformError::RootUserForbidden { .. })
        ));
        assert!(validate_unix_euid(1000).is_ok());

        for sid in ["S-1-5-18", "s-1-5-18", "S-1-5-19", "S-1-5-20"] {
            assert!(
                matches!(
                    validate_windows_sid(sid),
                    Err(PlatformError::RootUserForbidden { .. })
                ),
                "Windows 系统服务账户 {sid} 必须被拒绝"
            );
        }
        assert!(validate_windows_sid("S-1-5-21-12345-67890-1001").is_ok());
    }

    #[test]
    fn canonicalizes_workspace_paths_across_variants() {
        let root = unique_temp_dir("canon");
        let workspace = root.join("ProjectAlpha");
        assert!(fs::create_dir_all(&workspace).is_ok());

        let Ok(base) = canonicalize_workspace_path(&workspace) else {
            unreachable!("存在的目录必须规范化成功");
        };

        let relative_variant = workspace.join(".").join("..").join("ProjectAlpha");
        assert_eq!(
            canonicalize_workspace_path(&relative_variant).ok(),
            Some(base.clone())
        );

        #[cfg(windows)]
        {
            let lowered = PathBuf::from(workspace.to_string_lossy().to_ascii_lowercase());
            let extended = PathBuf::from(format!(r"\\?\{}", workspace.display()));
            assert_eq!(
                canonicalize_workspace_path(&lowered).ok(),
                Some(base.clone())
            );
            assert_eq!(
                canonicalize_workspace_path(&extended).ok(),
                Some(base.clone())
            );
            assert!(!base.to_string_lossy().starts_with(r"\\?\"));
        }

        #[cfg(unix)]
        {
            let link_path = root.join("ProjectLink");
            assert!(std::os::unix::fs::symlink(&workspace, &link_path).is_ok());
            assert_eq!(canonicalize_workspace_path(&link_path).ok(), Some(base));
        }

        let missing = root.join("definitely-does-not-exist");
        assert!(canonicalize_workspace_path(&missing).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn normalizes_windows_extended_prefix_helper() {
        assert_eq!(
            normalize_windows_canonical_path(Path::new(r"\\?\d:\Project\Auriga")),
            PathBuf::from(r"D:\Project\Auriga")
        );
        assert_eq!(
            normalize_windows_canonical_path(Path::new(r"\\?\UNC\server\share\dir")),
            PathBuf::from(r"\\server\share\dir")
        );
    }

    #[test]
    fn expands_tilde_paths_and_lists_host_roots() {
        let Some(home) = resolve_user_home_dir() else {
            unreachable!("普通测试环境下必须能够解析当前用户主目录");
        };
        assert_eq!(expand_tilde_path(Path::new("~")).ok(), Some(home.clone()));
        assert_eq!(expand_tilde_path(Path::new("~/")).ok(), Some(home.clone()));
        assert_eq!(
            expand_tilde_path(Path::new("~/projects/auriga")).ok(),
            Some(home.join("projects").join("auriga"))
        );
        assert_eq!(
            expand_tilde_path(Path::new(r"~\projects\auriga")).ok(),
            Some(home.join("projects").join("auriga"))
        );
        assert_eq!(
            expand_tilde_path(Path::new("~///projects//auriga")).ok(),
            Some(home.join("projects").join("auriga"))
        );
        assert_eq!(
            expand_tilde_path(Path::new("~otheruser/projects")).ok(),
            Some(PathBuf::from("~otheruser/projects"))
        );
        assert_eq!(
            expand_tilde_path(Path::new("relative/path")).ok(),
            Some(PathBuf::from("relative/path"))
        );

        let canon_home = canonicalize_workspace_path(&home).expect("home 目录应存在");
        assert_eq!(
            canonicalize_workspace_path(Path::new("~")).ok(),
            Some(canon_home.clone())
        );

        // 在用户主目录下创建临时测试目录并验证 `~/...` 规范化后立即清理。
        let unique = format!(
            ".auriga-tilde-test-{}-{}",
            std::process::id(),
            crate::random::generate_host_boot_id().unwrap_or(1)
        );
        let temp_in_home = home.join(&unique);
        if fs::create_dir(&temp_in_home).is_ok() {
            let tilde_variant = format!("~/{unique}");
            let expected = canonicalize_workspace_path(&temp_in_home).ok();
            assert_eq!(
                canonicalize_workspace_path(Path::new(&tilde_variant)).ok(),
                expected
            );
            let _ = fs::remove_dir(&temp_in_home);
        }

        let roots = list_host_root_dirs();
        assert!(!roots.is_empty(), "宿主根目录列表不应为空");
        for root in &roots {
            assert!(
                root.is_dir(),
                "宿主根目录 {} 必须为有效目录",
                root.display()
            );
        }
    }
}
