//! `transcript.db` 版本检查、增量回收初始化与表结构定义（v6 含结构化 Diff / Token 用量、轮次锚点 `session_turn_anchors` 与条目创建时间 `created_at_ms`）。

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::error::TranscriptError;

/// 当前 `transcript.db` 支持的结构版本号。
pub const CURRENT_TRANSCRIPT_SCHEMA_VERSION: u32 = 7;

/// 对已存在且非空的 `transcript.db` 执行纯只读版本预检，高版本立即拒绝且零字节改写。
pub(crate) fn check_newer_schema_read_only(db_path: &Path) -> Result<(), TranscriptError> {
    let Ok(meta) = std::fs::metadata(db_path) else {
        return Ok(());
    };
    if meta.len() == 0 {
        return Ok(());
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| map_open_or_corrupt("只读打开检查版本", err))?;

    let _ = conn.busy_timeout(std::time::Duration::ZERO);
    let version: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| map_open_or_corrupt("读取 user_version", err))?;
    if version > CURRENT_TRANSCRIPT_SCHEMA_VERSION {
        return Err(TranscriptError::IncompatibleNewerSchema {
            found: version,
            supported: CURRENT_TRANSCRIPT_SCHEMA_VERSION,
        });
    }
    Ok(())
}

/// 在读写连接上配置增量回收、WAL、初始化完整 v7 表结构或从 v1–v6 单事务无损迁移至 v7。
pub(crate) fn initialize_schema(conn: &mut Connection) -> Result<(), TranscriptError> {
    let existing_ver: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| map_open_or_corrupt("读取初始化版本", err))?;
    if existing_ver > CURRENT_TRANSCRIPT_SCHEMA_VERSION {
        return Err(TranscriptError::IncompatibleNewerSchema {
            found: existing_ver,
            supported: CURRENT_TRANSCRIPT_SCHEMA_VERSION,
        });
    }

    if existing_ver == 0 {
        // `auto_vacuum = INCREMENTAL` 必须在创建任何表前设置方能在空库永久生效。
        conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")
            .map_err(|err| map_open_or_corrupt("启用 INCREMENTAL auto_vacuum", err))?;
    }

    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|err| map_open_or_corrupt("配置 WAL 与连接属性", err))?;

    if existing_ver == CURRENT_TRANSCRIPT_SCHEMA_VERSION {
        return ensure_v6_schema_complete(conn);
    }
    let tx = conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启展示库迁移", err))?;
    if existing_ver == 0 {
        apply_v6_fresh_schema(&tx)?;
    } else {
        if existing_ver < 2 {
            migrate_v1_to_v2_in_tx(&tx)?;
        }
        if existing_ver < 3 {
            migrate_v2_to_v3_in_tx(&tx)?;
        }
        if existing_ver < 4 {
            migrate_v3_to_v4_in_tx(&tx)?;
        }
        if existing_ver < 5 {
            migrate_v4_to_v5_in_tx(&tx)?;
        }
        if existing_ver < 6 {
            migrate_v5_to_v6_in_tx(&tx)?;
        }
        ensure_v6_schema_complete(&tx)?;
    }
    tx.execute_batch(include_str!("v7.sql"))
        .map_err(|err| TranscriptError::sqlite("迁移展示库至 v7", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交展示库迁移", err))
}

fn ensure_v6_schema_complete(conn: &Connection) -> Result<(), TranscriptError> {
    ensure_v5_schema_complete(conn)?;
    ensure_column_exists(conn, "transcript_events", "created_at_ms", "INTEGER")?;
    Ok(())
}

fn ensure_v5_schema_complete(conn: &Connection) -> Result<(), TranscriptError> {
    ensure_v4_schema_complete(conn)?;
    ensure_column_exists(conn, "transcript_events", "file_diff_json", "TEXT")?;
    ensure_column_exists(conn, "transcript_events", "usage_json", "TEXT")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_turn_anchors (
           root_session_id TEXT NOT NULL,
           generation      TEXT NOT NULL,
           turn_index      INTEGER NOT NULL,
           native_turn_id  TEXT NOT NULL,
           PRIMARY KEY (root_session_id, generation, turn_index)
         );
         CREATE INDEX IF NOT EXISTS idx_session_turn_anchors_native
           ON session_turn_anchors (root_session_id, generation, native_turn_id);",
    )
    .map_err(|err| TranscriptError::sqlite("校验 transcript v5 锚点表与索引", err))?;
    Ok(())
}

