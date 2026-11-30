//! Schema 17 adds durable native delete coordination, minimal delete audit, and retired request tombstones without altering Schema 1..16 tables.
use crate::{domain::EntityId, error::StorageError};
use sqlx::{Row, SqliteConnection};

pub(super) const TABLE_DELETE_OPERATIONS: &str = r"CREATE TABLE node_session_delete_operations (
  operation_id TEXT PRIMARY KEY CHECK(length(operation_id)=22),
  actor_id TEXT NOT NULL REFERENCES clients(client_id),
  actor_auth_generation INTEGER NOT NULL CHECK(actor_auth_generation >= 0),
  request_id TEXT NOT NULL CHECK(length(request_id)=22),
  source_id TEXT NOT NULL REFERENCES product_sources(source_id),
  root_target_id TEXT NULL REFERENCES product_targets(target_id),
  root_native_id TEXT NOT NULL CHECK(length(CAST(root_native_id AS BLOB)) BETWEEN 1 AND 4096),
  scope_targets_json TEXT NOT NULL CHECK(length(CAST(scope_targets_json AS BLOB)) >= 2),
  scope_digest TEXT NOT NULL CHECK(length(scope_digest) BETWEEN 1 AND 256),
  request_digest TEXT NOT NULL CHECK(length(request_digest) BETWEEN 1 AND 256),
  phase TEXT NOT NULL CHECK(phase IN ('accepted','coordinating','dispatching','native_confirmed','failed_before_dispatch','dispatch_unknown','scope_changed_rejected')),
  control_epoch_checked INTEGER NOT NULL CHECK(control_epoch_checked >= 0),
  native_outcome_code INTEGER NULL,
  snapshot_purge_state TEXT NOT NULL CHECK(snapshot_purge_state IN ('not_needed','pending','completed','failed_pending_retry')),
  audit_warning_code TEXT NULL,
  accepted_at_ms INTEGER NOT NULL CHECK(accepted_at_ms >= 0),
  dispatched_at_ms INTEGER NULL CHECK(dispatched_at_ms IS NULL OR dispatched_at_ms >= 0),
  completed_at_ms INTEGER NULL CHECK(completed_at_ms IS NULL OR completed_at_ms >= 0),
  retired INTEGER NOT NULL DEFAULT 0 CHECK(retired IN (0,1)),
  UNIQUE(actor_id, actor_auth_generation, request_id)
) STRICT";

pub(super) const TABLE_DELETE_AUDIT: &str = r"CREATE TABLE node_session_delete_audit (
  record_id TEXT PRIMARY KEY CHECK(length(record_id)=22),
  operation_id TEXT NOT NULL,
  actor_id TEXT NOT NULL REFERENCES clients(client_id),
  source_id TEXT NOT NULL REFERENCES product_sources(source_id),
  root_target_id TEXT NULL REFERENCES product_targets(target_id),
  opaque_targets_json TEXT NOT NULL CHECK(length(CAST(opaque_targets_json AS BLOB)) >= 2),
  scope_digest TEXT NOT NULL CHECK(length(scope_digest) BETWEEN 1 AND 256),
  request_digest TEXT NOT NULL CHECK(length(request_digest) BETWEEN 1 AND 256),
  stage_outcome TEXT NOT NULL CHECK(length(stage_outcome) BETWEEN 1 AND 128),
  recorded_at_ms INTEGER NOT NULL CHECK(recorded_at_ms >= 0),
  retain_until_ms INTEGER NOT NULL CHECK(retain_until_ms - recorded_at_ms >= 2592000000),
  retention_hold INTEGER NOT NULL CHECK(retention_hold IN (0,1))
) STRICT";

pub(super) const INDEX_DELETE_AUDIT_EXPIRY: &str = "CREATE INDEX node_session_delete_audit_expiry ON node_session_delete_audit(retention_hold, retain_until_ms, record_id)";

pub(super) const TABLE_RETIRED_IDENTITIES: &str = r"CREATE TABLE node_retired_request_identities (
  namespace TEXT NOT NULL CHECK(namespace IN ('input','delete','release','approval','catalog','source_session')),
  actor_id TEXT NOT NULL REFERENCES clients(client_id),
  actor_auth_generation INTEGER NOT NULL CHECK(actor_auth_generation >= 0),
  request_id TEXT NOT NULL CHECK(length(request_id)=22),
  retired_at_ms INTEGER NOT NULL CHECK(retired_at_ms >= 0),
  PRIMARY KEY(namespace, actor_id, actor_auth_generation, request_id)
) STRICT";

pub(super) const DEFINITIONS: &[&str] = &[
    TABLE_DELETE_OPERATIONS,
    TABLE_DELETE_AUDIT,
    INDEX_DELETE_AUDIT_EXPIRY,
    TABLE_RETIRED_IDENTITIES,
];

const OBJECT_NAMES: &[&str] = &[
    "node_session_delete_operations",
    "node_session_delete_audit",
    "node_session_delete_audit_expiry",
    "node_retired_request_identities",
];

