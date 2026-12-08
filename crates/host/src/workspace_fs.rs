//! 宿主工作区沙箱只读文件检视、按需受管 Git 变更统计与自适应内联加短期只读 `Blob` 旁路模块。
//!
//! 严格履行安全边界与资源预算约束：
//! - **沙箱路径隔离**：所有目标相对路径经规范化与 `canonicalize_workspace_path` 物理核验，
//!   硬拦截 `..` 穿越、绝对路径、NTFS ADS、`.git` 内部目录、外部软链 / 目录 Junction 及悬空软链；
//! - **无 Shell 受管 Git 执行**：按需通过 `ManagedProcessRegistry` 拉起带 `GIT_OPTIONAL_LOCKS=0` 的
//!   无交互受管子进程，严格有界超时与输出字节上限并在异常时整树强杀；非 Git 目录或超时时安全降级；
//! - **有界预算与控制帧防护**：文件树优先保留全部变更文件并受条目数、路径字节与 `200 KiB` JSON 帧预算封顶；
//! - **自适应源码读取**：`<= 128 KiB` 且未触发 JSON 膨胀阈值时内联直返；`128..=512 KiB`（或 JSON 膨胀超安全线）
//!   写入内部保留所有者拥有的短期 TTL `ws-*` 只读 `Blob`，接入既有共享下行端点安全读取与周期过期 GC；
//! - **零敏感信息泄漏**：严禁向 `tracing` 日志、错误文案或 `Debug` 输出写入工作区路径或源码正文。

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    ContractErrorCategory, HostCreateDirectoryResult, HostDirectoryEntryWire,
    HostListDirectoriesResult, WORKSPACE_READ_FILE_INLINE_MAX_BYTES, WORKSPACE_READ_FILE_MAX_BYTES,
    WorkspaceFileChangeKind, WorkspaceFileEntryWire, WorkspaceFilesListResult,
    WorkspaceReadFileResult,
};
use auriga_control_plane::ports::blob::BlobLeasePort;
use auriga_control_plane::ports::workspace::{
    HostCreateDirectoryError, HostDirectoriesListRequest, HostDirectoryCreateRequest,
    WorkspaceFilesListRequest, WorkspaceFsPort, WorkspaceReadFileRequest,
};
use auriga_platform::open_readonly_share_delete;
use auriga_platform::paths::{
    canonicalize_workspace_path, list_host_root_dirs, resolve_user_home_dir,
};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};
use auriga_platform::random::generate_host_boot_id;

use crate::login_env::LoginEnvProvider;

/// 默认受管 Git 子进程单次执行有界超时。
pub const DEFAULT_GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// 默认工作区大源码旁路 `ws-*` 短期只读 Blob 生存时间（秒级，纳入宿主周期 GC）。
pub const DEFAULT_WS_BLOB_TTL: Duration = Duration::from_secs(300);
/// 默认单帧文件树条目硬封顶数量。
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 2_500;
/// 默认单帧文件树累计相对路径 UTF-8 字节预算。
pub const DEFAULT_MAX_LIST_PATH_BYTES: usize = 160 * 1024;
/// 为响应 JSON 与 `ServerFrame` 信封预留安全余量的保守帧载荷字节上限（远低于 `256 KiB` 硬上限）。
pub const MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES: usize = 200 * 1024;
/// 默认普通工作区目录遍历最大递归深度。
pub const DEFAULT_MAX_WALK_DEPTH: usize = 16;
/// 二进制嗅探前缀字节窗口（`8 KiB`）。
pub const BINARY_SNIFF_BYTES: usize = 8 * 1024;
/// 受管 Git 子进程标准输出硬上限（`4 MiB`），超限即关闭管道并强杀回收。
pub const MAX_GIT_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// 单次工作区目录遍历最多扫描的目录项数（防超大符号/依赖树拖慢事件循环）。
pub const MAX_WALK_SCANNED_ENTRIES: usize = 50_000;
/// `host_list_directories` 单次浏览最多返回的直接子目录条目数。
pub const DEFAULT_MAX_DIR_BROWSE_ENTRIES: usize = 500;
/// `host_list_directories` 单次浏览最多扫描的目录项数。
pub const MAX_DIR_BROWSE_SCANNED_ENTRIES: usize = 10_000;
/// `host_list_directories` 响应保守 JSON 字节上限（远低于 `256 KiB` 控制帧硬上限）。
pub const MAX_HOST_DIRS_FRAME_BUDGET_BYTES: usize = 180 * 1024;

/// 内部保留的短期只读工作区源码 Blob 所有者标识（绝不可能与任意握手客户端 `client_id` 冲突）。
const WS_BLOB_INTERNAL_OWNER: &str = "__auriga_workspace_readonly__";

/// 默认跳过的重型构建与版本控制目录名称（全小写比较，兼容 Windows/macOS/Linux）。
const SKIPPED_HEAVY_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".turbo",
    ".cache",
];

/// 基于宿主平台文件系统、受管 Git 子进程与临时 `Blob` 存储实现 [`WorkspaceFsPort`] 的适配器。
#[derive(Clone)]
pub struct HostWorkspaceFsAdapter {
    process_registry: Arc<ManagedProcessRegistry>,
    blob_lease: Arc<dyn BlobLeasePort>,
    login_env: Option<Arc<LoginEnvProvider>>,
    git_timeout: Duration,
    ws_blob_ttl: Duration,
    max_list_entries: usize,
    max_list_path_bytes: usize,
    max_walk_depth: usize,
    git_executable_override: Option<PathBuf>,
}

impl fmt::Debug for HostWorkspaceFsAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostWorkspaceFsAdapter")
            .field("has_login_env", &self.login_env.is_some())
            .field("git_timeout_ms", &self.git_timeout.as_millis())
            .field("ws_blob_ttl_ms", &self.ws_blob_ttl.as_millis())
            .field("max_list_entries", &self.max_list_entries)
            .field("max_list_path_bytes", &self.max_list_path_bytes)
            .field("max_walk_depth", &self.max_walk_depth)
            .field("has_git_override", &self.git_executable_override.is_some())
            .finish_non_exhaustive()
    }
}

impl HostWorkspaceFsAdapter {
    /// 使用受管进程注册表与临时 `Blob` 租约端口构造工作区沙箱适配器。
    #[must_use]
    pub fn new(
        process_registry: Arc<ManagedProcessRegistry>,
        blob_lease: Arc<dyn BlobLeasePort>,
    ) -> Self {
        Self {
            process_registry,
            blob_lease,
            login_env: None,
            git_timeout: DEFAULT_GIT_COMMAND_TIMEOUT,
            ws_blob_ttl: DEFAULT_WS_BLOB_TTL,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            max_list_path_bytes: DEFAULT_MAX_LIST_PATH_BYTES,
            max_walk_depth: DEFAULT_MAX_WALK_DEPTH,
            git_executable_override: None,
        }
    }

