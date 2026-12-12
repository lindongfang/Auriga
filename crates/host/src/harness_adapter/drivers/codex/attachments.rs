//! Codex `localImage` 只读临时目录构建、预算校验与旧版 `codex-attachments/` 兼容清扫。
//!
//! 统一复用 `kernel::attachments::StagedAttachmentManager` 与协议中立校验原语，
//! 仅保留旧版 `runtime/codex-attachments/` 残留目录的启动兼容清扫逻辑。

use std::path::{Path, PathBuf};

use auriga_contract::ContractErrorCategory;
#[cfg(test)]
use auriga_harness_driver::MAX_CODEX_LINE_BYTES;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::value::RawValue;

use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, StagedAttachmentManager, build_text_prompt_block,
    read_bounded_inline_bytes, sweep_orphan_directory_contents, to_raw_value_block,
    validate_and_open_claimed_attachment,
};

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

/// 宿主机 `<data_dir>/runtime/` 下旧版 Codex `localImage` 临时目录名（仅用于升级兼容清扫）。
pub(crate) const LEGACY_CODEX_ATTACHMENTS_RUNTIME_SUBDIR: &str = "codex-attachments";

/// 解析指定 `data_dir` 下旧版 Codex `localImage` 运行时临时根目录（仅用于兼容清扫与测试对照）。
#[must_use]
pub(crate) fn legacy_codex_attachments_runtime_dir_for_data_dir(data_dir: &Path) -> PathBuf {
    data_dir
        .join("runtime")
        .join(LEGACY_CODEX_ATTACHMENTS_RUNTIME_SUBDIR)
}

/// 在宿主机持有 `host.lock` 启动时兼容清空当前实例旧版 `<data_dir>/runtime/codex-attachments/` 遗留孤儿残渣。
///
/// 绝不跟随符号链接，绝不触碰 `blobs/` 正本或其他 `--data-dir` 并发实例目录。
pub(crate) fn sweep_legacy_orphan_codex_attachments(data_dir: &Path) {
    let runtime_dir = data_dir.join("runtime");
    if std::fs::symlink_metadata(&runtime_dir).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return;
    }
    sweep_orphan_directory_contents(&legacy_codex_attachments_runtime_dir_for_data_dir(data_dir));
}

/// 构造 `turn/start` 或 `turn/steer` 所需的输入块与本回合新生成的受控临时图路径列表。
#[derive(Debug)]
pub(crate) struct CodexTurnInputs {
    pub inputs: Vec<Box<RawValue>>,
    pub staged_local_images: Vec<PathBuf>,
}

