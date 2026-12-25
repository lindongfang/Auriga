//! 使用两个库的正式入口交替打开同一实体。独立 SQLite 连接只作验算。
use super::*;
use auriga_control_store::{read_archived_session_ids_readonly, validate_staged_sqlite_readonly};
use auriga_platform::lock::DirectoryLock;
use auriga_transcript_store::{TranscriptError, WriteAcceptance};
#[path = "../support/windows_paths.rs"]
mod windows_paths;
use windows_paths::{TestRoot, lengths};

fn inspect(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    Connection::open_with_flags_and_vfs(
        fs::canonicalize(path).expect("database exists"),
        flags | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        "win32-longpath",
    )
}

fn check_journal(path: &Path) {
    let conn = inspect(path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("independent read");
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal mode");
    assert_eq!(mode, "wal");
    assert!(conn.is_readonly(rusqlite::MAIN_DB).expect("access flags"));
}

fn check_control(root: &Path, extended: &Path) {
    let db = root.join("control.db");
    let other = extended.join("control.db");
    let backup = root.join("snapshot.db");
    let control =
        SqliteControlStore::open(&db, ControlStoreConfig::default()).expect("control writer");
    let ws = sample_workspace("w", "D:/example", "test", 100);
    let session = sample_session("s", "w", None, true, 101, 101);
    assert_eq!(control.register_workspace(ws.clone()), Ok(ws));
    assert_eq!(control.create_session(session.clone()), Ok(session.clone()));
    assert!(
        fs::metadata(extended.join("control.db-wal"))
            .expect("control WAL")
            .len()
            > 0
    );
    let conflict = inspect(&other, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|conn| {
            conn.busy_timeout(Duration::ZERO)?;
            conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK")
        })
        .expect_err("same writer lock");
    assert!(is_busy_or_locked(&conflict));
    control
        .backup_online_to_path(&backup)
        .expect("online backup");
    control.shutdown().expect("drain control");
    check_journal(&db);
    for file in [&db, &other, &backup] {
        assert_eq!(read_archived_session_ids_readonly(file), ["s"]);
        assert_eq!(
            validate_staged_sqlite_readonly(file),
            Ok(CURRENT_CONTROL_SCHEMA_VERSION)
        );
    }
    for file in [&other, &backup] {
        let reopened =
            SqliteControlStore::open(file, ControlStoreConfig::default()).expect("control reopen");
        assert_eq!(reopened.get_session("s"), Ok(Some(session.clone())));
        reopened.shutdown().expect("release control");
    }
}

fn check_transcript(root: &Path, extended: &Path) {
    let open = |path: &Path| {
        Arc::new(
            TranscriptStore::open(
                path.join("transcript.db"),
                path.join("blobs"),
                TranscriptStoreConfig::default(),
            )
            .expect("transcript writer"),
        )
    };
    let store = open(root);
    let generation = TimelineGeneration::new(0xABCD, 1);
    store
        .mark_session_active("sess-clean")
        .expect("mark active");
    assert_eq!(
        store
            .append_delta(clean_delta(generation, NonZeroU64::MIN))
            .expect("queue"),
        WriteAcceptance::Queued
    );
    store.flush_session_clean("sess-clean").expect("commit");
    assert!(
        fs::metadata(extended.join("transcript.db-wal"))
            .expect("transcript WAL")
            .len()
            > 0
    );
    let check = |current: &Arc<TranscriptStore>| {
        verify_page_boundaries(current, generation);
        let snap = current
            .recovery_snapshot("sess-clean")
            .expect("read watermark");
        assert!(!snap.is_dirty);
        let mark = snap.watermark.expect("stored watermark");
        assert_eq!(
            (mark.generation, mark.last_event_seq, mark.has_write_gap),
            (generation, 1, false)
        );
        let view = current
            .history_view("sess-clean")
            .expect("read view")
            .expect("history");
        assert_eq!(
            (view.generation, view.boundary, view.gap),
            (generation, 1, false)
        );
        assert!(current.markers().expect("read markers").is_empty());
    };
    check(&store);
    store.shutdown().expect("drain transcript");
    check_journal(&root.join("transcript.db"));
    for path in [root, extended] {
        let stats = TranscriptStore::query_storage_stats_readonly(path, &[], None, 0)
            .expect("offline stats");
        assert!(stats.transcript_db_bytes > 0 && stats.transcript_used_bytes > 0);
    }
    let reopened = open(extended);
    check(&reopened);
    reopened.shutdown().expect("release transcript");
}

#[test]
fn npkg_005_writers_readers_and_lock_use_one_database_per_store() {
    let tmp = TestRoot::new();
    for len in [124, 237, 238, 239, 240, 264, 282, 1060, 1120, 480] {
        let root = tmp.sample(len, len == 480);
        let extended = fs::canonicalize(&root).expect("extended form");
        let lock = DirectoryLock::try_acquire(&root.join("host.lock"), None).expect("first lock");
        assert!(DirectoryLock::try_acquire(&extended.join("host.lock"), None).is_err());
        eprintln!(
            "target={len} root={:?} control={:?} transcript={:?} wal=+4",
            lengths(&root),
            lengths(&root.join("control.db")),
            lengths(&root.join("transcript.db"))
        );
        check_control(&root, &extended);
        check_transcript(&root, &extended);
        drop(lock);
        let _again =
            DirectoryLock::try_acquire(&extended.join("host.lock"), None).expect("released");
        eprintln!("writers=2 wal=2 readback=2 exclusive=true reopen=2 backup=1 lock=reacquired");
    }
}

#[test]
fn npkg_005_readonly_rejection_does_not_create_or_rewrite() {
    let tmp = TestRoot::new();
    let root = tmp.sample(1060, false);
    let db = root.join("future.db");
    let open_control = || SqliteControlStore::open(&db, ControlStoreConfig::default());
    let open_transcript =
        || TranscriptStore::open(&db, root.join("blobs"), TranscriptStoreConfig::default());
    assert!(validate_staged_sqlite_readonly(&db).is_err());
    assert!(!db.exists());
    fs::write(&db, []).expect("create empty database");
    inspect(&db, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .expect("fixture")
        .execute_batch("CREATE TABLE future(id INTEGER); PRAGMA user_version=99;")
        .expect("newer version");
    let before = (sha256_file(&db), list_dir_names(&root));
    assert!(matches!(
        open_control(),
        Err(ControlStoreInitError::IncompatibleNewerSchema { found: 99, .. })
    ));
    assert!(matches!(
        open_transcript(),
        Err(TranscriptError::IncompatibleNewerSchema { found: 99, .. })
    ));
    assert_eq!(before, (sha256_file(&db), list_dir_names(&root)));
    fs::write(&db, [0x42; 512]).expect("corrupt database");
    let corrupt = sha256_file(&db);
    assert!(open_control().is_err());
    assert!(open_transcript().is_err());
    assert_eq!(sha256_file(&db), corrupt);
    assert!(validate_staged_sqlite_readonly(&db).is_err());
    assert!(TranscriptStore::query_storage_stats_readonly(&db, &[], None, 0).is_err());
    for name in ["bad.db\\", "bad.db\\.", "nul\0data.db"] {
        let bad = root.join(name);
        assert!(SqliteControlStore::open(&bad, ControlStoreConfig::default()).is_err());
        assert!(
            TranscriptStore::open(&bad, root.join("blobs"), TranscriptStoreConfig::default())
                .is_err()
        );
    }
    assert!(!root.join("bad.db").is_file());
}
