use super::*;
use crate::{
    domain::EntityId,
    error::StorageError,
    storage::{NodeMeta, SCHEMA_VERSION},
};
use sqlx::{Connection, Row, SqliteConnection, sqlite::SqlitePoolOptions};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct AreaRoots {
    directory: PathBuf,
}

struct Area {
    roots: std::sync::Arc<AreaRoots>,
    scopes: std::sync::Mutex<Vec<std::sync::Arc<crate::sqlite_fixture_scope::SqliteFixtureScope>>>,
}

impl std::ops::Deref for Area {
    type Target = AreaRoots;
    fn deref(&self) -> &AreaRoots {
        &self.roots
    }
}

impl Area {
    async fn open(
        &self,
    ) -> Result<
        crate::sqlite_fixture_scope::FixtureStorage,
        std::sync::Arc<crate::error::StorageError>,
    > {
        let scope = std::sync::Arc::new(crate::sqlite_fixture_scope::SqliteFixtureScope::prepare(
            &self.database(),
            self.roots.clone(),
        ));
        self.scopes
            .lock()
            .expect("fixture scopes")
            .push(scope.clone());
        scope.open().await
    }

    async fn raw_scope(&self) -> std::sync::Arc<crate::sqlite_fixture_scope::SqliteFixtureScope> {
        let scope = std::sync::Arc::new(crate::sqlite_fixture_scope::SqliteFixtureScope::prepare(
            &self.database(),
            self.roots.clone(),
        ));
        self.scopes
            .lock()
            .expect("fixture scopes")
            .push(scope.clone());
        scope.start_raw().await;
        scope
    }

    async fn observe(&self) {
        let scopes = std::mem::take(&mut *self.scopes.lock().expect("fixture scopes"));
        for scope in scopes {
            scope.stop_and_observe().await;
        }
    }

    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "acp-fbl-v15-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("fixture clock")
                .as_nanos()
        ));
        std::fs::create_dir(&directory).expect("owned fixture directory");
        Self {
            roots: std::sync::Arc::new(AreaRoots { directory }),
            scopes: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn database(&self) -> PathBuf {
        self.directory.join("node.sqlite3")
    }
}