    /// 绑定异步登录环境预热提供器（仅同步非阻塞读取其已缓存快照中的 `PATH`）。
    #[must_use]
    pub fn with_login_env(mut self, login_env: Arc<LoginEnvProvider>) -> Self {
        self.login_env = Some(login_env);
        self
    }

    /// 覆写单次 Git 子进程有界超时上限。
    #[must_use]
    pub const fn with_git_timeout(mut self, timeout: Duration) -> Self {
        self.git_timeout = timeout;
        self
    }

    /// 覆写工作区大文本 `ws-*` 短期只读 Blob 生存时间。
    #[must_use]
    pub const fn with_ws_blob_ttl(mut self, ttl: Duration) -> Self {
        self.ws_blob_ttl = ttl;
        self
    }

    /// 覆写单帧文件列表条目数与累计路径字节预算。
    #[must_use]
    pub const fn with_list_budget(mut self, max_entries: usize, max_path_bytes: usize) -> Self {
        self.max_list_entries = max_entries;
        self.max_list_path_bytes = max_path_bytes;
        self
    }

    /// 覆写工作区普通目录遍历深度上限。
    #[must_use]
    pub const fn with_max_walk_depth(mut self, max_depth: usize) -> Self {
        self.max_walk_depth = max_depth;
        self
    }

    /// 显式覆写测试或受控环境使用的 `git` 可执行文件路径。
    #[must_use]
    pub fn with_git_executable_override(mut self, path: impl Into<PathBuf>) -> Self {
        self.git_executable_override = Some(path.into());
        self
    }

