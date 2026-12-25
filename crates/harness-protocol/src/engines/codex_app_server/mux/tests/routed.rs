use super::*;

fn dispatcher() -> MuxInboundDispatcher {
    MuxInboundDispatcher {
        runtime_handle: Handle::current(),
        stdin_queue: StdinWriterQueue::new(64),
        conn_cancel: CancellationToken::new(),
        core: Arc::new(MuxRouterCore::new()),
    }
}

fn bind(
    d: &MuxInboundDispatcher,
    root: &str,
    config: CodexThreadRouteConfig,
    observer: Option<CodexRoutedNotificationObserver>,
) -> (
    CodexThreadRouteHandle,
    mpsc::Receiver<CodexRoutedNotification>,
) {
    bind_frames(d, root, config, observer, false)
}

fn bind_frames(
    d: &MuxInboundDispatcher,
    root: &str,
    config: CodexThreadRouteConfig,
    observer: Option<CodexRoutedNotificationObserver>,
    preserve_unknown: bool,
) -> (
    CodexThreadRouteHandle,
    mpsc::Receiver<CodexRoutedNotification>,
) {
    let (slot, rx) = d
        .core
        .allocate_routed_slot(config, observer, preserve_unknown)
        .expect("routed");
    let guard = RouteRegistrationGuard::new(
        Arc::clone(&d.core),
        d.stdin_queue.clone(),
        d.conn_cancel.clone(),
        slot,
    );
    guard.hook()(root);
    (guard.finish().expect("registered"), rx)
}

fn delta(thread: &str) -> CodexServerNotification {
    CodexServerNotification::AgentMessageDelta {
        thread_id: thread.into(),
        turn_id: "turn".into(),
        item_id: "item".into(),
        delta: "private-body".into(),
    }
}

fn unknown(d: &mut MuxInboundDispatcher, thread: &str) {
    let line = format!(
        r#" {{"method":"private-method","params":{{"threadId":"{thread}"}},"x":"private-content"}} "#
    );
    d.on_notification_frame(
        CodexServerNotification::Unknown {
            method: "private-method".to_owned(),
            thread_id: Some(thread.to_owned()),
        },
        line.as_bytes(),
    );
}

#[tokio::test]
async fn ndc_011_old_binding_pending_delivery_never_enters_replacement() {
    use crate::engines::codex_app_server::notification::frame_counts;
    let (copies, releases) = frame_counts();
    let mut d = dispatcher();
    let other = MuxInboundDispatcher {
        runtime_handle: Handle::current(),
        stdin_queue: d.stdin_queue.clone(),
        conn_cancel: d.conn_cancel.clone(),
        core: Arc::clone(&d.core),
    };
    let replacement = Arc::new(Mutex::new(None));
    let next = Arc::clone(&replacement);
    let step = AtomicU64::new(0);
    let observer = Arc::new(move |n: &CodexRoutedNotification| {
        assert!(n.unknown_frame().is_some());
        if step.fetch_add(1, Ordering::SeqCst) == 1 {
            // 同步观察器是判定完成至入队间的屏障。重绑还验证已释放路由锁。
            let slot = other.core.lookup_active_slot("A").unwrap();
            other
                .core
                .unregister_slot(slot.slot_id, &other.stdin_queue, &other.conn_cancel, None);
            *next.lock().unwrap() =
                Some(bind(&other, "A", CodexThreadRouteConfig::default(), None));
        }
    });
    let (old, mut backlog) = bind_frames(
        &d,
        "A",
        CodexThreadRouteConfig::default(),
        Some(observer),
        true,
    );
    unknown(&mut d, "A");
    unknown(&mut d, "A");
    let (fresh, mut rx) = replacement.lock().unwrap().take().unwrap();
    assert!(rx.is_empty() && backlog.is_closed() && !old.is_registered());
    let first = backlog.try_recv().unwrap();
    assert!(old.matches_notification(&first) && !fresh.matches_notification(&first));
    assert!(!format!("{first:?} {first:#?}").contains("private"));
    assert!(first.unknown_frame().is_some() && backlog.is_empty());
    unknown(&mut d, "A");
    let second = rx.try_recv().unwrap();
    assert!(fresh.matches_notification(&second) && second.unknown_frame().is_none());
    assert_eq!(frame_counts(), (copies + 2, releases + 1));
    drop(first);
    assert_eq!(frame_counts(), (copies + 2, releases + 2));
}

