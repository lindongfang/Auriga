//! 读扩展授权及逐接收者投递账本。所有操作复用控制库专用写线程。
use super::{
    ControlDbRequest, ControlStoreError as Error, PersistentIdempotencyEntry, SqliteControlStore,
    map_unavailable, write_idempotency,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::mpsc::SyncSender;

pub(super) const SCHEMA:&str="
CREATE TABLE extension_policy (
 id TEXT PRIMARY KEY, enabled INTEGER NOT NULL, revision INTEGER NOT NULL
);
CREATE TABLE extension_grants (
 id TEXT NOT NULL, kind INTEGER NOT NULL, epoch INTEGER NOT NULL,
 PRIMARY KEY(id,kind), FOREIGN KEY(id) REFERENCES extension_policy(id) ON DELETE CASCADE
);
CREATE TABLE extension_publication (event TEXT PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE extension_delivery (
 id TEXT NOT NULL, event TEXT NOT NULL, kind INTEGER NOT NULL, epoch INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL DEFAULT 0, accepted INTEGER NOT NULL DEFAULT 0,
 PRIMARY KEY(id,event), FOREIGN KEY(id,kind) REFERENCES extension_grants(id,kind) ON DELETE CASCADE
);
CREATE INDEX extension_due ON extension_delivery(id,accepted,due);
";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Policy {
    pub enabled: bool,
    pub revision: i64,
    pub grants: Vec<(i64, i64)>,
    pub pending: u32,
    pub failures: u32,
}
#[derive(Debug, Clone)]
pub struct Item {
    pub event: String,
    pub kind: i64,
    pub epoch: i64,
}
pub struct Mutation {
    pub id: String,
    pub policy: Policy,
    pub receipt: PersistentIdempotencyEntry,
    pub max_per_client: usize,
    pub prune_before_ms: i64,
}
type Reply<T> = SyncSender<Result<T, Error>>;
pub(super) enum Request {
    Read(String, Reply<Policy>),
    Change(Box<Mutation>, Reply<(u32, u32)>),
    Enqueue(String, i64, Vec<(String, i64)>, Reply<()>),
    Next(String, i64, Reply<Option<Item>>),
    Finish(String, Item, bool, i64, Reply<()>),
    Clear(Reply<()>),
}
impl Request {
    pub(super) fn run(self, c: &mut Connection, keys: &super::ReceiptKeys) {
        match self {
            Self::Read(id, r) => {
                let _ = r.send(read(c, &id).map_err(|e| map_unavailable(&e)));
            }
            Self::Change(m, r) => {
                let _ = r.send(change(c, &m, keys));
            }
            Self::Enqueue(event, kind, targets, r) => {
                let _ = r.send(enqueue(c, &event, kind, &targets).map_err(|e| map_unavailable(&e)));
            }
            Self::Next(id, now, r) => {
                let _ = r.send(next(c, &id, now).map_err(|e| map_unavailable(&e)));
            }
            Self::Finish(id, item, ok, now, r) => {
                let _ = r.send(finish(c, &id, &item, ok, now).map_err(|e| map_unavailable(&e)));
            }
            Self::Clear(r) => {
                let _ = r.send(clear(c, keys));
            }
        }
    }
}

fn next(c: &Connection, id: &str, now: i64) -> rusqlite::Result<Option<Item>> {
    c.query_row(
        "SELECT event,kind,epoch FROM extension_delivery
         WHERE id=?1 AND accepted=0 AND due<=?2 ORDER BY due,rowid LIMIT 1",
        params![id, now],
        |row| {
            Ok(Item {
                event: row.get(0)?,
                kind: row.get(1)?,
                epoch: row.get(2)?,
            })
        },
    )
    .optional()
}

fn finish(c: &Connection, id: &str, item: &Item, accepted: bool, now: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE extension_delivery SET accepted=?1, attempts=attempts+(1-?1),
         due=?2+1000*min(60,1<<min(6,attempts))
         WHERE id=?3 AND event=?4 AND epoch=?5 AND accepted=0",
        params![accepted, now, id, item.event, item.epoch],
    )?;
    Ok(())
}

