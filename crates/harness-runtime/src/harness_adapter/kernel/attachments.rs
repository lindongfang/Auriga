//! 协议中立的只读附件归属守卫、通用字节预算、文件路径安全校验、受控私有读写暂存治理与 `file://` URI 编码。
//!
//! 严格保持协议中立：不包含任何特定厂商驱动的帧预算、输入结构或旧版专属残留路径。

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::model::DriverError;
use auriga_harness_protocol::MAX_ACP_LINE_BYTES;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// 宿主机 `<data_dir>/runtime/` 下受 `host.lock` 独占保护的协议中立暂存附件目录名。
pub const STAGED_ATTACHMENTS_RUNTIME_SUBDIR: &str = "staged-attachments";

/// 回合终结后延迟清理暂存附件副本的默认等待时长（30 秒）。
pub const DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY: Duration = Duration::from_secs(30);

use auriga_platform::fs::controlled::{
    Budget, Directory, Exclusive, Fault, Kind, OwnedFile, Selection,
};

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

fn sweep(lock: &auriga_platform::lock::DirectoryLock, subdir: &str, driver: Option<&str>) {
    let Some(data_dir) = lock.lock_path().parent() else {
        return;
    };
    let root = (|| {
        let root = Directory::root(data_dir)?
            .existing("runtime")?
            .existing(subdir)?;
        if let Some(name) = driver {
            root.existing(name)?.history(lock)
        } else {
            root.history(lock)
        }
    })();
    let root = match root {
        Ok(dir) => dir,
        Err(fault) if fault.kind == Kind::Missing => return,
        Err(fault) => {
            tracing::warn!(?fault, "staged_sweep_refused");
            return;
        }
    };
    let report = root.sweep(&mut Budget::default(), |depth, name, is_dir| {
        let session_level = 0;
        if depth == session_level
            && is_dir
            && let Some(suffix) = name.strip_prefix("s-")
            && matches!(suffix.split('-').count(), 1 | 3)
            && suffix.split('-').all(|part| {
                !part.is_empty()
                    && part.bytes().all(|c| c.is_ascii_digit())
                    && part.parse::<u128>().is_ok()
            })
        {
            return Selection::RemoveTree;
        }
        if depth == session_level + 1
            && !is_dir
            && let Some((seq, tail)) = name.split_once('-')
            && seq.parse::<u64>().is_ok()
            && let Some((blob, ext)) = tail.rsplit_once('.')
            && is_safe_filename_token(blob, true)
            && matches!(ext, "png" | "jpg" | "webp" | "gif")
        {
            return Selection::RemoveFile;
        }
        Selection::Keep
    });
    if report.failed > 0 || report.skipped > 0 {
        tracing::warn!(?report, "staged_sweep_partial");
    }
}

/// 只在宿主持有本实例目录锁时调用。
pub fn sweep_orphan_staged_attachments_for_harness(
    lock: &auriga_platform::lock::DirectoryLock,
    harness_id: &str,
) {
    sweep(
        lock,
        STAGED_ATTACHMENTS_RUNTIME_SUBDIR,
        Some(&sanitize_runtime_harness_segment(harness_id)),
    );
}
pub(crate) fn sweep_orphan_directory_contents(
    lock: &auriga_platform::lock::DirectoryLock,
    subdir: &str,
) {
    sweep(lock, subdir, None);
}

struct SessionFiles {
    _lease: Option<auriga_platform::process::spawner::ResourceLease>,
    dir: Exclusive,
    files: std::collections::HashMap<PathBuf, OwnedFile>,
}
impl std::fmt::Debug for SessionFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionFiles")
            .field("count", &self.files.len())
            .finish_non_exhaustive()
    }
}
fn stage_fault(fault: Fault) -> DriverError {
    DriverError::Staging(crate::failure::operation(fault))
}
/// 管理本会话独占的暂存副本，保留授权直到文件操作完成。
impl std::fmt::Debug for StagedAttachmentManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StagedAttachmentManager")
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}
pub struct StagedAttachmentManager {
    registry: Option<Arc<auriga_platform::process::ManagedProcessRegistry>>,
    data_dir: Option<PathBuf>,
    harness_segment: String,
    closed: AtomicBool,
    dir: Mutex<Option<SessionFiles>>,
    next_file_seq: AtomicU64,
}

