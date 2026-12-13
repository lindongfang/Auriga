//! 协议中立的只读附件归属守卫、通用字节预算、文件路径安全校验、受控只读暂存治理与 `file://` URI 编码。
//!
//! 严格保持协议中立：不包含任何特定厂商驱动的帧预算、输入结构或旧版专属残留路径。

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_harness_protocol::MAX_ACP_LINE_BYTES;
use auriga_platform::open_readonly_share_delete;
use auriga_protocol::ContractErrorCategory;
use auriga_transcript_store::{TranscriptStore, blob_file_path, validate_blob_id};
use serde_json::value::RawValue;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// 宿主机 `<data_dir>/runtime/` 下受 `host.lock` 独占保护的协议中立暂存附件目录名。
pub const STAGED_ATTACHMENTS_RUNTIME_SUBDIR: &str = "staged-attachments";

/// 回合终结后延迟清理暂存只读附件副本的默认等待时长（30 秒）。
pub const DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY: Duration = Duration::from_secs(30);

const CLEANUP_RETRY_INTERVAL: Duration = Duration::from_millis(100);
const CLEANUP_ATTEMPTS: usize = 3;

static NEXT_STAGED_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn sanitize_runtime_harness_segment(harness_id: &str) -> String {
    let cleaned: String = harness_id
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || !cleaned.chars().any(|ch| ch.is_ascii_alphanumeric()) {
        "default".to_owned()
    } else {
        cleaned
    }
}

fn is_safe_filename_token(value: &str, allow_dash_underscore: bool) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || (allow_dash_underscore && matches!(b, b'-' | b'_'))
        })
}

fn is_symlink_path(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn ensure_real_dir(path: &Path) -> Result<(), ContractErrorCategory> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => match std::fs::create_dir(path) {
            Ok(()) => Ok(()),
            Err(create_err) if create_err.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = std::fs::symlink_metadata(path)
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
                Ok(())
            }
            Err(_) => Err(ContractErrorCategory::InternalUnavailable),
        },
        Err(_) => Err(ContractErrorCategory::InternalUnavailable),
    }
}

/// 解析指定 `data_dir` 独占的暂存附件运行态总根目录（`<data_dir>/runtime/staged-attachments`）。
#[must_use]
pub fn staged_attachments_root_for_data_dir(data_dir: &Path) -> PathBuf {
    data_dir
        .join("runtime")
        .join(STAGED_ATTACHMENTS_RUNTIME_SUBDIR)
}

/// 解析指定 `data_dir` 与 `harness_id` 独占的暂存附件根目录（`<data_dir>/runtime/staged-attachments/<harness_id>`）。
#[must_use]
pub fn staged_attachments_dir_for_harness(data_dir: &Path, harness_id: &str) -> PathBuf {
    staged_attachments_root_for_data_dir(data_dir)
        .join(sanitize_runtime_harness_segment(harness_id))
}

/// 依据 `blobs_dir` 与 `harness_id` 解析 `<data_dir>/runtime/staged-attachments/<harness_id>` 根目录（含相对路径兜底）。
#[must_use]
pub fn resolve_staged_attachments_root_from_blobs(
    blobs_dir: Option<&Path>,
    harness_id: &str,
) -> Option<PathBuf> {
    resolve_data_dir_from_blobs(blobs_dir)
        .map(|data_dir| staged_attachments_dir_for_harness(&data_dir, harness_id))
}

fn resolve_data_dir_from_blobs(blobs_dir: Option<&Path>) -> Option<PathBuf> {
    let blobs = blobs_dir?;
    let abs_blobs = if blobs.is_absolute() {
        blobs.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(blobs)
    };
    let data_dir = abs_blobs.parent().filter(|p| !p.as_os_str().is_empty())?;
    Some(data_dir.to_path_buf())
}

/// 在宿主机持有 `host.lock` 启动时安全清空当前实例 `<data_dir>/runtime/staged-attachments/` 下的全部崩溃孤儿残渣。
///
/// 绝不跟随符号链接，绝不触碰 `blobs/` 正本或其他 `--data-dir` 并发实例目录。
pub fn sweep_orphan_staged_attachments(data_dir: &Path) {
    if is_symlink_path(&data_dir.join("runtime")) {
        return;
    }
    sweep_orphan_directory_contents(&staged_attachments_root_for_data_dir(data_dir));
}

