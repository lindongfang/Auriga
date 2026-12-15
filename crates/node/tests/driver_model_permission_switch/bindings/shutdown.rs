//! 在同一宿主关闭两种连接。只有后台事务的实际提交或回滚能结束已取得资格的认领。
use super::*;
use crate::local_pump::{Stalled, assert_status, connect, receive, send, status};
use auriga_protocol::{ClientFrame, DisconnectReason};

async fn ready(route: Route) -> (Rig, String) {
    let mut rig = Rig::start_configured(true, false, Some(Scope::Turn), None, |cfg| {
        cfg.bind_local_ipc = true;
    })
    .await;
    let sid = rig.first().await;
    rig.subscribe(&sid).await;
    if route != Route::Idle {
        rig.hold_turn(&sid).await;
    }
    (rig, sid)
}

fn independent(host: &HeadlessHost) {
    let mut peer = connect(host);
    send(&mut peer, &status("control"));
    assert_status(&receive(&mut peer), "control");
}

async fn drive(route: Route, failure: bool, resume: bool, other: &HeadlessHost) {
    let (rig, sid) = ready(route).await;
    let ids = pair(&rig, "interleave").await;
    let store = store_of(&rig, &sid);
    if failure {
        fail_at_commit(&store);
    }
    let mut a = Stalled::fill(&rig.host).await;
    let mut b = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    // B 固定为最后一条所有者连接，确定触发临时租约清理。
    let owners = rig.host.connection_registry();
    tokio::time::timeout(WAIT, async {
        while owners.active_client_connection_count("local:owner").await != 2 {
            tokio::task::yield_now().await;
        }
        drop(rig.client);
        while owners.active_client_connection_count("local:owner").await != 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let gate = Guard::hold(&store, Step::Won);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let request_id = "two-session-images";
    b.send_raw(ClientFrame::Command {
        request_id: request_id.into(),
        command: route.input(&sid, &ids),
    })
    .await;
    gate.reached(Step::Won).await;
    let won = Instant::now();
    let ticket = tokio::time::timeout(WAIT, observe.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ticket.decision(), Some(true));
    let host = Arc::new(rig.host);
    let lock_file = &host.paths().lock_file;
    assert!(
        host.shutdown_with_timeout(Duration::from_millis(150))
            .await
            .is_err()
    );
    let timeout = won.elapsed();
    assert!(DirectoryLock::try_acquire(lock_file, None).is_err());
    assert_eq!(rig.sample.calls().closed, 0);
    if resume {
        a.resume(true);
        assert!(won.elapsed() < Duration::from_millis(500));
    }
    let peer_read = resume.then(|| won.elapsed());
    let connection = a.closed(resume).await;
    a.trace.drain();
    // B 的应答仍未知。不能用连接收尾强制撤销提交，也不能补发原命令。
    assert_eq!(
        tokio::time::timeout(WAIT, b.recv_frame()).await.unwrap(),
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown
        })
    );
    let eof = tokio::time::timeout(Duration::from_millis(150), b.recv_frame()).await;
    a.trace.drain();
    let owner = a
        .trace
        .events
        .iter()
        .find(|e| e.2 == "registered" && e.4 == 64)
        .unwrap()
        .3;
    assert_eq!(
        a.trace
            .events
            .iter()
            .filter(|e| e.2 == "cleanup" && e.3 == owner && e.4 == 1)
            .count(),
        1
    );
    assert!(
        !a.trace
            .events
            .iter()
            .any(|e| e.2 == "cleaned" && e.3 == owner)
    );
    assert_eq!(
        eof.as_ref().expect("收到告别后通道仍等展示库租约清理"),
        &None
    );
    eprintln!(
        "HINTG-015 B goodbye_received=true channel_closed_before_release={} elapsed_ms={} timed_out={}",
        eof.is_ok(),
        won.elapsed().as_millis(),
        gate.0.timed_out()
    );
    assert!(
        a.trace
            .events
            .iter()
            .any(|e| e.2 == "dispatch" && e.3 == 64)
    );
    independent(other);
    tokio::time::sleep_until((won + Duration::from_millis(5250)).into()).await;
    assert!(DirectoryLock::try_acquire(lock_file, None).is_err());
    assert!(!gate.0.timed_out());
    assert!(host.control_store().readiness().is_ok());
    assert_eq!(ticket.decision(), Some(true));
    assert!(!ticket.withdraw());
    assert_eq!(rig.sample.calls().closed, 0);
    assert!(
        !gate
            .0
            .steps()
            .iter()
            .any(|s| matches!(s, Step::Committed | Step::CommitFailed))
    );
    let held = won.elapsed();
    a.trace.drain();
    assert!(
        !a.trace
            .events
            .iter()
            .any(|e| e.2 == "cleaned" && e.3 == owner)
    );
    let released = Instant::now();
    gate.resume();
    host.shutdown_with_timeout(WAIT).await.unwrap();
    let returned = a
        .trace
        .through(|e| e.2 == "cleaned" && e.3 == owner && e.4 == 1)
        .await
        .0;
    assert!(returned >= released);
    eprintln!(
        "HINTG-015 B order={owner} shutdown=true cleanup_pending_before_resume=true returned_after_resume=true"
    );
    assert_eq!(
        tokio::time::timeout(WAIT, b.recv_frame()).await.unwrap(),
        None
    );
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
    assert_eq!(
        gate.0
            .steps()
            .iter()
            .filter(|s| matches!(s, Step::Committed | Step::CommitFailed))
            .count(),
        1
    );
    verify_reopen(&host, &store, &sid, &ids, &gate, route, failure);
    independent(other);
    eprintln!(
        "HINTG-015 {route:?} failure={failure} resumed={resume} outer={timeout:?} read={peer_read:?} pump={connection:?} won={held:?} unlocked_and_reopened={:?}",
        won.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hintg_015_stalled_admin_cannot_cancel_won_attachment_claims() {
    let tmp = TempTestDir::new("independent");
    let mut cfg = build_host_config(&tmp, HarnessRegistryConfig::new());
    cfg.bind_local_ipc = true;
    let other = HeadlessHost::start(cfg).unwrap();
    independent(&other);
    for route in ALL {
        for failure in [false, true] {
            for resume in [true, false] {
                drive(route, failure, resume, &other).await;
            }
        }
    }
    other.shutdown().await;
    let _lock = DirectoryLock::try_acquire(&other.paths().lock_file, None).unwrap();
}
