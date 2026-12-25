//! `auriga-transcript-store` 防膨胀底座集成测试（覆盖 `TRNS-011`~`TRNS-018`）。

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, DeltaMergeMode, PermissionOptionWire,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    COMPACT_PREVIEW_MAX_BYTES, CURRENT_TRANSCRIPT_SCHEMA_VERSION, HARD_MAX_DECOMPRESS_BYTES,
    TRUNCATION_MARKER, TranscriptDeltaEntry, TranscriptError, TranscriptStore,
    TranscriptStoreConfig, TurnPageDirection, blob_file_path,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    std::env::temp_dir().join(format!(
        "auriga-anti-bloat-{label}-{}-{id:x}",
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
            item_key: format!("item-{}", stamp.anchor_seq().get()),
            kind,
            turn_index,
            is_complete: false,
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

fn seed_v1_db_for_migration(db_path: &Path, gen_token: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let delta_json = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v1-item".to_owned(),
        kind: TimelineItemKind::AssistantMessage,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("legacy-v1-content".to_owned()),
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
        "INSERT INTO transcript_sessions VALUES (?1, ?2, 5, 0, 1000)",
        rusqlite::params!["s-v1", gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_events VALUES (?1, ?2, 5, 5, 0, 'assistant_message', 'append', 1, ?3)",
        rusqlite::params!["s-v1", gen_token, delta_json],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO active_dirty_sessions VALUES ('s-v1', 1001)",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO blobs (blob_id, root_session_id, media_type, byte_len, sha256_hex, is_ephemeral, created_at_ms)
         VALUES ('v1persist0123456789', 's-v1', 'image/png', 128, 'deadbeef', 0, 1002),
                ('v1ephem012345678901', 's-v1', 'text/plain', 64, 'cafe1234', 1, 1003),
                ('v1blank012345678901', '   ', 'text/plain', 32, 'babe5678', 0, 1004)",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

fn seed_v2_schema(conn: &Connection) {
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
}

fn seed_v2_db_for_migration(db_path: &Path, gen_token: &str) {
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    seed_v2_schema(&conn);
    let root_delta = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v2-root".to_owned(),
        kind: TimelineItemKind::UserPrompt,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("v2-root-msg".to_owned()),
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
    let sub_delta = serde_json::to_string(&TimelineDelta {
        display: None,
        item_key: "v2-sub".to_owned(),
        kind: TimelineItemKind::AssistantMessage,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("v2-sub-msg".to_owned()),
        subagent_session_id: Some("sub-1".to_owned()),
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
    conn.execute(
        "INSERT INTO transcript_sessions VALUES (?1, ?2, 10, 0, 2000)",
        rusqlite::params!["s-v2", gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO transcript_events (root_session_id, generation, anchor_seq, event_seq, turn_index, item_kind, merge_mode, is_complete, payload_json, subagent_session_id)
         VALUES (?1, ?2, 1, 1, 0, 'user_prompt', 'append', 1, ?3, ''),
                (?1, ?2, 2, 10, 0, 'assistant_message', 'append', 1, ?4, 'sub-1')",
        rusqlite::params!["s-v2", gen_token, root_delta, sub_delta],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO session_subagents VALUES (?1, ?2, 'del-1', 'sub-1', ?1, 1, 0, 'tc-1', 'worker', 'completed', 2001)",
        rusqlite::params!["s-v2", gen_token],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    conn.execute(
        "INSERT INTO blobs (blob_id, root_session_id, media_type, byte_len, sha256_hex, is_ephemeral, expires_at_ms, created_at_ms, owner_client_id)
         VALUES ('v2persist0123456789', 's-v2', 'image/webp', 512, 'beef0001', 0, NULL, 2002, 'cli-1'),
                ('v2ephem012345678901', 's-v2', 'text/plain', 256, 'beef0002', 1, 9999999999999, 2003, 'cli-1')",
        [],
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

fn verify_fresh_v3_db(root: &Path) {
    let fresh_db = root.join("fresh.db");
    let fresh_blobs = root.join("fresh_blobs");
    let store = TranscriptStore::open(&fresh_db, &fresh_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("新建 v3 库失败：{e}"));
    let gen_fresh = TimelineGeneration::new(0x1100, 1);
    store
        .append_delta(make_entry(
            "s-fresh",
            make_stamp(gen_fresh, 7, 7),
            0,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            "upstream-stamped",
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
    assert_eq!(page.items[0].event_seq, 7);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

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

    for col in ["compression", "raw_byte_len", "storage_kind"] {
        assert!(table_columns(&ro, "blobs").contains(col));
    }
    for col in [
        "payload_blob_id",
        "payload_raw_bytes",
        "truncated_bytes",
        "extracted_blobs_json",
        "compacted_at_ms",
        "created_at_ms",
    ] {
        assert!(table_columns(&ro, "transcript_events").contains(col));
    }
    let has_refs: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'session_blob_refs'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let has_idx: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_session_blob_refs_blob'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let has_compact_idx: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_transcript_events_compacted'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(has_refs, 1);
    assert_eq!(has_idx, 1);
    assert_eq!(has_compact_idx, 1);
}

fn verify_v1_and_v2_migrations(root: &Path) {
    let v1_db = root.join("v1.db");
    let v1_blobs = root.join("v1_blobs");
    let gen_v1 = TimelineGeneration::new(0x1101, 1);
    seed_v1_db_for_migration(&v1_db, &gen_v1.encode_token());

    let store_v1 = TranscriptStore::open(&v1_db, &v1_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("v1 -> v4 迁移失败：{e}"));
    let v1_page = store_v1
        .query_turns_page(
            "s-v1",
            gen_v1,
            TurnPageDirection::BackwardFromLatest,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(v1_page.items[0].text, "legacy-v1-content");
    assert_eq!(v1_page.items[0].compacted_at_ms, None);
    store_v1.shutdown().unwrap_or_else(|e| panic!("{e}"));

    // 二次重开幂等检查
    TranscriptStore::open(&v1_db, &v1_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"))
        .shutdown()
        .unwrap_or_else(|e| panic!("{e}"));

    let ro1 = Connection::open_with_flags(&v1_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver1: u32 = ro1
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(ver1, 7);
    let raw_len: i64 = ro1
        .query_row(
            "SELECT raw_byte_len FROM blobs WHERE blob_id = 'v1persist0123456789'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    assert_eq!(raw_len, 128);
    let ref_count: i64 = ro1
        .query_row("SELECT COUNT(*) FROM session_blob_refs", [], |r| r.get(0))
        .unwrap_or(-1);
    assert_eq!(ref_count, 1);

    let v2_db = root.join("v2.db");
    let v2_blobs = root.join("v2_blobs");
    let gen_v2 = TimelineGeneration::new(0x1102, 1);
    seed_v2_db_for_migration(&v2_db, &gen_v2.encode_token());
    let store_v2 = TranscriptStore::open(&v2_db, &v2_blobs, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("v2 -> v4 迁移失败：{e}"));
    let subs = store_v2
        .list_subagents("s-v2", gen_v2, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(subs.len(), 1);
    assert!(subs[0].has_history);
    let sub_page = store_v2
        .query_turns_page_scoped(
            "s-v2",
            gen_v2,
            Some("sub-1"),
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sub_page.items[0].text, "v2-sub-msg");
    assert_eq!(sub_page.items[0].compacted_at_ms, None);
    store_v2.shutdown().unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn trns_011_v3_fresh_v1_v2_migration_and_newer_schema_protection() {
    let root = unique_temp_dir("trns011");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));

    verify_fresh_v3_db(&root);
    verify_v1_and_v2_migrations(&root);

    for newer_ver in [8_u32, 99_u32] {
        let newer_dir = root.join(format!("newer_v{newer_ver}"));
        fs::create_dir_all(&newer_dir).unwrap_or_else(|e| panic!("{e}"));
        let newer_db = newer_dir.join("transcript.db");
        {
            let c = Connection::open(&newer_db).unwrap_or_else(|e| panic!("{e}"));
            c.execute_batch(&format!(
                "CREATE TABLE keep_v{newer_ver} (id INTEGER PRIMARY KEY, val TEXT);
                 INSERT INTO keep_v{newer_ver} VALUES (1, 'keep');
                 PRAGMA user_version = {newer_ver};"
            ))
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let before_sha = sha256_file(&newer_db);
        let err = TranscriptStore::open(
            &newer_db,
            newer_dir.join("blobs"),
            TranscriptStoreConfig::default(),
        )
        .err()
        .unwrap_or_else(|| panic!("v{newer_ver} 必须拒绝打开"));
        assert!(matches!(
            err,
            TranscriptError::IncompatibleNewerSchema {
                found,
                supported: 7
            } if found == newer_ver
        ));
        assert_eq!(before_sha, sha256_file(&newer_db));
        assert!(
            !newer_dir.join("transcript.db-wal").exists()
                && !newer_dir.join("transcript.db-shm").exists()
        );
    }

    let _ = fs::remove_dir_all(&root);
}

fn verify_blob_basics_and_traversal(store: &TranscriptStore, blobs_dir: &Path) {
    let payload = b"0123456789abcdef-auriga-blob-payload";
    let meta = store
        .put_blob(
            "ab1234567890cdef",
            Some("sess-x"),
            "text/plain",
            payload,
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(meta.byte_len, payload.len() as u64);
    assert_eq!(
        store
            .read_blob_range("ab1234567890cdef", 10, 6)
            .unwrap_or_else(|e| panic!("{e}")),
        b"abcdef"
    );

    for bad in [
        "../escape12345678",
        "a/b12345678901234",
        "a\\b12345678901234",
        "C:\\evil1234567890",
        "bad\0id1234567890",
        "short",
        &"x".repeat(65),
    ] {
        assert!(matches!(
            store.read_blob_range(bad, 0, 16),
            Err(TranscriptError::InvalidBlobId)
        ));
        assert!(matches!(
            store.put_blob(bad, Some("sess-x"), "text/plain", b"x", None),
            Err(TranscriptError::InvalidBlobId)
        ));
    }

    let now_ms = 1_700_000_000_000_i64;
    store
        .stage_ephemeral_blob(
            "eph0123456789abcd",
            "cli-a",
            "text/plain",
            b"expired-temp",
            now_ms - 10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let orphan_tmp = blobs_dir.join(".tmp-orphan-999");
    fs::write(&orphan_tmp, b"orphan").unwrap_or_else(|e| panic!("{e}"));
    let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&orphan_tmp)
        .unwrap_or_else(|e| panic!("{e}"));
    file.set_modified(old_time)
        .unwrap_or_else(|e| panic!("{e}"));
    drop(file);

    let purged = store
        .purge_expired_ephemeral_blobs(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(now_ms, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(purged >= 2);
    assert!(!orphan_tmp.exists());
}

fn seed_shared_cas_and_sessions(store: &TranscriptStore, db_path: &Path) -> (String, String) {
    let shared_id = "sh0123456789abcdef0123456789abcdef";
    let only_a_id = "oa0123456789abcdef0123456789abcdef";
    let eth_b_id = "eb0123456789abcdef0123456789abcdef";
    let shared_bytes = b"shared-cas-payload-across-two-sessions";

    store
        .put_blob(shared_id, Some("sess-a"), "image/png", shared_bytes, None)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .put_blob(only_a_id, Some("sess-a"), "image/png", b"only-a", None)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .stage_ephemeral_blob(eth_b_id, "cli-b", "text/plain", b"eth-b", i64::MAX / 2)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .claim_for_session(&[eth_b_id.to_owned()], "sess-b", "cli-b", 1000)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .put_blob(shared_id, Some("sess-b"), "image/png", shared_bytes, None)
        .unwrap_or_else(|e| panic!("{e}"));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let rw = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    rw.execute(
        "UPDATE blobs SET root_session_id = 'sess-a' WHERE blob_id = ?1",
        rusqlite::params![shared_id],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    (shared_id.to_owned(), only_a_id.to_owned())
}

#[test]
fn trns_012_atomic_blob_traversal_shared_cas_refcount_and_hard_delete() {
    let root = unique_temp_dir("trns012");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let cfg = TranscriptStoreConfig {
        orphan_tmp_grace: std::time::Duration::from_secs(1),
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));
    verify_blob_basics_and_traversal(&store, &blobs_dir);
    let (shared_id, only_a_id) = seed_shared_cas_and_sessions(&store, &db_path);

    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let gen_a = TimelineGeneration::new(0x1201, 1);
    let gen_b = TimelineGeneration::new(0x1202, 1);
    store
        .mark_session_active("sess-a")
        .unwrap_or_else(|e| panic!("{e}"));
    for i in 1_u64..=12 {
        let mut entry = make_entry(
            "sess-a",
            make_stamp(gen_a, i, i),
            u32::try_from(i - 1).unwrap_or(0),
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &format!("sess-a-turn-{i}-{}", "X".repeat(6144)),
        );
        if i <= 2 {
            entry.delta.delegation = Some(SubagentDelegationPayload {
                delegation_id: format!("del-{i}"),
                subagent_session_id: format!("sub-a-{i}"),
                parent_session_id: "sess-a".to_owned(),
                parent_tool_call_id: None,
                title: format!("sub-{i}"),
                status: SubagentStatus::Completed,
            });
        }
        store.append_delta(entry).unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .append_delta(make_entry(
            "sess-b",
            make_stamp(gen_b, 1, 1),
            0,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            "sess-b-keep",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-a")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-b")
        .unwrap_or_else(|e| panic!("{e}"));

    store
        .delete_session_hard("sess-a")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.read_blob_range(&only_a_id, 0, 64),
        Err(TranscriptError::BlobNotFound)
    ));
    assert_eq!(
        store
            .read_blob_range(&shared_id, 0, 128)
            .unwrap_or_else(|e| panic!("{e}")),
        b"shared-cas-payload-across-two-sessions"
    );

    store
        .delete_session_hard("sess-b")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.read_blob_range(&shared_id, 0, 64),
        Err(TranscriptError::BlobNotFound)
    ));
    assert!(
        !blob_file_path(&blobs_dir, &shared_id)
            .unwrap_or_else(|e| panic!("{e}"))
            .exists()
    );
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_config_bounds(root: &Path) {
    let invalid_configs = [
        TranscriptStoreConfig {
            max_item_persist_bytes: 0,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            max_item_persist_bytes: 4095,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            inline_offload_threshold_bytes: 511,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            zstd_compression_level: 0,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            zstd_compression_level: 20,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            max_item_persist_bytes: 8192,
            max_decompress_bytes: 4096,
            ..TranscriptStoreConfig::default()
        },
        TranscriptStoreConfig {
            max_decompress_bytes: HARD_MAX_DECOMPRESS_BYTES + 1,
            ..TranscriptStoreConfig::default()
        },
    ];
    for (idx, cfg) in invalid_configs.into_iter().enumerate() {
        let dir = root.join(format!("bad-cfg-{idx}"));
        let err = TranscriptStore::open(dir.join("transcript.db"), dir.join("blobs"), cfg)
            .err()
            .unwrap_or_else(|| panic!("越界配置 {idx} 必须被拒绝"));
        assert!(matches!(err, TranscriptError::InvalidArgument { .. }));
    }
}

fn seed_trns_013_truncation_cases(
    store: &TranscriptStore,
    blobs_dir: &Path,
    gen_val: TimelineGeneration,
) -> String {
    let single_body = format!("HEAD-中文🦀-{}", "中🦀文".repeat(1200));
    for (idx, kind) in [
        (1_u64, TimelineItemKind::ToolCall),
        (2_u64, TimelineItemKind::ReasoningBlock),
        (3_u64, TimelineItemKind::Unknown),
    ] {
        store
            .append_delta(make_entry(
                "s-13",
                make_stamp(gen_val, idx, idx),
                0,
                kind,
                DeltaMergeMode::Append,
                &single_body,
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }

    let anchor_slide = 10_u64;
    let head_marker = "LOCKED_HEAD_START_中文🦀_";
    let batch1 = format!("{head_marker}{}", "A".repeat(1400));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 10, anchor_slide),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &batch1,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-13")
        .unwrap_or_else(|e| panic!("{e}"));

    let batch2 = format!("MID_PART_{}", "B".repeat(4200));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 11, anchor_slide),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &batch2,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-13")
        .unwrap_or_else(|e| panic!("{e}"));

    let batch3 = format!("_{}", "LATEST_TAIL_🦀".repeat(80));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 12, anchor_slide),
            1,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &batch3,
        ))
        .unwrap_or_else(|e| panic!("{e}"));

    // 损坏旧 tz-* 后跨批 Append 降级
    let anchor_corrupt = 20_u64;
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 20, anchor_corrupt),
            2,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &format!("CORRUPT_HEAD_{}", "C".repeat(5000)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-13")
        .unwrap_or_else(|e| panic!("{e}"));
    let page_before_del = store
        .query_turns_page(
            "s-13",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            Some(2),
            1,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let corrupt_tz = page_before_del.items[0]
        .payload_blob_id
        .clone()
        .unwrap_or_else(|| panic!("应已外置 tz-*"));
    fs::remove_file(blob_file_path(blobs_dir, &corrupt_tz).unwrap_or_else(|e| panic!("{e}")))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 21, anchor_corrupt),
            2,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            "_AFTER_MISSING_TZ",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = store.flush_pending_keep_dirty("s-13");
    head_marker.to_owned()
}

fn seed_trns_013_l0_and_replace(
    store: &TranscriptStore,
    gen_val: TimelineGeneration,
) -> (String, String) {
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 30, 30),
            3,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &"R".repeat(6000),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-13")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 31, 30),
            3,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Replace,
            "short-reset",
        ))
        .unwrap_or_else(|e| panic!("{e}"));

    let l0_part1 = format!("L0_START_{}", "文".repeat(1600));
    let l0_part2 = format!("_L0_END_{}", "🦀".repeat(1200));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 40, 40),
            4,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &l0_part1,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-13")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 41, 40),
            4,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &l0_part2,
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-13",
            make_stamp(gen_val, 42, 42),
            4,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            &"U".repeat(9000),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.flush_session_clean("s-13"),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    (l0_part1, l0_part2)
}

#[test]
fn append_to_legacy_truncated_item_after_reopen() -> Result<(), Box<dyn std::error::Error>> {
    // 固定旧库载荷，不能引用当前实现的标记，否则包名变更会同时污染输入与预期。
    const LEGACY_MARKER: &str = "\n...[truncated by auriga-transcript]...\n";
    let root = unique_temp_dir("legacy-truncation");
    let db = root.join("transcript.db");
    let blobs = root.join("blobs");
    let open = || {
        TranscriptStore::open(
            &db,
            &blobs,
            TranscriptStoreConfig {
                max_item_persist_bytes: 4096,
                inline_offload_threshold_bytes: 8192,
                ..TranscriptStoreConfig::default()
            },
        )
    };
    let generation = TimelineGeneration::new(0x1301, 1);
    let entry = |seq, text: &str| {
        make_entry(
            "legacy",
            make_stamp(generation, seq, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            text,
        )
    };
    let head = "H".repeat(1622);
    let tail = "T".repeat(4096 - head.len() - LEGACY_MARKER.len());
    let store = open()?;
    store.append_delta(entry(1, &format!("{head}{LEGACY_MARKER}{tail}")))?;
    store.flush_session_clean("legacy")?;
    store.shutdown()?;
    assert_eq!(
        Connection::open(&db)?.execute(
            "UPDATE transcript_events SET truncated_bytes = 73 WHERE root_session_id = 'legacy'",
            []
        )?,
        1
    );

    let reopened = open()?;
    reopened.append_delta(entry(2, "!"))?;
    reopened.flush_session_clean("legacy")?;
    let page = reopened.query_turns_page(
        "legacy",
        generation,
        TurnPageDirection::ForwardFromFirst,
        None,
        1,
    )?;
    reopened.shutdown()?;
    fs::remove_dir_all(root)?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].truncated_bytes, 74);
    assert_eq!(
        page.items[0].text,
        format!("{head}{LEGACY_MARKER}{}!", &tail[1..])
    );
    Ok(())
}

#[test]
fn trns_013_config_bounds_sliding_head_tail_truncation_and_l0_preservation() {
    let root = unique_temp_dir("trns013");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    verify_config_bounds(&root);

    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let cfg = TranscriptStoreConfig {
        max_item_persist_bytes: 4096,
        max_decompress_bytes: 4096,
        inline_offload_threshold_bytes: 512,
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));
    let gen_val = TimelineGeneration::new(0x1300, 1);

    let head_marker = seed_trns_013_truncation_cases(&store, &blobs_dir, gen_val);
    let (l0_part1, l0_part2) = seed_trns_013_l0_and_replace(&store, gen_val);

    let full_page = store
        .query_turns_page_scoped(
            "s-13",
            gen_val,
            None,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(full_page.items[1].truncated_bytes, 0);
    assert_eq!(
        full_page.items[1].text,
        format!("HEAD-中文🦀-{}", "中🦀文".repeat(1200))
    );
    for i in [0, 2] {
        let item = &full_page.items[i];
        assert!(item.text.len() <= 4096);
        assert!(item.text.contains(TRUNCATION_MARKER));
        assert!(item.truncated_bytes > 0);
    }
    let slid = &full_page.items[3];
    assert!(slid.text.len() <= 4096);
    let (slid_head, slid_tail) = slid
        .text
        .split_once(TRUNCATION_MARKER)
        .unwrap_or_else(|| panic!("应包含截断标记"));
    assert!(slid_head.starts_with(&head_marker));
    assert!(slid_head.len() > 1200, "锁定头部窗口不得退化为 450B 预览");
    assert!(slid_tail.ends_with("LATEST_TAIL_🦀"));
    assert!(slid.truncated_bytes > 0);

    let snap = store
        .recovery_snapshot("s-13")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(snap.watermark.expect("应有水位").has_write_gap);
    assert!(!full_page.items[4].text.contains("_AFTER_MISSING_TZ"));
    assert_eq!(full_page.items[4].event_seq, 20);
    assert_eq!(full_page.items[5].text, "short-reset");
    assert_eq!(full_page.items[5].truncated_bytes, 0);

    let expected_l0 = format!("{l0_part1}{l0_part2}");
    assert!(expected_l0.len() > 8192);
    assert_eq!(full_page.items[6].text, expected_l0);
    assert_eq!(full_page.items[6].truncated_bytes, 0);
    assert_eq!(full_page.items[7].text, "U".repeat(9000));
    assert_eq!(full_page.items[7].truncated_bytes, 0);

    verify_trns_013_l0_delegation_approval_and_inline_bounds(&store, &root, gen_val);

    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    let _ = fs::remove_dir_all(&root);
}

fn verify_trns_013_l0_delegation_approval_and_inline_bounds(
    store: &TranscriptStore,
    root: &Path,
    gen_val: TimelineGeneration,
) {
    let mut del_entry = make_entry(
        "s-13",
        make_stamp(gen_val, 50, 50),
        5,
        TimelineItemKind::SubagentDelegation,
        DeltaMergeMode::Append,
        &"D".repeat(8200),
    );
    del_entry.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: "del-l0".to_owned(),
        subagent_session_id: "sub-l0".to_owned(),
        parent_session_id: "s-13".to_owned(),
        parent_tool_call_id: None,
        title: "l0".to_owned(),
        status: SubagentStatus::Running,
    });
    let mut appr_entry = make_entry(
        "s-13",
        make_stamp(gen_val, 51, 51),
        5,
        TimelineItemKind::ApprovalCard,
        DeltaMergeMode::Append,
        &"P".repeat(8200),
    );
    appr_entry.delta.approval_card = Some(ApprovalCardPayload {
        approval_id: "appr-l0".to_owned(),
        tool_call_id: "tc-l0".to_owned(),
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
    store
        .append_delta(del_entry)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(appr_entry)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.flush_session_clean("s-13"),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    let turn5 = store
        .query_turns_page(
            "s-13",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            Some(5),
            2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(turn5.items[0].text.len(), 8200);
    assert_eq!(turn5.items[0].truncated_bytes, 0);
    assert_eq!(turn5.items[1].text.len(), 8200);
    assert_eq!(turn5.items[1].truncated_bytes, 0);

    verify_inline_window(root, gen_val);
    verify_trns_013_dual_field_windows_and_lossless_detail(root, gen_val);
}

fn verify_trns_013_dual_field_windows_and_lossless_detail(
    root: &Path,
    gen_val: TimelineGeneration,
) {
    use auriga_protocol::{HistoryDetailParams, HistoryField, HistoryStatus};
    use serde_json::json;

    // TRNS-013（按现行 D-18 规格）：同一 ToolCall 条目验证 Message 与 display(ToolInput/ToolOutput)
    // 独立阈值窗口裁剪统计，并经 history_view().detail() 逐字节无损读回全部完整原文。
    let dir = root.join("d18-dual-fields");
    let store = TranscriptStore::open(
        dir.join("transcript.db"),
        dir.join("blobs"),
        TranscriptStoreConfig {
            max_item_persist_bytes: 4096,
            max_decompress_bytes: 4096,
            inline_offload_threshold_bytes: 512,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let full_msg = format!("MSG-HEAD-中🦀-{}", "M".repeat(5200));
    let full_input = format!("IN-HEAD-文🦀-{}", "I".repeat(5400));
    let full_output = format!("OUT-HEAD-尾🦀-{}", "O".repeat(5600));
    let entry = TranscriptDeltaEntry {
        root_session_id: "s-dual".to_owned(),
        stamp: make_stamp(gen_val, 1, 1),
        merge_mode: DeltaMergeMode::Replace,
        delta: serde_json::from_value(json!({
            "itemKey": "dual-tc-1",
            "kind": "tool_call",
            "turnIndex": 0,
            "isComplete": true,
            "textDelta": full_msg,
            "display": {
                "input": full_input,
                "output": full_output,
                "status": "done"
            }
        }))
        .expect("parse dual field delta"),
    };
    store.append_delta(entry).expect("append dual");
    store.flush_session_clean("s-dual").expect("flush dual");

    let page = store
        .query_turns_page(
            "s-dual",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            None,
            5,
        )
        .expect("query dual");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert!(item.text.len() <= 4096);
    assert!(item.text.contains(TRUNCATION_MARKER));
    assert!(item.truncated_bytes > 0);
    let display = item.display.as_ref().expect("display present");
    let in_preview = display.input.as_deref().expect("input preview");
    let out_preview = display.output.as_deref().expect("output preview");
    assert!(in_preview.len() < full_input.len());
    assert!(out_preview.len() < full_output.len());

    let view = store.history_view("s-dual").expect("view").expect("root");
    let mut rev = None;
    view.scan(None, true, (0, 0), (0, 0), |row| {
        rev = Some(row.revision());
        true
    })
    .expect("scan dual");
    let revision = rev.expect("dual revision");

    for (field, expected) in [
        (HistoryField::Message, full_msg.as_bytes()),
        (HistoryField::ToolInput, full_input.as_bytes()),
        (HistoryField::ToolOutput, full_output.as_bytes()),
    ] {
        let mut collected = Vec::new();
        let mut offset = 0u64;
        loop {
            let (chunk, next, status) = view
                .detail(&HistoryDetailParams {
                    session_id: "s-dual".into(),
                    generation: gen_val,
                    subagent_session_id: None,
                    item_key: "dual-tc-1".into(),
                    field,
                    revision: revision.clone(),
                    offset,
                })
                .expect("read detail");
            assert_eq!(status, HistoryStatus::Complete);
            collected.extend_from_slice(&chunk);
            if let Some(n) = next {
                offset = n;
            } else {
                break;
            }
        }
        assert_eq!(
            collected, expected,
            "D-18 {field:?} 经 history_view().detail() 必须逐字节无损读回原文"
        );
    }
    store.shutdown().expect("shutdown dual");
}

fn verify_inline_window(root: &Path, gen_val: TimelineGeneration) {
    // 另一组边界：inline_offload_threshold_bytes = 8192，超 4096 过程条目纯行内截断且不外置 tz-*
    let inline_dir = root.join("inline-only");
    let inline_store = TranscriptStore::open(
        inline_dir.join("transcript.db"),
        inline_dir.join("blobs"),
        TranscriptStoreConfig {
            max_item_persist_bytes: 4096,
            max_decompress_bytes: 4096,
            inline_offload_threshold_bytes: 8192,
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    inline_store
        .append_delta(make_entry(
            "s-inline",
            make_stamp(gen_val, 1, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            &"中🦀文".repeat(700),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    inline_store
        .flush_session_clean("s-inline")
        .unwrap_or_else(|e| panic!("{e}"));
    let inline_page = inline_store
        .query_turns_page(
            "s-inline",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            None,
            5,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(inline_page.items[0].text.len() <= 4096);
    assert!(inline_page.items[0].payload_blob_id.is_none());
    assert!(inline_page.items[0].truncated_bytes > 0);
    let mut inline_len = None;
    inline_store
        .history_view("s-inline")
        .expect("view")
        .expect("root")
        .scan(None, true, (0, 0), (0, 0), |item| {
            inline_len = Some(item.payload_raw_bytes);
            true
        })
        .expect("scan");
    assert_eq!(inline_len, Some(inline_page.items[0].text.len() as u64));
    inline_store.shutdown().unwrap_or_else(|e| panic!("{e}"));
}

fn sample_raster_payloads() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0x11_u8; 80]].concat();
    let jpeg = [b"\xFF\xD8\xFF\xE0".as_slice(), &[0x22_u8; 80]].concat();
    let gif = [b"GIF89a".as_slice(), &[0x33_u8; 80]].concat();
    let mut webp = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
    webp.extend_from_slice(&[0x44_u8; 80]);
    (png, jpeg, gif, webp)
}

fn build_trns_014_payloads(tiny_png_uri: &str) -> (Vec<u8>, String, Vec<String>) {
    let (png, jpeg, gif, webp) = sample_raster_payloads();
    let png_b64 = STANDARD.encode(&png);
    let jpeg_b64 = STANDARD.encode(&jpeg);
    let gif_b64 = STANDARD.encode(&gif);
    let webp_b64 = STANDARD.encode(&webp);
    let svg_uri = format!(
        "data:image/svg+xml;base64,{}",
        STANDARD.encode(b"<svg><script>alert(1)</script></svg>")
    );
    let html_uri = format!(
        "data:text/html;base64,{}",
        STANDARD.encode(b"<script>1</script>".repeat(8))
    );
    let xml_uri = format!(
        "data:application/xml;base64,{}",
        STANDARD.encode(b"<xml><node>1</node></xml>".repeat(4))
    );
    let fake_png_uri = format!(
        "data:image/png;base64,{}",
        STANDARD.encode(b"NOT_A_PNG_PAYLOAD_".repeat(6))
    );
    let bad_b64_uri = "data:image/png;base64,%%%INVALID%%%".to_owned();
    let body_a = format!(
        "A: DATA:IMAGE/PNG;BASE64,{png_b64} J: data:image/jpg;base64,{jpeg_b64} G: data:image/gif;base64,{gif_b64} W: data:image/webp;base64,{webp_b64} SVG:{svg_uri} HTML:{html_uri} XML:{xml_uri} FAKE:{fake_png_uri} BAD:{bad_b64_uri} TINY:{tiny_png_uri}"
    );
    let negatives = vec![svg_uri, html_uri, xml_uri, fake_png_uri, bad_b64_uri];
    (png, body_a, negatives)
}

#[test]
fn trns_014_inline_raster_dedup_reject_active_payloads_and_reserved_prefixes() {
    let root = unique_temp_dir("trns014");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let cfg = TranscriptStoreConfig {
        inline_media_min_bytes: 64,
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));
    let tiny_png_uri = format!(
        "data:image/png;base64,{}",
        STANDARD.encode([b"\x89PNG\r\n\x1a\n".as_slice(), &[0_u8; 4]].concat())
    );
    let (png, body_a, negatives) = build_trns_014_payloads(&tiny_png_uri);
    let png_b64 = STANDARD.encode(&png);

    let gen_a = TimelineGeneration::new(0x1401, 1);
    let gen_b = TimelineGeneration::new(0x1402, 1);
    let mut tool = make_entry(
        "s-14-a",
        make_stamp(gen_a, 1, 1),
        0,
        TimelineItemKind::ToolCall,
        DeltaMergeMode::Append,
        &body_a,
    );
    tool.delta.is_complete = true;
    store.append_delta(tool).unwrap_or_else(|e| panic!("{e}"));
    let half = png_b64.len() / 2;
    store
        .append_delta(make_entry(
            "s-14-b",
            make_stamp(gen_b, 1, 1),
            0,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &format!(
                "TINY:{tiny_png_uri} B: data:image/png;base64,{}",
                &png_b64[..half]
            ),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_pending_keep_dirty("s-14-b")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-14-b",
            make_stamp(gen_b, 2, 1),
            0,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &png_b64[half..],
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-14-a")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-14-b")
        .unwrap_or_else(|e| panic!("{e}"));

    let page_a = store
        .query_turns_page(
            "s-14-a",
            gen_a,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let page_b = store
        .query_turns_page(
            "s-14-b",
            gen_b,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // 工具原文通道须隔离所有合法光栅图，普通助手消息仍遵循配置的提取门槛。
    assert_eq!(page_a.items[0].extracted_blobs.len(), 5);
    assert!(page_a.items[0].text.contains("TINY:[auriga-blob:cm-"));
    assert!(!page_a.items[0].text.contains(&tiny_png_uri));
    assert_eq!(page_b.items[0].extracted_blobs.len(), 1);
    assert!(page_b.items[0].text.contains(&tiny_png_uri));
    let cm_png_id = page_b.items[0].extracted_blobs[0].blob_id.clone();
    assert!(cm_png_id.starts_with("cm-"));
    assert!(page_a.items[0].text.contains(&format!(
        "[auriga-blob:{cm_png_id} image/png {}B]",
        png.len()
    )));
    for kept in &negatives {
        assert!(page_a.items[0].text.contains(kept.as_str()));
    }

    verify_reserved_prefix_blocking(&store, &cm_png_id, &png);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    verify_media_references(&db_path, &cm_png_id);
    let _ = fs::remove_dir_all(&root);
}

fn verify_media_references(db_path: &Path, cm_png_id: &str) {
    let ro = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let blobs_cnt: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM blobs WHERE storage_kind = 'inline_media'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    assert_eq!(blobs_cnt, 5, "同 PNG 仅存 1 份，共 4 种格式、5 张光栅图");
    let png_refs: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1",
            rusqlite::params![cm_png_id],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    assert_eq!(png_refs, 2);

    let extras: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM blobs b WHERE storage_kind != 'inline_media' AND NOT EXISTS (
       SELECT 1 FROM history_segments s WHERE s.blob_id=b.blob_id AND s.field='raw_message')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    assert_eq!(extras, 0, "除光栅图外只允许引用中的原文段");
}

fn verify_reserved_prefix_blocking(store: &TranscriptStore, cm_png_id: &str, png: &[u8]) {
    for reserved in [
        "cm-0123456789abcdef0123456789abcdef",
        "tz-0123456789abcdef0123456789abcdef",
        cm_png_id,
    ] {
        assert!(matches!(
            store.stage_ephemeral_blob(reserved, "cli", "image/png", png, i64::MAX / 2),
            Err(TranscriptError::InvalidBlobId)
        ));
        assert!(matches!(
            store.put_blob(reserved, None, "image/png", png, Some(i64::MAX / 2)),
            Err(TranscriptError::InvalidBlobId)
        ));
    }
}

fn verify_zstd_offload_metadata(db_path: &Path, tz_id: &str, raw_text_len: usize) {
    let ro = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let (comp, kind, byte_len, raw_len): (String, String, i64, i64) = ro
        .query_row(
            "SELECT compression, storage_kind, byte_len, raw_byte_len FROM blobs WHERE blob_id = ?1",
            rusqlite::params![tz_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(comp, "zstd");
    assert_eq!(kind, "offload_text");
    assert_eq!(usize::try_from(raw_len).unwrap_or(0), raw_text_len);
    assert!(byte_len < raw_len);

    let payload_json: String = ro
        .query_row(
            "SELECT payload_json FROM transcript_events WHERE root_session_id = 's-15-a' AND anchor_seq = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let delta: TimelineDelta =
        serde_json::from_str(&payload_json).unwrap_or_else(|e| panic!("{e}"));
    assert!(delta.text_delta.unwrap_or_default().len() <= COMPACT_PREVIEW_MAX_BYTES);
}

fn seed_trns_015_initial(
    store: &TranscriptStore,
    gen_a: TimelineGeneration,
    gen_c: TimelineGeneration,
    big_text: &str,
    shared_text: &str,
) {
    for (sid, stamp, kind, txt) in [
        (
            "s-15-a",
            make_stamp(gen_a, 1, 1),
            TimelineItemKind::ToolCall,
            big_text,
        ),
        (
            "s-15-a",
            make_stamp(gen_a, 2, 2),
            TimelineItemKind::AssistantMessage,
            shared_text,
        ),
        (
            "s-15-c",
            make_stamp(gen_c, 1, 1),
            TimelineItemKind::AssistantMessage,
            shared_text,
        ),
    ] {
        store
            .append_delta(make_entry(sid, stamp, 0, kind, DeltaMergeMode::Append, txt))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_session_clean("s-15-a")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-15-c")
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn trns_015_zstd_offload_compact_preview_transparent_read_and_obsolete_cleanup() {
    let root = unique_temp_dir("trns015");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let cfg = TranscriptStoreConfig {
        inline_offload_threshold_bytes: 1024,
        max_item_persist_bytes: 1_048_576,
        zstd_compression_level: 3,
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));

    let gen_a = TimelineGeneration::new(0x1501, 1);
    let gen_c = TimelineGeneration::new(0x1502, 1);
    let big_text = format!(
        "START-中文-{}",
        "可压缩日志片段_Auriga_1234567890_".repeat(800)
    );
    let shared_text = format!("SHARED-{}", "同一份超阈值外置文本_".repeat(200));
    seed_trns_015_initial(&store, gen_a, gen_c, &big_text, &shared_text);

    let page_a = store
        .query_turns_page(
            "s-15-a",
            gen_a,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_a.items[0].text, big_text);
    let old_tz_id = page_a.items[0]
        .payload_blob_id
        .clone()
        .expect("应外置 tz-*");
    assert!(old_tz_id.starts_with("tz-"));
    verify_zstd_offload_metadata(&db_path, &old_tz_id, big_text.len());

    store
        .append_delta(make_entry(
            "s-15-a",
            make_stamp(gen_a, 3, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Append,
            "_EXTENDED_TAIL",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-15-a")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!blob_file_path(&blobs_dir, &old_tz_id).unwrap().exists());

    let page_a2 = store
        .query_turns_page(
            "s-15-a",
            gen_a,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_a2.items[0].text, format!("{big_text}_EXTENDED_TAIL"));
    let mid_tz_id = page_a2.items[0].payload_blob_id.clone().expect("新 tz-*");
    let shared_tz_id = page_a2.items[1].payload_blob_id.clone().expect("共享 tz-*");

    store
        .append_delta(make_entry(
            "s-15-a",
            make_stamp(gen_a, 4, 1),
            0,
            TimelineItemKind::ToolCall,
            DeltaMergeMode::Replace,
            "inline-short",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(make_entry(
            "s-15-a",
            make_stamp(gen_a, 5, 2),
            0,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Replace,
            "replaced-shared-in-a",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-15-a")
        .unwrap_or_else(|e| panic!("{e}"));

    assert!(!blob_file_path(&blobs_dir, &mid_tz_id).unwrap().exists());
    assert!(blob_file_path(&blobs_dir, &shared_tz_id).unwrap().exists());
    let page_c = store
        .query_turns_page(
            "s-15-c",
            gen_c,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_c.items[0].text, shared_text);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn tamper_trns_016_blobs(blobs_dir: &Path, before: &auriga_transcript_store::TurnPage) {
    let paths: Vec<PathBuf> = (0..5)
        .map(|i| {
            blob_file_path(
                blobs_dir,
                before.items[i].payload_blob_id.as_deref().unwrap(),
            )
            .unwrap()
        })
        .collect();
    let bomb_zstd = zstd::stream::encode_all(vec![b'A'; 128 * 1024].as_slice(), 3).unwrap();
    fs::write(&paths[0], &bomb_zstd).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&paths[1], &bomb_zstd).unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(&paths[2]).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&paths[3], b"not-valid-zstd-frame-bytes").unwrap_or_else(|e| panic!("{e}"));
    let bad_utf8_zstd =
        zstd::stream::encode_all([0xFF_u8, 0xFE_u8, 0xFD_u8].as_slice(), 3).unwrap();
    fs::write(&paths[4], &bad_utf8_zstd).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn trns_016_bounded_decompress_bomb_protection_and_degraded_preview() {
    let root = unique_temp_dir("trns016");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let cfg = TranscriptStoreConfig {
        inline_offload_threshold_bytes: 512,
        max_item_persist_bytes: 4096,
        max_decompress_bytes: 4096,
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));
    let gen_val = TimelineGeneration::new(0x1600, 1);

    let entries = [
        (
            1_u64,
            TimelineItemKind::AssistantMessage,
            format!("BOMB_HEAD_{}", "Z".repeat(2040)),
        ),
        (
            2_u64,
            TimelineItemKind::ToolCall,
            format!("TOOL_BOMB_{}", "T".repeat(2040)),
        ),
        (
            3_u64,
            TimelineItemKind::ToolCall,
            format!("MISS_HEAD_{}", "M".repeat(900)),
        ),
        (
            4_u64,
            TimelineItemKind::ToolCall,
            format!("CORRUPT_HEAD_{}", "C".repeat(900)),
        ),
        (
            5_u64,
            TimelineItemKind::ToolCall,
            format!("BADUTF8_HEAD_{}", "U".repeat(900)),
        ),
        (
            6_u64,
            TimelineItemKind::AssistantMessage,
            format!("OK_TEXT_{}", "K".repeat(1200)),
        ),
        (7_u64, TimelineItemKind::UserPrompt, "INLINE_OK".to_owned()),
    ];
    for (idx, kind, txt) in &entries {
        store
            .append_delta(make_entry(
                "s-16",
                make_stamp(gen_val, *idx, *idx),
                0,
                *kind,
                DeltaMergeMode::Append,
                txt,
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_session_clean("s-16")
        .unwrap_or_else(|e| panic!("{e}"));

    let before = store
        .query_turns_page(
            "s-16",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    tamper_trns_016_blobs(&blobs_dir, &before);

    let page = store
        .query_turns_page_scoped(
            "s-16",
            gen_val,
            None,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("只读分页遇损坏或炸弹条目绝不可整页失败：{e}"));
    assert_eq!(page.items.len(), 7);
    for (idx, prefix) in [
        (0, "BOMB_HEAD_"),
        (1, "TOOL_BOMB_"),
        (2, "MISS_HEAD_"),
        (3, "CORRUPT_HEAD_"),
        (4, "BADUTF8_HEAD_"),
    ] {
        assert!(page.items[idx].text.starts_with(prefix));
        assert!(page.items[idx].text.len() <= COMPACT_PREVIEW_MAX_BYTES);
    }
    assert_eq!(page.items[5].text, entries[5].2);
    assert_eq!(page.items[6].text, "INLINE_OK");

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_pending_batch_skip(root: &Path) {
    let dir = root.join("pending-batch");
    let store = TranscriptStore::open(
        dir.join("transcript.db"),
        dir.join("blobs"),
        TranscriptStoreConfig {
            flush_window: std::time::Duration::from_secs(10),
            ..TranscriptStoreConfig::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let gen_val = TimelineGeneration::new(0x1702, 1);
    store
        .append_delta(make_entry(
            "s-pending",
            make_stamp(gen_val, 1, 1),
            0,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            "buffered-in-memory",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let rep = store
        .run_idle_maintenance(16)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(rep.skipped);
    assert_eq!(rep.skip_reason, Some("pending_batch"));
    assert!(!rep.vacuum_ran);
    assert!(!rep.wal_checkpointed);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
}

fn seed_freelist_and_bloated_wal(store: &TranscriptStore, gen_val: TimelineGeneration) {
    let body_12k = "P".repeat(12_000);
    for idx in 1_u64..=40 {
        store
            .append_delta(make_entry(
                "s-17",
                make_stamp(gen_val, idx, idx),
                u32::try_from(idx - 1).unwrap_or(0),
                TimelineItemKind::AssistantMessage,
                DeltaMergeMode::Append,
                &body_12k,
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_pending_keep_dirty("s-17")
        .unwrap_or_else(|e| panic!("{e}"));
    for idx in 1_u64..=40 {
        store
            .append_delta(make_entry(
                "s-17",
                make_stamp(gen_val, 100 + idx, idx),
                u32::try_from(idx - 1).unwrap_or(0),
                TimelineItemKind::AssistantMessage,
                DeltaMergeMode::Replace,
                "short-kept",
            ))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_pending_keep_dirty("s-17")
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn trns_017_idle_maintenance_skips_dirty_vacuums_bounded_truncates_wal_and_handles_busy() {
    let root = unique_temp_dir("trns017");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    verify_pending_batch_skip(&root);

    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let gen_val = TimelineGeneration::new(0x1701, 1);
    store
        .mark_session_active("s-17")
        .unwrap_or_else(|e| panic!("{e}"));
    seed_freelist_and_bloated_wal(&store, gen_val);

    // 1. 活跃脏表非空时必须跳过
    let dirty_rep = store
        .run_idle_maintenance(16)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(dirty_rep.skipped);
    assert_eq!(dirty_rep.skip_reason, Some("active_dirty_sessions"));

    // 2. 清空脏会话，分步有界回收与 WAL 截断
    store
        .flush_session_clean("s-17")
        .unwrap_or_else(|e| panic!("{e}"));
    let wal_path = root.join("transcript.db-wal");
    let wal_before = fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(wal_before > 0);

    let first = store
        .run_idle_maintenance(8)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!first.skipped);
    assert!(first.vacuum_ran);
    assert!(first.freelist_before >= 32);
    assert!(first.freelist_after < first.freelist_before);
    assert!(first.freelist_before - first.freelist_after <= 8);

    let mut latest = first;
    for _ in 0..32 {
        if latest.freelist_after == 0 {
            break;
        }
        latest = store
            .run_idle_maintenance(8)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(latest.freelist_after, 0);
    assert!(latest.wal_checkpointed);
    assert!(!latest.wal_busy);
    let wal_after = fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(wal_after < wal_before);

    // 3. 并发只读事务持锁导致 wal_checkpoint(TRUNCATE) 返回 busy 时优雅退避
    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    ro.execute_batch("BEGIN DEFERRED;")
        .unwrap_or_else(|e| panic!("{e}"));
    let _: i64 = ro
        .query_row("SELECT COUNT(*) FROM transcript_events", [], |r| r.get(0))
        .unwrap_or(0);
    store
        .append_delta(make_entry(
            "s-17",
            make_stamp(gen_val, 300, 300),
            40,
            TimelineItemKind::UserPrompt,
            DeltaMergeMode::Append,
            "newer-wal-frame",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("s-17")
        .unwrap_or_else(|e| panic!("{e}"));

    let busy_rep = store
        .run_idle_maintenance(64)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!busy_rep.skipped);
    assert!(busy_rep.wal_busy);
    assert!(!busy_rep.wal_checkpointed);

    ro.execute_batch("COMMIT;")
        .unwrap_or_else(|e| panic!("{e}"));
    drop(ro);
    let recovered = store
        .run_idle_maintenance(64)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!recovered.wal_busy);
    assert!(recovered.wal_checkpointed);

    let check_page = store
        .query_turns_page(
            "s-17",
            gen_val,
            TurnPageDirection::BackwardFromLatest,
            None,
            5,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        check_page.items.last().map(|i| i.text.as_str()),
        Some("newer-wal-frame")
    );

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn production_code_before_cfg_test(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or(source)
}

#[test]
fn trns_018_no_prepare_cached_static_guard_zstd_features_and_large_bindings() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| panic!("无法定位仓库根目录"));

    // 1. 静态源码守卫：写路径生产代码严禁出现 prepare_cached
    for source in ["crates/transcript-store/src", "crates/control-store/src"] {
        let transcript_src = repo_root.join(source);
        for entry in fs::read_dir(&transcript_src).unwrap_or_else(|e| panic!("{e}")) {
            let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
            if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let content = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
                let prod = production_code_before_cfg_test(&content);
                assert!(
                    !prod.contains("prepare_cached"),
                    "生产源码禁止使用 prepare_cached：{}",
                    path.display()
                );
            }
        }
    }
    let control_store_path = repo_root.join("crates/node/src/control_store.rs");
    let control_store_src =
        fs::read_to_string(&control_store_path).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !production_code_before_cfg_test(&control_store_src).contains("prepare_cached"),
        "control_store.rs 生产代码禁止使用 prepare_cached"
    );

    // 2. zstd 静态编译与特性守卫（禁用 default-features、pkg-config、zstdmt）
    let root_toml =
        fs::read_to_string(repo_root.join("Cargo.toml")).unwrap_or_else(|e| panic!("{e}"));
    let zstd_line = root_toml
        .lines()
        .find(|line| line.trim_start().starts_with("zstd ="))
        .unwrap_or_else(|| panic!("根 Cargo.toml 必须声明 zstd 依赖"));
    assert!(zstd_line.contains("default-features = false"));
    assert!(!zstd_line.contains("pkg-config") && !zstd_line.contains("zstdmt"));
    let transcript_toml = fs::read_to_string(repo_root.join("crates/transcript-store/Cargo.toml"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(transcript_toml.contains("zstd.workspace = true"));

    // 3. 连续 >= 32 轮 > 64 KiB 大参数绑定写入、分页查询与重启重读回归
    let root = unique_temp_dir("trns018");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let gen_val = TimelineGeneration::new(0x1800, 1);

    let big_payload = format!("BIG64K_{}", "A".repeat(70_000));
    for round in 1_u64..=36 {
        store
            .append_delta(make_entry(
                "s-18",
                make_stamp(gen_val, round, round),
                u32::try_from(round - 1).unwrap_or(0),
                TimelineItemKind::AssistantMessage,
                DeltaMergeMode::Append,
                &format!("R{round}_{big_payload}"),
            ))
            .unwrap_or_else(|e| panic!("{e}"));
        let blob_id = format!("bb{round:016x}0123456789abcdef");
        store
            .put_blob(
                &blob_id,
                Some("s-18"),
                "application/octet-stream",
                big_payload.as_bytes(),
                None,
            )
            .unwrap_or_else(|e| panic!("{e}"));
    }
    store
        .flush_session_clean("s-18")
        .unwrap_or_else(|e| panic!("{e}"));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let reopened = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let page = reopened
        .query_turns_page(
            "s-18",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            None,
            40,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.items.len(), 36);
    assert_eq!(page.items[35].text, format!("R36_{big_payload}"));
    reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trns_035_segment_append_revert_and_damaged_tail() -> Result<(), Box<dyn std::error::Error>> {
    let root = unique_temp_dir("segments");
    fs::create_dir(&root)?;
    let db = root.join("transcript.db");
    let dir = root.join("blobs");
    let g = TimelineGeneration::new(12, 1);
    let next = TimelineGeneration::new(12, 2);
    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    let mut expected = String::new();
    for (seq, part) in [
        (1, "a".repeat(65535)),
        (2, "中".repeat(22000)),
        (3, "🙂".repeat(16384)),
        (4, "tail".into()),
    ] {
        expected.push_str(&part);
        store.append_delta(make_entry(
            "s",
            make_stamp(g, seq, 1),
            0,
            TimelineItemKind::AssistantMessage,
            DeltaMergeMode::Append,
            &part,
        ))?;
        store.flush_pending_keep_dirty("s")?;
        let page = store.query_turns_page("s", g, TurnPageDirection::ForwardFromFirst, None, 10)?;
        assert_eq!(page.items[0].text, expected);
    }
    store.flush_session_clean("s")?;
    store.revert_session_turns("s", next, 1)?;
    let page = store.query_turns_page("s", next, TurnPageDirection::ForwardFromFirst, None, 10)?;
    assert_eq!(page.items[0].text, expected);
    let tail = page.items[0].payload_blob_id.as_deref().expect("tail");
    fs::write(blob_file_path(&dir, tail)?, b"broken")?;
    store.append_delta(make_entry(
        "s",
        make_stamp(next, 5, 1),
        0,
        TimelineItemKind::AssistantMessage,
        DeltaMergeMode::Append,
        "never",
    ))?;
    let _ = store.flush_pending_keep_dirty("s");
    let page = store.query_turns_page("s", next, TurnPageDirection::ForwardFromFirst, None, 10)?;
    assert_eq!(page.items[0].payload_blob_id.as_deref(), Some(tail));
    assert_eq!(page.items[0].event_seq, 4);
    assert!(
        store
            .recovery_snapshot("s")?
            .watermark
            .expect("watermark")
            .has_write_gap
    );
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn hseg_002_process_segment_boundaries_and_literal_markers()
-> Result<(), Box<dyn std::error::Error>> {
    use auriga_protocol::HISTORY_DETAIL_BYTES as CHUNK;
    use auriga_transcript_store::DEFAULT_MAX_ITEM_PERSIST_BYTES as LIMIT;

    let root = unique_temp_dir("windows");
    let db = root.join("transcript.db");
    let blobs = root.join("blobs");
    let g = TimelineGeneration::new(41, 1);
    let open = || TranscriptStore::open(&db, &blobs, TranscriptStoreConfig::default());
    let mut store = open()?;
    let marker = TRUNCATION_MARKER;
    let budget = LIMIT - marker.len();
    let head = budget * 40 / 100;
    for (sid, kind) in [
        ("unknown", TimelineItemKind::Unknown),
        ("tool", TimelineItemKind::ToolCall),
    ] {
        let mut raw = String::new();
        for (i, size) in [
            CHUNK - 1,
            CHUNK,
            CHUNK + 1,
            LIMIT - 1,
            LIMIT,
            LIMIT + 1,
            LIMIT + 8,
            LIMIT + 15,
        ]
        .into_iter()
        .enumerate()
        {
            let seq = u64::try_from(i)? + 1;
            let mut part = String::new();
            if i == 0 {
                part.push_str(marker);
            } else if size == LIMIT - 1 {
                // 头部切点落在四字节字符中，头尾都含有与系统标识相同的字面量。
                part.push_str(&"x".repeat(head - 1 - raw.len()));
                part.push_str("🌱界");
                part.push_str(&"y".repeat(128));
                part.push_str(marker);
            } else if size > LIMIT + 1 {
                part.push_str("界🌱");
            }
            part.push_str(&"t".repeat(size - raw.len() - part.len()));
            raw.push_str(&part);
            store.append_delta(make_entry(
                sid,
                make_stamp(g, seq, 1),
                0,
                kind,
                DeltaMergeMode::Append,
                &part,
            ))?;
            store.flush_session_clean(sid)?;
            if size == LIMIT + 1 {
                store.shutdown()?;
                store = open()?;
            }
            let (expected, lost) = if size > LIMIT {
                let keep = raw.floor_char_boundary(head);
                let tail_budget = if size == LIMIT + 1 {
                    budget - head
                } else {
                    budget - keep
                };
                let start = raw.ceil_char_boundary(size - tail_budget);
                (
                    format!("{}{marker}{}", &raw[..keep], &raw[start..]),
                    start - keep,
                )
            } else {
                (raw.clone(), 0)
            };
            let page =
                store.query_turns_page(sid, g, TurnPageDirection::ForwardFromFirst, None, 1)?;
            let [row] = page.items.as_slice() else {
                panic!("one anchor")
            };
            assert_eq!((row.event_seq, row.truncated_bytes), (seq, lost as u64));
            assert!(row.text.eq(&expected), "window mismatch at {size}");
            let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let mut stmt = conn.prepare(
                "SELECT byte_offset, byte_len FROM history_segments WHERE root_session_id=?1 AND field='text' ORDER BY byte_offset"
            )?;
            let mut rows = stmt.query([sid])?;
            let mut offset = 0;
            while let Some(r) = rows.next()? {
                assert_eq!(r.get::<_, i64>(0)?, i64::try_from(offset)?);
                let len = usize::try_from(r.get::<_, i64>(1)?)?;
                assert!((1..=CHUNK).contains(&len));
                offset += len;
                assert!(expected.is_char_boundary(offset));
            }
            assert_eq!(offset, if size < CHUNK { 0 } else { expected.len() });
        }
    }
    store.shutdown()?;
    fs::remove_dir_all(root)?;
    Ok(())
}
