//! 已拿到提交资格后停机、应答接收者丢失以及队列清理。
use super::*;
use auriga_platform::lock::DirectoryLock;
use auriga_transcript_store::TranscriptStoreConfig;

#[path = "owner.rs"]
mod owner;
#[path = "shutdown.rs"]
mod shutdown;

fn cancelled(store: &TranscriptStore, sid: &str) -> Vec<String> {
    let db = reader(store);
    let mut stmt = db
        .prepare(
            "SELECT payload_json FROM transcript_events
        WHERE root_session_id = ?1 AND item_kind='user_prompt' ORDER BY anchor_seq",
        )
        .unwrap();
    let rows = stmt.query_map([sid], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap)
        .filter(|s| s.contains(r#""promptStatus":"cancelled_queued""#))
        .collect()
}

async fn shutdown(route: Route, failure: bool) {
    let (rig, sid) = route.open().await;
    let ids = pair(&rig, "shutdown").await;
    let store = store_of(&rig, &sid);
    if failure {
        fail_at_commit(&store);
    }
    let gate = Guard::hold(&store, Step::Won);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let task = queue::submit(&rig, &sid, route, &ids);
    gate.reached(Step::Won).await;
    let submitted = tokio::time::timeout(WAIT, observe.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(submitted.decision(), Some(true));
    let host = Arc::new(rig.host);
    let lock_file = host.paths().lock_file.clone();
    assert!(
        host.shutdown_with_timeout(Duration::from_millis(150))
            .await
            .is_err()
    );
    assert!(DirectoryLock::try_acquire(&lock_file, None).is_err());
    assert!(!task.is_finished());
    assert_eq!(rig.sample.calls().closed, 0);
    assert!(!submitted.withdraw());
    gate.resume();
    let result = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert_eq!(result, if failure { Err(UNAVAILABLE) } else { Ok(()) });
    host.shutdown_with_timeout(WAIT).await.unwrap();
    assert!(store.flush_pending_keep_dirty(&sid).is_err());
    assert!(observe.try_recv().is_err());
    assert_eq!(rig.sample.calls().closed, 1);
    assert_eq!(
        rig.sample.calls().binding.steers.len(),
        usize::from(!failure && route == Route::Steer)
    );
    assert_eq!(
        rig.sample.calls().binding.inputs.len(),
        usize::from(!failure || route != Route::Idle)
    );

    verify_reopen(&host, &store, &sid, &ids, &gate, route, failure);
}

fn verify_reopen(
    host: &HeadlessHost,
    store: &TranscriptStore,
    sid: &str,
    ids: &[String; 2],
    gate: &Guard,
    route: Route,
    failure: bool,
) {
    use auriga_node::test_support::control_port::ControlStore;
    use auriga_node::test_support::control_store::{ControlStoreConfig, SqliteControlStore};
    assert_eq!(host.control_store().readiness().unwrap_err(), UNAVAILABLE);
    let lock_file = &host.paths().lock_file;
    let lock = DirectoryLock::try_acquire(lock_file, None).unwrap();
    let control = SqliteControlStore::open(
        host.control_store().db_path(),
        ControlStoreConfig::default(),
    )
    .unwrap();
    assert!(control.get_session(sid).unwrap().is_some());
    control.shutdown().unwrap();
    let reopened = TranscriptStore::open(
        store.db_path(),
        store.blobs_dir(),
        TranscriptStoreConfig::default(),
    )
    .unwrap();
    if failure {
        assert_rollback(&reopened);
        assert!(gate.0.steps().contains(&Step::CommitFailed));
    } else {
        assert!(gate.0.steps().contains(&Step::Committed));
    }
    let mut kept = 0;
    let mut pruned = 0;
    for id in ids {
        let row = snapshot(&reopened, id);
        if failure {
            pruned += usize::from(row.is_none());
            // 最后连接断开也可独立清理未转正的租约。两种情形都不应留下引用。
            assert!(row.is_none_or(|v| v.temporary && v.root.is_none() && v.references == 0));
            assert_eq!(
                reader(&reopened)
                    .query_row(
                        "SELECT COUNT(*) FROM session_blob_refs WHERE blob_id=?1",
                        [id],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                0
            );
        } else {
            let row = row.unwrap();
            assert_eq!(row.root.as_deref(), Some(sid));
            assert!(row.file && !row.temporary && row.references == 1);
            kept += 1;
        }
    }
    let drained = cancelled(&reopened, sid);
    assert_eq!(
        drained.len(),
        usize::from(route == Route::Queued && !failure)
    );
    eprintln!(
        "DBND-Q16 shutdown {route:?} failed_commit={failure} timeout=true locked=true reopened=true refs={kept} pruned={pruned} cancelled={} steps={:?}",
        drained.len(),
        gate.0.steps()
    );
    reopened.shutdown().unwrap();
    drop((reopened, lock));
}

#[tokio::test]
async fn dbnd_007_claim_host_shutdown_waits_for_success_and_failure() {
    for route in ALL {
        for failure in [false, true] {
            shutdown(route, failure).await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_claim_owner_stays_after_caller_drops_mid_transaction() {
    for route in ALL {
        for step in [Step::Prepared, Step::Won] {
            let (mut rig, sid) = route.open().await;
            let ids = pair(&rig, "lost-receiver").await;
            let store = store_of(&rig, &sid);
            let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
            let gate = Guard::hold(&store, step);
            let request = queue::submit(&rig, &sid, route, &ids);
            gate.reached(step).await;
            request.abort();
            assert!(request.await.unwrap_err().is_cancelled());
            let signal = tokio::time::timeout(WAIT, observe.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(signal.decision(), (step == Step::Won).then_some(true));
            gate.resume();
            tokio::time::timeout(WAIT, rig.open(&sid))
                .await
                .unwrap()
                .unwrap();
            store.flush_pending_keep_dirty(&sid).unwrap();
            delivered(&mut rig, &sid, route, &ids).await;
            assert_eq!(signal.decision(), Some(true));
            assert!(observe.try_recv().is_err());
            if route == Route::Steer {
                rig.end_turn(&sid).await;
            }
            drop(store);
            rig.finish().await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_claim_queued_cancel_keeps_fifo_and_ends_original_turn() {
    let (mut rig, sid) = Route::Queued.open().await;
    let store = store_of(&rig, &sid);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let ids = pair(&rig, "cancel").await;
    for (i, id) in ids.iter().enumerate() {
        rig.client
            .send_command(prompt(&sid, &format!("cancel-{i}"), None, Some(id.clone())))
            .await
            .unwrap();
        let event = tokio::time::timeout(WAIT, observe.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.decision(), Some(true));
    }
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 2);
    rig.client
        .send_command(CommandPayload::SessionCancel(
            auriga_protocol::SessionCancelParams {
                session_id: sid.clone(),
            },
        ))
        .await
        .unwrap();
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    rig.end_turn(&sid).await;
    rig.host.shutdown().await;
    let drained = cancelled(&store, &sid);
    assert_eq!(drained.len(), 2);
    assert!(drained[0].contains("cancel-0") && drained[1].contains("cancel-1"));
    assert_eq!(rig.sample.calls().cancelled, 1);
    assert_eq!(attempts(&rig).3, 1);
    assert!(observe.try_recv().is_err());
    claimed(&rig, &sid, &ids);
}

#[tokio::test]
async fn dbnd_007_claim_queued_shutdown_does_not_deliver_or_reclaim() {
    let (mut rig, sid) = Route::Queued.open().await;
    let store = store_of(&rig, &sid);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let ids = pair(&rig, "fifo").await;
    for (n, id) in ids.iter().enumerate() {
        rig.client
            .send_command(prompt(&sid, &format!("fifo-{n}"), None, Some(id.clone())))
            .await
            .unwrap();
        let event = tokio::time::timeout(WAIT, observe.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.decision(), Some(true));
    }
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 2);
    rig.host.shutdown().await;
    let drained = cancelled(&store, &sid);
    assert_eq!(drained.len(), 2);
    assert!(drained[0].contains("fifo-0") && drained[1].contains("fifo-1"));
    assert_eq!(attempts(&rig).3, 1);
    assert!(observe.try_recv().is_err());
    claimed(&rig, &sid, &ids);
}
