use super::*;
use crate::ingress::open_in_process_channel;
use auriga_contract::{EmptyCommandParams, SubscriptionCloseReason};

#[tokio::test]
async fn sess_064_cold_cursor_limit_rejects_before_recovery_and_disconnect_releases_all() {
    let state = Arc::new(Cp1TestHarnessState::default());
    state
        .lifecycles_by_harness
        .lock()
        .unwrap()
        .insert("codex".into(), HarnessNativeLifecycle::SharedServer);
    let mut cfg = AppConfig::new("node-534-subscriptions");
    cfg.policy.idle_reclaim_seconds = 0;
    let (app, trust) = build_424_app(
        cfg,
        state.clone(),
        Arc::new(CountingSnapshotSink::default()),
    );
    let owner = owner_grant(&trust);
    let mut roots = Vec::new();
    for i in 0..17 {
        let sid = create_session_id(&app, &owner, &format!("cold-{i}"), "codex", None, None).await;
        app.unload_session(&sid).await;
        roots.push(sid);
    }
    let result =
        tokio::time::timeout(Duration::from_secs(10), browse_cold_roots(&app, &roots)).await;
    app.shutdown_sessions().await;
    result.unwrap();
    assert!(state.start_with_config_calls.lock().unwrap().is_empty());
    assert_eq!(state.resume_calls.load(Ordering::SeqCst), 0);
    assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 0);
}

async fn browse_cold_roots(app: &Arc<ControlPlaneApp>, roots: &[String]) {
    let hub = app.session_hub();
    assert_eq!(hub.active_session_count().await, 0);
    let (tx, mut rx) = open_in_process_channel(
        app.clone(),
        ConnectionRegistry::new(),
        CancellationToken::new(),
    );
    let subscribe = |index: usize| ClientFrame::Subscribe {
        subscription_id: format!("sub-{index}"),
        target: SubscriptionTarget::CursorStream {
            stream_id: roots[index].clone(),
            resume_cursor: None,
        },
    };
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .unwrap();
    assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
    for i in 0..17 {
        tx.send(subscribe(i)).await.unwrap();
    }
    assert!(matches!(rx.recv().await,
        Some(ServerFrame::SubscriptionRejected {
            subscription_id, category: ContractErrorCategory::InvalidRequest, ..
        }) if subscription_id == "sub-16"
    ));
    assert!(
        roots[..16]
            .iter()
            .all(|sid| hub.active_instance(sid).is_some())
    );
    assert_eq!(hub.active_instance(&roots[16]), None);
    assert_eq!(hub.recovery_waiters(&roots[16]), 0);

    let mut watch = hub.subscribe_watch_revisions();
    tx.send(ClientFrame::Unsubscribe {
        subscription_id: "sub-0".into(),
    })
    .await
    .unwrap();
    assert!(matches!(rx.recv().await,
        Some(ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Unsubscribed })
        if subscription_id == "sub-0"
    ));
    while hub.live_summaries().contains_key(&roots[0]) {
        watch.changed().await.unwrap();
    }
    tx.send(subscribe(16)).await.unwrap();
    // 同一连接按序处理订阅和下一条请求，状态回执确认重试已挂接。
    tx.send(ClientFrame::Command {
        request_id: "after-retry".into(),
        command: CommandPayload::HostStatus(EmptyCommandParams::default()),
    })
    .await
    .unwrap();
    assert!(matches!(rx.recv().await, Some(ServerFrame::CommandResult {
            outcome: CommandOutcome::Ok { response: CommandResponse::HostStatus(status) }, ..
        }) if status.active_sessions == 16));
    assert!(
        roots[1..]
            .iter()
            .all(|sid| hub.active_instance(sid).is_some())
    );
    assert!(roots.iter().all(|sid| !hub.lru_contains(sid)));

    drop(tx);
    assert!(rx.recv().await.is_none());
    while !hub.live_summaries().is_empty() {
        watch.changed().await.unwrap();
    }
    assert_eq!(hub.active_session_count().await, 0);
}
