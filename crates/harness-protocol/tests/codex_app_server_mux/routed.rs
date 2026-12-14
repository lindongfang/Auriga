use super::{
    Arc, AtomicU64, BTreeMap, BufRead, CodexApprovalDecision, CodexMultiplexClient,
    CodexMultiplexConfig, CodexServerNotification, CodexThreadRouteConfig, DriverError, Duration,
    ManagedProcessRegistry, Ordering, Path, PathBuf, TempTestDir, ThreadResumeParams,
    ThreadStartParams, Write, build_rt, complete_mock_handshake, connect_codex_multiplex_client,
    json, mock_spec, read_logged_stdin_values, read_next_json, timeout,
    wait_for_logged_response_id, wait_until_pid_exited, write_json_line,
};
use auriga_harness_protocol::{
    CodexRoutedNotificationObserver, CodexThreadItem, CodexThreadRouteHandle,
};

const WAIT: Duration = Duration::from_secs(4);

pub(super) fn serve(reader: &mut impl BufRead, out: &mut impl Write, log: Option<&Path>) {
    complete_mock_handshake(reader, out, log);
    let mut late = Vec::new();
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            continue;
        };
        let root = msg["params"]["cwd"].as_str().unwrap_or_default();
        let id = &msg["id"];
        if matches!(root, "cancelled" | "timed-out") {
            late.push(json!({"id":id,"result":{"thread":{"id":root}}}));
            continue;
        }
        for response in late.drain(..) {
            write_json_line(out, &response);
        }
        let returned = match root {
            "blank" => " ",
            "collision" => "legacy",
            _ if method == "thread/resume" => " ",
            _ => root,
        };
        let response = json!({"id":id,"result":{"thread":{"id":returned}}});
        if matches!(root, "blank" | "collision") {
            write_json_line(out, &response);
            continue;
        }
        let child = format!("sub-{root}");
        let delegation = json!({"method":"item/started","params":{"threadId":root,"turnId":"t",
            "item":{"type":"collabAgentToolCall","id":"d","tool":"spawnAgent","status":"inProgress",
                "senderThreadId":root,"receiverThreadIds":[child,"legacy",child]}}});
        let interaction = json!({"id":child,"method":"item/commandExecution/requestApproval",
            "params":{"threadId":child,"itemId":"i","turnId":"t"}});
        let batch = format!("{response}\n{delegation}\n{interaction}\n");
        out.write_all(batch.as_bytes())
            .expect("write adjacent frames");
        out.flush().expect("flush batch");
    }
}

fn start(cwd: &str) -> ThreadStartParams {
    ThreadStartParams {
        cwd: Some(cwd.into()),
        ..Default::default()
    }
}

fn resume(cwd: &str) -> ThreadResumeParams {
    ThreadResumeParams {
        thread_id: cwd.into(),
        cwd: Some(cwd.into()),
        extra: BTreeMap::new(),
    }
}

fn check_original(n: &CodexServerNotification, root: &str) {
    let CodexServerNotification::ItemStarted {
        item:
            CodexThreadItem::CollabAgentToolCall {
                receiver_thread_ids,
                ..
            },
        ..
    } = n
    else {
        panic!("expected delegation")
    };
    let child = format!("sub-{root}");
    assert!(
        receiver_thread_ids == &[&child, "legacy", &child],
        "original receivers"
    );
}

fn handlers(step: &Arc<AtomicU64>) -> CodexThreadRouteConfig {
    let observed = Arc::clone(step);
    let established = Arc::clone(step);
    CodexThreadRouteConfig {
        thread_established_observer: Some(Arc::new(move |_| {
            assert_eq!(established.fetch_add(1, Ordering::SeqCst), 0);
        })),
        approval_handler: Some(Arc::new(move |_| {
            assert_eq!(observed.fetch_add(1, Ordering::SeqCst), 2);
            Box::pin(async { CodexApprovalDecision::Accept })
        })),
        ..Default::default()
    }
}

async fn check_invalid(mux: &CodexMultiplexClient) {
    for observer in [
        None,
        Some(
            Arc::new(|_: &auriga_harness_protocol::CodexRoutedNotification| {})
                as CodexRoutedNotificationObserver,
        ),
    ] {
        let cfg = CodexThreadRouteConfig {
            notification_observer: Some(Arc::new(|_| panic!("mixed delivery"))),
            ..Default::default()
        };
        assert!(matches!(
            mux.thread_start_routed(&start("mixed"), cfg.clone(), observer.clone())
                .await,
            Err(DriverError::InvalidPayload { .. })
        ));
        assert!(matches!(
            mux.thread_resume_routed(&resume("mixed"), cfg, observer)
                .await,
            Err(DriverError::InvalidPayload { .. })
        ));
    }
    for root in ["blank", "collision"] {
        assert!(matches!(
            mux.thread_start_routed(&start(root), CodexThreadRouteConfig::default(), None)
                .await,
            Err(DriverError::InvalidPayload { .. })
        ));
        assert_eq!(mux.active_route_count(), 1);
    }
    assert!(matches!(
        mux.thread_resume_routed(&resume("legacy"), CodexThreadRouteConfig::default(), None)
            .await,
        Err(DriverError::InvalidPayload { .. })
    ));
    assert!(
        timeout(
            Duration::from_millis(100),
            mux.thread_start_routed(&start("cancelled"), CodexThreadRouteConfig::default(), None)
        )
        .await
        .is_err()
    );
    assert!(matches!(
        mux.thread_resume_routed(
            &resume("timed-out"),
            CodexThreadRouteConfig::default(),
            None
        )
        .await,
        Err(DriverError::Timeout { .. })
    ));
    assert_eq!(mux.active_route_count(), 1);
}

