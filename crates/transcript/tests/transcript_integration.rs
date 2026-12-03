//! `auriga-transcript` 集成验收测试（覆盖 `TRNS-001`~`TRNS-005`）。

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use auriga_contract::{
    ApprovalCardPayload, ApprovalCardStatus, DeltaMergeMode, PermissionOptionWire, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_transcript::{
    CURRENT_TRANSCRIPT_SCHEMA_VERSION, DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, TranscriptDeltaEntry,
    TranscriptError, TranscriptStore, TranscriptStoreConfig, TurnPageDirection,
};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

const CRASH_CHILD_ENV: &str = "AURIGA_TRANSCRIPT_CRASH_CHILD_DIR";

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    std::env::temp_dir().join(format!("auriga-trns-{label}-{}-{id:x}", std::process::id()))
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("读取文件失败：{e}"));
    let mut h = Sha256::new();
    h.update(&bytes);
    format!("{:x}", h.finalize())
}

fn make_entry(
    sid: &str,
    gen_val: TimelineGeneration,
    seq: u64,
    anchor: u64,
    turn_index: u32,
    merge_mode: DeltaMergeMode,
    text: &str,
) -> TranscriptDeltaEntry {
    let seq_nz = NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN);
    let anchor_nz = NonZeroU64::new(anchor).unwrap_or(NonZeroU64::MIN);
    let stamp = if seq == anchor {
        TimelineEventStamp::try_new_anchor(gen_val, seq_nz)
    } else {
        TimelineEventStamp::try_in_place_update(gen_val, seq_nz, anchor_nz)
    }
    .unwrap_or_else(|e| panic!("构造定序戳失败：{e}"));

    TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp,
        merge_mode,
        delta: TimelineDelta {
            item_key: format!("item-{anchor}"),
            kind: TimelineItemKind::AssistantMessage,
            turn_index,
            is_complete: false,
            text_delta: Some(text.to_owned()),
            approval_card: None,
        },
    }
}