const TABLES: &[&str] = &[
    "node_session_delete_operations",
    "node_session_delete_audit",
    "node_retired_request_identities",
];

pub(super) async fn validate(c: &mut SqliteConnection, current: i64) -> Result<(), StorageError> {
    for name in OBJECT_NAMES {
        let shadow: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE name=? COLLATE NOCASE)",
        )
        .bind(name)
        .fetch_one(&mut *c)
        .await?;
        let partial: i64 = if current < 17 {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name=? COLLATE NOCASE)",
            )
            .bind(name)
            .fetch_one(&mut *c)
            .await?
        } else {
            0
        };
        if shadow != 0 || partial != 0 {
            return Err(StorageError::UnrecognizedSchema);
        }
    }
    if current < 17 {
        return Ok(());
    }
    super::schema::validate_definitions(c, DEFINITIONS).await?;
    for table in TABLES {
        let strict: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM main.pragma_table_list WHERE schema='main' AND name=? AND type='table' AND strict=1",
        )
        .bind(table)
        .fetch_one(&mut *c)
        .await?;
        let extra_triggers: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='trigger' AND tbl_name=? COLLATE NOCASE)
             OR EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE type='trigger' AND tbl_name=? COLLATE NOCASE)",
        )
        .bind(table)
        .bind(table)
        .fetch_one(&mut *c)
        .await?;
        if strict != 1 || extra_triggers != 0 {
            return Err(StorageError::UnrecognizedSchema);
        }
        let fk_sql = format!("PRAGMA main.foreign_key_check('{table}')");
        if !sqlx::query(&fk_sql).fetch_all(&mut *c).await?.is_empty() {
            return Err(StorageError::UnrecognizedSchema);
        }
    }
    let extra_indexes: i64 = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM main.sqlite_schema
            WHERE type='index'
              AND tbl_name IN ('node_session_delete_operations','node_session_delete_audit','node_retired_request_identities')
              AND name!='node_session_delete_audit_expiry'
              AND name NOT GLOB 'sqlite_autoindex_*'
        )",
    )
    .fetch_one(&mut *c)
    .await?;
    if extra_indexes != 0 {
        return Err(StorageError::UnrecognizedSchema);
    }
    validate_records(c).await
}

async fn validate_records(c: &mut SqliteConnection) -> Result<(), StorageError> {
    let op_rows = sqlx::query(
        "SELECT operation_id, actor_id, request_id, source_id, root_target_id FROM main.node_session_delete_operations",
    )
    .fetch_all(&mut *c)
    .await?;
    for row in op_rows {
        for column in ["operation_id", "actor_id", "request_id", "source_id"] {
            if EntityId::decode(&row.try_get::<String, _>(column)?).is_err() {
                return Err(StorageError::UnrecognizedSchema);
            }
        }
        if let Some(target_id) = row.try_get::<Option<String>, _>("root_target_id")?
            && EntityId::decode(&target_id).is_err()
        {
            return Err(StorageError::UnrecognizedSchema);
        }
    }
    let audit_rows = sqlx::query(
        "SELECT record_id, operation_id, actor_id, source_id, root_target_id FROM main.node_session_delete_audit",
    )
    .fetch_all(&mut *c)
    .await?;
    for row in audit_rows {
        for column in ["record_id", "operation_id", "actor_id", "source_id"] {
            if EntityId::decode(&row.try_get::<String, _>(column)?).is_err() {
                return Err(StorageError::UnrecognizedSchema);
            }
        }
        if let Some(target_id) = row.try_get::<Option<String>, _>("root_target_id")?
            && EntityId::decode(&target_id).is_err()
        {
            return Err(StorageError::UnrecognizedSchema);
        }
    }
    let retired_rows =
        sqlx::query("SELECT actor_id, request_id FROM main.node_retired_request_identities")
            .fetch_all(&mut *c)
            .await?;
    for row in retired_rows {
        for column in ["actor_id", "request_id"] {
            if EntityId::decode(&row.try_get::<String, _>(column)?).is_err() {
                return Err(StorageError::UnrecognizedSchema);
            }
        }
    }
    Ok(())
}

pub(super) async fn require_empty(c: &mut SqliteConnection) -> Result<(), StorageError> {
    for table in TABLES {
        let sql = format!("SELECT COUNT(*) FROM main.{table}");
        let count: i64 = sqlx::query_scalar(&sql).fetch_one(&mut *c).await?;
        if count != 0 {
            return Err(StorageError::MissingNodeMeta);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn remove_owned_fixture_for_test(pool: &sqlx::SqlitePool) {
    sqlx::query("DROP INDEX IF EXISTS main.node_session_delete_audit_expiry")
        .execute(pool)
        .await
        .expect("drop delete audit index");
    for table in TABLES {
        sqlx::query(&format!("DROP TABLE IF EXISTS main.{table}"))
            .execute(pool)
            .await
            .expect("drop schema17 table");
    }
}