async fn exercise(mux: CodexMultiplexClient, log: PathBuf) {
    let mut handles = Vec::new();
    for root in ["legacy", "new", "resumed", "old-resumed"] {
        let step = Arc::new(AtomicU64::new(0));
        let mut cfg = handlers(&step);
        let seen = Arc::clone(&step);
        let child = format!("sub-{root}");
        let handle = if matches!(root, "legacy" | "old-resumed") {
            cfg.notification_observer = Some(Arc::new(move |n| {
                check_original(n, root);
                assert_eq!(seen.fetch_add(1, Ordering::SeqCst), 1);
            }));
            let (handle, mut rx) = if root == "legacy" {
                let (_, h, r) = mux.thread_start(&start(root), cfg).await.expect("start");
                (h, r)
            } else {
                let (_, h, r) = mux.thread_resume(&resume(root), cfg).await.expect("resume");
                (h, r)
            };
            check_original(&timeout(WAIT, rx.recv()).await.unwrap().unwrap(), root);
            assert!(rx.try_recv().is_err());
            handle
        } else {
            let observer: CodexRoutedNotificationObserver = Arc::new(move |r| {
                check_original(r.notification(), root);
                assert!(
                    r.confirmed_receivers().unwrap() == [format!("sub-{root}")],
                    "observer receivers"
                );
                assert_eq!(seen.fetch_add(1, Ordering::SeqCst), 1);
            });
            let (handle, mut rx) = if root == "new" {
                let (_, h, r) = mux
                    .thread_start_routed(&start(root), cfg, Some(observer))
                    .await
                    .expect("start");
                (h, r)
            } else {
                let (_, h, r) = mux
                    .thread_resume_routed(&resume(root), cfg, Some(observer))
                    .await
                    .expect("resume");
                (h, r)
            };
            let r = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
            assert!(handle.matches_notification(&r) && rx.try_recv().is_err());
            check_original(r.notification(), root);
            assert!(
                r.confirmed_receivers().unwrap() == std::slice::from_ref(&child),
                "queued receivers"
            );
            handle
        };
        assert!(handle.root_thread_id() == root && handle.owns_subagent(&child));
        let answer = wait_for_logged_response_id(&log, &json!(child));
        assert!(
            answer["result"]["decision"] == "accept",
            "adjacent approval"
        );
        assert_eq!(step.load(Ordering::SeqCst), 3);
        handles.push(handle);
        if root == "legacy" {
            check_invalid(&mux).await;
        }
        assert_eq!(mux.active_route_count(), handles.len());
        assert!(handles.iter().all(CodexThreadRouteHandle::is_registered));
    }
    drop(handles);
    assert_eq!(mux.active_route_count(), 0);
}

pub(super) fn run() {
    let dir = TempTestDir::new("routed");
    let log = dir.path.join("wire");
    let registry = ManagedProcessRegistry::new();
    build_rt().block_on(async {
        let mut cfg = CodexMultiplexConfig::new(mock_spec("routed", Some(&log), None, None));
        cfg.request_timeout = Duration::from_secs(2);
        let mux = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
            .await
            .expect("connect");
        let pid = mux.pid().expect("pid");
        let result = tokio::spawn(exercise(mux.clone(), log.clone())).await;
        mux.shutdown().await.expect("shutdown");
        wait_until_pid_exited(pid);
        assert!(!registry.is_pid_managed(pid));
        result.expect("routed lifecycle");
    });
    let frames = read_logged_stdin_values(&log);
    assert_eq!(frames.len(), 14);
    assert!(
        frames[0]
            == json!({"id":1,"method":"initialize","params":{
                "clientInfo":{"name":"auriga","title":"Auriga","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":false}
            }})
            && frames[1] == json!({"method":"initialized"}),
        "handshake shape"
    );
    let raw = std::fs::read_to_string(&log).expect("protocol capture");
    let lines = raw.lines().filter(|line| !line.is_empty()).skip(2);
    let mut requests = Vec::new();
    let mut replies = std::collections::BTreeSet::new();
    for (f, line) in frames[2..].iter().zip(lines) {
        if let Some(method) = f["method"].as_str() {
            let p = &f["params"];
            let cwd = p["cwd"].as_str().expect("cwd");
            let params = if method == "thread/resume" {
                json!({"threadId":cwd,"cwd":cwd})
            } else {
                json!({"cwd":cwd})
            };
            assert!(
                f == &json!({"id":requests.len()+2,"method":method,"params":params}),
                "request identity or parameters"
            );
            requests.push((method, cwd));
        } else {
            let id = f["id"].as_str().expect("reply id");
            assert!(replies.insert(id), "duplicate reply");
            assert!(
                line == format!(r#"{{"id":{},"result":{{"decision":"accept"}}}}"#, json!(id)),
                "approval reply bytes"
            );
        }
    }
    assert!(
        replies == ["sub-legacy", "sub-new", "sub-resumed", "sub-old-resumed"].into(),
        "reply identities"
    );
    assert!(
        requests
            == [
                ("thread/start", "legacy"),
                ("thread/start", "blank"),
                ("thread/start", "collision"),
                ("thread/start", "cancelled"),
                ("thread/resume", "timed-out"),
                ("thread/start", "new"),
                ("thread/resume", "resumed"),
                ("thread/resume", "old-resumed"),
            ],
        "unexpected request sequence"
    );
}