/// 在宿主机持有 `host.lock` 启动时按 `harness_id` 安全清空指定子目录下的崩溃孤儿残渣。
pub fn sweep_orphan_staged_attachments_for_harness(data_dir: &Path, harness_id: &str) {
    if is_symlink_path(&data_dir.join("runtime"))
        || is_symlink_path(&staged_attachments_root_for_data_dir(data_dir))
    {
        return;
    }
    sweep_orphan_directory_contents(&staged_attachments_dir_for_harness(data_dir, harness_id));
}

/// 安全清空指定孤儿目录内容（不跟随符号链接、自动解除子项只读权限，并保留 `root` 目录自身）。
pub(crate) fn sweep_orphan_directory_contents(root: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            clear_readonly_file(&path);
            clear_readonly_recursive(&path);
            let _ = std::fs::remove_dir_all(&path);
        } else {
            clear_readonly_file(&path);
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn clear_readonly_file(path: &Path) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return;
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
}

fn clear_readonly_recursive(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            clear_readonly_file(&path);
            clear_readonly_recursive(&path);
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&path, perms);
        }
    }
}

/// 协议中立的会话级文件型附件暂存管理器（统一管理只读流式暂存、按回合延迟解只读清理与会话卸载兜底回收）。
#[derive(Debug)]
pub struct StagedAttachmentManager {
    data_dir: Option<PathBuf>,
    harness_segment: String,
    closed: AtomicBool,
    dir: Mutex<Option<PathBuf>>,
    next_file_seq: AtomicU64,
}

