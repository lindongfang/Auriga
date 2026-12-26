//! `auriga-transcript-store` 集成验收测试（覆盖 `TRNS-001`~`TRNS-009`）。

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, DeltaMergeMode, PermissionOptionWire,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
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
            display: None,
            item_key: format!("item-{anchor}"),
            kind: TimelineItemKind::AssistantMessage,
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
    assert_eq!(acc, auriga_transcript_store::WriteAcceptance::Queued);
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
                supported: CURRENT_TRANSCRIPT_SCHEMA_VERSION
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
    let fail_call_start = Instant::now();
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
    let fail_call_elapsed = fail_call_start.elapsed();
    assert_eq!(acc_fail, auriga_transcript_store::WriteAcceptance::Queued);
    assert!(
        fail_call_elapsed < Duration::from_millis(20),
        "写入故障路径单笔 append_delta 调用不得阻塞调用方，实际：{fail_call_elapsed:?}"
    );
    // 故障注入作用于整个下一批。先确认首笔失败，再投递后续增量和健康对照。
    let assert_first_gap = || {
        let Err(TranscriptError::DrainIncomplete {
            first_seq,
            last_seq,
        }) = store.flush_session_clean("sess-fail")
        else {
            panic!("故障会话必须报告未完成的写入");
        };
        assert_eq!((first_seq, last_seq), (1, 1));
    };
    assert_first_gap();

    for (root, generation, seq, text) in [
        ("sess-fail", gen_fail, 2, "later-ok"),
        ("sess-clean", gen_ok, 1, "healthy"),
    ] {
        let accepted = store
            .append_delta(make_entry(
                root,
                generation,
                seq,
                seq,
                0,
                DeltaMergeMode::Append,
                text,
            ))
            .expect("投递后续增量");
        assert_eq!(accepted, auriga_transcript_store::WriteAcceptance::Queued);
    }

    assert_first_gap();
    store
        .flush_session_clean("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));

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
    assert!(r_fail.is_dirty);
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
    let mut per_call_ns = Vec::with_capacity(64);
    for i in 1..=64_u64 {
        let call_t0 = Instant::now();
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
        per_call_ns.push(call_t0.elapsed().as_nanos());
        if acc == auriga_transcript_store::WriteAcceptance::DroppedWithWriteGap {
            dropped += 1;
        }
    }
    per_call_ns.sort_unstable();
    let p50_ns = per_call_ns[per_call_ns.len() / 2];
    let max_ns = *per_call_ns.last().expect("max sample");
    assert!(
        p50_ns < 1_000_000,
        "TRNS-003 队列饱和单笔中位耗时必须保持亚毫秒级非阻塞，实际 p50_ns={p50_ns} max_ns={max_ns}"
    );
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

fn leave_originals_pending(store: &TranscriptStore, gen_a: TimelineGeneration) {
    // D-18：长原文已入队，写线程尚未提交就中断。重启后只能承认前一个水位。
    let mut pending = make_entry(
        "A",
        gen_a,
        2,
        2,
        0,
        DeltaMergeMode::Replace,
        &"z".repeat(700_022),
    );
    pending.delta.kind = TimelineItemKind::Unknown;
    assert_eq!(
        store.append_delta(pending).expect("queue"),
        auriga_transcript_store::WriteAcceptance::Queued
    );
    let mut more = make_entry("A", gen_a, 3, 2, 0, DeltaMergeMode::Append, "tail");
    more.delta.kind = TimelineItemKind::Unknown;
    assert_eq!(
        store.append_delta(more).expect("append"),
        auriga_transcript_store::WriteAcceptance::Queued
    );
    assert_eq!(
        store.run_idle_maintenance(1).expect("fence").skip_reason,
        Some("pending_batch")
    );
    store.set_block_writer_for_test(true);
}

#[test]
fn trns_004_dirty_table_crash_isolation_and_corrupt_degradation() {
    if let Ok(dir_str) = std::env::var(CRASH_CHILD_ENV) {
        let root = PathBuf::from(dir_str);
        let store = TranscriptStore::open(
            root.join("transcript.db"),
            root.join("blobs"),
            TranscriptStoreConfig {
                flush_window: Duration::from_secs(30),
                ..Default::default()
            },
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
        leave_originals_pending(&store, gen_a);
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
    assert_eq!(snap_a.watermark.map(|w| w.last_event_seq), Some(1));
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

    // TRNS-006：在同组补充默认 16 MiB 真实硬上限边界（16 MiB 成功、16 MiB + 1 拒写且 SQL/磁盘零落盘）。
    verify_trns_006_default_16mib_hard_limit(&root, valid_exp);
    let _ = fs::remove_dir_all(&root);
}

fn verify_trns_006_default_16mib_hard_limit(root: &Path, valid_exp: i64) {
    let dir = root.join("default-16mib");
    let db_path = dir.join("transcript.db");
    let blobs_dir = dir.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("打开默认 16 MiB 库失败：{e}"));

    let limit = DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;
    let exact_id = "blob-16mib-exact-0001";
    let over_id = "blob-16mib-over-00002";
    let exact_bytes = vec![0x5A_u8; limit];
    let exact_meta = store
        .stage_ephemeral_blob(
            exact_id,
            "client-16m",
            "application/octet-stream",
            &exact_bytes,
            valid_exp,
        )
        .unwrap_or_else(|e| panic!("恰好 16 MiB 必须暂存成功：{e}"));
    assert_eq!(exact_meta.byte_len, limit as u64);
    assert_eq!(
        store.read_blob_range(exact_id, 0, 16).ok().as_deref(),
        Some(&exact_bytes[..16])
    );

    let mut over_bytes = exact_bytes;
    over_bytes.push(0x5B);
    let over_err = store
        .stage_ephemeral_blob(
            over_id,
            "client-16m",
            "application/octet-stream",
            &over_bytes,
            valid_exp,
        )
        .err()
        .unwrap_or_else(|| panic!("16 MiB + 1 必须拒绝"));
    assert!(matches!(
        over_err,
        TranscriptError::PayloadTooLarge {
            byte_len,
            limit_bytes
        } if byte_len == limit + 1 && limit_bytes == limit
    ));
    assert!(
        !auriga_transcript_store::blob_file_path(&blobs_dir, over_id)
            .expect("over blob path")
            .exists(),
        "超 16 MiB 拒写绝不可在磁盘 blobs_dir 落盘"
    );
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let over_blob_rows: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM blobs WHERE blob_id = ?1;",
            rusqlite::params![over_id],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let over_ref_rows: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1;",
            rusqlite::params![over_id],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    assert_eq!(over_blob_rows, 0, "超 16 MiB 拒写绝不可写入 blobs 表");
    assert_eq!(
        over_ref_rows, 0,
        "超 16 MiB 拒写绝不可写入 session_blob_refs 表"
    );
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

    // TRNS-007：关闭后直连 SQLite 逐表核验已释放与已过期清理项在 blobs 与 session_blob_refs 彻底清零，
    // 同主体 client-b 下未过期项与已转正项精确留存。
    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    for removed_id in [tmp1, tmp2, ttl_expired] {
        let b_cnt: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM blobs WHERE blob_id = ?1;",
                rusqlite::params![removed_id],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        let r_cnt: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1;",
                rusqlite::params![removed_id],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        assert_eq!(b_cnt, 0, "{removed_id} 在 blobs 表必须清零");
        assert_eq!(r_cnt, 0, "{removed_id} 在 session_blob_refs 表必须清零");
        assert!(
            !auriga_transcript_store::blob_file_path(&blobs_dir, removed_id)
                .expect("blob path")
                .exists(),
            "{removed_id} 磁盘文件必须清零"
        );
    }
    let fresh_rows: (i64, i64) = ro
        .query_row(
            "SELECT is_ephemeral, (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1)
             FROM blobs WHERE blob_id = ?1;",
            rusqlite::params![ttl_fresh],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("ttl_fresh row");
    assert_eq!(fresh_rows, (1, 0), "同主体未过期项必须保持临时态且 0 引用");
    let claimed_rows: (i64, i64) = ro
        .query_row(
            "SELECT is_ephemeral, (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1)
             FROM blobs WHERE blob_id = ?1;",
            rusqlite::params![claimed_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("claimed row");
    assert_eq!(claimed_rows, (0, 1), "已转正项必须保留且具 1 条会话引用");
    drop(ro);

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
        subagent_session_id: None,
    };

    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "sess-card".to_owned(),
        stamp: stamp1,
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "approval:appr-1".to_owned(),
            kind: TimelineItemKind::ApprovalCard,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("等待审批".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: Some(card.clone()),
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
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

#[test]
fn trns_008_v2_schema_migration_and_downgrade_protection() {
    let root = unique_temp_dir("trns008");
    let db_path = root.join("transcript_v1.db");
    let blobs_dir = root.join("blobs");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    seed_legacy_v1_transcript_db(&db_path);

    let gen1 = TimelineGeneration::new(0x8888, 1);
    {
        let c = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        let old_delta = serde_json::to_string(&TimelineDelta {
            display: None,
            item_key: "msg-v1".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("v1-preserved".to_owned()),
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
        c.execute(
            "INSERT INTO transcript_sessions (root_session_id, generation, last_event_seq, has_write_gap, updated_at_ms)
             VALUES (?1, ?2, 1, 0, 1000)",
            rusqlite::params!["s-v1", gen1.encode_token()],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        c.execute(
            "INSERT INTO transcript_events (root_session_id, generation, anchor_seq, event_seq, turn_index, item_kind, merge_mode, is_complete, payload_json)
             VALUES (?1, ?2, 1, 1, 0, 'assistant_message', 'append', 1, ?3)",
            rusqlite::params!["s-v1", gen1.encode_token(), old_delta],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        c.execute(
            "INSERT INTO blobs (blob_id, root_session_id, media_type, byte_len, sha256_hex, is_ephemeral, created_at_ms)
             VALUES ('blob-v1-keep', 's-v1', 'text/plain', 4, 'abcd', 0, 1000)",
            [],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("v1->v2 迁移必须成功：{e}"));
    let page = store
        .query_turns_page(
            "s-v1",
            gen1,
            TurnPageDirection::BackwardFromLatest,
            None,
            10,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].text, "v1-preserved");
    assert_eq!(page.items[0].subagent_session_id, None);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let user_ver: u32 = ro
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(user_ver, CURRENT_TRANSCRIPT_SCHEMA_VERSION);
    let has_side_table: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'session_subagents'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(has_side_table, 1);
    drop(ro);

    // 验证高版本只读零字节拒启（零 wal/shm）。
    let newer_db = root.join("newer_v99.db");
    {
        let c = Connection::open(&newer_db).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch("CREATE TABLE keep (id INTEGER); PRAGMA user_version = 99;")
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let before = sha256_file(&newer_db);
    let err = TranscriptStore::open(&newer_db, root.join("nb"), TranscriptStoreConfig::default())
        .err()
        .unwrap_or_else(|| panic!("v99 必须拒绝打开"));
    assert!(matches!(
        err,
        TranscriptError::IncompatibleNewerSchema {
            found: 99,
            supported: CURRENT_TRANSCRIPT_SCHEMA_VERSION
        }
    ));
    assert_eq!(sha256_file(&newer_db), before);
    assert!(!root.join("newer_v99.db-wal").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trns_009_subagents_side_table_scoped_paging_and_hard_delete() {
    let root = unique_temp_dir("trns009");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));

    let g1 = TimelineGeneration::new(0x9999, 1);
    seed_trns_009_tree(&store, g1);
    verify_trns_009_paging_and_subagents(&store, g1);
    verify_trns_009_keep_dirty_and_hard_delete(&store, &db_path, g1);

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_trns_009_paging_and_subagents(store: &TranscriptStore, g1: TimelineGeneration) {
    // TRNS-009：沿游标翻遍根会话全部倒序页直至 next_cursor_turn == None。
    let mut root_cursor = None;
    let mut root_turns = Vec::new();
    let mut root_pages = 0usize;
    loop {
        let page = store
            .query_turns_page_scoped(
                "root-1",
                g1,
                None,
                TurnPageDirection::BackwardFromLatest,
                root_cursor,
                1,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!page.items.is_empty());
        assert!(page.items.iter().all(|i| i.subagent_session_id.is_none()));
        root_turns.push(page.items[0].turn_index);
        root_pages += 1;
        root_cursor = page.next_cursor_turn;
        if root_cursor.is_none() {
            break;
        }
    }
    assert_eq!(root_pages, 2);
    assert_eq!(
        root_turns,
        vec![1, 0],
        "根会话倒序翻页必须不重不漏覆盖全部轮次"
    );

    // TRNS-009：沿游标翻遍子会话全部正序页直至 next_cursor_turn == None。
    let mut sub_cursor = None;
    let mut sub_turns = Vec::new();
    let mut sub_pages = 0usize;
    loop {
        let page = store
            .query_turns_page_scoped(
                "root-1",
                g1,
                Some("sub-alpha"),
                TurnPageDirection::ForwardFromFirst,
                sub_cursor,
                1,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!page.items.is_empty());
        assert!(
            page.items
                .iter()
                .all(|i| i.subagent_session_id.as_deref() == Some("sub-alpha"))
        );
        sub_turns.push(page.items[0].turn_index);
        sub_pages += 1;
        sub_cursor = page.next_cursor_turn;
        if sub_cursor.is_none() {
            break;
        }
    }
    assert_eq!(sub_pages, 2);
    assert_eq!(
        sub_turns,
        vec![0, 1],
        "子会话正序翻页必须不重不漏覆盖全部轮次"
    );

    assert!(matches!(
        store.query_turns_page_scoped(
            "root-1",
            g1,
            Some("  "),
            TurnPageDirection::ForwardFromFirst,
            None,
            10
        ),
        Err(TranscriptError::InvalidArgument { .. })
    ));
    assert!(matches!(
        store.list_subagents("root-1", g1, Some("")),
        Err(TranscriptError::InvalidArgument { .. })
    ));

    let root_subs = store
        .list_subagents("root-1", g1, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(root_subs.len(), 3);
    assert_eq!(root_subs[0].delegation_id, "del-1");
    assert_eq!(root_subs[0].subagent_session_id, "sub-alpha");
    assert!(root_subs[0].has_history);
    assert_eq!(root_subs[1].delegation_id, "del-2");
    assert_eq!(root_subs[1].subagent_session_id, "sub-alpha");
    assert!(root_subs[1].has_history);
    assert_eq!(root_subs[2].delegation_id, "del-empty");
    assert!(!root_subs[2].has_history);

    let nested_subs = store
        .list_subagents("root-1", g1, Some("sub-alpha"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(nested_subs.len(), 1);
    assert_eq!(nested_subs[0].delegation_id, "del-nested");
    assert_eq!(nested_subs[0].subagent_session_id, "sub-beta");
    assert!(nested_subs[0].has_history);
}

fn verify_trns_009_keep_dirty_and_hard_delete(
    store: &TranscriptStore,
    db_path: &Path,
    g1: TimelineGeneration,
) {
    store
        .mark_session_active("root-1")
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = store.append_delta(make_entry(
        "root-1",
        g1,
        12,
        12,
        2,
        DeltaMergeMode::Append,
        "keep-dirty",
    ));
    // 写入多页数据以便硬删除后验证增量真空确实降低 PRAGMA page_count。
    for seq in 13..=44_u64 {
        let mut bulk = make_entry(
            "root-1",
            g1,
            seq,
            seq,
            2,
            DeltaMergeMode::Append,
            &"R".repeat(3500),
        );
        bulk.delta.kind = auriga_protocol::TimelineItemKind::AssistantMessage;
        let _ = store.append_delta(bulk);
    }
    store
        .flush_pending_keep_dirty("root-1")
        .unwrap_or_else(|e| panic!("{e}"));
    let snap = store
        .recovery_snapshot("root-1")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(snap.is_dirty, "flush_pending_keep_dirty 不得移除脏标记");
    assert_eq!(snap.watermark.map(|w| w.last_event_seq), Some(44));

    let blob_id = "blobr10010123456789abcdef";
    store
        .put_blob(blob_id, Some("root-1"), "text/plain", b"hello", None)
        .unwrap_or_else(|e| panic!("{e}"));

    let ro = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let pages_before: i64 = ro
        .query_row("PRAGMA page_count;", [], |r| r.get(0))
        .unwrap_or(0);

    store
        .delete_session_hard("root-1")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        store
            .list_subagents("root-1", g1, None)
            .unwrap_or_default()
            .is_empty()
    );
    assert!(matches!(
        store.read_blob_range(blob_id, 0, 16),
        Err(TranscriptError::BlobNotFound)
    ));
    let r2_subs = store
        .list_subagents("root-2", g1, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r2_subs.len(), 1);

    // TRNS-009：逐表 SQL 核验 root-1 在全部相关表行数清零且 PRAGMA page_count 真实下降。
    for table in [
        "transcript_sessions",
        "transcript_events",
        "session_subagents",
        "active_dirty_sessions",
        "session_blob_refs",
        "blobs",
    ] {
        let cnt: i64 = ro
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE root_session_id = 'root-1';"),
                [],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        assert_eq!(cnt, 0, "硬删除后 {table} 中 root-1 行数必须清零");
    }
    let pages_after: i64 = ro
        .query_row("PRAGMA page_count;", [], |r| r.get(0))
        .unwrap_or(0);
    assert!(
        pages_after < pages_before,
        "硬删除多页会话后 PRAGMA page_count 必须下降：before={pages_before}, after={pages_after}"
    );
}

fn make_delegation_entry(
    root: &str,
    g1: TimelineGeneration,
    seq: u64,
    turn: u32,
    scope: Option<&str>,
    meta: (&str, &str, &str, Option<&str>, &str, SubagentStatus),
) -> TranscriptDeltaEntry {
    let (del_id, sub_id, parent_id, tc_id, title, status) = meta;
    make_scoped_entry(
        root,
        g1,
        seq,
        seq,
        turn,
        scope,
        TimelineItemKind::SubagentDelegation,
        del_id,
        Some(SubagentDelegationPayload {
            delegation_id: del_id.to_owned(),
            subagent_session_id: sub_id.to_owned(),
            parent_session_id: parent_id.to_owned(),
            parent_tool_call_id: tc_id.map(str::to_owned),
            title: title.to_owned(),
            status,
        }),
    )
}

fn seed_trns_009_tree(store: &TranscriptStore, g1: TimelineGeneration) {
    seed_trns_009_turn0(store, g1);
    seed_trns_009_turn1_and_root2(store, g1);
    store
        .flush_session_clean("root-1")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .flush_session_clean("root-2")
        .unwrap_or_else(|e| panic!("{e}"));
}

fn seed_trns_009_turn0(store: &TranscriptStore, g1: TimelineGeneration) {
    for entry in [
        make_scoped_entry(
            "root-1",
            g1,
            1,
            1,
            0,
            None,
            TimelineItemKind::UserPrompt,
            "root-t0",
            None,
        ),
        make_delegation_entry(
            "root-1",
            g1,
            2,
            0,
            None,
            (
                "del-1",
                "sub-alpha",
                "root-1",
                Some("tc-1"),
                "First Alpha",
                SubagentStatus::Running,
            ),
        ),
        make_scoped_entry(
            "root-1",
            g1,
            3,
            3,
            0,
            Some("sub-alpha"),
            TimelineItemKind::AssistantMessage,
            "alpha-t0",
            None,
        ),
        make_delegation_entry(
            "root-1",
            g1,
            4,
            0,
            Some("sub-alpha"),
            (
                "del-nested",
                "sub-beta",
                "sub-alpha",
                None,
                "Nested Beta",
                SubagentStatus::Completed,
            ),
        ),
        make_scoped_entry(
            "root-1",
            g1,
            5,
            5,
            0,
            Some("sub-beta"),
            TimelineItemKind::AssistantMessage,
            "beta-t0",
            None,
        ),
    ] {
        let _ = store.append_delta(entry);
    }
}

fn seed_trns_009_turn1_and_root2(store: &TranscriptStore, g1: TimelineGeneration) {
    for entry in [
        make_scoped_entry(
            "root-1",
            g1,
            6,
            6,
            1,
            None,
            TimelineItemKind::AssistantMessage,
            "root-t1",
            None,
        ),
        make_delegation_entry(
            "root-1",
            g1,
            7,
            1,
            None,
            (
                "del-2",
                "sub-alpha",
                "root-1",
                Some("tc-2"),
                "Second Alpha",
                SubagentStatus::Completed,
            ),
        ),
        make_scoped_entry(
            "root-1",
            g1,
            8,
            8,
            1,
            Some("sub-alpha"),
            TimelineItemKind::AssistantMessage,
            "alpha-t1",
            None,
        ),
        make_delegation_entry(
            "root-1",
            g1,
            9,
            0,
            None,
            (
                "del-empty",
                "sub-empty",
                "root-1",
                None,
                "Empty Sub",
                SubagentStatus::Cancelled,
            ),
        ),
        make_delegation_entry(
            "root-2",
            g1,
            1,
            0,
            None,
            (
                "del-r2",
                "sub-r2",
                "root-2",
                None,
                "Keep R2",
                SubagentStatus::Running,
            ),
        ),
    ] {
        let _ = store.append_delta(entry);
    }
}

#[allow(clippy::too_many_arguments)]
fn make_scoped_entry(
    sid: &str,
    gen_val: TimelineGeneration,
    seq: u64,
    anchor: u64,
    turn_index: u32,
    subagent_id: Option<&str>,
    kind: TimelineItemKind,
    text: &str,
    delegation: Option<SubagentDelegationPayload>,
) -> TranscriptDeltaEntry {
    let stamp = TimelineEventStamp::try_in_place_update(
        gen_val,
        NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN),
        NonZeroU64::new(anchor).unwrap_or(NonZeroU64::MIN),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp,
        merge_mode: if delegation.is_some() {
            DeltaMergeMode::Replace
        } else {
            DeltaMergeMode::Append
        },
        delta: TimelineDelta {
            display: None,
            item_key: format!("k-{anchor}"),
            kind,
            turn_index,
            is_complete: true,
            text_delta: Some(text.to_owned()),
            subagent_session_id: subagent_id.map(str::to_owned),
            delegation,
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
fn trns_010_next_turn_index_prevents_resume_turn_collision() {
    let root = unique_temp_dir("trns010");
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");
    let g1 = TimelineGeneration::new(0xA10, 1);
    let g2 = TimelineGeneration::new(0xA10, 2);

    {
        let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .mark_session_active("sess-resume")
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = store.append_delta(make_scoped_entry(
            "sess-resume",
            g1,
            1,
            1,
            0,
            None,
            TimelineItemKind::UserPrompt,
            "turn 0",
            None,
        ));
        let _ = store.append_delta(make_scoped_entry(
            "sess-resume",
            g1,
            2,
            2,
            1,
            None,
            TimelineItemKind::AssistantMessage,
            "turn 1",
            None,
        ));
        // 子会话写入更高 turn_index=9，绝不得污染根会话 next_turn_index。
        let _ = store.append_delta(make_scoped_entry(
            "sess-resume",
            g1,
            3,
            3,
            9,
            Some("sub-1"),
            TimelineItemKind::AssistantMessage,
            "sub turn 9",
            None,
        ));
        store
            .flush_session_clean("sess-resume")
            .unwrap_or_else(|e| panic!("{e}"));

        // 仅含子会话条目的无根条目会话应返回 next_turn_index == 0。
        store
            .mark_session_active("sess-sub-only")
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = store.append_delta(make_scoped_entry(
            "sess-sub-only",
            g2,
            1,
            1,
            5,
            Some("sub-only"),
            TimelineItemKind::AssistantMessage,
            "only sub",
            None,
        ));
        store
            .flush_session_clean("sess-sub-only")
            .unwrap_or_else(|e| panic!("{e}"));
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    let reopened = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let rec_resume = reopened
        .recovery_snapshot("sess-resume")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!rec_resume.is_dirty);
    let wm_resume = rec_resume
        .watermark
        .unwrap_or_else(|| panic!("应存在 sess-resume 水位"));
    assert_eq!(wm_resume.generation, g1);
    assert_eq!(wm_resume.next_turn_index, 2);

    let rec_sub_only = reopened
        .recovery_snapshot("sess-sub-only")
        .unwrap_or_else(|e| panic!("{e}"));
    let wm_sub_only = rec_sub_only
        .watermark
        .unwrap_or_else(|| panic!("应存在 sess-sub-only 水位"));
    assert_eq!(wm_sub_only.next_turn_index, 0);

    let rec_empty = reopened
        .recovery_snapshot("sess-empty")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!rec_empty.is_dirty);
    assert!(rec_empty.watermark.is_none());

    reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn trns_036_authorized_object_reuse_and_gc_retry() -> Result<(), Box<dyn std::error::Error>> {
    let root = unique_temp_dir("trns040");
    let db = root.join("transcript.db");
    let dir = root.join("blobs");
    let open = || TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default());
    let store = open()?;
    let id = "deadbeef0123456789abcdef";
    let ws = "ws-abcdef1234567890";
    let path = auriga_transcript_store::blob_file_path(&dir, id)?;
    for reserved in [
        "tz-abcdef1234567890",
        "df-abcdef1234567890",
        "cm-abcdef1234567890",
    ] {
        assert!(matches!(
            store.put_blob(reserved, Some("a"), "text/plain", b"bad", None),
            Err(TranscriptError::InvalidBlobId)
        ));
    }
    store.put_blob(id, Some("a"), "text/plain", b"hello", None)?;
    assert!(matches!(
        store.put_blob(id, Some("b"), "text/plain", b"changed", None),
        Err(TranscriptError::BlobConflict { .. })
    ));
    assert_eq!(fs::read(&path)?, b"hello");
    store.put_blob(id, Some("b"), "text/plain", b"hello", None)?;
    store.delete_session_hard("a")?;
    assert!(store.permits_sideband(id, "client", 100)?);
    store.delete_session_hard("b")?;
    assert!(!store.permits_sideband(id, "client", 100)?);
    store.stage_ephemeral_blob(
        ws,
        "__auriga_workspace_readonly__",
        "text/plain",
        b"work",
        i64::MAX,
    )?;
    assert!(store.permits_sideband(ws, "client", 100)?);
    assert!(!store.permits_sideband(ws, "client", i64::MAX)?);
    store.release_ephemeral(ws, "__auriga_workspace_readonly__")?;
    assert!(!store.permits_sideband(ws, "client", 100)?);
    store.stage_ephemeral_blob(id, "owner", "text/plain", b"private", i64::MAX)?;
    assert!(store.permits_sideband(id, "owner", 100)?);
    assert!(!store.permits_sideband(id, "other", 100)?);
    store.release_ephemeral(id, "owner")?;
    store.shutdown()?;
    drop(store);
    Connection::open(&db)?.execute("INSERT OR IGNORE INTO pending_blob_gc VALUES(?1)", [id])?;
    fs::write(&path, b"left after committed revoke")?;
    let store = open()?;
    assert!(!path.exists());
    assert!(!store.permits_sideband(id, "owner", 100)?);
    store.shutdown()?;
    drop(store);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn trns_036_crash_publication_reconciles_without_deleting_reused_files()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = unique_temp_dir("publication");
    let dir = tmp.join("blobs");
    let db = tmp.join("t.db");
    let live = "aaaabbbbccccdddd1111";
    let orphan = "aaaabbbbccccdddd2222";
    // 协议合法的 batch- 前缀单件外部附件（含纯数字与双连字符形态，与旧批量标记前缀相交）。
    let prefixed_live = "batch-1234567891";
    let prefixed_orphan = "batch-1234567890";
    let prefixed_pid_seq_orphan = "batch-12345-67890";
    for id in [prefixed_live, prefixed_orphan, prefixed_pid_seq_orphan] {
        assert!(!auriga_transcript_store::is_reserved_internal_blob_id(id));
    }

    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    store.put_blob(live, Some("s"), "text/plain", b"live", None)?;
    store.put_blob(
        prefixed_live,
        Some("s"),
        "text/plain",
        b"live-prefixed",
        None,
    )?;
    store.shutdown()?;
    drop(store);

    for id in [orphan, prefixed_orphan, prefixed_pid_seq_orphan] {
        let path = auriga_transcript_store::blob_file_path(&dir, id)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, b"uncommitted")?;
    }
    for id in [
        live,
        orphan,
        prefixed_live,
        prefixed_orphan,
        prefixed_pid_seq_orphan,
    ] {
        fs::write(dir.join(format!(".publishing-{id}")), [])?;
    }

    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    for id in [orphan, prefixed_orphan, prefixed_pid_seq_orphan] {
        let path = auriga_transcript_store::blob_file_path(&dir, id)?;
        assert!(!path.exists(), "未提交单件孤儿 {id} 重启后必须回收");
    }
    assert_eq!(store.read_blob_range(live, 0, 4)?, b"live");
    assert_eq!(
        store.read_blob_range(prefixed_live, 0, 13)?,
        b"live-prefixed"
    );
    for id in [
        live,
        orphan,
        prefixed_live,
        prefixed_orphan,
        prefixed_pid_seq_orphan,
    ] {
        assert!(
            !dir.join(format!(".publishing-{id}")).exists(),
            "单件发布标记 .publishing-{id} 对账后必须清除"
        );
    }
    // 复用已登记的 batch- 前缀附件与新提交 batch- 前缀附件均应正常。
    store.put_blob(
        prefixed_live,
        Some("s2"),
        "text/plain",
        b"live-prefixed",
        None,
    )?;
    let fresh_prefixed = "batch-9999999999";
    store.put_blob(
        fresh_prefixed,
        Some("s"),
        "text/plain",
        b"fresh-prefixed",
        None,
    )?;
    assert!(!dir.join(format!(".publishing-{fresh_prefixed}")).exists());
    store.shutdown()?;
    drop(store);

    // 连续二次重开保持幂等：已登记对象可读，孤儿仍不存在。
    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    for id in [orphan, prefixed_orphan, prefixed_pid_seq_orphan] {
        assert!(!auriga_transcript_store::blob_file_path(&dir, id)?.exists());
    }
    assert_eq!(store.read_blob_range(live, 0, 4)?, b"live");
    assert_eq!(
        store.read_blob_range(prefixed_live, 0, 13)?,
        b"live-prefixed"
    );
    assert_eq!(
        store.read_blob_range(fresh_prefixed, 0, 14)?,
        b"fresh-prefixed"
    );
    store.shutdown()?;
    drop(store);
    fs::remove_dir_all(tmp)?;
    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn r1_batch_publication_marker_recovers_orphans_and_preserves_live_blobs()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = unique_temp_dir("batch-pub-recover");
    let dir = tmp.join("blobs");
    let db = tmp.join("t.db");
    let live = "aaaabbbbccccdddd3333";
    let live_prefixed = "batch-444455556666";
    let orphan_a = "aaaabbbbccccdddd4444";
    let orphan_b = "aaaabbbbccccdddd5555";
    let orphan_v1 = "batch-777788889999";
    let orphan_trunc = "aaaabbbbccccdddd6666";
    let live_corrupt_single = "aaaabbbbccccdddd7777";

    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    store.put_blob(live, Some("s"), "text/plain", b"live-batch", None)?;
    store.put_blob(
        live_prefixed,
        Some("s"),
        "text/plain",
        b"live-prefixed-batch",
        None,
    )?;
    store.put_blob(
        live_corrupt_single,
        Some("s"),
        "text/plain",
        b"live-corrupt-single",
        None,
    )?;
    // 验证正常多对象批量写入提交后，不遗留任何 .publishing.batch.* 标记文件。
    let g = TimelineGeneration::new(21, 1);
    store.mark_session_active("s-batch-clean")?;
    for seq in 1..=3_u64 {
        let mut e = make_entry(
            "s-batch-clean",
            g,
            seq,
            seq,
            0,
            DeltaMergeMode::Replace,
            &format!("unique-batch-body-{seq}"),
        );
        e.delta.kind = TimelineItemKind::ToolCall;
        assert_eq!(
            store.append_delta(e)?,
            auriga_transcript_store::WriteAcceptance::Queued
        );
    }
    store.flush_session_clean("s-batch-clean")?;
    for entry in fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with(".publishing"),
            "正常提交后不得遗留发布标记：{name}"
        );
    }
    store.shutdown()?;
    drop(store);

    for id in [orphan_a, orphan_b, orphan_v1, orphan_trunc] {
        let p = auriga_transcript_store::blob_file_path(&dir, id)?;
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, b"uncommitted")?;
    }

    // 1. 兼容第一批遗留旧批量标记 `.publishing-batch-<pid>-<seq>`（非空有效清单）。
    let legacy_batch_marker = dir.join(".publishing-batch-99999-1");
    fs::write(
        &legacy_batch_marker,
        format!("{live}\n{orphan_a}\n{orphan_b}\n"),
    )?;

    // 2. 新版结构化批量标记 `.publishing.batch.<pid>.<seq>`（含 batch- 前缀有效与孤儿对象）。
    let v1_batch_marker = dir.join(".publishing.batch.88888.2");
    fs::write(
        &v1_batch_marker,
        format!("#auriga-batch-v1\n{live_prefixed}\n{orphan_v1}\n#end\n"),
    )?;

    // 3. 损坏/残缺/异常标记保守行为：
    //    (a) 截断缺 #end 的新批量标记（含已登记活对象 + 未登记孤儿）
    let truncated_v1_marker = dir.join(".publishing.batch.77777.3");
    fs::write(
        &truncated_v1_marker,
        format!("#auriga-batch-v1\n{live}\n{orphan_trunc}\n"),
    )?;
    //    (b) 非 UTF-8 损坏新批量标记
    let non_utf8_v1_marker = dir.join(".publishing.batch.77777.4");
    fs::write(&non_utf8_v1_marker, [0xff, 0xfe, b'\n', b'b', b'a', b'd'])?;
    //    (c) 0 字节异常新批量标记
    let empty_v1_marker = dir.join(".publishing.batch.77777.5");
    fs::write(&empty_v1_marker, [])?;
    //    (d) 非 0 字节异常单件标记（指向已登记活对象）
    let corrupt_single_marker = dir.join(format!(".publishing-{live_corrupt_single}"));
    fs::write(&corrupt_single_marker, b"corrupt-non-empty")?;
    //    (e) 目录伪装标记（不得误删或报错）
    let dir_decoy_marker = dir.join(".publishing.batch.66666.1");
    fs::create_dir(&dir_decoy_marker)?;

    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    for id in [orphan_a, orphan_b, orphan_v1, orphan_trunc] {
        let p = auriga_transcript_store::blob_file_path(&dir, id)?;
        assert!(!p.exists(), "未提交孤儿 {id} 必须回收");
    }
    assert_eq!(store.read_blob_range(live, 0, 10)?, b"live-batch");
    assert_eq!(
        store.read_blob_range(live_prefixed, 0, 19)?,
        b"live-prefixed-batch"
    );
    assert_eq!(
        store.read_blob_range(live_corrupt_single, 0, 19)?,
        b"live-corrupt-single"
    );
    assert!(
        !legacy_batch_marker.exists(),
        "完整兼容旧批量标记对账后必须清除"
    );
    assert!(!v1_batch_marker.exists(), "完整新版批量标记对账后必须清除");
    // 损坏、残缺、非空异常单件及目录伪装标记均保守保留，且不阻断启动或损伤活对象。
    assert!(truncated_v1_marker.exists());
    assert!(non_utf8_v1_marker.exists());
    assert!(empty_v1_marker.exists());
    assert!(corrupt_single_marker.exists());
    assert!(dir_decoy_marker.is_dir());
    store.shutdown()?;
    drop(store);

    // 再次重启验证幂等性与活对象持久可读。
    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    assert_eq!(store.read_blob_range(live, 0, 10)?, b"live-batch");
    assert_eq!(
        store.read_blob_range(live_prefixed, 0, 19)?,
        b"live-prefixed-batch"
    );
    assert_eq!(
        store.read_blob_range(live_corrupt_single, 0, 19)?,
        b"live-corrupt-single"
    );
    store.shutdown()?;
    drop(store);
    fs::remove_dir_all(tmp)?;
    Ok(())
}

#[test]
fn r1_cross_transaction_damaged_cas_blob_is_never_bypassed()
-> Result<(), Box<dyn std::error::Error>> {
    use sha2::{Digest, Sha256};

    let tmp = unique_temp_dir("r1-cross-tx-corrupt");
    let dir = tmp.join("blobs");
    let db = tmp.join("t.db");
    let store = TranscriptStore::open(&db, &dir, TranscriptStoreConfig::default())?;
    let g = TimelineGeneration::new(21, 9);
    store.mark_session_active("s1")?;
    store.mark_session_active("s2")?;
    let mut e1 = make_entry("s1", g, 1, 1, 0, DeltaMergeMode::Replace, "shared-short-x");
    e1.delta.kind = TimelineItemKind::ToolCall;
    assert_eq!(
        store.append_delta(e1)?,
        auriga_transcript_store::WriteAcceptance::Queued
    );
    store.flush_pending_keep_dirty("s1")?;

    // 跨事务篡改磁盘上已落盘的 CAS 分段文件，下一事务写相同短正文必须真读盘并拦截。
    let digest = format!("{:x}", Sha256::digest(b"shared-short-x"));
    let blob_id = format!("tz-seg-{}", &digest[..32]);
    let blob_path = auriga_transcript_store::blob_file_path(&dir, &blob_id)?;
    assert!(blob_path.exists());
    let tampered = zstd::stream::encode_all(&b"tampered-short"[..], 3)?;
    fs::write(&blob_path, tampered)?;

    let mut e2 = make_entry("s2", g, 1, 1, 0, DeltaMergeMode::Replace, "shared-short-x");
    e2.delta.kind = TimelineItemKind::ToolCall;
    assert_eq!(
        store.append_delta(e2)?,
        auriga_transcript_store::WriteAcceptance::Queued
    );
    assert!(
        store.flush_pending_keep_dirty("s2").is_err(),
        "跨事务绝不得跳过磁盘真实性校验"
    );
    assert!(store.write_failure("s2").is_some());
    assert!(store.write_failure("s1").is_none());
    assert!(store.shutdown().is_err());
    drop(store);
    fs::remove_dir_all(tmp)?;
    Ok(())
}

// IMB-021。先写下两个活跃根和一个已排空的对照根。单条成批，队列留出全部事件和停机指令的容量。
fn imb_write(root: &str, seq: u64, child: bool) -> TranscriptDeltaEntry {
    let generation = TimelineGeneration::new(21, if root == "b" { 2 } else { 1 });
    let mut item = make_entry(root, generation, seq, seq, 1, DeltaMergeMode::Replace, "x");
    item.delta.subagent_session_id = child.then(|| "child".into());
    item
}

fn imb_active(dir: &Path) -> Result<TranscriptStore, TranscriptError> {
    let store = TranscriptStore::open(
        dir.join("t.db"),
        dir.join("blobs"),
        TranscriptStoreConfig {
            max_batch_size: 1,
            queue_capacity: 16,
            ..TranscriptStoreConfig::default()
        },
    )?;
    for root in ["a", "b", "clean"] {
        store.mark_session_active(root)?;
        store.append_delta(imb_write(root, 1, false))?;
        store.flush_pending_keep_dirty(root)?;
    }
    store.flush_session_clean("clean")?;
    Ok(store)
}

fn imb_check_ranges(
    store: &TranscriptStore,
    expected: auriga_transcript_store::store::FailureStage,
) {
    assert_eq!(store.unfinished().len(), 2);
    for (root, generation, last) in [("a", 1, 4), ("b", 2, 3)] {
        let failure = store.write_failure(root).expect("missing receipt");
        assert_eq!(
            failure.generation,
            TimelineGeneration::new(21, generation).encode_token()
        );
        assert_eq!(failure.stage, expected);
        assert_eq!(failure.seq, (2, last));
        assert!(failure.accepted_failure);
    }
    assert!(store.write_failure("clean").is_none());
}

#[test]
fn imb_021_gap_registration_failure_retries_all_unconfirmed_ranges()
-> Result<(), Box<dyn std::error::Error>> {
    use auriga_transcript_store::store::FailureStage;
    let dir = unique_temp_dir("imb021-gap");
    fs::create_dir(&dir)?;
    let store = imb_active(&dir)?;
    let clean = store.recovery_snapshot("clean")?;
    assert!(!clean.is_dirty && !clean.watermark.expect("clean").has_write_gap);
    let db = Connection::open(store.db_path())?;
    db.execute_batch(
        "CREATE TRIGGER imb_block BEFORE INSERT ON gap_ranges
         WHEN NEW.root_session_id = 'a'
         BEGIN SELECT RAISE(ABORT, 'synthetic registration failure'); END;",
    )?;
    for (root, seq, child) in [
        ("a", 2, false),
        ("b", 2, true),
        ("a", 3, true),
        ("a", 4, false),
        ("b", 3, false),
    ] {
        store.inject_fail_next_write_for_test();
        assert_eq!(
            store.append_delta(imb_write(root, seq, child))?,
            auriga_transcript_store::WriteAcceptance::Queued
        );
        assert!(matches!(
            store.flush_pending_keep_dirty(root),
            Err(TranscriptError::Sqlite {
                source: rusqlite::Error::SqliteFailure(err, _),
                ..
            }) if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_TRIGGER
        ));
    }
    imb_check_ranges(&store, FailureStage::Transaction);
    let count: i64 = db.query_row("SELECT count(*) FROM gap_ranges", [], |row| row.get(0))?;
    assert_eq!(count, 0);
    assert_eq!(store.recovery_snapshot("clean")?, clean);
    db.execute_batch("DROP TRIGGER imb_block")?;
    store.flush_pending_keep_dirty("a")?;
    for (root, last) in [("a", 4), ("b", 3)] {
        let range: (i64, i64) = db.query_row(
            "SELECT first_seq, last_seq FROM gap_ranges WHERE root_session_id=?1 AND stage='transaction'",
            [root], |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(range, (2, i64::try_from(last)?));
        assert!(matches!(
            store.flush_session_clean(root),
            Err(TranscriptError::DrainIncomplete { first_seq: 2, last_seq }) if last_seq == last
        ));
    }
    drop(db);
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    drop(store);
    let reopened = TranscriptStore::open(
        dir.join("t.db"),
        dir.join("blobs"),
        TranscriptStoreConfig::default(),
    )?;
    for root in ["a", "b"] {
        let state = reopened.recovery_snapshot(root)?;
        let wm = state.watermark.expect("active");
        assert!(state.is_dirty && wm.has_write_gap);
        assert_eq!(wm.last_event_seq, 1);
    }
    assert_eq!(reopened.recovery_snapshot("clean")?, clean);
    reopened.shutdown()?;
    drop(reopened);
    fs::remove_dir_all(dir)?;
    Ok(())
}

// 本测试独占写线程。首笔事务故障的回调只在该线程注入一次展开，不更改全局 panic 钩子。
// 后续元素必须走真实队列的销毁路径，不能直接给它们填写 WriterExited。
#[test]
fn imb_021_writer_exit_reports_queued_main_and_child_before_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    use auriga_transcript_store::store::FailureStage;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    struct Unblock<'a>(&'a TranscriptStore);
    impl Drop for Unblock<'_> {
        fn drop(&mut self) {
            self.0.set_block_writer_for_test(false);
        }
    }

    let dir = unique_temp_dir("imb021-exit");
    fs::create_dir(&dir)?;
    let store = imb_active(&dir)?;
    let clean = store.recovery_snapshot("clean")?;
    let exited = Arc::new(AtomicBool::new(false));
    let once = Arc::clone(&exited);
    store.on_failure(Arc::new(move || {
        if std::thread::current().name() == Some("auriga-transcript-writer")
            && !once.swap(true, Ordering::SeqCst)
        {
            std::panic::resume_unwind(Box::new("IMB-021 synthetic writer exit"));
        }
    }));
    store.set_block_writer_for_test(true);
    let block = Unblock(&store);
    store.inject_fail_next_write_for_test();
    for (root, seq, child) in [
        ("a", 2, false),
        ("b", 2, true),
        ("a", 3, true),
        ("a", 4, false),
        ("b", 3, false),
    ] {
        assert_eq!(
            store.append_delta(imb_write(root, seq, child))?,
            auriga_transcript_store::WriteAcceptance::Queued
        );
    }
    assert!(!exited.load(Ordering::SeqCst));
    drop(block);
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::StoreClosed)
    ));
    assert!(exited.load(Ordering::SeqCst));
    imb_check_ranges(&store, FailureStage::WriterExited);
    drop(store);
    let reopened = TranscriptStore::open(
        dir.join("t.db"),
        dir.join("blobs"),
        TranscriptStoreConfig::default(),
    )?;
    for (root, epoch) in [("a", 1), ("b", 2)] {
        let before = reopened.recovery_snapshot(root)?;
        assert!(before.is_dirty);
        let wm = before.watermark.expect("still active");
        assert_eq!(wm.generation, TimelineGeneration::new(21, epoch));
        assert_eq!(wm.last_event_seq, 1);
    }
    assert_eq!(reopened.recovery_snapshot("clean")?, clean);
    reopened.shutdown()?;
    drop(reopened);
    fs::remove_dir_all(dir)?;
    Ok(())
}

// 独立于需复制到旧版读取的 history_objects.rs，旧版没有 PendingDetail。
#[test]
fn d18_pending_pages_require_current_revision_and_gap() -> Result<(), Box<dyn std::error::Error>> {
    use auriga_protocol::{HistoryDetailParams, HistoryField};
    let dir = unique_temp_dir("late");
    fs::create_dir(&dir)?;
    let store = TranscriptStore::open(
        dir.join("transcript.db"),
        dir.join("blobs"),
        TranscriptStoreConfig::default(),
    )?;
    let generation = TimelineGeneration::new(41, 1);
    for (sid, failed) in [("revised", false), ("gap", true)] {
        let mut entry = make_entry(
            sid,
            generation,
            1,
            1,
            0,
            DeltaMergeMode::Replace,
            &"x".repeat(300_000),
        );
        entry.delta.kind = TimelineItemKind::Unknown;
        store.append_delta(entry)?;
        store.flush_session_clean(sid)?;
        let view = store.history_view(sid)?.expect("snapshot");
        let request = HistoryDetailParams {
            session_id: sid.to_owned(),
            generation,
            item_key: "item-1".into(),
            subagent_session_id: None,
            field: HistoryField::Message,
            revision: "1-1-0".into(),
            offset: 262_144,
        };
        let pending = view.pending_detail(&request)?;
        let mut update = make_entry(sid, generation, 2, 1, 0, DeltaMergeMode::Append, "尾");
        update.delta.kind = TimelineItemKind::Unknown;
        if failed {
            store.inject_fail_next_write_for_test();
        }
        store.append_delta(update)?;
        assert_eq!(store.flush_session_clean(sid).is_err(), failed);
        let latest = store.history_view(sid)?.expect("after append");
        assert_eq!(latest.gap, failed);
        assert!(pending.confirm(&latest).is_err());
    }
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete {
            first_seq: 2,
            last_seq: 2
        })
    ));
    fs::remove_dir_all(dir)?;
    Ok(())
}

// 同一批内其他类型不能替换仍在等待提交的原文条目。
#[test]
fn d18_same_batch_type_change_must_not_erase_pending_original()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = unique_temp_dir("type-change");
    fs::create_dir(&dir)?;
    let store = TranscriptStore::open(
        dir.join("transcript.db"),
        dir.join("blobs"),
        TranscriptStoreConfig {
            flush_window: Duration::from_secs(30),
            ..Default::default()
        },
    )?;
    let generation = TimelineGeneration::new(42, 1);
    let mut entry = make_entry(
        "root",
        generation,
        1,
        1,
        0,
        DeltaMergeMode::Replace,
        "source",
    );
    entry.delta.kind = TimelineItemKind::Unknown;
    store.append_delta(entry)?;
    store.append_delta(make_entry(
        "root",
        generation,
        2,
        1,
        0,
        DeltaMergeMode::Replace,
        "replacement",
    ))?;
    let flushed = store.flush_session_clean("root");
    let page = store.query_turns_page(
        "root",
        generation,
        TurnPageDirection::ForwardFromFirst,
        None,
        1,
    )?;
    let [item] = page.items.as_slice() else {
        return Err("missing original".into());
    };
    assert_eq!(item.kind, TimelineItemKind::Unknown);
    assert!(item.text == "source" && item.original_body == Some((6, false)) && item.event_seq == 1);
    assert!(matches!(
        flushed,
        Err(TranscriptError::DrainIncomplete {
            first_seq: 2,
            last_seq: 2
        })
    ));
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete {
            first_seq: 2,
            last_seq: 2
        })
    ));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn d18_reserved_capacity_is_bounded_and_released_after_commit()