impl Drop for AreaRoots {
    fn drop(&mut self) {
        assert_eq!(
            self.directory.parent(),
            Some(std::env::temp_dir().as_path())
        );
        assert!(
            self.directory
                .file_name()
                .expect("owned directory")
                .to_string_lossy()
                .starts_with("acp-fbl-v15-")
        );
        if self.directory.exists() {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
}

fn id(value: u8) -> String {
    EntityId::from_bytes([value; 16]).encode()
}

async fn count_legacy_objects(pool: &sqlx::SqlitePool) -> i64 {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM main.sqlite_schema
         UNION ALL
         SELECT tbl_name FROM main.sqlite_schema",
    )
    .fetch_all(pool)
    .await
    .expect("sqlite_schema names");
    i64::try_from(
        names
            .into_iter()
            .filter(|name| schema::is_retired_legacy_object(name))
            .count(),
    )
    .expect("legacy count")
}

async fn schema_one(area: &Area) -> SqliteConnection {
    let raw_scope = area.raw_scope().await;
    let options = raw_scope
        .options()
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .foreign_keys(true);
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .expect("schema1 fixture");
    for statement in schema::CORE {
        sqlx::query(statement)
            .execute(&mut connection)
            .await
            .expect("core schema");
    }
    sqlx::query("PRAGMA user_version=1")
        .execute(&mut connection)
        .await
        .expect("version1");
    sqlx::query("INSERT INTO node_meta VALUES(1,1,'original-node',X'04010203','identity.key')")
        .execute(&mut connection)
        .await
        .expect("identity");
    sqlx::query("INSERT INTO node_state VALUES(1,42)")
        .execute(&mut connection)
        .await
        .expect("revision");
    sqlx::query("INSERT INTO clients VALUES('trusted',X'01','web','trusted',7,10,NULL),('revoked',X'02','old','revoked',11,20,30)")
        .execute(&mut connection)
        .await
        .expect("clients");
    sqlx::query("INSERT INTO management_commands VALUES('trusted','prior-request','device.revoke','prior-digest','prior-result',9999999999)")
        .execute(&mut connection)
        .await
        .expect("commands");
    sqlx::query(
        "INSERT INTO security_audit VALUES(8,'trusted','device.revoke','revoked','revoked',30)",
    )
    .execute(&mut connection)
    .await
    .expect("audit");
    std::fs::write(
        area.directory.join("identity.key"),
        b"opaque protected identity fixture; never decrypt or replace",
    )
    .expect("key sentinel");
    connection
}

async fn schema_fourteen_with_cyclic_legacy_rows(area: &Area) {
    let storage = area.open().await.expect("bootstrap current layout");
    storage
        .write_node_meta(&NodeMeta {
            schema_version: SCHEMA_VERSION,
            node_id: "v14-node".into(),
            public_key: vec![4, 1, 2, 3],
            key_file_ref: "identity.key".into(),
        })
        .await
        .expect("node_meta");
    let pool = storage.pool_for_test();
    for definition in schema::LEGACY_SESSION_DEFINITIONS {
        sqlx::query(definition)
            .execute(pool)
            .await
            .expect("legacy ddl");
    }
    sqlx::query("INSERT INTO clients VALUES(?,X'01','trusted','trusted',7,10,NULL)")
        .bind(id(1))
        .execute(pool)
        .await
        .expect("client");
    sqlx::query("INSERT INTO harnesses VALUES('h-active','active-harness','codex','[]',NULL)")
        .execute(pool)
        .await
        .expect("harness");
    sqlx::query("INSERT INTO workspaces VALUES('w-active','D:/synthetic/workspace')")
        .execute(pool)
        .await
        .expect("workspace");
    sqlx::query("INSERT INTO product_sources VALUES(?,'active-source')")
        .bind(id(2))
        .execute(pool)
        .await
        .expect("source");
    sqlx::query("INSERT INTO product_targets VALUES(?,?,'native-target',NULL)")
        .bind(id(3))
        .bind(id(2))
        .execute(pool)
        .await
        .expect("target");
    sqlx::query("INSERT INTO security_audit VALUES(99,?,'session.legacy','target','accepted',50)")
        .bind(id(1))
        .execute(pool)
        .await
        .expect("audit");
    sqlx::query(
        "INSERT INTO sessions VALUES('legacy-s','h-active','w-active','released',NULL,NULL,NULL)",
    )
    .execute(pool)
    .await
    .expect("session");
    sqlx::query(
        "INSERT INTO content_objects VALUES('legacy-c','legacy-s',?,7,'input',X'616263',?,3)",
    )
    .bind(id(1))
    .bind("a".repeat(64))
    .execute(pool)
    .await
    .expect("content");
    sqlx::query("INSERT INTO session_commands VALUES('legacy-cmd',?,'req-1','session.input','digest','legacy-s','completed')")
        .bind(id(1))
        .execute(pool)
        .await
        .expect("command");
    sqlx::query("INSERT INTO turns VALUES('legacy-turn','legacy-s','legacy-cmd',0)")
        .execute(pool)
        .await
        .expect("turn");
    sqlx::query(
        "INSERT INTO runs VALUES('legacy-run','legacy-s','legacy-cmd','legacy-turn','completed')",
    )
    .execute(pool)
    .await
    .expect("run");
    sqlx::query("INSERT INTO conversation_items(item_id,session_id,turn_id,source_id,first_position,kind,content_ref,content_version,committed_version) VALUES('legacy-item','legacy-s','legacy-turn','src-1',0,'user','legacy-c',1,1)")
        .execute(pool)
        .await
        .expect("item");
    seed_legacy_approval_and_history_rows(pool).await;
    native_import_schema::remove_owned_fixture_for_test(pool).await;
    sqlx::query("UPDATE main.node_meta SET schema_version=14")
        .execute(pool)
        .await
        .expect("meta 14");
    sqlx::query("PRAGMA main.user_version=14")
        .execute(pool)
        .await
        .expect("pragma 14");
    std::fs::write(
        area.directory.join("identity.key"),
        b"opaque protected identity fixture; never decrypt or replace",
    )
    .expect("key sentinel");
    storage.close().await;
    area.observe().await;
}

async fn seed_legacy_approval_and_history_rows(pool: &sqlx::SqlitePool) {
    sqlx::query("INSERT INTO approval_connections VALUES('legacy-inst',1,'closed')")
        .execute(pool)
        .await
        .expect("conn");
    sqlx::query("INSERT INTO approval_run_sources VALUES('legacy-run','legacy-s','legacy-turn','legacy-inst',1,'native-1','invalid','closed')")
        .execute(pool)
        .await
        .expect("run source");
    sqlx::query("INSERT INTO approvals(approval_id,session_id,run_id,turn_id,instance_id,connection_generation,native_session_id,native_request_id,source_digest,request_kind,protocol,protocol_version,raw_request,scope_raw,status,selected_choice_id) VALUES('legacy-appr','legacy-s','legacy-run','legacy-turn','legacy-inst',1,'native-1','req-1','digest','tool_permission','acp','1',X'7b7d',X'7b7d','decided',NULL)")
        .execute(pool)
        .await
        .expect("approval");
    sqlx::query("INSERT INTO approval_options VALUES('legacy-choice','legacy-appr',0,'allow','Allow','allow_once')")
        .execute(pool)
        .await
        .expect("option");
    sqlx::query(
        "UPDATE approvals SET selected_choice_id='legacy-choice' WHERE approval_id='legacy-appr'",
    )
    .execute(pool)
    .await
    .expect("bidirectional fk cycle");
    sqlx::query("INSERT INTO approval_deliveries VALUES('legacy-appr','transport_written','claim-1','write_completed',1)")
        .execute(pool)
        .await
        .expect("delivery");
    sqlx::query("INSERT INTO approval_audit_links VALUES(99,'legacy-appr','legacy-cmd','basis',7,'legacy-inst',1)")
        .execute(pool)
        .await
        .expect("audit link");
    sqlx::query("INSERT INTO session_state VALUES('legacy-s',1,1,1)")
        .execute(pool)
        .await
        .expect("session state");
    sqlx::query("INSERT INTO history_integrity VALUES('legacy-s','legacy-run','ok',0,0,0)")
        .execute(pool)
        .await
        .expect("history integrity");
    sqlx::query("INSERT INTO history_content_pins VALUES('legacy-pin','legacy-c')")
        .execute(pool)
        .await
        .expect("pin");
}

#[tokio::test]
async fn fresh_v0_to_v15_creates_catalog_tables_without_legacy_tables_or_indexes() {
    assert_eq!(SCHEMA_VERSION, 17);
    let area = Area::new();
    let storage = area.open().await.expect("fresh v17");
    storage
        .write_node_meta(&NodeMeta {
            schema_version: SCHEMA_VERSION,
            node_id: "fresh-node".into(),
            public_key: vec![4; 65],
            key_file_ref: "identity.key".into(),
        })
        .await
        .expect("write meta");
    let pool = storage.pool_for_test();
    let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
        .fetch_one(pool)
        .await
        .expect("pragma");
    assert_eq!(pragma, SCHEMA_VERSION);
    let catalog_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.sqlite_schema WHERE type='table' AND name IN ('harnesses','workspaces')",
    )
    .fetch_one(pool)
    .await
    .expect("catalog count");
    assert_eq!(catalog_count, 2);
    assert_eq!(count_legacy_objects(pool).await, 0);
    assert!(
        sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(pool)
            .await
            .expect("fk check")
            .is_empty()
    );
    storage.close().await;
    area.observe().await;
    let reopened = area.open().await.expect("reopen current");
    assert_eq!(
        reopened
            .load_node_meta()
            .await
            .expect("load")
            .expect("meta")
            .schema_version,
        SCHEMA_VERSION
    );
    reopened.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v14_with_bidirectional_fk_cycle_upgrades_to_v15_and_cleans_all_legacy_objects() {
    let area = Area::new();
    schema_fourteen_with_cyclic_legacy_rows(&area).await;
    let storage = area.open().await.expect("v14 -> current migration");
    let pool = storage.pool_for_test();
    let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
        .fetch_one(pool)
        .await
        .expect("pragma");
    let meta_ver: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
        .fetch_one(pool)
        .await
        .expect("meta");
    assert_eq!((pragma, meta_ver), (SCHEMA_VERSION, SCHEMA_VERSION));
    assert_eq!(count_legacy_objects(pool).await, 0);
    let harness_name: String =
        sqlx::query_scalar("SELECT name FROM main.harnesses WHERE harness_id='h-active'")
            .fetch_one(pool)
            .await
            .expect("harness preserved");
    assert_eq!(harness_name, "active-harness");
    let workspace_path: String = sqlx::query_scalar(
        "SELECT canonical_path FROM main.workspaces WHERE workspace_id='w-active'",
    )
    .fetch_one(pool)
    .await
    .expect("workspace preserved");
    assert_eq!(workspace_path, "D:/synthetic/workspace");
    let target_native: String =
        sqlx::query_scalar("SELECT native_id FROM main.product_targets WHERE target_id=?")
            .bind(id(3))
            .fetch_one(pool)
            .await
            .expect("product target preserved");
    assert_eq!(target_native, "native-target");
    assert!(
        sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(pool)
            .await
            .expect("fk check")
            .is_empty()
    );
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v14_to_v15_fault_injection_rolls_back_atomically_and_recovers_on_retry() {
    for fault in [
        schema::MigrationFault::LegacyCleanupDdl,
        schema::MigrationFault::LegacyCleanupMetadata,
        schema::MigrationFault::LegacyCleanupPragma,
        schema::MigrationFault::Validation,
        schema::MigrationFault::Commit,
        schema::MigrationFault::DeferredCommit,
    ] {
        let area = Area::new();
        schema_fourteen_with_cyclic_legacy_rows(&area).await;
        let raw_scope = area.raw_scope().await;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(raw_scope.options().foreign_keys(true))
            .await
            .expect("pool");
        assert!(schema::initialize_for_test(&pool, fault).await.is_err());
        let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
            .fetch_one(&pool)
            .await
            .expect("pragma");
        let meta: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
            .fetch_one(&pool)
            .await
            .expect("meta");
        assert_eq!((pragma, meta), (14, 14), "{fault:?}");
        let choice: Option<String> = sqlx::query_scalar(
            "SELECT selected_choice_id FROM main.approvals WHERE approval_id='legacy-appr'",
        )
        .fetch_one(&pool)
        .await
        .expect("cyclic fk preserved on rollback");
        assert_eq!(choice.as_deref(), Some("legacy-choice"), "{fault:?}");
        pool.close().await;
        area.observe().await;
        let upgraded = area.open().await.expect("retry succeeds");
        assert_eq!(count_legacy_objects(upgraded.pool_for_test()).await, 0);
        upgraded.close().await;
        area.observe().await;
    }
}

#[tokio::test]
async fn schema_one_upgrade_retains_identity_trust_revocation_audit_and_revision() {
    let area = Area::new();
    schema_one(&area).await.close().await.expect("close");
    area.observe().await;
    let key = std::fs::read(area.directory.join("identity.key")).expect("key");
    let storage = area.open().await.expect("upgrade");
    assert_eq!(
        storage.load_node_meta().await.expect("meta"),
        Some(NodeMeta {
            schema_version: SCHEMA_VERSION,
            node_id: "original-node".into(),
            public_key: vec![4, 1, 2, 3],
            key_file_ref: "identity.key".into()
        })
    );
    assert_eq!(storage.list_revision().await.expect("revision"), 42);
    let rows = sqlx::query(
        "SELECT client_id,public_key,status,auth_generation,created_at,revoked_at FROM clients ORDER BY client_id",
    )
    .fetch_all(storage.pool_for_test())
    .await
    .expect("clients");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get::<String, _>("status"), "revoked");
    assert_eq!(rows[0].get::<i64, _>("auth_generation"), 11);
    assert_eq!(rows[0].get::<Vec<u8>, _>("public_key"), vec![2]);
    assert_eq!(rows[0].get::<i64, _>("revoked_at"), 30);
    assert_eq!(rows[1].get::<i64, _>("auth_generation"), 7);
    let result: String = sqlx::query_scalar("SELECT result_json FROM management_commands")
        .fetch_one(storage.pool_for_test())
        .await
        .expect("old command");
    assert_eq!(result, "prior-result");
    let audit: i64 = sqlx::query_scalar("SELECT audit_id FROM security_audit")
        .fetch_one(storage.pool_for_test())
        .await
        .expect("old audit");
    assert_eq!(audit, 8);
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(storage.pool_for_test())
        .await
        .expect("version");
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(count_legacy_objects(storage.pool_for_test()).await, 0);
    assert_eq!(
        std::fs::read(area.directory.join("identity.key")).expect("preserved key"),
        key
    );
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn migration_ddl_version_update_and_real_commit_faults_leave_complete_schema_one() {
    for fault in ["ddl", "version", "commit"] {
        let area = Area::new();
        let mut connection = schema_one(&area).await;
        match fault {
            "ddl" => {
                sqlx::query("CREATE TABLE harnesses(collision TEXT)")
                    .execute(&mut connection)
                    .await
                    .expect("DDL collision");
            }
            "version" => {
                sqlx::query("CREATE TRIGGER migration_fault BEFORE UPDATE ON node_meta BEGIN SELECT RAISE(ABORT,'fixture'); END")
                    .execute(&mut connection)
                    .await
                    .expect("version trigger");
            }
            _ => {
                sqlx::query("CREATE TABLE migration_guard(value TEXT REFERENCES clients(client_id) DEFERRABLE INITIALLY DEFERRED)")
                    .execute(&mut connection)
                    .await
                    .expect("guard");
                sqlx::query("CREATE TRIGGER migration_fault AFTER UPDATE ON node_meta BEGIN INSERT INTO migration_guard VALUES('absent'); END")
                    .execute(&mut connection)
                    .await
                    .expect("commit fault");
            }
        }
        connection.close().await.expect("close fixture");
        area.observe().await;
        assert!(area.open().await.is_err(), "{fault}");
        let mut connection =
            SqliteConnection::connect_with(&area.raw_scope().await.options().foreign_keys(true))
                .await
                .expect("inspect");
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut connection)
            .await
            .expect("version");
        let meta: i64 = sqlx::query_scalar("SELECT schema_version FROM node_meta")
            .fetch_one(&mut connection)
            .await
            .expect("meta");
        assert_eq!((version, meta), (1, 1), "{fault}");
        let added: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('workspaces','product_control','node_request_registrations')",
        )
        .fetch_one(&mut connection)
        .await
        .expect("added structures");
        assert_eq!(added, 0, "all DDL rolled back: {fault}");
        let clients: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clients")
            .fetch_one(&mut connection)
            .await
            .expect("preserved clients");
        assert_eq!(clients, 2);
        connection.close().await.expect("close inspect");
        area.observe().await;
    }
}

