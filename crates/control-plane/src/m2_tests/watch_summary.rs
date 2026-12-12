//! SESS-051 至 SESS-055，首帧交接及多观察者共享读取。
use super::*;
use auriga_contract::SessionListParams;
use tokio::time::timeout;

const DEADLINE: Duration = Duration::from_secs(4);

fn fixture() -> TestEnv {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    recovery_tests::seed_root(&env.store, "a");
    env
}

fn watch(topic: WatchTopic) -> ClientFrame {
    ClientFrame::Subscribe {
        subscription_id: "sub".into(),
        target: SubscriptionTarget::Watch { topic },
    }
}

async fn next(rx: &mut mpsc::Receiver<ServerFrame>) -> ServerFrame {
    timeout(DEADLINE, rx.recv())
        .await
        .expect("Watch 未收到预期帧")
        .expect("连接意外关闭")
}

fn state(frame: ServerFrame, expected: u64) -> WatchState {
    let ServerFrame::WatchUpdate {
        subscription_id,
        revision,
        state,
    } = frame
    else {
        panic!("expected WatchUpdate");
    };
    assert_eq!(subscription_id, "sub");
    assert_eq!(revision, expected);
    state
}

fn sessions(frame: ServerFrame, expected: u64) -> Vec<SessionSummary> {
    let WatchState::SessionsSummary(rows) = state(frame, expected) else {
        panic!("expected SessionsSummary");
    };
    rows
}

fn rename(env: &TestEnv, title: &str) {
    env.store
        .update_session_title("a", Some(title.into()), 2)
        .unwrap();
    env.app.session_hub().notify_watch_updated();
}

#[tokio::test]
async fn issue_532_only_update_during_first_read_is_delivered() {
    let env = fixture();
    let (tx, mut rx) = connect_local_owner(&env).await;
    let mut barrier = env.store.catalog_reads.pause("active");
    tx.send(watch(WatchTopic::SessionsSummary)).await.unwrap();
    barrier.wait().await;
    rename(&env, "changed");
    barrier.open().await;
    assert_eq!(sessions(next(&mut rx).await, 1)[0].title, None);
    assert_eq!(
        sessions(next(&mut rx).await, 2)[0].title.as_deref(),
        Some("changed")
    );
    assert_eq!(env.store.catalog_reads.count("active"), 2);
    env.shutdown.cancel();
}

#[tokio::test]
async fn issue_532_observers_share_catalog_by_filter() {
    let env = fixture();
    for id in ["b", "c"] {
        recovery_tests::seed_root(&env.store, id);
    }
    env.store.set_session_archived("c", true, 3).unwrap();
    let (first, mut a) = connect_local_owner(&env).await;
    let remote = pair_and_admit_remote(&env, "reader", PairedDeviceKind::Client);
    let (second, mut b) =
        connect_remote_with_grant(&env, remote, ClientKind::RemoteSessionClient).await;
    let (cmd, mut replies) = connect_local_owner(&env).await;
    let mut barrier = env.store.catalog_reads.pause("active");
    first
        .send(watch(WatchTopic::SessionsSummary))
        .await
        .unwrap();
    barrier.wait().await;
    second
        .send(watch(WatchTopic::SessionsSummary))
        .await
        .unwrap();
    send_list(&cmd, "default", false).await;
    barrier.open().await;
    let rows = check_observers(&mut a, &mut b, 1).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (&rows[0].session_id[..], &rows[0].workspace_path[..]),
        ("a", "/repo/a")
    );
    assert_eq!(
        (&rows[1].session_id[..], &rows[1].workspace_path[..]),
        ("b", "/repo/b")
    );
    assert_eq!(listed(&mut replies, "default").await, rows);
    for id in ["all1", "all2"] {
        send_list(&cmd, id, true).await;
        let all = listed(&mut replies, id).await;
        assert!(all[0].archived);
        assert_eq!(&all[1..], rows);
    }
    let probe = &env.store.catalog_reads;
    assert_eq!(probe.count("active"), 1);
    assert_eq!(probe.count("all"), 1);
    assert_eq!(probe.count("workspaces"), 2);
    let summary = env
        .app
        .subscribe_topic_revisions(WatchTopic::SessionsSummary)
        .unwrap();
    let mut devices = env
        .app
        .subscribe_topic_revisions(WatchTopic::PairedDevices)
        .unwrap();
    let mut host = env
        .app
        .subscribe_topic_revisions(WatchTopic::HostStatus)
        .unwrap();
    env.app
        .remote_disable(owner(&env).admin_token().unwrap())
        .await
        .unwrap();
    assert!(host.has_changed().unwrap());
    host.borrow_and_update();
    assert!(!devices.has_changed().unwrap());
    env.app.notify_devices_updated();
    assert!(host.has_changed().unwrap());
    assert!(devices.has_changed().unwrap());
    devices.borrow_and_update();
    assert!(!summary.has_changed().unwrap());
    assert!(a.is_empty() && b.is_empty());
    assert_eq!(probe.count("active"), 1);
    rename(&env, "shared");
    assert!(!devices.has_changed().unwrap());
    let updated = check_observers(&mut a, &mut b, 2).await;
    assert_eq!(updated[0].title.as_deref(), Some("shared"));
    assert_eq!(probe.count("active"), 2);
    assert_eq!(probe.count("workspaces"), 3);
    assert_eq!(env.harness_probe.start_calls.load(Ordering::SeqCst), 0);
    env.shutdown.cancel();
}