impl StagedAttachmentManager {
    /// 基于指定 `data_dir` 与 `harness_id` 构造暂存管理器（测试或显式数据目录场景使用）。
    #[must_use]
    pub fn for_data_dir(data_dir: &Path, harness_id: &str) -> Self {
        Self {
            data_dir: Some(data_dir.to_path_buf()),
            harness_segment: sanitize_runtime_harness_segment(harness_id),
            closed: AtomicBool::new(false),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    /// 基于 `blobs_dir` 与 `harness_id` 构造暂存管理器（缺失 `blobs_dir` 时自动回退到受控系统临时子目录）。
    #[must_use]
    pub fn for_blobs_dir(blobs_dir: Option<&Path>, harness_id: &str) -> Self {
        Self {
            data_dir: resolve_data_dir_from_blobs(blobs_dir),
            harness_segment: sanitize_runtime_harness_segment(harness_id),
            closed: AtomicBool::new(false),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    fn ensure_dir(&self, current: &mut Option<PathBuf>) -> Result<PathBuf, ContractErrorCategory> {
        if let Some(existing) = current.as_ref() {
            return Ok(existing.clone());
        }
        let pid = std::process::id();
        let seq = NEXT_STAGED_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = if let Some(data_dir) = &self.data_dir {
            if !data_dir.exists() {
                std::fs::create_dir_all(data_dir)
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            }
            let runtime_dir = data_dir.join("runtime");
            ensure_real_dir(&runtime_dir)?;
            let root_dir = runtime_dir.join(STAGED_ATTACHMENTS_RUNTIME_SUBDIR);
            ensure_real_dir(&root_dir)?;
            let harness_root = root_dir.join(&self.harness_segment);
            ensure_real_dir(&harness_root)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(&harness_root, std::fs::Permissions::from_mode(0o700));
            }
            let session_dir = harness_root.join(format!("s-{pid}-{seq}-{nanos}"));
            ensure_real_dir(&session_dir)?;
            session_dir
        } else {
            let fallback_dir = std::env::temp_dir().join(format!(
                "auriga-staged-attachments-{}-{pid}-{seq}-{nanos}",
                self.harness_segment
            ));
            ensure_real_dir(&fallback_dir)?;
            fallback_dir
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        *current = Some(dir.clone());
        Ok(dir)
    }

    /// 流式复制附件到受控临时目录，写完立即关闭写句柄并置只读，防止重复附加覆盖冲突与 OOM。
    ///
    /// # Errors
    ///
    /// 当 `blob_id` / `ext` 含非安全字符时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 当目录校验或文件写入失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn stage_readonly_file(
        &self,
        src_file: &mut std::fs::File,
        blob_id: &str,
        ext: &str,
    ) -> Result<PathBuf, ContractErrorCategory> {
        if !is_safe_filename_token(blob_id, true) || !is_safe_filename_token(ext, false) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        // Keep the staged file creation and write on the opening side of the close boundary.
        let mut current = self
            .dir
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        let dir = self.ensure_dir(&mut current)?;
        let file_seq = self.next_file_seq.fetch_add(1, Ordering::Relaxed);
        let dst_path = dir.join(format!("{file_seq}-{blob_id}.{ext}"));

        src_file
            .seek(SeekFrom::Start(0))
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        {
            let mut dst = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dst_path)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            if std::io::copy(src_file, &mut dst).is_err()
                || std::io::Write::flush(&mut dst).is_err()
            {
                drop(dst);
                clear_readonly_file(&dst_path);
                let _ = std::fs::remove_file(&dst_path);
                return Err(ContractErrorCategory::InternalUnavailable);
            }
        }
        let Ok(meta) = std::fs::metadata(&dst_path) else {
            clear_readonly_file(&dst_path);
            let _ = std::fs::remove_file(&dst_path);
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        let mut perms = meta.permissions();
        perms.set_readonly(true);
        if std::fs::set_permissions(&dst_path, perms).is_err() {
            clear_readonly_file(&dst_path);
            let _ = std::fs::remove_file(&dst_path);
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        Ok(dst_path)
    }

    /// 解只读并安全删除属于当前会话子目录的指定暂存文件（绝不触碰 `blobs` 正本）。
    ///
    /// 短暂占用有界重试，残留由会话关闭时回收。
    pub fn remove_staged_files(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        // Inline rollback from the staging worker uses this same lease as scheduled deletion.
        // Keep it until the file operations finish so directory teardown waits for both paths.
        let Ok(guard) = self.dir.lock() else {
            return;
        };
        let Some(session_dir) = guard.as_ref() else {
            return;
        };
        let mut remaining: Vec<_> = paths
            .iter()
            .filter(|path| path.parent() == Some(session_dir.as_path()))
            .collect();
        retry_cleanup(|| {
            if !std::fs::symlink_metadata(session_dir).is_ok_and(|meta| meta.is_dir()) {
                return true;
            }
            remaining.retain(|path| !remove_staged_file(path));
            remaining.is_empty()
        });
    }

    /// 清除所有只读暂存文件并删除会话独占临时子目录（绝不删除公共 `staged-attachments` 父目录）。
    pub fn cleanup(&self) {
        self.closed.store(true, Ordering::Release);
        let dir = {
            let Ok(mut guard) = self.dir.lock() else {
                return;
            };
            guard.take()
        };
        if let Some(path) = dir {
            retry_cleanup(|| match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => {
                    clear_readonly_file(&path);
                    clear_readonly_recursive(&path);
                    removed_or_missing(std::fs::remove_dir_all(&path))
                }
                Ok(_) => true,
                Err(err) => err.kind() == std::io::ErrorKind::NotFound,
            });
        }
    }
}

impl Drop for StagedAttachmentManager {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn remove_staged_file(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            clear_readonly_file(path);
            removed_or_missing(std::fs::remove_file(path))
        }
        Ok(_) => true,
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

fn removed_or_missing(result: std::io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

fn retry_cleanup(mut attempt: impl FnMut() -> bool) {
    for _ in 1..CLEANUP_ATTEMPTS {
        if attempt() {
            return;
        }
        std::thread::sleep(CLEANUP_RETRY_INTERVAL);
    }
    if !attempt() {
        tracing::debug!(
            attempts = CLEANUP_ATTEMPTS,
            "staged_attachment_cleanup_deferred"
        );
    }
}

/// 会话级暂存清理任务所有者。定时任务和文件操作都在会话目录清理前排空。
pub(crate) struct StagedAttachmentCleanup {
    manager: Arc<StagedAttachmentManager>,
    delay: Duration,
    closing: CancellationToken,
    tasks: Mutex<JoinSet<()>>,
}

impl StagedAttachmentCleanup {
    pub(crate) fn new(manager: StagedAttachmentManager, delay: Duration) -> Self {
        Self {
            manager: Arc::new(manager),
            delay,
            closing: CancellationToken::new(),
            tasks: Mutex::new(JoinSet::new()),
        }
    }

    pub(crate) fn manager(&self) -> &StagedAttachmentManager {
        &self.manager
    }

    pub(crate) fn schedule_turn(&self, paths: Vec<PathBuf>) {
        self.schedule(paths, Instant::now() + self.delay, None);
    }

    pub(crate) async fn discard(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (completed, finished) = oneshot::channel();
        self.schedule(paths, Instant::now(), Some(completed));
        let _ = finished.await;
    }

    fn schedule(
        &self,
        paths: Vec<PathBuf>,
        deadline: Instant,
        completed: Option<oneshot::Sender<()>>,
    ) {
        if paths.is_empty() {
            return;
        }
        let mut tasks = self
            .tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.closing.is_cancelled() {
            return;
        }
        while tasks.try_join_next().is_some() {}
        let closing = self.closing.clone();
        let manager = Arc::clone(&self.manager);
        tasks.spawn(async move {
            tokio::select! {
                biased;
                () = closing.cancelled() => return,
                () = tokio::time::sleep_until(deadline) => {}
            }
            let _ = tokio::task::spawn_blocking(move || manager.remove_staged_files(&paths)).await;
            if let Some(completed) = completed {
                let _ = completed.send(());
            }
        });
    }

    pub(crate) async fn shutdown(&self) {
        let mut tasks = {
            let mut tasks = self
                .tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.closing.cancel();
            self.manager.closed.store(true, Ordering::Release);
            std::mem::take(&mut *tasks)
        };
        while tasks.join_next().await.is_some() {}
        let manager = Arc::clone(&self.manager);
        let _ = tokio::task::spawn_blocking(move || manager.cleanup()).await;
    }
}

/// 单个及单请求累计附件内联默认原始字节上限（`2 MiB`）。
pub const DEFAULT_MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 出站通用提示词帧默认最大安全字节数（在 `4 MiB` 行上限基础上预留 JSON-RPC 信封安全余量）。
pub const DEFAULT_MAX_OUTGOING_PROMPT_FRAME_BYTES: usize = MAX_ACP_LINE_BYTES - 256 * 1024;

/// 协议可配置的提示词内联附件与出站帧字节预算。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlobPromptBudget {
    /// 单个附件允许内联的最大原始字节数。
    pub max_single_inline_bytes: u64,
    /// 单次提示词请求允许累计内联的最大原始字节总和。
    pub max_total_inline_bytes: u64,
    /// 整条出站提示词 JSON-RPC 帧最大允许字节数。
    pub max_outgoing_frame_bytes: usize,
}

impl BlobPromptBudget {
    /// 标准 ACP 轨道默认预算（`2 MiB` 单/总内联上限 + `3.75 MiB` 出站帧预算）。
    pub const ACP_DEFAULT: Self = Self {
        max_single_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_total_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_outgoing_frame_bytes: DEFAULT_MAX_OUTGOING_PROMPT_FRAME_BYTES,
    };

    /// 以指定行字节上限构造共享默认预算（保留 `256 KiB` JSON-RPC 信封安全余量）。
    #[must_use]
    pub const fn for_max_line_bytes(max_line_bytes: usize) -> Self {
        Self {
            max_single_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
            max_total_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
            max_outgoing_frame_bytes: max_line_bytes.saturating_sub(256 * 1024),
        }
    }

    /// 以显式累计内联上限覆盖默认预算（主要供多附件降级边界测试使用）。
    #[must_use]
    pub const fn with_total_inline_bytes(mut self, total_bytes: u64) -> Self {
        self.max_total_inline_bytes = total_bytes;
        self
    }
}

impl Default for BlobPromptBudget {
    fn default() -> Self {
        Self::ACP_DEFAULT
    }
}

/// 附件归属与存储类别只读校验窄端口（隔离 `HostHarnessAdapter` 与数据库事务细节）。
pub trait AttachmentAccessGuard: Send + Sync {
    /// 核验目标 `blob_id` 是否已合法关联到当前 `root_session_id` 且满足未压缩非临时 `attachment`。
    ///
    /// # Errors
    ///
    /// 底层只读存储访问失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn verify_claimed_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, ContractErrorCategory>;
}

/// 基于 [`TranscriptStore::is_claimed_session_attachment`] 的生产只读附件校验器。
pub struct TranscriptAttachmentGuard {
    store: Arc<TranscriptStore>,
}

impl TranscriptAttachmentGuard {
    /// 构造绑定 `TranscriptStore` 的只读附件校验器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        Self { store }
    }
}

impl AttachmentAccessGuard for TranscriptAttachmentGuard {
    fn verify_claimed_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, ContractErrorCategory> {
        self.store
            .is_claimed_session_attachment(root_session_id, blob_id)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)
    }
}

pub(crate) fn to_raw_value_block(
    value: &serde_json::Value,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    RawValue::from_string(value.to_string()).map_err(|_| ContractErrorCategory::InvalidRequest)
}

pub(crate) fn build_text_prompt_block(text: &str) -> Result<Box<RawValue>, ContractErrorCategory> {
    to_raw_value_block(&serde_json::json!({ "type": "text", "text": text }))
}

/// 校验并按只读共享删除模式打开已声明归属的附件，返回 `(物理路径, 只读句柄, 字节数, 安全 MIME)`。
pub(crate) fn validate_and_open_claimed_attachment(
    root_session_id: &str,
    blob_id: &str,
    blobs_dir: &Path,
    access_guard: &dyn AttachmentAccessGuard,
) -> Result<(PathBuf, std::fs::File, u64, &'static str), ContractErrorCategory> {
    if blob_id.starts_with("tz-")
        || blob_id.starts_with("cm-")
        || blob_id.starts_with("df-")
        || validate_blob_id(blob_id).is_err()
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !access_guard.verify_claimed_attachment(root_session_id, blob_id)? {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let path =
        blob_file_path(blobs_dir, blob_id).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let mut file = open_readonly_share_delete(&path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ContractErrorCategory::InvalidRequest
        } else {
            ContractErrorCategory::InternalUnavailable
        }
    })?;
    let len = file
        .metadata()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .len();
    let mime = if len == 0 {
        "application/octet-stream"
    } else {
        crate::blob_read::sniff_safe_content_type(&mut file)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    };
    Ok((path, file, len, mime))
}

/// 在给定原始字节上限内读取文件内容（超限返回 `Ok(None)` 以防内存放大）。
pub(crate) fn read_bounded_inline_bytes(
    file: &mut std::fs::File,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, ContractErrorCategory> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut *file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    if buf.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

pub(crate) fn path_to_file_uri(path: &Path) -> Result<String, ContractErrorCategory> {
    let resolved = match std::fs::canonicalize(path) {
        Ok(canon) => canon,
        Err(_) if path.is_relative() => std::env::current_dir()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .join(path),
        Err(_) => path.to_path_buf(),
    };
    components_to_file_uri(resolved.components())
}

pub(crate) fn components_to_file_uri<'a>(
    components: impl Iterator<Item = Component<'a>>,
) -> Result<String, ContractErrorCategory> {
    let mut uri = String::from("file://");
    let mut has_root_or_drive = false;
    let mut has_segments = false;

    for comp in components {
        match comp {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                    let letter = (drive as char).to_ascii_uppercase();
                    uri.push('/');
                    uri.push(letter);
                    uri.push(':');
                    has_root_or_drive = true;
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    let server_str = server
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    let share_str = share
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    pct_encode_segment_into(&mut uri, server_str);
                    uri.push('/');
                    pct_encode_segment_into(&mut uri, share_str);
                    has_root_or_drive = true;
                }
                _ => return Err(ContractErrorCategory::InvalidRequest),
            },
            Component::RootDir => {
                if uri == "file://" || !uri.ends_with('/') {
                    uri.push('/');
                }
                has_root_or_drive = true;
            }
            Component::CurDir => {}
            Component::ParentDir => return Err(ContractErrorCategory::InvalidRequest),
            Component::Normal(seg) => {
                let seg_str = seg.to_str().ok_or(ContractErrorCategory::InvalidRequest)?;
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                pct_encode_segment_into(&mut uri, seg_str);
                has_segments = true;
            }
        }
    }

    if !has_root_or_drive {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !has_segments && !uri.ends_with('/') {
        uri.push('/');
    }
    Ok(uri)
}