#[tokio::test]
async fn ndc_013_routed_pipe_checks_reserved_fields_before_delivery() {
    for preserve in [false, true] {
        let d = dispatcher();
        let (a, mut rx) = bind_frames(&d, "A", pending_config(), None, preserve);
        let (b, other) = bind_frames(&d, "B", pending_config(), None, true);
        crate::engines::codex_app_server::connection::assert_envelope_delivery(
            d,
            preserve,
            |wire| {
                let item = rx.try_recv().unwrap();
                assert!(a.matches_notification(&item));
                assert!(
                    item.unknown_frame() == preserve.then_some(wire),
                    "routed frame mismatch"
                );
                assert!(rx.is_empty() && other.is_empty());
            },
        );
        a.unregister();
        b.unregister();
    }
}

#[tokio::test]
async fn ndc_012_compatibility_fallback_has_no_route_or_raw_copy() {
    use crate::engines::codex_app_server::notification::frame_counts;
    let mut d = dispatcher();
    let (a, mut rx) = bind_frames(&d, "A", pending_config(), None, true);
    let (b, other) = bind(&d, "B", pending_config(), None);
    let before = frame_counts();
    for method in ["turn/started", "item/agentMessage/delta"] {
        d.on_notification_frame(
            CodexServerNotification::parse(method, None).unwrap(),
            b"private",
        );
        assert!(rx.is_empty() && other.is_empty());
        assert_eq!(frame_counts(), before);
    }
    unknown(&mut d, "A");
    let delivered = rx.try_recv().unwrap();
    assert!(delivered.unknown_frame().is_some());
    assert_eq!(frame_counts(), (before.0 + 1, before.1));
    drop(delivered);
    assert_eq!(frame_counts(), (before.0 + 1, before.1 + 1));
    a.unregister();
    b.unregister();
}

#[tokio::test]
async fn ndc_013_unmatched_default_known_and_full_or_closed_routes_release_buffers() {
    use crate::engines::codex_app_server::notification::frame_counts;
    for closed in [true, false] {
        let mut d = dispatcher();
        let (a, rx) = bind_frames(&d, "A", pending_config(), None, true);
        let (b, mut healthy) = bind(&d, "B", pending_config(), None);
        let (copies, releases) = frame_counts();
        unknown(&mut d, "unregistered");
        unknown(&mut d, "B");
        assert!(healthy.try_recv().unwrap().unknown_frame().is_none());
        d.on_notification_frame(delta("A"), b"known");
        let mut rx = rx;
        assert!(rx.try_recv().unwrap().unknown_frame().is_none());
        assert_eq!(frame_counts(), (copies, releases));
        if closed {
            drop(rx);
            unknown(&mut d, "A");
            assert_eq!(frame_counts(), (copies + 1, releases + 1));
        } else {
            for _ in 0..=rx.max_capacity() {
                unknown(&mut d, "A");
            }
            assert_eq!(frame_counts(), (copies + 17, releases + 1));
            drop(rx);
            assert_eq!(frame_counts(), (copies + 17, releases + 17));
        }
        let final_counts = frame_counts();
        unknown(&mut d, "A");
        assert_eq!(frame_counts(), final_counts);
        assert!(!a.is_registered() && b.is_registered());
        pending_pair(&mut d, "B", 100);
        assert_eq!(b.pending_interactive_count(), 2);
        d.on_notification(delta("B"));
        assert!(healthy.try_recv().is_ok());
        b.unregister();
        assert_eq!(b.pending_interactive_count(), 0);
    }
}

