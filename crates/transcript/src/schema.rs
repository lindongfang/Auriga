//! `transcript.db` 版本检查、增量回收初始化与表结构定义。

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::error::TranscriptError;

/// 当前 `transcript.db` 支持的结构版本号。
pub const CURRENT_TRANSCRIPT_SCHEMA_VERSION: u32 = 1;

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

/// 在读写连接上配置增量回收、WAL 与初始化全部核心表。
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

    if existing_ver == 0 {
        let tx = conn
            .transaction()
            .map_err(|err| TranscriptError::sqlite("开启建表事务", err))?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS transcript_sessions (
               root_session_id TEXT PRIMARY KEY,
               generation      TEXT NOT NULL,
               last_event_seq  INTEGER NOT NULL,
               has_write_gap   INTEGER NOT NULL DEFAULT 0,
               updated_at_ms   INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS transcript_events (
               root_session_id TEXT NOT NULL,
               generation      TEXT NOT NULL,
               anchor_seq      INTEGER NOT NULL,
               event_seq       INTEGER NOT NULL,
               turn_index      INTEGER NOT NULL,
               item_kind       TEXT NOT NULL,
               merge_mode      TEXT NOT NULL,
               is_complete     INTEGER NOT NULL DEFAULT 0,
               payload_json    TEXT NOT NULL,
               PRIMARY KEY (root_session_id, generation, anchor_seq)
             );

             CREATE INDEX IF NOT EXISTS idx_transcript_events_session_seq
               ON transcript_events (root_session_id, generation, event_seq);

             CREATE INDEX IF NOT EXISTS idx_transcript_events_turn
               ON transcript_events (root_session_id, generation, turn_index, anchor_seq);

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
               created_at_ms   INTEGER NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_blobs_session
               ON blobs (root_session_id);

             CREATE INDEX IF NOT EXISTS idx_blobs_ephemeral_expiry
               ON blobs (is_ephemeral, expires_at_ms);

             PRAGMA user_version = 1;",
        )
        .map_err(|err| TranscriptError::sqlite("创建 transcript 核心表结构", err))?;
        tx.commit()
            .map_err(|err| TranscriptError::sqlite("提交建表事务", err))?;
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
