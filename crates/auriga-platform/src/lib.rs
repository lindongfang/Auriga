//! Auriga 操作系统原语隔离层。
//!
//! 本 crate 是仓库内唯一允许包含 OS FFI 与 `unsafe` 代码的模块。
//! 首版聚焦 Windows，不提前编写空的 Linux/macOS 桩代码，也不依赖任何业务领域模型。

#[cfg(not(windows))]
compile_error!("auriga-platform 首版仅支持 Windows 平台。");

mod ipc_windows;

/// 当前编译目标平台标识。
pub const TARGET_PLATFORM: &str = "windows";

/// 受管子进程启动与所有权策略隔离模块。
///
/// 阶段 1 实现期将在此处封装 Win32 `CreateJobObjectW` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
/// 与脱离 Job Object 启动原语（用于外部共享守护进程如官方 `codex app-server daemon`）。
pub mod process {
    /// 进程所有权托管策略。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ProcessLaunchMode {
        /// 纳入节点 Win32 Job Object，节点退出或崩溃时回收整棵子进程树。
        ManagedJobGroup,
        /// 脱离节点 Job Object 启动，供生命周期独立的外部共享守护进程使用。
        DetachedExternal,
    }
}

/// Windows 平台 IPC 原语守卫模块（收口 AF_UNIX 路径限制等 OS 差异）。
pub mod ipc {
    pub use super::ipc_windows::{LocalStream, connect_local};
    /// Windows AF_UNIX `sockaddr_un::sun_path` 最大字节数（含 NUL 终止符为 108 字节，有效路径上限 107 字节）。
    pub const WINDOWS_AF_UNIX_MAX_PATH_BYTES: usize = 107;

    /// IPC 套接字路径校验错误。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum IpcPathError {
        /// 路径为空。
        EmptyPath,
        /// 路径包含 NUL 字节。
        NulByte,
        /// 超过 Windows AF_UNIX 108 字节 `SUN_LEN` 限制。
        ExceedsSunLen {
            actual_bytes: usize,
            max_bytes: usize,
        },
    }

    /// 校验 Windows AF_UNIX 套接字路径是否满足系统长度与字符安全约束。
    pub fn validate_af_unix_socket_path(raw: &str) -> Result<(), IpcPathError> {
        if raw.is_empty() {
            return Err(IpcPathError::EmptyPath);
        }
        if raw.contains('\0') {
            return Err(IpcPathError::NulByte);
        }
        let actual_bytes = raw.len();
        if actual_bytes > WINDOWS_AF_UNIX_MAX_PATH_BYTES {
            return Err(IpcPathError::ExceedsSunLen {
                actual_bytes,
                max_bytes: WINDOWS_AF_UNIX_MAX_PATH_BYTES,
            });
        }
        Ok(())
    }
}