    fn resolve_git_executable(&self) -> Option<PathBuf> {
        if let Some(override_path) = &self.git_executable_override {
            return is_executable_file(override_path).then(|| override_path.clone());
        }
        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Some(provider) = &self.login_env
            && let Some(snapshot) = provider.cached_snapshot()
        {
            search_dirs.extend(snapshot.path_entries());
        }
        if let Some(raw_path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&raw_path) {
                if !search_dirs.iter().any(|existing| existing == &dir) {
                    search_dirs.push(dir);
                }
            }
        }
        find_git_in_dirs(&search_dirs)
    }

    fn run_git_bytes(
        &self,
        git_exe: &Path,
        workspace_root: &Path,
        args: &[&str],
        max_output_bytes: usize,
    ) -> Result<Vec<u8>, GitRunError> {
        let mut spec = ManagedProcessSpec::new(git_exe);
        spec.cwd = Some(workspace_root.to_path_buf());
        spec.args.push(OsString::from("-c"));
        spec.args.push(OsString::from("core.quotepath=false"));
        for arg in args {
            spec.args.push(OsString::from(arg));
        }
        spec.stdin = ProcessStdio::Null;
        spec.stdout = ProcessStdio::Piped;
        // 避免未读取 stderr 造成子进程阻塞，且绝不记录外部输出文本。
        spec.stderr = ProcessStdio::Null;
        spec.inherit_parent_env = true;
        spec.env_overrides
            .insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".to_owned());
        spec.env_overrides
            .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
        spec.env_overrides
            .insert("LC_ALL".to_owned(), "C".to_owned());

        let mut spawned = self
            .process_registry
            .spawn_captured(&spec)
            .map_err(|_| GitRunError::Failed)?;
        let Some(mut stdout) = spawned.stdout.take() else {
            let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
            return Err(GitRunError::Failed);
        };

        let output_exceeded = Arc::new(AtomicBool::new(false));
        let output_exceeded_reader = Arc::clone(&output_exceeded);
        let reader = std::thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut buf = Vec::new();
            let mut chunk = [0_u8; 8192];
            loop {
                let n = stdout.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                let next_len = buf.len().saturating_add(n);
                if next_len > max_output_bytes {
                    output_exceeded_reader.store(true, Ordering::Release);
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            drop(stdout);
            Ok(buf)
        });

        let deadline = Instant::now() + self.git_timeout;
        let mut exit_code: Option<i32> = None;
        loop {
            match spawned.group.try_wait() {
                Ok(Some(code)) => {
                    exit_code = Some(code);
                    break;
                }
                Ok(None) => {}
                Err(_) => {
                    let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
                    break;
                }
            }
            if output_exceeded.load(Ordering::Acquire) || Instant::now() >= deadline {
                let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let Ok(Ok(bytes)) = reader.join() else {
            let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
            return Err(GitRunError::Failed);
        };

        if output_exceeded.load(Ordering::Acquire) || bytes.len() > max_output_bytes {
            return Err(GitRunError::OutputTooLarge);
        }
        match exit_code {
            Some(0) => Ok(bytes),
            Some(_) => Err(GitRunError::NonZeroExit),
            None => Err(GitRunError::TimedOut),
        }
    }

    fn resolve_git_repo_context(&self, canonical_root: &Path) -> Option<GitRepoContext> {
        let git_exe = self.resolve_git_executable()?;
        let out = self
            .run_git_bytes(
                &git_exe,
                canonical_root,
                &["rev-parse", "--show-toplevel", "--show-prefix"],
                64 * 1024,
            )
            .ok()?;
        let text = std::str::from_utf8(&out).ok()?;
        let mut lines = text.split('\n');
        let toplevel_raw = lines.next()?.trim_end_matches('\r');
        if toplevel_raw.trim().is_empty() {
            return None;
        }
        let canonical_toplevel = canonicalize_workspace_path(Path::new(toplevel_raw)).ok()?;
        if !canonical_root.starts_with(&canonical_toplevel) {
            return None;
        }
        let prefix_raw = lines.next().unwrap_or("").trim_end_matches('\r');
        let repo_prefix = normalize_repo_prefix(prefix_raw);
        Some(GitRepoContext {
            git_exe,
            repo_prefix,
        })
    }

    fn collect_git_changes(
        &self,
        canonical_root: &Path,
        prefix_filter: Option<&str>,
    ) -> Option<BTreeMap<String, WorkspaceFileEntryWire>> {
        let ctx = self.resolve_git_repo_context(canonical_root)?;
        let status_bytes = self
            .run_git_bytes(
                &ctx.git_exe,
                canonical_root,
                &["status", "--porcelain=v1", "-z", "-uall", "--", "."],
                MAX_GIT_OUTPUT_BYTES,
            )
            .ok()?;

        let mut changes = parse_git_status_z(&status_bytes, &ctx.repo_prefix, prefix_filter);

        // 若仓库尚未有 HEAD 提交，`git diff --numstat -z HEAD` 会非零退出，安全跳过并保留 Added 状态。
        if let Ok(numstat_bytes) = self.run_git_bytes(
            &ctx.git_exe,
            canonical_root,
            &["diff", "--numstat", "-z", "HEAD", "--", "."],
            MAX_GIT_OUTPUT_BYTES,
        ) {
            let stats = parse_git_diff_numstat_z(&numstat_bytes, &ctx.repo_prefix, prefix_filter);
            for (path, (additions, deletions)) in stats {
                if let Some(entry) = changes.get_mut(&path) {
                    entry.additions = additions;
                    entry.deletions = deletions;
                }
            }
        }

        Some(changes)
    }

    fn read_git_head_file(&self, canonical_root: &Path, rel_path: &str) -> Option<BoundedFileData> {
        let ctx = self.resolve_git_repo_context(canonical_root)?;
        let git_rel = if ctx.repo_prefix.is_empty() {
            rel_path.to_owned()
        } else {
            format!("{}{}", ctx.repo_prefix, rel_path)
        };
        let spec_arg = format!("HEAD:{git_rel}");
        let limit = usize::try_from(WORKSPACE_READ_FILE_MAX_BYTES).unwrap_or(usize::MAX);
        match self.run_git_bytes(&ctx.git_exe, canonical_root, &["show", &spec_arg], limit) {
            Ok(bytes) => Some(BoundedFileData::Bytes(bytes)),
            Err(GitRunError::OutputTooLarge) => Some(BoundedFileData::ExceedsLimit {
                actual_len: WORKSPACE_READ_FILE_MAX_BYTES.saturating_add(1),
            }),
            Err(GitRunError::NonZeroExit | GitRunError::Failed | GitRunError::TimedOut) => None,
        }
    }

    fn build_inline_or_blob_response(
        &self,
        session_id: String,
        rel_path: String,
        current_data: BoundedFileData,
        base_data: Option<BoundedFileData>,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
        let byte_len = current_data.byte_len();
        let base_byte_len = base_data.as_ref().map(BoundedFileData::byte_len);

        let (BoundedFileData::Bytes(current_bytes), base_bytes_opt) = (current_data, base_data)
        else {
            return Ok(exceeds_limit_read_result(
                session_id,
                rel_path,
                byte_len,
                base_byte_len,
            ));
        };
        let base_bytes = match base_bytes_opt {
            Some(BoundedFileData::Bytes(b)) => Some(b),
            Some(BoundedFileData::ExceedsLimit { .. }) => {
                return Ok(exceeds_limit_read_result(
                    session_id,
                    rel_path,
                    byte_len,
                    base_byte_len,
                ));
            }
            None => None,
        };

        let Some(current_text) = validate_utf8_text(&current_bytes) else {
            return Ok(binary_read_result(
                session_id,
                rel_path,
                byte_len,
                base_byte_len,
            ));
        };
        let base_text = match base_bytes.as_deref() {
            Some(bytes) => {
                let Some(text) = validate_utf8_text(bytes) else {
                    return Ok(binary_read_result(
                        session_id,
                        rel_path,
                        byte_len,
                        base_byte_len,
                    ));
                };
                Some(text)
            }
            None => None,
        };

        let inline_total = current_bytes
            .len()
            .saturating_add(base_bytes.as_ref().map_or(0, Vec::len));

        if inline_total <= WORKSPACE_READ_FILE_INLINE_MAX_BYTES {
            let candidate = WorkspaceReadFileResult {
                session_id: session_id.clone(),
                path: rel_path.clone(),
                content: Some(current_text.to_owned()),
                base_content: base_text.map(str::to_owned),
                content_blob_id: None,
                base_content_blob_id: None,
                is_binary: false,
                exceeds_size_limit: false,
                byte_len,
                base_byte_len,
            };
            // 防范包含大量引号/转义字符的边界文本在 JSON 序列化后膨胀突破 256 KiB 控制帧上限。
            if let Ok(encoded) = serde_json::to_vec(&candidate)
                && encoded.len() <= MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES
            {
                return Ok(candidate);
            }
        }

        let (content, base_content, content_blob_id, base_content_blob_id) =
            self.stage_ws_blob_pair(&current_bytes, base_bytes.as_deref())?;

        Ok(WorkspaceReadFileResult {
            session_id,
            path: rel_path,
            content,
            base_content,
            content_blob_id,
            base_content_blob_id,
            is_binary: false,
            exceeds_size_limit: false,
            byte_len,
            base_byte_len,
        })
    }

    fn stage_ws_blob_pair(
        &self,
        current_bytes: &[u8],
        base_bytes: Option<&[u8]>,
    ) -> Result<StagedWorkspacePair, ContractErrorCategory> {
        let ttl_ms = i64::try_from(self.ws_blob_ttl.as_millis().max(1)).unwrap_or(300_000);
        let expires_at_ms = current_unix_ms().saturating_add(ttl_ms);

        let (content, content_blob_id) = if current_bytes.is_empty() {
            (Some(String::new()), None)
        } else {
            let blob_id = generate_ws_blob_id()?;
            self.blob_lease.stage_ephemeral_blob(
                &blob_id,
                WS_BLOB_INTERNAL_OWNER,
                "text/plain; charset=utf-8",
                current_bytes,
                expires_at_ms,
            )?;
            (None, Some(blob_id))
        };

        let (base_content, base_content_blob_id) = match base_bytes {
            Some([]) => (Some(String::new()), None),
            Some(raw_base) => {
                let staged = (|| -> Result<String, ContractErrorCategory> {
                    let blob_id = generate_ws_blob_id()?;
                    self.blob_lease.stage_ephemeral_blob(
                        &blob_id,
                        WS_BLOB_INTERNAL_OWNER,
                        "text/plain; charset=utf-8",
                        raw_base,
                        expires_at_ms,
                    )?;
                    Ok(blob_id)
                })();
                match staged {
                    Ok(blob_id) => (None, Some(blob_id)),
                    Err(err) => {
                        if let Some(first) = &content_blob_id {
                            let _ = self
                                .blob_lease
                                .release_ephemeral(first, WS_BLOB_INTERNAL_OWNER);
                        }
                        return Err(err);
                    }
                }
            }
            None => (None, None),
        };

        Ok((content, base_content, content_blob_id, base_content_blob_id))
    }
}

type StagedWorkspacePair = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

impl WorkspaceFsPort for HostWorkspaceFsAdapter {
    fn list_files(
        &self,
        req: &WorkspaceFilesListRequest,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
        let canonical_root = validate_workspace_root(&req.canonical_workspace_path)?;
        let prefix_filter = match req.path_prefix.as_deref() {
            Some(raw) => {
                let norm = normalize_relative_path(raw, true)?;
                (!norm.is_empty()).then_some(norm)
            }
            None => None,
        };

        let changed_map = self
            .collect_git_changes(&canonical_root, prefix_filter.as_deref())
            .unwrap_or_default();

        let (unchanged_paths, walk_truncated) = if req.changed_only {
            (Vec::new(), false)
        } else {
            walk_workspace_files(
                &canonical_root,
                prefix_filter.as_deref(),
                self.max_walk_depth,
                &changed_map,
            )
        };

        let changed_entries: Vec<WorkspaceFileEntryWire> = changed_map.into_values().collect();
        let total_candidates = if walk_truncated {
            None
        } else {
            Some(
                u64::try_from(changed_entries.len().saturating_add(unchanged_paths.len()))
                    .unwrap_or(u64::MAX),
            )
        };

        let budget = ListBudget {
            entries: self.max_list_entries,
            path_bytes: self.max_list_path_bytes,
            json_bytes: MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES,
        };
        let (files, budget_truncated) =
            pack_bounded_entries(&req.session_id, changed_entries, unchanged_paths, budget);

        Ok(WorkspaceFilesListResult {
            session_id: req.session_id.clone(),
            files,
            truncated: walk_truncated || budget_truncated,
            total_count: total_candidates,
        })
    }

    fn read_file(
        &self,
        req: &WorkspaceReadFileRequest,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
        let canonical_root = validate_workspace_root(&req.canonical_workspace_path)?;
        let rel_path = normalize_relative_path(&req.path, false)?;
        let candidate = join_relative_path(&canonical_root, &rel_path);

        let mut base_data: Option<BoundedFileData> = None;
        let current_data = match fs::symlink_metadata(&candidate) {
            Ok(_) => {
                let canonical_target = canonicalize_workspace_path(&candidate)
                    .map_err(|_| ContractErrorCategory::InvalidRequest)?;
                if !canonical_target.starts_with(&canonical_root)
                    || canonical_target == canonical_root
                    || !canonical_target.is_file()
                {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                let data = read_bounded_file_bytes(&canonical_target)?;
                // 仅在当前文件大小合法且为有效 UTF-8 文本时才按需拉起 git show，节省无效子进程开销。
                if req.include_base
                    && let BoundedFileData::Bytes(ref current_bytes) = data
                    && validate_utf8_text(current_bytes).is_some()
                {
                    base_data = self.read_git_head_file(&canonical_root, &rel_path);
                }
                data
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                // 目标不存在时，先逐级验证全部已存在父级祖先无悬空软链且物理位置仍在工作区根内。
                ensure_existing_ancestors_within_root(&canonical_root, &rel_path)?;
                if !req.include_base {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                let Some(head_data) = self.read_git_head_file(&canonical_root, &rel_path) else {
                    return Err(ContractErrorCategory::InvalidRequest);
                };
                base_data = Some(head_data);
                BoundedFileData::Bytes(Vec::new())
            }
            Err(_) => return Err(ContractErrorCategory::InvalidRequest),
        };

        self.build_inline_or_blob_response(
            req.session_id.clone(),
            rel_path,
            current_data,
            base_data,
        )
    }

    fn list_directories(
        &self,
        req: &HostDirectoriesListRequest,
    ) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
        list_host_directories_impl(req.path.as_deref())
    }

    fn create_directory(
        &self,
        req: &HostDirectoryCreateRequest,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
        create_host_directory_impl(&req.parent_path, &req.name)
    }
}

/// 单个新文件夹名称最大允许 UTF-8 字节数（兼容主流文件系统 `NAME_MAX` / `255` 约束）。
const MAX_SINGLE_DIR_NAME_BYTES: usize = 255;

/// Windows 保留设备名列表（大小写不敏感，含附加扩展名如 `nul.txt` 亦拦截）。
const WINDOWS_RESERVED_DEVICE_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn create_host_directory_impl(
    raw_parent: &str,
    raw_name: &str,
) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
    let trimmed_parent = raw_parent.trim();
    if trimmed_parent.is_empty()
        || trimmed_parent.contains('\0')
        || trimmed_parent.chars().any(char::is_control)
    {
        return Err(HostCreateDirectoryError::InvalidParentPath);
    }

    validate_single_directory_name(raw_name)?;

    let canonical_parent = canonicalize_workspace_path(Path::new(trimmed_parent))
        .map_err(|_| HostCreateDirectoryError::InvalidParentPath)?;
    if !canonical_parent.is_dir() {
        return Err(HostCreateDirectoryError::InvalidParentPath);
    }

    let candidate = canonical_parent.join(raw_name);
    // 严格单层原子创建（禁止递归 create_dir_all），并在错误映射中绝不暴露路径或系统原文。
    if let Err(err) = fs::create_dir(&candidate) {
        return Err(map_create_dir_io_error(err.kind()));
    }

    let canonical_created = canonicalize_workspace_path(&candidate).unwrap_or(candidate);
    if canonical_created.parent() != Some(canonical_parent.as_path()) {
        return Err(HostCreateDirectoryError::InvalidParentPath);
    }

    Ok(HostCreateDirectoryResult {
        path: canonical_created.to_string_lossy().into_owned(),
        name: raw_name.to_owned(),
        parent_path: canonical_parent.to_string_lossy().into_owned(),
    })
}

fn validate_single_directory_name(name: &str) -> Result<(), HostCreateDirectoryError> {
    if name.trim().is_empty() || name.len() > MAX_SINGLE_DIR_NAME_BYTES {
        return Err(HostCreateDirectoryError::InvalidDirectoryName);
    }
    if name == "." || name == ".." {
        return Err(HostCreateDirectoryError::InvalidDirectoryName);
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(HostCreateDirectoryError::InvalidDirectoryName);
    }
    if name.chars().any(|ch| {
        ch == '\0'
            || ch.is_control()
            || matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return Err(HostCreateDirectoryError::InvalidDirectoryName);
    }
    let stem = name.split('.').next().unwrap_or(name);
    if WINDOWS_RESERVED_DEVICE_NAMES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return Err(HostCreateDirectoryError::InvalidDirectoryName);
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(HostCreateDirectoryError::InvalidDirectoryName),
    }
}

const fn map_create_dir_io_error(kind: io::ErrorKind) -> HostCreateDirectoryError {
    match kind {
        io::ErrorKind::AlreadyExists => HostCreateDirectoryError::AlreadyExists,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            HostCreateDirectoryError::PermissionDenied
        }
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
            HostCreateDirectoryError::InvalidParentPath
        }
        io::ErrorKind::InvalidInput => HostCreateDirectoryError::InvalidDirectoryName,
        _ => HostCreateDirectoryError::Unavailable,
    }
}

