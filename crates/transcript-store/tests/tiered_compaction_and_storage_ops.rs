//! `auriga-transcript-store` 分级冷态折叠与只读存储账单集成测试（覆盖 `TRNS-019`~`TRNS-021`）。

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::time::Duration;

use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, DeltaMergeMode, PermissionOptionWire,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    COLD_COMPACT_MARKER, COMPACT_PREVIEW_MAX_BYTES, CURRENT_TRANSCRIPT_SCHEMA_VERSION,
    ColdCompactionRequest, DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES, TranscriptDeltaEntry,
    TranscriptError, TranscriptStorageStats, TranscriptStore, TranscriptStoreConfig,
    TurnPageDirection, blob_file_path,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    std::env::temp_dir().join(format!(
        "auriga-tiered-{label}-{}-{id:x}",
        std::process::id()
    ))
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("读取文件失败：{e}"));
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    format!("{:x}", hasher.finalize())
}

fn table_columns(conn: &Connection, table: &str) -> BTreeSet<String> {
    let sql = format!("PRAGMA table_info({table});");
    let mut stmt = conn.prepare(&sql).unwrap_or_else(|e| panic!("{e}"));
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap_or_else(|e| panic!("{e}"));
    rows.map(|r| r.unwrap_or_else(|e| panic!("{e}"))).collect()
}

fn make_stamp(gen_val: TimelineGeneration, seq: u64, anchor: u64) -> TimelineEventStamp {
    let seq_nz = NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN);
    let anchor_nz = NonZeroU64::new(anchor).unwrap_or(NonZeroU64::MIN);
    if seq == anchor {
        TimelineEventStamp::try_new_anchor(gen_val, seq_nz)
    } else {
        TimelineEventStamp::try_in_place_update(gen_val, seq_nz, anchor_nz)
    }
    .unwrap_or_else(|e| panic!("构造定序戳失败：{e}"))
}