fn same_notification(left: &CodexServerNotification, right: &CodexServerNotification) -> bool {
    use CodexServerNotification as N;
    match (left, right) {
        (
            N::ItemStarted {
                thread_id,
                turn_id,
                item,
            },
            N::ItemStarted {
                thread_id: t,
                turn_id: u,
                item: i,
            },
        )
        | (
            N::ItemCompleted {
                thread_id,
                turn_id,
                item,
            },
            N::ItemCompleted {
                thread_id: t,
                turn_id: u,
                item: i,
            },
        ) => (thread_id, turn_id, item) == (t, u, i),
        (
            N::AgentMessageDelta {
                thread_id,
                turn_id,
                item_id,
                delta,
            },
            N::AgentMessageDelta {
                thread_id: t,
                turn_id: u,
                item_id: i,
                delta: s,
            },
        ) => (thread_id, turn_id, item_id, delta) == (t, u, i, s),
        _ => false,
    }
}

fn assert_redacted(r: &CodexRoutedNotification) {
    for text in [format!("{r:?}"), format!("{r:#?}")] {
        for marker in [
            "private-body",
            "item_collab",
            "turn_collab",
            "private-child",
            "private-root",
        ] {
            assert!(!text.contains(marker), "notification debug leaked a field");
        }
    }
}

#[tokio::test]
async fn routed_confirmed_receivers_and_redacted_original() {
    let mut d = dispatcher();
    let (b, mut b_rx) = bind(&d, "B", CodexThreadRouteConfig::default(), None);
    d.on_notification(make_collab_notif("B", "B", &["Y"]));
    assert!(
        b_rx.try_recv().expect("B").confirmed_receivers().unwrap() == ["Y"],
        "foreign binding"
    );
    let history = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&history);
    let core = Arc::downgrade(&d.core);
    let observer = Arc::new(move |r: &CodexRoutedNotification| {
        let core = core.upgrade().expect("core");
        let slot = core.lookup_active_slot("A").expect("A");
        let NotificationChannel::Routed { tx, .. } = &slot.notifications else {
            panic!("wrong queue")
        };
        let guard = tx.try_lock().expect("unlocked sender");
        assert_eq!(guard.as_ref().unwrap().capacity(), 1024);
        if r.confirmed_receivers().is_some_and(|ids| ids.len() == 3) {
            for child in ["X", "Z", "K"] {
                assert!(Arc::ptr_eq(&slot, &core.lookup_active_slot(child).unwrap()));
            }
            assert!(!Arc::ptr_eq(&slot, &core.lookup_active_slot("Y").unwrap()));
        }
        seen.lock()
            .unwrap()
            .push((r.confirmed.clone(), r.notification().clone()));
    });
    let (a, mut rx) = bind(&d, " A ", CodexThreadRouteConfig::default(), Some(observer));
    let mut check = |notif: CodexServerNotification, expected: Option<&[&str]>| {
        let original = notif.clone();
        d.on_notification(notif);
        let r = rx.try_recv().expect("single delivery");
        assert!(rx.try_recv().is_err());
        assert!(a.matches_notification(&r) && !b.matches_notification(&r));
        let want = expected.map(|ids| ids.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>());
        assert!(
            r.confirmed_receivers() == want.as_deref(),
            "unexpected confirmed receivers"
        );
        assert!(same_notification(r.notification(), &original));
        let mut observations = history.lock().unwrap();
        assert_eq!(observations.len(), 1);
        let (ids, native) = observations.pop().unwrap();
        assert!(ids == want && same_notification(&native, &original));
        assert_redacted(&r);
    };
    check(make_collab_notif("A", "A", &["K"]), Some(&["K"]));
    let sample = make_collab_notif(
        " A",
        "A ",
        &[" Z ", "Y", "K", "X", "Z", " X ", "", " ", "A", "B"],
    );
    check(sample.clone(), Some(&["Z", "K", "X"]));
    let CodexServerNotification::ItemStarted {
        thread_id,
        turn_id,
        item,
    } = sample
    else {
        unreachable!()
    };
    check(
        CodexServerNotification::ItemCompleted {
            thread_id,
            turn_id,
            item,
        },
        Some(&["Z", "K", "X"]),
    );
    for (outer, sender, ids) in [
        ("K", "K", &["K", "A"][..]),
        ("A", "A", &["B", "Y"]),
        ("A", "B", &["forged"]),
        ("A", "A", &[]),
    ] {
        check(make_collab_notif(outer, sender, ids), Some(&[]));
    }
    check(
        make_collab_notif("A", "private-root", &["private-child"]),
        Some(&[]),
    );
    check(
        make_collab_notif("A", "A", &["private-child"]),
        Some(&["private-child"]),
    );
    check(delta(" X "), None);
    d.on_notification(make_collab_notif("absent", "A", &["phantom"]));
    assert!(!d.core.is_thread_bound("forged") && !d.core.is_thread_bound("phantom"));
    assert!(
        rx.try_recv().is_err() && b_rx.try_recv().is_err() && history.lock().unwrap().is_empty()
    );
    assert!(b.owns_subagent("Y") && !a.owns_subagent("Y"));
}

