//! 节点持有附件归属及物理文件访问权限。
use super::kernel::attachments::AttachmentAccessGuard;
use auriga_harness_api::DriverError as ContractErrorCategory;
use auriga_platform::open_readonly_share_delete;
use auriga_transcript_store::{TranscriptStore, blob_file_path, validate_blob_id};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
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

    fn open(
        &self,
        root: &str,
        id: &str,
    ) -> Result<(PathBuf, std::fs::File, u64, &'static str), ContractErrorCategory> {
        validate_and_open_claimed_attachment(root, id, self.store.blobs_dir(), self)
    }
}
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

#[cfg(test)]
mod kernel_tests {
    use super::super::kernel::attachments::read_bounded_inline_bytes;
    use super::*;
    use auriga_transcript_store::TranscriptStoreConfig;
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
}
#[cfg(test)]
mod acp_tests {
    use super::super::{
        drivers::acp::dialect::build_prompt_blocks_with_attachments,
        kernel::attachments::BlobPromptBudget,
    };
    use super::*;
    use auriga_harness_protocol::AcpPromptCapabilities;
    use auriga_transcript_store::{TranscriptStoreConfig, blob_file_path};
    use serde_json::Value;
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
        let (root, _blobs_dir, store, guard) = open_test_guard_store("own");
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
}

#[cfg(test)]
mod codex_tests {
    use super::super::drivers::codex::attachments::*;
    use super::super::kernel::attachments::{BlobPromptBudget, StagedAttachmentManager};
    use super::*;
    use auriga_harness_protocol::MAX_CODEX_LINE_BYTES;
    #[cfg(test)]
    fn codex_default_budget() -> BlobPromptBudget {
        BlobPromptBudget::for_max_line_bytes(MAX_CODEX_LINE_BYTES)
    }
    use std::sync::Arc;
    use std::time::Duration;

    use auriga_transcript_store::{TranscriptStore, TranscriptStoreConfig, blob_file_path};
    use serde_json::Value;

    use crate::harness_adapter::kernel::attachments::{
        StagedAttachmentCleanup, staged_attachments_dir_for_harness,
        sweep_orphan_staged_attachments_for_harness,
    };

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
        let (root, _blobs_dir, store, guard) = open_test_guard_store("codex-inputs");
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

        let temp_dir = StagedAttachmentManager::for_staging_base(Some(&root), "codex");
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
        let physical_root = auriga_platform::paths::canonicalize_workspace_path(&root)
            .expect("physical staging root");
        assert!(p2.starts_with(staged_attachments_dir_for_harness(&physical_root, "codex")));
        assert!(p3.starts_with(staged_attachments_dir_for_harness(&physical_root, "codex")));
        assert_ne!(p2, p3);
        assert!(p2.is_file());
        assert!(p3.is_file());
        assert_eq!(p2.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(
            !std::fs::metadata(&p2)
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
        assert_codex_attachment_safety_guards(&guard, &store, &temp_dir, &p2);

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn assert_codex_attachment_safety_guards(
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

    fn sweep_locked(root: &std::path::Path) {
        let lock = auriga_platform::lock::DirectoryLock::try_acquire_scoped(
            &root.join("host.lock"),
            None,
            auriga_harness_runtime::harness_adapter::drivers::startup_scopes().unwrap(),
        )
        .unwrap();
        sweep_orphan_staged_attachments_for_harness(&lock, "codex");
        sweep_legacy_orphan_codex_attachments(&lock);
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
            Some(&guard_a),
            cleanup.manager(),
            codex_default_budget().with_total_inline_bytes(128),
        )
        .expect("build inputs");
        assert_eq!(built.staged_local_images.len(), 1);
        let staged_file = built.staged_local_images[0].clone();
        let physical_root = auriga_platform::paths::canonicalize_workspace_path(&root_a)
            .expect("physical staging root");
        assert!(
            staged_file.starts_with(staged_attachments_dir_for_harness(&physical_root, "codex"))
        );
        assert!(
            !std::fs::metadata(&staged_file)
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
        let orphan_sub = att_a.join("s-321-1-456");
        std::fs::create_dir_all(&orphan_sub).expect("orphan_sub");
        let orphan_file = orphan_sub.join("1-dead.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, perms).expect("set ro");

        let legacy_att_a = legacy_codex_attachments_runtime_dir_for_data_dir(&root_a);
        let legacy_orphan_sub = legacy_att_a.join("s-321-2-456");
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

        sweep_locked(&root_a);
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