fn list_host_directories_impl(
    raw_path: Option<&str>,
) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
    let home_dir = resolve_user_home_dir()
        .and_then(|p| canonicalize_workspace_path(&p).ok())
        .filter(|p| p.is_dir());
    let root_dirs: Vec<PathBuf> = list_host_root_dirs()
        .into_iter()
        .map(|r| canonicalize_workspace_path(&r).unwrap_or(r))
        .collect();

    let canonical_target = resolve_browse_target_dir(raw_path, home_dir.as_ref(), &root_dirs)?;
    let (raw_entries, scan_truncated) = scan_direct_subdirectories(&canonical_target)?;

    let current_path = canonical_target.to_string_lossy().into_owned();
    let parent_path = canonical_target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned());
    let home_path = home_dir.map(|p| p.to_string_lossy().into_owned());
    let roots: Vec<String> = root_dirs
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();

    let (entries, budget_truncated) = pack_bounded_host_directories(
        &current_path,
        parent_path.as_deref(),
        home_path.as_deref(),
        &roots,
        raw_entries,
    );

    Ok(HostListDirectoriesResult {
        current_path,
        parent_path,
        home_path,
        roots,
        entries,
        truncated: scan_truncated || budget_truncated,
    })
}

fn resolve_browse_target_dir(
    raw_path: Option<&str>,
    home_dir: Option<&PathBuf>,
    root_dirs: &[PathBuf],
) -> Result<PathBuf, ContractErrorCategory> {
    match raw_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.contains('\0') || raw.chars().any(char::is_control) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let target = canonicalize_workspace_path(Path::new(raw))
                .map_err(|_| ContractErrorCategory::InvalidRequest)?;
            if !target.is_dir() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            Ok(target)
        }
        None => {
            if let Some(home) = home_dir {
                Ok(home.clone())
            } else if let Some(first_root) = root_dirs.first() {
                Ok(first_root.clone())
            } else {
                Err(ContractErrorCategory::InternalUnavailable)
            }
        }
    }
}

