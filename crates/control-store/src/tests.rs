use super::*;
use std::fs;

mod appr_005;

pub(super) struct Fixture(pub(super) PathBuf);

impl Fixture {
    pub(super) fn new(label: &str) -> Self {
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

#[test]
fn trns_037_control_v7_backup_rollback_and_independent_origins()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("v8");
    let db = fixture.0.join("control.db");
    SqliteControlStore::open(&db, ControlStoreConfig::default())?.shutdown()?;
    Connection::open(&db)?.execute_batch(
        "
      DROP TABLE command_idempotency;
      CREATE TABLE command_idempotency(client_id TEXT,request_id TEXT,fingerprint TEXT,outcome_json TEXT,created_at_ms INTEGER,PRIMARY KEY(client_id,request_id));
      DROP TABLE transcript_recovery;
      DROP TABLE session_provenance;
      INSERT INTO workspaces VALUES('w','/test','fixture',1);
      INSERT INTO sessions(session_id,workspace_id,harness_id,created_at_ms,updated_at_ms)
      VALUES ('s','w','external-name',1,2);
      PRAGMA user_version=7;",
    )?;
    let fail = MigrationStep {
        target_version: 8,
        sql: "CREATE TABLE partial(x); SELECT missing FROM nonexistent;",
    };
    assert!(matches!(
        SqliteControlStore::open_with_migrations(
            &db,
            ControlStoreConfig::default(),
            CURRENT_CONTROL_SCHEMA_VERSION,
            &[fail]
        ),
        Err(ControlStoreInitError::MigrationFailed {
            target_version: 8,
            ..
        })
    ));
    let old = Connection::open(&db)?;
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
        7
    );
    assert!(!old.table_exists(None, "partial")?);
    drop(old);
    let backup = fs::read_dir(fixture.0.join("backups"))?
        .next()
        .expect("online backup")?
        .path();
    let restored = fixture.0.join("restored.db");
    fs::copy(backup, &restored)?;
    SqliteControlStore::open(&restored, ControlStoreConfig::default())?.shutdown()?;
    let db = Connection::open(&restored)?;
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
        CURRENT_CONTROL_SCHEMA_VERSION
    );
    let query = "SELECT creation_source,first_managed_at_ms,history_origin FROM sessions LEFT JOIN session_provenance USING(session_id) WHERE session_id='s'";
    let read = || {
        db.query_row(query, [], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
    };
    assert_eq!(read()?, (None, None, None));
    for (source, start, origin) in [
        ("internal", None, "includes_external"),
        ("external", Some(42), "includes_external"),
        ("internal", Some(7), "internal"),
    ] {
        db.execute(
            "INSERT OR REPLACE INTO session_provenance VALUES('s',?1,?2,?3)",
            rusqlite::params![source, start, origin],
        )?;
        assert_eq!(read()?, (Some(source.into()), start, Some(origin.into())));
    }
    Ok(())
}

#[test]
fn v8_variants_preserve_receipts_and_transcript_state() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("v8-variants");
    for typed in [false, true] {
        let path = fixture.0.join(format!("v8-{typed}.db"));
        let open = || SqliteControlStore::open(&path, ControlStoreConfig::default());
        let store = open()?;
        store.record_persistent_idempotency(
            PersistentIdempotencyEntry {
                client_id: "local:owner".into(),
                request_id: "r".into(),
                fingerprint: "fp".into(),
                receipt: Receipt::SessionRename {
                    session_id: "s".into(),
                },
                created_at_ms: 100,
            },
            512,
            0,
        )?;
        store.shutdown()?;
        let db = Connection::open(&path)?;
        if typed {
            db.execute_batch("DROP TABLE session_provenance; DROP TABLE transcript_recovery;")?;
        } else {
            db.execute_batch(r#"DROP TABLE command_idempotency;
                CREATE TABLE command_idempotency(client_id TEXT,request_id TEXT,fingerprint TEXT,outcome_json TEXT,created_at_ms INTEGER,PRIMARY KEY(client_id,request_id));
                INSERT INTO command_idempotency VALUES('local:owner','r','fp','{"status":"ok","response":{"action":"session_rename","data":{"sessionId":"s"}}}',100);
                INSERT INTO transcript_recovery(session_id,generation,pair_id,watermark) VALUES('s','gen','pair',42);"#)?;
        }
        db.pragma_update(None, "user_version", 8)?;
        drop(db);
        let store = open()?;
        assert!(store.has_persistent_key("local:owner", "r", 101, 100)?);
        store.shutdown()?;
        let db = Connection::open(&path)?;
        assert!(db.table_exists(None, "session_provenance")?);
        assert!(db.table_exists(None, "transcript_recovery")?);
        if !typed {
            assert_eq!(
                db.query_row("SELECT watermark FROM transcript_recovery", [], |row| row
                    .get::<_, i64>(
                    0
                ))?,
                42
            );
        }
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?,
            9
        );
    }
    Ok(())
}

#[test]
fn cstr_001_writer_connection_holds_exclusive_locking_mode_and_blocks_writers()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture = Fixture::new("cstr001-excl");
    let path = fixture.0.join("control.db");
    let migrations: Vec<(u32, String)> = DEFAULT_MIGRATIONS
        .iter()
        .map(|m| (m.target_version, m.sql.to_owned()))
        .collect();
    let holder = open_exclusive_and_migrate(
        &path,
        ControlStoreConfig::default(),
        CURRENT_CONTROL_SCHEMA_VERSION,
        &migrations,
    )?;

    // 在持锁连接本身上直接验证 PRAGMA locking_mode 精确为 exclusive。
    let holder_mode: String = holder.query_row("PRAGMA locking_mode;", [], |r| r.get(0))?;
    assert!(
        holder_mode.eq_ignore_ascii_case("exclusive"),
        "持锁连接 PRAGMA locking_mode 必须为 exclusive，实际：{holder_mode}"
    );

    // 独立外部连接不得写入，返回合法锁冲突错误。
    match Connection::open(&path) {
        Ok(ext) => {
            ext.busy_timeout(Duration::ZERO)?;
            let err = ext
                .execute(
                    "INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
                     VALUES ('ws-ext-check', 'D:/ext', 'Ext', 1)",
                    [],
                )
                .expect_err("独占持锁期间独立外部连接不得写入");
            assert!(
                matches!(
                    err.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
                ),
                "预期 SQLITE_BUSY/LOCKED，实际：{err}"
            );
        }
        Err(err) => {
            assert!(
                matches!(
                    err.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
                ),
                "打开外部连接失败但非锁冲突错误：{err}"
            );
        }
    }

    // 释放持锁连接后，新实例可正常独占打开并写入。
    drop(holder);
    let reopened = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    reopened.shutdown()?;
    Ok(())
}