#[tokio::test]
async fn unknown_inconsistent_and_v15_tampered_or_legacy_residual_schemas_are_rejected_read_only() {
    for fault in [
        "unknown_18",
        "unknown_77",
        "versions",
        "missing",
        "constraints",
        "legacy_table_sessions",
        "legacy_table_approvals",
        "legacy_index_tool_reference_key",
        "legacy_view_sessions",
        "harnesses_trigger",
        "missing_workspaces",
    ] {
        let area = Area::new();
        let storage = area.open().await.expect("v15");
        storage
            .write_node_meta(&NodeMeta {
                schema_version: SCHEMA_VERSION,
                node_id: "v15-node".into(),
                public_key: vec![4, 1, 2, 3],
                key_file_ref: "identity.key".into(),
            })
            .await
            .expect("meta");
        storage.close().await;
        area.observe().await;

        let mut connection =
            SqliteConnection::connect_with(&area.raw_scope().await.options().foreign_keys(false))
                .await
                .expect("tamper connection");
        sqlx::query(
            "CREATE TABLE sentinel(value TEXT); INSERT INTO sentinel VALUES('preserve-me');",
        )
        .execute(&mut connection)
        .await
        .expect("sentinel");
        apply_v15_tamper(&mut connection, fault).await;
        sqlx::query("PRAGMA journal_mode=DELETE")
            .execute(&mut connection)
            .await
            .expect("checkpoint");
        connection.close().await.expect("close");
        area.observe().await;

        let before = std::fs::read(area.database()).expect("before");
        let error = area.open().await.err().expect("must reject");
        match fault {
            "unknown_18" => assert!(matches!(error.as_ref(), StorageError::UnknownSchema(18))),
            "unknown_77" => assert!(matches!(error.as_ref(), StorageError::UnknownSchema(77))),
            _ => assert!(
                matches!(error.as_ref(), StorageError::UnrecognizedSchema),
                "{fault}: {error:?}"
            ),
        }
        assert_eq!(
            std::fs::read(area.database()).expect("after"),
            before,
            "no rewrite {fault}"
        );
    }

    let area = Area::new();
    let storage = area.open().await.expect("v15 temp shadow test");
    let pool = storage.pool_for_test();
    let mut conn = pool.acquire().await.expect("conn");
    sqlx::query("CREATE TEMP TABLE sessions(stale TEXT)")
        .execute(&mut *conn)
        .await
        .expect("temp sessions");
    assert!(matches!(
        schema::validate(&mut conn, SCHEMA_VERSION).await,
        Err(StorageError::UnrecognizedSchema)
    ));
    sqlx::query("DROP TABLE temp.sessions")
        .execute(&mut *conn)
        .await
        .expect("drop temp sessions");
    sqlx::query("CREATE TEMP VIEW tool_reference_key AS SELECT 1 AS stale")
        .execute(&mut *conn)
        .await
        .expect("temp view");
    assert!(matches!(
        schema::validate(&mut conn, SCHEMA_VERSION).await,
        Err(StorageError::UnrecognizedSchema)
    ));
    drop(conn);
    storage.close().await;
    area.observe().await;
}

async fn apply_v15_tamper(connection: &mut sqlx::SqliteConnection, fault: &str) {
    let sql = match fault {
        "unknown_18" => "PRAGMA user_version=18",
        "unknown_77" => "PRAGMA user_version=77",
        "versions" => "UPDATE node_meta SET schema_version=14",
        "missing" => "DROP TABLE management_commands",
        "constraints" => "ALTER TABLE clients ADD COLUMN unexpected TEXT",
        "legacy_table_sessions" => "CREATE TABLE sessions(stale TEXT)",
        "legacy_table_approvals" => "CREATE TABLE approvals(stale TEXT)",
        "legacy_index_tool_reference_key" => {
            "CREATE INDEX tool_reference_key ON node_meta(node_id)"
        }
        "legacy_view_sessions" => "CREATE VIEW sessions AS SELECT 1 AS stale",
        "harnesses_trigger" => {
            "CREATE TRIGGER h_trig AFTER INSERT ON harnesses BEGIN SELECT 1; END"
        }
        _ => "DROP TABLE workspaces",
    };
    sqlx::query(sql)
        .execute(connection)
        .await
        .expect("apply tamper fault");
}

