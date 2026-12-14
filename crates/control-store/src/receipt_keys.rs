//! 从控制库派生的有效请求键。只有控制库写线程发布已提交的变更。
use crate::{ControlStoreError, PersistentIdempotencyEntry, map_unavailable};
use rusqlite::{Connection, Params};
use std::{collections::HashMap, sync::RwLock};

type Key = (String, String);
type Entries = HashMap<Key, i64>;
pub(super) struct ReceiptKeys(RwLock<Entries>);

impl std::fmt::Debug for ReceiptKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReceiptKeys(..)")
    }
}

fn unavailable<T>(_: T) -> ControlStoreError {
    ControlStoreError::Unavailable("回执索引不可用".into())
}

impl ReceiptKeys {
    pub(super) fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let mut stmt =
            conn.prepare("SELECT client_id,request_id,created_at_ms FROM command_idempotency")?;
        let entries = stmt
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))?
            .collect::<rusqlite::Result<Entries>>()?;
        Ok(Self(RwLock::new(entries)))
    }

    pub(super) fn contains(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        let key = (client.to_owned(), request.to_owned());
        Ok(self
            .0
            .read()
            .map_err(unavailable)?
            .get(&key)
            .is_some_and(|created| now.saturating_sub(*created) < window))
    }

    pub(super) fn clear(&self) -> Result<(), ControlStoreError> {
        self.0.write().map_err(unavailable)?.clear();
        Ok(())
    }

    pub(super) fn publish(
        &self,
        removed: Vec<Key>,
        added: Option<&PersistentIdempotencyEntry>,
    ) -> Result<(), ControlStoreError> {
        let mut entries = self.0.write().map_err(unavailable)?;
        for key in removed {
            entries.remove(&key);
        }
        if let Some(entry) = added {
            entries.insert(
                (entry.client_id.clone(), entry.request_id.clone()),
                entry.created_at_ms,
            );
        }
        Ok(())
    }
}

// DELETE RETURNING 与容量裁剪共用数据库实际选中的键，避免另行模拟同时间戳排序。
pub(super) fn delete_keys(
    conn: &Connection,
    sql: &str,
    params: impl Params,
) -> Result<Vec<Key>, ControlStoreError> {
    let mut stmt = conn
        .prepare(&format!("{sql} RETURNING client_id,request_id"))
        .map_err(|e| map_unavailable(&e))?;
    stmt.query_map(params, |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| map_unavailable(&e))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| map_unavailable(&e))
}
