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

use auriga_control_plane::ports::blob::BlobLeasePort;
use auriga_control_plane::ports::workspace::{
    HostCreateDirectoryError, HostDirectoriesListRequest, HostDirectoryCreateRequest,
    WorkspaceFilesListRequest, WorkspaceFsPort, WorkspaceReadFileRequest,
};
use auriga_platform::process::ManagedProcessRegistry;
use auriga_platform::random::generate_host_boot_id;
use auriga_protocol::{
    ContractErrorCategory, HostCreateDirectoryResult, HostDirectoryEntryWire,
    HostListDirectoriesResult, WORKSPACE_READ_FILE_INLINE_MAX_BYTES, WORKSPACE_READ_FILE_MAX_BYTES,
    WorkspaceFileChangeKind, WorkspaceFileEntryWire, WorkspaceFilesListResult,
    WorkspaceReadFileResult,
};
use auriga_workspace::files::{self, BoundedFileData, validate_utf8_text};
#[cfg(feature = "test-support")]
pub use auriga_workspace::files::{
    BINARY_SNIFF_BYTES, MAX_DIR_BROWSE_SCANNED_ENTRIES, MAX_GIT_OUTPUT_BYTES,
    MAX_WALK_SCANNED_ENTRIES,
};
use std::{
    fmt,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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
/// `host_list_directories` 单次浏览最多返回的直接子目录条目数。
pub const DEFAULT_MAX_DIR_BROWSE_ENTRIES: usize = 500;
/// `host_list_directories` 响应保守 JSON 字节上限（远低于 `256 KiB` 控制帧硬上限）。
pub const MAX_HOST_DIRS_FRAME_BUDGET_BYTES: usize = 180 * 1024;

/// 内部保留的短期只读工作区源码 Blob 所有者标识（绝不可能与任意握手客户端 `client_id` 冲突）。
const WS_BLOB_INTERNAL_OWNER: &str = "__auriga_workspace_readonly__";

const _: () = assert!(WORKSPACE_READ_FILE_MAX_BYTES == files::MAX_FILE_BYTES);

fn map_file_error(err: files::FileError) -> ContractErrorCategory {
    match err {
        files::FileError::InvalidRequest => ContractErrorCategory::InvalidRequest,
        files::FileError::InternalUnavailable => ContractErrorCategory::InternalUnavailable,
    }
}

/// 基于宿主平台文件系统、受管 Git 子进程与临时 `Blob` 存储实现 [`WorkspaceFsPort`] 的适配器。
#[derive(Clone)]
pub struct HostWorkspaceFsAdapter {
    host: Arc<auriga_workspace::GitHost>,
    operation: Option<Arc<auriga_workspace::GitOperation>>,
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
            host: crate::worktree_adapter::git_host(process_registry),
            operation: None,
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
    #[cfg(feature = "test-support")]
    pub const fn with_git_timeout(mut self, timeout: Duration) -> Self {
        self.git_timeout = timeout;
        self
    }

    /// 覆写工作区大文本 `ws-*` 短期只读 Blob 生存时间。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn with_ws_blob_ttl(mut self, ttl: Duration) -> Self {
        self.ws_blob_ttl = ttl;
        self
    }

    /// 覆写单帧文件列表条目数与累计路径字节预算。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn with_list_budget(mut self, max_entries: usize, max_path_bytes: usize) -> Self {
        self.max_list_entries = max_entries;
        self.max_list_path_bytes = max_path_bytes;
        self
    }

    /// 覆写工作区普通目录遍历深度上限。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn with_max_walk_depth(mut self, max_depth: usize) -> Self {
        self.max_walk_depth = max_depth;
        self
    }

    /// 显式覆写测试或受控环境使用的 `git` 可执行文件路径。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn with_git_executable_override(mut self, path: impl Into<PathBuf>) -> Self {
        self.git_executable_override = Some(path.into());
        self
    }

    pub(crate) fn with_git_host(mut self, host: Arc<auriga_workspace::GitHost>) -> Self {
        self.host = host;
        self
    }
    fn files(&self) -> Result<files::WorkspaceFiles, ContractErrorCategory> {
        let op = self
            .operation
            .clone()
            .or_else(|| self.host.enter())
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        let env = self
            .login_env
            .as_ref()
            .and_then(|p| p.cached_snapshot())
            .map(|s| s.as_env_map().clone())
            .unwrap_or_default();
        Ok(files::WorkspaceFiles::for_operation(op)
            .with_environment(env)
            .with_git(
                self.git_executable_override.clone(),
                Vec::new(),
                self.git_timeout,
            ))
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
    fn begin_query(
        &self,
    ) -> auriga_control_plane::ports::harness::BoxFuture<
        '_,
        Result<
            Option<auriga_control_plane::ports::workspace::WorkspaceQuery>,
            ContractErrorCategory,
        >,
    > {
        Box::pin(async move {
            if let Some(provider) = &self.login_env {
                provider.get_or_capture().await;
            }
            let op = self
                .host
                .enter()
                .ok_or(ContractErrorCategory::InternalUnavailable)?;
            let mut port = self.clone();
            port.operation = Some(op.clone());
            Ok(Some(
                auriga_control_plane::ports::workspace::WorkspaceQuery {
                    port: Arc::new(port),
                    cancel_on_drop: Box::new(crate::worktree_adapter::CancelQuery(Arc::downgrade(
                        &op,
                    ))),
                },
            ))
        })
    }

    fn list_files(
        &self,
        req: &WorkspaceFilesListRequest,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
        let files::FileListing {
            changes_available,
            changed,
            unchanged: unchanged_paths,
            truncated: walk_truncated,
        } = self
            .files()?
            .list_files(
                &req.canonical_workspace_path,
                req.path_prefix.as_deref(),
                req.changed_only,
                self.max_walk_depth,
            )
            .map_err(map_file_error)?;
        let changed_entries: Vec<_> = changed
            .into_iter()
            .map(|item| WorkspaceFileEntryWire {
                path: item.path,
                change_kind: item.change_kind.map(|k| match k {
                    files::ChangeKind::Added => WorkspaceFileChangeKind::Added,
                    files::ChangeKind::Deleted => WorkspaceFileChangeKind::Deleted,
                    files::ChangeKind::Modified => WorkspaceFileChangeKind::Modified,
                }),
                additions: item.additions,
                deletions: item.deletions,
            })
            .collect();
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
            changes_available: Some(changes_available),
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
        let files::FileContents {
            path: rel_path,
            current: current_data,
            base: base_data,
        } = self
            .files()?
            .read_file(&req.canonical_workspace_path, &req.path, req.include_base)
            .map_err(map_file_error)?;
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
        let files::DirectoryListing {
            current_path,
            parent_path,
            home_path,
            roots,
            entries,
            truncated: scan_truncated,
        } = files::list_directories(req.path.as_deref()).map_err(map_file_error)?;
        let raw_entries = entries
            .into_iter()
            .map(|e| HostDirectoryEntryWire {
                name: e.name,
                path: e.path,
                is_git_repo: e.is_git_repo,
            })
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
    fn create_directory(
        &self,
        req: &HostDirectoryCreateRequest,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
        use files::CreateDirectoryError as E;
        files::create_directory(&req.parent_path, &req.name)
            .map(|v| HostCreateDirectoryResult {
                path: v.path,
                name: v.name,
                parent_path: v.parent_path,
            })
            .map_err(|e| match e {
                E::InvalidParentPath => HostCreateDirectoryError::InvalidParentPath,
                E::InvalidDirectoryName => HostCreateDirectoryError::InvalidDirectoryName,
                E::AlreadyExists => HostCreateDirectoryError::AlreadyExists,
                E::PermissionDenied => HostCreateDirectoryError::PermissionDenied,
                E::Unavailable => HostCreateDirectoryError::Unavailable,
            })
    }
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

#[derive(Clone, Copy)]
struct ListBudget {
    entries: usize,
    path_bytes: usize,
    json_bytes: usize,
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

fn pack_bounded_entries(
    session_id: &str,
    changed_entries: Vec<WorkspaceFileEntryWire>,
    unchanged_paths: Vec<String>,
    budget: ListBudget,
) -> (Vec<WorkspaceFileEntryWire>, bool) {
    let base_overhead = serde_json::to_vec(&WorkspaceFilesListResult {
        changes_available: Some(false),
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
}
