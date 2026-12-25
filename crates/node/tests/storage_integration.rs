//! `auriga-node` 控制面与展示快照存储集成验收测试（覆盖 `CSTR-001`~`CSTR-006`）。

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use auriga_node::test_support::control_port::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
    ControlStoreError, InMemoryControlStore, PersistentIdempotencyEntry,
    PersistentIdempotencyLookup, SessionRecord, StoreReadiness, WorkspaceRecord,
};
use auriga_node::test_support::control_store::{
    CURRENT_CONTROL_SCHEMA_VERSION, ControlStoreConfig, ControlStoreInitError, MigrationStep,
    SqliteControlStore,
};
use auriga_node::test_support::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState,
};
use auriga_node::test_support::snapshot_adapter::HostSnapshotRecoveryAdapter;
use auriga_protocol::{
    DeltaMergeMode, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

#[cfg(windows)]
#[path = "storage_integration/long_paths.rs"]
mod long_paths;

const CONCURRENT_WRITE_CHILD_ENV: &str = "AURIGA_CSTR001_CONCURRENT_DB";

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    std::env::temp_dir().join(format!("auriga-cstr-{label}-{}-{id:x}", std::process::id()))
}

#[test]
fn cstr_011_receipt_and_error_diagnostics_are_redacted() {
    use auriga_node::test_support::control_port::{PairedDeviceWrite, Receipt};
    let sentinel = "PRIVATE-/Users/alice/token";
    let device = PairedDeviceWrite {
        device_id: "client".into(),
        public_key_b64: sentinel.into(),
        push_target_id: Some(sentinel.into()),
        updated_at_ms: 1,
        role: "client".into(),
    };
    let row = PersistentIdempotencyEntry {
        client_id: sentinel.into(),
        request_id: sentinel.into(),
        fingerprint: sentinel.into(),
        created_at_ms: 1,
        receipt: Receipt::SessionRename(auriga_protocol::SessionMutationAck {
            session_id: sentinel.into(),
        }),
    };
    let workspace = sample_workspace("ws", sentinel, sentinel, 1);
    let error = ControlStoreError::Unavailable(sentinel.into());
    let init = ControlStoreInitError::Sqlite(sentinel.into());
    let lookup = PersistentIdempotencyLookup::Replay(row.receipt.clone());
    let diagnostic =
        format!("{device:?} {row:?} {lookup:?} {workspace:?} {error} {error:?} {init} {init:?}");
    assert!(!diagnostic.contains(sentinel));
}

