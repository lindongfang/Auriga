//! Codex `localImage` 私有读写临时目录构建、预算校验与旧版 `codex-attachments/` 兼容清扫。
//!
//! 统一复用 `kernel::attachments::StagedAttachmentManager` 与协议中立校验原语，
//! 仅保留旧版 `runtime/codex-attachments/` 残留目录的启动兼容清扫逻辑。

use std::path::{Path, PathBuf};

use crate::model::DriverError;

use auriga_harness_protocol::engines::{codex_app_server::input as codex_input, input};
use auriga_harness_protocol::{MAX_CODEX_LINE_BYTES, TurnStartParams, TurnSteerParams};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::value::RawValue;

use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, StagedAttachmentManager, read_bounded_inline_bytes,
    sweep_orphan_directory_contents, validate_and_open_claimed_attachment,
};

pub(super) fn start_params(thread_id: String, input: Vec<Box<RawValue>>) -> TurnStartParams {
    TurnStartParams {
        thread_id,
        input,
        cwd: None,
        effort: None,
        model: None,
        approval_policy: None,
        sandbox_policy: None,
        extra: std::collections::BTreeMap::new(),
    }
}

pub(super) fn steer_params(
    thread_id: String,
    expected_turn_id: String,
    input: Vec<Box<RawValue>>,
) -> TurnSteerParams {
    TurnSteerParams {
        thread_id,
        expected_turn_id,
        input,
        client_user_message_id: None,
        extra: std::collections::BTreeMap::new(),
    }
}

/// 宿主机 `<data_dir>/runtime/` 下旧版 Codex `localImage` 临时目录名（仅用于升级兼容清扫）。
pub const LEGACY_CODEX_ATTACHMENTS_RUNTIME_SUBDIR: &str = "codex-attachments";

/// 解析指定 `data_dir` 下旧版 Codex `localImage` 运行时临时根目录（仅用于兼容清扫与测试对照）。
#[must_use]
pub fn legacy_codex_attachments_runtime_dir_for_data_dir(data_dir: &Path) -> PathBuf {
    data_dir
        .join("runtime")
        .join(LEGACY_CODEX_ATTACHMENTS_RUNTIME_SUBDIR)
}

/// 在宿主机持有 `host.lock` 启动时兼容清空当前实例旧版 `<data_dir>/runtime/codex-attachments/` 遗留孤儿残渣。
///
/// 绝不跟随符号链接，绝不触碰 `blobs/` 正本或其他 `--data-dir` 并发实例目录。
pub fn sweep_legacy_orphan_codex_attachments(lock: &auriga_platform::lock::DirectoryLock) {
    sweep_orphan_directory_contents(lock, LEGACY_CODEX_ATTACHMENTS_RUNTIME_SUBDIR);
}

