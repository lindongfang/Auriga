//! DREG-009 同一所有者通过节点协商变更、重放，分别核实历史确认与现行授权。
use super::*;
use auriga_protocol::ExtensionStatus;
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const FAILED: Option<K> = Some(K::TurnFailed);

struct Saved {
    key: &'static str,
    op: Op,
    kind: Option<K>,
    status: ExtensionStatus,
    revision: i64,
    time: i64,
}

fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn ledger(db: &Connection) -> (i64, u32, u32) {
    db.query_row(
        "SELECT p.revision,count(d.event),coalesce(sum(d.attempts),0)
        FROM extension_policy p LEFT JOIN extension_delivery d ON d.id=p.id AND d.accepted=0
        WHERE p.id=?1 GROUP BY p.revision",
        [ID],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .unwrap()
}

impl Saved {
    fn verify(&self, db: &Connection, o: &Owner) -> i64 {
        let (hash,kind,version,raw,time):(String,String,i64,String,i64)=db.query_row(
            "SELECT fingerprint,kind,receipt_version,payload,created_at_ms FROM command_idempotency WHERE client_id='local:owner' AND request_id=?1",
            [self.key],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
        let command = o.op(ID, self.op, self.kind);
        assert_eq!(
            hash,
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&command).unwrap())
            )
        );
        assert_eq!(kind, "ReadOnlyExtension");
        assert_eq!(version, 1);
        let grants = self
            .status
            .grants
            .iter()
            .map(|k| match k {
                K::TurnCompleted => "turn_completed",
                K::TurnFailed => "turn_failed",
                _ => panic!("unexpected grant"),
            })
            .collect::<Vec<_>>();
        let expected = json!({"ReadOnlyExtension":{"extension_id":ID,"version":"1.0.0",
            "subscriptions":["turn_completed","turn_failed","approval_pending"],
            "enabled":self.status.enabled,"grants":grants,"pending":self.status.pending,
            "failures":self.status.failures,"received":self.status.received,
            "enqueue_errors":0,"revision":self.revision}});
        let row: Value = serde_json::from_str(&raw).unwrap();
        assert!(
            row.eq(&expected),
            "unexpected extension receipt {}",
            self.key
        );
        time
    }

    async fn replay(&self, o: &mut Owner, db: &Connection) {
        let result = o.change(self.key, ID, self.op, self.kind).await;
        assert_eq!(result, self.status);
        assert_eq!(self.verify(db, o), self.time);
    }
}

struct Session<'a> {
    root: &'a TempTestDir,
    host: &'a HeadlessHost,
    pair: &'a Pair,
    o: Owner,
}
impl Session<'_> {
    async fn commit(
        &mut self,
        key: &'static str,
        op: Op,
        kind: Option<K>,
        revision: i64,
        counts: (u32, u32, u32),
    ) -> Saved {
        let start = now();
        let status = self.o.change(key, ID, op, kind).await;
        let end = now();
        let (pending, failures, received) = counts;
        assert_eq!((status.pending, status.failures, status.received), counts);
        assert_eq!(status.enabled, op != Op::Disable);
        assert_eq!(status.enqueue_errors, 0);
        assert_eq!(self.pair.sink.count.load(Ordering::SeqCst), received);
        let db = backup(self.root, self.host, key);
        assert_eq!(ledger(&db), (revision, pending, failures));
        let mut saved = Saved {
            key,
            op,
            kind,
            status,
            revision,
            time: 0,
        };
        saved.time = saved.verify(&db, &self.o);
        assert!((start..=end).contains(&saved.time));
        eprintln!(
            "DREG-009 key={key} revision={revision} pending={pending} failures={failures} received={received} raw_fields=true time={}",
            saved.time
        );
        saved
    }

    async fn backlog(&mut self, bus: &Broadcast) -> tokio::sync::oneshot::Sender<Receipt> {
        let held = self.pair.sink.hold();
        Publisher::default().publish(bus, "session", stamp(1), K::TurnFailed);
        until(|| self.pair.sink.events().len() == 1).await;
        let blocked = self.pair.sink.hold();
        held.send(Receipt::Retry).unwrap();
        until(|| self.pair.sink.events().len() == 2).await;
        let failed = self.pair.sink.events();
        assert!(failed[0] == failed[1] && failed[0].kind == Kind::TurnFailed);
        blocked
    }

    async fn rollback(&mut self, bus: &Broadcast) {
        let token = bus.admission(ID, K::TurnFailed, 2).unwrap();
        let before = self.o.status(ID).await;
        denied(
            &mut self.o,
            "reject",
            ID,
            Op::Revoke,
            FAILED,
            Error::InternalUnavailable,
        )
        .await;
        assert_eq!(self.o.status(ID).await, before);
        assert!(!token.is_cancelled());
        let db = backup(self.root, self.host, "rejected");
        assert_eq!(ledger(&db), (3, 2, 1));
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM command_idempotency WHERE request_id='reject'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}

fn inject(root: &TempTestDir) {
    use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
    std::fs::create_dir_all(root.sub("data")).unwrap();
    let path = root.sub("data").join("control.db");
    SqliteControlStore::open(&path, ControlStoreConfig::default())
        .unwrap()
        .shutdown()
        .unwrap();
    Connection::open(path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_one BEFORE INSERT ON command_idempotency
     WHEN NEW.request_id='reject' BEGIN SELECT RAISE(ABORT,'fixture'); END;",
        )
        .unwrap();
}

