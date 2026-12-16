//! 认领执行前、真实有界队列内与执行体取消的时序。
use super::*;

pub(super) fn submit(
    rig: &Rig,
    sid: &str,
    route: Route,
    ids: &[String],
) -> tokio::task::JoinHandle<Result<(), ContractErrorCategory>> {
    // 已由真实本机连接暂存，沿用其实际主体，避开阻塞池内其他非认领任务。
    let owner = snapshot(rig.host.transcript_store().unwrap(), &ids[0])
        .unwrap()
        .owner;
    let grant = rig
        .host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    assert_eq!(grant.client_id(), owner);
    let app = Arc::clone(rig.host.app());
    let input = route.input(sid, ids);
    tokio::spawn(async move {
        let write = grant.write_token().unwrap();
        match input {
            CommandPayload::SessionSteer(params) => {
                app.session_steer(&grant, write, params).await.map(|_| ())
            }
            CommandPayload::SessionPrompt(params) => {
                app.session_prompt(&grant, write, params).await.map(|_| ())
            }
            _ => unreachable!(),
        }
    })
}

async fn pending_pool(route: Route) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let ids = pair(&rig, "pool").await;
    let store = store_of(&rig, &sid);
    let gate = store.observe_claim(None);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let (started, ready) = oneshot::channel();
    let (release, hold) = mpsc::sync_channel(1);
    let occupied = tokio::task::spawn_blocking(move || {
        started.send(()).unwrap();
        hold.recv_timeout(Duration::from_secs(8))
    });
    tokio::time::timeout(WAIT, ready).await.unwrap().unwrap();
    let began = Instant::now();
    let task = submit(&rig, &sid, route, &ids);
    let ticket = tokio::time::timeout(Duration::from_secs(2), observe.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ticket.decision(), None);
    assert!(gate.steps().is_empty());
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(7), task)
            .await
            .unwrap()
            .unwrap(),
        Err(UNAVAILABLE)
    );
    assert!(began.elapsed() >= Duration::from_secs(5));
    assert_eq!(ticket.decision(), Some(false));
    release.send(()).unwrap();
    occupied.await.unwrap().unwrap();
    tokio::task::spawn_blocking(|| ()).await.unwrap();
    store.flush_pending_keep_dirty(&sid).unwrap();
    assert!(gate.steps().is_empty());
    unissued(&mut rig, &sid, route, &before).await;
    for id in ids {
        rig.release_unclaimed(&id).await;
    }
    eprintln!(
        "DBND-Q16 {route:?} blocking_pool=1 submitted=1 store={} decision={:?}",
        gate.steps().len(),
        ticket.decision()
    );
    drop(store);
    route.finish(rig, &sid).await;
}

#[test]
fn dbnd_007_claim_abort_before_blocking_pool_pickup() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    for route in ALL {
        runtime.block_on(pending_pool(route));
    }
}

async fn pressure(route: Route, drain: bool) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let ids = pair(&rig, "backpressure").await;
    let store = store_of(&rig, &sid);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let gate = Guard::hold(&store, Step::Received);
    let (resume, worker) = pause(&store, Duration::from_secs(8));
    let n = store.fill_paused_queue();
    assert!(n > 0);
    let start = Instant::now();
    let task = submit(&rig, &sid, route, &ids);
    let ticket = tokio::time::timeout(Duration::from_secs(2), observe.recv())
        .await
        .unwrap()
        .unwrap();
    gate.reached(Step::Full).await;
    assert_eq!(gate.0.steps(), [Step::Submitted, Step::Full]);
    if drain {
        tokio::time::sleep(Duration::from_millis(1700)).await;
        resume.send(()).unwrap();
        gate.reached(Step::Received).await;
        gate.reached(Step::Queued).await;
        assert_eq!(ticket.decision(), None);
    }
    let result = tokio::time::timeout(Duration::from_secs(7), task)
        .await
        .unwrap()
        .unwrap();
    let elapsed = start.elapsed();
    assert_eq!(result, Err(UNAVAILABLE));
    assert_eq!(ticket.decision(), Some(false));
    assert!((Duration::from_secs(5)..Duration::from_millis(6400)).contains(&elapsed));
    if !drain {
        resume.send(()).unwrap();
    }
    worker.join().unwrap();
    gate.resume();
    store.flush_pending_keep_dirty(&sid).unwrap();
    if drain {
        gate.check(&[Step::Submitted, Step::Full, Step::Received, Step::Rejected]);
    } else {
        assert_eq!(gate.0.steps(), [Step::Submitted, Step::Full]);
    }
    unissued(&mut rig, &sid, route, &before).await;
    for id in ids {
        rig.release_unclaimed(&id).await;
    }
    eprintln!(
        "DBND-Q16 {route:?} full_after={n} drained={drain} wait_ms={} steps={:?}",
        elapsed.as_millis(),
        gate.0.steps()
    );
    drop(store);
    route.finish(rig, &sid).await;
}

#[tokio::test]
async fn dbnd_007_claim_full_write_queue() {
    for route in ALL {
        pressure(route, false).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_waiting_for_capacity_does_not_restart_deadline() {
    for route in ALL {
        pressure(route, true).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_exact_deadline_on_writer_precedes_actor_timer() {
    for route in ALL {
        let (mut rig, sid) = route.open().await;
        let ids = pair(&rig, "deadline").await;
        let before = rig.history(&sid).await;
        let store = store_of(&rig, &sid);
        let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
        let gate = Guard::hold(&store, Step::Prepared);
        let start = Instant::now();
        let task = request(&rig, &sid, route, &ids).await;
        gate.reached(Step::Prepared).await;
        let submitted = tokio::time::timeout(WAIT, observe.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(submitted.decision(), None);
        gate.0.at_deadline();
        gate.resume();
        assert_eq!(task.await.unwrap().err(), Some(UNAVAILABLE));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(submitted.decision(), Some(false));
        gate.check(&[
            Step::Submitted,
            Step::Received,
            Step::Checked,
            Step::Prepared,
            Step::Rejected,
        ]);
        unissued(&mut rig, &sid, route, &before).await;
        for id in ids {
            rig.release_unclaimed(&id).await;
        }
        drop(store);
        route.finish(rig, &sid).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_cancellation_races_same_decision() {
    for route in ALL {
        for step in [Step::Prepared, Step::Won] {
            let (mut rig, sid) = route.open().await;
            let ids = pair(&rig, "withdraw").await;
            let before = rig.history(&sid).await;
            let store = store_of(&rig, &sid);
            let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
            let gate = Guard::hold(&store, step);
            let task = request(&rig, &sid, route, &ids).await;
            gate.reached(step).await;
            let ticket = tokio::time::timeout(WAIT, observe.recv())
                .await
                .unwrap()
                .unwrap();
            let withdrawn = step == Step::Prepared;
            assert_eq!(ticket.withdraw(), withdrawn);
            assert_eq!(ticket.decision(), Some(!withdrawn));
            gate.resume();
            let result = task.await.unwrap();
            store.flush_pending_keep_dirty(&sid).unwrap();
            if withdrawn {
                assert_eq!(result.err(), Some(UNAVAILABLE));
                unissued(&mut rig, &sid, route, &before).await;
                for id in ids {
                    rig.release_unclaimed(&id).await;
                }
            } else {
                result.unwrap();
                delivered(&mut rig, &sid, route, &ids).await;
            }
            assert!(observe.try_recv().is_err());
            if route == Route::Steer || (withdrawn && route == Route::Queued) {
                rig.end_turn(&sid).await;
            }
            drop(store);
            rig.finish().await;
        }
    }
}