#[tokio::test]
async fn observe_notification_rejects_mismatched_outer_thread_source() {
    let mut d = dispatcher();
    let (root, mut rx) = bind(&d, "root-1", CodexThreadRouteConfig::default(), None);
    d.on_notification(make_collab_notif(
        "external-rogue-thread",
        "root-1",
        &["rogue-child"],
    ));
    assert!(rx.try_recv().is_err() && !root.owns_thread("rogue-child"));
    d.on_notification(make_collab_notif("root-1", "root-1", &["real-child"]));
    assert!(root.owns_subagent("real-child"));
    assert!(
        rx.try_recv().unwrap().confirmed_receivers().unwrap() == ["real-child"],
        "missing child"
    );
}

#[tokio::test]
async fn routed_delayed_result_matches_old_allocation_only() {
    let mut d = dispatcher();
    let (old, mut rx) = bind(&d, "A", CodexThreadRouteConfig::default(), None);
    let weak = Arc::downgrade(&old.slot);
    d.on_notification(make_collab_notif("A", "A", &["X"]));
    old.unregister();
    let (new, _rx) = bind(&d, "A", CodexThreadRouteConfig::default(), None);
    d.on_notification(make_collab_notif("A", "A", &["X"]));
    let other = dispatcher();
    let (foreign, _) = bind(&other, "A", CodexThreadRouteConfig::default(), None);
    let saved = rx.try_recv().expect("queued before close");
    assert!(old.matches_notification(&saved) && !old.is_registered());
    assert!(!new.matches_notification(&saved) && !foreign.matches_notification(&saved));
    drop(old);
    assert!(weak.upgrade().is_none() && saved.confirmed_receivers().unwrap() == ["X"]);
}

#[tokio::test]
async fn routed_observer_can_unregister_and_rebind_without_redelivery() {
    let mut d = dispatcher();
    let core = Arc::clone(&d.core);
    let queue = d.stdin_queue.clone();
    let cancel = d.conn_cancel.clone();
    let replacement = Arc::new(Mutex::new(None));
    let next = Arc::clone(&replacement);
    let observer = Arc::new(move |_: &CodexRoutedNotification| {
        let slot = core
            .lookup_active_slot("X")
            .expect("child already registered");
        core.unregister_slot(slot.slot_id, &queue, &cancel, None);
        *next.lock().unwrap() = Some(make_handle_for_test(
            &core,
            &queue,
            &cancel,
            "A",
            CodexThreadRouteConfig::default(),
        ));
    });
    let (a, rx) = bind(&d, "A", CodexThreadRouteConfig::default(), Some(observer));
    d.on_notification(make_collab_notif("A", "A", &["X"]));
    let (new, mut new_rx) = replacement.lock().unwrap().take().expect("replacement");
    assert!(rx.is_closed() && rx.is_empty() && !a.is_registered());
    assert!(new.is_registered() && new_rx.try_recv().is_err() && !new.owns_subagent("X"));
    d.on_notification(delta("A"));
    assert!(new_rx.try_recv().is_ok());
}

