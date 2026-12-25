//! 本机管理通道真实端点，取消前冻结清单，收尾只比较已取得槽位的回复。
use super::*;
use local_pump::{
    Stalled, assert_closed, assert_goodbye, assert_status, connect, receive, send, status,
};
use std::sync::Arc;

fn host(tmp: &TempTestDir) -> Arc<HeadlessHost> {
    Arc::new(start_test_host(
        &tmp.sub("data"),
        &tmp.sub("logs"),
        BTreeMap::new(),
    ))
}

async fn finish(host: &Arc<HeadlessHost>) {
    host.shutdown_with_timeout(Duration::from_secs(5))
        .await
        .unwrap();
    let _lock = DirectoryLock::try_acquire(&host.paths().lock_file, None).unwrap();
    assert_eq!(host.connection_registry().active_count().await, 0);
}

fn check_healthy(host: &HeadlessHost) -> LocalOwnerStream {
    let mut peer = connect(host);
    send(&mut peer, &status("healthy"));
    assert_status(&receive(&mut peer), "healthy");
    peer
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hintg_015_active_backpressure_resumes_after_budget_and_disconnects_cleanly() {
    let tmp = TempTestDir::new("pump-active");
    let node = host(&tmp);
    let mut peer = Stalled::fill(&node).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    peer.resume(false);
    drop(peer);
    let mut peer = Stalled::fill(&node).await;
    let id = peer.thread;
    drop(peer.stream);
    peer.trace
        .through(|(_, tid, s, _, _)| tid == id && s == "closed")
        .await;
    let mut first = LocalOwnerStream::connect(node.endpoint()).unwrap();
    send(&mut first, &status("new-connection"));
    assert_eq!(
        receive(&mut first),
        ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        }
    );
    assert_closed(&mut first);
    let mut last = check_healthy(&node);
    finish(&node).await;
    assert_goodbye(&mut last);
}

