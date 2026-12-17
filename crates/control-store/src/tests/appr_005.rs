//! APPR-005 分开核对相邻版本迁移和现行生产入口。
use super::Fixture;
use crate::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel,
    CURRENT_CONTROL_SCHEMA_VERSION, ControlStoreConfig, ControlStoreError, ControlStoreInitError,
    DEFAULT_MIGRATIONS, MIGRATION_V1_TO_V2_SQL, MigrationStep, PersistentIdempotencyLookup,
    Receipt, SqliteControlStore, check_newer_schema_read_only, connection,
    open_exclusive_and_migrate, records,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

type Check = Result<(), Box<dyn std::error::Error>>;

const LEGACY: &str =
    r#"{"status":"ok","response":{"action":"session_rename","data":{"sessionId":"s"}}}"#;

fn seed_v2(path: &Path) -> Check {
    let db = connection::writer(path)?;
    db.execute_batch(
        "CREATE TABLE workspaces (
           workspace_id TEXT PRIMARY KEY, canonical_path TEXT NOT NULL UNIQUE,
           display_name TEXT NOT NULL, created_at_ms INTEGER NOT NULL);
         CREATE TABLE sessions (
           session_id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(workspace_id),
           harness_id TEXT NOT NULL, native_session_id TEXT, title TEXT,
           archived INTEGER NOT NULL DEFAULT 0, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL);
         CREATE INDEX idx_sessions_workspace ON sessions(workspace_id, updated_at_ms DESC);
         INSERT INTO workspaces VALUES ('w','/synthetic','fixture',1);
         INSERT INTO sessions VALUES ('s','w','test','native','old',0,2,3);",
    )?;
    db.execute_batch(MIGRATION_V1_TO_V2_SQL)?;
    db.execute(
        "INSERT INTO command_idempotency VALUES ('local:owner','r','fp',?1,100)",
        [LEGACY],
    )?;
    db.execute_batch(
        "INSERT INTO approval_audit VALUES (1,'s','a','selected','once','in_process','local:owner',4);
         PRAGMA user_version=2;",
    )?;
    verify_legacy(&db, 2)
}

fn version(db: &Connection) -> rusqlite::Result<u32> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

fn present(db: &Connection, query: &str) -> rusqlite::Result<bool> {
    db.query_row(query, [], |row| row.get(0))
}

fn verify_legacy(db: &Connection, expected: u32) -> Check {
    assert_eq!(version(db)?, expected);
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
        "ok"
    );
    assert!(present(
        db,
        "SELECT (SELECT count(*) FROM workspaces)=1 AND (SELECT count(*) FROM sessions)=1
           AND (SELECT count(*) FROM command_idempotency)=1 AND (SELECT count(*) FROM approval_audit)=1
           AND EXISTS (SELECT 1 FROM workspaces WHERE workspace_id='w' AND canonical_path='/synthetic'
             AND display_name='fixture' AND created_at_ms=1)
           AND EXISTS (SELECT 1 FROM sessions WHERE session_id='s' AND workspace_id='w' AND harness_id='test'
             AND native_session_id='native' AND title='old' AND archived=0 AND created_at_ms=2 AND updated_at_ms=3)
           AND EXISTS (SELECT 1 FROM approval_audit WHERE audit_id=1 AND session_id='s' AND approval_id='a'
             AND decision='selected' AND selected_option_id='once' AND source_channel='in_process'
             AND source_actor='local:owner' AND decided_at_ms=4)
           AND EXISTS (SELECT 1 FROM command_idempotency WHERE client_id='local:owner'
             AND request_id='r' AND fingerprint='fp' AND created_at_ms=100)"
    )?);
    let has_child = present(
        db,
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('approval_audit')
          WHERE name='subagent_session_id')",
    )?;
    assert_eq!(has_child, expected >= 3);
    if has_child {
        assert!(present(
            db,
            "SELECT subagent_session_id IS NULL FROM approval_audit WHERE audit_id=1"
        )?);
    }
    if expected <= 3 {
        assert!(!db.table_exists(None, "node_identity")?);
        assert!(db.query_row(
            "SELECT outcome_json=?1 FROM command_idempotency WHERE request_id='r'",
            [LEGACY],
            |r| r.get::<_, bool>(0)
        )?);
    }
    assert!(!db.table_exists(None, "appr_005_partial")?);
    assert!(!present(
        db,
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='appr_005_abort')"
    )?);
    Ok(())
}

fn verify_backup(root: &Path) -> Check {
    let mut paths = fs::read_dir(root.join("backups"))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<PathBuf>, _>>()?;
    assert_eq!(paths.len(), 1);
    let file = paths.pop().expect("one backup");
    assert!(
        file.file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("control.db.bak."))
    );
    assert!(fs::symlink_metadata(&file)?.file_type().is_file());
    verify_legacy(&connection::reader(&file)?, 2)
}

#[test]
fn adjacent_v2_to_v3_preserves_all_rows_and_backup() -> Check {
    let fixture = Fixture::new("appr-005-adjacent");
    let path = fixture.0.join("control.db");
    seed_v2(&path)?;
    // 公开入口只接受现行结构。仅在库内测试中将迁移引擎的终点设为 v3。
    check_newer_schema_read_only(&path, 3)?;
    let steps = DEFAULT_MIGRATIONS
        .iter()
        .map(|step| (step.target_version, step.sql.to_owned()))
        .collect::<Vec<_>>();
    let db = open_exclusive_and_migrate(&path, ControlStoreConfig::default(), 3, &steps)?;
    verify_legacy(&db, 3)?;
    verify_backup(&fixture.0)?;
    drop(db);
    verify_legacy(&connection::reader(&path)?, 3)
}