fn scan_direct_subdirectories(
    canonical_target: &Path,
) -> Result<(Vec<HostDirectoryEntryWire>, bool), ContractErrorCategory> {
    let read_dir =
        fs::read_dir(canonical_target).map_err(|_| ContractErrorCategory::InvalidRequest)?;

    let mut scan_truncated = false;
    let mut raw_entries: Vec<HostDirectoryEntryWire> = Vec::new();

    for (scanned, item) in read_dir.enumerate() {
        if scanned >= MAX_DIR_BROWSE_SCANNED_ENTRIES {
            scan_truncated = true;
            break;
        }
        let Ok(entry) = item else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.is_empty() || name.eq_ignore_ascii_case(".git") {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let child_path = canonical_target.join(&name);
        let is_dir = if file_type.is_dir() {
            true
        } else if file_type.is_symlink() {
            fs::metadata(&child_path).is_ok_and(|meta| meta.is_dir())
        } else {
            false
        };
        if !is_dir {
            continue;
        }
        // 仅探测 `.git` 元数据标记（兼容目录与 worktree `.git` 文件），绝不打开或读取任何文件内容。
        let is_git_repo = fs::symlink_metadata(child_path.join(".git")).is_ok();
        raw_entries.push(HostDirectoryEntryWire {
            name,
            path: child_path.to_string_lossy().into_owned(),
            is_git_repo,
        });
    }

    raw_entries.sort_by(|a, b| {
        let a_hidden = a.name.starts_with('.');
        let b_hidden = b.name.starts_with('.');
        a_hidden
            .cmp(&b_hidden)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok((raw_entries, scan_truncated))
}

fn pack_bounded_host_directories(
    current_path: &str,
    parent_path: Option<&str>,
    home_path: Option<&str>,
    roots: &[String],
    sorted_entries: Vec<HostDirectoryEntryWire>,
) -> (Vec<HostDirectoryEntryWire>, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let base_overhead = current_path.len()
        + parent_path.map_or(0, str::len)
        + home_path.map_or(0, str::len)
        + roots.iter().map(String::len).sum::<usize>()
        + 512;
    let mut estimated_bytes = base_overhead;

    for entry in sorted_entries {
        if kept.len() >= DEFAULT_MAX_DIR_BROWSE_ENTRIES {
            truncated = true;
            break;
        }
        let entry_est = entry.name.len() + entry.path.len() + 64;
        if estimated_bytes.saturating_add(entry_est) > MAX_HOST_DIRS_FRAME_BUDGET_BYTES {
            truncated = true;
            break;
        }
        estimated_bytes = estimated_bytes.saturating_add(entry_est);
        kept.push(entry);
    }

    // 兜底核验真实 JSON 序列化体积（防止含大量需转义字符的路径突破控制帧预算）。
    while !kept.is_empty() {
        let probe = HostListDirectoriesResult {
            current_path: current_path.to_owned(),
            parent_path: parent_path.map(str::to_owned),
            home_path: home_path.map(str::to_owned),
            roots: roots.to_vec(),
            entries: kept.clone(),
            truncated: true,
        };
        if let Ok(encoded) = serde_json::to_vec(&probe)
            && encoded.len() <= MAX_HOST_DIRS_FRAME_BUDGET_BYTES
        {
            break;
        }
        kept.pop();
        truncated = true;
    }

    (kept, truncated)
}

#[derive(Clone)]
enum BoundedFileData {
    Bytes(Vec<u8>),
    ExceedsLimit { actual_len: u64 },
}

impl BoundedFileData {
    fn byte_len(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            Self::ExceedsLimit { actual_len } => *actual_len,
        }
    }
}

#[derive(Debug)]
enum GitRunError {
    Failed,
    TimedOut,
    OutputTooLarge,
    NonZeroExit,
}

struct GitRepoContext {
    git_exe: PathBuf,
    repo_prefix: String,
}

#[derive(Clone, Copy)]
struct ListBudget {
    entries: usize,
    path_bytes: usize,
    json_bytes: usize,
}

fn validate_workspace_root(raw_root: &str) -> Result<PathBuf, ContractErrorCategory> {
    if raw_root.trim().is_empty() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let root = canonicalize_workspace_path(Path::new(raw_root))
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if !root.is_dir() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(root)
}

/// 严格校验并归一化工作区相对路径（使用 `/` 分隔）。
///
/// 拦截：空字符、控制字符、前导 `/` 或 `\`、Windows 盘符前缀及 NTFS ADS（`:`）、`..` 分段以及任意大小写 `.git` 分段。
fn normalize_relative_path(raw: &str, allow_empty: bool) -> Result<String, ContractErrorCategory> {
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if has_windows_drive_prefix(raw) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let mut segments = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.eq_ignore_ascii_case(".git") {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        #[cfg(windows)]
        if seg.contains(':') {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let seg_path = Path::new(seg);
        if seg_path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        segments.push(seg);
    }
    if segments.is_empty() && !allow_empty {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(segments.join("/"))
}

fn has_windows_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn join_relative_path(root: &Path, rel_path: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    for seg in rel_path.split('/').filter(|s| !s.is_empty()) {
        out.push(seg);
    }
    out
}

/// 逐级检查目标相对路径的祖先目录（用于已删除文件场景），拦截任何悬空软链或工作区外目录链接。
fn ensure_existing_ancestors_within_root(
    canonical_root: &Path,
    rel_path: &str,
) -> Result<(), ContractErrorCategory> {
    let mut current = canonical_root.to_path_buf();
    let segments: Vec<&str> = rel_path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    // 对已存在的前缀目录逐层检查是否可解析且落于根内；后续不存在段确保不是悬空符号链接。
    for seg in segments {
        current.push(seg);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                let resolved = canonicalize_workspace_path(&current)
                    .map_err(|_| ContractErrorCategory::InvalidRequest)?;
                if !resolved.starts_with(canonical_root) {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                if meta.file_type().is_symlink() && !resolved.exists() {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => break,
            Err(_) => return Err(ContractErrorCategory::InvalidRequest),
        }
    }
    Ok(())
}

fn read_bounded_file_bytes(path: &Path) -> Result<BoundedFileData, ContractErrorCategory> {
    let mut file = open_readonly_share_delete(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ContractErrorCategory::InvalidRequest
        } else {
            ContractErrorCategory::InternalUnavailable
        }
    })?;
    let meta_len = file
        .metadata()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .len();
    if meta_len > WORKSPACE_READ_FILE_MAX_BYTES {
        // 超过 512 KiB 时零分配且不读取文件内容，准确返回磁盘真实字节数。
        return Ok(BoundedFileData::ExceedsLimit {
            actual_len: meta_len,
        });
    }
    let take_limit = WORKSPACE_READ_FILE_MAX_BYTES.saturating_add(1);
    let mut buf = Vec::with_capacity(usize::try_from(meta_len).unwrap_or(0));
    (&mut file)
        .take(take_limit)
        .read_to_end(&mut buf)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let actual = u64::try_from(buf.len()).unwrap_or(u64::MAX);
    if actual > WORKSPACE_READ_FILE_MAX_BYTES {
        return Ok(BoundedFileData::ExceedsLimit { actual_len: actual });
    }
    Ok(BoundedFileData::Bytes(buf))
}

fn validate_utf8_text(bytes: &[u8]) -> Option<&str> {
    let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)];
    if sniff.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

fn exceeds_limit_read_result(
    session_id: String,
    rel_path: String,
    byte_len: u64,
    base_byte_len: Option<u64>,
) -> WorkspaceReadFileResult {
    WorkspaceReadFileResult {
        session_id,
        path: rel_path,
        content: None,
        base_content: None,
        content_blob_id: None,
        base_content_blob_id: None,
        is_binary: false,
        exceeds_size_limit: true,
        byte_len,
        base_byte_len,
    }
}

fn binary_read_result(
    session_id: String,
    rel_path: String,
    byte_len: u64,
    base_byte_len: Option<u64>,
) -> WorkspaceReadFileResult {
    WorkspaceReadFileResult {
        session_id,
        path: rel_path,
        content: None,
        base_content: None,
        content_blob_id: None,
        base_content_blob_id: None,
        is_binary: true,
        exceeds_size_limit: false,
        byte_len,
        base_byte_len,
    }
}

fn generate_ws_blob_id() -> Result<String, ContractErrorCategory> {
    let hi = generate_host_boot_id().map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let lo = generate_host_boot_id().map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    Ok(format!("ws-{hi:016x}{lo:016x}"))
}

fn current_unix_ms() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

fn find_git_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        if dir.as_os_str().is_empty() {
            continue;
        }
        #[cfg(windows)]
        let candidate = dir.join("git.exe");
        #[cfg(not(windows))]
        let candidate = dir.join("git");
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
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

fn normalize_repo_prefix(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}/")
    }
}

