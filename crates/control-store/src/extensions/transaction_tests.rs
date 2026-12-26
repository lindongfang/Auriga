//! DREG-009 在同一条真实变更事务内制造可定位的失败。
//! SQLite `total_changes` 含已执行而最终回滚的语句，落库状态和已提交键另查。
use super::*;
use crate::{ControlStoreConfig, Receipt, ReceiptKeys, tests::Fixture};
use auriga_protocol::ExtensionKind as K;

const ID: &str = "observer";
const CLIENT: &str = "local:owner";
const KEY: &str = "remove-failed";

#[derive(Clone, Copy, Debug)]
enum Fault {
    Stale,
    AfterPolicy,
    Count,
    Receipt,
    Commit,
}

impl Fault {
    fn install(self, c: &Connection) {
        let sql=match self{
            Self::Stale=>return,
            Self::AfterPolicy=>"CREATE TRIGGER fail BEFORE DELETE ON extension_grants
              WHEN (SELECT revision FROM extension_policy WHERE id=OLD.id)=2
              BEGIN SELECT raise(ABORT,'policy updated'); END;",
            Self::Count=>"CREATE TRIGGER fail AFTER DELETE ON extension_grants
              BEGIN UPDATE extension_delivery SET attempts=-1 WHERE accepted=0 AND kind=1; END;",
            Self::Receipt=>"CREATE TRIGGER fail BEFORE INSERT ON command_idempotency
              WHEN (SELECT count(*) FROM extension_delivery WHERE accepted=0)=1
              BEGIN SELECT raise(ABORT,'receipt'); END;",
            Self::Commit=>"CREATE TABLE deferred_ref(id TEXT REFERENCES extension_policy(id) DEFERRABLE INITIALLY DEFERRED);
              CREATE TRIGGER fail AFTER INSERT ON command_idempotency
              BEGIN INSERT INTO deferred_ref VALUES('absent'); END;",
        };
        c.execute_batch(sql).unwrap();
    }

    fn expected_changes(self) -> u64 {
        // 策略 1、删除授权及级联投递各 1。重读前再改 1 行，提交前则增加回执和延迟外键各 1 行。
        match self {
            Self::Stale => 0,
            Self::AfterPolicy => 1,
            Self::Count => 4,
            Self::Receipt => 3,
            Self::Commit => 5,
        }
    }
}

fn mutation(revision: i64, initial: bool) -> Mutation {
    let mut m = tests::update(ID, revision, true);
    let Receipt::ReadOnlyExtension {
        subscriptions,
        grants,
        pending,
        failures,
        ..
    } = &mut m.receipt.receipt
    else {
        unreachable!()
    };
    subscriptions.push(K::TurnFailed);
    m.policy.grants = vec![(1, 1)];
    if initial {
        grants.push(K::TurnFailed);
        m.policy.grants.push((2, 1));
    } else {
        m.receipt.request_id = KEY.into();
        m.receipt.created_at_ms = 101;
        // 有意提供旧值。事务应在撤权及级联清理之后重新计算。
        *pending = 2;
        *failures = 5;
    }
    m
}

fn seed(c: &mut Connection, keys: &ReceiptKeys) {
    assert_eq!(change(c, &mutation(1, true), keys).unwrap(), (0, 0));
    for (event, kind, attempts, accepted) in [
        ("keep", 1, 2, false),
        ("drop", 2, 3, false),
        ("done", 1, 4, true),
    ] {
        enqueue(c, event, kind, &[(ID.into(), 1)]).unwrap();
        let item = Item {
            event: event.into(),
            kind,
            epoch: 1,
        };
        for index in 0..attempts {
            finish(c, ID, &item, false, index * 100_000).unwrap();
        }
        if accepted {
            finish(c, ID, &item, true, 500_000).unwrap();
        }
    }
    assert_eq!(
        read(c, ID).unwrap(),
        Policy {
            enabled: true,
            revision: 1,
            grants: vec![(1, 1), (2, 1)],
            pending: 2,
            failures: 5
        }
    );
}