#[test]
fn trns_001_incremental_vacuum_init_and_newer_schema_protection() {
    let root = unique_temp_dir("trns001");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("初始化 transcript.db 失败：{e}"));
    let gen1 = TimelineGeneration::new(0x1111, 1);
    store
        .mark_session_active("sess-init")
        .unwrap_or_else(|e| panic!("{e}"));
    let acc = store
        .append_delta(make_entry(
            "sess-init",
            gen1,
            1,
            1,
            0,
            DeltaMergeMode::Append,
            "hello",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(acc, auriga_transcript::WriteAcceptance::Queued);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let auto_vacuum: i64 = conn
        .query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))
        .unwrap_or(-1);
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
        .unwrap_or_default();
    let user_ver: u32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(auto_vacuum, 2, "auto_vacuum 必须为 INCREMENTAL (2)");
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
    assert_eq!(user_ver, CURRENT_TRANSCRIPT_SCHEMA_VERSION);
    drop(conn);

    let newer_db = root.join("newer_transcript.db");
    let newer_blobs = root.join("newer_blobs");
    {
        let c = Connection::open(&newer_db).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch(
            "CREATE TABLE keep_history (id INTEGER PRIMARY KEY, body TEXT);
             INSERT INTO keep_history (id, body) VALUES (1, 'precious');
             PRAGMA user_version = 99;",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    let before_hash = sha256_file(&newer_db);
    let err = TranscriptStore::open(&newer_db, &newer_blobs, TranscriptStoreConfig::default())
        .err()
        .unwrap_or_else(|| panic!("高版本库必须拒绝打开"));
    assert!(
        matches!(
            err,
            TranscriptError::IncompatibleNewerSchema {
                found: 99,
                supported: 1
            }
        ),
        "实际返回：{err:?}"
    );
    let after_hash = sha256_file(&newer_db);
    assert_eq!(before_hash, after_hash, "高版本拒启不得改写任何字节");

    let c_verify = Connection::open_with_flags(&newer_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let body: String = c_verify
        .query_row("SELECT body FROM keep_history WHERE id = 1;", [], |r| {
            r.get(0)
        })
        .unwrap_or_default();
    assert_eq!(body, "precious");
    drop(c_verify);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trns_002_coalescing_sticky_replace_and_bidirectional_turn_paging() {
    let root = unique_temp_dir("trns002");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let cfg = TranscriptStoreConfig {
        queue_capacity: 256,
        flush_window: Duration::from_millis(40),
        max_batch_size: 64,
        orphan_tmp_grace: Duration::from_secs(60),
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));

    let gen1 = TimelineGeneration::new(0x2222, 1);
    let gen2 = TimelineGeneration::new(0x2222, 2);

    seed_trns_002_events(&store, gen1, gen2);
    verify_trns_002_pages(&store, gen1, gen2);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn seed_trns_002_events(
    store: &TranscriptStore,
    gen1: TimelineGeneration,
    gen2: TimelineGeneration,
) {
    for (seq, anchor, turn, mode, txt) in [
        (10, 10, 0, DeltaMergeMode::Append, "Hello "),
        (11, 10, 0, DeltaMergeMode::Append, "Auriga"),
        (12, 10, 0, DeltaMergeMode::Append, "!"),
        (13, 13, 1, DeltaMergeMode::Replace, "draft"),
        (14, 13, 1, DeltaMergeMode::Append, " v2"),
    ] {
        let _ = store.append_delta(make_entry("s1", gen1, seq, anchor, turn, mode, txt));
    }

    std::thread::sleep(Duration::from_millis(100));
    for (seq, anchor, turn, mode, txt) in [
        (15, 10, 0, DeltaMergeMode::Append, " More"),
        (16, 13, 1, DeltaMergeMode::Append, " final"),
        (17, 17, 2, DeltaMergeMode::Append, "turn2"),
        (18, 18, 3, DeltaMergeMode::Append, "turn3"),
    ] {
        let _ = store.append_delta(make_entry("s1", gen1, seq, anchor, turn, mode, txt));
    }
    let _ = store.append_delta(make_entry(
        "s1",
        gen2,
        10,
        10,
        0,
        DeltaMergeMode::Append,
        "gen2-isolated",
    ));
    store
        .flush_session_clean("s1")
        .unwrap_or_else(|e| panic!("{e}"));
}

fn verify_trns_002_pages(
    store: &TranscriptStore,
    gen1: TimelineGeneration,
    gen2: TimelineGeneration,
) {
    let f1 = store
        .query_turns_page("s1", gen1, TurnPageDirection::ForwardFromFirst, None, 2)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f1.items.len(), 2);
    assert_eq!(f1.items[0].turn_index, 0);
    assert_eq!(f1.items[0].text, "Hello Auriga! More");
    assert_eq!(f1.items[0].merge_mode, DeltaMergeMode::Append);
    assert_eq!(f1.items[0].event_seq, 15);
    assert_eq!(f1.items[1].turn_index, 1);
    assert_eq!(f1.items[1].text, "draft v2 final");
    assert_eq!(
        f1.items[1].merge_mode,
        DeltaMergeMode::Replace,
        "跨批 Append 遇库内 Replace 必须保持文本完整且粘滞 Replace"
    );
    assert_eq!(f1.next_cursor_turn, Some(2));

    let f2 = store
        .query_turns_page(
            "s1",
            gen1,
            TurnPageDirection::ForwardFromFirst,
            f1.next_cursor_turn,
            2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f2.items.len(), 2);
    assert_eq!(f2.items[0].turn_index, 2);
    assert_eq!(f2.items[1].turn_index, 3);
    assert_eq!(f2.next_cursor_turn, None);

    let b1 = store
        .query_turns_page("s1", gen1, TurnPageDirection::BackwardFromLatest, None, 2)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(b1.items.len(), 2);
    assert_eq!(b1.items[0].turn_index, 2);
    assert_eq!(b1.items[1].turn_index, 3);
    assert_eq!(b1.next_cursor_turn, Some(1));

    let b2 = store
        .query_turns_page(
            "s1",
            gen1,
            TurnPageDirection::BackwardFromLatest,
            b1.next_cursor_turn,
            2,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(b2.items.len(), 2);
    assert_eq!(b2.items[0].turn_index, 0);
    assert_eq!(b2.items[1].turn_index, 1);
    assert_eq!(b2.next_cursor_turn, None);

    let g2_page = store
        .query_turns_page("s1", gen2, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(g2_page.items.len(), 1);
    assert_eq!(g2_page.items[0].text, "gen2-isolated");
}

#[test]
fn trns_003_queue_full_and_write_failure_nonblocking_gap() {
    let root = unique_temp_dir("trns003");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let cfg = TranscriptStoreConfig {
        queue_capacity: 2,
        flush_window: Duration::from_millis(20),
        max_batch_size: 16,
        orphan_tmp_grace: Duration::from_secs(60),
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));

    let gen_sat = TimelineGeneration::new(0x3333, 1);
    let gen_fail = TimelineGeneration::new(0x3333, 2);
    let gen_ok = TimelineGeneration::new(0x3333, 3);

    exercise_queue_saturation(&store, gen_sat);

    store.inject_fail_next_write_for_test();
    let acc_fail = store
        .append_delta(make_entry(
            "sess-fail",
            gen_fail,
            1,
            1,
            0,
            DeltaMergeMode::Append,
            "will-fail",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(acc_fail, auriga_transcript::WriteAcceptance::Queued);
    std::thread::sleep(Duration::from_millis(80));

    let _ = store.append_delta(make_entry(
        "sess-fail",
        gen_fail,
        2,
        2,
        0,
        DeltaMergeMode::Append,
        "later-ok",
    ));
    let _ = store.append_delta(make_entry(
        "sess-clean",
        gen_ok,
        1,
        1,
        0,
        DeltaMergeMode::Append,
        "healthy",
    ));

    store
        .flush_session_clean("sess-fail")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let reopened = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let r_sat = reopened
        .recovery_snapshot("sess-sat")
        .unwrap_or_else(|e| panic!("{e}"));
    let r_fail = reopened
        .recovery_snapshot("sess-fail")
        .unwrap_or_else(|e| panic!("{e}"));
    let r_ok = reopened
        .recovery_snapshot("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(r_sat.watermark.is_some_and(|w| w.has_write_gap));
    assert!(r_fail.watermark.is_some_and(|w| w.has_write_gap));
    assert_eq!(
        r_ok.watermark.map(|w| w.has_write_gap),
        Some(false),
        "正常对照会话不得被污染缺口标记"
    );
    reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let _ = fs::remove_dir_all(&root);
}

fn exercise_queue_saturation(store: &TranscriptStore, gen_sat: TimelineGeneration) {
    store.set_block_writer_for_test(true);
    let start = Instant::now();
    let mut dropped = 0_usize;
    for i in 1..=64_u64 {
        let acc = store
            .append_delta(make_entry(
                "sess-sat",
                gen_sat,
                i,
                i,
                0,
                DeltaMergeMode::Append,
                "burst",
            ))
            .unwrap_or_else(|e| panic!("{e}"));
        if acc == auriga_transcript::WriteAcceptance::DroppedWithWriteGap {
            dropped += 1;
        }
    }
    assert!(
        start.elapsed() < Duration::from_millis(200),
        "队列饱和投递绝不能阻塞上游线程"
    );
    assert!(dropped >= 60);
    store.set_block_writer_for_test(false);
    // 等待写线程从阻塞门闩恢复并彻底排空饱和队列及落盘缺口，避免污染后续独立测试路径。
    store
        .flush_session_clean("sess-sat")
        .unwrap_or_else(|e| panic!("{e}"));

    let sat_snap = store
        .recovery_snapshot("sess-sat")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(sat_snap.watermark.is_some_and(|w| w.has_write_gap));
}

#[test]
fn trns_004_dirty_table_crash_isolation_and_corrupt_degradation() {
    if let Ok(dir_str) = std::env::var(CRASH_CHILD_ENV) {
        let root = PathBuf::from(dir_str);
        let store = TranscriptStore::open(
            root.join("transcript.db"),
            root.join("blobs"),
            TranscriptStoreConfig::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let gen_a = TimelineGeneration::new(0x4444, 1);
        let gen_b = TimelineGeneration::new(0x4444, 2);

        store
            .mark_session_active("A")
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .mark_session_active("B")
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = store.append_delta(make_entry(
            "A",
            gen_a,
            1,
            1,
            0,
            DeltaMergeMode::Append,
            "dirty-a",
        ));
        let _ = store.append_delta(make_entry(
            "B",
            gen_b,
            5,
            5,
            0,
            DeltaMergeMode::Append,
            "clean-b",
        ));
        store
            .flush_session_clean("B")
            .unwrap_or_else(|e| panic!("{e}"));
        std::mem::forget(store);
        std::process::exit(0);
    }

    let root = unique_temp_dir("trns004");
    assert!(fs::create_dir_all(&root).is_ok());
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
    let status = std::process::Command::new(exe)
        .args([
            "--exact",
            "trns_004_dirty_table_crash_isolation_and_corrupt_degradation",
        ])
        .env(CRASH_CHILD_ENV, root.to_string_lossy().as_ref())
        .status()
        .unwrap_or_else(|e| panic!("拉起崩溃模拟子进程失败：{e}"));
    assert!(status.success());

    let store = TranscriptStore::open(
        root.join("transcript.db"),
        root.join("blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let snap_a = store
        .recovery_snapshot("A")
        .unwrap_or_else(|e| panic!("{e}"));
    let snap_b = store
        .recovery_snapshot("B")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(snap_a.is_dirty, "未排空会话 A 必须保持 dirty");
    assert!(!snap_b.is_dirty, "已排空冷会话 B 不得被异常重启误伤");
    assert_eq!(snap_b.watermark.map(|w| w.last_event_seq), Some(5));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let corrupt_db = root.join("corrupt.db");
    fs::write(&corrupt_db, b"NOT_A_VALID_SQLITE_FILE_HEADER_GARBAGE")
        .unwrap_or_else(|e| panic!("{e}"));
    let open_corrupt = TranscriptStore::open(
        &corrupt_db,
        root.join("cblobs"),
        TranscriptStoreConfig::default(),
    );
    assert!(matches!(
        open_corrupt,
        Err(TranscriptError::CorruptDatabase { .. })
    ));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trns_005_blob_atomic_traversal_purge_and_hard_delete_vacuum() {
    let root = unique_temp_dir("trns005");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    let cfg = TranscriptStoreConfig {
        queue_capacity: 256,
        flush_window: Duration::from_millis(10),
        max_batch_size: 32,
        orphan_tmp_grace: Duration::from_secs(30),
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));

    let payload = b"0123456789abcdef-auriga-blob-content";
    let valid_id = "deadbeef0123456789abcdef";
    let meta = store
        .put_blob(valid_id, Some("sess-x"), "text/plain", payload, None)
        .unwrap_or_else(|e| panic!("合法 Blob 写入失败：{e}"));
    assert_eq!(meta.byte_len, payload.len() as u64);
    assert_eq!(
        store.read_blob_range(valid_id, 10, 6).ok().as_deref(),
        Some(b"abcdef".as_slice())
    );

    let expired_id = "expired0123456789abcdef01";
    let fresh_id = "fresh0123456789abcdef0123";
    let now_ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let _ = store.put_blob(expired_id, None, "image/png", b"old", Some(now_ms - 10_000));
    let _ = store.put_blob(fresh_id, None, "image/png", b"new", Some(now_ms + 600_000));

    let orphan_tmp = blobs_dir.join(".tmp-orphan");
    fs::write(&orphan_tmp, b"partial").unwrap_or_else(|e| panic!("{e}"));
    let purged = store
        .purge_expired_ephemeral_blobs(now_ms + 120_000)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(purged >= 2);
    assert!(!orphan_tmp.exists());
    assert!(matches!(
        store.read_blob_range(expired_id, 0, 10),
        Err(TranscriptError::BlobNotFound)
    ));
    assert_eq!(
        store.read_blob_range(fresh_id, 0, 10).ok().as_deref(),
        Some(b"new".as_slice())
    );

    verify_blob_traversal_rejected(&store);
    verify_hard_delete_vacuum(&store, &db_path, valid_id);

    let _ = fs::remove_dir_all(&root);
}

fn verify_blob_traversal_rejected(store: &TranscriptStore) {
    for bad in [
        "../escape",
        "a/b/c/d/e/f/g/h",
        r"a\b\c\d\e\f\g\h",
        r"C:\evil_blob_path_12345",
        "short",
        "valid_underscore_not_allowed_1234",
        "deadbeef\0nullbyte123456",
    ] {
        assert!(matches!(
            store.put_blob(bad, None, "text/plain", b"x", None),
            Err(TranscriptError::InvalidBlobId)
        ));
        assert!(matches!(
            store.read_blob_range(bad, 0, 4),
            Err(TranscriptError::InvalidBlobId)
        ));
    }
}

fn verify_hard_delete_vacuum(store: &TranscriptStore, db_path: &Path, valid_id: &str) {
    let gen_x = TimelineGeneration::new(0x5555, 1);
    let gen_y = TimelineGeneration::new(0x5555, 2);
    let big_chunk = "A".repeat(4096);
    for seq in 1..=20_u64 {
        let _ = store.append_delta(make_entry(
            "sess-x",
            gen_x,
            seq,
            seq,
            0,
            DeltaMergeMode::Append,
            &big_chunk,
        ));
    }
    let _ = store.append_delta(make_entry(
        "sess-y",
        gen_y,
        1,
        1,
        0,
        DeltaMergeMode::Append,
        "keep-y",
    ));
    store
        .flush_session_clean("sess-x")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("sess-y")
        .unwrap_or_else(|e| panic!("{e}"));

    let ro = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let _ = ro.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let pages_before: i64 = ro
        .query_row("PRAGMA page_count;", [], |r| r.get(0))
        .unwrap_or(0);
    drop(ro);
    assert!(
        pages_before >= 16,
        "写入 >=80 KiB 后主库应跨越至少 16 页，实际：{pages_before}"
    );

    store
        .delete_session_hard("sess-x")
        .unwrap_or_else(|e| panic!("{e}"));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    assert!(matches!(
        store.read_blob_range(valid_id, 0, 10),
        Err(TranscriptError::BlobNotFound)
    ));

    let verify = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    let _ = verify.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let av_after: i64 = verify
        .query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))
        .unwrap_or(-1);
    let freelist_after: i64 = verify
        .query_row("PRAGMA freelist_count;", [], |r| r.get(0))
        .unwrap_or(-1);
    let pages_after: i64 = verify
        .query_row("PRAGMA page_count;", [], |r| r.get(0))
        .unwrap_or(0);
    let y_count: i64 = verify
        .query_row(
            "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = 'sess-y';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(
        freelist_after, 0,
        "incremental_vacuum 后空闲页应归零 (auto_vacuum={av_after}, before={pages_before}, after={pages_after})"
    );
    assert!(
        pages_after < pages_before,
        "增量真空回收后数据库总页数应真实缩减：before={pages_before}, after={pages_after}"
    );
    assert_eq!(y_count, 1, "硬删除 sess-x 不得影响保留会话 sess-y");
}

#[test]
fn trns_006_ephemeral_blob_size_cap_anti_overwrite_and_atomic_claim() {
    assert_eq!(
        TranscriptStoreConfig::default().max_ephemeral_blob_bytes,
        16 * 1024 * 1024
    );
    assert_eq!(DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, 16 * 1024 * 1024);

    let root = unique_temp_dir("trns006");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let limit = 64_usize;
    let cfg = TranscriptStoreConfig {
        max_ephemeral_blob_bytes: limit,
        ..TranscriptStoreConfig::default()
    };
    let store = TranscriptStore::open(&db_path, &blobs_dir, cfg).unwrap_or_else(|e| panic!("{e}"));

    let now_ms = 1_700_000_000_000_i64;
    let valid_exp = now_ms + 60_000;
    let expired_exp = now_ms - 1_000;

    verify_trns_006_size_limits(&store, limit, valid_exp);
    verify_trns_006_conflict_and_claim(&store, &db_path, now_ms, valid_exp, expired_exp);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_trns_006_size_limits(store: &TranscriptStore, limit: usize, valid_exp: i64) {
    let exact_bytes = vec![0x41_u8; limit];
    let over_bytes = vec![0x42_u8; limit + 1];
    let exact_id = "blob-exact-000000001";
    let over_id = "blob-over-0000000002";

    let exact_meta = store
        .stage_ephemeral_blob(
            exact_id,
            "client-a",
            "application/octet-stream",
            &exact_bytes,
            valid_exp,
        )
        .unwrap_or_else(|e| panic!("恰好等于上限应暂存成功：{e}"));
    let mut hasher = Sha256::new();
    hasher.update(&exact_bytes);
    assert_eq!(exact_meta.sha256_hex, format!("{:x}", hasher.finalize()));
    assert!(exact_meta.is_ephemeral);
    assert_eq!(exact_meta.owner_client_id.as_deref(), Some("client-a"));

    let over_err = store
        .stage_ephemeral_blob(
            over_id,
            "client-a",
            "application/octet-stream",
            &over_bytes,
            valid_exp,
        )
        .err()
        .unwrap_or_else(|| panic!("超过单附件硬上限必须拒绝"));
    assert!(matches!(
        over_err,
        TranscriptError::PayloadTooLarge {
            byte_len: 65,
            limit_bytes: 64
        }
    ));
    assert!(matches!(
        store.read_blob_range(over_id, 0, 16),
        Err(TranscriptError::BlobNotFound)
    ));
}

fn verify_trns_006_conflict_and_claim(
    store: &TranscriptStore,
    db_path: &Path,
    now_ms: i64,
    valid_exp: i64,
    expired_exp: i64,
) {
    let a1 = "blob-a1-000000000001";
    let a2 = "blob-a2-000000000002";
    let b1 = "blob-b1-000000000003";
    let a_exp = "blob-exp-00000000004";
    let missing = "blob-miss-0000000005";

    let a1_payload = b"client-a-precious-payload-1";
    let a2_payload = b"client-a-precious-payload-2";
    store
        .stage_ephemeral_blob(a1, "client-a", "text/plain", a1_payload, valid_exp)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .stage_ephemeral_blob(a2, "client-a", "text/plain", a2_payload, valid_exp)
        .unwrap_or_else(|e| panic!("{e}"));

    let collision_err = store
        .stage_ephemeral_blob(a1, "client-b", "text/plain", b"tampered", valid_exp)
        .err()
        .unwrap_or_else(|| panic!("碰撞他人临时 Blob 必须拒绝"));
    assert!(matches!(
        collision_err,
        TranscriptError::BlobConflict { .. }
    ));
    assert_eq!(
        store.read_blob_range(a1, 0, 128).ok().as_deref(),
        Some(a1_payload.as_slice())
    );

    store
        .stage_ephemeral_blob(b1, "client-b", "text/plain", b"client-b-data", valid_exp)
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .stage_ephemeral_blob(a_exp, "client-a", "text/plain", b"expired", expired_exp)
        .unwrap_or_else(|e| panic!("{e}"));

    for bad_combo in [
        vec![a1.to_owned(), b1.to_owned()],
        vec![a1.to_owned(), a_exp.to_owned()],
        vec![a1.to_owned(), missing.to_owned()],
    ] {
        let claim_err = store
            .claim_for_session(&bad_combo, "sess-1", "client-a", now_ms)
            .err()
            .unwrap_or_else(|| panic!("非法组合 {bad_combo:?} 必须回滚拒绝"));
        assert!(matches!(
            claim_err,
            TranscriptError::BlobLeaseError { .. } | TranscriptError::BlobNotFound
        ));
        assert_blob_row_state(db_path, a1, None, 1, Some(valid_exp));
    }

    let claimed = store
        .claim_for_session(
            &[a1.to_owned(), a2.to_owned()],
            "sess-1",
            "client-a",
            now_ms,
        )
        .unwrap_or_else(|e| panic!("合法组合应转正成功：{e}"));
    assert_eq!(claimed.len(), 2);
    assert!(
        claimed
            .iter()
            .all(|m| !m.is_ephemeral && m.expires_at_ms.is_none())
    );
    assert_blob_row_state(db_path, a1, Some("sess-1"), 0, None);
    assert_blob_row_state(db_path, a2, Some("sess-1"), 0, None);

    let overwrite_claimed_err = store
        .stage_ephemeral_blob(a1, "client-a", "text/plain", b"overwrite", valid_exp + 1000)
        .err()
        .unwrap_or_else(|| panic!("已转正持久 Blob 禁止再被临时覆写"));
    assert!(matches!(
        overwrite_claimed_err,
        TranscriptError::BlobConflict { .. }
    ));
    assert_eq!(
        store.read_blob_range(a1, 0, 128).ok().as_deref(),
        Some(a1_payload.as_slice())
    );
}

fn assert_blob_row_state(
    db_path: &Path,
    blob_id: &str,
    expected_sid: Option<&str>,
    expected_eph: i64,
    expected_exp: Option<i64>,
) {
    let ro = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let (sid, is_eph, exp): (Option<String>, i64, Option<i64>) = ro
        .query_row(
            "SELECT root_session_id, is_ephemeral, expires_at_ms FROM blobs WHERE blob_id = ?1",
            rusqlite::params![blob_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sid.as_deref(), expected_sid);
    assert_eq!(is_eph, expected_eph);
    assert_eq!(exp, expected_exp);
}

#[test]
fn trns_007_idempotent_release_owner_disconnect_cleanup_and_ttl_purge() {
    let root = unique_temp_dir("trns007");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));

    let now_ms = 1_700_000_000_000_i64;
    let tmp1 = "blob-tmp-1-0000000000";
    let tmp2 = "blob-tmp-2-0000000000";
    let claimed_id = "blob-claimed-1-000000";
    let ttl_expired = "blob-ttl-expired-0000";
    let ttl_fresh = "blob-ttl-fresh-000000";

    for (id, owner, data, exp) in [
        (tmp1, "client-a", b"tmp1".as_slice(), now_ms + 60_000),
        (tmp2, "client-a", b"tmp2".as_slice(), now_ms + 60_000),
        (
            claimed_id,
            "client-a",
            b"claimed-keep".as_slice(),
            now_ms + 60_000,
        ),
        (
            ttl_expired,
            "client-b",
            b"ttl-old".as_slice(),
            now_ms + 5_000,
        ),
        (
            ttl_fresh,
            "client-b",
            b"ttl-keep".as_slice(),
            now_ms + 120_000,
        ),
    ] {
        store
            .stage_ephemeral_blob(id, owner, "text/plain", data, exp)
            .unwrap_or_else(|e| panic!("{e}"));
    }

    store
        .claim_for_session(&[claimed_id.to_owned()], "sess-1", "client-a", now_ms)
        .unwrap_or_else(|e| panic!("{e}"));

    verify_trns_007_release_and_purge(
        &store,
        tmp1,
        tmp2,
        claimed_id,
        ttl_expired,
        ttl_fresh,
        now_ms,
    );

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_trns_007_release_and_purge(
    store: &TranscriptStore,
    tmp1: &str,
    tmp2: &str,
    claimed_id: &str,
    ttl_expired: &str,
    ttl_fresh: &str,
    now_ms: i64,
) {
    let unauth_release = store
        .release_ephemeral(tmp1, "client-b")
        .err()
        .unwrap_or_else(|| panic!("越权释放必须拒绝"));
    assert!(matches!(
        unauth_release,
        TranscriptError::BlobLeaseError { .. }
    ));

    store
        .release_ephemeral(tmp1, "client-a")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.read_blob_range(tmp1, 0, 16),
        Err(TranscriptError::BlobNotFound)
    ));
    store
        .release_ephemeral(tmp1, "client-a")
        .unwrap_or_else(|e| panic!("重复释放必须幂等成功：{e}"));

    let release_claimed_err = store
        .release_ephemeral(claimed_id, "client-a")
        .err()
        .unwrap_or_else(|| panic!("已转正 Blob 不得被释放"));
    assert!(matches!(
        release_claimed_err,
        TranscriptError::BlobLeaseError { .. }
    ));

    let released_count = store
        .release_owner_leases("client-a")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(released_count, 1);
    assert!(matches!(
        store.read_blob_range(tmp2, 0, 16),
        Err(TranscriptError::BlobNotFound)
    ));
    assert_eq!(
        store.read_blob_range(claimed_id, 0, 32).ok().as_deref(),
        Some(b"claimed-keep".as_slice())
    );

    let purged = store
        .purge_expired_ephemeral_blobs(now_ms + 10_000)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(purged, 1);
    assert!(matches!(
        store.read_blob_range(ttl_expired, 0, 16),
        Err(TranscriptError::BlobNotFound)
    ));
    assert_eq!(
        store.read_blob_range(ttl_fresh, 0, 16).ok().as_deref(),
        Some(b"ttl-keep".as_slice())
    );
    assert_eq!(
        store.read_blob_range(claimed_id, 0, 32).ok().as_deref(),
        Some(b"claimed-keep".as_slice())
    );
}

#[test]
fn legacy_v1_schema_backfills_missing_columns_and_persists_approval_card() {
    let root = unique_temp_dir("trns_compat");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    seed_legacy_v1_transcript_db(&db_path);

    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("旧库应平滑补列打开：{e}"));

    let now_ms = 1_700_000_000_000_i64;
    store
        .stage_ephemeral_blob(
            "blob-compat-0000001",
            "local:owner",
            "text/plain",
            b"ok",
            now_ms + 30_000,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    let gen1 = TimelineGeneration::new(0x7777, 1);
    let stamp1 =
        TimelineEventStamp::try_new_anchor(gen1, NonZeroU64::MIN).unwrap_or_else(|e| panic!("{e}"));
    let card = ApprovalCardPayload {
        approval_id: "appr-1".to_owned(),
        tool_call_id: "tc-1".to_owned(),
        tool_name: "shell.exec".to_owned(),
        status: ApprovalCardStatus::Pending,
        selected_option_id: None,
        options: vec![PermissionOptionWire {
            option_id: "42".to_owned(),
            option_id_raw_json: "42".to_owned(),
            label: Some("Allow".to_owned()),
            kind: Some("allow_once".to_owned()),
            raw_json: r#"{"optionId":42,"name":"Allow"}"#.to_owned(),
        }],
    };

    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "sess-card".to_owned(),
        stamp: stamp1,
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            item_key: "approval:appr-1".to_owned(),
            kind: TimelineItemKind::ApprovalCard,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("等待审批".to_owned()),
            approval_card: Some(card.clone()),
        },
    });
    store
        .flush_session_clean("sess-card")
        .unwrap_or_else(|e| panic!("{e}"));

    let page = store
        .query_turns_page(
            "sess-card",
            gen1,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].approval_card, Some(card));

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn seed_legacy_v1_transcript_db(db_path: &Path) {
    let c = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
    c.execute_batch(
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
           PRIMARY KEY (root_session_id, generation, anchor_seq)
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
           created_at_ms INTEGER NOT NULL
         );
         PRAGMA user_version = 1;",
    )
    .unwrap_or_else(|e| panic!("{e}"));
}