fn strip_repo_prefix<'a>(raw_path: &'a str, repo_prefix: &str) -> Option<&'a str> {
    if repo_prefix.is_empty() {
        Some(raw_path)
    } else {
        raw_path.strip_prefix(repo_prefix)
    }
}

fn matches_path_prefix(rel_path: &str, prefix: Option<&str>) -> bool {
    let Some(p) = prefix else {
        return true;
    };
    rel_path == p || rel_path.starts_with(&format!("{p}/"))
}

fn should_skip_dir_name(name: &str) -> bool {
    SKIPPED_HEAVY_DIRS
        .iter()
        .any(|skip| name.eq_ignore_ascii_case(skip))
}

fn map_git_status_kind(x: u8, y: u8) -> Option<WorkspaceFileChangeKind> {
    if x == b'!' && y == b'!' {
        return None;
    }
    if x == b'?' && y == b'?' {
        return Some(WorkspaceFileChangeKind::Added);
    }
    if x == b'D' || y == b'D' {
        return Some(WorkspaceFileChangeKind::Deleted);
    }
    if x == b'A' || y == b'A' || x == b'R' || x == b'C' {
        return Some(WorkspaceFileChangeKind::Added);
    }
    if x == b'M' || y == b'M' || x == b'T' || y == b'T' || x == b'U' || y == b'U' {
        return Some(WorkspaceFileChangeKind::Modified);
    }
    None
}

fn parse_git_status_z(
    bytes: &[u8],
    repo_prefix: &str,
    prefix_filter: Option<&str>,
) -> BTreeMap<String, WorkspaceFileEntryWire> {
    let mut out = BTreeMap::new();
    let mut parts = bytes.split(|&b| b == 0);
    while let Some(raw_rec) = parts.next() {
        if raw_rec.len() < 4 {
            continue;
        }
        let x = raw_rec[0];
        let y = raw_rec[1];
        if raw_rec[2] != b' ' {
            continue;
        }
        let Ok(raw_path) = std::str::from_utf8(&raw_rec[3..]) else {
            continue;
        };
        // `git status --porcelain=v1 -z` 对于重命名/拷贝记录后紧跟原路径（`XY new\0old\0`），需消费多余原路径段。
        if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            let _old_path = parts.next();
        }
        let Some(kind) = map_git_status_kind(x, y) else {
            continue;
        };
        let Some(after_prefix) = strip_repo_prefix(raw_path, repo_prefix) else {
            continue;
        };
        let Ok(rel_path) = normalize_relative_path(after_prefix, false) else {
            continue;
        };
        if has_skipped_heavy_component(&rel_path) || !matches_path_prefix(&rel_path, prefix_filter)
        {
            continue;
        }
        out.insert(
            rel_path.clone(),
            WorkspaceFileEntryWire {
                path: rel_path,
                change_kind: Some(kind),
                additions: None,
                deletions: None,
            },
        );
    }
    out
}

