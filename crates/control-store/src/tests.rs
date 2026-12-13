use super::*;
use std::fs;

struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "auri-control-{label}-{}-{}",
            std::process::id(),
            BACKUP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).expect("new isolated directory");
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn xcs_003_shutdown_drains_accepted_requests_before_releasing_lock()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("shutdown");
    let path = fixture.0.join("control.db");
    let store = Arc::new(SqliteControlStore::open(
        &path,
        ControlStoreConfig::default(),
    )?);
    let (started, blocked) = mpsc::sync_channel(1);
    let (release, resume) = mpsc::sync_channel(1);
    let writer = Arc::clone(&store);
    let signing = std::thread::spawn(move || {
        writer.approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "client".into(),
                role: "client".into(),
                public_key_b64: "pk".into(),
                push_target_id: None,
                updated_at_ms: 1,
            },
            Box::new(move |generation| {
                started.send(()).expect("announce barrier");
                resume
                    .recv_timeout(Duration::from_secs(15))
                    .expect("release barrier");
                Ok(format!("signed-{generation}"))
            }),
        )
    });
    blocked.recv_timeout(Duration::from_secs(10))?;
    let other = Connection::open(&path)?;
    other.busy_timeout(Duration::ZERO)?;
    assert!(matches!(
        other
            .execute_batch("CREATE TABLE forbidden(id INTEGER)")
            .expect_err("exclusive")
            .sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    ));
    drop(other);

    let (reply, queued) = mpsc::sync_channel(1);
    store
        .tx
        .lock()
        .expect("queue")
        .as_ref()
        .expect("running")
        .try_send(ControlDbRequest::ListPairedDeviceRecords { reply })
        .expect("accepted before stop");
    let closing = Arc::clone(&store);
    let stop = std::thread::spawn(move || closing.shutdown());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while store.tx.lock().expect("queue").is_some() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(!stop.is_finished());
    assert!(matches!(
        store.list_workspaces(),
        Err(ControlStoreError::Unavailable(_))
    ));
    release.send(())?;
    let written = signing.join().expect("write")?;
    assert_eq!(
        queued.recv_timeout(Duration::from_secs(10))??,
        vec![written.clone()]
    );
    stop.join().expect("shutdown")?;
    store.shutdown()?;
    let reopened = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    assert_eq!(reopened.list_paired_device_records()?, vec![written]);
    reopened.shutdown()?;
    assert_eq!(
        Connection::open(&path)?.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='forbidden'",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn xcs_007_stats_are_conservative_and_restore_fails_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("readonly");
    let path = fixture.0.join("control.db");
    assert!(read_archived_session_ids_readonly(&path).is_empty());
    assert!(!path.exists());
    for bytes in [b"".as_slice(), b"synthetic-private-value"] {
        fs::write(&path, bytes)?;
        assert!(read_archived_session_ids_readonly(&path).is_empty());
        let err = validate_staged_sqlite_readonly(&path).expect_err("invalid");
        assert!(!err.to_string().contains("synthetic"));
        assert_eq!(fs::read(&path)?, bytes);
    }
    fs::remove_file(&path)?;
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    store.register_workspace(WorkspaceRecord {
        workspace_id: "w".into(),
        canonical_path: fixture.0.display().to_string(),
        display_name: "test".into(),
        created_at_ms: 1,
    })?;
    for id in ["archived", "active"] {
        store.create_session(SessionRecord {
            session_id: id.into(),
            workspace_id: "w".into(),
            harness_id: "test".into(),
            native_session_id: None,
            title: None,
            archived: false,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            created_at_ms: 1,
            updated_at_ms: 1,
        })?;
    }
    store.set_session_archived("archived", true, 2)?;
    assert!(read_archived_session_ids_readonly(&path).is_empty());
    store.shutdown()?;
    let before = fs::read(&path)?;
    assert_eq!(read_archived_session_ids_readonly(&path), ["archived"]);
    assert_eq!(
        validate_staged_sqlite_readonly(&path)?,
        CURRENT_CONTROL_SCHEMA_VERSION
    );
    assert_eq!(before, fs::read(&path)?);
    Ok(())
}

#[test]
fn sess_074_rollback_preserves_committed_keys() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("rollback");
    let path = fixture.0.join("control.db");
    let open = || SqliteControlStore::open(&path, ControlStoreConfig::default());
    let entry = |request_id: &str, created_at_ms| PersistentIdempotencyEntry {
        client_id: "client".into(),
        request_id: request_id.into(),
        fingerprint: "fp".into(),
        receipt: Receipt::SessionRename {
            session_id: "s".into(),
        },
        created_at_ms,
    };
    let store = open()?;
    store.record_persistent_idempotency(entry("old", 1), 512, 0)?;
    store.shutdown()?;
    Connection::open(&path)?.execute_batch("CREATE TRIGGER fault AFTER INSERT ON command_idempotency BEGIN SELECT RAISE(ABORT, 'fault'); END;")?;
    let store = open()?;
    assert!(
        store
            .record_persistent_idempotency(entry("new", 100), 512, 50)
            .is_err()
    );
    assert!(!store.has_persistent_key("client", "new", 100, 200)?);
    assert!(store.has_persistent_key("client", "old", 100, 200)?);
    assert_eq!(store.purge_receipts(50)?, 1);
    assert!(!store.has_persistent_key("client", "old", 100, 200)?);
    store.shutdown()?;
    Ok(())
}