async fn change_policy(root: &TempTestDir) -> (Vec<Saved>, Event) {
    inject(root);
    let pair = Pair::new(First::Factory);
    let host = pair.start(root).await;
    let bus = pair.bus.get().unwrap().upgrade().unwrap();
    let mut s = Session {
        root,
        host: &host,
        pair: &pair,
        o: owner(&host, true).await,
    };
    enable(&mut s.o, PEER).await;
    let mut records = vec![
        s.commit("on", Op::Enable, None, 1, (0, 0, 0)).await,
        s.commit("failed", Op::Grant, FAILED, 2, (0, 0, 0)).await,
    ];
    let held = s.backlog(&bus).await;
    let grant = s.commit("K", Op::Grant, COMPLETED, 3, (1, 1, 2)).await;
    assert_eq!(grant.status.grants, [K::TurnFailed, K::TurnCompleted]);
    records.push(grant);
    let token = bus.admission(ID, K::TurnCompleted, 3).unwrap();
    Publisher::default().publish(&bus, "session", stamp(2), K::TurnCompleted);
    s.o.wait(PEER, 1).await;
    let original = pair.peer.events().remove(0);
    assert_eq!(s.o.status(ID).await.pending, 2);
    s.rollback(&bus).await;
    assert!(!held.is_closed() && !token.is_cancelled());
    let cut = s.commit("cut", Op::Revoke, COMPLETED, 4, (1, 1, 2)).await;
    assert_eq!(cut.status.grants, [K::TurnFailed]);
    assert!(!held.is_closed() && token.is_cancelled());
    records.push(cut);
    s.o.change("inspect", ID, Op::Status, None).await;
    denied(
        &mut s.o,
        "inspect",
        ID,
        Op::Disable,
        None,
        Error::InvalidRequest,
    )
    .await;
    denied(&mut s.o, "K", ID, Op::Status, None, Error::InvalidRequest).await;
    assert_eq!(ledger(&backup(root, &host, "before-stop")), (4, 1, 1));
    drop((s, bus));
    host.shutdown().await;
    assert!(held.is_closed());
    let path = root.sub("data").join("control.db");
    Connection::open(path)
        .unwrap()
        .execute_batch("DROP TRIGGER reject_one")
        .unwrap();
    (records, original)
}

async fn eviction(s: &mut Session<'_>, bus: &Broadcast, original: &Event) {
    use auriga_node::test_support::ControlStore;
    s.o.change("again", ID, Op::Enable, None).await;
    for i in 1..=512 {
        let result =
            s.o.change(&format!("fill-{i}"), ID, Op::Grant, COMPLETED)
                .await;
        assert_eq!(result.grants, [K::TurnCompleted]);
    }
    let db = backup(s.root, s.host, "evicted");
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_idempotency WHERE client_id='local:owner'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        512
    );
    assert!(
        !s.host
            .control_store()
            .has_persistent_key("local:owner", "K", now(), 86_400_000)
            .unwrap()
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_idempotency WHERE request_id='K'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(accepted(&db, ID, original), None);
    assert_eq!(accepted(&db, PEER, original), Some(true));
    // 新游标绕开原发布者的进程内去重，让相同序号确实到达存储层。
    let publisher = Publisher::default();
    publisher.publish(bus, "session", stamp(2), K::TurnCompleted);
    publisher.publish(bus, "session", stamp(4), K::TurnCompleted);
    s.o.wait(ID, 2).await;
    s.o.wait(PEER, 2).await;
    let db = backup(s.root, s.host, "published");
    assert_eq!(accepted(&db, ID, original), None);
    let a = s.pair.sink.events();
    let b = s.pair.peer.events();
    assert!(a[0].kind == Kind::TurnFailed && a[1] == b[1] && a[1] != *original && a[1] != b[0]);
    assert_eq!(accepted(&db, ID, &a[1]), Some(true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dreg_009_replay_returns_prior_counts_without_reviving_grants() {
    let root = TempTestDir::new("tx-ledger");
    let (records, original) = change_policy(&root).await;
    let pair = Pair::new(First::Subscriber);
    let host = pair.start(&root).await;
    let bus = pair.bus.get().unwrap().upgrade().unwrap();
    let mut s = Session {
        root: &root,
        host: &host,
        pair: &pair,
        o: owner(&host, true).await,
    };
    s.o.wait(ID, 1).await;
    let current = s.o.status(ID).await;
    assert_eq!(current.grants, [K::TurnFailed]);
    assert_eq!(current.failures, 0);
    let db = backup(&root, &host, "first-replay");
    for rec in &records {
        rec.replay(&mut s.o, &db).await;
    }
    denied(&mut s.o, "K", ID, Op::Grant, FAILED, Error::InvalidRequest).await;
    assert_eq!(s.o.status(ID).await, current);
    assert!(bus.admission(ID, K::TurnCompleted, 3).is_none());
    Publisher::default().publish(&bus, "session", stamp(3), K::TurnCompleted);
    s.o.wait(PEER, 1).await;
    assert_eq!(s.o.status(ID).await, current);
    let retry = s.commit("reject", Op::Revoke, FAILED, 5, (0, 0, 1)).await;
    let off = s.commit("off", Op::Disable, None, 6, (0, 0, 1)).await;
    let db = backup(&root, &host, "after-replay");
    for rec in records.iter().chain([&retry, &off]) {
        rec.replay(&mut s.o, &db).await;
    }
    assert_eq!(s.o.status(ID).await, off.status);
    assert_eq!(ledger(&db), (6, 0, 0));
    eviction(&mut s, &bus, &original).await;
    drop((s, bus));
    host.shutdown().await;
}