/// 构造 `turn/start` 或 `turn/steer` 所需的输入块与本回合新生成的受控临时图路径列表。
impl std::fmt::Debug for CodexTurnInputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodexTurnInputs")
            .field("input_count", &self.inputs.len())
            .field("staged_count", &self.staged_local_images.len())
            .finish()
    }
}
pub struct CodexTurnInputs {
    pub inputs: Vec<Box<RawValue>>,
    pub staged_local_images: Vec<PathBuf>,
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
    access_guard: &dyn AttachmentAccessGuard,
    temp_dir: &StagedAttachmentManager,
    single_inline_limit: u64,
    remaining_frame_budget: usize,
    staged_local_images: &mut Vec<PathBuf>,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<(Box<RawValue>, u64), DriverError> {
    let (_path, mut file, len, mime) =
        validate_and_open_claimed_attachment(root_session_id, blob_id, access_guard)?;

    if let Some(ext) = raster_image_ext(mime) {
        let inline_candidate = if len <= single_inline_limit {
            let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
            let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
            if est_b64 < remaining_frame_budget
                && let Some(bytes) = read_bounded_inline_bytes(&mut file, single_inline_limit)?
            {
                let encoded = BASE64_STANDARD.encode(&bytes);
                let item =
                    codex_input::image(mime, &encoded).map_err(|_| DriverError::InvalidRequest)?;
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
        let staged_path = temp_dir.stage_until(&mut file, blob_id, ext, stop)?;
        staged_local_images.push(staged_path.clone());
        let item = codex_input::local_image(&staged_path.to_string_lossy())
            .map_err(|_| DriverError::InvalidRequest)?;
        return Ok((item, 0));
    }

    if mime == "text/plain; charset=utf-8" {
        if len > single_inline_limit {
            return Err(DriverError::InvalidRequest);
        }
        let Some(bytes) = read_bounded_inline_bytes(&mut file, single_inline_limit)? else {
            return Err(DriverError::InvalidRequest);
        };
        let Ok(utf8_text) = std::str::from_utf8(&bytes) else {
            return Err(DriverError::CapabilityUnsupported);
        };
        let item = input::text(&format!("[附件 {blob_id}]\n{utf8_text}"))
            .map_err(|_| DriverError::InvalidRequest)?;
        if item.get().len() >= remaining_frame_budget {
            return Err(DriverError::InvalidRequest);
        }
        return Ok((item, len));
    }

    Err(DriverError::CapabilityUnsupported)
}

/// 校验附件归属并构造 Codex `turn/start` `input` 数组（预算内小图走 `image` Data URL，大图走受控临时 `localImage`）。
#[allow(clippy::too_many_arguments)]
/// # Errors
/// 附件读取失败或无法构造合法载荷时返回错误。
pub fn build_codex_turn_inputs_with_attachments(
    raw_thread_id: &str,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    access_guard: Option<&dyn AttachmentAccessGuard>,
    temp_dir: &StagedAttachmentManager,
    budget: BlobPromptBudget,
) -> Result<CodexTurnInputs, DriverError> {
    build_checked(
        raw_thread_id,
        None,
        root_session_id,
        text,
        attachment_blob_ids,
        access_guard,
        temp_dir,
        budget,
        &tokio_util::sync::CancellationToken::new(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_checked(
    raw_thread_id: &str,
    expected_turn_id: Option<&str>,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    access_guard: Option<&dyn AttachmentAccessGuard>,
    temp_dir: &StagedAttachmentManager,
    budget: BlobPromptBudget,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<CodexTurnInputs, DriverError> {
    let limit = budget.max_outgoing_frame_bytes.min(MAX_CODEX_LINE_BYTES);
    let first = input::text(text).map_err(|_| DriverError::InvalidRequest)?;
    // 附件分级时只计入已确定字段。回合设置由会话泵在真正发起时采样并复核。
    let (mut inputs, base_len) = if let Some(turn) = expected_turn_id {
        let params = steer_params(raw_thread_id.to_owned(), turn.to_owned(), vec![first]);
        let len = params.budgeted_frame_len(limit);
        (params.input, len)
    } else {
        let params = start_params(raw_thread_id.to_owned(), vec![first]);
        let len = params.budgeted_frame_len(limit);
        (params.input, len)
    };
    let base_len = base_len.map_err(|_| DriverError::InvalidRequest)?;
    if attachment_blob_ids.is_empty() {
        return Ok(CodexTurnInputs {
            inputs,
            staged_local_images: Vec::new(),
        });
    }

    let Some(access_guard) = access_guard else {
        return Err(DriverError::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(DriverError::InvalidRequest);
    };

    let mut remaining_frame_budget = limit - base_len;
    let mut remaining_inline_bytes = budget.max_total_inline_bytes;
    let mut staged_local_images = Vec::new();

    for blob_id in attachment_blob_ids {
        if stop.is_cancelled() {
            temp_dir.remove_staged_files(&staged_local_images);
            return Err(DriverError::InternalUnavailable);
        }
        let single_inline_limit = budget.max_single_inline_bytes.min(remaining_inline_bytes);
        let (item, consumed_inline_bytes) = match build_single_codex_attachment_item(
            root_session_id,
            blob_id,
            access_guard,
            temp_dir,
            single_inline_limit,
            remaining_frame_budget,
            &mut staged_local_images,
            stop,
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
            return Err(DriverError::InvalidRequest);
        }
        remaining_frame_budget -= needed;
        remaining_inline_bytes = remaining_inline_bytes.saturating_sub(consumed_inline_bytes);
        inputs.push(item);
    }

    verify_images(temp_dir, &staged_local_images, stop.is_cancelled())?;
    Ok(CodexTurnInputs {
        inputs,
        staged_local_images,
    })
}
fn verify_images(
    temp_dir: &StagedAttachmentManager,
    paths: &[std::path::PathBuf],
    cancelled: bool,
) -> Result<(), DriverError> {
    let delivery = if cancelled {
        Err(DriverError::InternalUnavailable)
    } else {
        temp_dir.verify_delivery(paths)
    };
    if delivery.is_err() {
        temp_dir.remove_staged_files(paths);
    }
    delivery
}
#[test]
fn changed_delivery_identity_reaches_consumer() {
    let base = &std::env::temp_dir().join(format!(
        "auri-verify-{}",
        auriga_platform::random::generate_host_boot_id().unwrap()
    ));
    std::fs::create_dir(base).unwrap();
    let mgr = StagedAttachmentManager::for_data_dir(base, "codex");
    let src = base.join("original");
    std::fs::write(&src, b"safe").unwrap();
    let path = mgr
        .stage_file(&mut std::fs::File::open(src).unwrap(), "image", "png")
        .unwrap();
    std::fs::rename(&path, path.with_extension("old")).unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    assert!(
        matches!(verify_images(&mgr,std::slice::from_ref(&path),false),Err(DriverError::Staging(f)) if f.kind==crate::api::Kind::Identity)
    );
    assert_eq!(std::fs::read(path).unwrap(), b"replacement");
    drop(mgr);
    std::fs::remove_dir_all(base).unwrap();
}
