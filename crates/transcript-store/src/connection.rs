//! 只在连接 SQLite 时转换本库的文件路径。数据库、日志和共享内存沿用同一个目录。
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub(super) fn reader(path: &Path) -> rusqlite::Result<Connection> {
    open(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

pub(super) fn writer(path: &Path) -> rusqlite::Result<Connection> {
    open(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

fn open(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    #[cfg(windows)]
    if let Some(extended) = extended_path(path)? {
        return Connection::open_with_flags_and_vfs(extended, flags, c"win32-longpath");
    }
    Connection::open_with_flags(path, flags)
}

#[cfg(windows)]
fn extended_path(path: &Path) -> rusqlite::Result<Option<std::path::PathBuf>> {
    let raw = path.as_os_str();
    if raw.is_empty() || raw == ":memory:" {
        return Ok(None);
    }
    let invalid = || rusqlite::Error::InvalidPath(std::path::PathBuf::new());
    // Path::file_name 会忽略结尾的分隔符或 "."，不能将无效输入改写为可创建的文件。
    let file = path.file_name().ok_or_else(invalid)?;
    if !raw.as_encoded_bytes().ends_with(file.as_encoded_bytes()) {
        return Err(invalid());
    }
    // 首次建库也可能使用 -journal。相对名还需计入当前目录，不能据原串长度走短路径。
    if path.is_absolute() && raw.len() + "-journal".len() < 260 {
        return Ok(None);
    }
    // 默认 VFS 另有 UTF-8 字节上限。只规范化已存在的父目录，首次打开时文件可不存在。
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let dir = std::fs::canonicalize(parent).map_err(|_| invalid())?;
    Ok(Some(dir.join(file)))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn npkg_005_temporary_names_keep_sqlite_semantics() {
        for name in ["", ":memory:"] {
            let path = Path::new(name);
            assert!(extended_path(path).unwrap().is_none());
            let db = writer(path).expect("temporary database");
            db.execute_batch("CREATE TABLE only_here(id INTEGER)")
                .expect("write");
            let file: String = db
                .query_row("PRAGMA database_list", [], |row| row.get(2))
                .unwrap();
            assert!(file.is_empty());
        }
    }
}