#[test]
fn cstr_014_v7_receipts_are_projected_or_the_whole_migration_rolls_back() {
    use auriga_node::test_support::control_port::Receipt;
    for broken in [true, false] {
        let dir = unique_temp_dir("receipt-v7");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("control.db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch("PRAGMA user_version=7;
            CREATE TABLE command_idempotency(client_id TEXT,request_id TEXT,fingerprint TEXT,outcome_json TEXT,created_at_ms INTEGER,PRIMARY KEY(client_id,request_id));").unwrap();
            let legacy = r#"{"status":"ok","response":{"action":"session_rename","data":{"sessionId":"s","title":"PRIVATE","workspacePath":"SECRET","idleWarning":{"triggeredAtMs":12,"idleSecs":34}}}}"#;
            for (id, raw) in [
                ("a", legacy),
                (
                    "b",
                    if broken {
                        "SECRET-invalid"
                    } else {
                        r#"{"status":"err","category":"invalid_request","message":"PRIVATE"}"#
                    },
                ),
            ] {
                db.execute(
                    "INSERT INTO command_idempotency VALUES('local:owner',?1,'same',?2,100)",
                    [id, raw],
                )
                .unwrap();
            }
        }
        let opened = SqliteControlStore::open(&path, ControlStoreConfig::default());
        let backups = collect_backup_files(&dir.join("backups"));
        assert_eq!(backups.len(), 1);
        let backup =
            Connection::open_with_flags(&backups[0], OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(backup.query_row("SELECT count(*) FROM command_idempotency WHERE outcome_json LIKE '%idleWarning%'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        drop(backup);
        if broken {
            assert!(matches!(
                opened,
                Err(ControlStoreInitError::MigrationFailed {
                    target_version: 9,
                    ..
                })
            ));
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                7
            );
            assert_eq!(
                db.query_row(
                    "SELECT count(outcome_json) FROM command_idempotency",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                2
            );
        } else {
            let store = opened.unwrap();
            assert!(
                matches!(store.check_persistent_idempotency("local:owner","a","same",101,100).unwrap(),PersistentIdempotencyLookup::Replay(Receipt::SessionRename(ack)) if ack.session_id=="s")
            );
            assert_eq!(
                store
                    .check_persistent_idempotency("local:owner", "b", "same", 101, 100)
                    .unwrap(),
                PersistentIdempotencyLookup::Replay(Receipt::Unavailable)
            );
            store.shutdown().unwrap();
            let db = Connection::open(&path).unwrap();
            assert_eq!(db.query_row("SELECT count(*) FROM command_idempotency WHERE payload LIKE '%PRIVATE%' OR payload LIKE '%SECRET%' OR payload LIKE '%idleWarning%'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn cstr_012_corrupt_receipt_does_not_become_a_miss() {
    use auriga_node::test_support::control_port::Receipt;
    let dir = unique_temp_dir("receipt-damage");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("control.db");
    SqliteControlStore::open(&path, ControlStoreConfig::default())
        .unwrap()
        .shutdown()
        .unwrap();
    let db = Connection::open(&path).unwrap();
    let valid = r#"{"SessionRename":{"session_id":"s"}}"#;
    for (key, kind, version, data) in [
        ("version", "SessionRename", 2, valid),
        ("kind", "SessionCreate", 1, valid),
        ("corrupt", "SessionRename", 1, "{"),
        (
            "extra",
            "SessionRename",
            1,
            r#"{"SessionRename":{"session_id":"s","title":"PRIVATE"}}"#,
        ),
    ] {
        db.execute(
            "INSERT INTO command_idempotency VALUES('local:owner',?1,'same',?2,?3,?4,100)",
            rusqlite::params![key, kind, version, data],
        )
        .unwrap();
    }
    drop(db);
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    for key in ["version", "kind", "corrupt", "extra"] {
        assert_eq!(
            store
                .check_persistent_idempotency("local:owner", key, "same", 101, 100)
                .unwrap(),
            PersistentIdempotencyLookup::Replay(Receipt::Unavailable)
        );
        assert_eq!(
            store
                .check_persistent_idempotency("local:owner", key, "different", 101, 100)
                .unwrap(),
            PersistentIdempotencyLookup::Conflict
        );
    }
    store.shutdown().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cstr_015_016_same_local_key_is_node_scoped_and_survives_delete() {
    use auriga_node::test_support::control_port::Receipt;
    let root = unique_temp_dir("receipt-nodes");
    fs::create_dir_all(&root).unwrap();
    for sid in ["alpha", "beta"] {
        let path = root.join(sid);
        let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
        let key = ("local:owner", "create", "fp");
        assert_eq!(
            store
                .check_persistent_idempotency(key.0, key.1, key.2, 100, 100)
                .unwrap(),
            PersistentIdempotencyLookup::Fresh
        );
        store
            .register_workspace(sample_workspace("ws", "/fixture", "local", 1))
            .unwrap();
        store
            .create_session(sample_session(sid, "ws", None, true, 10, 10))
            .unwrap();
        let receipt = Receipt::SessionCreate(auriga_protocol::SessionCreatedResult {
            session_id: sid.into(),
            generation: TimelineGeneration::new(1, 2),
        });
        store
            .record_persistent_idempotency(
                PersistentIdempotencyEntry {
                    client_id: key.0.into(),
                    request_id: key.1.into(),
                    fingerprint: key.2.into(),
                    created_at_ms: 100,
                    receipt: receipt.clone(),
                },
                512,
                0,
            )
            .unwrap();
        assert!(store.delete_session_hard(sid).unwrap());
        store.shutdown().unwrap();
        let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
        assert_eq!(
            store
                .check_persistent_idempotency(key.0, key.1, key.2, 199, 100)
                .unwrap(),
            PersistentIdempotencyLookup::Replay(receipt)
        );
        assert!(store.get_session(sid).unwrap().is_none());
        assert_eq!(
            store
                .check_persistent_idempotency(key.0, key.1, key.2, 200, 100)
                .unwrap(),
            PersistentIdempotencyLookup::Fresh
        );
        store.shutdown().unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("读取文件失败：{e}"));
    let mut h = Sha256::new();
    h.update(&bytes);
    format!("{:x}", h.finalize())
}

fn sample_workspace(id: &str, path: &str, name: &str, ts: i64) -> WorkspaceRecord {
    WorkspaceRecord {
        workspace_id: id.to_owned(),
        canonical_path: path.to_owned(),
        display_name: name.to_owned(),
        created_at_ms: ts,
    }
}

fn sample_session(
    id: &str,
    ws_id: &str,
    title: Option<&str>,
    archived: bool,
    created: i64,
    updated: i64,
) -> SessionRecord {
    SessionRecord {
        session_id: id.to_owned(),
        workspace_id: ws_id.to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: None,
        title: title.map(str::to_owned),
        archived,
        created_at_ms: created,
        updated_at_ms: updated,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
    }
}

#[test]
fn cstr_001_exclusive_lock_rejects_concurrent_writes_and_releases_on_shutdown() {
    if let Ok(db_str) = std::env::var(CONCURRENT_WRITE_CHILD_ENV) {
        let ext = Connection::open(&db_str).unwrap_or_else(|e| {
            // 若连打开都直接报 BUSY/LOCKED，同样证明独占锁生效。
            if is_busy_or_locked(&e) {
                std::process::exit(0);
            }
            panic!("子进程打开库出现非锁错误：{e}");
        });
        let _ = ext.busy_timeout(Duration::ZERO);
        let write_res = ext.execute(
            "INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
             VALUES ('ws-child', 'D:/child', 'Child', 999)",
            [],
        );
        match write_res {
            Err(err) if is_busy_or_locked(&err) => std::process::exit(0),
            Err(err) => panic!("预期锁冲突错误，实际：{err}"),
            Ok(_) => panic!("安全违规：独占锁期间独立子进程竟写入成功！"),
        }
    }

    let root = unique_temp_dir("cstr001");
    let db_path = root.join("control.db");

    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("打开 control.db 失败：{e}"));
    let ws = sample_workspace("ws-1", "D:/repo/a", "Repo A", 100);
    assert_eq!(store.register_workspace(ws.clone()), Ok(ws.clone()));
    let sess = sample_session("s-1", "ws-1", Some("Hello"), false, 100, 100);
    assert_eq!(store.create_session(sess.clone()), Ok(sess.clone()));

    // 1. 同进程独立连接并发写入必须被 EXCLUSIVE 锁立即拒绝（绝不静默跳过非锁异常，
    //    且不错误要求独立外部连接自身的 PRAGMA locking_mode 等于持锁连接模式）。
    match Connection::open(&db_path) {
        Ok(ext) => {
            ext.busy_timeout(Duration::ZERO)
                .unwrap_or_else(|e| panic!("设置外部连接 busy_timeout 失败：{e}"));
            let write_err = ext
                .execute(
                    "INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
                     VALUES ('ws-ext', 'D:/ext', 'Ext', 200)",
                    [],
                )
                .err()
                .unwrap_or_else(|| panic!("运行期外部同进程连接不得写入成功"));
            assert!(
                is_busy_or_locked(&write_err),
                "预期 SQLITE_BUSY/LOCKED，实际：{write_err}"
            );
        }
        Err(err) => {
            assert!(
                is_busy_or_locked(&err),
                "同进程独立连接打开失败且非合法锁冲突错误：{err}"
            );
        }
    }
    // 同进程第二个 SqliteControlStore 实例尝试独占打开必须返回 DatabaseLocked。
    assert!(
        matches!(
            SqliteControlStore::open(&db_path, ControlStoreConfig::default()),
            Err(ControlStoreInitError::DatabaseLocked { .. })
        ),
        "运行期第二个 SqliteControlStore 实例必须因独占锁被拒"
    );

    // 2. 独立子进程打开同一文件尝试并发写入同样必须被拒绝。
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
    let status = Command::new(exe)
        .env(CONCURRENT_WRITE_CHILD_ENV, &db_path)
        .args([
            "--exact",
            "cstr_001_exclusive_lock_rejects_concurrent_writes_and_releases_on_shutdown",
            "--nocapture",
            "-q",
        ])
        .status()
        .unwrap_or_else(|e| panic!("拉起并发写校验子进程失败：{e}"));
    assert!(status.success(), "独立子进程并发写拒斥验证失败：{status}");

    // 3. 有序停机释放锁后，新实例必须立即重开并完整读回数据。
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let reopened = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("停机后重开失败：{e}"));
    assert_eq!(reopened.get_workspace("ws-1"), Ok(Some(ws)));
    assert_eq!(reopened.get_session("s-1"), Ok(Some(sess)));
    reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
#[allow(clippy::too_many_lines)]
fn cstr_002_online_backup_forward_migration_rotation_and_atomic_rollback() {
    let root = unique_temp_dir("cstr002");
    let db_ok = root.join("ok").join("control.db");
    let backups_ok = root.join("ok").join("backups");

    // 1. 准备当前支持版本的库与真实工作区 + 会话业务数据。
    {
        let s = SqliteControlStore::open(&db_ok, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = s
            .register_workspace(sample_workspace("ws-keep", "D:/keep", "Keep", 42))
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = s
            .create_session(sample_session(
                "s-keep",
                "ws-keep",
                Some("Keep Session"),
                false,
                42,
                42,
            ))
            .unwrap_or_else(|e| panic!("{e}"));
        s.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    // 2. 连续多轮升级验证在线备份、只读打开验真与最多保留 max_backups=5 份按时间序淘汰最旧备份。
    let mut applied_steps = Vec::new();
    let cfg = ControlStoreConfig {
        queue_capacity: 64,
        max_backups: 5,
    };
    let base_ver = CURRENT_CONTROL_SCHEMA_VERSION;
    let migration_sqls: Vec<(u32, String)> = (1_u32..=6_u32)
        .map(|offset| {
            let ver = base_ver + offset;
            (
                ver,
                format!("CREATE TABLE mig_v{ver} (id INTEGER PRIMARY KEY);"),
            )
        })
        .collect();
    let mut prev_backups: Vec<PathBuf> = Vec::new();
    for (round_idx, (ver, sql)) in migration_sqls.iter().enumerate() {
        applied_steps.push(MigrationStep {
            target_version: *ver,
            sql,
        });
        let upgraded = SqliteControlStore::open_with_migrations(&db_ok, cfg, *ver, &applied_steps)
            .unwrap_or_else(|e| panic!("升级至 v{ver} 失败：{e}"));
        assert_eq!(
            upgraded.readiness(),
            Ok(StoreReadiness {
                schema_version: *ver
            })
        );
        assert!(upgraded.get_workspace("ws-keep").is_ok_and(|w| w.is_some()));
        assert!(upgraded.get_session("s-keep").is_ok_and(|s| s.is_some()));
        upgraded.shutdown().unwrap_or_else(|e| panic!("{e}"));

        let curr_backups = collect_backup_files(&backups_ok);
        let expected_len = (round_idx + 1).min(cfg.max_backups);
        assert_eq!(
            curr_backups.len(),
            expected_len,
            "第 {} 轮升级后备份数必须为 {expected_len}",
            round_idx + 1
        );
        if prev_backups.len() == cfg.max_backups {
            let oldest = &prev_backups[0];
            assert!(
                !curr_backups.contains(oldest),
                "轮转超限时必须精准淘汰时间序最旧备份：{}",
                oldest.display()
            );
            for retained in &prev_backups[1..] {
                assert!(
                    curr_backups.contains(retained),
                    "较新备份不得被误删：{}",
                    retained.display()
                );
            }
        }
        prev_backups = curr_backups;
    }

    let backup_files = prev_backups;
    assert_eq!(
        backup_files.len(),
        5,
        "轮转后在线备份必须有界保留最近 5 份，实际：{}",
        backup_files.len()
    );
    // 验证最新在线备份可被独立只读连接打开并包含迁移前工作区与会话业务数据。
    let latest_bak = backup_files
        .last()
        .unwrap_or_else(|| panic!("应至少存在一份在线备份"));
    let ro_bak = Connection::open_with_flags(latest_bak, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("在线备份必须可读：{e}"));
    let kept_count: i64 = ro_bak
        .query_row(
            "SELECT COUNT(*) FROM workspaces WHERE workspace_id = 'ws-keep';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(kept_count, 1);
    let kept_sess: i64 = ro_bak
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE session_id = 's-keep' AND workspace_id = 'ws-keep';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(kept_sess, 1, "在线备份必须完整保留迁移前真实 session 记录");
    drop(ro_bak);

    verify_failed_migration_rollback(&root, cfg);
    let _ = fs::remove_dir_all(&root);
}

fn verify_failed_migration_rollback(root: &Path, cfg: ControlStoreConfig) {
    // 失败迁移回滚验证（第 1 条建表产生副作用，第 2 条失败）。
    let db_fail = root.join("fail").join("control.db");
    let backups_fail = root.join("fail").join("backups");
    {
        let s = SqliteControlStore::open(&db_fail, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = s
            .register_workspace(sample_workspace("ws-safe", "D:/safe", "Safe", 77))
            .unwrap_or_else(|e| panic!("{e}"));
        s.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    // NSA-005：先提交同一宿主的展示库标记，再触发控制库迁移失败。
    let other = root.join("fail/transcript.db");
    let open_display = || {
        TranscriptStore::open(
            &other,
            root.join("fail/blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("display")
    };
    let display = open_display();
    display
        .mark_session_active("committed")
        .expect("display marker");
    display.shutdown().expect("close display");
    drop(display);

    let fail_ver = CURRENT_CONTROL_SCHEMA_VERSION + 1;
    let failing_steps = [MigrationStep {
        target_version: fail_ver,
        sql: "CREATE TABLE test_next_partial(id INTEGER);
              INSERT INTO nonexistent_table_trigger_fail VALUES (1);",
    }];
    let fail_res =
        SqliteControlStore::open_with_migrations(&db_fail, cfg, fail_ver, &failing_steps);
    assert!(matches!(
        fail_res,
        Err(ControlStoreInitError::MigrationFailed {
            target_version,
            ..
        }) if target_version == fail_ver
    ));

    // 备份必须保留，主库版本号必须回滚为当前基线版本且 test_next_partial 不存在。
    assert_eq!(collect_backup_files(&backups_fail).len(), 1);
    let verify = Connection::open_with_flags(&db_fail, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver_after: u32 = verify
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    let partial_exists: i64 = verify
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'test_next_partial';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let safe_ws_count: i64 = verify
        .query_row(
            "SELECT COUNT(*) FROM workspaces WHERE workspace_id = 'ws-safe';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(
        ver_after, CURRENT_CONTROL_SCHEMA_VERSION,
        "失败迁移必须完整回滚版本号至当前基线"
    );
    assert_eq!(partial_exists, 0, "失败迁移的部分建表副作用必须回滚清除");
    assert_eq!(safe_ws_count, 1);
    let display = open_display();
    assert!(
        display
            .recovery_snapshot("committed")
            .expect("marker")
            .is_dirty
    );
    display.shutdown().expect("close display");
}

#[test]
fn nsa_005_failed_transcript_migration_keeps_control_commit()
-> Result<(), Box<dyn std::error::Error>> {
    let root = unique_temp_dir("nsa005");
    fs::create_dir_all(&root)?;
    let control = root.join("control.db");
    let transcript = root.join("transcript.db");
    let marker = sample_workspace("ws-safe", "D:/safe", "Safe", 77);
    {
        let db = SqliteControlStore::open(&control, ControlStoreConfig::default())?;
        db.register_workspace(marker.clone())?;
        db.shutdown()?;
    }
    // 在创建 v7 后段表时触发真实 DDL 冲突，先前建表也必须回滚。
    Connection::open(&transcript)?.execute_batch("CREATE TABLE pending_blob_gc(conflict);")?;
    let result = TranscriptStore::open(
        &transcript,
        root.join("blobs"),
        TranscriptStoreConfig::default(),
    );
    assert!(matches!(
        result,
        Err(auriga_transcript_store::TranscriptError::Sqlite {
            context: "迁移展示库至 v7",
            ..
        })
    ));
    {
        let check = Connection::open_with_flags(&transcript, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        assert!(check.table_exists(None, "pending_blob_gc")?);
        assert!(!check.table_exists(None, "gap_ranges")?);
        assert_eq!(
            check.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?,
            0
        );
    }
    let db = SqliteControlStore::open(&control, ControlStoreConfig::default())?;
    assert_eq!(db.get_workspace("ws-safe")?, Some(marker));
    db.shutdown()?;
    drop(db);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn cstr_003_newer_schema_rejected_with_zero_byte_mutation_and_no_wal_residue() {
    let root = unique_temp_dir("cstr003");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    let db_path = root.join("control.db");

    {
        let c = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch(
            "CREATE TABLE future_data (id INTEGER PRIMARY KEY, val TEXT);
             INSERT INTO future_data (id, val) VALUES (1, 'untouched');
             PRAGMA user_version = 99;",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    let hash_before = sha256_file(&db_path);
    let entries_before = list_dir_names(&root);

    let res = SqliteControlStore::open(&db_path, ControlStoreConfig::default());
    assert!(matches!(
        res,
        Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: 99,
            supported: CURRENT_CONTROL_SCHEMA_VERSION,
        })
    ));

    let hash_after = sha256_file(&db_path);
    let entries_after = list_dir_names(&root);
    assert_eq!(hash_before, hash_after, "高版本拒启绝对禁止改写任何字节");
    assert_eq!(
        entries_before, entries_after,
        "高版本拒启不得残留 -wal/-shm 或 backups/ 目录"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cstr_004_parity_between_in_memory_and_sqlite_plus_recovery_degradation() {
    let root = unique_temp_dir("cstr004");
    let db_path = root.join("control.db");

    let mem = InMemoryControlStore::new();
    let sql = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));

    let mem_trace = exercise_control_store(&mem);
    let sql_trace = exercise_control_store(&sql);
    assert_eq!(
        mem_trace, sql_trace,
        "InMemoryControlStore 与 SqliteControlStore 对相同调用序列必须语义完全一致"
    );
    sql.shutdown().unwrap_or_else(|e| panic!("{e}"));

    let reopened =
        SqliteControlStore::open(&db_path, ControlStoreConfig::default()).expect("reopen control");
    assert_eq!(reopened.get_workspace("ws-1"), mem.get_workspace("ws-1"));
    assert_eq!(
        reopened
            .get_session("s-1")
            .expect("query")
            .expect("persisted session"),
        mem_trace.update_ok.expect("updated session")
    );
    reopened.shutdown().expect("close control");

    verify_snapshot_recovery_adapter(&root);
    let _ = fs::remove_dir_all(&root);
}

#[derive(Debug, Eq, PartialEq)]
struct StoreTrace {
    readiness: Result<StoreReadiness, auriga_protocol::ContractErrorCategory>,
    reg_ws1: Result<WorkspaceRecord, ControlStoreError>,
    reg_dup_path: Result<WorkspaceRecord, ControlStoreError>,
    reg_conflict_id: Result<WorkspaceRecord, ControlStoreError>,
    reg_blank: Result<WorkspaceRecord, ControlStoreError>,
    reg_ws2: Result<WorkspaceRecord, ControlStoreError>,
    get_ws1: Result<Option<WorkspaceRecord>, ControlStoreError>,
    list_ws: Result<Vec<WorkspaceRecord>, ControlStoreError>,
    create_orphan: Result<SessionRecord, ControlStoreError>,
    create_s1: Result<SessionRecord, ControlStoreError>,
    create_s1_dup: Result<SessionRecord, ControlStoreError>,
    create_s2_archived: Result<SessionRecord, ControlStoreError>,
    get_s1: Result<Option<SessionRecord>, ControlStoreError>,
    list_active: Result<Vec<SessionRecord>, ControlStoreError>,
    list_all: Result<Vec<SessionRecord>, ControlStoreError>,
    update_ok: Result<SessionRecord, ControlStoreError>,
    update_missing: Result<SessionRecord, ControlStoreError>,
    update_blank: Result<SessionRecord, ControlStoreError>,
}

fn exercise_control_store<S: ControlStore>(store: &S) -> StoreTrace {
    let ws1 = sample_workspace("ws-1", "D:/alpha", "Alpha", 10);
    let ws_dup_path = sample_workspace("ws-dup-id", "D:/alpha", "Dup Path", 20);
    let ws_conflict = sample_workspace("ws-1", "D:/conflict", "Conflict", 30);
    let ws_blank = sample_workspace("", "D:/blank", "Blank", 35);
    let ws2 = sample_workspace("ws-2", "D:/beta", "Beta", 15);

    let s_orphan = sample_session("s-o", "ws-missing", None, false, 10, 10);
    let s1 = sample_session("s-1", "ws-1", Some("Init"), false, 20, 25);
    let s2 = sample_session("s-2", "ws-2", Some("Arch"), true, 30, 80);

    StoreTrace {
        readiness: store.readiness(),
        reg_ws1: store.register_workspace(ws1),
        reg_dup_path: store.register_workspace(ws_dup_path),
        reg_conflict_id: normalize_err(store.register_workspace(ws_conflict)),
        reg_blank: normalize_err(store.register_workspace(ws_blank)),
        reg_ws2: store.register_workspace(ws2),
        get_ws1: store.get_workspace("ws-1"),
        list_ws: store.list_workspaces(),
        create_orphan: normalize_err(store.create_session(s_orphan)),
        create_s1: store.create_session(s1.clone()),
        create_s1_dup: normalize_err(store.create_session(s1)),
        create_s2_archived: store.create_session(s2),
        get_s1: store.get_session("s-1"),
        list_active: store.list_sessions(false),
        list_all: store.list_sessions(true),
        update_ok: store.update_session_title("s-1", Some("Updated".to_owned()), 120),
        update_missing: normalize_err(store.update_session_title("no-such", None, 130)),
        update_blank: normalize_err(store.update_session_title("  ", None, 130)),
    }
}

/// 比较错误分类语义（屏蔽不同底层对描述文案后缀的微调，严格校对错误变体完全一致）。
fn normalize_err<T>(res: Result<T, ControlStoreError>) -> Result<T, ControlStoreError> {
    res.map_err(|err| match err {
        ControlStoreError::AlreadyExists(_) => ControlStoreError::AlreadyExists(String::new()),
        ControlStoreError::NotFound(_) => ControlStoreError::NotFound(String::new()),
        ControlStoreError::InvalidInput(_) => ControlStoreError::InvalidInput(String::new()),
        ControlStoreError::Unavailable(_) => ControlStoreError::Unavailable(String::new()),
    })
}

// NSA-004：无代际空页显式声明零边界，普通分页没有固定视图的完整性承诺。
fn verify_page_boundaries(store: &Arc<TranscriptStore>, generation: TimelineGeneration) {
    use auriga_node::test_support::{HostSnapshotReadAdapter, snapshot::SnapshotReadSource};
    use auriga_protocol::TurnPageDirectionWire::BackwardFromLatest;
    let reader = HostSnapshotReadAdapter::new(Arc::clone(store));
    let query = |id| {
        reader
            .query_history_page(id, None, None, BackwardFromLatest, None, 1)
            .expect("query page")
    };
    let empty = query("never-written");
    assert!(empty.items.is_empty());
    assert_eq!(empty.generation, None);
    assert_eq!(empty.persisted_watermark_seq, 0);
    assert_eq!(empty.boundary_seq, Some(0));
    assert_eq!(
        (empty.first_turn_complete, empty.last_turn_complete),
        (Some(true), Some(true))
    );
    let ordinary = query("sess-clean");
    assert_eq!(ordinary.generation, Some(generation));
    assert_eq!(ordinary.persisted_watermark_seq, 1);
    assert_eq!(ordinary.items.len(), 1);
    assert_eq!(ordinary.items[0].item_key, "k1");
    assert_eq!(ordinary.boundary_seq, None);
    assert_eq!(
        (ordinary.first_turn_complete, ordinary.last_turn_complete),
        (None, None)
    );
    for page in [empty, ordinary] {
        assert!(!page.has_write_gap);
        assert!(page.recovery_id.is_none() && page.next_continuation.is_none());
    }
}

fn clean_delta(gen1: TimelineGeneration, seq1: NonZeroU64) -> TranscriptDeltaEntry {
    TranscriptDeltaEntry {
        root_session_id: "sess-clean".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(gen1, seq1).unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            display: None,
            item_key: "k1".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("ok".to_owned()),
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

fn verify_snapshot_recovery_adapter(root: &Path) {
    let t_db = root.join("transcript.db");
    let t_blobs = root.join("blobs");
    let store = Arc::new(
        TranscriptStore::open(&t_db, &t_blobs, TranscriptStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}")),
    );
    let adapter = HostSnapshotRecoveryAdapter::new(Arc::clone(&store));

    let gen1 = TimelineGeneration::new(0xABCD, 1);
    let seq1 = NonZeroU64::new(1).unwrap_or(NonZeroU64::MIN);
    store
        .mark_session_active("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .append_delta(clean_delta(gen1, seq1))
        .expect("submit clean delta");
    store
        .flush_session_clean("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));

    verify_page_boundaries(&store, gen1);
    let clean_state = adapter.recovery_state("sess-clean");
    assert_eq!(clean_state.dirty, SessionDirtyState::Clean);
    let wm_clean = clean_state
        .watermark
        .unwrap_or_else(|| panic!("应存在健康水位"));
    assert_eq!(wm_clean.generation(), gen1);
    assert_eq!(wm_clean.last_event_seq(), 1);
    assert!(!wm_clean.has_write_gap());

    // 活跃脏标记和写失败缺口应精确映射。
    store
        .mark_session_active("sess-dirty-gap")
        .unwrap_or_else(|e| panic!("{e}"));
    store.inject_fail_next_write_for_test();
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "sess-dirty-gap".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(gen1, seq1).unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            display: None,
            item_key: "k2".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("gap".to_owned()),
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
    assert!(
        store.flush_pending_keep_dirty("sess-dirty-gap").is_err(),
        "写盘故障时 flush_pending_keep_dirty 必须真实上抛错误，同时保留脏标与写缺口"
    );
    let dirty_state = adapter.recovery_state("sess-dirty-gap");
    assert_eq!(dirty_state.dirty, SessionDirtyState::DirtyUnclosed);
    assert!(dirty_state.watermark.is_some_and(|w| w.has_write_gap()));

    assert_unconfirmed_first_delta(&store);

    // 即便既有适配器已持有存储实例，当磁盘文件被损坏后，查询仍须无阻塞安全降级。
    fs::write(&t_db, b"corrupted-after-open").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        adapter.recovery_state("sess-clean"),
        SnapshotRecoveryState::unavailable()
    );

    // 损坏库打开或读取故障必须无阻塞、不 panic 保守降级为 unavailable()。
    let corrupt_db = root.join("corrupt_transcript.db");
    fs::write(&corrupt_db, b"corrupt-non-sqlite-header").unwrap_or_else(|e| panic!("{e}"));
    let corrupt_open = TranscriptStore::open(
        &corrupt_db,
        root.join("cblobs"),
        TranscriptStoreConfig::default(),
    );
    let fallback_adapter = HostSnapshotRecoveryAdapter::from_open_result(corrupt_open);
    assert_eq!(
        fallback_adapter.recovery_state("any-session"),
        SnapshotRecoveryState::unavailable()
    );
}

#[test]
fn cstr_005_v1_online_backup_upgrade_v2_rollback_and_empty_db_init() {
    let root = unique_temp_dir("cstr005");
    verify_v1_to_v2_upgrade(&root);
    verify_v1_to_v2_failure_rollback(&root);
    verify_empty_v2_init_without_backup(&root);
    verify_v2_newer_schema_zero_mutation(&root);
    let _ = fs::remove_dir_all(&root);
}

fn seed_real_v1_database(db_path: &Path) {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|e| panic!("创建目录失败：{e}"));
    }
    let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("创建 v1 库失败：{e}"));
    conn.execute_batch(
        "CREATE TABLE workspaces (
           workspace_id   TEXT PRIMARY KEY,
           canonical_path TEXT NOT NULL UNIQUE,
           display_name   TEXT NOT NULL,
           created_at_ms  INTEGER NOT NULL
         );
         CREATE TABLE sessions (
           session_id        TEXT PRIMARY KEY,
           workspace_id      TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
           harness_id        TEXT NOT NULL,
           native_session_id TEXT,
           title             TEXT,
           archived          INTEGER NOT NULL DEFAULT 0,
           created_at_ms     INTEGER NOT NULL,
           updated_at_ms     INTEGER NOT NULL
         );
         CREATE INDEX idx_sessions_workspace
           ON sessions (workspace_id, updated_at_ms DESC);
         INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
           VALUES ('ws-v1', 'D:/legacy/ws1', 'Legacy WS', 100);
         INSERT INTO sessions (session_id, workspace_id, harness_id, native_session_id, title, archived, created_at_ms, updated_at_ms)
           VALUES ('s-v1', 'ws-v1', 'codex', 'nat-v1', 'Old Title', 0, 100, 200);
         PRAGMA user_version = 1;",
    )
    .unwrap_or_else(|e| panic!("写入真实 v1 数据失败：{e}"));
}

fn table_exists(conn: &Connection, table_name: &str) -> bool {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1;",
            [table_name],
            |r| r.get(0),
        )
        .unwrap_or(0);
    count == 1
}

fn index_exists(conn: &Connection, index_name: &str) -> bool {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1;",
            [index_name],
            |r| r.get(0),
        )
        .unwrap_or(0);
    count == 1
}

#[allow(clippy::too_many_lines)]
fn verify_v1_to_v2_upgrade(root: &Path) {
    let dir = root.join("upgrade");
    let db_path = dir.join("control.db");
    seed_real_v1_database(&db_path);

    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("v1 自动迁移 v2 失败：{e}"));
    assert_eq!(
        store.readiness(),
        Ok(StoreReadiness {
            schema_version: CURRENT_CONTROL_SCHEMA_VERSION
        })
    );
    let ws = store
        .get_workspace("ws-v1")
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("迁移后原有 workspace 丢失"));
    assert_eq!(ws.canonical_path, "D:/legacy/ws1");
    let sess = store
        .get_session("s-v1")
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("迁移后原有 session 丢失"));
    assert_eq!(sess.native_session_id.as_deref(), Some("nat-v1"));
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    // 核对在线备份可独立只读打开且保留迁移前 v1 数据与结构。
    let backups = collect_backup_files(&dir.join("backups"));
    assert_eq!(backups.len(), 1, "v1->v2 迁移应生成 1 份在线备份");
    let ro_bak = Connection::open_with_flags(&backups[0], OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("备份库只读打开失败：{e}"));
    let bak_ver: u32 = ro_bak
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(bak_ver, 1);
    assert!(!table_exists(&ro_bak, "command_idempotency"));
    let bak_ws: i64 = ro_bak
        .query_row(
            "SELECT COUNT(*) FROM workspaces WHERE workspace_id = 'ws-v1';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(bak_ws, 1);
    drop(ro_bak);

    // 核对升级后主库表与索引结构。
    let ro_main = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("主库只读打开失败：{e}"));
    let main_ver: u32 = ro_main
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(main_ver, CURRENT_CONTROL_SCHEMA_VERSION);
    assert!(table_exists(&ro_main, "workspaces"));
    assert!(table_exists(&ro_main, "sessions"));
    assert!(table_exists(&ro_main, "command_idempotency"));
    assert!(table_exists(&ro_main, "approval_audit"));
    assert!(index_exists(
        &ro_main,
        "idx_command_idempotency_client_time"
    ));

    // CSTR-005 逐件核验 command_idempotency 复合主键 (client_id, request_id) 与索引列，
    // 以及 approval_audit (session_id, approval_id) 唯一索引结构。
    let mut pk_stmt = ro_main
        .prepare("PRAGMA table_info(command_idempotency);")
        .expect("prepare command_idempotency table_info");
    let pk_cols: Vec<(String, i64)> = pk_stmt
        .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(5)?)))
        .expect("query table_info")
        .map(|row| row.expect("table_info row"))
        .filter(|(_, pk)| *pk > 0)
        .collect();
    assert_eq!(
        pk_cols,
        vec![("client_id".to_owned(), 1), ("request_id".to_owned(), 2)],
        "command_idempotency 必须具备复合主键 (client_id, request_id)"
    );

    let mut idx_cols_stmt = ro_main
        .prepare("PRAGMA index_info(idx_command_idempotency_client_time);")
        .expect("prepare index_info");
    let idx_cols: Vec<String> = idx_cols_stmt
        .query_map([], |r| r.get::<_, String>(2))
        .expect("query index_info")
        .map(|row| row.expect("index_info row"))
        .collect();
    assert_eq!(
        idx_cols,
        vec!["client_id".to_owned(), "created_at_ms".to_owned()],
        "idx_command_idempotency_client_time 索引列必须为 (client_id, created_at_ms)"
    );

    let mut audit_idx_stmt = ro_main
        .prepare("PRAGMA index_list(approval_audit);")
        .expect("prepare approval_audit index_list");
    let unique_audit_indexes: Vec<String> = audit_idx_stmt
        .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))
        .expect("query approval_audit index_list")
        .map(|row| row.expect("index_list row"))
        .filter(|(_, is_unique)| *is_unique == 1)
        .map(|(name, _)| name)
        .collect();
    let mut found_session_approval_unique = false;
    for idx_name in unique_audit_indexes {
        let mut info = ro_main
            .prepare(&format!("PRAGMA index_info(\"{idx_name}\");"))
            .expect("prepare approval_audit index_info");
        let cols: Vec<String> = info
            .query_map([], |r| r.get::<_, String>(2))
            .expect("query approval_audit index_info")
            .map(|r| r.expect("col"))
            .collect();
        if cols == ["session_id", "approval_id"] {
            found_session_approval_unique = true;
            break;
        }
    }
    assert!(
        found_session_approval_unique,
        "approval_audit 必须具备 (session_id, approval_id) 唯一约束索引"
    );
}

fn verify_v1_to_v2_failure_rollback(root: &Path) {
    let dir = root.join("rollback");
    let db_path = dir.join("control.db");
    seed_real_v1_database(&db_path);

    let failing_v2 = [
        MigrationStep {
            target_version: 2,
            sql: "CREATE TABLE half_baked_v2(id INTEGER PRIMARY KEY);
                  INSERT INTO non_existent_fail_v2 VALUES (1);",
        },
        MigrationStep {
            target_version: 3,
            sql: "ALTER TABLE approval_audit ADD COLUMN subagent_session_id TEXT;",
        },
    ];
    let res = SqliteControlStore::open_with_migrations(
        &db_path,
        ControlStoreConfig::default(),
        CURRENT_CONTROL_SCHEMA_VERSION,
        &failing_v2,
    );
    assert!(matches!(
        res,
        Err(ControlStoreInitError::MigrationFailed {
            target_version: 2,
            ..
        })
    ));
    assert_eq!(collect_backup_files(&dir.join("backups")).len(), 1);

    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver: u32 = ro
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(ver, 1);
    assert!(!table_exists(&ro, "half_baked_v2"));
    assert!(!table_exists(&ro, "command_idempotency"));
    let kept: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE session_id = 's-v1';",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(kept, 1);
}

fn verify_empty_v2_init_without_backup(root: &Path) {
    let dir = root.join("empty");
    let db_path = dir.join("control.db");
    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("空库初始化 v2 失败：{e}"));
    assert_eq!(
        store.readiness(),
        Ok(StoreReadiness {
            schema_version: CURRENT_CONTROL_SCHEMA_VERSION
        })
    );
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    assert!(
        !dir.join("backups").exists(),
        "全新空库直接初始化至 v2 不得生成多余迁移前备份目录"
    );
    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver: u32 = ro
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(ver, CURRENT_CONTROL_SCHEMA_VERSION);
    assert!(table_exists(&ro, "workspaces"));
    assert!(table_exists(&ro, "sessions"));
    assert!(table_exists(&ro, "command_idempotency"));
    assert!(table_exists(&ro, "approval_audit"));
    assert!(index_exists(&ro, "idx_command_idempotency_client_time"));
}

fn verify_v2_newer_schema_zero_mutation(root: &Path) {
    let dir = root.join("newer");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let db_path = dir.join("control.db");
    {
        let c = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch("CREATE TABLE v99(id INTEGER); PRAGMA user_version = 99;")
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let hash_before = sha256_file(&db_path);
    let entries_before = list_dir_names(&dir);

    let res = SqliteControlStore::open(&db_path, ControlStoreConfig::default());
    assert!(matches!(
        res,
        Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: 99,
            supported: CURRENT_CONTROL_SCHEMA_VERSION,
        })
    ));
    assert_eq!(sha256_file(&db_path), hash_before);
    assert_eq!(list_dir_names(&dir), entries_before);
}

#[test]
fn cstr_006_persistent_idempotency_pruning_and_approval_audit_parity() {
    let root = unique_temp_dir("cstr006");
    let db_path = root.join("control.db");

    let mem = InMemoryControlStore::new();
    let sql = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));

    let mem_trace = exercise_m2_parity(&mem);
    let sql_trace = exercise_m2_parity(&sql);
    assert_eq!(
        mem_trace, sql_trace,
        "InMemoryControlStore 与 SqliteControlStore 的持久幂等与审批最小审计语义必须 100% 一致"
    );

    sql.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let reopened = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        reopened.list_approval_audits("sess-audit").unwrap(),
        mem_trace.approval_audit,
    );
    reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

#[derive(Debug, Eq, PartialEq)]
struct IdempotencyParityTrace {
    replay_in_window: Result<PersistentIdempotencyLookup, ControlStoreError>,
    conflict_in_window: Result<PersistentIdempotencyLookup, ControlStoreError>,
    record_conflict: Result<(), ControlStoreError>,
    expired_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
    pruned_old_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
    evicted_cap_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
    retained_boundary_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
    retained_latest_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
    other_client_isolated_lookup: Result<PersistentIdempotencyLookup, ControlStoreError>,
}

#[derive(Debug, Eq, PartialEq)]
struct M2ParityTrace {
    readiness: Result<StoreReadiness, auriga_protocol::ContractErrorCategory>,
    idempotency: IdempotencyParityTrace,
    approval_audit: Vec<ApprovalAuditRecord>,
}

fn exercise_m2_parity<S: ControlStore>(store: &S) -> M2ParityTrace {
    M2ParityTrace {
        readiness: store.readiness(),
        idempotency: exercise_idempotency_parity(store),
        approval_audit: exercise_approval_audit_parity(store),
    }
}

fn exercise_idempotency_parity<S: ControlStore>(store: &S) -> IdempotencyParityTrace {
    let window_ms: i64 = 86_400_000;
    let t0: i64 = 1_000_000_000;
    let outcome_a = auriga_node::test_support::control_port::Receipt::SessionCancel(
        auriga_protocol::EmptyCommandAck { accepted: true },
    );

    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0, window_ms),
        Ok(PersistentIdempotencyLookup::Fresh)
    );
    store
        .record_persistent_idempotency(
            PersistentIdempotencyEntry {
                client_id: "client-a".to_owned(),
                request_id: "req-1".to_owned(),
                fingerprint: "fp-a".to_owned(),
                receipt: outcome_a.clone(),
                created_at_ms: t0,
            },
            512,
            t0 - window_ms,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    let replay_in_window =
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0 + 1000, window_ms);
    let conflict_in_window =
        store.check_persistent_idempotency("client-a", "req-1", "fp-b", t0 + 1000, window_ms);
    let record_conflict = normalize_err(store.record_persistent_idempotency(
        PersistentIdempotencyEntry {
            client_id: "client-a".to_owned(),
            request_id: "req-1".to_owned(),
            fingerprint: "fp-b".to_owned(),
            receipt: outcome_a,
            created_at_ms: t0 + 500,
        },
        512,
        t0 - window_ms,
    ));

    // 时钟推进超过 24 小时窗口，旧记录被淘汰返回 Fresh。
    let expired_lookup =
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0 + window_ms, window_ms);

    // 验证窗口裁剪 + 单客户端 512 条上限裁剪 + 跨客户端隔离。
    let t_base: i64 = 2_000_000_000;
    seed_pruning_fixture(store, t_base, window_ms);

    let check_ts = t_base + 600;
    IdempotencyParityTrace {
        replay_in_window,
        conflict_in_window,
        record_conflict,
        expired_lookup,
        pruned_old_lookup: store
            .check_persistent_idempotency("client-a", "req-old", "fp-old", check_ts, window_ms),
        evicted_cap_lookup: store
            .check_persistent_idempotency("client-a", "req-007", "fp-007", check_ts, window_ms),
        retained_boundary_lookup: store
            .check_persistent_idempotency("client-a", "req-008", "fp-008", check_ts, window_ms),
        retained_latest_lookup: store
            .check_persistent_idempotency("client-a", "req-519", "fp-519", check_ts, window_ms),
        other_client_isolated_lookup: store
            .check_persistent_idempotency("client-b", "req-b1", "fp-b1", check_ts, window_ms),
    }
}