async fn send_list(tx: &mpsc::Sender<ClientFrame>, id: &str, include_archived: bool) {
    tx.send(ClientFrame::Command {
        request_id: id.into(),
        command: CommandPayload::SessionList(SessionListParams { include_archived }),
    })
    .await
    .unwrap();
}

async fn listed(rx: &mut mpsc::Receiver<ServerFrame>, id: &str) -> Vec<SessionSummary> {
    let CommandOutcome::Ok {
        response: CommandResponse::SessionList(result),
    } = recv_cmd_outcome(rx, id).await
    else {
        panic!("expected session_list");
    };
    result.sessions
}

async fn check_observers(
    a: &mut mpsc::Receiver<ServerFrame>,
    b: &mut mpsc::Receiver<ServerFrame>,
    revision: u64,
) -> Vec<SessionSummary> {
    let frame = next(a).await;
    let other = next(b).await;
    let bytes = auriga_contract::encode_frame_bytes(&frame).unwrap().len() - 4;
    assert!((1..=auriga_contract::MAX_CONTROL_FRAME_BYTES).contains(&bytes));
    assert_eq!(
        auriga_contract::encode_frame_bytes(&other).unwrap().len() - 4,
        bytes
    );
    eprintln!("Watch rev={revision} one={bytes} two={} bytes", 2 * bytes);
    let rows = sessions(frame, revision);
    assert_eq!(sessions(other, revision), rows);
    rows
}

// 只有一个出站槽位，先用 Welcome 占住。单线程运行时中，Subscribe 被取出后，
// 宿主和设备首读同步推进至等待发送；摘要另用最后一次能力读取作屏障。
async fn blocked_first(
    env: &TestEnv,
    topic: WatchTopic,
    remote: bool,
) -> (
    mpsc::Sender<ClientFrame>,
    mpsc::Receiver<ServerFrame>,
    tokio::task::JoinHandle<()>,
) {
    let (tx, request) = mpsc::channel(1);
    let (reply, rx) = mpsc::channel(1);
    let (peer, kind) = if remote {
        let grant = pair_and_admit_remote(env, "slow", PairedDeviceKind::Client);
        (
            IngressPeerAuth::PreAuthorized(grant),
            ClientKind::RemoteSessionClient,
        )
    } else {
        (
            IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            ClientKind::LocalWorkbench,
        )
    };
    let task = tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        peer,
        request,
        reply,
        env.shutdown.child_token(),
    ));
    timeout(DEADLINE, async {
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(kind),
            device_assertion: None,
        })
        .await
        .unwrap();
        tx.send(watch(topic)).await.unwrap();
        drop(tx.reserve().await.unwrap());
        if topic == WatchTopic::SessionsSummary {
            env.harness_probe.capability_read.notified().await;
        }
        assert_eq!(rx.len(), 1);
    })
    .await
    .unwrap();
    (tx, rx, task)
}

