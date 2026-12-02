//! `auriga-host` 控制面与展示快照存储集成验收测试（覆盖 `CSTR-001`~`CSTR-004`）。

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{
    DeltaMergeMode, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_control_plane::ports::control_store::{
    ControlStore, ControlStoreError, InMemoryControlStore, SessionRecord, StoreReadiness,
    WorkspaceRecord,
};
use auriga_control_plane::ports::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState,
};
use auriga_host::control_store::{
    CURRENT_CONTROL_SCHEMA_VERSION, ControlStoreConfig, ControlStoreInitError, MigrationStep,
    SqliteControlStore,
};
use auriga_host::snapshot_adapter::HostSnapshotRecoveryAdapter;
use auriga_transcript::{TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

const CONCURRENT_WRITE_CHILD_ENV: &str = "AURIGA_CSTR001_CONCURRENT_DB";

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    std::env::temp_dir().join(format!("auriga-cstr-{label}-{}-{id:x}", std::process::id()))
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

    // 1. 同进程独立连接并发写入必须被 EXCLUSIVE 锁立即拒绝。
    let ext_conn = Connection::open(&db_path);
    if let Ok(ext) = ext_conn {
        let _ = ext.busy_timeout(Duration::ZERO);
        let lock_mode: String = ext
            .query_row("PRAGMA locking_mode;", [], |r| r.get(0))
            .unwrap_or_default();
        assert!(!lock_mode.is_empty());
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
fn cstr_002_online_backup_forward_migration_rotation_and_atomic_rollback() {
    let root = unique_temp_dir("cstr002");
    let db_ok = root.join("ok").join("control.db");
    let backups_ok = root.join("ok").join("backups");

    // 1. 准备 v1 库与业务数据。
    {
        let s = SqliteControlStore::open(&db_ok, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = s
            .register_workspace(sample_workspace("ws-keep", "D:/keep", "Keep", 42))
            .unwrap_or_else(|e| panic!("{e}"));
        s.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    // 2. 连续多轮升级验证在线备份、只读打开验真与最多保留 max_backups=5 份轮转。
    let mut applied_steps = Vec::new();
    let cfg = ControlStoreConfig {
        queue_capacity: 64,
        max_backups: 5,
    };
    let migration_sqls = [
        (2_u32, "CREATE TABLE mig_v2 (id INTEGER PRIMARY KEY);"),
        (3_u32, "CREATE TABLE mig_v3 (id INTEGER PRIMARY KEY);"),
        (4_u32, "CREATE TABLE mig_v4 (id INTEGER PRIMARY KEY);"),
        (5_u32, "CREATE TABLE mig_v5 (id INTEGER PRIMARY KEY);"),
        (6_u32, "CREATE TABLE mig_v6 (id INTEGER PRIMARY KEY);"),
        (7_u32, "CREATE TABLE mig_v7 (id INTEGER PRIMARY KEY);"),
    ];
    for &(ver, sql) in &migration_sqls {
        applied_steps.push(MigrationStep {
            target_version: ver,
            sql,
        });
        let upgraded = SqliteControlStore::open_with_migrations(&db_ok, cfg, ver, &applied_steps)
            .unwrap_or_else(|e| panic!("升级至 v{ver} 失败：{e}"));
        assert_eq!(
            upgraded.readiness(),
            Ok(StoreReadiness {
                schema_version: ver
            })
        );
        assert!(upgraded.get_workspace("ws-keep").is_ok_and(|w| w.is_some()));
        upgraded.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    let backup_files = collect_backup_files(&backups_ok);
    assert_eq!(
        backup_files.len(),
        5,
        "轮转后在线备份必须有界保留最近 5 份，实际：{}",
        backup_files.len()
    );
    // 验证最新在线备份可被独立只读连接打开并包含迁移前业务数据。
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

    let failing_steps = [MigrationStep {
        target_version: 2,
        sql: "CREATE TABLE test_v2_partial(id INTEGER);
              INSERT INTO nonexistent_table_trigger_fail VALUES (1);",
    }];
    let fail_res = SqliteControlStore::open_with_migrations(&db_fail, cfg, 2, &failing_steps);
    assert!(matches!(
        fail_res,
        Err(ControlStoreInitError::MigrationFailed {
            target_version: 2,
            ..
        })
    ));

    // 备份必须保留，主库版本号必须回滚为 1 且 test_v2_partial 不存在。
    assert_eq!(collect_backup_files(&backups_fail).len(), 1);
    let verify = Connection::open_with_flags(&db_fail, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let ver_after: u32 = verify
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap_or(0);
    let partial_exists: i64 = verify
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'test_v2_partial';",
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
    assert_eq!(ver_after, 1, "失败迁移必须完整回滚版本号至 1");
    assert_eq!(partial_exists, 0, "失败迁移的部分建表副作用必须回滚清除");
    assert_eq!(safe_ws_count, 1);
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

    verify_snapshot_recovery_adapter(&root);
    let _ = fs::remove_dir_all(&root);
}

#[derive(Debug, Eq, PartialEq)]
struct StoreTrace {
    readiness: Result<StoreReadiness, auriga_contract::ContractErrorCategory>,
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
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "sess-clean".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(gen1, seq1).unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            item_key: "k1".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("ok".to_owned()),
        },
    });
    store
        .flush_session_clean("sess-clean")
        .unwrap_or_else(|e| panic!("{e}"));

    let clean_state = adapter.recovery_state("sess-clean");
    assert_eq!(clean_state.dirty, SessionDirtyState::Clean);
    let wm_clean = clean_state
        .watermark
        .unwrap_or_else(|| panic!("应存在健康水位"));
    assert_eq!(wm_clean.generation(), gen1);
    assert_eq!(wm_clean.last_event_seq(), 1);
    assert!(!wm_clean.has_write_gap());

    // 活跃未排空 + 写失败缺口应精确映射。
    store
        .mark_session_active("sess-dirty-gap")
        .unwrap_or_else(|e| panic!("{e}"));
    store.inject_fail_next_write_for_test();
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: "sess-dirty-gap".to_owned(),
        stamp: TimelineEventStamp::try_new_anchor(gen1, seq1).unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            item_key: "k2".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("gap".to_owned()),
        },
    });
    std::thread::sleep(Duration::from_millis(80));
    let dirty_state = adapter.recovery_state("sess-dirty-gap");
    assert_eq!(dirty_state.dirty, SessionDirtyState::DirtyUnclosed);
    assert!(dirty_state.watermark.is_some_and(|w| w.has_write_gap()));

    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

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