fn ensure_v4_schema_complete(conn: &Connection) -> Result<(), TranscriptError> {
    ensure_v3_schema_complete(conn)?;
    ensure_column_exists(conn, "transcript_events", "compacted_at_ms", "INTEGER")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_transcript_events_compacted
           ON transcript_events (root_session_id, generation, compacted_at_ms);",
    )
    .map_err(|err| TranscriptError::sqlite("校验 transcript v4 索引", err))?;
    Ok(())
}

fn ensure_v3_schema_complete(conn: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(conn, "blobs", "owner_client_id", "TEXT")?;
    ensure_column_exists(conn, "blobs", "compression", "TEXT NOT NULL DEFAULT 'none'")?;
    ensure_column_exists(conn, "blobs", "raw_byte_len", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column_exists(
        conn,
        "blobs",
        "storage_kind",
        "TEXT NOT NULL DEFAULT 'attachment'",
    )?;
    ensure_column_exists(conn, "transcript_events", "approval_card_json", "TEXT")?;
    ensure_column_exists(
        conn,
        "transcript_events",
        "subagent_session_id",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column_exists(conn, "transcript_events", "delegation_json", "TEXT")?;
    ensure_column_exists(conn, "transcript_events", "payload_blob_id", "TEXT")?;
    ensure_column_exists(
        conn,
        "transcript_events",
        "payload_raw_bytes",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column_exists(
        conn,
        "transcript_events",
        "truncated_bytes",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column_exists(conn, "transcript_events", "extracted_blobs_json", "TEXT")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_blobs_owner
           ON blobs (owner_client_id, is_ephemeral);
         CREATE INDEX IF NOT EXISTS idx_transcript_events_scope_turn
           ON transcript_events (root_session_id, generation, subagent_session_id, turn_index, anchor_seq);
         CREATE TABLE IF NOT EXISTS session_blob_refs (
           root_session_id TEXT NOT NULL,
           blob_id         TEXT NOT NULL,
           created_at_ms   INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, blob_id)
         );
         CREATE INDEX IF NOT EXISTS idx_session_blob_refs_blob
           ON session_blob_refs (blob_id);",
    )
    .map_err(|err| TranscriptError::sqlite("校验 transcript v3 索引与引用表", err))?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn apply_v6_fresh_schema(tx: &Connection) -> Result<(), TranscriptError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS transcript_sessions (
           root_session_id TEXT PRIMARY KEY,
           generation      TEXT NOT NULL,
           last_event_seq  INTEGER NOT NULL,
           has_write_gap   INTEGER NOT NULL DEFAULT 0,
           updated_at_ms   INTEGER NOT NULL
         );

         CREATE TABLE IF NOT EXISTS transcript_events (
           root_session_id      TEXT NOT NULL,
           generation           TEXT NOT NULL,
           anchor_seq           INTEGER NOT NULL,
           event_seq            INTEGER NOT NULL,
           turn_index           INTEGER NOT NULL,
           item_kind            TEXT NOT NULL,
           merge_mode           TEXT NOT NULL,
           is_complete          INTEGER NOT NULL DEFAULT 0,
           payload_json         TEXT NOT NULL,
           approval_card_json   TEXT,
           subagent_session_id  TEXT NOT NULL DEFAULT '',
           delegation_json      TEXT,
           payload_blob_id      TEXT,
           payload_raw_bytes    INTEGER NOT NULL DEFAULT 0,
           truncated_bytes      INTEGER NOT NULL DEFAULT 0,
           extracted_blobs_json TEXT,
           compacted_at_ms      INTEGER,
           file_diff_json       TEXT,
           usage_json           TEXT,
           created_at_ms        INTEGER,
           PRIMARY KEY (root_session_id, generation, anchor_seq)
         );

         CREATE INDEX IF NOT EXISTS idx_transcript_events_session_seq
           ON transcript_events (root_session_id, generation, event_seq);

         CREATE INDEX IF NOT EXISTS idx_transcript_events_turn
           ON transcript_events (root_session_id, generation, turn_index, anchor_seq);

         CREATE INDEX IF NOT EXISTS idx_transcript_events_scope_turn
           ON transcript_events (root_session_id, generation, subagent_session_id, turn_index, anchor_seq);

         CREATE INDEX IF NOT EXISTS idx_transcript_events_compacted
           ON transcript_events (root_session_id, generation, compacted_at_ms);

         CREATE TABLE IF NOT EXISTS session_subagents (
           root_session_id     TEXT NOT NULL,
           generation          TEXT NOT NULL,
           delegation_id       TEXT NOT NULL,
           subagent_session_id TEXT NOT NULL,
           parent_session_id   TEXT NOT NULL,
           parent_anchor_seq   INTEGER NOT NULL,
           parent_turn_index   INTEGER NOT NULL,
           parent_tool_call_id TEXT,
           title               TEXT NOT NULL,
           status              TEXT NOT NULL,
           updated_at_ms       INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, generation, delegation_id)
         );

         CREATE INDEX IF NOT EXISTS idx_session_subagents_parent
           ON session_subagents (root_session_id, generation, parent_session_id, parent_anchor_seq);

         CREATE INDEX IF NOT EXISTS idx_session_subagents_sub
           ON session_subagents (root_session_id, generation, subagent_session_id);

         CREATE TABLE IF NOT EXISTS active_dirty_sessions (
           root_session_id TEXT PRIMARY KEY,
           marked_at_ms    INTEGER NOT NULL
         );

         CREATE TABLE IF NOT EXISTS blobs (
           blob_id         TEXT PRIMARY KEY,
           root_session_id TEXT,
           media_type      TEXT NOT NULL,
           byte_len        INTEGER NOT NULL,
           sha256_hex      TEXT NOT NULL,
           is_ephemeral    INTEGER NOT NULL DEFAULT 0,
           expires_at_ms   INTEGER,
           created_at_ms   INTEGER NOT NULL,
           owner_client_id TEXT,
           compression     TEXT NOT NULL DEFAULT 'none',
           raw_byte_len    INTEGER NOT NULL DEFAULT 0,
           storage_kind    TEXT NOT NULL DEFAULT 'attachment'
         );

         CREATE INDEX IF NOT EXISTS idx_blobs_session
           ON blobs (root_session_id);

         CREATE INDEX IF NOT EXISTS idx_blobs_ephemeral_expiry
           ON blobs (is_ephemeral, expires_at_ms);

         CREATE INDEX IF NOT EXISTS idx_blobs_owner
           ON blobs (owner_client_id, is_ephemeral);

         CREATE TABLE IF NOT EXISTS session_blob_refs (
           root_session_id TEXT NOT NULL,
           blob_id         TEXT NOT NULL,
           created_at_ms   INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, blob_id)
         );

         CREATE INDEX IF NOT EXISTS idx_session_blob_refs_blob
           ON session_blob_refs (blob_id);

         CREATE TABLE IF NOT EXISTS session_turn_anchors (
           root_session_id TEXT NOT NULL,
           generation      TEXT NOT NULL,
           turn_index      INTEGER NOT NULL,
           native_turn_id  TEXT NOT NULL,
           PRIMARY KEY (root_session_id, generation, turn_index)
         );

         CREATE INDEX IF NOT EXISTS idx_session_turn_anchors_native
           ON session_turn_anchors (root_session_id, generation, native_turn_id);

         PRAGMA user_version = 6;",
    )
    .map_err(|err| TranscriptError::sqlite("创建 transcript v6 核心表结构", err))?;
    Ok(())
}