fn clear(c: &mut Connection, keys: &super::ReceiptKeys) -> Result<(), Error> {
    let tx = c.transaction().map_err(|e| map_unavailable(&e))?;
    tx.execute_batch("DELETE FROM extension_policy; DELETE FROM extension_publication;")
        .map_err(|e| map_unavailable(&e))?;
    let removed = super::delete_keys(
        &tx,
        "DELETE FROM command_idempotency WHERE kind='ReadOnlyExtension'",
        [],
    )?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    keys.publish(removed, None)
}

fn read(c: &Connection, id: &str) -> rusqlite::Result<Policy> {
    let mut policy = c
        .query_row(
            "SELECT enabled,revision FROM extension_policy WHERE id=?1",
            [id],
            |r| {
                Ok(Policy {
                    enabled: r.get(0)?,
                    revision: r.get(1)?,
                    ..Policy::default()
                })
            },
        )
        .optional()?
        .unwrap_or_default();
    policy.grants = c
        .prepare("SELECT kind,epoch FROM extension_grants WHERE id=?1 ORDER BY kind")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    (policy.pending, policy.failures) = c.query_row(
        "SELECT min(count(*),4294967295), min(coalesce(sum(attempts),0),4294967295)
         FROM extension_delivery WHERE id=?1 AND accepted=0",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(policy)
}
fn change(
    c: &mut Connection,
    m: &Mutation,
    keys: &super::ReceiptKeys,
) -> Result<(u32, u32), Error> {
    let tx = c.transaction().map_err(|e| map_unavailable(&e))?;
    let exists = || {
        tx.query_row("SELECT EXISTS(SELECT 1 FROM command_idempotency WHERE client_id=?1 AND request_id=?2 AND created_at_ms>?3)",params![m.receipt.client_id,m.receipt.request_id,m.prune_before_ms],|r|r.get::<_,bool>(0)).map_err(|e|map_unavailable(&e))
    };
    if exists()? {
        return Err(Error::AlreadyExists("请求已经提交".into()));
    }
    let old = read(&tx, &m.id).map_err(|e| map_unavailable(&e))?;
    if old.revision.checked_add(1) != Some(m.policy.revision) {
        return Err(Error::Unavailable("授权版本冲突".into()));
    }
    tx.execute("INSERT INTO extension_policy VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled,revision=excluded.revision",params![m.id,m.policy.enabled,m.policy.revision]).map_err(|e|map_unavailable(&e))?;
    for pair in old.grants {
        if !m.policy.grants.contains(&pair) {
            tx.execute(
                "DELETE FROM extension_grants WHERE id=?1 AND kind=?2",
                params![m.id, pair.0],
            )
            .map_err(|e| map_unavailable(&e))?;
        }
    }
    for (kind, epoch) in &m.policy.grants {
        tx.execute(
            "INSERT INTO extension_grants VALUES(?1,?2,?3) ON CONFLICT(id,kind) DO NOTHING",
            params![m.id, kind, epoch],
        )
        .map_err(|e| map_unavailable(&e))?;
    }
    let current = read(&tx, &m.id).map_err(|e| map_unavailable(&e))?;
    let mut receipt = m.receipt.clone();
    let crate::Receipt::ReadOnlyExtension {
        extension_id,
        revision,
        pending,
        failures,
        ..
    } = &mut receipt.receipt
    else {
        return Err(Error::InvalidInput("扩展回执类别错误".into()));
    };
    if *extension_id != m.id || *revision != Some(current.revision) {
        return Err(Error::InvalidInput("扩展回执修订冲突".into()));
    }
    *pending = current.pending;
    *failures = current.failures;
    let (removed, inserted) =
        write_idempotency(&tx, &receipt, m.max_per_client, m.prune_before_ms)?;
    if !exists()? {
        return Err(Error::Unavailable("无法保留操作回执".into()));
    }
    tx.commit().map_err(|e| map_unavailable(&e))?;
    keys.publish(removed, inserted.then_some(&receipt))?;
    Ok((current.pending, current.failures))
}
fn enqueue(
    c: &mut Connection,
    event: &str,
    kind: i64,
    targets: &[(String, i64)],
) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    // 只有首次发布能决定受众。撤权会删除明细，但不能让重复发布扩大原接收范围。
    if tx.execute(
        "INSERT INTO extension_publication(event) VALUES(?1) ON CONFLICT DO NOTHING",
        [event],
    )? == 0
    {
        return Ok(());
    }
    for (id, epoch) in targets {
        tx.execute(
            "INSERT INTO extension_delivery(id,event,kind,epoch)
 SELECT g.id,?1,g.kind,g.epoch FROM extension_grants g JOIN extension_policy p USING(id)
 WHERE g.id=?2 AND g.kind=?3 AND g.epoch=?4 AND p.enabled=1
 ON CONFLICT(id,event) DO NOTHING",
            params![event, id, kind, epoch],
        )?;
    }
    tx.commit()
}
impl SqliteControlStore {
    /// # Errors
    /// 控制库不可读时失败。
    pub fn extension_policy(&self, id: String) -> Result<Policy, Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Read(id, r)))
    }
    /// # Errors
    /// 世代冲突、幂等冲突或控制库写入失败时回滚。
    pub fn change_extension(&self, m: Mutation) -> Result<(u32, u32), Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Change(Box::new(m), r)))
    }
    /// # Errors
    /// 事务失败时不承诺交付。
    pub fn publish_extension(
        &self,
        event: String,
        kind: i64,
        targets: Vec<(String, i64)>,
    ) -> Result<(), Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Enqueue(event, kind, targets, r)))
    }
    /// # Errors
    /// 取件失败时保留待发记录。
    pub fn next_extension(&self, id: String, now: i64) -> Result<Option<Item>, Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Next(id, now, r)))
    }
    /// # Errors
    /// 确认写入失败时保留待发记录。
    pub fn finish_extension(
        &self,
        id: String,
        item: Item,
        ok: bool,
        now: i64,
    ) -> Result<(), Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Finish(id, item, ok, now, r)))
    }
    /// # Errors
    /// 暂存库清理失败时调用方必须停止恢复。
    pub fn clear_extensions_for_restore(&self) -> Result<(), Error> {
        self.send_req(|r| ControlDbRequest::Extension(Request::Clear(r)))
    }
}