#[cfg(test)]
fn codex_default_budget() -> BlobPromptBudget {
    BlobPromptBudget::for_max_line_bytes(MAX_CODEX_LINE_BYTES)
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
    temp_dir: &StagedAttachmentManager,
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
        let staged_path = temp_dir.stage_readonly_file(&mut file, blob_id, ext)?;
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
    temp_dir: &StagedAttachmentManager,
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use auriga_transcript::{TranscriptStore, TranscriptStoreConfig, blob_file_path};
    use serde_json::Value;

    use crate::harness_adapter::kernel::attachments::{
        StagedAttachmentCleanup, TranscriptAttachmentGuard, staged_attachments_dir_for_harness,
        sweep_orphan_staged_attachments,
    };

    use super::*;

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

        let temp_dir = StagedAttachmentManager::for_blobs_dir(Some(&blobs_dir), "codex");
        let budget = codex_default_budget().with_total_inline_bytes(512);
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
        assert!(p2.starts_with(staged_attachments_dir_for_harness(&root, "codex")));
        assert!(p3.starts_with(staged_attachments_dir_for_harness(&root, "codex")));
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
        temp_dir: &StagedAttachmentManager,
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
            codex_default_budget(),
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
                codex_default_budget(),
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
                codex_default_budget().with_total_inline_bytes(4),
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
        let cleanup = StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_data_dir(&root_a, "codex"),
            Duration::from_millis(60),
        );
        let built = build_codex_turn_inputs_with_attachments(
            "thr-1",
            Some("sess-a"),
            "check",
            &["00dd000000000001".to_owned()],
            Some(&blobs_a),
            Some(&guard_a),
            cleanup.manager(),
            codex_default_budget().with_total_inline_bytes(128),
        )
        .expect("build inputs");
        assert_eq!(built.staged_local_images.len(), 1);
        let staged_file = built.staged_local_images[0].clone();
        assert!(staged_file.starts_with(staged_attachments_dir_for_harness(&root_a, "codex")));
        assert!(staged_file.is_file());
        assert!(
            std::fs::metadata(&staged_file)
                .expect("meta")
                .permissions()
                .readonly()
        );

        cleanup.schedule_turn(built.staged_local_images);
        tokio::time::timeout(Duration::from_secs(3), async {
            while staged_file.exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("deferred cleanup");
        cleanup.shutdown().await;
        assert!(!staged_file.exists(), "延迟清理到期后临时图必须被删除");
        assert!(blob_orig.is_file(), "延迟清理绝不能动 blobs 正本");

        // 2. 启动扫孤儿清空实例 A 的新版 staged-attachments/ 与旧版 codex-attachments/，绝不误删实例 B 或 A 的 blobs 正本。
        let att_a = staged_attachments_dir_for_harness(&root_a, "codex");
        let orphan_sub = att_a.join("s-dead-1");
        std::fs::create_dir_all(&orphan_sub).expect("orphan_sub");
        let orphan_file = orphan_sub.join("1-dead.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, perms).expect("set ro");

        let legacy_att_a = legacy_codex_attachments_runtime_dir_for_data_dir(&root_a);
        let legacy_orphan_sub = legacy_att_a.join("s-legacy-dead-1");
        std::fs::create_dir_all(&legacy_orphan_sub).expect("legacy_orphan_sub");
        let legacy_orphan_file = legacy_orphan_sub.join("1-legacy.png");
        std::fs::write(&legacy_orphan_file, b"legacy-orphan").expect("write legacy orphan");
        let mut legacy_perms = std::fs::metadata(&legacy_orphan_file)
            .expect("legacy meta")
            .permissions();
        legacy_perms.set_readonly(true);
        std::fs::set_permissions(&legacy_orphan_file, legacy_perms).expect("set legacy ro");

        let att_b = staged_attachments_dir_for_harness(&root_b, "codex");
        let live_b_sub = att_b.join("s-live-1");
        std::fs::create_dir_all(&live_b_sub).expect("live_b_sub");
        let live_b_file = live_b_sub.join("1-live.png");
        std::fs::write(&live_b_file, b"live-b").expect("write live_b");

        let legacy_att_b = legacy_codex_attachments_runtime_dir_for_data_dir(&root_b);
        let legacy_live_b_sub = legacy_att_b.join("s-legacy-live-1");
        std::fs::create_dir_all(&legacy_live_b_sub).expect("legacy_live_b_sub");
        let legacy_live_b_file = legacy_live_b_sub.join("1-legacy-live.png");
        std::fs::write(&legacy_live_b_file, b"legacy-live-b").expect("write legacy live_b");

        sweep_orphan_staged_attachments(&root_a);
        sweep_legacy_orphan_codex_attachments(&root_a);
        assert!(!orphan_file.exists());
        assert!(!orphan_sub.exists());
        assert!(!legacy_orphan_file.exists());
        assert!(!legacy_orphan_sub.exists());
        assert!(blob_orig.is_file(), "扫孤儿绝不能动实例 A 的 blobs 正本");
        assert!(live_b_file.is_file(), "扫孤儿绝不能误删并发实例 B 的文件");
        assert!(
            legacy_live_b_file.is_file(),
            "旧版兼容清扫绝不能误删并发实例 B 的旧版目录文件"
        );

        let _ = store_a.shutdown();
        let _ = std::fs::remove_dir_all(&root_a);
        let _ = std::fs::remove_dir_all(&root_b);
    }
}