fn migrate_v1_to_v2_in_tx(tx: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(tx, "blobs", "owner_client_id", "TEXT")?;
    ensure_column_exists(tx, "transcript_events", "approval_card_json", "TEXT")?;
    ensure_column_exists(
        tx,
        "transcript_events",
        "subagent_session_id",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column_exists(tx, "transcript_events", "delegation_json", "TEXT")?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_blobs_owner
           ON blobs (owner_client_id, is_ephemeral);

         CREATE INDEX IF NOT EXISTS idx_transcript_events_scope_turn
           ON transcript_events (root_session_id, generation, subagent_session_id, turn_index, anchor_seq);

         CREATE TABLE IF NOT EXISTS session_subagents (
           root_session_id     TEXT NOT NULL,
           generation          TEXT NOT NULL,
           delegation_id       TEXT NOT NULL,
           subagent_session_id TEXT NOT NULL,
           parent_session_id   TEXT NOT NULL,
           parent_anchor_seq   INTEGER NOT NULL,
           parent_turn_index   INTEGER NOT NULL,
           parent_tool_call_id TEXT,
           title               TEXT NOT NULL,
           status              TEXT NOT NULL,
           updated_at_ms       INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, generation, delegation_id)
         );

         CREATE INDEX IF NOT EXISTS idx_session_subagents_parent
           ON session_subagents (root_session_id, generation, parent_session_id, parent_anchor_seq);

         CREATE INDEX IF NOT EXISTS idx_session_subagents_sub
           ON session_subagents (root_session_id, generation, subagent_session_id);

         PRAGMA user_version = 2;",
    )
    .map_err(|err| TranscriptError::sqlite("执行 transcript v1->v2 迁移", err))?;
    Ok(())
}

