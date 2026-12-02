//! `auriga-transcript` 集成验收测试（覆盖 `TRNS-001`~`TRNS-005`）。

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use auriga_contract::{
    DeltaMergeMode, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_transcript::{
    CURRENT_TRANSCRIPT_SCHEMA_VERSION, TranscriptDeltaEntry, TranscriptError, TranscriptStore,
    TranscriptStoreConfig, TurnPageDirection,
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