-> Result<(), Box<dyn std::error::Error>> {
    use auriga_transcript_store::WriteAcceptance::{DroppedWithWriteGap, Queued};
    let dir = unique_temp_dir("budget");
    fs::create_dir(&dir)?;
    let open = || {
        TranscriptStore::open(
            dir.join("transcript.db"),
            dir.join("blobs"),
            TranscriptStoreConfig::default(),
        )
    };
    let store = open()?;
    let entry = |root| {
        let mut event = make_entry(
            root,
            TimelineGeneration::new(43, 1),
            1,
            1,
            0,
            DeltaMergeMode::Replace,
            "",
        );
        event.delta.kind = TimelineItemKind::ToolCall;
        // 两段短字符串合计保留 34 MiB 容量，超过默认 32 MiB 在途预算。
        let mut body = String::with_capacity(17 * 1024 * 1024);
        body.push('x');
        event.delta.text_delta = Some(body);
        event
    };
    let held = store.reserve_delta(entry("first"));
    assert!(held.admitted());
    assert_eq!(store.append_delta(entry("over"))?, DroppedWithWriteGap);
    assert!(store.write_failure("over").is_some());
    assert_eq!(store.try_submit(held)?, Queued);
    store.flush_session_clean("first")?;
    assert_eq!(store.append_delta(entry("next"))?, Queued);
    store.flush_session_clean("next")?;
    store.shutdown()?;
    let reopened = open()?;
    for root in ["first", "over", "next"] {
        let state = reopened.recovery_snapshot(root)?;
        assert_eq!(
            state.watermark.expect("watermark").has_write_gap,
            root == "over"
        );
    }
    reopened.shutdown()?;
    fs::remove_dir_all(dir)?;
    Ok(())
}