#[tokio::test]
async fn issue_532_one_update_while_each_first_frame_is_blocked() {
    for topic in [
        WatchTopic::HostStatus,
        WatchTopic::PairedDevices,
        WatchTopic::SessionsSummary,
    ] {
        let env = fixture();
        let (_tx, mut rx, task) = blocked_first(&env, topic, false).await;
        match topic {
            WatchTopic::HostStatus => env
                .app
                .session_hub()
                .ensure_session_ready("a")
                .await
                .unwrap(),
            WatchTopic::PairedDevices => {
                pair_and_admit_remote(&env, "paired", PairedDeviceKind::Client);
                env.app.notify_devices_updated();
            }
            WatchTopic::SessionsSummary => rename(&env, "new"),
            _ => unreachable!(),
        }
        assert!(matches!(next(&mut rx).await, ServerFrame::Welcome { .. }));
        let before = state(next(&mut rx).await, 1);
        let after = state(next(&mut rx).await, 2);
        match (before, after) {
            (WatchState::HostStatus(a), WatchState::HostStatus(b)) => {
                assert_eq!((a.active_sessions, b.active_sessions), (0, 1));
            }
            (WatchState::PairedDevices(a), WatchState::PairedDevices(b)) => {
                assert_eq!((a.len(), b.len()), (0, 1));
            }
            (WatchState::SessionsSummary(a), WatchState::SessionsSummary(b)) => {
                assert_eq!(a[0].title, None);
                assert_eq!(b[0].title.as_deref(), Some("new"));
            }
            _ => panic!("topic changed"),
        }
        env.shutdown.cancel();
        timeout(DEADLINE, task).await.unwrap().unwrap();
        env.app.shutdown_sessions().await;
    }
}

#[tokio::test]
async fn issue_532_slow_subscriber_converges_independently() {
    let env = fixture();
    let (_tx, mut slow, task) = blocked_first(&env, WatchTopic::SessionsSummary, false).await;
    let (tx, mut fast) = connect_local_owner(&env).await;
    tx.send(watch(WatchTopic::SessionsSummary)).await.unwrap();
    let initial = sessions(next(&mut fast).await, 1);
    rename(&env, "middle");
    assert_eq!(
        sessions(next(&mut fast).await, 2)[0].title.as_deref(),
        Some("middle")
    );
    rename(&env, "last");
    let latest = sessions(next(&mut fast).await, 3);
    assert_eq!(latest[0].title.as_deref(), Some("last"));
    assert!(matches!(next(&mut slow).await, ServerFrame::Welcome { .. }));
    assert_eq!(sessions(next(&mut slow).await, 1), initial);
    assert_eq!(sessions(next(&mut slow).await, 2), latest);
    env.shutdown.cancel();
    timeout(DEADLINE, task).await.unwrap().unwrap();
}

#[tokio::test]
async fn issue_532_backpressure_cannot_outlive_cancel_or_revocation() {
    for remote in [false, true] {
        let env = fixture();
        let (_tx, mut rx, task) = blocked_first(&env, WatchTopic::SessionsSummary, remote).await;
        if remote {
            let grant = owner(&env);
            assert_eq!(
                env.app
                    .trust()
                    .revoke_device(grant.admin_token().unwrap(), "slow"),
                Ok(true)
            );
        } else {
            env.shutdown.cancel();
        }
        assert!(matches!(next(&mut rx).await, ServerFrame::Welcome { .. }));
        timeout(DEADLINE, task).await.unwrap().unwrap();
        while let Some(frame) = timeout(DEADLINE, rx.recv()).await.unwrap() {
            assert!(matches!(frame, ServerFrame::Goodbye { .. }));
        }
        env.shutdown.cancel();
    }
}

fn owner(env: &TestEnv) -> crate::domain::trust::ConnectionGrant {
    env.app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap()
}

#[tokio::test]
async fn issue_532_catalog_errors_and_unversioned_reads_never_stick() {
    let env = fixture();
    let grant = owner(&env);
    let read = grant.read_token().unwrap();
    let list = || env.app.session_list(read, SessionListParams::default());
    let reads = &env.store.catalog_reads;
    env.store.fail_catalog_read.store(true, Ordering::SeqCst);
    assert_eq!(
        list().await.unwrap_err(),
        ContractErrorCategory::InternalUnavailable
    );
    env.store.fail_catalog_read.store(false, Ordering::SeqCst);
    assert_eq!(list().await.unwrap().sessions.len(), 1);
    assert_eq!(reads.count("active"), 2);
    env.store.unversioned.store(true, Ordering::SeqCst);
    assert_eq!(list().await.unwrap().sessions.len(), 1);
    env.store.delete_session_hard("a").unwrap();
    assert!(list().await.unwrap().sessions.is_empty());
    assert_eq!(reads.count("active"), 4);
    assert_eq!(reads.count("workspaces"), 4);
}

