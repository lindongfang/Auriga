//! WP1B 集成测试：`TRNS-022`（v5 Schema 迁移、高版本拒启与 CAS `df-` Diff Blob 统计）
//! 与 `TRNS-023`（单事务前缀裁剪回退、共享 `df-` / 会话附件保留与写盘失败上抛）。

#![allow(missing_docs)]

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use auriga_protocol::{
    DeltaMergeMode, FileDiffChangeKind, FileDiffEntry, FileDiffPayload, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind, TokenUsageBreakdownWire,
    TurnUsagePayload,
};
use auriga_transcript_store::{
    CURRENT_TRANSCRIPT_SCHEMA_VERSION, TranscriptDeltaEntry, TranscriptError, TranscriptStore,
    TranscriptStoreConfig, TurnPageDirection, blob_file_path, is_reserved_internal_blob_id,
};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    format!("{:x}", Sha256::digest(&bytes))
}

fn sha256_prefix32(bytes: &[u8]) -> String {
    let hex = format!("{:x}", Sha256::digest(bytes));
    hex[..32].to_owned()
}

fn seed_v4_db(db_path: &Path, gen_tok: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let legacy_delta = serde_json::json!({
        "itemKey": "t0:msg",
        "kind": "assistant_message",
        "turnIndex": 0,
        "isComplete": true,
        "textDelta": "legacy-v4-hello"
    });
    conn.execute_batch(&format!(
        "PRAGMA auto_vacuum = INCREMENTAL;
         CREATE TABLE transcript_sessions (
           root_session_id TEXT PRIMARY KEY,
           generation TEXT NOT NULL,
           last_event_seq INTEGER NOT NULL,
           has_write_gap INTEGER NOT NULL DEFAULT 0,
           updated_at_ms INTEGER NOT NULL
         );
         CREATE TABLE transcript_events (
           root_session_id TEXT NOT NULL,
           generation TEXT NOT NULL,
           anchor_seq INTEGER NOT NULL,
           event_seq INTEGER NOT NULL,
           turn_index INTEGER NOT NULL,
           item_kind TEXT NOT NULL,
           merge_mode TEXT NOT NULL,
           is_complete INTEGER NOT NULL DEFAULT 0,
           payload_json TEXT NOT NULL,
           approval_card_json TEXT,
           subagent_session_id TEXT NOT NULL DEFAULT '',
           delegation_json TEXT,
           payload_blob_id TEXT,
           payload_raw_bytes INTEGER NOT NULL DEFAULT 0,
           truncated_bytes INTEGER NOT NULL DEFAULT 0,
           extracted_blobs_json TEXT,
           compacted_at_ms INTEGER,
           PRIMARY KEY (root_session_id, generation, anchor_seq)
         );
         CREATE TABLE session_subagents (
           root_session_id TEXT NOT NULL,
           generation TEXT NOT NULL,
           delegation_id TEXT NOT NULL,
           subagent_session_id TEXT NOT NULL,
           parent_session_id TEXT NOT NULL,
           parent_anchor_seq INTEGER NOT NULL,
           parent_turn_index INTEGER NOT NULL,
           parent_tool_call_id TEXT,
           title TEXT NOT NULL,
           status TEXT NOT NULL,
           updated_at_ms INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, generation, delegation_id)
         );
         CREATE TABLE active_dirty_sessions (
           root_session_id TEXT PRIMARY KEY,
           marked_at_ms INTEGER NOT NULL
         );
         CREATE TABLE blobs (
           blob_id TEXT PRIMARY KEY,
           root_session_id TEXT,
           media_type TEXT NOT NULL,
           byte_len INTEGER NOT NULL,
           sha256_hex TEXT NOT NULL,
           is_ephemeral INTEGER NOT NULL DEFAULT 0,
           expires_at_ms INTEGER,
           created_at_ms INTEGER NOT NULL,
           owner_client_id TEXT,
           compression TEXT NOT NULL DEFAULT 'none',
           raw_byte_len INTEGER NOT NULL DEFAULT 0,
           storage_kind TEXT NOT NULL DEFAULT 'attachment'
         );
         CREATE TABLE session_blob_refs (
           root_session_id TEXT NOT NULL,
           blob_id TEXT NOT NULL,
           created_at_ms INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, blob_id)
         );
         INSERT INTO transcript_sessions VALUES ('s-v4', '{gen_tok}', 1, 0, 100);
         INSERT INTO transcript_events (
           root_session_id, generation, anchor_seq, event_seq, turn_index,
           item_kind, merge_mode, is_complete, payload_json
         ) VALUES ('s-v4', '{gen_tok}', 1, 1, 0, 'assistant_message', 'replace', 1, '{}');
         PRAGMA user_version = 4;",
        legacy_delta.to_string().replace('\'', "''")
    ))
    .unwrap_or_else(|e| panic!("seed_v4_db 失败：{e}"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_022_v5_schema_migration_diff_usage_roundtrip_and_df_blob_cas() {
    let root = unique_temp_dir("trns022");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));

    // 1. 验证 df- 前缀保留拦截 & v4 -> v5 单事务升级
    assert!(is_reserved_internal_blob_id(
        "df-0123456789abcdef0123456789abcdef"
    ));
    let v4_db = root.join("v4.db");
    let v4_blobs = root.join("v4_blobs");
    let gen_v4 = TimelineGeneration::new(0x2201, 1);
    seed_v4_db(&v4_db, &gen_v4.encode_token());

    let store = TranscriptStore::open(&v4_db, &v4_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("v4 -> v5 迁移失败：{e}"));
    assert_eq!(CURRENT_TRANSCRIPT_SCHEMA_VERSION, 7);
    assert!(matches!(
        store.stage_ephemeral_blob(
            "df-0123456789abcdef0123456789abcdef",
            "cli-1",
            "text/plain",
            b"bad",
            i64::MAX,
        ),
        Err(TranscriptError::InvalidBlobId)
    ));

    // 2. FileDiff 与 TurnUsage 写入、df- 跨会话共享 CAS 去重及 blobs_offloaded_text_bytes 统计
    let diff_raw = b"@@ -1,3 +1,4 @@\n+added-superset-line\n";
    let df_id = format!("df-{}", sha256_prefix32(diff_raw));
    let meta1 = store
        .put_session_readonly_blob(&df_id, "s-v4", "text/plain; charset=utf-8", diff_raw)
        .unwrap_or_else(|e| panic!("{e}"));
    let meta2 = store
        .put_session_readonly_blob(&df_id, "s-other", "text/plain; charset=utf-8", diff_raw)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(meta1.root_session_id, None);
    assert_eq!(meta1, meta2);
    assert!(!meta1.is_ephemeral);

    let stamp_diff = TimelineEventStamp::try_new_anchor(
        gen_v4,
        NonZeroU64::new(2).unwrap_or_else(|| unreachable!()),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let stamp_usage = TimelineEventStamp::try_new_anchor(
        gen_v4,
        NonZeroU64::new(3).unwrap_or_else(|| unreachable!()),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let diff_payload = FileDiffPayload {
        item_id: "item-1".to_owned(),
        files: vec![FileDiffEntry {
            path: "src/main.rs".to_owned(),
            kind: FileDiffChangeKind::Update,
            move_path: None,
            byte_len: u64::try_from(diff_raw.len()).unwrap_or(0),
            preview: "@@ -1,3 +1,4 @@".to_owned(),
            truncated: true,
            diff_blob_id: Some(df_id.clone()),
        }],
        total_raw_bytes: u64::try_from(diff_raw.len()).unwrap_or(0),
    };
    let usage_payload = TurnUsagePayload {
        last: TokenUsageBreakdownWire {
            input_tokens: 100,
            cached_input_tokens: 40,
            cache_write_input_tokens: 10,
            output_tokens: 50,
            reasoning_output_tokens: 12,
            total_tokens: 212,
        },
        total: TokenUsageBreakdownWire {
            input_tokens: 300,
            cached_input_tokens: 100,
            cache_write_input_tokens: 20,
            output_tokens: 140,
            reasoning_output_tokens: 30,
            total_tokens: 590,
        },
        model_context_window: Some(258_400),
    };
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-v4".to_owned(),
        stamp: stamp_diff,
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t1:diff:item-1".to_owned(),
            kind: TimelineItemKind::FileDiff,
            turn_index: 1,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: Some(diff_payload.clone()),
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    });
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-v4".to_owned(),
        stamp: stamp_usage,
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t1:usage".to_owned(),
            kind: TimelineItemKind::TurnUsage,
            turn_index: 1,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: Some(usage_payload),
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    });
    store
        .record_turn_anchor("s-v4", gen_v4, 1, "native-turn-1")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-v4")
        .unwrap_or_else(|e| panic!("{e}"));

    let page = store
        .query_turns_page(
            "s-v4",
            gen_v4,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.items.len(), 3);
    assert_eq!(page.items[1].file_diff, Some(diff_payload));
    assert_eq!(page.items[2].turn_usage, Some(usage_payload));
    assert_eq!(
        store
            .list_turn_anchors("s-v4", gen_v4)
            .unwrap_or_else(|e| panic!("{e}")),
        vec![(1, "native-turn-1".to_owned())]
    );

    let stats = store
        .storage_stats(&[], None, 1024)
        .unwrap_or_else(|e| panic!("{e}"));
    let segment_bytes:u32=Connection::open_with_flags(&v4_db,OpenFlags::SQLITE_OPEN_READ_ONLY).and_then(|db|db.query_row("SELECT b.byte_len FROM blobs b JOIN history_segments s USING(blob_id) WHERE s.field='diff_text' AND b.compression='zstd' AND b.storage_kind='offload_text'",[],|r|r.get(0))).unwrap_or_else(|e|panic!("{e}"));
    assert!(segment_bytes > 0);
    assert_eq!(
        stats.blobs_offloaded_text_bytes,
        u64::try_from(diff_raw.len()).unwrap_or(0) + u64::from(segment_bytes)
    );
    assert_eq!(stats.blobs_ephemeral_bytes, 0);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    // 3. v8 高版本纯只读零字节拒启
    let v7_dir = root.join("v7_dir");
    fs::create_dir_all(&v7_dir).unwrap_or_else(|e| panic!("{e}"));
    let v8_db = v7_dir.join("transcript.db");
    {
        let c = Connection::open(&v8_db).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch(
            "CREATE TABLE future_tbl (id INTEGER PRIMARY KEY); PRAGMA user_version = 8;",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    let sha_before = sha256_file(&v8_db);
    assert!(matches!(
        TranscriptStore::open(
            &v8_db,
            v7_dir.join("blobs"),
            TranscriptStoreConfig::default()
        ),
        Err(TranscriptError::IncompatibleNewerSchema {
            found: 8,
            supported: 7
        })
    ));
    assert_eq!(sha_before, sha256_file(&v8_db));

    // 只读核验 v4 迁移库 version 已为 7 且含 session_turn_anchors 表
    let ro = Connection::open_with_flags(&v4_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver: u32 = ro
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(ver, 7);
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_023_revert_session_turns_pruning_attachment_preservation_and_flush_error() {
    let root = unique_temp_dir("trns023");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let g1 = TimelineGeneration::new(0x2301, 1);
    let g2 = TimelineGeneration::new(0x2301, 2);

    // 准备一个用户上行附件 + 轮次 0 独占 Diff Blob + 轮次 1 共享/独占 Diff Blob
    store
        .stage_ephemeral_blob(
            "att0000000000000001",
            "cli-1",
            "text/plain",
            b"upload-file",
            i64::MAX,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .claim_for_session(&["att0000000000000001".to_owned()], "s-main", "cli-1", 1000)
        .unwrap_or_else(|e| panic!("{e}"));

    let t0_diff = b"t0-keep-diff-content";
    let t0_df = format!("df-{}", sha256_prefix32(t0_diff));
    store
        .put_session_readonly_blob(&t0_df, "s-main", "text/plain; charset=utf-8", t0_diff)
        .unwrap_or_else(|e| panic!("{e}"));

    let t1_excl_diff = b"t1-exclusive-pruned-diff";
    let t1_excl_df = format!("df-{}", sha256_prefix32(t1_excl_diff));
    store
        .put_session_readonly_blob(
            &t1_excl_df,
            "s-main",
            "text/plain; charset=utf-8",
            t1_excl_diff,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    let t1_shared_diff = b"t1-shared-across-sessions-diff";
    let t1_shared_df = format!("df-{}", sha256_prefix32(t1_shared_diff));
    store
        .put_session_readonly_blob(
            &t1_shared_df,
            "s-main",
            "text/plain; charset=utf-8",
            t1_shared_diff,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .put_session_readonly_blob(
            &t1_shared_df,
            "s-other",
            "text/plain; charset=utf-8",
            t1_shared_diff,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    store
        .mark_session_active("s-main")
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-main".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(
            g1,
            NonZeroU64::new(1).unwrap_or_else(|| unreachable!()),
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t0:diff".to_owned(),
            kind: TimelineItemKind::FileDiff,
            turn_index: 0,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: Some(FileDiffPayload {
                item_id: "turn-diff".to_owned(),
                files: vec![FileDiffEntry {
                    path: "a.rs".to_owned(),
                    kind: FileDiffChangeKind::Update,
                    move_path: None,
                    byte_len: u64::try_from(t0_diff.len()).unwrap_or(0),
                    preview: "t0".to_owned(),
                    truncated: true,
                    diff_blob_id: Some(t0_df.clone()),
                }],
                total_raw_bytes: u64::try_from(t0_diff.len()).unwrap_or(0),
            }),
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    });
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-main".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(
            g1,
            NonZeroU64::new(2).unwrap_or_else(|| unreachable!()),
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t1:diff".to_owned(),
            kind: TimelineItemKind::FileDiff,
            turn_index: 1,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: Some(FileDiffPayload {
                item_id: "turn-diff".to_owned(),
                files: vec![
                    FileDiffEntry {
                        path: "b.rs".to_owned(),
                        kind: FileDiffChangeKind::Add,
                        move_path: None,
                        byte_len: u64::try_from(t1_excl_diff.len()).unwrap_or(0),
                        preview: "b".to_owned(),
                        truncated: true,
                        diff_blob_id: Some(t1_excl_df.clone()),
                    },
                    FileDiffEntry {
                        path: "c.rs".to_owned(),
                        kind: FileDiffChangeKind::Update,
                        move_path: None,
                        byte_len: u64::try_from(t1_shared_diff.len()).unwrap_or(0),
                        preview: "c".to_owned(),
                        truncated: true,
                        diff_blob_id: Some(t1_shared_df.clone()),
                    },
                ],
                total_raw_bytes: 60,
            }),
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    });
    store
        .record_turn_anchor("s-main", g1, 0, "nat-0")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .record_turn_anchor("s-main", g1, 1, "nat-1")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-main")
        .unwrap_or_else(|e| panic!("{e}"));

    // 校验 flush_pending_keep_dirty 在模拟写失败时真实上抛错误且记录 gap_sessions
    store.inject_fail_next_write_for_test();
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-main".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(
            g1,
            NonZeroU64::new(3).unwrap_or_else(|| unreachable!()),
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t1:msg-fail".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 1,
            is_complete: false,
            text_delta: Some("will-fail".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    });
    assert!(store.flush_pending_keep_dirty("s-main").is_err());
    assert!(
        store
            .recovery_snapshot("s-main")
            .unwrap_or_else(|e| panic!("{e}"))
            .watermark
            .is_some_and(|w| w.has_write_gap)
    );

    // 执行 revert_session_turns 回退到 before_turn_index = 1（仅保留 turn 0）
    let report = store
        .revert_session_turns("s-main", g2, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report.last_event_seq, 1);
    assert_eq!(report.preserved_anchors, vec![(0, "nat-0".to_owned())]);

    // 校验内存 gap_sessions 与 active_dirty_sessions 已清理，代际推进为 g2
    let snap = store
        .recovery_snapshot("s-main")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!snap.is_dirty);
    let wm = snap.watermark.unwrap_or_else(|| panic!("应存在水位"));
    assert_eq!(wm.generation, g2);
    assert!(!wm.has_write_gap);
    assert_eq!(wm.last_event_seq, 1);

    // 独占被裁剪 df- 应已物理删除，共享 df-、轮次 0 df- 与上行附件均必须保留！
    assert!(
        !blob_file_path(&blobs_dir, &t1_excl_df)
            .unwrap_or_else(|e| panic!("{e}"))
            .exists()
    );
    assert!(
        blob_file_path(&blobs_dir, &t1_shared_df)
            .unwrap_or_else(|e| panic!("{e}"))
            .exists()
    );
    assert!(
        blob_file_path(&blobs_dir, &t0_df)
            .unwrap_or_else(|e| panic!("{e}"))
            .exists()
    );
    assert!(
        blob_file_path(&blobs_dir, "att0000000000000001")
            .unwrap_or_else(|e| panic!("{e}"))
            .exists()
    );
    assert!(
        store
            .is_claimed_session_attachment("s-main", "att0000000000000001")
            .unwrap_or(false)
    );

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn v5_to_v6_migration_and_created_at_ms_immutability_across_updates_and_revert() {
    let root = unique_temp_dir("trns_v6_ts");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    let db_path = root.join("v5_legacy.db");
    let blobs_dir = root.join("blobs");
    let g1 = TimelineGeneration::new(0x6001, 1);
    let g2 = TimelineGeneration::new(0x6001, 2);
    let g1_tok = g1.encode_token();

    // 1. 构造真实 v5 库（不含 created_at_ms 列）并写入历史旧消息
    {
        let conn = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        let legacy_payload = serde_json::to_string(&TimelineDelta {
            display: None,
            item_key: "legacy-user-0".to_owned(),
            kind: TimelineItemKind::UserPrompt,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("legacy v5 text".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        })
        .unwrap_or_default();
        conn.execute_batch(&format!(
            "CREATE TABLE transcript_sessions (
               root_session_id TEXT PRIMARY KEY,
               generation TEXT NOT NULL,
               last_event_seq INTEGER NOT NULL,
               has_write_gap INTEGER NOT NULL DEFAULT 0,
               updated_at_ms INTEGER NOT NULL
             );
             CREATE TABLE transcript_events (
               root_session_id TEXT NOT NULL,
               generation TEXT NOT NULL,
               anchor_seq INTEGER NOT NULL,
               event_seq INTEGER NOT NULL,
               turn_index INTEGER NOT NULL,
               item_kind TEXT NOT NULL,
               merge_mode TEXT NOT NULL,
               is_complete INTEGER NOT NULL DEFAULT 0,
               payload_json TEXT NOT NULL,
               approval_card_json TEXT,
               subagent_session_id TEXT NOT NULL DEFAULT '',
               delegation_json TEXT,
               payload_blob_id TEXT,
               payload_raw_bytes INTEGER NOT NULL DEFAULT 0,
               truncated_bytes INTEGER NOT NULL DEFAULT 0,
               extracted_blobs_json TEXT,
               compacted_at_ms INTEGER,
               file_diff_json TEXT,
               usage_json TEXT,
               PRIMARY KEY (root_session_id, generation, anchor_seq)
             );
             CREATE TABLE session_subagents (
               root_session_id TEXT NOT NULL,
               generation TEXT NOT NULL,
               delegation_id TEXT NOT NULL,
               subagent_session_id TEXT NOT NULL,
               parent_session_id TEXT NOT NULL,
               parent_anchor_seq INTEGER NOT NULL,
               parent_turn_index INTEGER NOT NULL,
               parent_tool_call_id TEXT,
               title TEXT NOT NULL,
               status TEXT NOT NULL,
               updated_at_ms INTEGER NOT NULL,
               PRIMARY KEY (root_session_id, generation, delegation_id)
             );
             CREATE TABLE active_dirty_sessions (
               root_session_id TEXT PRIMARY KEY,
               marked_at_ms INTEGER NOT NULL
             );
             CREATE TABLE blobs (
               blob_id TEXT PRIMARY KEY,
               root_session_id TEXT,
               media_type TEXT NOT NULL,
               byte_len INTEGER NOT NULL,
               sha256_hex TEXT NOT NULL,
               is_ephemeral INTEGER NOT NULL DEFAULT 0,
               expires_at_ms INTEGER,
               created_at_ms INTEGER NOT NULL,
               owner_client_id TEXT,
               compression TEXT NOT NULL DEFAULT 'none',
               raw_byte_len INTEGER NOT NULL DEFAULT 0,
               storage_kind TEXT NOT NULL DEFAULT 'attachment'
             );
             CREATE TABLE session_blob_refs (
               root_session_id TEXT NOT NULL,
               blob_id TEXT NOT NULL,
               created_at_ms INTEGER NOT NULL,
               PRIMARY KEY (root_session_id, blob_id)
             );
             CREATE TABLE session_turn_anchors (
               root_session_id TEXT NOT NULL,
               generation TEXT NOT NULL,
               turn_index INTEGER NOT NULL,
               native_turn_id TEXT NOT NULL,
               PRIMARY KEY (root_session_id, generation, turn_index)
             );
             INSERT INTO transcript_sessions VALUES ('s-ts', '{g1_tok}', 1, 0, 100);
             INSERT INTO transcript_events (
               root_session_id, generation, anchor_seq, event_seq, turn_index,
               item_kind, merge_mode, is_complete, payload_json
             ) VALUES ('s-ts', '{g1_tok}', 1, 1, 0, 'user_prompt', 'replace', 1, '{}');
             PRAGMA user_version = 5;",
            legacy_payload.replace('\'', "''")
        ))
        .unwrap_or_else(|e| panic!("seed_v5_db 失败：{e}"));
    }

    // 2. 打开迁移至 v6，确认旧消息 created_at_ms == None
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("v5 -> v6 迁移失败：{e}"));
    let page0 = store
        .query_turns_page("s-ts", g1, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page0.items.len(), 1);
    assert_eq!(page0.items[0].created_at_ms, None);

    // 3. 新增消息写入首次时间戳，跨批追加/替换（含 None 或不同时间戳）不得覆盖首次值
    let first_ts = 1_765_260_120_000_i64;
    let anchor2 = NonZeroU64::new(2).unwrap_or_else(|| unreachable!());
    let anchor3 = NonZeroU64::new(3).unwrap_or_else(|| unreachable!());
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-ts".to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(2).unwrap_or_else(|| unreachable!()),
            anchor2,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            display: None,
            item_key: "asst-0".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("hello".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: Some(first_ts),
        },
    });
    store
        .flush_pending_keep_dirty("s-ts")
        .unwrap_or_else(|e| panic!("{e}"));

    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-ts".to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(3).unwrap_or_else(|| unreachable!()),
            anchor2,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            display: None,
            item_key: "asst-0".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some(" world".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: Some(first_ts + 99_000),
        },
    });
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "s-ts".to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(4).unwrap_or_else(|| unreachable!()),
            anchor3,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "user-1".to_owned(),
            kind: TimelineItemKind::UserPrompt,
            turn_index: 1,
            is_complete: true,
            text_delta: Some("turn 1 will revert".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: Some(first_ts + 120_000),
        },
    });
    store
        .flush_pending_keep_dirty("s-ts")
        .unwrap_or_else(|e| panic!("{e}"));

    let page1 = store
        .query_turns_page("s-ts", g1, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page1.items.len(), 3);
    assert_eq!(page1.items[0].created_at_ms, None);
    assert_eq!(page1.items[1].created_at_ms, Some(first_ts));
    assert_eq!(page1.items[1].text, "hello world");
    assert_eq!(page1.items[2].created_at_ms, Some(first_ts + 120_000));

    // 4. revert_session_turns 切代际迁移前缀后，turn 0 的 created_at_ms 完整保留
    let _report = store
        .revert_session_turns("s-ts", g2, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    let page_g2 = store
        .query_turns_page("s-ts", g2, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_g2.items.len(), 2);
    assert_eq!(page_g2.items[0].created_at_ms, None);
    assert_eq!(page_g2.items[1].created_at_ms, Some(first_ts));

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn range_entry(g: TimelineGeneration, turn: u32, seq: u64) -> TranscriptDeltaEntry {
    TranscriptDeltaEntry {
        root_session_id: "root".into(),
        stamp: TimelineEventStamp::try_new_anchor(g, NonZeroU64::new(seq).expect("seq"))
            .expect("stamp"),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: format!("item-{seq}"),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: turn,
            is_complete: true,
            text_delta: Some("ok".into()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    }
}

#[test]
fn trns_032_four_ranges_and_child_root_turns_after_restart()
-> Result<(), Box<dyn std::error::Error>> {
    use auriga_protocol::{SubagentDelegationPayload, SubagentStatus};
    use auriga_transcript_store::store::FailureStage;
    for (turns, expected) in [
        (vec![2], false),
        (vec![1], true),
        (vec![1, 2], true),
        (vec![], true),
    ] {
        let dir = unique_temp_dir("auriga-trns032");
        let db = dir.join("t.db");
        let open =
            || TranscriptStore::open(&db, dir.join("blobs"), TranscriptStoreConfig::default());
        let store = open()?;
        let g = TimelineGeneration::new(10, 1);
        let next = TimelineGeneration::new(10, 2);
        for turn in 0..4 {
            store.append_delta(range_entry(g, turn, u64::from(turn) + 1))?;
            store.record_turn_anchor("root", g, turn, &format!("turn-{turn}"))?;
        }
        for (parent, child, seq, name) in [(1, 3, 5, "keep"), (2, 0, 7, "cut")] {
            let mut del = range_entry(g, parent, seq);
            del.delta.kind = TimelineItemKind::SubagentDelegation;
            del.delta.delegation = Some(SubagentDelegationPayload {
                delegation_id: format!("del-{seq}"),
                subagent_session_id: name.into(),
                parent_session_id: "root".into(),
                parent_tool_call_id: None,
                title: "child".into(),
                status: SubagentStatus::Completed,
            });
            store.append_delta(del)?;
            let mut sub = range_entry(g, child, seq + 1);
            sub.delta.subagent_session_id = Some(name.into());
            store.append_delta(sub)?;
        }
        store.flush_session_clean("root")?;
        if turns.is_empty() {
            store.note_unknown_gap("root", g.encode_token(), FailureStage::Recovery);
        }
        for (i, turn) in turns.into_iter().enumerate() {
            store
                .reserve_delta(range_entry(g, turn, 9 + i as u64))
                .reject();
            if i == 0 {
                store.flush_session_clean("root")?;
            }
        }
        let report = store.revert_session_turns("root", next, 2)?;
        assert_eq!(report.last_event_seq, 6);
        assert_eq!(report.preserved_anchors.len(), 2);
        let check = |s: &TranscriptStore| -> Result<(), TranscriptError> {
            let wm = s.recovery_snapshot("root")?.watermark.expect("watermark");
            assert_eq!(
                (wm.generation, wm.next_turn_index, wm.has_write_gap),
                (next, 2, expected)
            );
            let page = s.query_turns_page_scoped(
                "root",
                next,
                Some("keep"),
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )?;
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.items[0].turn_index, 3);
            assert!(
                s.query_turns_page_scoped(
                    "root",
                    next,
                    Some("cut"),
                    TurnPageDirection::ForwardFromFirst,
                    None,
                    10
                )?
                .items
                .is_empty()
            );
            Ok(())
        };
        check(&store)?;
        store.shutdown()?;
        drop(store);
        let again = open()?;
        check(&again)?;
        again.shutdown()?;
        drop(again);
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

// IMB-022。仅合成库的延迟外键在 COMMIT 阶段拒绝新代。单独核对旧页和恢复凭据。
fn check_imb_prefix(
    store: &TranscriptStore,
    generation: TimelineGeneration,
    turns: u32,
    has_gap: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = store.recovery_snapshot("root")?;
    assert!(!state.is_dirty);
    let wm = state.watermark.expect("root watermark");
    assert_eq!(wm.generation, generation);
    assert_eq!(wm.last_event_seq, u64::from(turns));
    assert_eq!(wm.next_turn_index, turns);
    assert_eq!(wm.has_write_gap, has_gap);
    let page = store.query_turns_page(
        "root",
        generation,
        TurnPageDirection::ForwardFromFirst,
        None,
        10,
    )?;
    assert_eq!(u32::try_from(page.items.len())?, turns);
    for (turn, item) in (0..turns).zip(page.items) {
        assert_eq!(item.turn_index, turn);
        assert_eq!(item.anchor_seq, u64::from(turn) + 1);
        assert_eq!(item.event_seq, item.anchor_seq);
        assert_eq!(item.generation, generation);
        assert_eq!(item.item_key, format!("item-{}", item.anchor_seq));
        assert_eq!(item.text, "ok");
    }
    let db = Connection::open_with_flags(store.db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    for (table, expected) in [
        ("transcript_events", turns),
        ("session_turn_anchors", turns),
        ("gap_ranges", u32::from(has_gap)),
    ] {
        let (count, correct): (u32, u32) = db.query_row(
            &format!("SELECT count(*), count(*) FILTER (WHERE generation = ?1) FROM {table}"),
            [generation.encode_token()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!((count, correct), (expected, expected));
    }
    Ok(())
}

#[test]
fn imb_022_deferred_revert_commit_failure_keeps_prefix_and_gap()
-> Result<(), Box<dyn std::error::Error>> {
    for (missing, retained) in [(1, true), (2, false)] {
        let dir = unique_temp_dir("auriga-imb022");
        fs::create_dir(&dir)?;
        let db = dir.join("t.db");
        let open =
            || TranscriptStore::open(&db, dir.join("blobs"), TranscriptStoreConfig::default());
        let store = open()?;
        let old = TimelineGeneration::new(22, 1);
        let new = TimelineGeneration::new(22, 2);
        for turn in 0..4 {
            store.append_delta(range_entry(old, turn, u64::from(turn) + 1))?;
            store.record_turn_anchor("root", old, turn, &format!("turn-{turn}"))?;
        }
        store.reserve_delta(range_entry(old, missing, 5)).reject();
        store.flush_session_clean("root")?;
        let failure = store.write_failure("root").expect("gap before revert");
        assert_eq!(failure.seq, (5, 5));
        assert_eq!(failure.turns, Some((missing, missing)));
        check_imb_prefix(&store, old, 4, true)?;
        let fault = Connection::open(&db)?;
        fault.execute_batch(
            "CREATE TABLE imb_parent (id INTEGER PRIMARY KEY);
             CREATE TABLE imb_pending (id INTEGER REFERENCES imb_parent(id)
                 DEFERRABLE INITIALLY DEFERRED);
             CREATE TRIGGER imb_fault AFTER UPDATE OF generation ON transcript_sessions
             WHEN OLD.root_session_id = 'root' AND OLD.generation <> NEW.generation
             BEGIN INSERT INTO imb_pending VALUES (1); END;",
        )?;
        assert!(matches!(
            store.revert_session_turns("root", new, 2),
            Err(TranscriptError::Sqlite {
                source: rusqlite::Error::SqliteFailure(err, _),
                ..
            }) if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
        ));
        assert_eq!(store.write_failure("root"), Some(failure));
        check_imb_prefix(&store, old, 4, true)?;
        let rows: u32 = fault.query_row("SELECT count(*) FROM imb_pending", [], |r| r.get(0))?;
        assert_eq!(rows, 0);
        fault.execute_batch(
            "DROP TRIGGER imb_fault; DROP TABLE imb_pending; DROP TABLE imb_parent;",
        )?;
        drop(fault);
        store.shutdown()?;
        drop(store);

        let again = open()?;
        check_imb_prefix(&again, old, 4, true)?;
        let report = again.revert_session_turns("root", new, 2)?;
        assert_eq!(report.last_event_seq, 2);
        assert_eq!(
            report.preserved_anchors,
            [(0, "turn-0".to_owned()), (1, "turn-1".to_owned())]
        );
        check_imb_prefix(&again, new, 2, retained)?;
        again.shutdown()?;
        drop(again);
        let final_store = open()?;
        check_imb_prefix(&final_store, new, 2, retained)?;
        final_store.shutdown()?;
        drop(final_store);
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}
