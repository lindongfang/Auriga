//! 在驱动已接受下一轮输入后分别诱发超时、重试、撤权和停用。
use super::*;
use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cut {
    Timeout,
    Retry,
    Revoke,
    Disable,
}

fn row(db: &rusqlite::Connection, event: &str) -> Option<(i64, u32, i64, bool)> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT epoch,attempts,due,accepted FROM extension_delivery WHERE id=?1 AND event=?2",
        [ID, event],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
    .unwrap()
}

fn check_running(pair: &Pair, sid: &str) {
    assert!(!sid.is_empty());
    let c = pair.driver.calls();
    assert!(
        c.inputs.eq(&["first", "backlog", "running"]),
        "unexpected driver input sequence"
    );
    assert_eq!(
        (
            c.creates,
            c.opens,
            c.completed,
            c.cancelled,
            c.shutdowns,
            c.released
        ),
        (1, 1, 2, 0, 0, 0)
    );
}

async fn park(pair: &Pair, o: &mut Owner, root: &TempTestDir) -> String {
    let sid = o.prompt_via(root, "a", "first", ID).await;
    o.state(&sid, false, 0).await;
    o.wait(PEER, 1).await;
    until(|| pair.sink.active.load(Ordering::SeqCst) == 1).await;
    o.submit(&sid, "backlog", "backlog").await;
    o.state(&sid, false, 0).await;
    o.wait(PEER, 2).await;
    pair.driver.pause_next();
    o.submit(&sid, "running", "running").await;
    until(|| pair.driver.paused()).await;
    o.state(&sid, true, 0).await;
    check_running(pair, &sid);
    assert_eq!(o.status(ID).await.pending, 2);
    assert_eq!(pair.sink.events().len(), 1);
    assert_eq!(pair.peer.events().len(), 2);
    sid
}

const DEADLINE: Duration = Duration::from_secs(5);
const TOLERANCE: Duration = Duration::from_millis(400);

fn expired_on_time(start: Instant, released: Instant) -> bool {
    released.duration_since(start).abs_diff(DEADLINE) <= TOLERANCE
}

#[test]
fn dreg_004_timeout_excludes_backoff_and_rejects_late_reclamation() {
    let start = Instant::now();
    let early = start + Duration::from_secs(4);
    let reentry = early + Duration::from_secs(1);
    assert_eq!(reentry.duration_since(start), DEADLINE);
    assert!(!expired_on_time(start, early));
    assert!(!expired_on_time(start, start + Duration::from_secs(6)));
    assert!(expired_on_time(start, start + DEADLINE));
}

async fn observe_timeout(pair: &Pair, held: &tokio::sync::oneshot::Sender<Receipt>) {
    let sink = &pair.sink;
    let (start, _) = sink.timing(0);
    tokio::time::sleep_until((start + Duration::from_millis(4300)).into()).await;
    assert!(!held.is_closed());
    assert!(sink.timing(0).1.is_none());
    assert_eq!(sink.returned.load(Ordering::SeqCst), 0);
    assert_eq!(sink.active.load(Ordering::SeqCst), 1);
    assert_eq!(sink.events().len(), 1);
    let before = start.elapsed();
    assert!(
        before < DEADLINE.checked_sub(TOLERANCE).unwrap(),
        "inconclusive pre-deadline sample"
    );
    until(|| held.is_closed() && sink.timing(0).1.is_some()).await;
    let after = start.elapsed();
    let released = sink.timing(0).1.unwrap();
    eprintln!(
        "DREG-004 {:?} before_ms={} released_ms={} after_ms={} tolerance_ms={}",
        pair.first,
        before.as_millis(),
        released.duration_since(start).as_millis(),
        after.as_millis(),
        TOLERANCE.as_millis()
    );
    assert!(expired_on_time(start, released), "outside receive timeout");
    assert!(
        after <= DEADLINE + TOLERANCE,
        "inconclusive post-deadline sample"
    );
}