fn parse_git_diff_numstat_z(
    bytes: &[u8],
    repo_prefix: &str,
    prefix_filter: Option<&str>,
) -> HashMap<String, (Option<u32>, Option<u32>)> {
    let mut out = HashMap::new();
    let mut parts = bytes.split(|&b| b == 0);
    while let Some(raw_rec) = parts.next() {
        if raw_rec.is_empty() {
            continue;
        }
        let Ok(rec) = std::str::from_utf8(raw_rec) else {
            continue;
        };
        let mut cols = rec.splitn(3, '\t');
        let (Some(add_s), Some(del_s), Some(path_part)) = (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        // `-z` 模式下遇到重命名/拷贝时第 3 列为空串，随后跟着 `\0old\0new\0`。
        let target_raw = if path_part.is_empty() {
            let Some(_old_bytes) = parts.next() else {
                break;
            };
            let Some(new_bytes) = parts.next() else {
                break;
            };
            let Ok(new_str) = std::str::from_utf8(new_bytes) else {
                continue;
            };
            new_str
        } else {
            path_part
        };

        let Some(after_prefix) = strip_repo_prefix(target_raw, repo_prefix) else {
            continue;
        };
        let Ok(rel_path) = normalize_relative_path(after_prefix, false) else {
            continue;
        };
        if has_skipped_heavy_component(&rel_path) || !matches_path_prefix(&rel_path, prefix_filter)
        {
            continue;
        }
        let additions = parse_numstat_count(add_s);
        let deletions = parse_numstat_count(del_s);
        if additions.is_some() || deletions.is_some() {
            out.insert(rel_path, (additions, deletions));
        }
    }
    out
}

fn parse_numstat_count(raw: &str) -> Option<u32> {
    if raw == "-" {
        return None;
    }
    let val = raw.parse::<u64>().ok()?;
    Some(u32::try_from(val).unwrap_or(u32::MAX))
}

fn has_skipped_heavy_component(rel_path: &str) -> bool {
    let mut parts = rel_path.split('/').peekable();
    while let Some(seg) = parts.next() {
        // 仅跳过目录片段或已知重型目录名本身（如直接命名为 node_modules 的目录）。
        if parts.peek().is_some() && should_skip_dir_name(seg) {
            return true;
        }
    }
    false
}

fn walk_workspace_files(
    canonical_root: &Path,
    prefix_filter: Option<&str>,
    max_depth: usize,
    changed_map: &BTreeMap<String, WorkspaceFileEntryWire>,
) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String, usize)> =
        vec![(canonical_root.to_path_buf(), String::new(), 0)];
    let mut scanned = 0_usize;
    let mut scan_truncated = false;

    while let Some((dir_path, rel_dir, depth)) = stack.pop() {
        if depth > max_depth {
            continue;
        }
        if scanned >= MAX_WALK_SCANNED_ENTRIES {
            scan_truncated = true;
            break;
        }
        let Ok(entries) = fs::read_dir(&dir_path) else {
            continue;
        };
        let mut children: Vec<(PathBuf, String)> = Vec::new();
        for entry_res in entries {
            let Ok(entry) = entry_res else {
                continue;
            };
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            if should_skip_dir_name(name) {
                continue;
            }
            children.push((entry.path(), name.to_owned()));
        }
        children.sort_by(|a, b| b.1.cmp(&a.1));

        for (child_path, child_name) in children {
            if scanned >= MAX_WALK_SCANNED_ENTRIES {
                scan_truncated = true;
                break;
            }
            scanned += 1;

            let child_rel = if rel_dir.is_empty() {
                child_name.clone()
            } else {
                format!("{rel_dir}/{child_name}")
            };

            let Ok(rel_norm) = normalize_relative_path(&child_rel, false) else {
                continue;
            };

            let Ok(meta) = fs::symlink_metadata(&child_path) else {
                continue;
            };

            if meta.file_type().is_symlink() {
                // 绝不跟随目录软链/Junction 递归展开；文件软链仅当规范物理路径落于工作区根内才纳入。
                let Ok(resolved) = canonicalize_workspace_path(&child_path) else {
                    continue;
                };
                if resolved.starts_with(canonical_root)
                    && resolved.is_file()
                    && matches_path_prefix(&rel_norm, prefix_filter)
                    && !changed_map.contains_key(&rel_norm)
                {
                    out.push(rel_norm);
                }
                continue;
            }

            if meta.is_dir() {
                if depth < max_depth && may_contain_prefix(&rel_norm, prefix_filter) {
                    stack.push((child_path, rel_norm, depth + 1));
                }
            } else if meta.is_file()
                && matches_path_prefix(&rel_norm, prefix_filter)
                && !changed_map.contains_key(&rel_norm)
            {
                out.push(rel_norm);
            }
        }
        if scan_truncated {
            break;
        }
    }

    out.sort();
    (out, scan_truncated)
}

fn may_contain_prefix(dir_rel: &str, prefix_filter: Option<&str>) -> bool {
    let Some(prefix) = prefix_filter else {
        return true;
    };
    prefix == dir_rel
        || prefix.starts_with(&format!("{dir_rel}/"))
        || dir_rel.starts_with(&format!("{prefix}/"))
}

