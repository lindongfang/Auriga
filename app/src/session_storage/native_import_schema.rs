//! Schema 16 adds explicit imported native root ownership without altering Schema 1..15 tables.
use crate::{domain::EntityId, error::StorageError};
use sqlx::{Row, SqliteConnection};

pub(super) const DEFINITIONS: &[&str] = &[r"CREATE TABLE node_imported_native_roots (
  source_id TEXT NOT NULL REFERENCES product_sources(source_id),
  native_id TEXT NOT NULL CHECK(length(CAST(native_id AS BLOB)) BETWEEN 1 AND 4096),
  target_id TEXT NOT NULL REFERENCES product_targets(target_id),
  adopted_by_client_id TEXT NOT NULL REFERENCES clients(client_id),
  adopted_at_ms INTEGER NOT NULL CHECK(adopted_at_ms >= 0),
  PRIMARY KEY(source_id, native_id)
) STRICT"];

const TABLE: &str = "node_imported_native_roots";

pub(super) async fn validate(c: &mut SqliteConnection, current: i64) -> Result<(), StorageError> {
    let shadow: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE name=? COLLATE NOCASE)",
    )
    .bind(TABLE)
    .fetch_one(&mut *c)
    .await?;
    let partial: i64 = if current < 16 {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name=? COLLATE NOCASE)",
        )
        .bind(TABLE)
        .fetch_one(&mut *c)
        .await?
    } else {
        0
    };
    if shadow != 0 || partial != 0 {
        return Err(StorageError::UnrecognizedSchema);
    }
    if current < 16 {
        return Ok(());
    }
    super::schema::validate_definitions(c, DEFINITIONS).await?;
    let strict: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.pragma_table_list WHERE schema='main' AND name='node_imported_native_roots' AND type='table' AND strict=1")
        .fetch_one(&mut *c).await?;
    let extra: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='trigger' AND tbl_name='node_imported_native_roots' COLLATE NOCASE) OR EXISTS(SELECT 1 FROM temp.sqlite_schema WHERE type='trigger' AND tbl_name='node_imported_native_roots' COLLATE NOCASE) OR EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='index' AND tbl_name='node_imported_native_roots' COLLATE NOCASE AND name!='sqlite_autoindex_node_imported_native_roots_1')")
        .fetch_one(&mut *c).await?;
    if strict != 1
        || extra != 0
        || !sqlx::query("PRAGMA main.foreign_key_check('node_imported_native_roots')")
            .fetch_all(&mut *c)
            .await?
            .is_empty()
    {
        return Err(StorageError::UnrecognizedSchema);
    }
    validate_records(c).await
}

async fn validate_records(c: &mut SqliteConnection) -> Result<(), StorageError> {
    let invalid: i64 = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM main.node_imported_native_roots ir
            JOIN main.product_targets t ON t.target_id = ir.target_id
            WHERE t.source_id != ir.source_id OR t.native_id != ir.native_id
        ) OR EXISTS(
            SELECT 1 FROM main.node_imported_native_roots ir
            JOIN main.node_session_parents p
              ON p.source_id = ir.source_id AND p.child_native_id = ir.native_id
        )",
    )
    .fetch_one(&mut *c)
    .await?;
    if invalid != 0 {
        return Err(StorageError::UnrecognizedSchema);
    }
    let rows = sqlx::query(
        "SELECT source_id, target_id, adopted_by_client_id FROM main.node_imported_native_roots",
    )
    .fetch_all(c)
    .await?;
    for row in rows {
        for column in ["source_id", "target_id", "adopted_by_client_id"] {
            if EntityId::decode(&row.try_get::<String, _>(column)?).is_err() {
                return Err(StorageError::UnrecognizedSchema);
            }
        }
    }
    Ok(())
}

pub(super) async fn require_empty(c: &mut SqliteConnection) -> Result<(), StorageError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.node_imported_native_roots")
        .fetch_one(c)
        .await?;
    if count != 0 {
        return Err(StorageError::MissingNodeMeta);
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn remove_owned_fixture_for_test(pool: &sqlx::SqlitePool) {
    super::data_lifecycle_schema::remove_owned_fixture_for_test(pool).await;
    sqlx::query("DROP TABLE IF EXISTS main.node_imported_native_roots")
        .execute(pool)
        .await
        .expect("remove this test's generated schema16 table");
}