#[test]
fn failure_after_v3_ddl_rolls_back_schema_rows_and_version() -> Check {
    let fixture = Fixture::new("appr-005-rollback");
    let path = fixture.0.join("control.db");
    seed_v2(&path)?;
    let third = DEFAULT_MIGRATIONS
        .iter()
        .find(|step| step.target_version == 3)
        .expect("v3 migration");
    let injected = format!(
        "{}
         CREATE TABLE appr_005_partial(x INTEGER);
         UPDATE approval_audit SET subagent_session_id='temporary' WHERE audit_id=1;
         DELETE FROM command_idempotency WHERE request_id='r';
         CREATE TRIGGER appr_005_abort BEFORE INSERT ON appr_005_partial
         BEGIN SELECT RAISE(ABORT,'appr005_after_ddl'); END;
         INSERT INTO appr_005_partial VALUES (1);",
        third.sql
    );
    let steps = DEFAULT_MIGRATIONS
        .iter()
        .map(|step| MigrationStep {
            target_version: step.target_version,
            sql: if step.target_version == 3 {
                injected.as_str()
            } else {
                step.sql
            },
        })
        .collect::<Vec<_>>();
    let result = SqliteControlStore::open_with_migrations(
        &path,
        ControlStoreConfig::default(),
        CURRENT_CONTROL_SCHEMA_VERSION,
        &steps,
    );
    assert!(matches!(
        result,
        Err(ControlStoreInitError::MigrationFailed { target_version: 3, reason })
            if reason.contains("appr005_after_ddl")
    ));
    verify_legacy(&connection::reader(&path)?, 2)?;
    verify_backup(&fixture.0)
}

#[test]
fn full_production_migration_preserves_audit_and_replay() -> Check {
    let fixture = Fixture::new("appr-005-full");
    let path = fixture.0.join("control.db");
    seed_v2(&path)?;
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    assert_eq!(store.readiness().expect("current schema").schema_version, 9);
    assert!(matches!(
        store.check_persistent_idempotency("local:owner", "r", "fp", 101, 100)?,
        PersistentIdempotencyLookup::Replay(Receipt::SessionRename { session_id }) if session_id == "s"
    ));
    let entries = store.list_approval_audits("s")?;
    assert_eq!(entries.len(), 1);
    assert!(entries[0].subagent_session_id.is_none());
    assert_eq!(entries[0].approval_id, "a");
    assert!(matches!(
        store.record_approval_audit(entries[0].clone()),
        Err(ControlStoreError::AlreadyExists(_))
    ));
    verify_backup(&fixture.0)?;
    store.shutdown()?;
    verify_legacy(&connection::reader(&path)?, 9)
}

#[test]
fn fresh_production_store_rejects_blank_child_and_persists_both_sources() -> Check {
    let fixture = Fixture::new("appr-005-fresh");
    let path = fixture.0.join("control.db");
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    assert_eq!(store.readiness().expect("fresh schema").schema_version, 9);
    let parent = ApprovalAuditRecord {
        session_id: "s".into(),
        subagent_session_id: None,
        approval_id: "root".into(),
        decision: ApprovalAuditDecision::Selected,
        selected_option_id: Some("once".into()),
        source_channel: ApprovalSourceChannel::LocalOwnerIpc,
        source_actor: "local:owner".into(),
        decided_at_ms: 1,
    };
    let child = ApprovalAuditRecord {
        subagent_session_id: Some("sub-audit-1".into()),
        approval_id: "child".into(),
        source_channel: ApprovalSourceChannel::RemoteWss,
        source_actor: "device:fixture".into(),
        decided_at_ms: 2,
        ..parent.clone()
    };
    for invalid in ["", "  "] {
        let record = ApprovalAuditRecord {
            subagent_session_id: Some(invalid.into()),
            ..child.clone()
        };
        assert!(matches!(
            records::validate_approval_audit_record(&record),
            Err(ControlStoreError::InvalidInput(_))
        ));
        assert!(matches!(
            store.record_approval_audit(record),
            Err(ControlStoreError::InvalidInput(_))
        ));
    }
    assert!(store.list_approval_audits("s")?.is_empty());
    for record in [&parent, &child] {
        records::validate_approval_audit_record(record)?;
        store.record_approval_audit(record.clone())?;
    }
    store.shutdown()?;
    let reopened = SqliteControlStore::open(&path, ControlStoreConfig::default())?;
    assert!(reopened.list_approval_audits("s")?.eq(&[parent, child]));
    reopened.shutdown()?;
    assert!(!fixture.0.join("backups").exists());
    Ok(())
}

#[test]
fn higher_schema_refused_without_byte_changes() -> Check {
    let fixture = Fixture::new("appr-005-newer");
    let path = fixture.0.join("control.db");
    seed_v2(&path)?;
    connection::writer(&path)?.execute_batch("PRAGMA user_version=99;")?;
    let before = Sha256::digest(fs::read(&path)?);
    assert!(matches!(
        SqliteControlStore::open(&path, ControlStoreConfig::default()),
        Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: 99,
            supported: CURRENT_CONTROL_SCHEMA_VERSION,
        })
    ));
    assert_eq!(before, Sha256::digest(fs::read(&path)?));
    assert!(!fixture.0.join("backups").exists());
    Ok(())
}