type Snapshot = [Vec<Vec<rusqlite::types::Value>>; 5];
fn snapshot(c: &Connection) -> Snapshot {
    [
        "SELECT * FROM extension_policy ORDER BY id",
        "SELECT * FROM extension_grants ORDER BY id,kind",
        "SELECT * FROM extension_publication ORDER BY event",
        "SELECT * FROM extension_delivery ORDER BY id,event",
        "SELECT * FROM command_idempotency ORDER BY client_id,request_id",
    ]
    .map(|sql| {
        let mut q = c.prepare(sql).unwrap();
        let n = q.column_count();
        q.query_map([], |row| {
            let values = (0..n)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(values)
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    })
}

fn committed(c: &Connection, keys: &ReceiptKeys) {
    let policy = read(c, ID).unwrap();
    assert_eq!(
        policy,
        Policy {
            enabled: true,
            revision: 2,
            grants: vec![(1, 1)],
            pending: 1,
            failures: 2
        }
    );
    let (kind, version, payload): (String, i64, String) = c
        .query_row(
            "SELECT kind,receipt_version,payload FROM command_idempotency WHERE request_id=?1",
            [KEY],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(kind, "ReadOnlyExtension");
    assert_eq!(version, 1);
    assert!(
        matches!(Receipt::decode(&kind,version,&payload),Receipt::ReadOnlyExtension{revision:Some(2),pending:1,failures:2,grants,..} if grants==[K::TurnCompleted])
    );
    assert!(keys.contains(CLIENT, KEY, 101, 100).unwrap());
    assert!(keys.contains(CLIENT, "observer-1", 101, 100).unwrap());
    assert_eq!(
        snapshot(c).iter().map(Vec::len).collect::<Vec<_>>(),
        [1, 1, 3, 2, 2]
    );
}

fn exercise(c: &mut Connection, fault: Fault, disk: bool) {
    let keys = ReceiptKeys::load(c).unwrap();
    seed(c, &keys);
    fault.install(c);
    let original = snapshot(c);
    let before = c.total_changes();
    let revision = if matches!(fault, Fault::Stale) { 1 } else { 2 };
    let error = change(c, &mutation(revision, false), &keys).unwrap_err();
    assert!(matches!(error, Error::Unavailable(_)));
    let writes = c.total_changes() - before;
    eprintln!("DREG-009 disk={disk} fault={fault:?} changed_before_rollback={writes}");
    assert_eq!(writes, fault.expected_changes());
    assert!(c.is_autocommit());
    assert!(snapshot(c) == original, "transaction left changed rows");
    assert!(keys.contains(CLIENT, "observer-1", 101, 100).unwrap());
    assert!(!keys.contains(CLIENT, KEY, 101, 100).unwrap());
    if matches!(fault, Fault::Commit) {
        let count: i64 = c
            .query_row("SELECT count(*) FROM deferred_ref", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
    c.execute_batch("DROP TRIGGER IF EXISTS fail;").unwrap();
    let retry = mutation(read(c, ID).unwrap().revision + 1, false);
    assert_eq!(change(c, &retry, &keys).unwrap(), (1, 2));
    assert!(matches!(
        change(c, &retry, &keys),
        Err(Error::AlreadyExists(_))
    ));
    committed(c, &keys);
}

#[test]
fn dreg_009_policy_delivery_and_receipt_commit_together() {
    for fault in [
        Fault::Stale,
        Fault::AfterPolicy,
        Fault::Count,
        Fault::Receipt,
        Fault::Commit,
    ] {
        exercise(&mut tests::fixture(), fault, false);
        let dir = Fixture::new("extension-tx");
        let path = dir.0.join("control.db");
        SqliteControlStore::open(&path, ControlStoreConfig::default())
            .unwrap()
            .shutdown()
            .unwrap();
        {
            let mut c = Connection::open(&path).unwrap();
            c.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
            exercise(&mut c, fault, true);
        }
        let c =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        committed(&c, &ReceiptKeys::load(&c).unwrap());
    }
}