async fn stopping(broadcast_first: bool, resume: bool) {
    let tmp = TempTestDir::new("pump-stop");
    let node = host(&tmp);
    let mut peer = Stalled::fill(&node).await;
    let mut healthy = check_healthy(&node);
    let t = Instant::now();
    if broadcast_first {
        node.connection_registry()
            .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, Duration::ZERO)
            .await;
    }
    let h = Arc::clone(&node);
    let task = tokio::spawn(async move { h.shutdown_with_timeout(Duration::from_secs(5)).await });
    peer.trace
        .through(|(_, _, s, a, b)| s == "cancelled" && a == 256 && b == 0)
        .await;
    assert!(
        tokio::time::timeout(
            Duration::from_millis(100),
            node.connection_registry().active_count()
        )
        .await
        .unwrap()
            >= 1
    );
    assert_goodbye(&mut healthy);
    let healthy_us = t.elapsed().as_micros();
    tokio::time::sleep(Duration::from_millis(15)).await;
    node.connection_registry()
        .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, Duration::ZERO)
        .await;
    if resume {
        peer.resume(true);
        assert!(t.elapsed() < Duration::from_millis(500));
    }
    let read_us = resume.then(|| t.elapsed().as_micros());
    let elapsed = peer.closed(resume).await;
    task.await.unwrap().unwrap();
    let stop = t.elapsed();
    finish(&node).await;
    peer.trace.drain();
    let events = &peer.trace.events;
    // 对实际轨迹的副本分别注入整体延长和迟到广播续期。不改动产品时钟。
    let start = events.iter().find(|e| e.2 == "shutdown").unwrap().0;
    let mut extended = events.clone();
    for e in &mut extended {
        if e.2.ends_with("_until") {
            e.0 += Duration::from_millis(250);
        }
    }
    assert!(!local_pump::shared_deadline(&extended, start));
    let mut renewed = events.clone();
    renewed
        .iter_mut()
        .rev()
        .find(|e| e.2 == "broadcast_until")
        .unwrap()
        .0 += Duration::from_millis(15);
    assert!(!local_pump::shared_deadline(&renewed, start));
    eprintln!("HINTG-015 rejected_uniform_750=true rejected_renewal=true");
    let first = events
        .iter()
        .find(|e| matches!(e.2, "global" | "broadcast"))
        .unwrap()
        .2;
    assert_eq!(
        first,
        if broadcast_first {
            "broadcast"
        } else {
            "global"
        }
    );
    assert_eq!(events.iter().filter(|e| e.2 == "shutdown").count(), 1);
    assert!(events.iter().filter(|e| e.2 == "broadcast_until").count() >= 2);
    assert_eq!(
        events.iter().filter(|e| e.2 == "goodbye").count(),
        1 + usize::from(resume)
    );
    assert_eq!(
        events.iter().filter(|e| e.2 == "slot").count(),
        1 + usize::from(resume)
    );
    eprintln!(
        "HINTG-015 first={first} healthy_us={healthy_us} read_us={read_us:?} thread_us={} stop_us={} lock_us={}",
        elapsed.as_micros(),
        stop.as_micros(),
        t.elapsed().as_micros()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hintg_015_shutdown_orders_preserve_queued_frames_and_single_goodbye() {
    for broadcast in [false, true] {
        for resume in [true, false] {
            stopping(broadcast, resume).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hintg_015_several_unread_peers_and_one_partial_resume_share_deadline() {
    for cross in [false, true] {
        partial_resume(cross).await;
    }
}

fn crossed_frame(len: usize, offset: usize, advanced: usize, taken: usize) -> bool {
    assert!(offset < len);
    match taken {
        0 => {
            assert!(advanced < len - offset);
            false
        }
        1 => {
            assert!(advanced >= len - offset);
            true
        }
        _ => panic!("恢复超过一帧，未复现目标交错"),
    }
}

#[test]
fn hintg_015_one_window_can_complete_the_original_frame() {
    assert!(crossed_frame(245_895, 229_376, 32_768, 1));
    assert!(!crossed_frame(245_895, 65_536, 32_768, 0));
}

impl Stalled {
    async fn partial(&mut self, cross: bool) {
        let (len, offset) = self.frame;
        let remaining = len - offset;
        let released = if cross {
            remaining + self.buffered.min(32768)
        } else {
            self.buffered.min(32768)
        };
        let id = self.thread;
        let start = Instant::now();
        self.read_prefix(released);
        self.trace
            .through(|(at, tid, s, _, _)| at >= start && tid == id && s == "write")
            .await;
        if cross {
            self.trace
                .through(|(at, tid, s, _, _)| at >= start && tid == id && s == "taken")
                .await;
        }
        let blocked = self
            .trace
            .through(|(at, tid, s, _, _)| at >= start && tid == id && s == "blocked")
            .await;
        let samples = self
            .trace
            .events
            .iter()
            .filter(|e| e.0 >= start && e.1 == id);
        let taken = samples.clone().filter(|e| e.2 == "taken").count();
        let completed = samples
            .clone()
            .any(|e| e.2 == "write" && e.3 == len && e.4 == len);
        eprintln!(
            "HINTG-015 partial cross={cross} len={len} offset={offset} remaining={remaining} read={released} complete={completed} taken={taken} blocked_at={}",
            blocked.3
        );
        let advanced = if completed {
            remaining + blocked.3
        } else {
            blocked.3 - offset
        };
        assert_eq!(crossed_frame(len, offset, advanced, taken), cross);
        assert_eq!(completed, cross);
        if !cross {
            assert!(blocked.3 > offset && blocked.3 < len);
        }
    }
}

async fn partial_resume(cross: bool) {
    let tmp = TempTestDir::new("pump-many");
    let node = host(&tmp);
    let mut left = Stalled::fill(&node).await;
    let mut interrupted = Stalled::fill(&node).await;
    let mut right = Stalled::fill(&node).await;
    let mut healthy = check_healthy(&node);
    let started = Instant::now();
    let stopping = Arc::clone(&node);
    let task =
        tokio::spawn(async move { stopping.shutdown_with_timeout(Duration::from_secs(5)).await });
    assert_goodbye(&mut healthy);
    assert!(started.elapsed() < Duration::from_millis(500));
    tokio::time::sleep(Duration::from_millis(240)).await;
    interrupted.partial(cross).await;
    node.connection_registry()
        .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, Duration::ZERO)
        .await;
    let times = tokio::join!(
        left.closed(false),
        interrupted.closed_after(false, cross),
        right.closed(false)
    );
    task.await.unwrap().unwrap();
    finish(&node).await;
    eprintln!(
        "HINTG-015 multiple stopped={times:?} unlocked={:?}",
        started.elapsed()
    );
    assert!(started.elapsed() < Duration::from_secs(1), "按连接串行等待");
    let events = &left.trace.events;
    assert_eq!(
        events.iter().filter(|e| e.2 == "goodbye").count(),
        1 + usize::from(cross)
    );
    assert_eq!(
        events.iter().filter(|e| e.2 == "slot").count(),
        1 + usize::from(cross)
    );
    let exits = [times.0, times.1, times.2];
    assert!(
        exits
            .iter()
            .max()
            .unwrap()
            .saturating_sub(*exits.iter().min().unwrap())
            < Duration::from_millis(100),
        "部分解除背压导致重计"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hintg_015_slow_local_queue_never_delays_revocation_or_repair() {
    use auriga_node::test_support::LocalPeerEvidence;
    use auriga_protocol::DeviceAssertion;
    use support::{AcceptMatchingTestJws, admit_remote_client_grant};
    let tmp = TempTestDir::new("pump-revoke");
    let mut cfg = HeadlessHostConfig::for_paths(
        HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap(),
    )
    .unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    let node = Arc::new(
        HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws)).unwrap(),
    );
    let mut stalled = Stalled::fill(&node).await;
    let trust = node.trust_gate();
    let local = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    let token = local.admin_token().unwrap();
    let device = "slow-local-control";
    let hello = HelloFrame::current(ClientKind::RemoteSessionClient);
    let assertion = DeviceAssertion {
        device_id: device.into(),
        compact_jws: "valid-test-jws".into(),
    };
    for reason in [
        DisconnectReason::DeviceRevoked,
        DisconnectReason::RepairingInvalidated,
    ] {
        let grant = admit_remote_client_grant(&node, device);
        let actual = trust.admit_remote(&hello, &assertion).unwrap();
        let mut client = InProcessProtocolClient::connect_pre_authorized(
            &node,
            actual,
            ClientKind::RemoteSessionClient,
            AccessScope::RemoteClient,
        )
        .await;
        assert!(trust.is_grant_current(&grant));
        if reason == DisconnectReason::DeviceRevoked {
            assert_eq!(trust.revoke_device(token, device), Ok(true));
            assert_eq!(
                trust.admit_remote(&hello, &assertion).err(),
                Some(ContractErrorCategory::Unauthorized)
            );
        } else {
            let new = admit_remote_client_grant(&node, device);
            assert!(trust.is_grant_current(&new));
        }
        assert_eq!(trust.check_grant_invalidation(&grant), Some(reason));
        assert_eq!(
            client.next_frame(Duration::from_millis(500)).await,
            Some(ServerFrame::Goodbye { reason })
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_millis(500), client.recv_frame())
                .await
                .unwrap(),
            None
        );
    }
    let old = admit_remote_client_grant(&node, device);
    let registry = node.connection_registry();
    registry
        .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, Duration::ZERO)
        .await;
    let wait = stalled
        .trace
        .through(|e| e.2 == "cancelled" && e.3 == 256 && e.4 == 0)
        .await
        .0;
    assert_eq!(trust.revoke_device(token, device), Ok(true));
    assert!(!trust.is_grant_current(&old));
    let new = admit_remote_client_grant(&node, device);
    assert!(trust.is_grant_current(&new) && !trust.is_grant_current(&old));
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(100), registry.active_count())
            .await
            .unwrap(),
        1
    );
    eprintln!(
        "HINTG-015 revoke and repair during saturated shutdown us={}",
        wait.elapsed().as_micros()
    );
    stalled.closed(false).await;
    finish(&node).await;
}