fn pending_pair(d: &mut MuxInboundDispatcher, thread: &str, base: u64) {
    for (id, method) in [
        (base, "item/commandExecution/requestApproval"),
        (base + 1, "item/tool/requestUserInput"),
    ] {
        let params = serde_json::json!({"threadId":thread,"turnId":"turn","itemId":"item",
            "questions":[{"id":"q","question":"Pick?"}]});
        d.on_server_request(
            RawValue::from_string(id.to_string()).unwrap(),
            RpcCorrelationId::U64(id),
            method,
            Some(&RawValue::from_string(params.to_string()).unwrap()),
        );
    }
}

fn pending_config() -> CodexThreadRouteConfig {
    CodexThreadRouteConfig {
        event_channel_capacity: 1,
        approval_handler: Some(Arc::new(|_| Box::pin(std::future::pending()))),
        user_input_handler: Some(Arc::new(|_| Box::pin(std::future::pending()))),
        ..Default::default()
    }
}

#[tokio::test]
async fn routed_pending_requests_close_only_their_route() {
    for mode in ["unregister", "drop", "full", "receiver", "transport"] {
        let mut d = dispatcher();
        let (a, rx) = bind(&d, "A", pending_config(), None);
        let (b, mut healthy) = bind(&d, "B", pending_config(), None);
        pending_pair(&mut d, "A", 11);
        pending_pair(&mut d, "B", 21);
        let count = a.subscribe_pending_interactive();
        let tokens: Vec<_> = d
            .core
            .table
            .lock()
            .unwrap()
            .in_flight_requests
            .values()
            .filter(|entry| entry.slot_id == a.slot.slot_id)
            .map(|entry| entry.req_cancel.clone())
            .collect();
        assert_eq!(
            (*count.borrow(), tokens.len(), b.pending_interactive_count()),
            (2, 2, 2)
        );
        match mode {
            "unregister" => a.unregister(),
            "drop" => drop(a),
            "full" => {
                assert_eq!(rx.max_capacity(), 16);
                for _ in 0..16 {
                    d.on_notification(delta("A"));
                }
                assert!(a.is_registered() && rx.len() == 16);
                d.on_notification(delta("A"));
                assert!(rx.is_closed() && !a.is_registered());
            }
            "receiver" => {
                drop(rx);
                d.on_notification(delta("A"));
            }
            "transport" => d.on_transport_closed(&DriverError::LineTooLarge { limit: 4_194_304 }),
            _ => unreachable!(),
        }
        assert_eq!(*count.borrow(), 0);
        assert!(tokens.iter().all(CancellationToken::is_cancelled));
        if mode == "transport" {
            assert!(
                healthy.is_closed() && !b.is_registered() && b.pending_interactive_count() == 0
            );
        } else {
            assert!(b.is_registered() && b.pending_interactive_count() == 2);
            d.on_notification(delta("B"));
            assert!(healthy.try_recv().is_ok());
            for id in [21, 22] {
                d.on_notification(CodexServerNotification::ServerRequestResolved {
                    thread_id: "B".into(),
                    request_id: RpcCorrelationId::U64(id),
                });
            }
            assert_eq!(b.pending_interactive_count(), 0);
        }
        tokio::task::yield_now().await;
        // 队尾哨兵使漏回、重回都可检测，缺失回执不会阻塞测试。
        d.stdin_queue.push_line(b"{}".to_vec()).unwrap();
        let mut replies = BTreeMap::new();
        for _ in 0..=2 {
            let frame = pop_n_json_lines(&d.stdin_queue, 1).remove(0);
            if frame == serde_json::json!({}) {
                break;
            }
            assert!(
                replies
                    .insert(frame["id"].as_u64().unwrap(), frame)
                    .is_none()
            );
        }
        if mode == "transport" {
            assert!(replies.is_empty());
        } else {
            assert_eq!(replies.len(), 2);
            assert!(
                replies[&11]["result"]["decision"] == "cancel",
                "approval cancellation"
            );
            assert!(
                replies[&12]["result"]["answers"] == serde_json::json!({}),
                "question cancellation"
            );
        }
    }
}