async fn disrupt(
    cut: Cut,
    pair: &Pair,
    o: &mut Owner,
    root: &TempTestDir,
    held: tokio::sync::oneshot::Sender<Receipt>,
) -> u32 {
    match cut {
        Cut::Timeout | Cut::Retry => {
            if cut == Cut::Retry {
                held.send(Receipt::Retry).unwrap();
            } else {
                observe_timeout(pair, &held).await;
                assert!(held.send(Receipt::Accepted).is_err());
            }
            o.wait(ID, 3).await;
            let events = pair.sink.events();
            let witness = pair.peer.events();
            assert!(
                witness[0].id.ne(&witness[1].id),
                "missing independent event"
            );
            assert!(
                events.eq(&[witness[0].clone(), witness[1].clone(), witness[0].clone()]),
                "unexpected event identity or order"
            );
            let (start, released) = pair.sink.timing(0);
            let (reentry, _) = pair.sink.timing(2);
            let gap = reentry.checked_duration_since(released.unwrap()).unwrap();
            eprintln!(
                "DREG-004 {:?} {cut:?} reentry_ms={} after_release_ms={}",
                pair.first,
                reentry.duration_since(start).as_millis(),
                gap.as_millis()
            );
            assert_eq!(
                pair.sink.returned.load(Ordering::SeqCst),
                if cut == Cut::Timeout { 2 } else { 3 }
            );
            3
        }
        Cut::Revoke | Cut::Disable => {
            let single = cut == Cut::Revoke;
            let status = if single {
                o.change("cut", ID, Op::Revoke, COMPLETED).await
            } else {
                o.change("disable", ID, Op::Disable, None).await
            };
            assert_eq!(status.enabled, single);
            assert_eq!(status.pending + status.failures, 0);
            assert_eq!(
                status.grants,
                if single { vec![K::TurnFailed] } else { vec![] }
            );
            until(|| held.is_closed() && pair.sink.active.load(Ordering::SeqCst) == 0).await;
            assert!(held.send(Receipt::Accepted).is_err());
            assert_eq!(pair.sink.returned.load(Ordering::SeqCst), 0);
            let failed = o.prompt_via(root, "other", "[FAIL_RUN]", "mock").await;
            o.state(&failed, false, 0).await;
            let count = 1 + u32::from(single);
            o.wait(ID, count).await;
            if single {
                assert_eq!(pair.sink.events()[1].kind, Kind::TurnFailed);
            }
            count
        }
    }
}