fn migrate_v2_to_v3_in_tx(tx: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(tx, "blobs", "owner_client_id", "TEXT")?;
    ensure_column_exists(tx, "blobs", "compression", "TEXT NOT NULL DEFAULT 'none'")?;
    ensure_column_exists(tx, "blobs", "raw_byte_len", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column_exists(
        tx,
        "blobs",
        "storage_kind",
        "TEXT NOT NULL DEFAULT 'attachment'",
    )?;
    ensure_column_exists(tx, "transcript_events", "payload_blob_id", "TEXT")?;
    ensure_column_exists(
        tx,
        "transcript_events",
        "payload_raw_bytes",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column_exists(
        tx,
        "transcript_events",
        "truncated_bytes",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column_exists(tx, "transcript_events", "extracted_blobs_json", "TEXT")?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_blob_refs (
           root_session_id TEXT NOT NULL,
           blob_id         TEXT NOT NULL,
           created_at_ms   INTEGER NOT NULL,
           PRIMARY KEY (root_session_id, blob_id)
         );

         CREATE INDEX IF NOT EXISTS idx_session_blob_refs_blob
           ON session_blob_refs (blob_id);

         UPDATE blobs
         SET raw_byte_len = byte_len
         WHERE raw_byte_len = 0 AND byte_len > 0;

         INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
         SELECT root_session_id, blob_id, created_at_ms
         FROM blobs
         WHERE root_session_id IS NOT NULL
           AND trim(root_session_id) != ''
           AND is_ephemeral = 0;

         PRAGMA user_version = 3;",
    )
    .map_err(|err| TranscriptError::sqlite("执行 transcript v2->v3 迁移", err))?;
    Ok(())
}

fn migrate_v3_to_v4_in_tx(tx: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(tx, "transcript_events", "compacted_at_ms", "INTEGER")?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_transcript_events_compacted
           ON transcript_events (root_session_id, generation, compacted_at_ms);

         PRAGMA user_version = 4;",
    )
    .map_err(|err| TranscriptError::sqlite("执行 transcript v3->v4 迁移", err))?;
    Ok(())
}

fn migrate_v4_to_v5_in_tx(tx: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(tx, "transcript_events", "file_diff_json", "TEXT")?;
    ensure_column_exists(tx, "transcript_events", "usage_json", "TEXT")?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_turn_anchors (
           root_session_id TEXT NOT NULL,
           generation      TEXT NOT NULL,
           turn_index      INTEGER NOT NULL,
           native_turn_id  TEXT NOT NULL,
           PRIMARY KEY (root_session_id, generation, turn_index)
         );

         CREATE INDEX IF NOT EXISTS idx_session_turn_anchors_native
           ON session_turn_anchors (root_session_id, generation, native_turn_id);

         PRAGMA user_version = 5;",
    )
    .map_err(|err| TranscriptError::sqlite("执行 transcript v4->v5 迁移", err))?;
    Ok(())
}

fn migrate_v5_to_v6_in_tx(tx: &Connection) -> Result<(), TranscriptError> {
    ensure_column_exists(tx, "transcript_events", "created_at_ms", "INTEGER")?;
    tx.execute_batch("PRAGMA user_version = 6;")
        .map_err(|err| TranscriptError::sqlite("执行 transcript v5->v6 迁移", err))?;
    Ok(())
}