#[cfg(test)]
mod transaction_tests;

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn update(id: &str, revision: i64, authorized: bool) -> Mutation {
        Mutation {
            id: id.into(),
            policy: Policy {
                enabled: true,
                revision,
                grants: if authorized {
                    vec![(1, revision)]
                } else {
                    vec![]
                },
                ..Policy::default()
            },
            receipt: PersistentIdempotencyEntry {
                client_id: "local:owner".into(),
                request_id: format!("{id}-{revision}"),
                fingerprint: "fp".into(),
                receipt: crate::Receipt::ReadOnlyExtension {
                    extension_id: id.into(),
                    revision: Some(revision),
                    version: "1".into(),
                    subscriptions: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                    enabled: true,
                    grants: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                    pending: 0,
                    failures: 0,
                    received: 0,
                    enqueue_errors: 0,
                },
                created_at_ms: 100,
            },
            max_per_client: 512,
            prune_before_ms: 0,
        }
    }
    pub(super) fn fixture() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE command_idempotency(client_id TEXT,request_id TEXT,fingerprint TEXT,kind TEXT,receipt_version INTEGER,payload TEXT,created_at_ms INTEGER,PRIMARY KEY(client_id,request_id));").unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c
    }
    #[test]
    fn roext_004_012_rollback_does_not_lose_pending_or_publish_partially() {
        let mut c = fixture();
        let keys = crate::ReceiptKeys::load(&c).unwrap();
        change(&mut c, &update("a", 1, true), &keys).unwrap();
        change(&mut c, &update("b", 1, true), &keys).unwrap();
        let targets = [("a".into(), 1), ("b".into(), 1)];
        enqueue(&mut c, "first", 1, &targets).unwrap();
        c.execute_batch("CREATE TRIGGER fault BEFORE INSERT ON command_idempotency BEGIN SELECT RAISE(ABORT,'fault');END;
CREATE TRIGGER full_disk BEFORE INSERT ON extension_delivery WHEN NEW.id='b' BEGIN SELECT RAISE(ABORT,'fault');END;").unwrap();
        assert!(change(&mut c, &update("a", 2, false), &keys).is_err());
        assert!(keys.contains("local:owner", "a-1", 101, 100).unwrap());
        assert!(!keys.contains("local:owner", "a-2", 101, 100).unwrap());
        assert!(enqueue(&mut c, "second", 1, &targets).is_err());
        let state = read(&c, "a").unwrap();
        assert_eq!(state.revision, 1);
        assert_eq!(state.grants, vec![(1, 1)]);
        assert_eq!(state.pending, 1);
        c.execute_batch("DROP TRIGGER full_disk").unwrap();
        enqueue(&mut c, "second", 1, &targets).unwrap();
        assert_eq!(read(&c, "a").unwrap().pending, 2);
    }
    #[test]
    fn cstr_013_receipt_failure_rolls_back_policy() {
        let mut c = fixture();
        let keys = crate::ReceiptKeys::load(&c).unwrap();
        c.execute_batch("CREATE TRIGGER reject_receipt BEFORE INSERT ON command_idempotency BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
        assert!(change(&mut c, &update("a", 1, true), &keys).is_err());
        assert_eq!(read(&c, "a").unwrap(), Policy::default());
        c.execute_batch("DROP TRIGGER reject_receipt;").unwrap();
        change(&mut c, &update("a", 1, true), &keys).unwrap();
        let raw: String = c
            .query_row("SELECT payload FROM command_idempotency", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(matches!(
            crate::Receipt::decode("ReadOnlyExtension", 1, &raw),
            crate::Receipt::ReadOnlyExtension {
                revision: Some(1),
                pending: 0,
                failures: 0,
                ..
            }
        ));
    }
    #[test]
    fn cleared_extension_keys_are_reusable() {
        let mut c = fixture();
        let keys = crate::ReceiptKeys::load(&c).unwrap();
        change(&mut c, &update("a", 1, true), &keys).unwrap();
        clear(&mut c, &keys).unwrap();
        assert!(!keys.contains("local:owner", "a-1", 101, 100).unwrap());
    }
    #[test]
    fn roext_005_007_014_snapshot_cannot_expand_on_grant_or_duplicate() {
        let mut c = fixture();
        let keys = crate::ReceiptKeys::load(&c).unwrap();
        for id in ["a", "b", "c"] {
            change(&mut c, &update(id, 1, true), &keys).unwrap();
        }
        let frozen = [("b".into(), 1), ("c".into(), 1)];
        change(&mut c, &update("b", 2, false), &keys).unwrap();
        change(&mut c, &update("b", 3, true), &keys).unwrap();
        enqueue(&mut c, "old", 1, &frozen).unwrap();
        let all = [("a".into(), 1), ("b".into(), 3), ("c".into(), 1)];
        enqueue(&mut c, "old", 1, &all).unwrap();
        enqueue(&mut c, "fresh", 1, &all).unwrap();
        assert_eq!(read(&c, "a").unwrap().pending, 1);
        assert_eq!(read(&c, "b").unwrap().pending, 1);
        assert_eq!(read(&c, "c").unwrap().pending, 2);
        change(&mut c, &update("c", 2, false), &keys).unwrap();
        assert!(keys.contains("local:owner", "c-2", 101, 100).unwrap());
        assert_eq!(read(&c, "c").unwrap().pending, 0);
        assert_eq!(read(&c, "a").unwrap().pending, 1);
    }
}