// A writer-side FIFO fence observes pending work without requesting a flush.
#[test]
fn trns_002_no_early_commit_on_second_append() -> Result<(), Box<dyn std::error::Error>> {
    use auriga_transcript_store::WriteAcceptance;
    let generation = TimelineGeneration::new(91, 1);
    let mut seen = Vec::new();
    for kind in [
        TimelineItemKind::AssistantMessage,
        TimelineItemKind::ToolCall,
        TimelineItemKind::Unknown,
    ] {
        let dir = unique_temp_dir("batch-fence");
        fs::create_dir(&dir)?;
        let store = TranscriptStore::open(
            dir.join("transcript.db"),
            dir.join("blobs"),
            TranscriptStoreConfig {
                flush_window: Duration::from_secs(30),
                ..Default::default()
            },
        )?;
        for seq in 1..=2 {
            let mut entry = make_entry("root", generation, seq, 1, 0, DeltaMergeMode::Append, "a");
            entry.delta.kind = kind;
            assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
        }
        let _ = store.run_idle_maintenance(1)?;
        let before = store
            .recovery_snapshot("root")?
            .watermark
            .map(|w| w.last_event_seq);
        seen.push(before);
        store.flush_pending_keep_dirty("root")?;
        assert_eq!(
            store
                .recovery_snapshot("root")?
                .watermark
                .ok_or("no commit")?
                .last_event_seq,
            2
        );
        store.shutdown()?;
        fs::remove_dir_all(dir)?;
    }
    assert_eq!(
        seen,
        [None, None, None],
        "visible before explicit drain: assistant/tool/unknown"
    );
    Ok(())
}