/// 通过 `PRAGMA table_info` 检查指定表是否已包含某列，缺失时安全执行 `ALTER TABLE ADD COLUMN`。
fn ensure_column_exists(
    conn: &Connection,
    table_name: &'static str,
    column_name: &'static str,
    column_def: &'static str,
) -> Result<(), TranscriptError> {
    let pragma_sql = format!("PRAGMA table_info({table_name});");
    let mut stmt = conn
        .prepare(&pragma_sql)
        .map_err(|err| TranscriptError::sqlite("查询表结构列信息", err))?;
    let mut rows = stmt
        .query([])
        .map_err(|err| TranscriptError::sqlite("遍历表结构列信息", err))?;
    let mut found = false;
    while let Some(row) = rows
        .next()
        .map_err(|err| TranscriptError::sqlite("读取表结构列名", err))?
    {
        let name: String = row
            .get(1)
            .map_err(|err| TranscriptError::sqlite("解析表结构列名", err))?;
        if name == column_name {
            found = true;
            break;
        }
    }
    drop(rows);
    drop(stmt);

    if !found {
        let alter_sql = format!("ALTER TABLE {table_name} ADD COLUMN {column_name} {column_def};");
        conn.execute_batch(&alter_sql)
            .map_err(|err| TranscriptError::sqlite("补齐表缺失列", err))?;
    }
    Ok(())
}

pub(crate) fn map_open_or_corrupt(context: &'static str, err: rusqlite::Error) -> TranscriptError {
    if let rusqlite::Error::SqliteFailure(inner, _) = &err
        && matches!(
            inner.code,
            rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
        )
    {
        return TranscriptError::CorruptDatabase {
            reason: format!("{context}检测到损坏或非 SQLite 格式"),
        };
    }
    TranscriptError::sqlite(context, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trns_026_v6_reopen_in_place_preserves_attachment() -> Result<(), Box<dyn std::error::Error>>
    {
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "auri-trns026-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&dir)?;
        let fixture = Fixture(dir);
        let db_path = fixture.0.join("transcript.db");
        let blobs = fixture.0.join("blobs");
        let id = "abcd012345678912";
        let (hash, len) = crate::blob::write_blob_atomic(&blobs, id, b"old attachment")?;
        let legacy = Connection::open(&db_path)?;
        apply_v6_fresh_schema(&legacy)?;
        legacy.execute("INSERT INTO blobs(blob_id,root_session_id,media_type,byte_len,sha256_hex,created_at_ms) VALUES(?1,'root','text/plain',?2,?3,1)",rusqlite::params![id,i64::try_from(len)?,hash])?;
        legacy.execute("INSERT INTO session_blob_refs VALUES('root',?1,1)", [id])?;
        drop(legacy);
        let backup = fixture.0.join("legacy-backup.db");
        std::fs::copy(&db_path, &backup)?;
        for path in [&db_path, &db_path, &backup] {
            let store = crate::TranscriptStore::open(
                path,
                &blobs,
                crate::TranscriptStoreConfig::default(),
            )?;
            assert!(store.is_claimed_session_attachment("root", id)?);
            assert_eq!(store.read_blob_range(id, 0, 32)?, b"old attachment");
            store.shutdown()?;
            assert_eq!(
                Connection::open(path)?
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
                7
            );
        }
        Ok(())
    }

    #[test]
    fn trns_037_v6_failure_rolls_back_and_legacy_gap_stays_unknown()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut db = Connection::open_in_memory()?;
        apply_v6_fresh_schema(&db)?;
        db.execute_batch(
            r#"
            INSERT INTO transcript_sessions VALUES('s','g',3,1,10);
            INSERT INTO active_dirty_sessions VALUES('s',11);
            INSERT INTO transcript_events(root_session_id,generation,anchor_seq,event_seq,
                turn_index,item_kind,merge_mode,payload_json,truncated_bytes)
            VALUES ('s','g',1,2,0,'tool_call','replace','{"itemKey":"same"}',9),
                   ('s','g',3,3,0,'tool_call','replace','{"itemKey":"same"}',0);
            CREATE TABLE pending_blob_gc(conflict);
        "#,
        )?;
        assert!(initialize_schema(&mut db).is_err());
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
            6
        );
        assert!(!db.table_exists(None, "execution_records")?);
        db.execute_batch("DROP TABLE pending_blob_gc;")?;
        initialize_schema(&mut db)?;
        initialize_schema(&mut db)?;
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
            7
        );
        for (sql, n) in [
            (
                "SELECT count(*) FROM gap_ranges WHERE stage='legacy' AND first_turn IS NULL AND last_turn IS NULL",
                1,
            ),
            ("SELECT count(*) FROM active_dirty_sessions", 1),
            (
                "SELECT count(*) FROM execution_records WHERE item_key='same' AND is_complete=0 AND created_at_ms IS NULL",
                2,
            ),
            ("SELECT sum(truncated_bytes) FROM transcript_events", 9),
        ] {
            assert_eq!(db.query_row(sql, [], |r| r.get::<_, u32>(0))?, n);
        }
        Ok(())
    }
}