/// 路径安全初筛与 Windows 原生目录身份比对守卫模块。
///
/// 设计纪律（R4 / 审查 #1 治本方案）：
/// - 本 crate 是全仓唯一允许 Win32 FFI (`unsafe`) 的模块，绝不手写 Unicode `to_lowercase()` 假装模拟 NTFS 大小写规则；
/// - 对磁盘上真实存在的路径，直接通过 Windows 内核文件句柄身份（`BY_HANDLE_FILE_INFORMATION` 卷序列号 + 文件索引）
///   沿候选目录祖先链判定包含关系，100% 与 OS 真实目录身份一致（`K` ≠ `K`、`ΟΣ` == `οσ`、穿透符号链接/Junction）；
/// - 对离线/不存在路径，通过 Windows 原生 `CompareStringOrdinal(..., bIgnoreCase = TRUE)` 逐段按 NTFS 真实规则比对。
pub mod fs_guard {
    use std::ffi::OsStr;
    use std::io::{self, ErrorKind};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Component, Path, PathBuf, Prefix};
    use std::ptr;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    #[repr(C)]
    struct ByHandleFileInformation {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        volume_serial_number: u32,
        file_size_high: u32,
        file_size_low: u32,
        number_of_links: u32,
        file_index_high: u32,
        file_index_low: u32,
    }

    const INVALID_HANDLE_VALUE: isize = -1;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const CSTR_EQUAL: i32 = 2;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *const core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;

        fn GetFileInformationByHandle(
            h_file: isize,
            lp_file_information: *mut ByHandleFileInformation,
        ) -> i32;

        fn CloseHandle(h_object: isize) -> i32;

        fn CompareStringOrdinal(
            lp_string1: *const u16,
            cch_count1: i32,
            lp_string2: *const u16,
            cch_count2: i32,
            b_ignore_case: i32,
        ) -> i32;
    }

    /// 自动释放 Win32 内核句柄的 RAII 守卫，防止任何路径提前返回泄漏句柄。
    struct HandleGuard(isize);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` 为 `CreateFileW` 返回的有效句柄且仅在此处关闭一次。
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    /// Windows 卷内唯一物理文件/目录身份标识。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct WindowsFileId {
        volume_serial: u32,
        index_high: u32,
        index_low: u32,
    }

    /// 查询磁盘上已存在文件/目录的真实 Windows 内核句柄身份；路径不存在或不可访问时返回 `None`。
    fn query_existing_windows_file_id(path: &Path) -> Option<WindowsFileId> {
        let mut wide: Vec<u16> = OsStr::new(path).encode_wide().collect();
        if wide.is_empty() || wide.contains(&0) {
            return None;
        }
        wide.push(0);

        // SAFETY: `wide` 为以 NUL 结尾的有效 UTF-16 路径指针，仅请求 0 访问权限读取元数据并共享读写删。
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                0,
            )
        };
        if handle == 0 || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let _guard = HandleGuard(handle);
        file_id_from_handle(handle)
    }

    fn file_id_from_handle(handle: isize) -> Option<WindowsFileId> {
        let mut info = ByHandleFileInformation {
            file_attributes: 0,
            creation_time: FileTime {
                low_date_time: 0,
                high_date_time: 0,
            },
            last_access_time: FileTime {
                low_date_time: 0,
                high_date_time: 0,
            },
            last_write_time: FileTime {
                low_date_time: 0,
                high_date_time: 0,
            },
            volume_serial_number: 0,
            file_size_high: 0,
            file_size_low: 0,
            number_of_links: 0,
            file_index_high: 0,
            file_index_low: 0,
        };

        // SAFETY: `handle` 有效且 `info` 指向已对齐的可写结构体。
        let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
        if ok == 0 {
            return None;
        }
        Some(WindowsFileId {
            volume_serial: info.volume_serial_number,
            index_high: info.file_index_high,
            index_low: info.file_index_low,
        })
    }

    /// 调用 Windows 原生 `CompareStringOrdinal(..., bIgnoreCase = TRUE)` 按 NTFS 真实大小写规则比较两个路径段。
    ///
    /// 该 API 逐 UTF-16 码元应用 Windows 简单大写映射，正确区分 `K` 与 `K` (U+212A) 并将 `ΟΣ` 与 `οσ` 判等。
    fn win32_ordinal_eq_ignore_case(lhs: &str, rhs: &str) -> bool {
        let left_u16: Vec<u16> = lhs.encode_utf16().collect();
        let right_u16: Vec<u16> = rhs.encode_utf16().collect();
        let (Ok(left_len), Ok(right_len)) = (
            i32::try_from(left_u16.len()),
            i32::try_from(right_u16.len()),
        ) else {
            return false;
        };
        // SAFETY: 两个 UTF-16 缓冲均有效，长度精确传入 `cch_count1/2`，不依赖 NUL 终止。
        let cmp = unsafe {
            CompareStringOrdinal(
                left_u16.as_ptr(),
                left_len,
                right_u16.as_ptr(),
                right_len,
                1,
            )
        };
        cmp == CSTR_EQUAL
    }

    /// 外部 CLI 只接收普通盘符或 UNC 绝对路径。无法安全简化的扩展路径直接拒绝。
    pub fn canonical_cli_path(path: &Path) -> io::Result<PathBuf> {
        let resolved = soft_canonicalize::soft_canonicalize(path)?;
        let cli = dunce::simplified(&resolved);
        if !matches!(cli.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(..)))
            || cli.to_str().and_then(parse_windows_absolute_path).is_none()
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(cli.to_owned())
    }

    /// 使用已登记的规范根目录打开句柄，后续枚举仅通过该句柄进行。
    pub fn open_workspace_dir(root: &Path) -> io::Result<cap_std::fs::Dir> {
        let dir = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
        let id =
            file_id_from_handle(dir.as_raw_handle() as isize).ok_or(ErrorKind::PermissionDenied)?;
        if canonical_cli_path(root)? != root || query_existing_windows_file_id(root) != Some(id) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(dir)
    }

    /// 新建目标可以不存在，但必须能沿解析后的祖先链找到真实授权目录。
    pub fn resolve_workspace_path(root: &Path, relative: &str) -> io::Result<PathBuf> {
        validate_relative_subpath(relative).map_err(|_| ErrorKind::InvalidInput)?;
        let root_id = query_existing_windows_file_id(root).ok_or(ErrorKind::NotFound)?;
        if canonical_cli_path(root)? != root {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let path = canonical_cli_path(&root.join(relative))?;
        if !has_ancestor(&path, root_id) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(path)
    }

    /// 工作区子路径校验错误。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PathGuardError {
        /// 路径为空。
        EmptyPath,
        /// 禁止客户端传入绝对路径或带盘符前缀路径。
        AbsoluteOrPrefixPath,
        /// 禁止包含 `..` 父目录穿越段。
        ParentTraversal,
        /// 禁止包含 `:` 字符（防御 Windows NTFS Alternate Data Streams）。
        IllegalColonStream,
        /// 禁止包含 NUL 字节。
        NulByte,
        /// 禁止包含换行、回车、制表符等控制字符。
        ControlCharacter,
        /// 禁止路径或路径段包含首尾空白或段尾点号 `.`（防 Windows NTFS 隐式剥离跨目录歧义）。
        IllegalSegmentBoundary,
    }

    /// 校验客户端传入的工作区相对子路径，在边界处阻断 `..` 穿越、绝对路径、非法 NTFS ADS、
    /// 控制字符及路径/段首尾空白与段尾点号（R4-F1 修复）。
    pub fn validate_relative_subpath(raw: &str) -> Result<(), PathGuardError> {
        if raw.is_empty() {
            return Err(PathGuardError::EmptyPath);
        }
        if raw.contains('\0') {
            return Err(PathGuardError::NulByte);
        }
        if raw.chars().any(char::is_control) {
            return Err(PathGuardError::ControlCharacter);
        }
        if raw.chars().next().is_some_and(char::is_whitespace)
            || raw.chars().last().is_some_and(char::is_whitespace)
        {
            return Err(PathGuardError::IllegalSegmentBoundary);
        }
        if raw.contains(':') {
            return Err(PathGuardError::IllegalColonStream);
        }
        if raw.starts_with('/') || raw.starts_with('\\') {
            return Err(PathGuardError::AbsoluteOrPrefixPath);
        }

        for seg in raw.split(['/', '\\']) {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                return Err(PathGuardError::ParentTraversal);
            }
            if seg.starts_with(char::is_whitespace)
                || seg.ends_with(char::is_whitespace)
                || seg.ends_with('.')
            {
                return Err(PathGuardError::IllegalSegmentBoundary);
            }
        }

        let path = Path::new(raw);
        for component in path.components() {
            match component {
                Component::Prefix(_) | Component::RootDir => {
                    return Err(PathGuardError::AbsoluteOrPrefixPath);
                }
                Component::ParentDir => {
                    return Err(PathGuardError::ParentTraversal);
                }
                Component::CurDir | Component::Normal(_) => {}
            }
        }
        Ok(())
    }

    /// Windows 绝对路径根标识（统一普通与扩展 `\\?\` / `\\?\UNC\` 形态）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum WindowsPathRoot {
        Drive(char),
        Unc { server: String, share: String },
    }

    /// 结构化解析后的 Windows 绝对路径（零 `..`、零 `.`、零非法 ADS、零 NUL）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct ParsedWindowsPath {
        root: WindowsPathRoot,
        segments: Vec<String>,
    }

    /// 按 Windows NTFS 路径语义结构化解析绝对路径（R3-F1 / R4-F1 修复）：
    /// - 严禁 `raw.trim()` 静默剥除 NTFS 独立目录的 Unicode/ASCII 空白；
    /// - 拒绝控制字符、首尾/段尾空白、段尾点号 `.`（防普通路径与 Verbatim 路径跨目录串单）、`..` 与非法 ADS；
    /// - Verbatim (`\\?\` / `\\?\UNC\`) 路径遵循真实 Win32 语义禁止折叠 `.` 段；
    /// - 路径段统一执行 Unicode `to_lowercase()` 以匹配真实 NTFS 非 ASCII 大小写等价语义（如 `Café` / `CAFÉ`）。
    fn parse_windows_absolute_path(raw: &str) -> Option<ParsedWindowsPath> {
        if raw.is_empty()
            || raw.chars().any(char::is_control)
            || raw.chars().next().is_some_and(char::is_whitespace)
            || raw.chars().last().is_some_and(char::is_whitespace)
        {
            return None;
        }
        let slash = raw.replace('\\', "/");

        let (root, rest, is_verbatim) = if let Some(after_verbatim) = slash.strip_prefix("//?/") {
            let (r, tail) = if after_verbatim
                .as_bytes()
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"unc/"))
            {
                parse_unc_root(&after_verbatim[4..])?
            } else {
                parse_drive_root(after_verbatim)?
            };
            (r, tail, true)
        } else if let Some(after_unc) = slash.strip_prefix("//") {
            if after_unc.starts_with('/') || after_unc.starts_with('?') {
                return None;
            }
            let (r, tail) = parse_unc_root(after_unc)?;
            (r, tail, false)
        } else {
            let (r, tail) = parse_drive_root(&slash)?;
            (r, tail, false)
        };

        let mut segments = Vec::new();
        for seg in rest.split('/') {
            if seg.is_empty() {
                continue;
            }
            if seg == "." {
                // Windows Verbatim 路径严禁折叠 `.` 段（真实 OS 返回 InvalidFilename）
                if is_verbatim {
                    return None;
                }
                continue;
            }
            if seg == ".."
                || seg.contains(':')
                || seg.starts_with(char::is_whitespace)
                || seg.ends_with(char::is_whitespace)
                || seg.ends_with('.')
            {
                return None;
            }
            // 保留原始段文本（不在词法阶段用 Unicode `to_lowercase()` 扭曲 NTFS 大小写语义），
            // 比较阶段交由 Windows 内核目录身份或 `CompareStringOrdinal` 权威裁决。
            segments.push(seg.to_string());
        }

        Some(ParsedWindowsPath { root, segments })
    }

    fn parse_drive_root(input: &str) -> Option<(WindowsPathRoot, &str)> {
        let bytes = input.as_bytes();
        // 必须为带根分隔符的完整 Windows 盘符绝对路径（如 `D:\` / `D:/`）；
        // 拒绝盘符相对路径（`D:`、`D:foo`）与原始卷设备路径（`\\?\D:`）。
        if bytes.len() < 3
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || bytes[2] != b'/'
        {
            return None;
        }
        let drive = (bytes[0] as char).to_ascii_lowercase();
        Some((WindowsPathRoot::Drive(drive), &input[3..]))
    }

    fn parse_unc_root(input: &str) -> Option<(WindowsPathRoot, &str)> {
        let mut parts = input.splitn(3, '/');
        let server = parts.next()?;
        let share = parts.next()?;
        let rest = parts.next().unwrap_or("");
        if server.is_empty()
            || share.is_empty()
            || matches!(server, "." | "..")
            || matches!(share, "." | "..")
            || server.contains(':')
            || share.contains(':')
            || server.starts_with(char::is_whitespace)
            || server.ends_with(char::is_whitespace)
            || server.ends_with('.')
            || share.starts_with(char::is_whitespace)
            || share.ends_with(char::is_whitespace)
            || share.ends_with('.')
        {
            return None;
        }
        Some((
            WindowsPathRoot::Unc {
                server: server.to_string(),
                share: share.to_string(),
            },
            rest,
        ))
    }

    /// 比较两个解析后的 Windows 路径根是否等价（盘符按 ASCII 大小写，UNC 按 Windows `CompareStringOrdinal`）。
    fn roots_equal_windows(lhs: &WindowsPathRoot, rhs: &WindowsPathRoot) -> bool {
        match (lhs, rhs) {
            (WindowsPathRoot::Drive(a), WindowsPathRoot::Drive(b)) => a == b,
            (
                WindowsPathRoot::Unc {
                    server: s1,
                    share: sh1,
                },
                WindowsPathRoot::Unc {
                    server: s2,
                    share: sh2,
                },
            ) => win32_ordinal_eq_ignore_case(s1, s2) && win32_ordinal_eq_ignore_case(sh1, sh2),
            _ => false,
        }
    }

    /// 规范化 Windows 绝对路径字符串供日志/键值展示（仅对纯 ASCII 字符做小写化，不篡改非 ASCII NTFS 字符身份）。
    ///
    /// 若输入不是合法无穿越的 Windows 绝对路径（例如包含 `..`、非法 ADS、控制字符或首尾空白），返回 `None`。
    pub fn normalize_for_compare(raw: &str) -> Option<String> {
        let parsed = parse_windows_absolute_path(raw)?;
        let prefix = match parsed.root {
            WindowsPathRoot::Drive(drive) => format!("{drive}:"),
            WindowsPathRoot::Unc { server, share } => {
                format!(
                    "//{}/{}",
                    server.to_ascii_lowercase(),
                    share.to_ascii_lowercase()
                )
            }
        };
        if parsed.segments.is_empty() {
            Some(format!("{prefix}/"))
        } else {
            let lowered: Vec<String> = parsed
                .segments
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            Some(format!("{prefix}/{}", lowered.join("/")))
        }
    }

    /// 调用方已解析 Junction，即使末端尚未创建也可沿祖先链比对物理身份。
    fn has_ancestor(resolved: &Path, root_id: WindowsFileId) -> bool {
        resolved
            .ancestors()
            .any(|dir| query_existing_windows_file_id(dir) == Some(root_id))
    }

    /// 判断候选路径是否等于或在授权根目录之内（审查 #1 治本实现）：
    /// 1. 先经结构化词法安全初筛（拦截 `..`、ADS、控制字符、首尾空白、段尾点号与 Verbatim `.`）；
    /// 2. 当授权根目录存在时，直接以 Windows 内核目录身份
    ///    （`GetFileInformationByHandle` 卷序列号 + 文件索引）权威裁决，杜绝字符级错判与符号链接逃逸；
    /// 3. 仅当根目录离线时，退回 Windows 原生 `CompareStringOrdinal` 逐段比对。
    pub fn is_same_or_within_root(candidate: &str, allowed_root: &str) -> bool {
        let (Some(cand), Some(root)) = (
            parse_windows_absolute_path(candidate),
            parse_windows_absolute_path(allowed_root),
        ) else {
            return false;
        };

        let root_path = Path::new(allowed_root);
        let cand_path = Path::new(candidate);
        if let Some(root_id) = query_existing_windows_file_id(root_path) {
            return canonical_cli_path(cand_path)
                .is_ok_and(|resolved| has_ancestor(&resolved, root_id));
        }

        if !roots_equal_windows(&cand.root, &root.root) || cand.segments.len() < root.segments.len()
        {
            return false;
        }
        cand.segments[..root.segments.len()]
            .iter()
            .zip(root.segments.iter())
            .all(|(c_seg, r_seg)| win32_ordinal_eq_ignore_case(c_seg, r_seg))
    }
}

#[cfg(test)]
mod tests {
    use super::fs_guard::{
        PathGuardError, is_same_or_within_root, normalize_for_compare, validate_relative_subpath,
    };
    use super::ipc::{IpcPathError, WINDOWS_AF_UNIX_MAX_PATH_BYTES, validate_af_unix_socket_path};

    #[test]
    fn allows_normal_relative_workspace_subpaths() {
        assert_eq!(validate_relative_subpath("src/main.rs"), Ok(()));
        assert_eq!(validate_relative_subpath("docs\\README.md"), Ok(()));
        assert_eq!(validate_relative_subpath("./nested/file.txt"), Ok(()));
    }

    #[test]
    fn blocks_traversal_absolute_and_ntfs_ads_paths() {
        assert_eq!(
            validate_relative_subpath(""),
            Err(PathGuardError::EmptyPath)
        );
        assert_eq!(
            validate_relative_subpath("../secret.txt"),
            Err(PathGuardError::ParentTraversal)
        );
        assert_eq!(
            validate_relative_subpath("a/../../outside.txt"),
            Err(PathGuardError::ParentTraversal)
        );
        assert_eq!(
            validate_relative_subpath("notes.txt:hidden"),
            Err(PathGuardError::IllegalColonStream)
        );
        assert_eq!(
            validate_relative_subpath("C:\\Windows\\System32"),
            Err(PathGuardError::IllegalColonStream)
        );
        assert_eq!(
            validate_relative_subpath("\\\\server\\share\\file"),
            Err(PathGuardError::AbsoluteOrPrefixPath)
        );
        assert_eq!(
            validate_relative_subpath("/etc/passwd"),
            Err(PathGuardError::AbsoluteOrPrefixPath)
        );
        // R4-F1 回归：相对子路径拒绝控制字符、首尾/段尾空白与段尾点号
        assert_eq!(
            validate_relative_subpath("src/main.rs\n"),
            Err(PathGuardError::ControlCharacter)
        );
        assert_eq!(
            validate_relative_subpath("dir\r\n/file.txt"),
            Err(PathGuardError::ControlCharacter)
        );
        assert_eq!(
            validate_relative_subpath("a/b\u{1b}/c"),
            Err(PathGuardError::ControlCharacter)
        );
        assert_eq!(
            validate_relative_subpath("   "),
            Err(PathGuardError::IllegalSegmentBoundary)
        );
        assert_eq!(
            validate_relative_subpath("dir /file.txt"),
            Err(PathGuardError::IllegalSegmentBoundary)
        );
        assert_eq!(
            validate_relative_subpath("dir/file."),
            Err(PathGuardError::IllegalSegmentBoundary)
        );
    }

    #[test]
    fn guards_cwd_against_parent_traversal_colliding_names_and_normalizes_unc_and_dot() {
        assert_eq!(
            normalize_for_compare(r"D:\Project\App\One\"),
            Some("d:/project/app/one".to_string())
        );
        assert_eq!(
            normalize_for_compare(r"D:\Project\app\.\one"),
            Some("d:/project/app/one".to_string())
        );
        assert_eq!(
            normalize_for_compare(r"\\server\share\project"),
            Some("//server/share/project".to_string())
        );
        assert_eq!(
            normalize_for_compare(r"\\?\UNC\server\share\project"),
            Some("//server/share/project".to_string())
        );
        assert_eq!(
            normalize_for_compare(r"D:\Project\app\one\..\app-one"),
            None
        );

        assert!(is_same_or_within_root(
            r"D:\Project\app\one\sub",
            r"D:\Project\app\one"
        ));
        assert!(is_same_or_within_root(
            r"D:\Project\app\.\one",
            r"D:\Project\app\one"
        ));
        assert!(is_same_or_within_root(
            r"\\?\UNC\server\share\project\sub",
            r"\\server\share\project"
        ));
        assert!(is_same_or_within_root(
            r"\\?\D:\Project\app\one",
            r"D:\Project\app\one"
        ));

        // F1 回归：含 `..` 的越界路径与碰撞目录一律拦截
        assert!(!is_same_or_within_root(
            r"D:\Project\app\one\..\app-one",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            r"D:\Project\app\one\..\..\..\Windows\System32",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            r"D:\Project\app-one",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            r"D:\Project\app\one-extra",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            r"D:Project\app\one",
            r"D:\Project\app\one"
        ));

        // R2-F1 回归：非 ASCII / 多字节 UTF-8 畸形 verbatim 路径安全拒绝，绝不发生字符边界 Panic
        assert_eq!(normalize_for_compare(r"\\?\中文"), None);
        assert_eq!(normalize_for_compare(r"\\?\a🔥"), None);
        assert_eq!(normalize_for_compare(r"\\?\🔥\project"), None);
        assert!(!is_same_or_within_root(r"\\?\中文", r"D:\Project\app\one"));
        assert!(!is_same_or_within_root(r"\\?\a🔥", r"D:\Project\app\one"));

        // R2-F2 回归：拒绝盘符相对路径 `"D:"` 与原始卷设备 `\\?\D:`，仅放行带根分隔符的绝对路径
        assert_eq!(normalize_for_compare("D:"), None);
        assert_eq!(normalize_for_compare(r"\\?\D:"), None);
        assert!(!is_same_or_within_root("D:", r"D:\"));
        assert!(!is_same_or_within_root(r"\\?\D:", r"D:\"));
        assert_eq!(normalize_for_compare(r"D:\"), Some("d:/".to_string()));
        assert_eq!(normalize_for_compare(r"\\?\D:\"), Some("d:/".to_string()));
        assert!(is_same_or_within_root(r"\\?\D:\", r"D:\"));

        // R3-F1 回归：严禁 trim 静默剥除 NTFS 独立目录的 Unicode/ASCII 首尾空白、verbatim 尾空格与控制字符
        assert_eq!(normalize_for_compare("D:\\Project\\app\\one\u{3000}"), None);
        assert_eq!(normalize_for_compare("D:\\Project\\app\\one\u{00A0}"), None);
        assert_eq!(normalize_for_compare("\\\\?\\D:\\Project\\app\\one "), None);
        assert_eq!(
            normalize_for_compare("D:\\Project\\app\\one\u{3000}\\"),
            None
        );
        assert_eq!(normalize_for_compare("\nD:\\Project\\app\\one\n"), None);
        assert!(!is_same_or_within_root(
            "D:\\Project\\app\\one\u{3000}",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            "D:\\Project\\app\\one\u{00A0}",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            "\\\\?\\D:\\Project\\app\\one ",
            r"D:\Project\app\one"
        ));
        assert!(!is_same_or_within_root(
            "\nD:\\Project\\app\\one\n",
            r"D:\Project\app\one"
        ));
        // 正常含中间空格的目录名仍应放行
        assert!(is_same_or_within_root(
            r"D:\My Projects\App One\sub",
            r"D:\My Projects\App One"
        ));

        // R4-F1 回归：UNC 根段空白、NTFS 段尾点号、Verbatim `.` 折叠均拒绝，非 ASCII 大小写等价放行
        assert_eq!(normalize_for_compare(r"\\server\share \sub"), None);
        assert_eq!(
            normalize_for_compare("\\\\server\\share\u{3000}\\sub"),
            None
        );
        assert_eq!(normalize_for_compare(r"\\   \   \sub"), None);
        assert_eq!(normalize_for_compare(r"\\?\UNC\server\ share\sub"), None);
        assert_eq!(normalize_for_compare(r"D:\Project\workspace."), None);
        assert_eq!(normalize_for_compare(r"\\?\D:\Project\workspace."), None);
        assert!(!is_same_or_within_root(
            r"\\?\D:\Project\workspace.",
            r"D:\Project\workspace."
        ));
        assert_eq!(normalize_for_compare(r"\\?\D:\Project\.\one"), None);
        assert!(!is_same_or_within_root(
            r"\\?\D:\Project\one\.",
            r"D:\Project\one"
        ));
        assert!(is_same_or_within_root(
            r"D:\Project\CAFÉ\sub",
            r"D:\Project\Café"
        ));

        // 审查 #1 回归：Windows NTFS 真实目录身份与 CompareStringOrdinal 语义（K ≠ K，ΟΣ == οσ）
        assert!(!is_same_or_within_root(
            "D:\\Project\\\u{212A}\\sub",
            r"D:\Project\K"
        ));
        assert!(is_same_or_within_root(
            "D:\\Project\\\u{03BF}\u{03C3}\\sub",
            "D:\\Project\\\u{039F}\u{03A3}"
        ));

        // 真实磁盘目录实盘验证（K 与 K 独立目录绝不串单，ΟΣ 与 οσ 同一目录绝不误杀）
        let tmp_base =
            std::env::temp_dir().join(format!("auriga-ntfs-id-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_base);
        let dir_k = tmp_base.join("K");
        let dir_kelvin = tmp_base.join("\u{212A}");
        let dir_greek_upper = tmp_base.join("\u{039F}\u{03A3}");
        let dir_greek_lower = tmp_base.join("\u{03BF}\u{03C3}");
        std::fs::create_dir_all(&dir_k).expect("创建 K 目录");
        std::fs::create_dir_all(&dir_kelvin).expect("创建 Kelvin 目录");
        std::fs::create_dir_all(&dir_greek_upper).expect("创建 ΟΣ 目录");

        assert!(!is_same_or_within_root(
            dir_kelvin.to_str().expect("UTF-8"),
            dir_k.to_str().expect("UTF-8")
        ));
        assert!(is_same_or_within_root(
            dir_greek_lower.to_str().expect("UTF-8"),
            dir_greek_upper.to_str().expect("UTF-8")
        ));
        let _ = std::fs::remove_dir_all(&tmp_base);
    }

    #[test]
    fn validates_windows_af_unix_sun_len_limit() {
        assert_eq!(
            validate_af_unix_socket_path(r"C:\Users\dev\.codex\app-server-control.sock"),
            Ok(())
        );
        let too_long = "a".repeat(WINDOWS_AF_UNIX_MAX_PATH_BYTES + 1);
        assert_eq!(
            validate_af_unix_socket_path(&too_long),
            Err(IpcPathError::ExceedsSunLen {
                actual_bytes: WINDOWS_AF_UNIX_MAX_PATH_BYTES + 1,
                max_bytes: WINDOWS_AF_UNIX_MAX_PATH_BYTES,
            })
        );
    }
}
pub mod job;

#[cfg(feature = "secrets")]
pub mod secrets;