impl StagedAttachmentManager {
    /// 基于指定 `data_dir` 与 `harness_id` 构造暂存管理器（测试或显式数据目录场景使用）。
    #[must_use]
    pub fn for_data_dir(data_dir: &Path, harness_id: &str) -> Self {
        Self {
            data_dir: Some(data_dir.to_path_buf()),
            registry: None,
            harness_segment: sanitize_runtime_harness_segment(harness_id),
            closed: AtomicBool::new(false),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    /// 基于 `staging_base` 与 `harness_id` 构造暂存管理器（缺失 `staging_base` 时自动回退到受控系统临时子目录）。
    #[must_use]
    pub fn for_staging_base(staging_base: Option<&Path>, harness_id: &str) -> Self {
        Self {
            data_dir: staging_base.map(Path::to_owned),
            registry: None,
            harness_segment: sanitize_runtime_harness_segment(harness_id),
            closed: AtomicBool::new(false),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    pub(crate) fn in_scope(
        mut self,
        registry: Arc<auriga_platform::process::ManagedProcessRegistry>,
    ) -> Self {
        self.registry = Some(registry);
        self
    }

    fn open_session(&self, stop: &CancellationToken) -> Result<SessionFiles, DriverError> {
        let lease = self
            .registry
            .as_ref()
            .map(|scope| {
                scope
                    .reserve_resource()
                    .ok_or(DriverError::InternalUnavailable)
            })
            .transpose()?;
        let active = || {
            if stop.is_cancelled() || self.closed.load(Ordering::Acquire) {
                Err(DriverError::InternalUnavailable)
            } else {
                Ok(())
            }
        };
        active()?;
        let dir = if let Some(data) = &self.data_dir {
            let root = Directory::runtime(data).map_err(stage_fault)?;
            active()?;
            let directory = root
                .private(STAGED_ATTACHMENTS_RUNTIME_SUBDIR)
                .map_err(stage_fault)?;
            active()?;
            let driver = directory
                .private(&self.harness_segment)
                .map_err(stage_fault)?;
            active()?;
            driver.random("s").map_err(stage_fault)?
        } else {
            Directory::temporary("auriga-staged-attachments").map_err(stage_fault)?
        };
        if active().is_err() {
            if let Err(fault) = dir.remove_empty() {
                tracing::warn!(?fault, "late_stage_dir");
            }
            return Err(DriverError::InternalUnavailable);
        }
        Ok(SessionFiles {
            dir,
            files: std::collections::HashMap::new(),
            _lease: lease,
        })
    }
    /// 每次交付均从正本复制到新的私有可写文件。
    /// # Errors
    /// 非法文件名、会话关闭或受控复制失败时拒绝交付。
    pub fn stage_file(
        &self,
        src_file: &mut std::fs::File,
        blob_id: &str,
        ext: &str,
    ) -> Result<PathBuf, DriverError> {
        self.stage_until(src_file, blob_id, ext, &CancellationToken::new())
    }
    pub(crate) fn stage_until(
        &self,
        src_file: &mut std::fs::File,
        blob_id: &str,
        ext: &str,
        stop: &CancellationToken,
    ) -> Result<PathBuf, DriverError> {
        if !is_safe_filename_token(blob_id, true) || !is_safe_filename_token(ext, false) {
            return Err(DriverError::InvalidRequest);
        }
        let mut current = self
            .dir
            .lock()
            .map_err(|_| DriverError::InternalUnavailable)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(DriverError::InternalUnavailable);
        }
        if stop.is_cancelled() {
            return Err(DriverError::InternalUnavailable);
        }
        if current.is_none() {
            *current = Some(self.open_session(stop)?);
        }
        let session = current.as_mut().ok_or(DriverError::InternalUnavailable)?;
        src_file
            .seek(SeekFrom::Start(0))
            .map_err(|_| DriverError::InternalUnavailable)?;
        let seq = self.next_file_seq.fetch_add(1, Ordering::Relaxed);
        let owned = session
            .dir
            .copy_until(&format!("{seq}-{blob_id}.{ext}"), src_file, || {
                stop.is_cancelled() || self.closed.load(Ordering::Acquire)
            })
            .map_err(stage_fault)?;
        let path = owned.path();
        session.files.insert(path.clone(), owned);
        if self.closed.load(Ordering::Acquire) {
            return Err(DriverError::InternalUnavailable);
        }
        Ok(path)
    }

    pub(crate) fn verify_delivery(&self, paths: &[PathBuf]) -> Result<(), DriverError> {
        if paths.is_empty() {
            return Ok(());
        }
        let current = self
            .dir
            .lock()
            .map_err(|_| DriverError::InternalUnavailable)?;
        let session = current.as_ref().ok_or(DriverError::InternalUnavailable)?;
        for path in paths {
            if self.closed.load(Ordering::Acquire) {
                return Err(DriverError::InternalUnavailable);
            }
            session
                .files
                .get(path)
                .ok_or(DriverError::InternalUnavailable)?
                .verify()
                .map_err(stage_fault)?;
        }
        Ok(())
    }

    pub fn remove_staged_files(&self, paths: &[PathBuf]) {
        let mut current = self
            .dir
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(session) = current.as_mut() else {
            return;
        };
        let mut budget = Budget::default();
        for path in paths {
            if let Some(owned) = session.files.get(path) {
                match owned.remove(&mut budget) {
                    Ok(_) => {
                        session.files.remove(path);
                    }
                    Err(fault) => {
                        tracing::warn!(?fault, "staged_remove_incomplete");
                        if matches!(fault.kind, Kind::Budget | Kind::Identity) {
                            break;
                        }
                    }
                }
            }
        }
    }

    pub fn cleanup(&self) {
        self.closed.store(true, Ordering::Release);
        let mut current = self
            .dir
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(session) = current.take() {
            let mut budget = Budget::default();
            for owned in session.files.into_values() {
                if let Err(fault) = owned.remove(&mut budget) {
                    tracing::warn!(?fault, "staged_cleanup_incomplete");
                    if matches!(fault.kind, Kind::Budget | Kind::Identity) {
                        return;
                    }
                }
            }
            if let Err(fault) = session.dir.remove_with_budget(&budget) {
                tracing::warn!(?fault, "staged_directory_retained");
            }
        }
    }
}

impl Drop for StagedAttachmentManager {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// 会话级暂存清理任务所有者。定时任务和文件操作都在会话目录清理前排空。
pub struct StagedAttachmentCleanup {
    manager: Arc<StagedAttachmentManager>,
    delay: Duration,
    closing: CancellationToken,
    tasks: Mutex<JoinSet<()>>,
}

impl StagedAttachmentCleanup {
    pub fn new(manager: StagedAttachmentManager, delay: Duration) -> Self {
        Self {
            manager: Arc::new(manager),
            delay,
            closing: CancellationToken::new(),
            tasks: Mutex::new(JoinSet::new()),
        }
    }

    pub fn manager(&self) -> &StagedAttachmentManager {
        &self.manager
    }

    pub fn schedule_turn(&self, paths: Vec<PathBuf>) {
        self.schedule(paths, Instant::now() + self.delay, None);
    }

    pub async fn discard(&self, paths: Vec<PathBuf>) {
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

    pub async fn shutdown(&self) {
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
    /// # Errors
    /// 拒绝越权访问；仅返回经核对的文件及其长度和安全类型。
    fn open(
        &self,
        root: &str,
        id: &str,
    ) -> Result<(PathBuf, std::fs::File, u64, &'static str), DriverError>;
    /// 核验目标 `blob_id` 是否已合法关联到当前 `root_session_id` 且满足未压缩非临时 `attachment`。
    ///
    /// # Errors
    ///
    /// 底层只读存储访问失败时返回 [`DriverError::InternalUnavailable`]。
    fn verify_claimed_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, DriverError>;
}

/// 校验并按只读共享删除模式打开已声明归属的附件，返回 `(物理路径, 只读句柄, 字节数, 安全 MIME)`。
pub(crate) fn validate_and_open_claimed_attachment(
    root_session_id: &str,
    blob_id: &str,
    access_guard: &dyn AttachmentAccessGuard,
) -> Result<(PathBuf, std::fs::File, u64, &'static str), DriverError> {
    access_guard.open(root_session_id, blob_id)
}

/// 在给定原始字节上限内读取文件内容（超限返回 `Ok(None)` 以防内存放大）。
/// # Errors
/// 附件读取失败或无法构造合法载荷时返回错误。
pub fn read_bounded_inline_bytes(
    file: &mut std::fs::File,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, DriverError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| DriverError::InternalUnavailable)?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut *file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| DriverError::InternalUnavailable)?;
    if buf.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

pub(crate) fn path_to_file_uri(path: &Path) -> Result<String, DriverError> {
    let resolved = match std::fs::canonicalize(path) {
        Ok(canon) => canon,
        Err(_) if path.is_relative() => std::env::current_dir()
            .map_err(|_| DriverError::InternalUnavailable)?
            .join(path),
        Err(_) => path.to_path_buf(),
    };
    components_to_file_uri(resolved.components())
}

pub(crate) fn components_to_file_uri<'a>(
    components: impl Iterator<Item = Component<'a>>,
) -> Result<String, DriverError> {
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
                    let server_str = server.to_str().ok_or(DriverError::InvalidRequest)?;
                    let share_str = share.to_str().ok_or(DriverError::InvalidRequest)?;
                    pct_encode_segment_into(&mut uri, server_str);
                    uri.push('/');
                    pct_encode_segment_into(&mut uri, share_str);
                    has_root_or_drive = true;
                }
                _ => return Err(DriverError::InvalidRequest),
            },
            Component::RootDir => {
                if uri == "file://" || !uri.ends_with('/') {
                    uri.push('/');
                }
                has_root_or_drive = true;
            }
            Component::CurDir => {}
            Component::ParentDir => return Err(DriverError::InvalidRequest),
            Component::Normal(seg) => {
                let seg_str = seg.to_str().ok_or(DriverError::InvalidRequest)?;
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                pct_encode_segment_into(&mut uri, seg_str);
                has_segments = true;
            }
        }
    }

    if !has_root_or_drive {
        return Err(DriverError::InvalidRequest);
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

    use super::*;

    struct StagedTestRoot(PathBuf);

    impl StagedTestRoot {
        fn new() -> Self {
            static NEXT_STAGED_DIR_SEQ: AtomicU64 = AtomicU64::new(1);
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

    #[tokio::test]
    async fn staged_attachment_manager_stages_writable_and_cleans_delayed() {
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
        let mgr_evil = Arc::new(StagedAttachmentManager::for_staging_base(
            Some(&root_a),
            "../evil/path\\name",
        ));
        assert_eq!(
            mgr_evil.stage_file(&mut src_file, "../escape", "png").err(),
            Some(DriverError::InvalidRequest)
        );
        assert_eq!(
            mgr_evil
                .stage_file(&mut src_file, "00aa000000000001", "png/exe")
                .err(),
            Some(DriverError::InvalidRequest)
        );
        let staged_evil = mgr_evil
            .stage_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage sanitized");
        let physical_root = auriga_platform::paths::canonicalize_workspace_path(&root_a)
            .expect("physical staging root");
        assert!(staged_evil.starts_with(staged_attachments_root_for_data_dir(&physical_root)));
        mgr_evil.cleanup();
        assert!(!staged_evil.exists());

        // 正常暂存、重复序号递增、延迟清理与取消保护。
        let cleanup = StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(&root_a, "mock-driver"),
            Duration::from_millis(60),
        );
        let mgr_a = cleanup.manager();
        let p1 = mgr_a
            .stage_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage p1");
        let p2 = mgr_a
            .stage_file(&mut src_file, "00aa000000000001", "png")
            .expect("stage p2");
        assert_ne!(p1, p2);
        assert!(p1.starts_with(staged_attachments_dir_for_harness(
            &physical_root,
            "mock-driver"
        )));
        assert!(
            !std::fs::metadata(&p1)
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
        std::fs::write(&p1, b"modified").expect("private writable copy");
        assert_eq!(
            std::fs::read(&p2).expect("other delivery"),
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
        let scope = auriga_platform::process::ManagedProcessRegistry::new();
        let temp = StagedTestRoot::new();
        let source = temp.path().join("source.png");
        std::fs::write(&source, b"source").expect("source");
        let mut input = std::fs::File::open(&source).expect("read source");
        let cleanup = Arc::new(StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(temp.path(), "mock-driver")
                .in_scope(Arc::clone(&scope)),
            DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        ));
        let staged = cleanup
            .manager()
            .stage_file(&mut input, "blob", "png")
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
        scope.close_scope();
        assert_eq!(scope.snapshot().resources, 1);

        let closing = Arc::clone(&cleanup);
        let shutdown_started = std::time::Instant::now();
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
        // 关闭后迟到任务登记与新增暂存均必须立即拒绝且零新增任务。
        cleanup.schedule_turn(vec![staged.clone()]);
        assert_eq!(
            cleanup.tasks.lock().expect("tasks").len(),
            0,
            "closed tasks reject additions"
        );
        assert_eq!(
            cleanup.manager().stage_file(&mut input, "late", "png"),
            Err(DriverError::InternalUnavailable),
        );
        release.send(()).expect("release worker");
        tokio::time::timeout(Duration::from_secs(2), closed)
            .await
            .expect("the grace timer must not block shutdown")
            .expect("join shutdown");
        let shutdown_elapsed = shutdown_started.elapsed();
        assert!(
            shutdown_elapsed < DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY / 10,
            "关闭排空必须在 30 秒宽限到期前快速完成，实际：{shutdown_elapsed:?}"
        );
        assert!(scope.snapshot().drained());
        assert!(!staged.parent().expect("session directory").exists());
        assert_eq!(std::fs::read(source).expect("source survives"), b"source");
    }

    #[test]
    fn expired_cleanup_does_not_touch_the_file() {
        let owner = Directory::temporary("auri-budget").expect("temp");
        let f = owner.copy("copy.png", &mut &b"test"[..]).expect("copy");
        assert_eq!(
            f.remove(&mut Budget::until(std::time::Instant::now()))
                .expect_err("expired")
                .kind,
            Kind::Budget
        );
        f.verify().expect("unchanged");
        assert!(f.remove(&mut Budget::default()).expect("release"));
        drop(f);
        owner.remove_empty().expect("remove directory");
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
            .stage_file(&mut input, "blob", "png")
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
            while cleanup.manager().dir.try_lock().is_ok() {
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
                StagedAttachmentManager::for_data_dir(temp.path(), "codex"),
                DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
            );
            let staged = cleanup
                .manager()
                .stage_file(&mut input, "blob", "png")
                .expect("stage");
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0b011)
                .open(&staged)
                .expect("deny FILE_SHARE_DELETE");
            assert!(std::fs::remove_file(&staged).is_err());
            let started = std::time::Instant::now();
            let remove = async {
                tokio::time::timeout(Duration::from_secs(2), cleanup.shutdown())
                    .await
                    .expect("sharing violations must not hold up shutdown");
            };
            if release_during_cleanup {
                tokio::join!(remove, async {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    drop(lock);
                });
                let elapsed = started.elapsed();
                assert!(
                    elapsed >= Duration::from_millis(70)
                        && elapsed < DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY / 10,
                    "短占用必须经历重试等待后在宽限前完成，实际：{elapsed:?}"
                );
                assert!(!staged.exists());
                assert!(!staged.parent().expect("session dir").exists());
            } else {
                remove.await;
                let elapsed = started.elapsed();
                assert!(
                    elapsed < DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY / 10,
                    "持续占用必须在固定重试预算内退出而不拖到 30 秒宽限，实际：{elapsed:?}"
                );
                assert!(
                    staged.exists(),
                    "the file remains in the controlled directory while held"
                );
                drop(lock);
                let lock = auriga_platform::lock::DirectoryLock::try_acquire_scoped(
                    &temp.path().join("host.lock"),
                    None,
                    vec![staged_attachments_dir_for_harness(Path::new(""), "codex")],
                )
                .unwrap();
                sweep_orphan_staged_attachments_for_harness(&lock, "codex");
                assert!(!staged.exists(), "startup sweep recovers the released file");
            }
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn sweep_orphan_staged_attachments_isolates_instances_and_ignores_symlinks() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root_a = std::env::temp_dir().join(format!("auriga-staged-sweep-a-{nanos}"));
        let root_b = std::env::temp_dir().join(format!("auriga-staged-sweep-b-{nanos}"));

        // 工作区原件（模拟用户工作区内的受保护图片源文件）
        let ws_a = root_a.join("workspace-a");
        std::fs::create_dir_all(&ws_a).expect("ws_a");
        let ws_orig_a = ws_a.join("original-image.png");
        let ws_orig_bytes = b"\x89PNG\r\n\x1a\nworkspace-original-a-bytes".to_vec();
        std::fs::write(&ws_orig_a, &ws_orig_bytes).expect("write ws_orig_a");

        // A / B 永久 Blob 附件正本
        let blobs_a = root_a.join("blobs");
        std::fs::create_dir_all(&blobs_a).expect("blobs_a");
        let authentic_blob_a = blobs_a.join("00aa000000000001");
        let owner_a_blob_bytes = b"\x89PNG\r\n\x1a\nauthentic-permanent-blob-a".to_vec();
        std::fs::write(&authentic_blob_a, &owner_a_blob_bytes).expect("write blob a");

        let blobs_b = root_b.join("blobs");
        std::fs::create_dir_all(&blobs_b).expect("blobs_b");
        let authentic_blob_b = blobs_b.join("00bb000000000001");
        let peer_b_blob_bytes = b"\x89PNG\r\n\x1a\nauthentic-permanent-blob-b".to_vec();
        std::fs::write(&authentic_blob_b, &peer_b_blob_bytes).expect("write blob b");

        let staged_root_a = staged_attachments_dir_for_harness(&root_a, "codex");

        // 实例 A 只读孤儿样本
        let orphan_dir = staged_root_a.join("s-321-1-456");
        std::fs::create_dir_all(&orphan_dir).expect("mkdir orphan");
        let orphan_file = orphan_dir.join("1-dead.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut ro_perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        ro_perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, ro_perms).expect("set ro file");

        // 正对照（Positive Control）：真实普通目录与只读文件，与下方符号链接诱饵及外部目标完全同规则命名
        let pos_ctrl_dir = staged_root_a.join("s-9001-2-9002");
        std::fs::create_dir_all(&pos_ctrl_dir).expect("mkdir positive control");
        let pos_ctrl_file = pos_ctrl_dir.join("1-outside-target.png");
        std::fs::write(&pos_ctrl_file, b"positive-control-should-be-swept")
            .expect("write positive control");
        let mut pos_perms = std::fs::metadata(&pos_ctrl_file)
            .expect("pos meta")
            .permissions();
        pos_perms.set_readonly(true);
        std::fs::set_permissions(&pos_ctrl_file, pos_perms).expect("set ro pos ctrl");

        // 外部受保护链接目标：目录内文件同样采用可命中真实清扫规则的 `<seq>-<token>.png` 命名
        let outside_dir = root_b.join("outside-target");
        std::fs::create_dir_all(&outside_dir).expect("outside_dir");
        let outside_file = outside_dir.join("1-outside-target.png");
        let outside_bytes = b"\x89PNG\r\n\x1a\noutside-symlink-target-intact".to_vec();
        std::fs::write(&outside_file, &outside_bytes).expect("write outside");

        // 符号链接诱饵名 `s-9001-1-9002` 严格命中 depth==0 的 `s-<d>-<d>-<d>` 清扫规则
        let decoy = staged_root_a.join("s-9001-1-9002");
        #[cfg(unix)]
        let symlink_res = std::os::unix::fs::symlink(&outside_dir, &decoy);
        #[cfg(windows)]
        let symlink_res = std::os::windows::fs::symlink_dir(&outside_dir, &decoy);
        let symlink_created = match symlink_res {
            Ok(()) => {
                assert!(
                    std::fs::symlink_metadata(&decoy)
                        .expect("decoy symlink metadata")
                        .file_type()
                        .is_symlink(),
                    "STAGE-004 建链成功后目标必须是真实符号链接"
                );
                true
            }
            Err(err) => {
                assert!(
                    std::env::var_os("AURIGA_REQUIRE_SYMLINK").is_none(),
                    "STAGE-004 强制符号链接模式（AURIGA_REQUIRE_SYMLINK=1）下建链失败：{err}"
                );
                eprintln!(
                    "STAGE-004 runtime_symlink_subcheck=not-run-privilege-required kind={:?} raw_os_error={:?}",
                    err.kind(),
                    err.raw_os_error()
                );
                false
            }
        };

        // 实例 B 活跃暂存副本
        let live_b = staged_attachments_dir_for_harness(&root_b, "codex")
            .join("s-live-1")
            .join("1-live.png");
        let live_b_bytes = b"\x89PNG\r\n\x1a\nlive-b-active-copy-bytes".to_vec();
        std::fs::create_dir_all(live_b.parent().expect("parent")).expect("mkdir live_b");
        std::fs::write(&live_b, &live_b_bytes).expect("write live_b");

        // 负对照：不命中清扫规则的同级目录不得被删
        let unknown = staged_root_a.join("s-unrelated");
        std::fs::create_dir_all(&unknown).unwrap();
        let unrelated = unknown.join("1-dead.png");
        let unrelated_bytes = b"keep-unrelated-bytes".to_vec();
        std::fs::write(&unrelated, &unrelated_bytes).unwrap();

        let lock = auriga_platform::lock::DirectoryLock::try_acquire_scoped(
            &root_a.join("host.lock"),
            None,
            vec![staged_attachments_dir_for_harness(Path::new(""), "codex")],
        )
        .unwrap();
        sweep_orphan_staged_attachments_for_harness(&lock, "codex");
        drop(lock);

        // 1) 正对照与真实只读孤儿必须已被清扫
        assert!(!orphan_file.exists() && !orphan_dir.exists());
        assert!(
            !pos_ctrl_file.exists() && !pos_ctrl_dir.exists(),
            "STAGE-004 配对真实目录正对照 s-9001-2-9002/1-outside-target.png 必须命中规则并被清扫"
        );
        // 2) 非规则目录保持逐字节不变
        assert_eq!(
            std::fs::read(&unrelated).expect("unrelated"),
            unrelated_bytes
        );
        // 3) 受保护对象全集逐字节不变：工作区原件、链接目标、A/B 永久附件、B 活跃副本
        assert_eq!(
            std::fs::read(&ws_orig_a).expect("ws_orig_a"),
            ws_orig_bytes,
            "工作区原件必须逐字节不变"
        );
        assert_eq!(
            std::fs::read(&outside_file).expect("outside"),
            outside_bytes,
            "链接外部目标文件必须逐字节不变"
        );
        assert!(outside_dir.is_dir(), "外部目标目录不得被删除");
        if symlink_created {
            eprintln!("STAGE-004 runtime_symlink_subcheck=passed positive_control_swept=true");
        }
        assert_eq!(
            std::fs::read(&authentic_blob_a).expect("blob a"),
            owner_a_blob_bytes,
            "实例 A 永久附件正本必须逐字节不变"
        );
        assert_eq!(
            std::fs::read(&authentic_blob_b).expect("blob b"),
            peer_b_blob_bytes,
            "实例 B 永久附件正本必须逐字节不变"
        );
        assert_eq!(
            std::fs::read(&live_b).expect("live b"),
            live_b_bytes,
            "实例 B 活跃副本必须逐字节不变"
        );

        let _ = std::fs::remove_dir_all(&root_a);
        let _ = std::fs::remove_dir_all(&root_b);
    }
}