fn make_entry(
    sid: &str,
    stamp: TimelineEventStamp,
    turn_index: u32,
    kind: TimelineItemKind,
    merge_mode: DeltaMergeMode,
    text: &str,
) -> TranscriptDeltaEntry {
    TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp,
        merge_mode,
        delta: TimelineDelta {
            display: None,
            item_key: format!("item-{}-{}-{}", sid, stamp.anchor_seq().get(), turn_index),
            kind,
            turn_index,
            is_complete: true,
            text_delta: Some(text.to_owned()),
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

fn seed_v1_db(db_path: &Path, gen_token: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let delta_json = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v1-item".to_owned(),
        kind: TimelineItemKind::AssistantMessage,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("v1-legacy-message".to_owned()),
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
    conn.execute_batch(
        "CREATE TABLE transcript_sessions (
           root_session_id TEXT PRIMARY KEY,
           generation      TEXT NOT NULL,
           last_event_seq  INTEGER NOT NULL,
           has_write_gap   INTEGER NOT NULL DEFAULT 0,
           updated_at_ms   INTEGER NOT NULL
         );
         CREATE TABLE transcript_events (
           root_session_id TEXT NOT NULL,
           generation      TEXT NOT NULL,
           anchor_seq      INTEGER NOT NULL,
           event_seq       INTEGER NOT NULL,
           turn_index      INTEGER NOT NULL,
           item_kind       TEXT NOT NULL,
           merge_mode      TEXT NOT NULL,
           is_complete     INTEGER NOT NULL DEFAULT 0,
           payload_json    TEXT NOT NULL,
           PRIMARY KEY (root_session_id, generation, anchor_seq)
         );
         CREATE TABLE active_dirty_sessions (
           root_session_id TEXT PRIMARY KEY,
           marked_at_ms    INTEGER NOT NULL
         );
         CREATE TABLE blobs (
           blob_id         TEXT PRIMARY KEY,
           root_session_id TEXT,
           media_type      TEXT NOT NULL,
           byte_len        INTEGER NOT NULL,
           sha256_hex      TEXT NOT NULL,
           is_ephemeral    INTEGER NOT NULL DEFAULT 0,
           expires_at_ms   INTEGER,
           created_at_ms   INTEGER NOT NULL
         );
         PRAGMA user_version = 1;",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_sessions VALUES ('s-v1', ?1, 3, 0, 1000)",
        rusqlite::params![gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_events VALUES ('s-v1', ?1, 3, 3, 0, 'assistant_message', 'append', 1, ?2)",
        rusqlite::params![gen_token, delta_json],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO blobs VALUES ('v1persist0123456789', 's-v1', 'image/png', 256, 'abcd1234', 0, NULL, 1005)",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

fn seed_v2_db(db_path: &Path, gen_token: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let sub_delta = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v2-sub".to_owned(),
        kind: TimelineItemKind::ToolCall,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("v2-tool-output".to_owned()),
        subagent_session_id: Some("sub-v2".to_owned()),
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
    conn.execute_batch(
        "CREATE TABLE transcript_sessions (
           root_session_id TEXT PRIMARY KEY,
           generation      TEXT NOT NULL,
           last_event_seq  INTEGER NOT NULL,
           has_write_gap   INTEGER NOT NULL DEFAULT 0,
           updated_at_ms   INTEGER NOT NULL
         );
         CREATE TABLE transcript_events (
           root_session_id     TEXT NOT NULL,
           generation          TEXT NOT NULL,
           anchor_seq          INTEGER NOT NULL,
           event_seq           INTEGER NOT NULL,
           turn_index          INTEGER NOT NULL,
           item_kind           TEXT NOT NULL,
           merge_mode          TEXT NOT NULL,
           is_complete         INTEGER NOT NULL DEFAULT 0,
           payload_json        TEXT NOT NULL,
           approval_card_json  TEXT,
           subagent_session_id TEXT NOT NULL DEFAULT '',
           delegation_json     TEXT,
           PRIMARY KEY (root_session_id, generation, anchor_seq)
         );
         CREATE TABLE session_subagents (
           root_session_id     TEXT NOT NULL,
           generation          TEXT NOT NULL,
           delegation_id       TEXT NOT NULL,
           subagent_session_id TEXT NOT NULL,
           parent_session_id   TEXT NOT NULL,
           parent_anchor_seq   INTEGER NOT NULL,
           parent_turn_index   INTEGER NOT NULL,
           parent_tool_call_id TEXT,
           title               TEXT NOT NULL,
           status              TEXT NOT NULL,
           updated_at_ms       INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, generation, delegation_id)
         );
         CREATE TABLE active_dirty_sessions (
           root_session_id TEXT PRIMARY KEY,
           marked_at_ms    INTEGER NOT NULL
         );
         CREATE TABLE blobs (
           blob_id         TEXT PRIMARY KEY,
           root_session_id TEXT,
           media_type      TEXT NOT NULL,
           byte_len        INTEGER NOT NULL,
           sha256_hex      TEXT NOT NULL,
           is_ephemeral    INTEGER NOT NULL DEFAULT 0,
           expires_at_ms   INTEGER,
           created_at_ms   INTEGER NOT NULL,
           owner_client_id TEXT
         );
         PRAGMA user_version = 2;",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_sessions VALUES ('s-v2', ?1, 4, 0, 2000)",
        rusqlite::params![gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_events (root_session_id, generation, anchor_seq, event_seq, turn_index, item_kind, merge_mode, is_complete, payload_json, subagent_session_id)
         VALUES ('s-v2', ?1, 4, 4, 0, 'tool_call', 'append', 1, ?2, 'sub-v2')",
        rusqlite::params![gen_token, sub_delta],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO session_subagents VALUES ('s-v2', ?1, 'del-v2', 'sub-v2', 's-v2', 1, 0, NULL, 'v2-worker', 'completed', 2001)",
        rusqlite::params![gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

#[allow(clippy::too_many_lines)]
fn seed_v3_db(db_path: &Path, gen_token: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let delta = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v3-tool".to_owned(),
        kind: TimelineItemKind::ToolCall,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("v3-compact-preview".to_owned()),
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
    conn.execute_batch(
        "CREATE TABLE transcript_sessions (
           root_session_id TEXT PRIMARY KEY,
           generation      TEXT NOT NULL,
           last_event_seq  INTEGER NOT NULL,
           has_write_gap   INTEGER NOT NULL DEFAULT 0,
           updated_at_ms   INTEGER NOT NULL
         );
         CREATE TABLE transcript_events (
           root_session_id      TEXT NOT NULL,
           generation           TEXT NOT NULL,
           anchor_seq           INTEGER NOT NULL,
           event_seq            INTEGER NOT NULL,
           turn_index           INTEGER NOT NULL,
           item_kind            TEXT NOT NULL,
           merge_mode           TEXT NOT NULL,
           is_complete          INTEGER NOT NULL DEFAULT 0,
           payload_json         TEXT NOT NULL,
           approval_card_json   TEXT,
           subagent_session_id  TEXT NOT NULL DEFAULT '',
           delegation_json      TEXT,
           payload_blob_id      TEXT,
           payload_raw_bytes    INTEGER NOT NULL DEFAULT 0,
           truncated_bytes      INTEGER NOT NULL DEFAULT 0,
           extracted_blobs_json TEXT,
           PRIMARY KEY (root_session_id, generation, anchor_seq)
         );
         CREATE TABLE session_subagents (
           root_session_id     TEXT NOT NULL,
           generation          TEXT NOT NULL,
           delegation_id       TEXT NOT NULL,
           subagent_session_id TEXT NOT NULL,
           parent_session_id   TEXT NOT NULL,
           parent_anchor_seq   INTEGER NOT NULL,
           parent_turn_index   INTEGER NOT NULL,
           parent_tool_call_id TEXT,
           title               TEXT NOT NULL,
           status              TEXT NOT NULL,
           updated_at_ms       INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, generation, delegation_id)
         );
         CREATE TABLE active_dirty_sessions (
           root_session_id TEXT PRIMARY KEY,
           marked_at_ms    INTEGER NOT NULL
         );
         CREATE TABLE blobs (
           blob_id         TEXT PRIMARY KEY,
           root_session_id TEXT,
           media_type      TEXT NOT NULL,
           byte_len        INTEGER NOT NULL,
           sha256_hex      TEXT NOT NULL,
           is_ephemeral    INTEGER NOT NULL DEFAULT 0,
           expires_at_ms   INTEGER,
           created_at_ms   INTEGER NOT NULL,
           owner_client_id TEXT,
           compression     TEXT NOT NULL DEFAULT 'none',
           raw_byte_len    INTEGER NOT NULL DEFAULT 0,
           storage_kind    TEXT NOT NULL DEFAULT 'attachment'
         );
         CREATE TABLE session_blob_refs (
           root_session_id TEXT NOT NULL,
           blob_id         TEXT NOT NULL,
           created_at_ms   INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, blob_id)
         );
         PRAGMA user_version = 3;",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_sessions VALUES ('s-v3', ?1, 8, 0, 3000)",
        rusqlite::params![gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_events (root_session_id, generation, anchor_seq, event_seq, turn_index, item_kind, merge_mode, is_complete, payload_json, payload_blob_id, payload_raw_bytes, extracted_blobs_json)
         VALUES ('s-v3', ?1, 8, 8, 0, 'tool_call', 'append', 1, ?2, 'tz-0123456789abcdef0123456789abcdef', 4096, '[]')",
        rusqlite::params![gen_token, delta],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO session_subagents VALUES ('s-v3', ?1, 'del-v3', 'sub-v3', 's-v3', 1, 0, NULL, 'v3-worker', 'completed', 3001)",
        rusqlite::params![gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO blobs VALUES ('tz-0123456789abcdef0123456789abcdef', NULL, 'text/plain; charset=utf-8', 512, 'deadbeef', 0, NULL, 3002, NULL, 'zstd', 4096, 'offload_text')",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO session_blob_refs VALUES ('s-v3', 'tz-0123456789abcdef0123456789abcdef', 3002)",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_019_v4_fresh_v1_v2_v3_migrations_and_newer_schema_readonly_protection() {
    let root = unique_temp_dir("trns019");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));

    // 1. 全新 v4 建库验证
    let fresh_db = root.join("fresh_v4.db");
    let fresh_blobs = root.join("fresh_v4_blobs");
    let store = TranscriptStore::open(&fresh_db, &fresh_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("全新 v4 建库失败：{e}"));
    let gen_fresh = TimelineGeneration::new(0x1900, 1);
    store
        .append_delta(make_entry(
            "s-fresh",
            make_stamp(gen_fresh, 9, 9),
            0,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            "fresh-v4-upstream-stamped",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-fresh")
        .unwrap_or_else(|e| panic!("{e}"));
    let page = store
        .query_turns_page(
            "s-fresh",
            gen_fresh,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].generation, gen_fresh);
    assert_eq!(page.items[0].event_seq, 9);
    assert_eq!(page.items[0].compacted_at_ms, None);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    {
        let ro = Connection::open_with_flags(&fresh_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let auto_vacuum: i64 = ro
            .query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))
            .unwrap_or(-1);
        let journal_mode: String = ro
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .unwrap_or_default();
        let user_ver: u32 = ro
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or(0);
        assert_eq!(auto_vacuum, 2);
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        assert_eq!(user_ver, 7);
        assert_eq!(CURRENT_TRANSCRIPT_SCHEMA_VERSION, 7);
        assert!(table_columns(&ro, "transcript_events").contains("compacted_at_ms"));
        let has_idx: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_transcript_events_compacted'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        assert_eq!(has_idx, 1);
    }

    // 2. v1 / v2 / v3 -> v4 单事务无损迁移验证
    let gen_v1 = TimelineGeneration::new(0x1901, 1);
    let v1_db = root.join("v1.db");
    seed_v1_db(&v1_db, &gen_v1.encode_token());
    let s1 = TranscriptStore::open(
        &v1_db,
        root.join("v1_blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap_or_else(|e| panic!("v1 -> v4 迁移失败：{e}"));
    let p1 = s1
        .query_turns_page(
            "s-v1",
            gen_v1,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p1.items[0].text, "v1-legacy-message");
    assert_eq!(p1.items[0].compacted_at_ms, None);
    s1.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let gen_v2 = TimelineGeneration::new(0x1902, 1);
    let v2_db = root.join("v2.db");
    seed_v2_db(&v2_db, &gen_v2.encode_token());
    let s2 = TranscriptStore::open(
        &v2_db,
        root.join("v2_blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap_or_else(|e| panic!("v2 -> v4 迁移失败：{e}"));
    let subs2 = s2
        .list_subagents("s-v2", gen_v2, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(subs2.len(), 1);
    assert!(subs2[0].has_history);
    s2.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let gen_v3 = TimelineGeneration::new(0x1903, 1);
    let v3_db = root.join("v3.db");
    seed_v3_db(&v3_db, &gen_v3.encode_token());
    let s3 = TranscriptStore::open(
        &v3_db,
        root.join("v3_blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap_or_else(|e| panic!("v3 -> v4 迁移失败：{e}"));
    let p3 = s3
        .query_turns_page(
            "s-v3",
            gen_v3,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p3.items[0].payload_raw_bytes, 4096);
    assert_eq!(p3.items[0].compacted_at_ms, None);
    assert_eq!(
        p3.items[0].payload_blob_id.as_deref(),
        Some("tz-0123456789abcdef0123456789abcdef")
    );
    s3.shutdown().unwrap_or_else(|e| panic!("{e}"));
    // 幂等二次重开
    TranscriptStore::open(
        &v3_db,
        root.join("v3_blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .shutdown()
    .unwrap_or_else(|e| panic!("{e}"));
    {
        let ro3 = Connection::open_with_flags(&v3_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let ver3: u32 = ro3
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or(0);
        assert_eq!(ver3, 7);
        assert!(table_columns(&ro3, "transcript_events").contains("compacted_at_ms"));
        let ref_cnt: i64 = ro3
            .query_row("SELECT COUNT(*) FROM session_blob_refs", [], |r| r.get(0))
            .unwrap_or(0);
        assert_eq!(ref_cnt, 1);
    }

    // 3. user_version > 7 纯只读零字节拒启（覆盖 8 与 99）
    for newer_ver in [8_u32, 99_u32] {
        let newer_dir = root.join(format!("newer_v{newer_ver}"));
        fs::create_dir_all(&newer_dir).unwrap_or_else(|e| panic!("{e}"));
        let newer_db = newer_dir.join("transcript.db");
        {
            let c = Connection::open(&newer_db).unwrap_or_else(|e| panic!("{e}"));
            c.execute_batch(&format!(
                "CREATE TABLE keep_v{newer_ver} (id INTEGER PRIMARY KEY, val TEXT);
                 INSERT INTO keep_v{newer_ver} VALUES (1, 'precious-v{newer_ver}');
                 PRAGMA user_version = {newer_ver};"
            ))
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let before_sha = sha256_file(&newer_db);
        let before_mtime = fs::metadata(&newer_db)
            .and_then(|m| m.modified())
            .unwrap_or_else(|e| panic!("{e}"));

        let open_err = TranscriptStore::open(
            &newer_db,
            newer_dir.join("blobs"),
            TranscriptStoreConfig::default(),
        )
        .err()
        .unwrap_or_else(|| panic!("v{newer_ver} 打开必须拒绝"));
        assert!(matches!(
            open_err,
            TranscriptError::IncompatibleNewerSchema {
                found,
                supported: 7
            } if found == newer_ver
        ));

        let stats_err = TranscriptStore::query_storage_stats_readonly(&newer_dir, &[], None, 1024)
            .err()
            .unwrap_or_else(|| panic!("v{newer_ver} 只读统计必须拒绝"));
        assert!(matches!(
            stats_err,
            TranscriptError::IncompatibleNewerSchema {
                found,
                supported: 7
            } if found == newer_ver
        ));

        let after_sha = sha256_file(&newer_db);
        let after_mtime = fs::metadata(&newer_db)
            .and_then(|m| m.modified())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(before_sha, after_sha);
        assert_eq!(before_mtime, after_mtime);
        assert!(
            !newer_dir.join("transcript.db-wal").exists()
                && !newer_dir.join("transcript.db-shm").exists()
        );
    }

    // 4. 静态守卫：crates/transcript-store/src/ 生产代码禁止出现 prepare_cached
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let transcript_src = manifest_dir.join("src");
    for entry in fs::read_dir(&transcript_src).unwrap_or_else(|e| panic!("{e}")) {
        let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let content = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
            let prod = content.split("#[cfg(test)]").next().unwrap_or(&content);
            assert!(
                !prod.contains("prepare_cached"),
                "生产源码禁止使用 prepare_cached：{}",
                path.display()
            );
        }
    }

    let _ = fs::remove_dir_all(&root);
}

#[allow(clippy::too_many_lines)]
fn seed_trns020_inline_and_offload_dataset(
    db_path: &Path,
    blobs_dir: &Path,
    gen_arch: TimelineGeneration,
    gen_open: TimelineGeneration,
    gen_active: TimelineGeneration,
    gen_dirty: TimelineGeneration,
) -> (String, String, String, String) {
    // 先使用高 inline_offload_threshold_bytes 写入纯行内 > 1024B 的过程条目与 L0 核心条目。
    let store_inline = TranscriptStore::open(
        db_path,
        blobs_dir,
        TranscriptStoreConfig {
            inline_offload_threshold_bytes: 32_768,
            max_item_persist_bytes: 65_536,
            inline_media_min_bytes: 64,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));

    // L0 核心条目（全部 > 1024 B，必须绝对豁免）
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 1, 1),
            0,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            &format!("L0-PROMPT-{}", "U".repeat(1500)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 2, 2),
            0,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &format!("L0-ASSISTANT-{}", "A".repeat(1500)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut del_l0 = make_entry(
        "sess-arch-1",
        make_stamp(gen_arch, 3, 3),
        0,
        TimelineItemKind::SubagentDelegation,
        DeltaMergeMode::Append,
        &format!("L0-DELEGATION-{}", "D".repeat(1500)),
    );
    del_l0.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: "del-arch".to_owned(),
        subagent_session_id: "sub-arch-meta".to_owned(),
        parent_session_id: "sess-arch-1".to_owned(),
        parent_tool_call_id: None,
        title: "arch-sub".to_owned(),
        status: SubagentStatus::Completed,
    });
    store_inline
        .append_delta(del_l0)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut appr_l0 = make_entry(
        "sess-arch-1",
        make_stamp(gen_arch, 4, 4),
        0,
        TimelineItemKind::ApprovalCard,
        DeltaMergeMode::Append,
        &format!("L0-APPROVAL-{}", "P".repeat(1500)),
    );
    appr_l0.delta.approval_card = Some(ApprovalCardPayload {
        approval_id: "appr-arch".to_owned(),
        tool_call_id: "tc-arch".to_owned(),
        tool_name: "shell.exec".to_owned(),
        status: ApprovalCardStatus::Pending,
        selected_option_id: None,
        subagent_session_id: None,
        options: vec![PermissionOptionWire {
            option_id: "allow".to_owned(),
            option_id_raw_json: "\"allow\"".to_owned(),
            label: Some("Allow".to_owned()),
            kind: Some("allow_once".to_owned()),
            raw_json: r#"{"optionId":"allow"}"#.to_owned(),
        }],
    });
    store_inline
        .append_delta(appr_l0)
        .unwrap_or_else(|e| panic!("{e}"));

    // 内联重型过程条目（ToolCall / ReasoningBlock / Unknown）及短 ToolCall (< 1024 B)
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 5, 5),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            // 留下原文索引后，折叠前的行内展示也要足够大，才能测到整页回收。24 KB 仍低于 32 KiB 门槛。
            &format!("INLINE-TOOL-HEAD-{}", "中🦀文".repeat(2400)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 6, 6),
            1,
            TimelineItemKind::ReasoningBlock,
            DeltaMergeMode::Append,
            &format!("INLINE-REASON-HEAD-{}", "R".repeat(1600)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 7, 7),
            1,
            TimelineItemKind::Unknown,
            DeltaMergeMode::Append,
            &format!("INLINE-UNKNOWN-HEAD-{}", "K".repeat(1600)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 8, 8),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            "SHORT-TOOL-KEEP-ME",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    // cm-* 内联光栅图 + 超 1024 B 行内正文（确保 cm-* 绝对豁免且不混淆独享 tz-* 计数）
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0x55_u8; 96]].concat();
    let png_b64 = STANDARD.encode(&png);
    store_inline
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 9, 9),
            2,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!(
                "IMG-TOOL: data:image/png;base64,{png_b64} {}",
                "M".repeat(1800)
            ),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline
        .flush_session_clean("sess-arch-1")
        .unwrap_or_else(|e| panic!("{e}"));
    store_inline.shutdown().unwrap_or_else(|e| panic!("{e}"));

    // 再以 inline_offload_threshold_bytes = 512 打开写入 tz-* 外置、附件及三类子代理。
    let store = TranscriptStore::open(
        db_path,
        blobs_dir,
        TranscriptStoreConfig {
            inline_offload_threshold_bytes: 512,
            max_item_persist_bytes: 65_536,
            inline_media_min_bytes: 64,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));

    // 独享外置 tz-only-1 与共享外置 tz-shared
    store
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 10, 10),
            2,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!("TZ-ONLY-HEAD-{}", "Z".repeat(2400)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let shared_text = format!("SHARED-TZ-CONTENT-{}", "S".repeat(2200));
    store
        .append_delta(make_entry(
            "sess-arch-1",
            make_stamp(gen_arch, 11, 11),
            2,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &shared_text,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "sess-active-ref",
            make_stamp(gen_active, 1, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &shared_text,
        ))
        .unwrap_or_else(|e| panic!("{e}"));

    // 上行持久附件
    let attach_id = "att0123456789abcdef0123456789abc";
    store
        .stage_ephemeral_blob(
            attach_id,
            "cli-arch",
            "application/octet-stream",
            b"user-attachment-keep",
            i64::MAX / 2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .claim_for_session(&[attach_id.to_owned()], "sess-arch-1", "cli-arch", 1000)
        .unwrap_or_else(|e| panic!("{e}"));

    // 未归档根会话 sess-open-sub 下的三类子代理（sub-done / sub-fresh / sub-running）
    for (seq, del_id, sub_id, status) in [
        (1_u64, "del-sub-done", "sub-done", SubagentStatus::Completed),
        (
            2_u64,
            "del-sub-fresh",
            "sub-fresh",
            SubagentStatus::Cancelled,
        ),
        (3_u64, "del-sub-run", "sub-running", SubagentStatus::Running),
    ] {
        let mut d = make_entry(
            "sess-open-sub",
            make_stamp(gen_open, seq, seq),
            0,
            TimelineItemKind::SubagentDelegation,
            DeltaMergeMode::Append,
            &format!("delegate-{sub_id}"),
        );
        d.delta.delegation = Some(SubagentDelegationPayload {
            delegation_id: del_id.to_owned(),
            subagent_session_id: sub_id.to_owned(),
            parent_session_id: "sess-open-sub".to_owned(),
            parent_tool_call_id: None,
            title: sub_id.to_owned(),
            status,
        });
        store.append_delta(d).unwrap_or_else(|e| panic!("{e}"));
    }

    let mut sub_done_tool = make_entry(
        "sess-open-sub",
        make_stamp(gen_open, 4, 4),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &format!("SUB-DONE-TZ-{}", "Q".repeat(2000)),
    );
    sub_done_tool.delta.subagent_session_id = Some("sub-done".to_owned());
    store
        .append_delta(sub_done_tool)
        .unwrap_or_else(|e| panic!("{e}"));

    let mut sub_done_l0 = make_entry(
        "sess-open-sub",
        make_stamp(gen_open, 5, 5),
        0,
        TimelineItemKind::AssistantMessage,
        DeltaMergeMode::Append,
        &format!("SUB-DONE-L0-{}", "L".repeat(1600)),
    );
    sub_done_l0.delta.subagent_session_id = Some("sub-done".to_owned());
    store
        .append_delta(sub_done_l0)
        .unwrap_or_else(|e| panic!("{e}"));

    let mut sub_fresh_tool = make_entry(
        "sess-open-sub",
        make_stamp(gen_open, 6, 6),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &format!("SUB-FRESH-TZ-{}", "F".repeat(2000)),
    );
    sub_fresh_tool.delta.subagent_session_id = Some("sub-fresh".to_owned());
    store
        .append_delta(sub_fresh_tool)
        .unwrap_or_else(|e| panic!("{e}"));

    let mut sub_run_tool = make_entry(
        "sess-open-sub",
        make_stamp(gen_open, 7, 7),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &format!("SUB-RUN-TZ-{}", "N".repeat(2000)),
    );
    sub_run_tool.delta.subagent_session_id = Some("sub-running".to_owned());
    store
        .append_delta(sub_run_tool)
        .unwrap_or_else(|e| panic!("{e}"));

    // 活跃脏态已归档会话 sess-arch-dirty
    store
        .mark_session_active("sess-arch-dirty")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "sess-arch-dirty",
            make_stamp(gen_dirty, 1, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!("DIRTY-SESSION-TZ-{}", "W".repeat(2000)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("sess-arch-dirty")
        .unwrap_or_else(|e| panic!("{e}"));

    // 预造 freelist 空闲页（写入大临时会话再硬删）
    let gen_seed = TimelineGeneration::new(0x2099, 1);
    for idx in 1_u64..=20 {
        store
            .append_delta(make_entry(
                "sess-freelist-seed",
                make_stamp(gen_seed, idx, idx),
                u32::try_from(idx - 1).unwrap_or(0),
                TimelineItemKind::UserPrompt,
                DeltaMergeMode::Append,
                &"V".repeat(8000),
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_session_clean("sess-freelist-seed")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .delete_session_hard("sess-freelist-seed")
        .unwrap_or_else(|e| panic!("{e}"));

    store
        .flush_session_clean("sess-arch-1")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-active-ref")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-open-sub")
        .unwrap_or_else(|e| panic!("{e}"));

    let arch_page = store
        .query_turns_page(
            "sess-arch-1",
            gen_arch,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let cm_id = arch_page.items[8].extracted_blobs[0].blob_id.clone();
    let tz_only_1 = arch_page.items[9]
        .payload_blob_id
        .clone()
        .expect("应有 tz-only-1");
    let tz_shared = arch_page.items[10]
        .payload_blob_id
        .clone()
        .expect("应有 tz-shared");

    let sub_page = store
        .query_turns_page_scoped(
            "sess-open-sub",
            gen_open,
            Some("sub-done"),
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let tz_only_sub = sub_page.items[0]
        .payload_blob_id
        .clone()
        .expect("应有 tz-only-sub");

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    (cm_id, tz_only_1, tz_shared, tz_only_sub)
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_020_cold_compaction_exempts_l0_skips_dirty_cleans_exclusive_tz_and_is_idempotent() {
    let root = unique_temp_dir("trns020");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let gen_arch = TimelineGeneration::new(0x2001, 1);
    let gen_open = TimelineGeneration::new(0x2002, 1);
    let gen_active = TimelineGeneration::new(0x2003, 1);
    let gen_dirty = TimelineGeneration::new(0x2004, 1);
    let gen_buf = TimelineGeneration::new(0x2005, 1);

    let (cm_id, tz_only_1, tz_shared, tz_only_sub) = seed_trns020_inline_and_offload_dataset(
        &db_path, &blobs_dir, gen_arch, gen_open, gen_active, gen_dirty,
    );

    // 重新打开以短/长 flush_window 精确控制时间戳与内存批缓冲 sess-arch-buffered
    let cutoff_ms = 1_700_000_100_000_i64;
    {
        let rw = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        rw.execute(
            "UPDATE session_subagents SET updated_at_ms = ?1 WHERE subagent_session_id = 'sub-done'",
            rusqlite::params![cutoff_ms - 10_000],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        rw.execute(
            "UPDATE session_subagents SET updated_at_ms = ?1 WHERE subagent_session_id = 'sub-fresh'",
            rusqlite::params![cutoff_ms + 10_000],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        rw.execute(
            "UPDATE session_subagents SET updated_at_ms = ?1 WHERE subagent_session_id = 'sub-running'",
            rusqlite::params![cutoff_ms - 10_000],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    let store = TranscriptStore::open(
        &db_path,
        &blobs_dir,
        TranscriptStoreConfig {
            flush_window: Duration::from_secs(30),
            inline_offload_threshold_bytes: 512,
            max_item_persist_bytes: 65_536,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));

    // 重新标记 sess-arch-dirty 为活跃脏表态（必须在 append_delta sess-arch-buffered 之前，避免 MarkActive 刷空批次）。
    store
        .mark_session_active("sess-arch-dirty")
        .unwrap_or_else(|e| panic!("{e}"));

    // 预写入一条仅存在于内存待刷批次中的 sess-arch-buffered
    store
        .append_delta(make_entry(
            "sess-arch-buffered",
            make_stamp(gen_buf, 1, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!("BUFFERED-{}", "B".repeat(1600)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));

    let first_now_ms = 1_700_000_200_000_i64;
    let req = ColdCompactionRequest {
        archived_session_ids: vec![
            "sess-arch-1".to_owned(),
            "sess-arch-dirty".to_owned(),
            "sess-arch-buffered".to_owned(),
        ],
        subagent_cutoff_ms: Some(cutoff_ms),
        min_inline_bytes: DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES,
        max_vacuum_pages: 64,
        now_ms: first_now_ms,
    };

    let rep1 = store
        .compact_cold_history(req.clone())
        .unwrap_or_else(|e| panic!("首次冷态折叠失败：{e}"));
    assert!(rep1.skipped_active_sessions >= 2);
    assert_eq!(rep1.compacted_sessions, 2); // sess-arch-1 与 sess-open-sub
    assert_eq!(rep1.compacted_subagents, 1); // sub-done
    assert_eq!(rep1.compacted_items, 6); // 2 inline + img tool + tz_only_1 + tz_shared + sub_done_tool
    assert_eq!(rep1.freed_blob_files, 2); // tz_only_1 + tz_only_sub
    assert!(rep1.freed_blob_bytes > 0);
    assert!(rep1.freed_logical_bytes > 0);
    assert!(rep1.vacuum_reclaimed_pages > 0 && rep1.vacuum_reclaimed_pages <= 64);

    // 物理文件验证：独享 tz-* 删除，共享 tz-shared、cm-* 与附件保留
    assert!(!blob_file_path(&blobs_dir, &tz_only_1).unwrap().exists());
    assert!(!blob_file_path(&blobs_dir, &tz_only_sub).unwrap().exists());
    assert!(blob_file_path(&blobs_dir, &tz_shared).unwrap().exists());
    assert!(blob_file_path(&blobs_dir, &cm_id).unwrap().exists());
    assert!(
        blob_file_path(&blobs_dir, "att0123456789abcdef0123456789abc")
            .unwrap()
            .exists()
    );

    // 重复执行必须严格幂等
    let rep2 = store
        .compact_cold_history(ColdCompactionRequest {
            now_ms: first_now_ms + 99_999,
            ..req
        })
        .unwrap_or_else(|e| panic!("第二次冷态折叠失败：{e}"));
    assert_eq!(rep2.compacted_items, 0);
    assert_eq!(rep2.compacted_sessions, 0);
    assert_eq!(rep2.compacted_subagents, 0);
    assert_eq!(rep2.freed_logical_bytes, 0);
    assert_eq!(rep2.freed_blob_bytes, 0);
    assert_eq!(rep2.freed_blob_files, 0);
    assert_eq!(rep2.vacuum_reclaimed_pages, 0);
    assert!(rep2.skipped_active_sessions >= 2);

    // 分页只读读取验证
    let page_arch = store
        .query_turns_page_scoped(
            "sess-arch-1",
            gen_arch,
            None,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // L0 核心条目 100% 未折叠
    for idx in 0..4 {
        assert_eq!(page_arch.items[idx].compacted_at_ms, None);
        assert!(page_arch.items[idx].text.len() > 1400);
    }
    // 短 ToolCall 未折叠
    assert_eq!(page_arch.items[7].text, "SHORT-TOOL-KEEP-ME");
    assert_eq!(page_arch.items[7].compacted_at_ms, None);
    // 重型过程条目已折叠为含标记的紧凑预览且保留原始字节统计与 first_now_ms
    assert_eq!(page_arch.items[5].compacted_at_ms, None);
    assert_eq!(
        page_arch.items[5].text,
        format!("INLINE-REASON-HEAD-{}", "R".repeat(1600))
    );
    for idx in [4_usize, 6, 8, 9, 10] {
        let item = &page_arch.items[idx];
        assert_eq!(item.compacted_at_ms, Some(first_now_ms));
        assert!(item.payload_raw_bytes > 1024);
        assert!(item.payload_blob_id.is_none());
        assert!(item.text.len() <= COMPACT_PREVIEW_MAX_BYTES);
        assert!(item.text.contains(COLD_COMPACT_MARKER));
    }
    assert_eq!(page_arch.items[8].extracted_blobs.len(), 1);

    let page_sub_done = store
        .query_turns_page_scoped(
            "sess-open-sub",
            gen_open,
            Some("sub-done"),
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_sub_done.items[0].compacted_at_ms, Some(first_now_ms));
    assert!(page_sub_done.items[0].text.contains(COLD_COMPACT_MARKER));
    assert_eq!(page_sub_done.items[1].compacted_at_ms, None);
    assert!(page_sub_done.items[1].text.starts_with("SUB-DONE-L0-"));

    // 未超期与运行中子代理未折叠
    for sub_id in ["sub-fresh", "sub-running"] {
        let p = store
            .query_turns_page_scoped(
                "sess-open-sub",
                gen_open,
                Some(sub_id),
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p.items[0].compacted_at_ms, None);
    }

    // 对照会话共享 tz-shared 仍能无损还原原文
    let page_active = store
        .query_turns_page(
            "sess-active-ref",
            gen_active,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(page_active.items[0].text.starts_with("SHARED-TZ-CONTENT-"));
    assert!(page_active.items[0].text.len() > 2200);
    assert_eq!(page_active.items[0].compacted_at_ms, None);

    // 活跃脏会话未折叠
    let page_dirty = store
        .query_turns_page(
            "sess-arch-dirty",
            gen_dirty,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_dirty.items[0].compacted_at_ms, None);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_021_readonly_storage_stats_empty_dir_and_exact_page_blob_breakdown() {
    let root = unique_temp_dir("trns021");
    let empty_dir = root.join("empty");
    fs::create_dir_all(&empty_dir).unwrap_or_else(|e| panic!("{e}"));

    // 1. 空目录零副作用与全零统计
    let empty_stats = TranscriptStore::query_storage_stats_readonly(&empty_dir, &[], None, 1024)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(empty_stats, TranscriptStorageStats::default());
    assert_eq!(
        fs::read_dir(&empty_dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .count(),
        0
    );

    // 2. 高版本库只读统计拒启且零改写
    let newer_dir = root.join("newer_v7");
    fs::create_dir_all(&newer_dir).unwrap_or_else(|e| panic!("{e}"));
    let newer_db = newer_dir.join("transcript.db");
    {
        let c = Connection::open(&newer_db).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY); PRAGMA user_version = 8;")
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let before_sha = sha256_file(&newer_db);
    assert!(matches!(
        TranscriptStore::query_storage_stats_readonly(&newer_dir, &[], None, 1024),
        Err(TranscriptError::IncompatibleNewerSchema {
            found: 8,
            supported: 7
        })
    ));
    assert_eq!(before_sha, sha256_file(&newer_db));
    assert!(!newer_dir.join("transcript.db-wal").exists());

    // 3. 真实复杂快照库统计与 Freelist 精准拆解
    let data_dir = root.join("real");
    let db_path = data_dir.join("transcript.db");
    let blobs_dir = data_dir.join("blobs");
    let store = TranscriptStore::open(
        &db_path,
        &blobs_dir,
        TranscriptStoreConfig {
            inline_offload_threshold_bytes: 512,
            max_item_persist_bytes: 65_536,
            inline_media_min_bytes: 64,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let gen_a = TimelineGeneration::new(0x2101, 1);
    let gen_b = TimelineGeneration::new(0x2102, 1);
    let gen_del = TimelineGeneration::new(0x2103, 1);

    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0x77_u8; 80]].concat();
    let png_b64 = STANDARD.encode(&png);
    // 已归档根会话（含 1 条待折叠与 1 条先折叠的条目）
    store
        .append_delta(make_entry(
            "arch-pre",
            make_stamp(gen_a, 1, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!("PRE-COMPACT-{}", "C".repeat(1600)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("arch-pre")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .compact_cold_history(ColdCompactionRequest {
            archived_session_ids: vec!["arch-pre".to_owned()],
            subagent_cutoff_ms: None,
            min_inline_bytes: 1024,
            max_vacuum_pages: 0,
            now_ms: 1_700_000_000_000,
        })
        .unwrap_or_else(|e| panic!("{e}"));

    store
        .append_delta(make_entry(
            "arch-pre",
            make_stamp(gen_a, 2, 2),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!(
                "ARCH-PENDING-IMG data:image/png;base64,{png_b64} {}",
                "P".repeat(1600)
            ),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("arch-pre")
        .unwrap_or_else(|e| panic!("{e}"));

    // 持久附件与未转正临时附件
    store
        .stage_ephemeral_blob(
            "perm0123456789abcdef0123456789ab",
            "cli-21",
            "text/plain",
            b"persistent-attachment-payload",
            i64::MAX / 2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .claim_for_session(
            &["perm0123456789abcdef0123456789ab".to_owned()],
            "arch-pre",
            "cli-21",
            1000,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .stage_ephemeral_blob(
            "ephm0123456789abcdef0123456789ab",
            "cli-21",
            "text/plain",
            b"ephemeral-temp-payload",
            i64::MAX / 2,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    // 未归档根会话 + 超期完结子代理 + 运行中子代理
    let mut d_done = make_entry(
        "open-root",
        make_stamp(gen_b, 1, 1),
        0,
        TimelineItemKind::SubagentDelegation,
        DeltaMergeMode::Append,
        "delegate-done",
    );
    d_done.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: "d-done".to_owned(),
        subagent_session_id: "sub-21-done".to_owned(),
        parent_session_id: "open-root".to_owned(),
        parent_tool_call_id: None,
        title: "done".to_owned(),
        status: SubagentStatus::Completed,
    });
    let mut d_run = make_entry(
        "open-root",
        make_stamp(gen_b, 2, 2),
        0,
        TimelineItemKind::SubagentDelegation,
        DeltaMergeMode::Append,
        "delegate-run",
    );
    d_run.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: "d-run".to_owned(),
        subagent_session_id: "sub-21-run".to_owned(),
        parent_session_id: "open-root".to_owned(),
        parent_tool_call_id: None,
        title: "run".to_owned(),
        status: SubagentStatus::Running,
    });
    let mut ev_done = make_entry(
        "open-root",
        make_stamp(gen_b, 3, 3),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &format!("SUB21-DONE-{}", "D".repeat(1500)),
    );
    ev_done.delta.subagent_session_id = Some("sub-21-done".to_owned());
    let mut ev_run = make_entry(
        "open-root",
        make_stamp(gen_b, 4, 4),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &format!("SUB21-RUN-{}", "R".repeat(1500)),
    );
    ev_run.delta.subagent_session_id = Some("sub-21-run".to_owned());

    for e in [d_done, d_run, ev_done, ev_run] {
        store.append_delta(e).unwrap_or_else(|err| panic!("{err}"));
    }
    store
        .flush_session_clean("open-root")
        .unwrap_or_else(|e| panic!("{e}"));

    // 制造非零 freelist 与 WAL
    for i in 1_u64..=16 {
        store
            .append_delta(make_entry(
                "del-for-freelist",
                make_stamp(gen_del, i, i),
                u32::try_from(i - 1).unwrap_or(0),
                TimelineItemKind::UserPrompt,
                DeltaMergeMode::Append,
                &"X".repeat(8000),
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_session_clean("del-for-freelist")
        .unwrap_or_else(|e| panic!("{e}"));
    {
        let rw = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        rw.execute(
            "DELETE FROM transcript_events WHERE root_session_id = 'del-for-freelist'",
            [],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    let cutoff = i64::MAX / 2;
    let archived = vec!["arch-pre".to_owned()];

    let db_len_before = fs::metadata(&db_path).map_or(0, |m| m.len());
    let wal_path = data_dir.join("transcript.db-wal");
    let wal_len_before = fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(wal_len_before > 0);

    let online_stats = store
        .storage_stats(&archived, Some(cutoff), 1024)
        .unwrap_or_else(|e| panic!("{e}"));
    let readonly_stats =
        TranscriptStore::query_storage_stats_readonly(&data_dir, &archived, Some(cutoff), 1024)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(online_stats, readonly_stats);

    let db_len_after = fs::metadata(&db_path).map_or(0, |m| m.len());
    let wal_len_after = fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert_eq!(db_len_before, db_len_after);
    assert_eq!(wal_len_before, wal_len_after);

    assert_eq!(readonly_stats.transcript_db_bytes, db_len_before);
    assert_eq!(readonly_stats.transcript_wal_bytes, wal_len_before);
    assert!(readonly_stats.transcript_page_size > 0);
    assert!(readonly_stats.transcript_page_count > 0);
    assert!(readonly_stats.transcript_freelist_pages > 0);
    assert_eq!(
        readonly_stats.transcript_freelist_bytes,
        readonly_stats.transcript_freelist_pages * readonly_stats.transcript_page_size
    );
    assert_eq!(
        readonly_stats.transcript_used_bytes,
        (readonly_stats.transcript_page_count - readonly_stats.transcript_freelist_pages)
            * readonly_stats.transcript_page_size
    );
    assert!(readonly_stats.subagent_events_bytes > 0);
    assert!(readonly_stats.subagent_share_bps > 0 && readonly_stats.subagent_share_bps <= 10_000);
    assert!(readonly_stats.blobs_attachments_bytes > 0);
    assert!(readonly_stats.blobs_inline_media_bytes > 0);
    assert!(readonly_stats.blobs_offloaded_text_bytes > 0);
    assert!(readonly_stats.blobs_ephemeral_bytes > 0);
    assert_eq!(
        readonly_stats.blobs_total_bytes,
        readonly_stats.blobs_attachments_bytes
            + readonly_stats.blobs_inline_media_bytes
            + readonly_stats.blobs_offloaded_text_bytes
            + readonly_stats.blobs_ephemeral_bytes
    );
    assert_eq!(readonly_stats.eligible_archived_sessions, 1);
    assert_eq!(readonly_stats.eligible_settled_subagents, 1);
    assert_eq!(readonly_stats.already_compacted_items, 1);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}