async fn exercise(first: First, cut: Cut) {
    let root = TempTestDir::new("dreg-active");
    let pair = Pair::new(first);
    let host = pair.start(&root).await;
    let mut o = owner(&host, true).await;
    for id in [ID, PEER] {
        enable(&mut o, id).await;
    }
    o.change("also", ID, Op::Grant, Some(K::TurnFailed)).await;
    let held = pair.sink.hold();
    let sid = park(&pair, &mut o, &root).await;
    let old = pair.peer.events();
    let before = backup(&root, &host, "before");
    let epoch = row(&before, &old[0].id).unwrap().0;
    for e in &old {
        assert_eq!(accepted(&before, PEER, e), Some(true));
        assert_eq!(row(&before, &e.id), Some((epoch, 0, 0, false)));
    }
    let count = disrupt(cut, &pair, &mut o, &root, held).await;
    check_running(&pair, &sid);
    o.state(&sid, true, 0).await;
    o.wait(PEER, 2).await;
    pair.driver.proceed().await;
    o.state(&sid, false, 0).await;
    o.wait(PEER, 3).await;
    let retained = matches!(cut, Cut::Timeout | Cut::Retry);
    let count = count + u32::from(retained);
    o.wait(ID, count).await;
    if !retained {
        if cut == Cut::Disable {
            assert!(
                o.change("restart", ID, Op::Enable, None)
                    .await
                    .grants
                    .is_empty()
            );
        }
        o.change("renew", ID, Op::Grant, COMPLETED).await;
        o.wait(ID, count).await;
    }
    o.submit(&sid, "fresh", "fresh").await;
    o.state(&sid, false, 0).await;
    o.wait(ID, count + 1).await;
    o.wait(PEER, 4).await;
    let all = pair.peer.events();
    assert_eq!(all.len(), 4);
    assert_eq!(all.iter().map(|e| &e.id).collect::<BTreeSet<_>>().len(), 4);
    let after = backup(&root, &host, "after");
    for (i, e) in all.iter().enumerate() {
        assert_eq!(accepted(&after, PEER, e), Some(true));
        let r = row(&after, &e.id);
        if retained || i == 3 {
            let (current, attempts, due, accepted) = r.unwrap();
            assert_eq!(attempts, u32::from(i == 0));
            assert!(accepted && due > 0);
            assert!(if retained {
                current == epoch
            } else {
                current > epoch
            });
        } else {
            assert!(r.is_none());
        }
    }
    assert_eq!(pair.sink.peak.load(Ordering::SeqCst), 1);
    assert!(
        pair.sink.events().last().eq(&all.last()),
        "unexpected event identity or order"
    );
    host.shutdown().await;
    let c = pair.driver.calls();
    assert!(
        c.inputs.eq(&["first", "backlog", "running", "fresh"]),
        "unexpected driver input sequence"
    );
    assert_eq!(
        (
            c.creates,
            c.opens,
            c.completed,
            c.cancelled,
            c.probes,
            c.shutdowns,
            c.released
        ),
        (1, 1, 4, 0, 0, 1, 1)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_004_live_turn_remains_bound_through_receiver_changes() {
    for first in ORDERS {
        for cut in [Cut::Retry, Cut::Revoke, Cut::Disable, Cut::Timeout] {
            exercise(first, cut).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_004_resolved_approval_is_retried_only_for_its_original_audience() {
    for order in ORDERS {
        resolved_approval(order).await;
    }
}

async fn resolved_approval(order: First) {
    let root = TempTestDir::new("dreg-pending");
    let pair = Pair::new(order);
    let host = pair.start(&root).await;
    let mut o = owner(&host, true).await;
    enable(&mut o, PEER).await;
    for id in [ID, "offline"] {
        o.change(&format!("on-{id}"), id, Op::Enable, None).await;
        o.change(
            &format!("pending-{id}"),
            id,
            Op::Grant,
            Some(K::ApprovalPending),
        )
        .await;
    }
    let held = pair.sink.hold();
    let (c, sid, approval) = authorization::pending(&root, &host, &mut o, "pending").await;
    until(|| pair.sink.active.load(Ordering::SeqCst) == 1).await;
    let first = pair.sink.events()[0].clone();
    assert_eq!(first.kind, Kind::ApprovalPending);
    let db = backup(&root, &host, "open");
    assert_eq!(accepted(&db, ID, &first), Some(false));
    assert_eq!(accepted(&db, "offline", &first), None);
    // 只有此 L5 对照没有运行接收任务，用它验证审批发生时离线。
    let bus = pair.bus.get().unwrap().upgrade().unwrap();
    let _online = bus.connect("offline").unwrap().drop_guard();
    assert!(bus.subscribed("offline"));
    authorization::approve(c, &sid, &approval).await;
    o.state(&sid, false, 0).await;
    o.wait(PEER, 1).await;
    held.send(Receipt::Retry).unwrap();
    o.wait(ID, 2).await;
    assert!(
        pair.sink.events().eq(&[first.clone(), first.clone()]),
        "unexpected event identity or order"
    );
    let latest = backup(&root, &host, "done");
    let (_, attempts, _, accepted_now) = row(&latest, &first.id).unwrap();
    assert!(accepted_now && attempts == 1);
    assert_eq!(accepted(&latest, "offline", &first), None);
    let (c, sid, approval) = authorization::pending(&root, &host, &mut o, "next").await;
    o.wait(ID, 3).await;
    let next = pair.sink.events()[2].clone();
    assert!(next.ne(&first), "unexpected event identity or order");
    assert_eq!(
        accepted(&backup(&root, &host, "again"), "offline", &next),
        Some(false)
    );
    authorization::approve(c, &sid, &approval).await;
    o.state(&sid, false, 0).await;
    o.wait(PEER, 2).await;
    host.shutdown().await;
}

#[test]
fn dreg_004_next_at_due_backoff_cap_and_late_results_on_disk() {
    let root = TempTestDir::new("dreg-due");
    let path = root.sub("control.db");
    let open = || SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    let store = open();
    let event = "a".repeat(64);
    let fresh = "b".repeat(64);
    store.change_extension(grant(ID)).unwrap();
    store
        .publish_extension(event.clone(), 1, vec![(ID.into(), 1)])
        .unwrap();
    let mut now = 100;
    let item = store.next_extension(ID.into(), now).unwrap().unwrap();
    for delay in [1, 2, 4, 8, 16, 32, 60, 60] {
        store
            .finish_extension(ID.into(), item.clone(), false, now)
            .unwrap();
        now += delay * 1000;
        assert!(store.next_extension(ID.into(), now - 1).unwrap().is_none());
        let next = store.next_extension(ID.into(), now).unwrap().unwrap();
        assert!(next.event == item.event && next.epoch == item.epoch);
    }
    for revision in [2, 3] {
        let mut change = grant(ID);
        change.receipt.request_id = format!("new-{revision}");
        change.policy.revision = revision;
        change.policy.grants = if revision == 2 {
            vec![]
        } else {
            vec![(1, revision)]
        };
        if let auriga_control_store::Receipt::ReadOnlyExtension {
            revision: r,
            grants,
            ..
        } = &mut change.receipt.receipt
        {
            *r = Some(revision);
            if revision == 2 {
                grants.clear();
            }
        }
        store.change_extension(change).unwrap();
    }
    for key in [&event, &fresh] {
        store
            .publish_extension(key.clone(), 1, vec![(ID.into(), 3)])
            .unwrap();
    }
    let new = store.next_extension(ID.into(), now).unwrap().unwrap();
    assert!(new.event == fresh && new.epoch == 3);
    for success in [false, true] {
        store
            .finish_extension(ID.into(), item.clone(), success, now + 1)
            .unwrap();
        let mut prior = new.clone();
        prior.epoch = 1;
        store
            .finish_extension(ID.into(), prior, success, now + 2)
            .unwrap();
    }
    store.shutdown().unwrap();
    let inspect = || {
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap()
    };
    assert_eq!(row(&inspect(), &event), None);
    assert_eq!(row(&inspect(), &fresh), Some((3, 0, 0, false)));
    let store = open();
    store
        .finish_extension(ID.into(), new.clone(), true, now)
        .unwrap();
    for success in [false, true] {
        store
            .finish_extension(ID.into(), new.clone(), success, now + 99)
            .unwrap();
    }
    assert!(store.next_extension(ID.into(), i64::MAX).unwrap().is_none());
    store.shutdown().unwrap();
    assert_eq!(row(&inspect(), &fresh), Some((3, 0, now + 1000, true)));
}
