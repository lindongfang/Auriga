//! 绑定 `root_session_id` 与 `session_blob_refs` 强校验的只读附件窄桥及字节预算守卫。

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_contract::ContractErrorCategory;
use auriga_harness_driver::{AcpPromptCapabilities, MAX_ACP_LINE_BYTES, MAX_CODEX_LINE_BYTES};
use auriga_platform::open_readonly_share_delete;
use auriga_transcript::{TranscriptStore, blob_file_path, validate_blob_id};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::value::RawValue;
use tokio_util::sync::CancellationToken;

/// 单个及单请求累计附件内联（`image` Base64 / `resource` UTF-8 文本）默认原始字节上限（`2 MiB`）。
pub const DEFAULT_MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 出站 `session/prompt` 帧默认最大安全字节数（在 `4 MiB` 行上限基础上预留 JSON-RPC 信封安全余量）。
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

    /// 原生 `codex app-server` 轨道默认预算（`2 MiB` 内联与 `4 MiB - 256 KiB` 帧安全余量）。
    pub const CODEX_DEFAULT: Self = Self {
        max_single_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_total_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_outgoing_frame_bytes: MAX_CODEX_LINE_BYTES - 256 * 1024,
    };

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

pub(crate) fn validate_codex_turn_start_frame_len(
    raw_thread_id: &str,
    inputs: &[Box<RawValue>],
    max_frame_bytes: usize,
) -> Result<usize, ContractErrorCategory> {
    #[derive(serde::Serialize)]
    struct CodexFrameEnvelope<'a> {
        id: u64,
        method: &'static str,
        params: CodexTurnStartParamsRef<'a>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct CodexTurnStartParamsRef<'a> {
        thread_id: &'a str,
        input: &'a [Box<RawValue>],
    }

    let envelope = CodexFrameEnvelope {
        id: u64::MAX,
        method: "turn/start",
        params: CodexTurnStartParamsRef {
            thread_id: raw_thread_id,
            input: inputs,
        },
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if bytes.len() > max_frame_bytes {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(bytes.len())
}

static NEXT_TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

/// 宿主机 `<data_dir>/runtime/` 下受 `host.lock` 独占保护的 Codex `localImage` 临时目录名。
pub(crate) const CODEX_ATTACHMENTS_RUNTIME_SUBDIR: &str = "codex-attachments";

/// 回合终结后延迟清理 `localImage` 只读临时副本的默认等待时长（30 秒）。
pub(crate) const DEFAULT_LOCAL_IMAGE_CLEANUP_DELAY: Duration = Duration::from_secs(30);

/// 解析指定 `data_dir` 独占的 Codex `localImage` 运行时临时根目录。
#[must_use]
pub(crate) fn codex_attachments_runtime_dir_for_data_dir(data_dir: &Path) -> PathBuf {
    data_dir
        .join("runtime")
        .join(CODEX_ATTACHMENTS_RUNTIME_SUBDIR)
}

/// 依据 `blobs_dir` 解析 `<data_dir>/runtime/codex-attachments` 根目录（含相对路径兜底）。
#[must_use]
pub(crate) fn resolve_codex_attachments_root_from_blobs(
    blobs_dir: Option<&Path>,
) -> Option<PathBuf> {
    let blobs = blobs_dir?;
    let abs_blobs = if blobs.is_absolute() {
        blobs.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(blobs)
    };
    let data_dir = abs_blobs.parent().filter(|p| !p.as_os_str().is_empty())?;
    Some(codex_attachments_runtime_dir_for_data_dir(data_dir))
}

/// 在宿主机持有 `host.lock` 启动时安全清空当前实例 `<data_dir>/runtime/codex-attachments/` 下的崩溃孤儿残渣。
///
/// 绝不跟随符号链接，绝不触碰 `blobs/` 正本或其他 `--data-dir` 并发实例目录。
pub(crate) fn sweep_orphan_codex_attachments(data_dir: &Path) {
    let root = codex_attachments_runtime_dir_for_data_dir(data_dir);
    let Ok(meta) = std::fs::symlink_metadata(&root) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&root) else {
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
            clear_readonly_recursive(&path);
            let _ = std::fs::remove_dir_all(&path);
        } else {
            clear_readonly_file(&path);
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// 构造 `turn/start` 或 `turn/steer` 所需的输入块与本回合新生成的受控临时图路径列表。
#[derive(Debug)]
pub(crate) struct CodexTurnInputs {
    pub inputs: Vec<Box<RawValue>>,
    pub staged_local_images: Vec<PathBuf>,
}

/// 会话独占的受控 `localImage` 只读临时目录守卫（隔离 `<data_dir>/runtime/codex-attachments/`）。
#[derive(Debug, Default)]
pub(crate) struct CodexAttachmentTempDir {
    base_root: Option<PathBuf>,
    dir: Mutex<Option<PathBuf>>,
    next_file_seq: AtomicU64,
}

impl CodexAttachmentTempDir {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn for_data_dir(data_dir: &Path) -> Self {
        Self {
            base_root: Some(codex_attachments_runtime_dir_for_data_dir(data_dir)),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    pub(crate) fn for_blobs_dir(blobs_dir: Option<&Path>) -> Self {
        Self {
            base_root: resolve_codex_attachments_root_from_blobs(blobs_dir),
            dir: Mutex::new(None),
            next_file_seq: AtomicU64::new(1),
        }
    }

    fn ensure_dir(&self) -> Result<PathBuf, ContractErrorCategory> {
        let mut guard = self
            .dir
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone());
        }
        let pid = std::process::id();
        let seq = NEXT_TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = if let Some(base_root) = &self.base_root {
            std::fs::create_dir_all(base_root)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(base_root, std::fs::Permissions::from_mode(0o700));
            }
            base_root.join(format!("s-{pid}-{seq}-{nanos}"))
        } else {
            std::env::temp_dir().join(format!("auriga-codex-attachments-{pid}-{seq}-{nanos}"))
        };
        std::fs::create_dir_all(&dir).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        *guard = Some(dir.clone());
        Ok(dir)
    }

    /// 流式复制大图附件到受控临时目录，写完立即关闭写句柄并置只读，防止重复附加覆盖冲突与 OOM。
    pub(crate) fn stage_readonly_image(
        &self,
        src_file: &mut std::fs::File,
        blob_id: &str,
        ext: &str,
    ) -> Result<PathBuf, ContractErrorCategory> {
        let dir = self.ensure_dir()?;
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
            std::io::copy(src_file, &mut dst)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            dst.flush()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        }
        let mut perms = std::fs::metadata(&dst_path)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&dst_path, perms)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(dst_path)
    }

    /// 解只读并安全删除属于当前会话子目录的指定临时图文件（绝不触碰 `blobs` 正本）。
    ///
    /// 若偶发遇到句柄仍被占用的删除失败，则静默忽略，交由会话卸载 `cleanup()` 兜底回收。
    pub(crate) fn remove_staged_files(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let session_dir = {
            let Ok(guard) = self.dir.lock() else {
                return;
            };
            guard.clone()
        };
        let Some(session_dir) = session_dir else {
            return;
        };
        for path in paths {
            if !path.starts_with(&session_dir) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(path) else {
                continue;
            };
            if meta.file_type().is_symlink() || meta.is_dir() {
                continue;
            }
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(path, perms);
            }
            let _ = std::fs::remove_file(path);
        }
    }

    /// 回合终结后延迟指定时长清理本回合产生的只读临时图副本；会话提前关闭时由 `cancel` 取消并交由 `cleanup()` 兜底。
    pub(crate) fn schedule_turn_files_cleanup(
        self: &Arc<Self>,
        paths: Vec<PathBuf>,
        delay: Duration,
        cancel: CancellationToken,
    ) -> Option<tokio::task::JoinHandle<()>> {
        if paths.is_empty() {
            return None;
        }
        let temp_dir = Arc::clone(self);
        Some(tokio::spawn(async move {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return,
                () = tokio::time::sleep(delay) => {}
            }
            if cancel.is_cancelled() {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                temp_dir.remove_staged_files(&paths);
            })
            .await;
        }))
    }

    /// 清除所有只读临时文件并删除会话独占临时子目录（绝不删除公共 `codex-attachments` 父目录）。
    pub(crate) fn cleanup(&self) {
        let dir = {
            let Ok(mut guard) = self.dir.lock() else {
                return;
            };
            guard.take()
        };
        if let Some(path) = dir
            && path.exists()
        {
            clear_readonly_recursive(&path);
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

impl Drop for CodexAttachmentTempDir {
    fn drop(&mut self) {
        self.cleanup();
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

fn validate_and_open_claimed_attachment(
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

fn raster_image_ext(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_single_codex_attachment_item(
    root_session_id: &str,
    blob_id: &str,
    blobs_dir: &Path,
    access_guard: &dyn AttachmentAccessGuard,
    temp_dir: &CodexAttachmentTempDir,
    single_inline_limit: u64,
    remaining_frame_budget: usize,
    staged_local_images: &mut Vec<PathBuf>,
) -> Result<(Box<RawValue>, u64), ContractErrorCategory> {
    let (_path, mut file, len, mime) =
        validate_and_open_claimed_attachment(root_session_id, blob_id, blobs_dir, access_guard)?;

    if let Some(ext) = raster_image_ext(mime) {
        let inline_candidate = if len <= single_inline_limit {
            let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
            let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
            if est_b64.saturating_add(64) <= remaining_frame_budget
                && let Some(bytes) = read_bounded_inline_bytes(&mut file, single_inline_limit)?
            {
                let encoded = BASE64_STANDARD.encode(&bytes);
                let item = to_raw_value_block(&serde_json::json!({
                    "type": "image",
                    "url": format!("data:{mime};base64,{encoded}"),
                }))?;
                (item.get().len() < remaining_frame_budget).then_some((item, len))
            } else {
                None
            }
        } else {
            None
        };

        if let Some(inlined) = inline_candidate {
            return Ok(inlined);
        }
        let staged_path = temp_dir.stage_readonly_image(&mut file, blob_id, ext)?;
        staged_local_images.push(staged_path.clone());
        let item = to_raw_value_block(&serde_json::json!({
            "type": "localImage",
            "path": staged_path.to_string_lossy(),
        }))?;
        return Ok((item, 0));
    }

    if mime == "text/plain; charset=utf-8" {
        if len > single_inline_limit {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let Some(bytes) = read_bounded_inline_bytes(&mut file, single_inline_limit)? else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Ok(utf8_text) = std::str::from_utf8(&bytes) else {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        };
        let item = to_raw_value_block(&serde_json::json!({
            "type": "text",
            "text": format!("[附件 {blob_id}]\n{utf8_text}"),
        }))?;
        if item.get().len() >= remaining_frame_budget {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        return Ok((item, len));
    }

    Err(ContractErrorCategory::CapabilityUnsupported)
}

/// 校验附件归属并构造 Codex `turn/start` `input` 数组（预算内小图走 `image` Data URL，大图走受控临时 `localImage`）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_codex_turn_inputs_with_attachments(
    raw_thread_id: &str,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    blobs_dir: Option<&Path>,
    access_guard: Option<&dyn AttachmentAccessGuard>,
    temp_dir: &CodexAttachmentTempDir,
    budget: BlobPromptBudget,
) -> Result<CodexTurnInputs, ContractErrorCategory> {
    let text_block = build_text_prompt_block(text)?;
    let mut inputs = Vec::with_capacity(1 + attachment_blob_ids.len());
    inputs.push(text_block);
    let base_len = validate_codex_turn_start_frame_len(
        raw_thread_id,
        &inputs,
        budget.max_outgoing_frame_bytes,
    )?;
    if attachment_blob_ids.is_empty() {
        return Ok(CodexTurnInputs {
            inputs,
            staged_local_images: Vec::new(),
        });
    }

    let (Some(blobs_dir), Some(access_guard)) = (blobs_dir, access_guard) else {
        return Err(ContractErrorCategory::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(ContractErrorCategory::InvalidRequest);
    };

    let mut remaining_frame_budget = budget.max_outgoing_frame_bytes - base_len;
    let mut remaining_inline_bytes = budget.max_total_inline_bytes;
    let mut staged_local_images = Vec::new();

    for blob_id in attachment_blob_ids {
        let single_inline_limit = budget.max_single_inline_bytes.min(remaining_inline_bytes);
        let (item, consumed_inline_bytes) = match build_single_codex_attachment_item(
            root_session_id,
            blob_id,
            blobs_dir,
            access_guard,
            temp_dir,
            single_inline_limit,
            remaining_frame_budget,
            &mut staged_local_images,
        ) {
            Ok(v) => v,
            Err(err) => {
                temp_dir.remove_staged_files(&staged_local_images);
                return Err(err);
            }
        };

        let needed = 1 + item.get().len();
        if needed > remaining_frame_budget {
            temp_dir.remove_staged_files(&staged_local_images);
            return Err(ContractErrorCategory::InvalidRequest);
        }
        remaining_frame_budget -= needed;
        remaining_inline_bytes = remaining_inline_bytes.saturating_sub(consumed_inline_bytes);
        inputs.push(item);
    }

    if let Err(err) =
        validate_codex_turn_start_frame_len(raw_thread_id, &inputs, budget.max_outgoing_frame_bytes)
    {
        temp_dir.remove_staged_files(&staged_local_images);
        return Err(err);
    }
    Ok(CodexTurnInputs {
        inputs,
        staged_local_images,
    })
}

pub(crate) fn validate_outgoing_prompt_frame_len(
    native_session_id: &str,
    blocks: &[Box<RawValue>],
    max_frame_bytes: usize,
) -> Result<usize, ContractErrorCategory> {
    #[derive(serde::Serialize)]
    struct FrameEnvelope<'a> {
        jsonrpc: &'static str,
        id: u64,
        method: &'static str,
        params: SessionPromptParamsRef<'a>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionPromptParamsRef<'a> {
        session_id: &'a str,
        prompt: &'a [Box<RawValue>],
    }

    let envelope = FrameEnvelope {
        jsonrpc: "2.0",
        id: u64::MAX,
        method: "session/prompt",
        params: SessionPromptParamsRef {
            session_id: native_session_id,
            prompt: blocks,
        },
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if bytes.len() > max_frame_bytes {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(bytes.len())
}

/// 校检附件归属并按协议预算及对端能力组装标准 ACP 提示词内容块数组。
///
/// fail-closed 错误边界：
/// - 若 `blobs_dir` 或 `access_guard` 未就绪（`None`），返回 [`ContractErrorCategory::InternalUnavailable`]；
/// - 若存储守卫已就绪但 `root_session_id` 为 `None`、ID 非法、`cm-*`/`tz-*` 保留前缀或
///   `verify_claimed_attachment` 返回 `false`（跨会话、未转正临时 Blob），在读取磁盘文件前即返回
///   [`ContractErrorCategory::InvalidRequest`]。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_prompt_blocks_with_attachments(
    native_session_id: &str,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    blobs_dir: Option<&Path>,
    access_guard: Option<&dyn AttachmentAccessGuard>,
    caps: AcpPromptCapabilities,
    budget: BlobPromptBudget,
) -> Result<Vec<Box<RawValue>>, ContractErrorCategory> {
    let text_block = build_text_prompt_block(text)?;
    let mut blocks = Vec::with_capacity(1 + attachment_blob_ids.len());
    blocks.push(text_block);
    let base_len = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    if attachment_blob_ids.is_empty() {
        return Ok(blocks);
    }

    let (Some(blobs_dir), Some(access_guard)) = (blobs_dir, access_guard) else {
        return Err(ContractErrorCategory::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(ContractErrorCategory::InvalidRequest);
    };

    let mut remaining_frame_budget = budget.max_outgoing_frame_bytes - base_len;
    let mut remaining_inline_bytes = budget.max_total_inline_bytes;

    for blob_id in attachment_blob_ids {
        let (path, mut file, len, mut mime) = validate_and_open_claimed_attachment(
            root_session_id,
            blob_id,
            blobs_dir,
            access_guard,
        )?;

        let single_inline_limit = budget.max_single_inline_bytes.min(remaining_inline_bytes);

        let (block, consumed_inline_bytes) = match mime {
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" => {
                build_image_or_fallback_block(
                    &mut file,
                    &path,
                    blob_id,
                    mime,
                    len,
                    caps,
                    single_inline_limit,
                    remaining_frame_budget,
                )?
            }
            "text/plain; charset=utf-8" => build_text_or_fallback_block(
                &mut file,
                &path,
                blob_id,
                &mut mime,
                len,
                caps,
                single_inline_limit,
                remaining_frame_budget,
            )?,
            _ => (
                build_resource_link_if_supported(&path, blob_id, mime, len, caps)?,
                0,
            ),
        };

        let needed = 1 + block.get().len();
        if needed > remaining_frame_budget {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        remaining_frame_budget -= needed;
        remaining_inline_bytes = remaining_inline_bytes.saturating_sub(consumed_inline_bytes);
        blocks.push(block);
    }

    let _ = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    Ok(blocks)
}

fn read_bounded_inline_bytes(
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

#[allow(clippy::too_many_arguments)]
fn build_image_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), ContractErrorCategory> {
    if caps.image && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
        if est_b64.saturating_add(64) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            let encoded = BASE64_STANDARD.encode(&bytes);
            let block = to_raw_value_block(&serde_json::json!({
                "type": "image",
                "data": encoded,
                "mimeType": mime,
            }))?;
            if block.get().len() < remaining_frame_budget {
                return Ok((block, len));
            }
        }
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_text_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &mut &'static str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), ContractErrorCategory> {
    if caps.embedded_context && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        if len_usize.saturating_add(128) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            match std::str::from_utf8(&bytes) {
                Ok(utf8_text) => {
                    let uri = path_to_file_uri(path)?;
                    let block = to_raw_value_block(&serde_json::json!({
                        "type": "resource",
                        "resource": {
                            "uri": uri,
                            "mimeType": *mime,
                            "text": utf8_text,
                        }
                    }))?;
                    if block.get().len() < remaining_frame_budget {
                        return Ok((block, len));
                    }
                }
                Err(_) => {
                    // 前 4 KiB 看似合法 UTF-8 但后续存在非 UTF-8 字节：按二进制降级，避免伪造文本 MIME。
                    *mime = "application/octet-stream";
                }
            }
        }
    } else if len > max_inline_bytes && !caps.resource_link {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

fn build_resource_link_if_supported(
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    if !caps.resource_link {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    let uri = path_to_file_uri(path)?;
    to_raw_value_block(&serde_json::json!({
        "type": "resource_link",
        "uri": uri,
        "name": blob_id,
        "mimeType": mime,
        "size": len,
    }))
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
    use auriga_transcript::{TranscriptStoreConfig, blob_file_path};
    use serde_json::Value;

    use super::*;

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

    fn open_test_guard_store(
        tag: &str,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        Arc<TranscriptStore>,
        TranscriptAttachmentGuard,
    ) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-att-bridge-{tag}-{nanos}"));
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("create blobs dir");
        let store = Arc::new(
            TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
                .expect("open transcript store"),
        );
        let guard = TranscriptAttachmentGuard::new(Arc::clone(&store));
        (root, blobs_dir, store, guard)
    }

    #[test]
    fn acp_030_guard_enforces_session_ownership_and_missing_store() {
        let (root, blobs_dir, store, guard) = open_test_guard_store("own");
        store
            .stage_ephemeral_blob(
                "00aa000000000001",
                "cli-a",
                "text/plain",
                b"a1",
                i64::MAX / 2,
            )
            .expect("stage a1");
        store
            .claim_for_session(&["00aa000000000001".to_owned()], "sess-a", "cli-a", 1000)
            .expect("claim a");
        store
            .stage_ephemeral_blob(
                "00bb000000000003",
                "cli-b",
                "text/plain",
                b"secret-b",
                i64::MAX / 2,
            )
            .expect("stage b");
        store
            .claim_for_session(&["00bb000000000003".to_owned()], "sess-b", "cli-b", 1000)
            .expect("claim b");
        store
            .stage_ephemeral_blob(
                "00ee000000000004",
                "cli-a",
                "text/plain",
                b"temp",
                i64::MAX / 2,
            )
            .expect("stage temp");

        let caps = AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: true,
        };
        for bad_id in [
            "tz-1234567890abcdef",
            "cm-1234567890abcdef",
            "../etc/passwd",
            "00bb000000000003",
            "00ee000000000004",
            "00ff000000000005",
        ] {
            assert_eq!(
                build_prompt_blocks_with_attachments(
                    "nat-1",
                    Some("sess-a"),
                    "hi",
                    &[bad_id.to_owned()],
                    Some(&blobs_dir),
                    Some(&guard),
                    caps,
                    BlobPromptBudget::ACP_DEFAULT,
                )
                .err(),
                Some(ContractErrorCategory::InvalidRequest),
                "bad_id={bad_id}"
            );
        }
        assert_eq!(
            build_prompt_blocks_with_attachments(
                "nat-1",
                None,
                "hi",
                &["00aa000000000001".to_owned()],
                Some(&blobs_dir),
                Some(&guard),
                caps,
                BlobPromptBudget::ACP_DEFAULT,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            build_prompt_blocks_with_attachments(
                "nat-1",
                Some("sess-a"),
                "hi",
                &["00aa000000000001".to_owned()],
                Some(&blobs_dir),
                None,
                caps,
                BlobPromptBudget::ACP_DEFAULT,
            )
            .err(),
            Some(ContractErrorCategory::InternalUnavailable)
        );

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn acp_030_guard_enforces_total_inline_budget_and_mixed_binary_fallback() {
        let (root, blobs_dir, store, guard) = open_test_guard_store("budget");
        let buf_a = vec![b'A'; 40_000];
        let buf_b = vec![b'B'; 40_000];
        store
            .stage_ephemeral_blob(
                "00aa000000000001",
                "cli-a",
                "text/plain",
                &buf_a,
                i64::MAX / 2,
            )
            .expect("stage a1");
        store
            .stage_ephemeral_blob(
                "00aa000000000002",
                "cli-a",
                "text/plain",
                &buf_b,
                i64::MAX / 2,
            )
            .expect("stage a2");
        store
            .claim_for_session(
                &["00aa000000000001".to_owned(), "00aa000000000002".to_owned()],
                "sess-a",
                "cli-a",
                1000,
            )
            .expect("claim a");

        let caps = AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: true,
        };
        let low_budget = BlobPromptBudget::ACP_DEFAULT.with_total_inline_bytes(64 * 1024);
        let blocks = build_prompt_blocks_with_attachments(
            "nat-1",
            Some("sess-a"),
            "check",
            &["00aa000000000001".to_owned(), "00aa000000000002".to_owned()],
            Some(&blobs_dir),
            Some(&guard),
            caps,
            low_budget,
        )
        .expect("budget downgrade succeeds");
        assert_eq!(blocks.len(), 3);
        let parsed: Vec<Value> = blocks
            .iter()
            .map(|b| serde_json::from_str(b.get()).expect("json"))
            .collect();
        assert_eq!(parsed[1]["type"], "resource");
        assert_eq!(parsed[2]["type"], "resource_link");
        assert_eq!(parsed[2]["name"], "00aa000000000002");

        let mut mixed_bin = vec![b'a'; 5000];
        mixed_bin[4500] = 0xFF;
        mixed_bin[4501] = 0xFE;
        store
            .put_blob(
                "00cc000000000006",
                Some("sess-a"),
                "text/plain",
                &mixed_bin,
                None,
            )
            .expect("put mixed");
        assert!(
            blob_file_path(&blobs_dir, "00cc000000000006")
                .expect("p")
                .is_file()
        );
        let mixed_blocks = build_prompt_blocks_with_attachments(
            "nat-1",
            Some("sess-a"),
            "mix",
            &["00cc000000000006".to_owned()],
            Some(&blobs_dir),
            Some(&guard),
            caps,
            BlobPromptBudget::ACP_DEFAULT,
        )
        .expect("mixed binary fallback");
        let mixed_val: Value = serde_json::from_str(mixed_blocks[1].get()).expect("json");
        assert_eq!(mixed_val["type"], "resource_link");
        assert_eq!(mixed_val["mimeType"], "application/octet-stream");

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn acp_037_codex_inputs_inline_image_temp_local_image_and_active_payload_guards() {
        let (root, blobs_dir, store, guard) = open_test_guard_store("codex-inputs");
        let small_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        let mut large_png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
        large_png.resize(2048, b'Z');
        let text_payload = b"hello codex attachment";
        let svg_payload =
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

        for (id, mime, data) in [
            ("00aa000000000011", "image/png", &small_png[..]),
            ("00aa000000000012", "image/png", &large_png[..]),
            ("00aa000000000013", "text/plain", &text_payload[..]),
            ("00aa000000000014", "image/png", &svg_payload[..]),
        ] {
            store
                .stage_ephemeral_blob(id, "cli-a", mime, data, i64::MAX / 2)
                .expect("stage blob");
        }
        store
            .claim_for_session(
                &[
                    "00aa000000000011".to_owned(),
                    "00aa000000000012".to_owned(),
                    "00aa000000000013".to_owned(),
                    "00aa000000000014".to_owned(),
                ],
                "sess-a",
                "cli-a",
                1000,
            )
            .expect("claim blobs");

        let temp_dir = CodexAttachmentTempDir::for_blobs_dir(Some(&blobs_dir));
        let budget = BlobPromptBudget::CODEX_DEFAULT.with_total_inline_bytes(512);
        let built = build_codex_turn_inputs_with_attachments(
            "thr-1",
            Some("sess-a"),
            "inspect",
            &[
                "00aa000000000011".to_owned(),
                "00aa000000000012".to_owned(),
                "00aa000000000012".to_owned(),
                "00aa000000000013".to_owned(),
            ],
            Some(&blobs_dir),
            Some(&guard),
            &temp_dir,
            budget,
        )
        .expect("build codex inputs");
        let inputs = built.inputs;
        assert_eq!(built.staged_local_images.len(), 2);
        assert_eq!(inputs.len(), 5);
        let parsed: Vec<Value> = inputs
            .iter()
            .map(|item| serde_json::from_str(item.get()).expect("json"))
            .collect();
        assert_eq!(parsed[0]["type"], "text");
        assert_eq!(parsed[1]["type"], "image");
        assert!(
            parsed[1]["url"]
                .as_str()
                .is_some_and(|u| u.starts_with("data:image/png;base64,"))
        );
        assert_eq!(parsed[2]["type"], "localImage");
        assert_eq!(parsed[3]["type"], "localImage");
        let p2 = PathBuf::from(parsed[2]["path"].as_str().expect("path 2"));
        let p3 = PathBuf::from(parsed[3]["path"].as_str().expect("path 3"));
        assert!(p2.starts_with(codex_attachments_runtime_dir_for_data_dir(&root)));
        assert!(p3.starts_with(codex_attachments_runtime_dir_for_data_dir(&root)));
        assert_ne!(p2, p3);
        assert!(p2.is_file());
        assert!(p3.is_file());
        assert_eq!(p2.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(
            std::fs::metadata(&p2)
                .expect("meta")
                .permissions()
                .readonly()
        );
        assert_eq!(parsed[4]["type"], "text");
        assert!(
            parsed[4]["text"]
                .as_str()
                .is_some_and(|t| t.contains("hello codex attachment"))
        );

        // SVG 主动载荷绝不被当作 image 或 localImage 下发，并校验非 UTF-8/超预算拒绝及目录清理。
        assert_codex_attachment_safety_guards(&blobs_dir, &guard, &store, &temp_dir, &p2);

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn assert_codex_attachment_safety_guards(
        blobs_dir: &Path,
        guard: &TranscriptAttachmentGuard,
        store: &TranscriptStore,
        temp_dir: &CodexAttachmentTempDir,
        readonly_file: &Path,
    ) {
        let svg_built = build_codex_turn_inputs_with_attachments(
            "thr-1",
            Some("sess-a"),
            "check-svg",
            &["00aa000000000014".to_owned()],
            Some(blobs_dir),
            Some(guard),
            temp_dir,
            BlobPromptBudget::CODEX_DEFAULT,
        )
        .expect("svg downgraded safely to text");
        let svg_inputs = svg_built.inputs;
        assert!(svg_built.staged_local_images.is_empty());
        let svg_parsed: Value = serde_json::from_str(svg_inputs[1].get()).expect("svg json");
        assert_eq!(svg_parsed["type"], "text");
        assert_ne!(svg_parsed["type"], "image");
        assert_ne!(svg_parsed["type"], "localImage");

        store
            .put_blob(
                "00aa000000000015",
                Some("sess-a"),
                "application/octet-stream",
                &[0xFF, 0xFE, 0x00, 0x01, 0x02],
                None,
            )
            .expect("put binary");
        assert_eq!(
            build_codex_turn_inputs_with_attachments(
                "thr-1",
                Some("sess-a"),
                "bin",
                &["00aa000000000015".to_owned()],
                Some(blobs_dir),
                Some(guard),
                temp_dir,
                BlobPromptBudget::CODEX_DEFAULT,
            )
            .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            build_codex_turn_inputs_with_attachments(
                "thr-1",
                Some("sess-a"),
                "overtext",
                &["00aa000000000013".to_owned()],
                Some(blobs_dir),
                Some(guard),
                temp_dir,
                BlobPromptBudget::CODEX_DEFAULT.with_total_inline_bytes(4),
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );

        let dir_path = readonly_file
            .parent()
            .expect("temp dir parent")
            .to_path_buf();
        temp_dir.cleanup();
        assert!(!dir_path.exists());
    }

    #[tokio::test]
    async fn d11_runtime_codex_attachments_delayed_cleanup_and_orphan_sweep_isolation() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root_a = std::env::temp_dir().join(format!("auriga-d11-a-{nanos}"));
        let root_b = std::env::temp_dir().join(format!("auriga-d11-b-{nanos}"));
        let blobs_a = root_a.join("blobs");
        let db_a = root_a.join("transcript.db");
        std::fs::create_dir_all(&blobs_a).expect("blobs_a");

        let store_a = Arc::new(
            TranscriptStore::open(&db_a, &blobs_a, TranscriptStoreConfig::default())
                .expect("open store_a"),
        );
        let guard_a = TranscriptAttachmentGuard::new(Arc::clone(&store_a));
        let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
        png.resize(1024, b'K');
        store_a
            .stage_ephemeral_blob("00dd000000000001", "cli-a", "image/png", &png, i64::MAX / 2)
            .expect("stage");
        store_a
            .claim_for_session(&["00dd000000000001".to_owned()], "sess-a", "cli-a", 1000)
            .expect("claim");
        let blob_orig = blob_file_path(&blobs_a, "00dd000000000001").expect("orig path");
        assert!(blob_orig.is_file());

        // 1. 回合级延迟清理在缩时到期后解只读删副本，且绝不动 blobs 正本。
        let temp_dir_a = Arc::new(CodexAttachmentTempDir::for_data_dir(&root_a));
        let built = build_codex_turn_inputs_with_attachments(
            "thr-1",
            Some("sess-a"),
            "check",
            &["00dd000000000001".to_owned()],
            Some(&blobs_a),
            Some(&guard_a),
            &temp_dir_a,
            BlobPromptBudget::CODEX_DEFAULT.with_total_inline_bytes(128),
        )
        .expect("build inputs");
        assert_eq!(built.staged_local_images.len(), 1);
        let staged_file = built.staged_local_images[0].clone();
        assert!(staged_file.starts_with(codex_attachments_runtime_dir_for_data_dir(&root_a)));
        assert!(staged_file.is_file());
        assert!(
            std::fs::metadata(&staged_file)
                .expect("meta")
                .permissions()
                .readonly()
        );

        let cancel = CancellationToken::new();
        let handle = temp_dir_a
            .schedule_turn_files_cleanup(
                built.staged_local_images,
                Duration::from_millis(60),
                cancel,
            )
            .expect("cleanup task spawned");
        handle.await.expect("cleanup task join");
        assert!(!staged_file.exists(), "延迟清理到期后临时图必须被删除");
        assert!(blob_orig.is_file(), "延迟清理绝不能动 blobs 正本");

        // 2. 启动扫孤儿仅清空实例 A 的 runtime/codex-attachments/，绝不误删实例 B 或 A 的 blobs 正本。
        let att_a = codex_attachments_runtime_dir_for_data_dir(&root_a);
        let orphan_sub = att_a.join("s-dead-1");
        std::fs::create_dir_all(&orphan_sub).expect("orphan_sub");
        let orphan_file = orphan_sub.join("1-dead.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, perms).expect("set ro");

        let att_b = codex_attachments_runtime_dir_for_data_dir(&root_b);
        let live_b_sub = att_b.join("s-live-1");
        std::fs::create_dir_all(&live_b_sub).expect("live_b_sub");
        let live_b_file = live_b_sub.join("1-live.png");
        std::fs::write(&live_b_file, b"live-b").expect("write live_b");

        sweep_orphan_codex_attachments(&root_a);
        assert!(!orphan_file.exists());
        assert!(!orphan_sub.exists());
        assert!(blob_orig.is_file(), "扫孤儿绝不能动实例 A 的 blobs 正本");
        assert!(live_b_file.is_file(), "扫孤儿绝不能误删并发实例 B 的文件");

        let _ = store_a.shutdown();
        drop(temp_dir_a);
        let _ = std::fs::remove_dir_all(&root_a);
        let _ = std::fs::remove_dir_all(&root_b);
    }
}
