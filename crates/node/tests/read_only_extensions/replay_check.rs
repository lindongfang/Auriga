//! 每次应答前后都取新副本。比较持久化原值，禁止将敏感载荷带入失败输出。
use super::*;
use rusqlite::types::Value as Cell;

type Rows = Vec<Vec<Cell>>;

fn rows(db: &Connection, query: &str) -> Rows {
    let mut stmt = db.prepare(query).unwrap();
    let columns = stmt.column_count();
    stmt.query_map([], |r| (0..columns).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[derive(Clone, PartialEq)]
struct Stored {
    policies: Rows,
    grants: Rows,
    publications: Rows,
    deliveries: Rows,
    receipts: Rows,
}

impl Stored {
    fn read(db: &Connection) -> Self {
        Self {
            policies: rows(
                db,
                "SELECT id, enabled, revision FROM extension_policy ORDER BY id",
            ),
            grants: rows(
                db,
                "SELECT id, kind, epoch FROM extension_grants ORDER BY id, kind",
            ),
            publications: rows(db, "SELECT event FROM extension_publication ORDER BY event"),
            deliveries: rows(
                db,
                "SELECT id, event, kind, epoch, attempts, due, accepted FROM extension_delivery ORDER BY id, event",
            ),
            receipts: rows(
                db,
                "SELECT client_id, request_id, fingerprint, kind, receipt_version, payload, created_at_ms FROM command_idempotency ORDER BY client_id, request_id",
            ),
        }
    }

    fn controls(&self) {
        let target = Cell::Text(ID.into());
        let mut changed = self.clone();
        let last = changed
            .receipts
            .iter_mut()
            .find(|row| row[1] == Cell::Text("off".into()))
            .unwrap();
        let Cell::Integer(time) = &mut last[6] else {
            panic!("missing timestamp")
        };
        *time += 1;
        assert!(changed != *self);
        let mut changed = self.clone();
        changed
            .policies
            .iter_mut()
            .find(|row| row[0] == target)
            .unwrap()[2] = Cell::Integer(7);
        assert!(changed != *self);
        let mut changed = self.clone();
        changed
            .grants
            .push(vec![target, Cell::Integer(1), Cell::Integer(3)]);
        assert!(changed != *self);
        let mut changed = self.clone();
        changed.deliveries[0][6] = Cell::Integer(0);
        assert!(changed != *self);
    }
}

pub(super) struct Access<'a> {
    bus: &'a Broadcast,
    completed: CancellationToken,
    failed: CancellationToken,
    peer: CancellationToken,
}

impl<'a> Access<'a> {
    pub(super) fn new(bus: &'a Broadcast, completed: CancellationToken) -> Self {
        assert!(completed.is_cancelled());
        Self {
            bus,
            completed,
            failed: bus.admission(ID, K::TurnFailed, 2).unwrap(),
            peer: bus.admission(PEER, K::TurnCompleted, 2).unwrap(),
        }
    }

    fn matches(&self, enabled: bool, completion_admitted: bool) -> bool {
        self.completed.is_cancelled()
            && !completion_admitted
            && self.failed.is_cancelled() != enabled
            && self.bus.admission(ID, K::TurnFailed, 2).is_some() == enabled
            && !self.peer.is_cancelled()
            && self.bus.admission(PEER, K::TurnCompleted, 2).is_some()
    }

    async fn check(
        &self,
        s: &mut Session<'_>,
        current: &ExtensionStatus,
        witness: &ExtensionStatus,
    ) {
        assert_eq!(&s.o.status(ID).await, current);
        let completion_admitted = self.bus.admission(ID, K::TurnCompleted, 3).is_some();
        assert!(self.matches(current.enabled, completion_admitted));
        assert_eq!(&s.o.status(PEER).await, witness);
        for (sink, expected) in [(&s.pair.sink, current), (&s.pair.peer, witness)] {
            assert_eq!(sink.count.load(Ordering::SeqCst), expected.received);
            assert_eq!(sink.events().len(), expected.received as usize);
            assert_eq!(sink.active.load(Ordering::SeqCst), 0);
        }
    }

    pub(super) async fn group(
        &self,
        s: &mut Session<'_>,
        records: &[Saved],
        current: &ExtensionStatus,
    ) {
        let (revision, peer_count) = if current.enabled { (4, 0) } else { (6, 1) };
        s.o.wait(ID, 1).await;
        s.o.wait(PEER, peer_count).await;
        let witness = s.o.status(PEER).await;
        assert!(witness.enabled && witness.grants == [K::TurnCompleted]);
        for saved in records {
            self.check(s, current, &witness).await;
            let tag = format!("replay-{revision}-{}", saved.key);
            let before = backup(s.root, s.host, &format!("{tag}-before"));
            let expected = Stored::read(&before);
            assert_eq!(ledger(&before), (revision, 0, 0));
            assert_eq!(saved.verify(&before, &s.o), saved.time);
            let historical = s.o.change(saved.key, ID, saved.op, saved.kind).await;
            assert_eq!(historical, saved.status);
            self.check(s, current, &witness).await;
            let after = backup(s.root, s.host, &format!("{tag}-after"));
            let actual = Stored::read(&after);
            assert!(actual == expected, "storage changed on {tag}");
            assert_eq!(saved.verify(&after, &s.o), saved.time);
            if saved.key == "K" {
                assert!(historical.grants.contains(&K::TurnCompleted));
                assert!(
                    !self.matches(current.enabled, true),
                    "restored admission not detected"
                );
            }
            if saved.key == "off" {
                actual.controls();
            }
            eprintln!(
                "DREG-009 {tag} receipts={} deliveries={} revision_unchanged=true admitted_completed=false",
                actual.receipts.len(),
                actual.deliveries.len()
            );
        }
    }
}