fn seed_pruning_fixture<S: ControlStore>(store: &S, t_base: i64, window_ms: i64) {
    store
        .record_persistent_idempotency(
            PersistentIdempotencyEntry {
                client_id: "client-b".to_owned(),
                request_id: "req-b1".to_owned(),
                fingerprint: "fp-b1".to_owned(),
                receipt: auriga_node::test_support::control_port::Receipt::SessionCancel(
                    auriga_protocol::EmptyCommandAck { accepted: true },
                ),
                created_at_ms: t_base + 1,
            },
            512,
            t_base - window_ms,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .record_persistent_idempotency(
            PersistentIdempotencyEntry {
                client_id: "client-a".to_owned(),
                request_id: "req-old".to_owned(),
                fingerprint: "fp-old".to_owned(),
                receipt: auriga_node::test_support::control_port::Receipt::SessionCancel(
                    auriga_protocol::EmptyCommandAck { accepted: true },
                ),
                created_at_ms: t_base - window_ms - 10,
            },
            512,
            0,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    for i in 0_i64..520_i64 {
        let ts = t_base + i;
        store
            .record_persistent_idempotency(
                PersistentIdempotencyEntry {
                    client_id: "client-a".to_owned(),
                    request_id: format!("req-{i:03}"),
                    fingerprint: format!("fp-{i:03}"),
                    receipt: auriga_node::test_support::control_port::Receipt::SessionCancel(
                        auriga_protocol::EmptyCommandAck { accepted: true },
                    ),
                    created_at_ms: ts,
                },
                512,
                t_base - window_ms,
            )
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

fn exercise_approval_audit_parity<S: ControlStore>(store: &S) -> Vec<ApprovalAuditRecord> {
    let audit_1 = ApprovalAuditRecord {
        session_id: "sess-audit".to_owned(),
        subagent_session_id: Some("sub-alpha".to_owned()),
        approval_id: "appr-1".to_owned(),
        decision: ApprovalAuditDecision::Selected,
        selected_option_id: Some("allow_once".to_owned()),
        source_channel: ApprovalSourceChannel::RemoteWss,
        source_actor: "device:dev-audit-1".to_owned(),
        decided_at_ms: 5000,
    };
    let audit_2 = ApprovalAuditRecord {
        session_id: "sess-audit".to_owned(),
        subagent_session_id: None,
        approval_id: "appr-2".to_owned(),
        decision: ApprovalAuditDecision::Cancelled,
        selected_option_id: None,
        source_channel: ApprovalSourceChannel::InProcess,
        source_actor: "local:owner".to_owned(),
        decided_at_ms: 6000,
    };

    let session_id = &audit_1.session_id;
    store.record_approval_audit(audit_1.clone()).unwrap();
    assert!(matches!(
        store.record_approval_audit(audit_1.clone()),
        Err(ControlStoreError::AlreadyExists(_))
    ));
    store.record_approval_audit(audit_2.clone()).unwrap();

    let prepared_selection = ApprovalAuditRecord {
        approval_id: "prepared-selection".to_owned(),
        decision: ApprovalAuditDecision::Prepared,
        decided_at_ms: 7000,
        ..audit_1.clone()
    };
    let prepared_uncommitted = ApprovalAuditRecord {
        approval_id: "prepared-uncommitted".to_owned(),
        decided_at_ms: 8000,
        ..prepared_selection.clone()
    };
    let prepared_cancellation = ApprovalAuditRecord {
        approval_id: "prepared-cancellation".to_owned(),
        decision: ApprovalAuditDecision::Prepared,
        decided_at_ms: 9000,
        ..audit_2.clone()
    };
    let interrupted = ApprovalAuditRecord {
        approval_id: "prepared-interrupted".to_owned(),
        decided_at_ms: 10000,
        ..prepared_selection.clone()
    };

    assert_invalid_prepared_audit(store, &prepared_selection);

    let mut expected = vec![audit_1.clone(), audit_2.clone()];
    for prepared in [
        &prepared_selection,
        &prepared_uncommitted,
        &prepared_cancellation,
        &interrupted,
    ] {
        store.record_approval_audit(prepared.clone()).unwrap();
        expected.push(prepared.clone());
    }
    assert_eq!(store.list_approval_audits(session_id).unwrap(), expected);
    assert!(matches!(
        store.record_approval_audit(prepared_selection.clone()),
        Err(ControlStoreError::AlreadyExists(_))
    ));

    store
        .finalize_approval_audit(session_id, &prepared_selection.approval_id, true)
        .unwrap();
    store
        .finalize_approval_audit(session_id, &prepared_uncommitted.approval_id, false)
        .unwrap();
    store
        .finalize_approval_audit(session_id, &prepared_cancellation.approval_id, true)
        .unwrap();
    assert!(matches!(
        store.record_approval_audit(prepared_selection.clone()),
        Err(ControlStoreError::AlreadyExists(_))
    ));
    for (final_record, committed) in [
        (&audit_1, false),
        (&audit_2, true),
        (&prepared_selection, false),
        (&prepared_uncommitted, true),
    ] {
        assert!(matches!(
            store.finalize_approval_audit(session_id, &final_record.approval_id, committed),
            Err(ControlStoreError::AlreadyExists(_))
        ));
    }

    expected[2].decision = ApprovalAuditDecision::Selected;
    expected[3].decision = ApprovalAuditDecision::Cancelled;
    expected[3].selected_option_id = None;
    expected[4].decision = ApprovalAuditDecision::Cancelled;
    let listed = store.list_approval_audits(session_id).unwrap();
    assert_eq!(listed, expected);
    listed
}

fn assert_invalid_prepared_audit(store: &impl ControlStore, prepared: &ApprovalAuditRecord) {
    for invalid in [
        ApprovalAuditRecord {
            session_id: " \t".to_owned(),
            ..prepared.clone()
        },
        ApprovalAuditRecord {
            approval_id: " \t".to_owned(),
            ..prepared.clone()
        },
        ApprovalAuditRecord {
            source_actor: " \t".to_owned(),
            ..prepared.clone()
        },
        ApprovalAuditRecord {
            selected_option_id: Some(" \t".to_owned()),
            ..prepared.clone()
        },
    ] {
        assert!(matches!(
            store.record_approval_audit(invalid),
            Err(ControlStoreError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        store.finalize_approval_audit(&prepared.session_id, &prepared.approval_id, true),
        Err(ControlStoreError::NotFound(_))
    ));
    for (session_id, approval_id) in [
        (" \t", prepared.approval_id.as_str()),
        (prepared.session_id.as_str(), " \t"),
    ] {
        assert!(matches!(
            store.finalize_approval_audit(session_id, approval_id, true),
            Err(ControlStoreError::InvalidInput(_))
        ));
    }
}

fn is_busy_or_locked(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(inner, _)
            if matches!(
                inner.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            )
    )
}

fn collect_backup_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.starts_with("control.db.bak."))
        })
        .collect();
    out.sort();
    out
}

fn list_dir_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_073_074_ephemeral_keys_do_not_wait_for_sqlite_writer() {
    use auriga_node::test_support::{TwoTierIdempotencyService, control_port::PairedDeviceWrite};
    use auriga_protocol::{
        CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory, SessionListParams,
        SessionListResult,
    };
    let dir = unique_temp_dir("key-index");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("control.db");
    let open = || Arc::new(SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap());
    let store = open();
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    seed_receipt_keys(&store, now);
    store.shutdown().unwrap();
    let store = open();
    let svc = TwoTierIdempotencyService::new(store.clone());
    let (start, blocked) = std::sync::mpsc::sync_channel(1);
    let (release, resume) = std::sync::mpsc::sync_channel(1);
    let writer = store.clone();
    let task = std::thread::spawn(move || {
        writer.approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "device".into(),
                role: "client".into(),
                public_key_b64: "pk".into(),
                push_target_id: None,
                updated_at_ms: now,
            },
            Box::new(move |n| {
                start.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(15)).unwrap();
                Ok(format!("signed-{n}"))
            }),
        )
    });
    blocked.recv_timeout(Duration::from_secs(5)).unwrap();
    let query = CommandPayload::SessionList(SessionListParams {
        include_archived: false,
    });
    let ok = CommandOutcome::Ok {
        response: CommandResponse::SessionList(SessionListResult { sessions: vec![] }),
    };
    let checked = tokio::time::timeout(Duration::from_secs(2), async {
        assert_eq!(
            svc.execute("owner", "a", &query, || async { ok.clone() })
                .await,
            ok
        );
        assert_eq!(
            svc.execute("owner", "a", &query, || async { panic!("duplicate") })
                .await,
            ok
        );
        assert!(matches!(
            svc.execute("owner", "b", &query, || async { panic!("conflict") })
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
    })
    .await;
    release.send(()).unwrap();
    task.join().unwrap().unwrap();
    checked.expect("ephemeral commands bypass writer queue");
    assert!(!store.has_persistent_key("owner", "a", now, 100).unwrap());
    assert!(store.has_persistent_key("owner", "c", now, 100).unwrap());
    store
        .rotate_node_identity_and_clear_paired_devices("rotated", "fingerprint", now)
        .unwrap();
    assert!(!store.has_persistent_key("owner", "c", now, 100).unwrap());
    store.shutdown().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn seed_receipt_keys(store: &SqliteControlStore, now: i64) {
    use auriga_node::test_support::control_port::Receipt;
    use auriga_protocol::SessionMutationAck;
    let row = |key: &str| PersistentIdempotencyEntry {
        client_id: "owner".into(),
        request_id: key.into(),
        created_at_ms: now,
        fingerprint: "fp".into(),
        receipt: Receipt::SessionRename(SessionMutationAck {
            session_id: "s".into(),
        }),
    };
    for key in ["b", "c", "a"] {
        store
            .record_persistent_idempotency(row(key), 2, now - 1)
            .unwrap();
    }
    assert!(!store.has_persistent_key("owner", "a", now, 100).unwrap());
    assert!(store.has_persistent_key("owner", "b", now, 100).unwrap());
    assert!(
        !store
            .has_persistent_key("owner", "b", now + 100, 100)
            .unwrap()
    );
}

fn assert_unconfirmed_first_delta(store: &TranscriptStore) {
    assert!(matches!(
        store.shutdown(),
        Err(auriga_transcript_store::TranscriptError::DrainIncomplete {
            first_seq: 1,
            last_seq: 1
        })
    ));
}