async fn seed_v15_baseline_rows(area: &Area) {
    let storage = area.open().await.expect("open baseline");
    storage
        .write_node_meta(&NodeMeta {
            schema_version: SCHEMA_VERSION,
            node_id: "v15-node".into(),
            public_key: vec![5; 65],
            key_file_ref: "identity.key".into(),
        })
        .await
        .expect("node meta");
    let pool = storage.pool_for_test();
    sqlx::query("INSERT INTO main.clients VALUES(?,X'01','trusted','trusted',7,10,NULL)")
        .bind(id(9))
        .execute(pool)
        .await
        .expect("client");
    sqlx::query("INSERT INTO main.harnesses VALUES('h-15','active-harness','codex','[]',NULL)")
        .execute(pool)
        .await
        .expect("harness");
    sqlx::query("INSERT INTO main.workspaces VALUES('w-15','D:/v15/workspace')")
        .execute(pool)
        .await
        .expect("workspace");
    sqlx::query("INSERT INTO main.product_sources VALUES(?,'src-15')")
        .bind(id(10))
        .execute(pool)
        .await
        .expect("source");
    sqlx::query("INSERT INTO main.product_targets VALUES(?,?,'nat-15','w-15')")
        .bind(id(12))
        .bind(id(10))
        .execute(pool)
        .await
        .expect("target");
    native_import_schema::remove_owned_fixture_for_test(pool).await;
    sqlx::query("UPDATE main.node_meta SET schema_version=15")
        .execute(pool)
        .await
        .expect("meta 15");
    sqlx::query("PRAGMA main.user_version=15")
        .execute(pool)
        .await
        .expect("pragma 15");
    std::fs::write(
        area.directory.join("identity.key"),
        b"opaque protected identity fixture; never decrypt or replace",
    )
    .expect("key sentinel");
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v15_to_v16_additive_migration_preserves_existing_records_and_adds_imported_roots() {
    let area = Area::new();
    seed_v15_baseline_rows(&area).await;
    let storage = area.open().await.expect("v15 -> v16 migration");
    let pool = storage.pool_for_test();
    let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
        .fetch_one(pool)
        .await
        .expect("pragma");
    let meta_ver: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
        .fetch_one(pool)
        .await
        .expect("meta");
    assert_eq!((pragma, meta_ver), (SCHEMA_VERSION, SCHEMA_VERSION));
    let preserved_native: String =
        sqlx::query_scalar("SELECT native_id FROM main.product_targets WHERE target_id=?")
            .bind(id(12))
            .fetch_one(pool)
            .await
            .expect("existing target preserved");
    assert_eq!(preserved_native, "nat-15");
    let imported_table_strict: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.pragma_table_list WHERE schema='main' AND name='node_imported_native_roots' AND strict=1",
    )
    .fetch_one(pool)
    .await
    .expect("strict table");
    assert_eq!(imported_table_strict, 1);
    assert!(
        sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(pool)
            .await
            .expect("fk check")
            .is_empty()
    );
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v15_to_v16_fault_injection_rolls_back_atomically_and_recovers_on_retry() {
    for fault in [
        schema::MigrationFault::ImportedRootsDdl,
        schema::MigrationFault::ImportedRootsMetadata,
        schema::MigrationFault::ImportedRootsPragma,
        schema::MigrationFault::Validation,
        schema::MigrationFault::Commit,
        schema::MigrationFault::DeferredCommit,
    ] {
        let area = Area::new();
        seed_v15_baseline_rows(&area).await;
        let raw_scope = area.raw_scope().await;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(raw_scope.options().foreign_keys(true))
            .await
            .expect("pool");
        assert!(schema::initialize_for_test(&pool, fault).await.is_err());
        let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
            .fetch_one(&pool)
            .await
            .expect("pragma");
        let meta: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
            .fetch_one(&pool)
            .await
            .expect("meta");
        assert_eq!((pragma, meta), (15, 15), "{fault:?}");
        let leftover: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name='node_imported_native_roots')",
        )
        .fetch_one(&pool)
        .await
        .expect("no partial table");
        assert_eq!(leftover, 0, "{fault:?}");
        let preserved: String =
            sqlx::query_scalar("SELECT native_id FROM main.product_targets WHERE target_id=?")
                .bind(id(12))
                .fetch_one(&pool)
                .await
                .expect("existing target preserved on rollback");
        assert_eq!(preserved, "nat-15");
        pool.close().await;
        area.observe().await;

        let recovered = area
            .open()
            .await
            .expect("recover v15 -> current after fault");
        assert_eq!(
            recovered
                .load_node_meta()
                .await
                .expect("meta")
                .expect("row")
                .schema_version,
            SCHEMA_VERSION
        );
        recovered.close().await;
        area.observe().await;
    }
}

async fn seed_v16_baseline_rows(area: &Area) {
    seed_v15_baseline_rows(area).await;
    let storage = area.open().await.expect("open at current");
    let pool = storage.pool_for_test();
    sqlx::query(
        "INSERT INTO main.node_imported_native_roots(source_id,native_id,target_id,adopted_by_client_id,adopted_at_ms)
         VALUES(?,?,?, ?,1000)",
    )
    .bind(id(10))
    .bind("nat-15")
    .bind(id(12))
    .bind(id(9))
    .execute(pool)
    .await
    .expect("imported root");
    sqlx::query(
        "INSERT INTO main.node_native_source_instances(instance_id,source_id,runtime_epoch,connection_epoch,config_identity,config_revision,owner_kind,lifecycle,created_at_ms,updated_at_ms)
         VALUES(?,?,?,?,?,X'0000000000000001','test_owned_stream','reserved',1000,1000)",
    )
    .bind(id(29))
    .bind(id(10))
    .bind(id(28))
    .bind(id(27))
    .bind(id(26))
    .execute(pool)
    .await
    .expect("source instance");
    sqlx::query(
        "INSERT INTO main.node_session_capacity(reservation_id,source_id,native_id,instance_id,runtime_epoch,create_operation,root_verified,physically_closed,released)
         VALUES(?,?,?,?,?,NULL,0,1,1)",
    )
    .bind(id(30))
    .bind(id(10))
    .bind("nat-15")
    .bind(id(29))
    .bind(id(28))
    .execute(pool)
    .await
    .expect("capacity anchor");
    sqlx::query(
        "INSERT INTO main.node_session_automatic_releases(operation_id,anchor_reservation,reason,phase,outcome)
         VALUES(?,?,'idle_timeout','finished','requested')",
    )
    .bind(id(31))
    .bind(id(30))
    .execute(pool)
    .await
    .expect("auto release anchor");
    sqlx::query(
        "INSERT INTO main.node_session_automatic_release_members(operation_id,reservation_id)
         VALUES(?,?)",
    )
    .bind(id(31))
    .bind(id(30))
    .execute(pool)
    .await
    .expect("auto release member");

    data_lifecycle_schema::remove_owned_fixture_for_test(pool).await;
    sqlx::query("UPDATE main.node_meta SET schema_version=16")
        .execute(pool)
        .await
        .expect("meta 16");
    sqlx::query("PRAGMA main.user_version=16")
        .execute(pool)
        .await
        .expect("pragma 16");
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v16_to_v17_additive_migration_preserves_anchors_and_adds_lifecycle_tables() {
    let area = Area::new();
    seed_v16_baseline_rows(&area).await;
    let storage = area.open().await.expect("v16 -> v17 migration");
    let pool = storage.pool_for_test();
    let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
        .fetch_one(pool)
        .await
        .expect("pragma");
    let meta_ver: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
        .fetch_one(pool)
        .await
        .expect("meta");
    assert_eq!((pragma, meta_ver), (17, 17));
    for table in [
        "node_session_delete_operations",
        "node_session_delete_audit",
        "node_retired_request_identities",
    ] {
        let strict: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM main.pragma_table_list WHERE schema='main' AND name=? AND type='table' AND strict=1",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .expect("strict table");
        assert_eq!(strict, 1, "table {table} must be strict");
    }
    let anchor_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.node_session_automatic_releases WHERE operation_id=?",
    )
    .bind(id(31))
    .fetch_one(pool)
    .await
    .expect("auto release preserved");
    assert_eq!(anchor_count, 1);
    assert!(
        sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(pool)
            .await
            .expect("fk check")
            .is_empty()
    );
    storage.close().await;
    area.observe().await;
}

