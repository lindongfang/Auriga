//! 不可撤销的提交与迟到回执。延迟外键校验只写合成测试库。
use super::*;

#[path = "closing.rs"]
mod closing;

fn fail_at_commit(store: &TranscriptStore) {
    let db = Connection::open(store.db_path()).unwrap();
    db.execute_batch(
        "CREATE TABLE dbnd_parent (id INTEGER PRIMARY KEY);
         CREATE TABLE dbnd_pending (id INTEGER REFERENCES dbnd_parent(id)
            DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER dbnd_fault AFTER INSERT ON session_blob_refs
            BEGIN INSERT INTO dbnd_pending (id) VALUES (1); END;",
    )
    .unwrap();
}

fn assert_rollback(store: &TranscriptStore) {
    let db = reader(store);
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM dbnd_pending", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

async fn late(route: Route, fail: bool, step: Step) {
    let (mut rig, sid) = route.open().await;
    let prior = rig.history(&sid).await;
    let caps = rig.caps(&sid);
    let ids = pair(&rig, "late").await;
    let store = store_of(&rig, &sid);
    let before = ids.each_ref().map(|id| snapshot(&store, id).unwrap());
    if fail {
        fail_at_commit(&store);
    }
    let gate = Guard::hold(&store, step);
    let start = Instant::now();
    let response = request(&rig, &sid, route, &ids).await;
    gate.reached(step).await;
    // 在请求尚未得到真实回执时，另一条发给同根的命令不得越过认领。
    {
        let mut next = Box::pin(rig.open(&sid));
        let delay = Duration::from_millis(5300);
        assert!(tokio::time::timeout(delay, &mut next).await.is_err());
        assert!(!response.is_finished());
        assert_eq!(attempts(&rig).3, usize::from(route != Route::Idle));
        assert!(rig.sample.calls().binding.steers.is_empty());
        if step == Step::Won {
            assert_eq!(
                ids.each_ref().map(|id| snapshot(&store, id).unwrap()),
                before
            );
        } else {
            claimed(&rig, &sid, &ids);
        }
        gate.resume();
        tokio::time::timeout(WAIT, next).await.unwrap().unwrap();
    }
    let result = response.await.unwrap();
    let elapsed = start.elapsed();
    store.flush_pending_keep_dirty(&sid).unwrap();
    let mut expected = vec![
        Step::Submitted,
        Step::Received,
        Step::Checked,
        Step::Prepared,
        Step::Won,
    ];
    if fail {
        expected.extend([Step::CommitFailed, Step::Rejected]);
        assert_eq!(result.err(), Some(UNAVAILABLE));
        assert_rollback(&store);
        assert_eq!(
            ids.each_ref().map(|id| snapshot(&store, id).unwrap()),
            before
        );
        unissued(&mut rig, &sid, route, &prior).await;
        unchanged(&mut rig, &sid, &caps).await;
        for file in ids {
            rig.release_unclaimed(&file).await;
        }
    } else {
        expected.push(Step::Committed);
        result.unwrap();
        delivered(&mut rig, &sid, route, &ids).await;
    }
    gate.check(&expected);
    eprintln!(
        "DBND-Q16 {route:?} late={step:?} fail={fail} elapsed_ms={} steps={:?}",
        elapsed.as_millis(),
        gate.0.steps()
    );
    drop(store);
    if fail || route == Route::Steer {
        route.finish(rig, &sid).await;
    } else {
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_late_real_commit_success() {
    for route in ALL {
        late(route, false, Step::Won).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_late_real_commit_failure() {
    for route in ALL {
        late(route, true, Step::Won).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_delayed_receipt_does_not_repeat_commit() {
    for route in ALL {
        late(route, false, Step::Committed).await;
    }
}