fn pct_encode_segment_into(out: &mut String, segment: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in segment.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
}

#[cfg(test)]
mod tests {
    use auriga_transcript_store::TranscriptStoreConfig;

    use super::*;

    struct StagedTestRoot(PathBuf);

    impl StagedTestRoot {
        fn new() -> Self {
            let pid = std::process::id();
            let seq = NEXT_STAGED_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("auriga-stage-test-{pid}-{seq}-{nanos}"));
            std::fs::create_dir(&path).expect("create staging test root");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for StagedTestRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn wait_until_removed(path: &Path) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while path.exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("staged attachment was removed");
    }

    #[test]
    fn acp_025_cross_platform_file_uri_encoding_and_relative_fallback() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("auriga uri 中文-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp uri dir");
        let file = dir.join("sample file.png");
        std::fs::write(&file, b"png").expect("write temp file");
        let uri = path_to_file_uri(&file).expect("canonical file uri");
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.contains("auriga%20uri%20%E4%B8%AD%E6%96%87-"), "{uri}");
        assert!(uri.ends_with("/sample%20file.png"), "{uri}");
        let _ = std::fs::remove_dir_all(&dir);

        let rel_uri = path_to_file_uri(Path::new("nonexistent dir/中文:name.bin"))
            .expect("relative fallback uri");
        assert!(rel_uri.starts_with("file:///"), "{rel_uri}");
        assert!(rel_uri.ends_with("/nonexistent%20dir/%E4%B8%AD%E6%96%87%3Aname.bin"));

        let unix_uri =
            components_to_file_uri(Path::new("/tmp/my:dir/hello world/测试.txt").components())
                .expect("unix uri");
        assert_eq!(
            unix_uri,
            "file:///tmp/my%3Adir/hello%20world/%E6%B5%8B%E8%AF%95.txt"
        );

        #[cfg(windows)]
        {
            let disk_uri =
                components_to_file_uri(Path::new(r"\\?\c:\dir name\中文\blob:1.dat").components())
                    .expect("windows verbatim disk uri");
            assert_eq!(
                disk_uri,
                "file:///C:/dir%20name/%E4%B8%AD%E6%96%87/blob%3A1.dat"
            );

            let unc_uri = components_to_file_uri(
                Path::new(r"\\?\UNC\file server\shared folder\中文.txt").components(),
            )
            .expect("windows unc uri");
            assert_eq!(
                unc_uri,
                "file://file%20server/shared%20folder/%E4%B8%AD%E6%96%87.txt"
            );
        }
    }

    #[test]
    fn validate_and_open_claimed_attachment_rejects_reserved_prefixes_and_unclaimed_blobs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-kernel-att-{nanos}"));
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("blobs dir");
        let store = Arc::new(
            TranscriptStore::open(
                root.join("transcript.db"),
                &blobs_dir,
                TranscriptStoreConfig::default(),
            )
            .expect("store"),
        );
        let guard = TranscriptAttachmentGuard::new(Arc::clone(&store));
        store
            .stage_ephemeral_blob(
                "00aa000000000099",
                "cli-a",
                "text/plain",
                b"hello",
                i64::MAX / 2,
            )
            .expect("stage");
        store
            .claim_for_session(&["00aa000000000099".to_owned()], "sess-1", "cli-a", 1000)
            .expect("claim");

        assert_eq!(
            validate_and_open_claimed_attachment(
                "sess-1",
                "tz-1234567890abcdef",
                &blobs_dir,
                &guard,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            validate_and_open_claimed_attachment(
                "sess-other",
                "00aa000000000099",
                &blobs_dir,
                &guard,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );

        let (_path, mut file, len, mime) =
            validate_and_open_claimed_attachment("sess-1", "00aa000000000099", &blobs_dir, &guard)
                .expect("claimed ok");
        assert_eq!(len, 5);
        assert_eq!(mime, "text/plain; charset=utf-8");
        assert_eq!(
            read_bounded_inline_bytes(&mut file, 4).expect("bounded"),
            None
        );
        assert_eq!(
            read_bounded_inline_bytes(&mut file, 5).expect("bounded"),
            Some(b"hello".to_vec())
        );

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn staged_attachment_manager_stages_readonly_and_cleans_delayed() {
        assert_eq!(
            DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
            Duration::from_secs(30)
        );
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root_a = std::env::temp_dir().join(format!("auriga-staged-mgr-a-{nanos}"));
        let blobs_a = root_a.join("blobs");
        std::fs::create_dir_all(&blobs_a).expect("blobs_a");
        let authentic_blob = blobs_a.join("00aa000000000001");
        std::fs::write(&authentic_blob, b"authentic-payload").expect("write blob");
        let mut src_file = std::fs::File::open(&authentic_blob).expect("open src");

        // 异常 harness_id 归一化绝不穿越目录，非法 token 严格拒绝。
        let mgr_evil = Arc::new(StagedAttachmentManager::for_blobs_dir(
            Some(&blobs_a),
            "../evil/path\\name",
        ));
        assert_eq!(
            mgr_evil
                .stage_readonly_file(&mut src_file, "../escape", "png")
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            mgr_evil
                .stage_readonly_file(&mut src_file, "00aa000000000001", "png/exe")
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        let staged_evil = mgr_evil
            .stage_readonly_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage sanitized");
        assert!(staged_evil.starts_with(staged_attachments_root_for_data_dir(&root_a)));
        mgr_evil.cleanup();
        assert!(!staged_evil.exists());

        // 正常暂存、重复序号递增、延迟清理与取消保护。
        let cleanup = StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(&root_a, "mock-driver"),
            Duration::from_millis(60),
        );
        let mgr_a = cleanup.manager();
        let p1 = mgr_a
            .stage_readonly_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage p1");
        let p2 = mgr_a
            .stage_readonly_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage p2");
        assert_ne!(p1, p2);
        assert!(p1.starts_with(staged_attachments_dir_for_harness(&root_a, "mock-driver")));
        assert!(
            std::fs::metadata(&p1)
                .expect("meta p1")
                .permissions()
                .readonly()
        );

        cleanup.schedule_turn(Vec::new());
        assert!(cleanup.tasks.lock().expect("tasks").is_empty());
        cleanup.schedule_turn(vec![p1.clone(), p1.clone(), authentic_blob.clone()]);
        assert_eq!(
            std::fs::read(&p1).expect("read before cleanup"),
            b"authentic-payload"
        );
        wait_until_removed(&p1).await;
        assert!(p2.is_file(), "未列入本批次的副本保持存在");
        cleanup.schedule_turn(vec![p2.clone()]);
        assert!(p2.is_file());
        wait_until_removed(&p2).await;
        assert_eq!(
            std::fs::read(&authentic_blob).expect("read permanent blob"),
            b"authentic-payload"
        );

        let session_dir = p2.parent().expect("session dir").to_path_buf();
        cleanup.shutdown().await;
        assert!(!session_dir.exists());
        assert!(staged_attachments_dir_for_harness(&root_a, "mock-driver").is_dir());

        let _ = std::fs::remove_dir_all(&root_a);
    }

    #[tokio::test]
    async fn staged_attachment_shutdown_drains_workers_and_rejects_late_staging() {
        let temp = StagedTestRoot::new();
        let source = temp.path().join("source.png");
        std::fs::write(&source, b"source").expect("source");
        let mut input = std::fs::File::open(&source).expect("read source");
        let cleanup = Arc::new(StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(temp.path(), "mock-driver"),
            DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        ));
        let staged = cleanup
            .manager()
            .stage_readonly_file(&mut input, "blob", "png")
            .expect("stage");
        cleanup.schedule_turn(vec![staged.clone()]);

        let (started, in_flight) = oneshot::channel();
        let (release, held) = std::sync::mpsc::channel();
        cleanup.tasks.lock().expect("tasks").spawn(async move {
            tokio::task::spawn_blocking(move || {
                started.send(()).expect("signal started");
                held.recv().expect("wait for permission to finish");
            })
            .await
            .expect("join in-flight worker");
        });
        in_flight.await.expect("worker in flight");

        let closing = Arc::clone(&cleanup);
        let closed = tokio::spawn(async move { closing.shutdown().await });
        cleanup.closing.cancelled().await;
        assert!(
            !closed.is_finished(),
            "shutdown must wait for the in-flight worker"
        );
        assert!(
            staged.is_file(),
            "directory cleanup must wait for the workers"
        );
        cleanup.schedule_turn(vec![staged.clone()]);
        assert!(
            cleanup.tasks.lock().expect("tasks").is_empty(),
            "closed tasks reject additions"
        );
        assert_eq!(
            cleanup
                .manager()
                .stage_readonly_file(&mut input, "late", "png"),
            Err(ContractErrorCategory::InternalUnavailable),
        );
        release.send(()).expect("release worker");
        tokio::time::timeout(Duration::from_secs(2), closed)
            .await
            .expect("the grace timer must not block shutdown")
            .expect("join shutdown");
        assert!(!staged.parent().expect("session directory").exists());
        assert_eq!(std::fs::read(source).expect("source survives"), b"source");
    }

    #[test]
    fn staged_attachment_retry_stops_on_success_or_at_the_limit() {
        for success_at in [2, usize::MAX] {
            let mut attempts = 0;
            retry_cleanup(|| {
                attempts += 1;
                attempts == success_at
            });
            assert_eq!(attempts, success_at.min(CLEANUP_ATTEMPTS));
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn staged_attachment_shutdown_waits_for_inflight_rollback() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = StagedTestRoot::new();
        let source = temp.path().join("source.png");
        std::fs::write(&source, b"source").expect("source");
        let mut input = std::fs::File::open(&source).expect("read source");
        let cleanup = Arc::new(StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(temp.path(), "mock-driver"),
            DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        ));
        let staged = cleanup
            .manager()
            .stage_readonly_file(&mut input, "blob", "png")
            .expect("stage");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0b011)
            .open(&staged)
            .expect("deny FILE_SHARE_DELETE");

        let rollback = Arc::clone(&cleanup);
        let path = staged.clone();
        let rollback =
            tokio::task::spawn_blocking(move || rollback.manager().remove_staged_files(&[path]));
        tokio::time::timeout(Duration::from_secs(2), async {
            while std::fs::metadata(&staged)
                .expect("held file")
                .permissions()
                .readonly()
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("rollback reached its first delete attempt");
        assert!(
            cleanup.manager().dir.try_lock().is_err(),
            "the deletion retry must retain the directory lease"
        );

        let closing = Arc::clone(&cleanup);
        let shutdown = tokio::spawn(async move { closing.shutdown().await });
        cleanup.closing.cancelled().await;
        assert!(!shutdown.is_finished());
        drop(held);
        tokio::time::timeout(Duration::from_secs(2), shutdown)
            .await
            .expect("shutdown completes after the in-flight rollback")
            .expect("join shutdown");
        rollback.await.expect("join rollback");
        assert!(!staged.parent().expect("session directory").exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn staged_attachment_windows_sharing_violation_is_bounded() {
        use std::os::windows::fs::OpenOptionsExt;

        for release_during_cleanup in [true, false] {
            let temp = StagedTestRoot::new();
            let source = temp.path().join("source.png");
            std::fs::write(&source, b"source").expect("source");
            let mut input = std::fs::File::open(source).expect("read source");
            let cleanup = StagedAttachmentCleanup::new(
                StagedAttachmentManager::for_data_dir(temp.path(), "mock-driver"),
                DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
            );
            let staged = cleanup
                .manager()
                .stage_readonly_file(&mut input, "blob", "png")
                .expect("stage");
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0b011)
                .open(&staged)
                .expect("deny FILE_SHARE_DELETE");
            assert!(std::fs::remove_file(&staged).is_err());
            let remove = async {
                tokio::time::timeout(Duration::from_secs(2), cleanup.shutdown())
                    .await
                    .expect("sharing violations must not hold up shutdown");
            };
            if release_during_cleanup {
                tokio::join!(remove, async {
                    tokio::time::sleep(CLEANUP_RETRY_INTERVAL).await;
                    drop(lock);
                });
                assert!(!staged.exists());
            } else {
                remove.await;
                assert!(
                    staged.exists(),
                    "the file remains in the controlled directory while held"
                );
                drop(lock);
                sweep_orphan_staged_attachments(temp.path());
                assert!(!staged.exists(), "startup sweep recovers the released file");
            }
        }
    }

    #[test]
    fn sweep_orphan_staged_attachments_isolates_instances_and_ignores_symlinks() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root_a = std::env::temp_dir().join(format!("auriga-staged-sweep-a-{nanos}"));
        let root_b = std::env::temp_dir().join(format!("auriga-staged-sweep-b-{nanos}"));
        let blobs_a = root_a.join("blobs");
        std::fs::create_dir_all(&blobs_a).expect("blobs_a");
        let authentic_blob = blobs_a.join("00aa000000000001");
        std::fs::write(&authentic_blob, b"authentic-payload").expect("write blob");

        let orphan_dir =
            staged_attachments_dir_for_harness(&root_a, "mock-driver").join("s-dead-1");
        std::fs::create_dir_all(&orphan_dir).expect("mkdir orphan");
        let orphan_file = orphan_dir.join("1-dead.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut ro_perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        ro_perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, ro_perms).expect("set ro file");

        let outside_dir = root_b.join("outside-target");
        std::fs::create_dir_all(&outside_dir).expect("outside_dir");
        let outside_file = outside_dir.join("keep.txt");
        std::fs::write(&outside_file, b"keep-intact").expect("write outside");
        let decoy = staged_attachments_dir_for_harness(&root_a, "mock-driver").join("decoy-link");
        #[cfg(unix)]
        let symlink_created = std::os::unix::fs::symlink(&outside_dir, &decoy).is_ok();
        #[cfg(windows)]
        let symlink_created = std::os::windows::fs::symlink_dir(&outside_dir, &decoy).is_ok();

        let live_b = staged_attachments_dir_for_harness(&root_b, "mock-driver")
            .join("s-live-1")
            .join("1-live.png");
        std::fs::create_dir_all(live_b.parent().expect("parent")).expect("mkdir live_b");
        std::fs::write(&live_b, b"live-b").expect("write live_b");

        sweep_orphan_staged_attachments(&root_a);
        assert!(!orphan_file.exists());
        assert!(!orphan_dir.exists());
        if symlink_created {
            assert_eq!(
                std::fs::read_to_string(&outside_file).expect("outside"),
                "keep-intact"
            );
        } else {
            eprintln!("staged attachment symlink assertion skipped: cannot create test link");
        }
        assert!(authentic_blob.is_file());
        assert!(live_b.is_file());

        let _ = std::fs::remove_dir_all(&root_a);
        let _ = std::fs::remove_dir_all(&root_b);
    }
}