fn pack_bounded_entries(
    session_id: &str,
    changed_entries: Vec<WorkspaceFileEntryWire>,
    unchanged_paths: Vec<String>,
    budget: ListBudget,
) -> (Vec<WorkspaceFileEntryWire>, bool) {
    let base_overhead = serde_json::to_vec(&WorkspaceFilesListResult {
        session_id: session_id.to_owned(),
        files: Vec::new(),
        truncated: false,
        total_count: Some(u64::MAX),
    })
    .map_or(256, |v| v.len().saturating_add(64));

    let mut chosen = Vec::new();
    let mut used_entries = 0_usize;
    let mut used_path_bytes = 0_usize;
    let mut used_json_bytes = base_overhead;
    let mut truncated = false;

    let try_push = |entry: WorkspaceFileEntryWire,
                    chosen: &mut Vec<WorkspaceFileEntryWire>,
                    used_entries: &mut usize,
                    used_path_bytes: &mut usize,
                    used_json_bytes: &mut usize|
     -> bool {
        let next_entries = used_entries.saturating_add(1);
        let next_path_bytes = used_path_bytes.saturating_add(entry.path.len());
        let item_json_len =
            serde_json::to_vec(&entry).map_or(usize::MAX, |v| v.len().saturating_add(1));
        let next_json_bytes = used_json_bytes.saturating_add(item_json_len);
        if next_entries > budget.entries
            || next_path_bytes > budget.path_bytes
            || next_json_bytes > budget.json_bytes
        {
            return false;
        }
        *used_entries = next_entries;
        *used_path_bytes = next_path_bytes;
        *used_json_bytes = next_json_bytes;
        chosen.push(entry);
        true
    };

    for entry in changed_entries {
        if !try_push(
            entry,
            &mut chosen,
            &mut used_entries,
            &mut used_path_bytes,
            &mut used_json_bytes,
        ) {
            truncated = true;
            break;
        }
    }

    if !truncated {
        for path in unchanged_paths {
            let entry = WorkspaceFileEntryWire {
                path,
                change_kind: None,
                additions: None,
                deletions: None,
            };
            if !try_push(
                entry,
                &mut chosen,
                &mut used_entries,
                &mut used_path_bytes,
                &mut used_json_bytes,
            ) {
                truncated = true;
                break;
            }
        }
    } else if !unchanged_paths.is_empty() {
        truncated = true;
    }

    chosen.sort_by(|a, b| a.path.cmp(&b.path));
    (chosen, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_relative_path_blocks_traversal_git_and_ads() {
        assert_eq!(
            normalize_relative_path("src/main.rs", false),
            Ok("src/main.rs".to_owned())
        );
        assert_eq!(
            normalize_relative_path("./src//sub/file.rs", false),
            Ok("src/sub/file.rs".to_owned())
        );
        assert_eq!(normalize_relative_path("", true), Ok(String::new()));
        assert_eq!(
            normalize_relative_path("", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("../secret.txt", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("src/../../secret.txt", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("/etc/passwd", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path(r"\secret", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path(r"C:\secret.txt", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("a\0b.txt", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("a\nb.txt", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path(".git/config", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_relative_path("sub/.GIT/HEAD", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
        #[cfg(windows)]
        assert_eq!(
            normalize_relative_path("file.txt:stream", false),
            Err(ContractErrorCategory::InvalidRequest)
        );
    }

    #[test]
    fn git_status_and_numstat_z_parsers_handle_prefix_renames_binary_and_utf8() {
        let status_raw = b" M packages/core/src/lib.rs\0?? packages/core/src/\xE6\x96\xB0\xE5\xA2\x9E \xE6\x96\x87\xE4\xBB\xB6.rs\0 D packages/core/docs/old.md\0R  packages/core/src/new_name.rs\0packages/core/src/old_name.rs\0 M outside/other.rs\0!! packages/core/ignored.log\0";
        let status_map = parse_git_status_z(status_raw, "packages/core/", None);
        assert_eq!(status_map.len(), 4);
        assert_eq!(
            status_map.get("src/lib.rs").and_then(|e| e.change_kind),
            Some(WorkspaceFileChangeKind::Modified)
        );
        assert_eq!(
            status_map
                .get("src/新增 文件.rs")
                .and_then(|e| e.change_kind),
            Some(WorkspaceFileChangeKind::Added)
        );
        assert_eq!(
            status_map.get("docs/old.md").and_then(|e| e.change_kind),
            Some(WorkspaceFileChangeKind::Deleted)
        );
        assert_eq!(
            status_map
                .get("src/new_name.rs")
                .and_then(|e| e.change_kind),
            Some(WorkspaceFileChangeKind::Added)
        );
        assert!(!status_map.contains_key("src/old_name.rs"));

        let numstat_raw = b"3\t1\tpackages/core/src/lib.rs\0-\t-\tpackages/core/assets/logo.png\x005\t2\t\0packages/core/src/old_name.rs\0packages/core/src/new_name.rs\0";
        let stats = parse_git_diff_numstat_z(numstat_raw, "packages/core/", None);
        assert_eq!(stats.get("src/lib.rs"), Some(&(Some(3), Some(1))));
        assert_eq!(stats.get("assets/logo.png"), None);
        assert_eq!(stats.get("src/new_name.rs"), Some(&(Some(5), Some(2))));
    }

    #[test]
    fn path_prefix_matches_on_segment_boundary() {
        assert!(matches_path_prefix("src", Some("src")));
        assert!(matches_path_prefix("src/lib.rs", Some("src")));
        assert!(!matches_path_prefix("src_other/lib.rs", Some("src")));
    }

    #[test]
    fn validate_utf8_text_sniffs_nul_and_invalid_utf8() {
        assert_eq!(validate_utf8_text(b"hello world"), Some("hello world"));
        assert_eq!(validate_utf8_text(b"abc\0def"), None);
        assert_eq!(validate_utf8_text(&[0xFF, 0xFE, 0x00]), None);
        assert_eq!(validate_utf8_text(&[0xFF, 0xFE]), None);
        let mut late_nul = vec![b'a'; BINARY_SNIFF_BYTES + 16];
        late_nul[BINARY_SNIFF_BYTES - 1] = 0;
        assert_eq!(validate_utf8_text(&late_nul), None);
    }

    #[test]
    fn pack_bounded_entries_prioritizes_changed_files() {
        let changed = vec![
            WorkspaceFileEntryWire {
                path: "z_changed.rs".to_owned(),
                change_kind: Some(WorkspaceFileChangeKind::Modified),
                additions: Some(1),
                deletions: Some(0),
            },
            WorkspaceFileEntryWire {
                path: "a_changed.rs".to_owned(),
                change_kind: Some(WorkspaceFileChangeKind::Added),
                additions: None,
                deletions: None,
            },
        ];
        let unchanged = vec![
            "b_bg.rs".to_owned(),
            "c_bg.rs".to_owned(),
            "d_bg.rs".to_owned(),
        ];
        let (packed, truncated) = pack_bounded_entries(
            "sess-1",
            changed,
            unchanged,
            ListBudget {
                entries: 3,
                path_bytes: 160 * 1024,
                json_bytes: MAX_WORKSPACE_FILES_FRAME_BUDGET_BYTES,
            },
        );
        assert!(truncated);
        assert_eq!(packed.len(), 3);
        let paths: Vec<&str> = packed.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["a_changed.rs", "b_bg.rs", "z_changed.rs"]);
    }

    #[test]
    fn adapter_debug_redacts_internal_state() {
        let adapter = HostWorkspaceFsAdapter::new(
            ManagedProcessRegistry::new(),
            Arc::new(auriga_control_plane::ports::blob::NoopBlobLeasePort),
        );
        let dbg = format!("{adapter:?}");
        assert!(dbg.contains("HostWorkspaceFsAdapter"));
        assert!(!dbg.contains('/'));
    }

    #[test]
    fn validate_single_directory_name_enforces_cross_platform_safety_rules() {
        for valid in ["my-app", "project_01", ".auriga", "中文项目", "v1.2.0"] {
            assert_eq!(
                validate_single_directory_name(valid),
                Ok(()),
                "合法名称不应被拦截：{valid}"
            );
        }

        let too_long = "a".repeat(MAX_SINGLE_DIR_NAME_BYTES + 1);
        for invalid in [
            "",
            "   ",
            "\t",
            ".",
            "..",
            "a/b",
            r"a\b",
            "bad\0name",
            "bad\nname",
            "bad<name",
            "bad>name",
            "bad:ads",
            "bad\"quote",
            "bad|pipe",
            "bad?q",
            "bad*star",
            "trailing-dot.",
            "trailing-space ",
            "CON",
            "prn",
            "Aux",
            "nul.txt",
            "COM1",
            "lpt9.log",
            too_long.as_str(),
        ] {
            assert_eq!(
                validate_single_directory_name(invalid),
                Err(HostCreateDirectoryError::InvalidDirectoryName),
                "非法名称必须被拦截：{invalid:?}"
            );
        }
    }

    #[test]
    fn map_create_dir_io_error_maps_known_kinds() {
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::AlreadyExists),
            HostCreateDirectoryError::AlreadyExists
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::PermissionDenied),
            HostCreateDirectoryError::PermissionDenied
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::ReadOnlyFilesystem),
            HostCreateDirectoryError::PermissionDenied
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::NotFound),
            HostCreateDirectoryError::InvalidParentPath
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::NotADirectory),
            HostCreateDirectoryError::InvalidParentPath
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::InvalidInput),
            HostCreateDirectoryError::InvalidDirectoryName
        );
        assert_eq!(
            map_create_dir_io_error(io::ErrorKind::Other),
            HostCreateDirectoryError::Unavailable
        );
    }
}
