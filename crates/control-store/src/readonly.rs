//! 离线维护只读访问，不打开写线程或触发迁移。
use crate::CURRENT_CONTROL_SCHEMA_VERSION;
use rusqlite::{Connection, OpenFlags};
use std::{fmt, fs, path::Path, time::Duration};

/// 统计只作估计，无法读取时不给出任何归档候选。
#[must_use]
pub fn read_archived_session_ids_readonly(control_db: &Path) -> Vec<String> {
    let Ok(meta) = fs::metadata(control_db) else {
        return Vec::new();
    };
    if meta.len() == 0 {
        return Vec::new();
    }
    let Ok(conn) = Connection::open_with_flags(
        control_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let _ = conn.busy_timeout(Duration::ZERO);
    let Ok(mut stmt) = conn.prepare("SELECT session_id FROM sessions WHERE archived != 0") else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

/// 验证失败阶段，不携带 SQL、原始记录、路径或 SQLite 诊断。
#[derive(Debug, PartialEq, Eq)]
pub enum SnapshotError {
    Open,
    Version,
    Incompatible(u32),
    IntegrityCheck,
    Corrupt,
}
impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("无法以只读 SQLite 打开备份载荷"),
            Self::Version => f.write_str("读取备份 SQLite 版本号失败"),
            Self::Incompatible(ver) => write!(
                f,
                "备份控制面结构版本不兼容：封包载荷为 v{ver}，当前宿主最高仅支持 v{CURRENT_CONTROL_SCHEMA_VERSION}"
            ),
            Self::IntegrityCheck => f.write_str("执行 SQLite integrity_check 失败"),
            Self::Corrupt => f.write_str("备份 SQLite 完整性检查未通过"),
        }
    }
}
impl std::error::Error for SnapshotError {}

/// 验证解包后的控制库。
/// # Errors
/// 拒绝不可读、版本不兼容或完整性检查失败的文件。
pub fn validate_staged_sqlite_readonly(sqlite_path: &Path) -> Result<u32, SnapshotError> {
    inspect_staged_sqlite_readonly(sqlite_path).map(|(version, _)| version)
}

/// 同一次只读检查返回版本和载荷内的身份，旧库可能尚未登记身份。
/// # Errors
/// 拒绝损坏或版本不兼容的数据库。
pub fn inspect_staged_sqlite_readonly(
    sqlite_path: &Path,
) -> Result<(u32, Option<crate::NodeIdentityRecord>), SnapshotError> {
    let conn = Connection::open_with_flags(
        sqlite_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| SnapshotError::Open)?;

    let ver: u32 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .map_err(|_| SnapshotError::Version)?;
    if ver == 0 || ver > CURRENT_CONTROL_SCHEMA_VERSION {
        return Err(SnapshotError::Incompatible(ver));
    }

    let integrity: String = conn
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .map_err(|_| SnapshotError::IntegrityCheck)?;
    if integrity != "ok" {
        return Err(SnapshotError::Corrupt);
    }
    let identity = if ver >= 4 {
        crate::query_node_identity(&conn).map_err(|_| SnapshotError::Corrupt)?
    } else {
        None
    };
    Ok((ver, identity))
}