#[tokio::test]
async fn issue_532_cached_rows_keep_live_and_retained_session_capabilities() {
    let env = fixture();
    let grant = owner(&env);
    let read = grant.read_token().unwrap();
    let probe = &env.harness_probe;
    let hub = env.app.session_hub();
    recovery_tests::seed_root(&env.store, "b");
    let list = || env.app.session_list(read, SessionListParams::default());
    assert_eq!(list().await.unwrap().sessions.len(), 2);
    assert_eq!(probe.capability_calls.load(Ordering::SeqCst), 1);
    *probe.default_model.lock().unwrap() = Some("live".into());
    hub.ensure_session_ready("a").await.unwrap();
    *probe.default_model.lock().unwrap() = Some("retained".into());
    hub.update_session_config(auriga_contract::SessionConfigUpdateParams {
        session_id: "b".into(),
        model: Some("chosen".into()),
        permission_mode: None,
        session_options: std::collections::BTreeMap::new(),
    })
    .await
    .unwrap();
    hub.unload_session("b").await;
    *probe.default_model.lock().unwrap() = Some("fallback".into());
    let calls = probe.capability_calls.load(Ordering::SeqCst);
    let rows = list().await.unwrap().sessions;
    assert_eq!(rows[0].capabilities.default_model.as_deref(), Some("live"));
    assert_eq!(
        rows[1].capabilities.default_model.as_deref(),
        Some("retained")
    );
    assert_eq!(rows[1].model.as_deref(), Some("chosen"));
    assert_eq!(
        env.app
            .read_watch_snapshot(&grant, WatchTopic::SessionsSummary)
            .await
            .unwrap(),
        WatchState::SessionsSummary(rows)
    );
    assert_eq!(probe.capability_calls.load(Ordering::SeqCst), calls);
    assert_eq!(env.store.catalog_reads.count("active"), 1);
    assert_eq!(probe.start_calls.load(Ordering::SeqCst), 0);
    assert_eq!(probe.resume_calls.load(Ordering::SeqCst), 0);
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn issue_532_warm_cache_cannot_expand_reader_scope() {
    let env = fixture();
    let grant = owner(&env);
    env.app
        .read_watch_snapshot(&grant, WatchTopic::SessionsSummary)
        .await
        .unwrap();
    let relay = pair_and_admit_remote(
        &env,
        "relay",
        PairedDeviceKind::Notifier {
            notifier_scope_id: 42,
        },
    );
    for (tx, mut rx) in [
        connect_local_admin(&env).await,
        connect_remote_with_grant(&env, relay, ClientKind::RemoteNotifierRelay).await,
    ] {
        send_list(&tx, "denied", false).await;
        assert!(matches!(
            next(&mut rx).await,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
        tx.send(watch(WatchTopic::SessionsSummary)).await.unwrap();
        assert!(matches!(
            next(&mut rx).await,
            ServerFrame::SubscriptionRejected {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
    }
    assert_eq!(env.store.catalog_reads.count("active"), 1);
    assert_eq!(env.harness_probe.capability_calls.load(Ordering::SeqCst), 1);
    env.shutdown.cancel();
}

#[tokio::test]
async fn issue_532_unchanged_recheck_and_unsubscribe_while_update_queued() {
    let env = fixture();
    let (tx, mut rx, task) = blocked_first(&env, WatchTopic::SessionsSummary, false).await;
    env.app.session_hub().notify_watch_updated();
    assert!(matches!(next(&mut rx).await, ServerFrame::Welcome { .. }));
    let read = || timeout(DEADLINE, env.harness_probe.capability_read.notified());
    // 相同内容的复读不能占用修订号。让首帧继续占满队列，再触发一次真实变化。
    read().await.unwrap();
    rename(&env, "pending");
    read().await.unwrap();
    tx.send(ClientFrame::Unsubscribe {
        subscription_id: "sub".into(),
    })
    .await
    .unwrap();
    drop(timeout(DEADLINE, tx.reserve()).await.unwrap().unwrap());
    assert_eq!(sessions(next(&mut rx).await, 1)[0].title, None);
    assert!(matches!(
        next(&mut rx).await,
        ServerFrame::SubscriptionClosed {
            reason: auriga_contract::SubscriptionCloseReason::Unsubscribed,
            ..
        }
    ));
    tx.send(watch(WatchTopic::SessionsSummary)).await.unwrap();
    assert_eq!(
        sessions(next(&mut rx).await, 1)[0].title.as_deref(),
        Some("pending")
    );
    rename(&env, "new subscription");
    assert_eq!(
        sessions(next(&mut rx).await, 2)[0].title.as_deref(),
        Some("new subscription")
    );
    env.shutdown.cancel();
    timeout(DEADLINE, task).await.unwrap().unwrap();
}