#[tokio::test]
async fn v16_to_v17_fault_injection_rolls_back_atomically_and_recovers_on_retry() {
    for fault in [
        schema::MigrationFault::DataLifecycleDdl,
        schema::MigrationFault::DataLifecycleMetadata,
        schema::MigrationFault::DataLifecyclePragma,
        schema::MigrationFault::Validation,
        schema::MigrationFault::Commit,
        schema::MigrationFault::DeferredCommit,
    ] {
        let area = Area::new();
        seed_v16_baseline_rows(&area).await;
        let raw_scope = area.raw_scope().await;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(raw_scope.options().foreign_keys(true))
            .await
            .expect("pool");
        assert!(schema::initialize_for_test(&pool, fault).await.is_err());
        let pragma: i64 = sqlx::query_scalar("PRAGMA main.user_version")
            .fetch_one(&pool)
            .await
            .expect("pragma");
        let meta: i64 = sqlx::query_scalar("SELECT schema_version FROM main.node_meta")
            .fetch_one(&pool)
            .await
            .expect("meta");
        assert_eq!((pragma, meta), (16, 16), "{fault:?}");
        let leftover: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name IN ('node_session_delete_operations','node_session_delete_audit','node_retired_request_identities'))",
        )
        .fetch_one(&pool)
        .await
        .expect("no partial table");
        assert_eq!(leftover, 0, "{fault:?}");
        pool.close().await;
        area.observe().await;

        let recovered = area.open().await.expect("recover v16 -> v17 after fault");
        assert_eq!(
            recovered
                .load_node_meta()
                .await
                .expect("meta")
                .expect("row")
                .schema_version,
            17
        );
        recovered.close().await;
        area.observe().await;
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Tests converged input/delete tombstone retirement alongside unresolved and anchor protections"
)]
async fn sdl_013_metadata_cleanup_protects_anchors_and_retires_converged_records() {
    use crate::application::request_registry::RequestRegistryRepository;
    use crate::application::request_registry::{
        CurrentRequestActor, OperationContext, RegistryDeadline,
    };
    use crate::domain::{
        ActorContext,
        native::{NativeSessionKey, RuntimeEpoch},
        request_registry::{QueueAction, RegisteredIntent, RegistrationId, RegistryError},
    };
    use crate::session_storage::data_lifecycle::{
        BeginDeleteParams, SessionDeletePhase, SnapshotPurgeState,
    };
    use std::time::Duration;
    use tokio::time::Instant;

    let area = Area::new();
    seed_v16_baseline_rows(&area).await;
    let storage = area.open().await.expect("open v17");
    let pool = storage.pool_for_test().clone();
    let dl = storage.data_lifecycle();
    let reg = storage.request_registry();
    let deadline = RegistryDeadline::new(Instant::now() + Duration::from_secs(5));

    let actor_id = EntityId::from_bytes([9; 16]);
    let target_id = EntityId::from_bytes([12; 16]);
    let source_id = EntityId::from_bytes([10; 16]);
    let actor = CurrentRequestActor::new(
        ActorContext {
            client_id: actor_id,
            auth_generation: 7,
        },
        target_id,
        NativeSessionKey::from_config(Some(source_id), "nat-15").unwrap(),
        Some(QueueAction::Resume),
    );
    let intent =
        RegisteredIntent::new(actor_id, QueueAction::Resume, target_id, None, None, None).unwrap();
    let req_old_in = RegistrationId::new(EntityId::from_bytes([50; 16]));
    let at_old = OperationContext {
        runtime: RuntimeEpoch(EntityId::from_bytes([51; 16])),
        observed_at_ms: 1_000,
    };
    reg.register(&actor, &intent, req_old_in, &at_old, &deadline)
        .await
        .expect("register old input");

    // Seed one converged delete op (completed at 1_000) and one dispatch_unknown op (must stay protected!).
    let del_req_converged = EntityId::from_bytes([52; 16]);
    let del_op_converged = EntityId::from_bytes([53; 16]);
    dl.begin_or_get_operation(
        BeginDeleteParams {
            actor: actor.context(),
            request_id: del_req_converged,
            operation_id: del_op_converged,
            source_id,
            root_target_id: Some(target_id),
            root_native_id: "nat-15".to_owned(),
            scope_targets: vec!["nat-15".to_owned()],
            scope_digest: "sd-1".to_owned(),
            request_digest: "rd-1".to_owned(),
            control_epoch_checked: 1,
            accepted_at_ms: 1_000,
        },
        &deadline,
    )
    .await
    .expect("begin converged");
    dl.mark_dispatching(del_op_converged, 1_010, &deadline)
        .await
        .expect("dispatching");
    dl.mark_native_confirmed(del_op_converged, 1_020, &deadline)
        .await
        .expect("confirmed");
    dl.update_snapshot_purge_and_warning(
        del_op_converged,
        SnapshotPurgeState::Completed,
        None,
        &deadline,
    )
    .await
    .expect("purge completed");

    let del_req_unknown = EntityId::from_bytes([54; 16]);
    let del_op_unknown = EntityId::from_bytes([55; 16]);
    dl.begin_or_get_operation(
        BeginDeleteParams {
            actor: actor.context(),
            request_id: del_req_unknown,
            operation_id: del_op_unknown,
            source_id,
            root_target_id: Some(target_id),
            root_native_id: "nat-15".to_owned(),
            scope_targets: vec!["nat-15".to_owned()],
            scope_digest: "sd-2".to_owned(),
            request_digest: "rd-2".to_owned(),
            control_epoch_checked: 1,
            accepted_at_ms: 1_000,
        },
        &deadline,
    )
    .await
    .expect("begin unknown");
    dl.mark_dispatching(del_op_unknown, 1_010, &deadline)
        .await
        .expect("dispatching");
    dl.mark_dispatch_unknown(del_op_unknown, Some(-32000), 1_020, &deadline)
        .await
        .expect("unknown");

    // Advance clock past 30 days and run cleanup.
    let now_ms = 1_000 + crate::domain::management_audit::DEFAULT_RETENTION_MS + 10_000;
    let outcome = dl
        .run_metadata_cleanup(
            now_ms,
            crate::domain::management_audit::DEFAULT_RETENTION_MS,
            &deadline,
        )
        .await
        .expect("cleanup");
    assert_eq!(outcome.retired_input_count, 1);
    assert_eq!(outcome.retired_delete_count, 1);

    // Retired input & delete identities MUST deterministically fail with RegistryError::Retired!
    assert_eq!(
        reg.register(&actor, &intent, req_old_in, &at_old, &deadline)
            .await,
        Err(RegistryError::Retired)
    );
    assert!(matches!(
        dl.begin_or_get_operation(
            BeginDeleteParams {
                actor: actor.context(),
                request_id: del_req_converged,
                operation_id: EntityId::from_bytes([56; 16]),
                source_id,
                root_target_id: Some(target_id),
                root_native_id: "nat-15".to_owned(),
                scope_targets: vec!["nat-15".to_owned()],
                scope_digest: "sd-1".to_owned(),
                request_digest: "rd-1".to_owned(),
                control_epoch_checked: 1,
                accepted_at_ms: now_ms,
            },
            &deadline,
        )
        .await,
        Err(RegistryError::Retired)
    ));

    // Unresolved dispatch_unknown, clients, and automatic release anchor MUST survive, and reopen succeeds!
    let unknown_still = dl
        .query_delete_status(Some(del_op_unknown), None, None, actor_id)
        .await
        .expect("query unknown")
        .expect("must still exist");
    assert_eq!(unknown_still.phase, SessionDeletePhase::DispatchUnknown);
    let client_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.clients")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(client_count >= 1);
    let anchor_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM main.node_session_automatic_releases")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(anchor_count, 1);

    storage.close().await;
    area.observe().await;

    // Restart validation MUST pass cleanly.
    let reopened = area
        .open()
        .await
        .expect("reopen after cleanup must succeed");
    reopened.close().await;
    area.observe().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Verifies joint 100_000 audit ceiling across tables with expired vs retention_hold=1 rows"
)]
async fn sdl_012_joint_audit_budget_limit_and_retention_hold_warning() {
    use crate::domain::management_audit::{AUDIT_LIMIT, AuditStoreError, DEFAULT_RETENTION_MS};
    use crate::session_storage::data_lifecycle::AppendDeleteAuditParams;

    let area = Area::new();
    seed_v16_baseline_rows(&area).await;
    let storage = area.open().await.expect("open v17");
    let pool = storage.pool_for_test().clone();
    let dl = storage.data_lifecycle();
    let deadline = crate::application::request_registry::RegistryDeadline::new(
        tokio::time::Instant::now() + std::time::Duration::from_secs(15),
    );

    let now_ms = 1_000 + DEFAULT_RETENTION_MS + 10_000;
    let actor_id = EntityId::from_bytes([9; 16]);
    let source_id = EntityId::from_bytes([10; 16]);
    let target_id = EntityId::from_bytes([12; 16]);

    // Seed 99,950 held rows across `node_management_audit` (50,000) and `node_session_delete_audit` (49,950),
    // plus 50 expired `retention_hold=0` rows across both tables -> total exactly AUDIT_LIMIT (100_000).
    let mut tx = pool.begin().await.expect("begin seed tx");
    let mgmt_cte = "WITH RECURSIVE c(n) AS (
        SELECT 1
        UNION ALL
        SELECT n + 1 FROM c WHERE n < 50000
    ), ids(rid, hold) AS (
        SELECT printf('sdl12mgm_%013d', n), CASE WHEN n <= 25 THEN 0 ELSE 1 END FROM c
    ) ";
    sqlx::query(&format!(
        "{mgmt_cte} INSERT INTO main.node_request_registrations
         SELECT rid, 1, ?, 0, 'input.submit', ?, NULL, NULL, zeroblob(32), 10, 0 FROM ids"
    ))
    .bind(actor_id.encode())
    .bind(target_id.encode())
    .execute(&mut *tx)
    .await
    .expect("seed reg for mgmt audit");
    sqlx::query(&format!(
        "{mgmt_cte} INSERT INTO main.node_request_operations
         SELECT rid, rid, ?, 0, 'settled', 11, 12, 'queued', rid, X'0000000000000001', NULL, NULL FROM ids"
    ))
    .bind(id(28))
    .execute(&mut *tx)
    .await
    .expect("seed op for mgmt audit");
    sqlx::query(&format!(
        "{mgmt_cte} INSERT INTO main.node_management_audit
         SELECT 'queue.settled:'||rid, 1, 'queue.settled', rid, rid, ?, 'input.submit', ?,
                'registered_operation', 0, 0, ?, 'queued', rid, X'0000000000000001',
                NULL, NULL, 12, 13, 1000, ?, hold FROM ids"
    ))
    .bind(actor_id.encode())
    .bind(target_id.encode())
    .bind(id(28))
    .bind(1_000 + DEFAULT_RETENTION_MS)
    .execute(&mut *tx)
    .await
    .expect("seed 50k mgmt audits");

    sqlx::query(
        "WITH RECURSIVE c(n) AS (
            SELECT 1
            UNION ALL
            SELECT n + 1 FROM c WHERE n < 50000
        )
        INSERT INTO main.node_session_delete_audit(
            record_id, operation_id, actor_id, source_id, root_target_id,
            opaque_targets_json, scope_digest, request_digest, stage_outcome,
            recorded_at_ms, retain_until_ms, retention_hold
        )
        SELECT
            printf('sdl12del_%013d', n),
            printf('sdl12dop_%013d', n),
            ?, ?, NULL,
            '[]', 'd', 'r',
            CASE WHEN n <= 25 THEN 'failed_before_dispatch' ELSE 'native_confirmed' END,
            1000, ?, CASE WHEN n <= 25 THEN 0 ELSE 1 END
        FROM c",
    )
    .bind(actor_id.encode())
    .bind(source_id.encode())
    .bind(1_000 + DEFAULT_RETENTION_MS)
    .execute(&mut *tx)
    .await
    .expect("seed 50k delete audits");
    tx.commit().await.expect("commit 100k mixed audit seed");

    // 1. `append_delete_audit` automatically prunes expired `retention_hold=0` rows across tables to make room!
    dl.append_delete_audit(
        AppendDeleteAuditParams {
            record_id: EntityId::from_bytes([0xC1; 16]),
            operation_id: EntityId::from_bytes([0xC2; 16]),
            actor_id,
            source_id,
            root_target_id: Some(target_id),
            opaque_targets: vec!["sha256:test".to_owned()],
            scope_digest: "sd-budget".to_owned(),
            request_digest: "rd-budget".to_owned(),
            stage_outcome: "native_confirmed".to_owned(),
            recorded_at_ms: now_ms,
            retention_hold: true,
        },
        &deadline,
    )
    .await
    .expect("expired hold=0 rows across tables should be reclaimed to allow append");

    // Fill remaining 49 slots with `retention_hold=1` so all three tables sum to 100,000 unprunable held rows.
    let current_total: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM main.node_management_audit) + (SELECT COUNT(*) FROM main.node_approval_audit) + (SELECT COUNT(*) FROM main.node_session_delete_audit)",
    )
    .fetch_one(&pool)
    .await
    .expect("total count");
    let to_fill = AUDIT_LIMIT - current_total;
    assert!(to_fill > 0);
    sqlx::query(
        "WITH RECURSIVE c(n) AS (
            SELECT 1
            UNION ALL
            SELECT n + 1 FROM c WHERE n < ?
        )
        INSERT INTO main.node_session_delete_audit(
            record_id, operation_id, actor_id, source_id, root_target_id,
            opaque_targets_json, scope_digest, request_digest, stage_outcome,
            recorded_at_ms, retain_until_ms, retention_hold
        )
        SELECT
            printf('sdl12fil_%013d', n),
            printf('sdl12fop_%013d', n),
            ?, ?, NULL,
            '[]', 'd', 'r', 'native_confirmed',
            1000, ?, 1
        FROM c",
    )
    .bind(to_fill)
    .bind(actor_id.encode())
    .bind(source_id.encode())
    .bind(1_000 + DEFAULT_RETENTION_MS)
    .execute(&pool)
    .await
    .expect("fill to exact AUDIT_LIMIT held rows");

    // 2. When 100_000 rows are all `retention_hold=1`, append MUST return `AuditStoreError::Full`,
    //    and `run_audit_prune` MUST report `audit_constrained == true`.
    let full_err = dl
        .append_delete_audit(
            AppendDeleteAuditParams {
                record_id: EntityId::from_bytes([0xC3; 16]),
                operation_id: EntityId::from_bytes([0xC4; 16]),
                actor_id,
                source_id,
                root_target_id: Some(target_id),
                opaque_targets: vec!["sha256:full".to_owned()],
                scope_digest: "sd-full".to_owned(),
                request_digest: "rd-full".to_owned(),
                stage_outcome: "native_confirmed".to_owned(),
                recorded_at_ms: now_ms,
                retention_hold: true,
            },
            &deadline,
        )
        .await;
    assert_eq!(full_err, Err(AuditStoreError::Full));

    let prune_outcome = dl.run_audit_prune(now_ms, &deadline).await.expect("prune");
    assert!(prune_outcome.audit_constrained);
    assert_eq!(prune_outcome.remaining_total, AUDIT_LIMIT);

    storage.close().await;
    area.observe().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Races BEGIN IMMEDIATE metadata cleanup against concurrent identical request retries"
)]
async fn sdl_013_concurrent_prune_and_retry_zero_reaccept_window() {
    use crate::application::request_registry::{
        CurrentRequestActor, OperationContext, RegistryDeadline, RequestRegistryRepository,
    };
    use crate::domain::{
        ActorContext,
        native::{NativeSessionKey, RuntimeEpoch},
        request_registry::{QueueAction, RegisteredIntent, RegistrationId, RegistryError},
    };
    use crate::session_storage::data_lifecycle::{
        BeginDeleteOperation, BeginDeleteParams, SnapshotPurgeState,
    };
    use std::time::Duration;
    use tokio::time::Instant;

    let area = Area::new();
    seed_v16_baseline_rows(&area).await;
    let storage = area.open().await.expect("open v17");
    let pool = storage.pool_for_test().clone();
    let dl = storage.data_lifecycle();
    let reg = storage.request_registry();
    let deadline = RegistryDeadline::new(Instant::now() + Duration::from_secs(15));

    let actor_id = EntityId::from_bytes([9; 16]);
    let target_id = EntityId::from_bytes([12; 16]);
    let source_id = EntityId::from_bytes([10; 16]);
    let actor = CurrentRequestActor::new(
        ActorContext {
            client_id: actor_id,
            auth_generation: 7,
        },
        target_id,
        NativeSessionKey::from_config(Some(source_id), "nat-15").unwrap(),
        Some(QueueAction::Resume),
    );
    let runtime_ctx = OperationContext {
        runtime: RuntimeEpoch(EntityId::from_bytes([51; 16])),
        observed_at_ms: 1_000,
    };

    let count = 12_u8;
    let mut input_reqs = Vec::new();
    let mut delete_reqs = Vec::new();
    for idx in 1..=count {
        let req_in = RegistrationId::new(EntityId::from_bytes([
            0xA0, idx, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
        ]));
        let intent =
            RegisteredIntent::new(actor_id, QueueAction::Resume, target_id, None, None, None)
                .unwrap();
        reg.register(&actor, &intent, req_in, &runtime_ctx, &deadline)
            .await
            .expect("seed old input");
        input_reqs.push((req_in, intent));

        let req_del = EntityId::from_bytes([0xB0, idx, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let op_del = EntityId::from_bytes([0xB1, idx, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        dl.begin_or_get_operation(
            BeginDeleteParams {
                actor: actor.context(),
                request_id: req_del,
                operation_id: op_del,
                source_id,
                root_target_id: Some(target_id),
                root_native_id: "nat-15".to_owned(),
                scope_targets: vec!["nat-15".to_owned()],
                scope_digest: format!("sd-{idx}"),
                request_digest: format!("rd-{idx}"),
                control_epoch_checked: 1,
                accepted_at_ms: 1_000,
            },
            &deadline,
        )
        .await
        .expect("begin old del");
        dl.mark_dispatching(op_del, 1_010, &deadline)
            .await
            .expect("dispatch del");
        dl.mark_native_confirmed(op_del, 1_020, &deadline)
            .await
            .expect("confirm del");
        dl.update_snapshot_purge_and_warning(
            op_del,
            SnapshotPurgeState::Completed,
            None,
            &deadline,
        )
        .await
        .expect("complete del");
        delete_reqs.push((req_del, op_del, format!("sd-{idx}"), format!("rd-{idx}")));
    }

    let now_ms = 1_000 + crate::domain::management_audit::DEFAULT_RETENTION_MS + 10_000;
    let retry_ctx = OperationContext {
        runtime: RuntimeEpoch(EntityId::from_bytes([51; 16])),
        observed_at_ms: now_ms,
    };
    let cleanup_fut = dl.run_metadata_cleanup(
        now_ms,
        crate::domain::management_audit::DEFAULT_RETENTION_MS,
        &deadline,
    );
    let retry_inputs_fut = async {
        for (req_in, intent) in &input_reqs {
            match reg
                .register(&actor, intent, *req_in, &retry_ctx, &deadline)
                .await
            {
                Ok(registered) => {
                    assert_eq!(registered.id(), *req_in);
                    assert_eq!(
                        registered.registered_at_ms(),
                        1_000,
                        "concurrent retry before retirement must return existing row at original observed_at_ms, never re-accept at now_ms"
                    );
                }
                Err(RegistryError::Retired) => {}
                Err(other) => panic!("unexpected input retry result during cleanup: {other:?}"),
            }
        }
    };
    let retry_deletes_fut = async {
        for (idx, (req_del, orig_op, sd, rd)) in delete_reqs.iter().enumerate() {
            let fresh_op = EntityId::from_bytes([
                0xE0,
                u8::try_from(idx).unwrap() + 1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                9,
            ]);
            let res = dl
                .begin_or_get_operation(
                    BeginDeleteParams {
                        actor: actor.context(),
                        request_id: *req_del,
                        operation_id: fresh_op,
                        source_id,
                        root_target_id: Some(target_id),
                        root_native_id: "nat-15".to_owned(),
                        scope_targets: vec!["nat-15".to_owned()],
                        scope_digest: sd.clone(),
                        request_digest: rd.clone(),
                        control_epoch_checked: 1,
                        accepted_at_ms: now_ms,
                    },
                    &deadline,
                )
                .await;
            match res {
                Ok(BeginDeleteOperation::Existing(rec)) => {
                    assert_eq!(rec.operation_id, *orig_op);
                }
                Ok(BeginDeleteOperation::Created(_)) => {
                    panic!(
                        "zero re-accept invariant violated: created new op for retired/existing requestId"
                    );
                }
                Err(RegistryError::Retired) => {}
                Err(other) => panic!("unexpected delete retry error during cleanup: {other:?}"),
            }
        }
    };

    let (cleanup_res, (), ()) = tokio::join!(cleanup_fut, retry_inputs_fut, retry_deletes_fut);
    let outcome = cleanup_res.expect("concurrent cleanup succeeds");
    assert_eq!(outcome.retired_input_count, u64::from(count));
    assert_eq!(outcome.retired_delete_count, u64::from(count));

    // After cleanup commits, 100% of old identities must reject deterministically with `RegistryError::Retired`,
    // and zero duplicate operation rows may exist.
    for (req_in, intent) in &input_reqs {
        assert_eq!(
            reg.register(&actor, intent, *req_in, &retry_ctx, &deadline)
                .await,
            Err(RegistryError::Retired)
        );
    }
    for (idx, (req_del, _orig_op, sd, rd)) in delete_reqs.iter().enumerate() {
        let fresh_op = EntityId::from_bytes([
            0xF0,
            u8::try_from(idx).unwrap() + 1,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            9,
        ]);
        let after = dl
            .begin_or_get_operation(
                BeginDeleteParams {
                    actor: actor.context(),
                    request_id: *req_del,
                    operation_id: fresh_op,
                    source_id,
                    root_target_id: Some(target_id),
                    root_native_id: "nat-15".to_owned(),
                    scope_targets: vec!["nat-15".to_owned()],
                    scope_digest: sd.clone(),
                    request_digest: rd.clone(),
                    control_epoch_checked: 1,
                    accepted_at_ms: now_ms,
                },
                &deadline,
            )
            .await;
        assert!(matches!(after, Err(RegistryError::Retired)));
    }
    let del_op_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM main.node_session_delete_operations")
            .fetch_one(&pool)
            .await
            .expect("count del ops");
    assert_eq!(
        del_op_rows, 0,
        "retired converged delete rows must be pruned once tombstoned"
    );
    let del_tombstones: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.node_retired_request_identities WHERE namespace='delete'",
    )
    .fetch_one(&pool)
    .await
    .expect("count del tombstones");
    assert_eq!(del_tombstones, i64::from(count));

    storage.close().await;
    area.observe().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Seeds all 4 classes of unsettled obligations to prove aged input registrations stay protected"
)]
async fn sdl_013_unsettled_responsibility_rows_protected_from_cleanup() {
    use crate::application::request_registry::{
        CurrentRequestActor, OperationContext, RegistryDeadline, RequestRegistryRepository,
    };
    use crate::domain::{
        ActorContext,
        native::{NativeSessionKey, RuntimeEpoch},
        request_registry::{QueueAction, RegisteredIntent, RegistrationId},
    };
    use std::time::Duration;
    use tokio::time::Instant;

    let area = Area::new();
    seed_v16_baseline_rows(&area).await;
    let storage = area.open().await.expect("open v17");
    let pool = storage.pool_for_test().clone();
    let dl = storage.data_lifecycle();
    let reg = storage.request_registry();
    let deadline = RegistryDeadline::new(Instant::now() + Duration::from_secs(15));

    let actor_id = EntityId::from_bytes([9; 16]);
    let source_id = EntityId::from_bytes([10; 16]);
    let runtime_epoch = EntityId::from_bytes([28; 16]);
    let instance_id = EntityId::from_bytes([29; 16]);
    let conn_epoch = EntityId::from_bytes([27; 16]);
    let config_id = EntityId::from_bytes([26; 16]);

    // Give the shared source instance a valid `scope_binding_id` so approvals/bindings FK cleanly.
    let scope_bind_id = EntityId::from_bytes([0x66; 16]);
    sqlx::query(
        "UPDATE main.node_native_source_instances
         SET scope_binding_id = ?, scope_bound_at_ms = 1000
         WHERE instance_id = ?",
    )
    .bind(scope_bind_id.encode())
    .bind(instance_id.encode())
    .execute(&pool)
    .await
    .expect("update source instance scope");

    // 5 independent targets:
    //  - t_ctrl: settled/converged control group -> MUST retire
    //  - t_op: unsettled `node_request_operations` (`applying`) -> protected
    //  - t_unk: `node_native_write_attempts` with `transport_state = 'unknown'` -> protected
    //  - t_appr: undecided `node_approval_requests` -> protected
    //  - t_cap: unreleased `node_session_capacity` (`released = 0`) -> protected
    let t_ctrl = EntityId::from_bytes([0x71; 16]);
    let t_op = EntityId::from_bytes([0x72; 16]);
    let t_unk = EntityId::from_bytes([0x73; 16]);
    let t_appr = EntityId::from_bytes([0x74; 16]);
    let t_cap = EntityId::from_bytes([0x75; 16]);

    let mut reg_ids = Vec::new();
    for (idx, tid) in [t_ctrl, t_op, t_unk, t_appr, t_cap].iter().enumerate() {
        let nat = format!("nat-prot-{idx}");
        sqlx::query("INSERT INTO main.product_targets VALUES(?,?,?,NULL)")
            .bind(tid.encode())
            .bind(source_id.encode())
            .bind(&nat)
            .execute(&pool)
            .await
            .expect("insert protected target");
        let actor = CurrentRequestActor::new(
            ActorContext {
                client_id: actor_id,
                auth_generation: 7,
            },
            *tid,
            NativeSessionKey::from_config(Some(source_id), &nat).unwrap(),
            Some(QueueAction::Resume),
        );
        let intent =
            RegisteredIntent::new(actor_id, QueueAction::Resume, *tid, None, None, None).unwrap();
        let req = RegistrationId::new(EntityId::from_bytes(
            [0x80 + u8::try_from(idx).unwrap(); 16],
        ));
        let ctx = OperationContext {
            runtime: RuntimeEpoch(runtime_epoch),
            observed_at_ms: 1_000,
        };
        reg.register(&actor, &intent, req, &ctx, &deadline)
            .await
            .expect("register aged input");
        reg_ids.push(req);
    }

    // 1) Unsettled `node_request_operations` (`phase = 'applying'`) for `t_op`
    let req_op = reg_ids[1].encode();
    sqlx::query(
        "INSERT INTO main.node_request_operations(request_id,operation_id,runtime_epoch,admission_auth_generation,phase,begun_at_ms)
         VALUES(?,?,?,7,'applying',1000)",
    )
    .bind(&req_op)
    .bind(id(0x88))
    .bind(runtime_epoch.encode())
    .execute(&pool)
    .await
    .expect("insert unsettled op");

    // 2) Unknown transport write attempt for `t_unk`
    let req_unk = reg_ids[2].encode();
    sqlx::query(
        "INSERT INTO main.node_native_resource_bindings(
            load_epoch,target_id,owner_id,instance_id,runtime_epoch,connection_epoch,
            config_identity,config_revision,lifecycle,reserved_at_ms,updated_at_ms
         ) VALUES(?,?,?,?,?,?,?,X'0000000000000001','reserved',1000,1000)",
    )
    .bind(id(0x90))
    .bind(t_unk.encode())
    .bind(id(0x91))
    .bind(instance_id.encode())
    .bind(runtime_epoch.encode())
    .bind(conn_epoch.encode())
    .bind(config_id.encode())
    .execute(&pool)
    .await
    .expect("insert binding for unk");
    sqlx::query(
        "INSERT INTO main.node_native_dispatches(
            dispatch_id,planned_run_id,target_id,source_id,native_id,runtime_epoch,owner_id,
            instance_id,connection_epoch,load_epoch,item_id,content_revision,submit_request_id,
            content_request_id,content_digest,config_identity,config_revision,selection_kind,
            lifecycle,selection_id,selection_owner_order,selected_at_ms,prepared_at_ms
         ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,zeroblob(32),?,X'0000000000000001','waiting','selected',?,X'0000000000000001',1000,1000)",
    )
    .bind(id(0x92))
    .bind(id(0x93))
    .bind(t_unk.encode())
    .bind(source_id.encode())
    .bind("nat-prot-2")
    .bind(runtime_epoch.encode())
    .bind(id(0x91))
    .bind(instance_id.encode())
    .bind(conn_epoch.encode())
    .bind(id(0x90))
    .bind(&req_unk)
    .bind(vec![0, 0, 0, 0, 0, 0, 0, 1_u8])
    .bind(&req_unk)
    .bind(&req_unk)
    .bind(config_id.encode())
    .bind(id(0x94))
    .execute(&pool)
    .await
    .expect("insert dispatch for unk");
    // Also mark its operation settled so protection specifically comes from `node_native_write_attempts` / `d.lifecycle != 'closed'`,
    // and close dispatch so ONLY `w.transport_state = 'unknown'` keeps `req_unk` protected!
    sqlx::query(
        "INSERT INTO main.node_native_write_attempts(
            attempt_id,dispatch_id,selection_id,item_id,content_revision,connection_epoch,
            protocol_version,rpc_id_kind,rpc_id_bytes,frame_length,accepted_length,
            transport_state,transport_reason,armed_at_ms,recorded_at_ms
         ) VALUES(?,?,?,?,?,?,?,?,X'72',X'0000000000000008',X'0000000000000000','unknown','io',1000,1000)",
    )
    .bind(id(0x95))
    .bind(id(0x92))
    .bind(id(0x94))
    .bind(&req_unk)
    .bind(vec![0, 0, 0, 0, 0, 0, 0, 1_u8])
    .bind(conn_epoch.encode())
    .bind(2_i64)
    .bind("string")
    .execute(&pool)
    .await
    .expect("insert unknown write attempt");
    sqlx::query(
        "UPDATE main.node_native_dispatches
         SET lifecycle='closed', close_reason='native_settled', closed_at_ms=1000, close_evidence_fingerprint=zeroblob(32)
         WHERE dispatch_id=?",
    )
    .bind(id(0x92))
    .execute(&pool)
    .await
    .expect("close dispatch to isolate unknown write protection");

    // 3) Undecided/uninvalidated `node_approval_requests` for `t_appr`
    sqlx::query(
        "INSERT INTO main.node_approval_requests(
            approval_id,obligation_id,source_id,runtime_epoch,instance_id,connection_epoch,
            scope_binding_id,rpc_kind,rpc_digest,native_session_digest,request_digest,
            protocol_version,observed_sequence,observed_receipt,observed_at_ms,dispatch_id,context_kind
         ) VALUES(?,?,?,?,?,?,?,'string',zeroblob(32),zeroblob(32),zeroblob(32),2,X'0000000000000001',X'0000000000000001',1000,NULL,'session_request')",
    )
    .bind(id(0xA1))
    .bind(id(0xA2))
    .bind(source_id.encode())
    .bind(runtime_epoch.encode())
    .bind(instance_id.encode())
    .bind(conn_epoch.encode())
    .bind(scope_bind_id.encode())
    .execute(&pool)
    .await
    .expect("insert approval request");
    sqlx::query(
        "INSERT INTO main.node_approval_associations(
            approval_id,target_id,association_kind,load_epoch,owner_id,association_fingerprint,associated_at_ms
         ) VALUES(?,?,'registered_session',NULL,NULL,zeroblob(32),1000)",
    )
    .bind(id(0xA1))
    .bind(t_appr.encode())
    .execute(&pool)
    .await
    .expect("insert approval assoc");

    // 4) Unreleased `node_session_capacity` (`released = 0`) for `t_cap`
    sqlx::query(
        "INSERT INTO main.node_session_capacity(
            reservation_id,source_id,native_id,instance_id,runtime_epoch,create_operation,root_verified,physically_closed,released
         ) VALUES(?,?,?,?,?,NULL,0,0,0)",
    )
    .bind(id(0xB1))
    .bind(source_id.encode())
    .bind("nat-prot-4")
    .bind(instance_id.encode())
    .bind(runtime_epoch.encode())
    .execute(&pool)
    .await
    .expect("insert unreleased capacity");

    let now_ms = 1_000 + crate::domain::management_audit::DEFAULT_RETENTION_MS + 10_000;
    let outcome = dl
        .run_metadata_cleanup(
            now_ms,
            crate::domain::management_audit::DEFAULT_RETENTION_MS,
            &deadline,
        )
        .await
        .expect("cleanup with unsettled protections");
    assert_eq!(
        outcome.retired_input_count, 1,
        "only settled control registration may retire"
    );

    let retired_ctrl: i64 = sqlx::query_scalar(
        "SELECT retired FROM main.node_request_registrations WHERE request_id=?",
    )
    .bind(reg_ids[0].encode())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retired_ctrl, 1);

    for protected_req in &reg_ids[1..] {
        let retired_flag: i64 = sqlx::query_scalar(
            "SELECT retired FROM main.node_request_registrations WHERE request_id=?",
        )
        .bind(protected_req.encode())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            retired_flag,
            0,
            "unsettled obligation registration {} must stay active",
            protected_req.encode()
        );
    }

    let tombstones: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.node_retired_request_identities WHERE namespace='input'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tombstones, 1);

    storage.close().await;
    area.observe().await;
}
