//! NDC-010..013 验证从子进程标准输出到唯一通知队列的逐字节交付。
use super::{
    Arc, AtomicU64, BTreeMap, BufRead, CodexAppServerLaunchConfig, CodexMultiplexConfig,
    CodexServerNotification, CodexThreadRouteConfig, DriverError, Duration, MAX_CODEX_LINE_BYTES,
    ManagedProcessRegistry, Mutex, Ordering, Path, TempTestDir, ThreadListParams,
    ThreadResumeParams, ThreadStartParams, Write, build_rt, complete_mock_handshake,
    connect_codex_app_server, connect_codex_multiplex_client, fs, json, mock_spec, read_next_json,
    timeout, wait_for_logged_response_id, write_json_line,
};
use auriga_harness_protocol::{
    CodexRoutedNotificationObserver, ThreadArchiveParams, ThreadDeleteParams, TurnInterruptParams,
    connect_codex_app_server_with_unknown_frames,
};
use std::fmt::Write as _;

const WAIT: Duration = Duration::from_secs(10);
const ABSENT: &str = "  {\"method\":\"private/future\"} \t";
const NULL: &str = "\t{\"params\":null,\"method\":\"private/future\"} ";
const POSITIONAL: &str = r#"{"jsonrpc":"2.0","method":"private/future","params":["A"]}"#;
const KNOWN_WITHOUT_PARAMS: &str = concat!(
    "{\"method\":\"turn/started\"}\n{\"method\":\"turn/\\u0073tarted\",\"params\":null}\n",
    "{\"method\":\"item/agentMessage/delta\"}\n{\"method\":\"item/agentMessage/delta\",\"params\":null}\n",
);
const FALLBACK_METHODS: [&str; 4] = [
    "turn/started",
    "turn/started",
    "item/agentMessage/delta",
    "item/agentMessage/delta",
];

fn original(id: &str) -> String {
    format!(
        " \t{{\"jsonrpc\":\"2\\u002e0\",\"ext\":null,\"x\":\"private-top\",\"m\\u0065thod\":\"private/future\", \"params\":{{\"threadId\":\"{id}\",\"private-body\":[900719925474099312345,1.20e+03,\"a\u{2028}b\u{2029}c\"]}}}} \t"
    )
}

fn single_batch(out: &mut impl Write) {
    let bytes = format!("\t\r\n{ABSENT}\n{NULL}\r\n{}\n", original(r"\u0041"));
    out.write_all(&bytes.as_bytes()[..13]).unwrap();
    out.flush().unwrap();
    out.write_all(&bytes.as_bytes()[13..]).unwrap();
    for i in 0..20 {
        writeln!(out, "{}", original(&i.to_string())).unwrap();
    }
    write_json_line(
        out,
        &json!({"method":"item/started","params":{"threadId":"A","turnId":"t","item":{"type":"future","id":"item"}}}),
    );
    writeln!(out, "{}\n{KNOWN_WITHOUT_PARAMS}{POSITIONAL}", original("A")).unwrap();
    write_json_line(
        out,
        &json!({"id":70,"method":"future/reverse","params":{"threadId":"A"}}),
    );
}

fn routed_batch(out: &mut impl Write, root: &str) {
    let child = format!("child-{root}");
    let delegation = json!({"method":"item/started","params":{"threadId":root,"turnId":"t",
        "item":{"type":"collabAgentToolCall","id":"d","tool":"spawnAgent","status":"inProgress",
            "senderThreadId":root,"receiverThreadIds":[child]}}});
    let mut batch = format!("{delegation}\n{NULL}\r\n{ABSENT}\n");
    batch.push_str(KNOWN_WITHOUT_PARAMS);
    for params in [
        r#"["A"]"#,
        r#"{"threadId":" "}"#,
        r#"{"threadId":42}"#,
        r#"{"threadId":"A","threadId":"B"}"#,
        r#"{"threadId":"missing"}"#,
    ] {
        writeln!(batch, r#"{{"method":"future","params":{params}}}"#).unwrap();
    }
    batch.push_str(&original(root));
    batch.push_str("\r\n");
    batch.push_str(&original(&child));
    batch.push('\n');
    out.write_all(batch.as_bytes()).unwrap();
    let id = if root == "A" { 70 } else { 71 };
    write_json_line(
        out,
        &json!({"id":id,"method":"future/reverse","params":{"threadId":root}}),
    );
}

fn large(len: usize) -> Vec<u8> {
    let mut bytes = original("A").into_bytes();
    bytes.resize(len, b' ');
    bytes
}

fn boundary_batch(mode: &str, out: &mut impl Write) {
    let limit = MAX_CODEX_LINE_BYTES;
    let mut data = match mode {
        "lf" | "over-crlf" => large(limit),
        "crlf" => large(limit - 1),
        "over" | "unfinished" => large(limit + 1),
        "utf8" => vec![0xff],
        "syntax" => br#"{"method":"private-err""#.to_vec(),
        "version" => br#"{"jsonrpc":"1.0","method":"private-err","params":{"threadId":"A"}}"#.to_vec(),
        "conflict" => br#"{"method":"private-err","result":{}}"#.to_vec(),
        "jsonrpc-null" | "id-null" | "result-null" | "error-null" => {
            let field = mode.strip_suffix("-null").unwrap();
            format!(
                r#"{{"{field}":null,"method":"private-err","params":{{"threadId":"A"}}}}"#
            )
            .into_bytes()
        }
        "reverse-result" | "reverse-error" => {
            let field = mode.strip_prefix("reverse-").unwrap();
            format!(
                r#"{{"{field}":null,"id":70,"method":"private-err","params":{{"threadId":"A"}}}}"#
            )
            .into_bytes()
        }
        "reverse-object-result" => br#"{"id":70,"method":"private-err","params":{"threadId":"A"},"result":{}}"#.to_vec(),
        "reverse-object-error" => br#"{"id":70,"method":"private-err","params":{"threadId":"A"},"error":{"code":-1,"message":"private"}}"#.to_vec(),
        "array" => br#"[null,null,"private-err",{"threadId":"A"},null,null]"#.to_vec(),
        "string" => br#""private-err""#.to_vec(),
        "number" => b"42".to_vec(),
        "null" => b"null".to_vec(),
        "params" => {
            br#"{"method":"item/agentMessage/delta","params":{"threadId":"A","delta":[]}}"#.to_vec()
        }
        _ => panic!("unknown boundary"),
    };
    if mode.ends_with("crlf") {
        data.push(b'\r');
    }
    if mode != "unfinished" {
        data.push(b'\n');
    }
    for block in data.chunks(16 * 1024 + 1) {
        if out.write_all(block).is_err() {
            return;
        }
    }
    let _ = out.flush();
}

fn reply(mode: &str, id: &serde_json::Value) -> serde_json::Value {
    let unsupported = json!({"code":-32601,"message":"unsupported"});
    match mode {
        "ack" => json!({"id":id,"result":{}}),
        "ack-null" => json!({"id":id,"result":null}),
        "ack-method" => json!({"id":id,"result":{"data":[]},"method":null}),
        "ack-conflict" => json!({"id":id,"result":{"data":[]},"error":null}),
        "ack-array" => json!({"id":id,"error":[-32601,"unsupported",null]}),
        "ack-error-method" => json!({"id":id,"error":unsupported,"method":null}),
        "ack-error-result" => json!({"id":id,"error":unsupported,"result":null}),
        _ => panic!("unexpected reply"),
    }
}

pub(super) fn serve(
    mode: &str,
    reader: &mut impl BufRead,
    out: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, out, log);
    let mode = mode.strip_prefix("ndc-frame-").unwrap();
    while let Some(msg) = read_next_json(reader, log) {
        match msg["method"].as_str() {
            Some("thread/start" | "thread/resume") => {
                let root = msg["params"]["cwd"].as_str().unwrap_or("A");
                write_json_line(
                    out,
                    &json!({"id":msg["id"],"result":{"thread":{"id":root}}}),
                );
                match mode {
                    "single" => single_batch(out),
                    "routed" => routed_batch(out, root),
                    _ => (),
                }
            }
            Some("thread/list") => {
                if mode.starts_with("ack-") {
                    write_json_line(out, &reply(mode, &msg["id"]));
                    continue;
                }
                if mode == "routed" {
                    writeln!(
                        out,
                        "{}\n{KNOWN_WITHOUT_PARAMS}{}",
                        original("A"),
                        original("B")
                    )
                    .unwrap();
                }
                if !matches!(mode, "single" | "routed") {
                    boundary_batch(mode, out);
                    if !matches!(mode, "lf" | "crlf") && !is_field_conflict(mode) {
                        continue;
                    }
                }
                write_json_line(out, &json!({"id":msg["id"],"result":{"data":[]}}));
            }
            Some("turn/interrupt" | "thread/delete" | "thread/archive") => {
                write_json_line(out, &reply(mode, &msg["id"]));
            }
            None => assert!(
                matches!(msg["id"].as_u64(), Some(70 | 71)) && msg["error"]["code"] == -32601
            ),
            _ => panic!("unexpected request"),
        }
    }
}

fn start(root: &str) -> ThreadStartParams {
    ThreadStartParams {
        cwd: Some(root.into()),
        ..Default::default()
    }
}

fn check_debug(value: &impl std::fmt::Debug) {
    let debug = format!("{value:?} {value:#?}");
    assert!(!debug.contains("private") && !debug.contains("900719925474099312345"));
}

fn check_reencoding(raw: &[u8]) {
    let value = serde_json::from_slice::<serde_json::Value>(raw).unwrap();
    let reencoded = serde_json::to_vec(&value).unwrap();
    assert!(raw != reencoded, "re-encoding mutation was not detected");
}

fn check_reverse(log: &Path, id: u64) {
    let response = wait_for_logged_response_id(log, &json!(id));
    assert_eq!(response["error"]["code"], -32601);
}

async fn check_single_frames(
    rx: &mut tokio::sync::mpsc::Receiver<auriga_harness_protocol::CodexReceivedNotification>,
) {
    assert_eq!(rx.len(), 16);
    let mut expected = vec![ABSENT.to_owned(), NULL.to_owned(), original(r"\u0041")];
    expected.extend((0..20).map(|i| original(&i.to_string())));
    let mut received = Vec::new();
    for bytes in &expected {
        let item = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
        assert!(matches!(
            item.notification(),
            CodexServerNotification::Unknown { .. }
        ));
        assert!(
            item.unknown_frame() == Some(bytes.as_bytes()),
            "original bytes changed"
        );
        check_debug(&item);
        received.push(item);
    }
    let known = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
    assert!(
        matches!(
            known.notification(),
            CodexServerNotification::ItemStarted { .. }
        ) && known.unknown_frame().is_none()
    );
    let before = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
    assert!(
        before.unknown_frame() == Some(original("A").as_bytes()),
        "missing preceding frame"
    );
    for expected in FALLBACK_METHODS {
        let fallback = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
        assert!(matches!(
            fallback.notification(),
            CodexServerNotification::Unknown { method, thread_id: None }
                if method == expected
        ));
        assert!(fallback.unknown_frame().is_none());
    }
    let positional = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
    assert!(
        positional.unknown_frame() == Some(POSITIONAL.as_bytes()),
        "positional frame changed"
    );
    assert!(positional.notification().thread_id().is_none());
    assert!(
        received[0].unknown_frame() == Some(ABSENT.as_bytes()),
        "retained result changed"
    );
    assert!(
        received[2].notification().thread_id() == Some("A"),
        "escaped thread"
    );
    check_reencoding(received[2].unknown_frame().unwrap());
    check_debug(&received);
}

pub(super) fn single() {
    build_rt().block_on(async {
        for opt_in in [false, true] {
            let dir = TempTestDir::new("ndc-single");
            let log = dir.path.join("log");
            let registry = ManagedProcessRegistry::new();
            let mut cfg = CodexAppServerLaunchConfig::new(mock_spec(
                "ndc-frame-single",
                Some(&log),
                None,
                None,
            ));
            let observed = Arc::new(AtomicU64::new(0));
            let count = Arc::clone(&observed);
            let (tx, mut blocked) = tokio::sync::mpsc::channel(1);
            cfg.event_channel_capacity = 16;
            cfg.notification_observer = Some(Arc::new(move |n| {
                check_debug(n);
                if count.fetch_add(1, Ordering::SeqCst) == 16 {
                    tx.try_send(()).unwrap();
                }
            }));
            let conn = if opt_in {
                let (conn, mut rx) =
                    connect_codex_app_server_with_unknown_frames(Arc::clone(&registry), cfg)
                        .await
                        .unwrap();
                conn.thread_start(&start("A")).await.unwrap();
                timeout(WAIT, blocked.recv()).await.unwrap().unwrap();
                check_single_frames(&mut rx).await;
                conn.thread_list(&ThreadListParams::default())
                    .await
                    .unwrap();
                assert!(rx.is_empty());
                conn
            } else {
                let (conn, mut rx) = connect_codex_app_server(Arc::clone(&registry), cfg)
                    .await
                    .unwrap();
                conn.thread_start(&start("A")).await.unwrap();
                timeout(WAIT, blocked.recv()).await.unwrap().unwrap();
                for i in 0..24 {
                    let item = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
                    assert_eq!(
                        matches!(item, CodexServerNotification::Unknown { .. }),
                        i < 23
                    );
                }
                let before = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
                assert_eq!(before.thread_id(), Some("A"));
                for expected in FALLBACK_METHODS {
                    let fallback = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
                    assert!(matches!(
                        fallback,
                        CodexServerNotification::Unknown { method, thread_id: None }
                            if method == expected
                    ));
                }
                let positional = timeout(WAIT, rx.recv()).await.unwrap().unwrap();
                assert!(matches!(
                    positional,
                    CodexServerNotification::Unknown {
                        thread_id: None,
                        ..
                    }
                ));
                conn.thread_list(&ThreadListParams::default())
                    .await
                    .unwrap();
                assert!(rx.is_empty());
                conn
            };
            let pid = conn.pid().unwrap();
            check_reverse(&log, 70);
            conn.shutdown().await.unwrap();
            assert!(!registry.is_pid_managed(pid));
            assert_eq!(observed.load(Ordering::SeqCst), 30);
            let wire = fs::read_to_string(log).unwrap();
            assert_eq!(wire.lines().count(), 5);
            assert_eq!(wire.lines().filter(|s| s.contains("-32601")).count(), 1);
        }
    });
}

pub(super) fn routed() {
    build_rt().block_on(async {
        for first in [true, false] {
            let registry = ManagedProcessRegistry::new();
            let dir = TempTestDir::new("ndc-routed");
            let log = dir.path.join("log");
            let cfg =
                CodexMultiplexConfig::new(mock_spec("ndc-frame-routed", Some(&log), None, None));
            let mux = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
                .await
                .unwrap();
            let pid = mux.pid().unwrap();
            let pointers = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&pointers);
            let observer: CodexRoutedNotificationObserver = Arc::new(move |n| {
                check_debug(n);
                if let Some(raw) = n.unknown_frame() {
                    seen.lock().unwrap().push(raw.as_ptr() as usize);
                }
            });
            let (_, a, mut a_rx) = if first {
                mux.thread_start_with_unknown_frames(
                    &start("A"),
                    CodexThreadRouteConfig::default(),
                    Some(Arc::clone(&observer)),
                )
                .await
                .unwrap()
            } else {
                mux.thread_start_routed(&start("A"), CodexThreadRouteConfig::default(), None)
                    .await
                    .unwrap()
            };
            let resume = ThreadResumeParams {
                thread_id: "B".into(),
                cwd: Some("B".into()),
                extra: BTreeMap::new(),
            };
            let (_, b, mut b_rx) = if first {
                mux.thread_resume_routed(&resume, CodexThreadRouteConfig::default(), None)
                    .await
                    .unwrap()
            } else {
                mux.thread_resume_with_unknown_frames(
                    &resume,
                    CodexThreadRouteConfig::default(),
                    Some(observer),
                )
                .await
                .unwrap()
            };
            mux.thread_list(&ThreadListParams::default()).await.unwrap();
            check_reverse(&log, 70);
            check_reverse(&log, 71);
            let mut delivered = Vec::new();
            for (root, enabled, handle, rx) in
                [("A", first, &a, &mut a_rx), ("B", !first, &b, &mut b_rx)]
            {
                assert_eq!(rx.len(), 4);
                let delegation = rx.try_recv().unwrap();
                assert!(
                    delegation.unknown_frame().is_none()
                        && handle.matches_notification(&delegation)
                );
                for id in [root.to_owned(), format!("child-{root}"), root.to_owned()] {
                    let item = rx.try_recv().unwrap();
                    assert!(
                        handle.matches_notification(&item)
                            && item.notification().thread_id() == Some(id.as_str())
                    );
                    assert!(
                        item.unknown_frame() == enabled.then_some(original(&id).as_bytes()),
                        "foreign or missing frame"
                    );
                    if let Some(bytes) = item.unknown_frame() {
                        delivered.push(bytes.as_ptr() as usize);
                    }
                }
                assert!(rx.is_empty());
            }
            assert_eq!(delivered.len(), 3);
            assert!(
                *pointers.lock().unwrap() == delivered,
                "observer saw a different buffer"
            );
            a.unregister();
            b.unregister();
            mux.shutdown().await.unwrap();
            assert!(!registry.is_pid_managed(pid));
            let wire = fs::read_to_string(log).unwrap();
            assert_eq!(wire.lines().count(), 7);
            assert_eq!(wire.lines().filter(|s| s.contains("-32601")).count(), 2);
        }
    });
}

fn is_field_conflict(mode: &str) -> bool {
    mode.ends_with("-null") || mode.starts_with("reverse-") || mode.starts_with("ack-")
}

fn assert_no_reverse_reply(log: &Path, routed: bool) {
    let wire = fs::read_to_string(log).unwrap();
    let mut expected = vec!["initialize", "initialized"];
    if routed {
        expected.push("thread/start");
    }
    expected.push("thread/list");
    assert_eq!(wire.lines().count(), expected.len());
    for (line, method) in wire.lines().zip(expected) {
        let frame: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(frame["method"] == method && frame.get("error").is_none());
    }
}

pub(super) fn boundaries() {
    build_rt().block_on(async {
        for mode in [
            "lf",
            "crlf",
            "over",
            "over-crlf",
            "unfinished",
            "utf8",
            "syntax",
            "version",
            "conflict",
            "jsonrpc-null",
            "id-null",
            "result-null",
            "error-null",
            "reverse-result",
            "reverse-error",
            "reverse-object-result",
            "reverse-object-error",
            "ack-null",
            "ack-method",
            "ack-conflict",
            "ack-array",
            "ack-error-method",
            "ack-error-result",
            "array",
            "number",
            "string",
            "null",
            "params",
        ] {
            check_single_raw_boundary(mode).await;
            check_mux_boundary(mode, true).await;
            if matches!(mode, "array" | "string" | "number" | "null" | "version")
                || is_field_conflict(mode)
            {
                check_legacy_boundary(mode).await;
                check_mux_boundary(mode, false).await;
            }
        }
        check_ignored_payloads().await;
    });
}

async fn check_single_raw_boundary(mode: &str) {
    let registry = ManagedProcessRegistry::new();
    let dir = TempTestDir::new("ndc-invalid");
    let log = dir.path.join("log");
    let mut config = CodexAppServerLaunchConfig::new(mock_spec(
        &format!("ndc-frame-{mode}"),
        Some(&log),
        None,
        None,
    ));
    let seen = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&seen);
    config.notification_observer = Some(Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let count = Arc::clone(&seen);
    config.unknown_reverse_request_observer = Some(Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let (conn, mut rx) =
        connect_codex_app_server_with_unknown_frames(Arc::clone(&registry), config)
            .await
            .unwrap();
    let pid = conn.pid().unwrap();
    let result = timeout(WAIT, conn.thread_list(&ThreadListParams::default()))
        .await
        .expect("framing timeout");
    if matches!(mode, "lf" | "crlf") {
        result.unwrap();
        let n = rx.try_recv().unwrap();
        let bytes = large(MAX_CODEX_LINE_BYTES - usize::from(mode == "crlf"));
        assert!(
            n.unknown_frame() == Some(bytes.as_slice()),
            "boundary {mode}"
        );
    } else {
        assert!(result.is_err(), "accepted {mode}");
        let error = conn.transport_error();
        check_debug(&error);
        if matches!(mode, "over" | "over-crlf" | "unfinished") {
            assert!(
                matches!(error, DriverError::LineTooLarge { .. }),
                "limit {mode}"
            );
        } else {
            assert!(
                matches!(error, DriverError::InvalidPayload { .. }),
                "invalid {mode}"
            );
        }
    }
    assert!(rx.is_empty());
    let shutdown_res = conn.shutdown().await;
    assert!(
        shutdown_res.is_ok(),
        "NDC-012 single-raw shutdown failed mode={mode} pid={pid} managed={} err={shutdown_res:?}",
        registry.is_pid_managed(pid)
    );
    assert_no_reverse_reply(&log, false);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        u64::from(matches!(mode, "lf" | "crlf"))
    );
    assert!(!registry.is_pid_managed(pid));
}

async fn check_legacy_boundary(mode: &str) {
    let registry = ManagedProcessRegistry::new();
    let dir = TempTestDir::new("ndc-legacy-invalid");
    let log = dir.path.join("log");
    let mut config = CodexAppServerLaunchConfig::new(mock_spec(
        &format!("ndc-frame-{mode}"),
        Some(&log),
        None,
        None,
    ));
    let seen = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&seen);
    config.notification_observer = Some(Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let count = Arc::clone(&seen);
    config.unknown_reverse_request_observer = Some(Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let (conn, rx) = connect_codex_app_server(Arc::clone(&registry), config)
        .await
        .unwrap();
    let pid = conn.pid().unwrap();
    let result = timeout(WAIT, conn.thread_list(&ThreadListParams::default()))
        .await
        .unwrap();
    assert!(
        result.is_err() && matches!(conn.transport_error(), DriverError::InvalidPayload { .. })
    );
    let shutdown_res = conn.shutdown().await;
    assert!(
        shutdown_res.is_ok(),
        "NDC-012 single-legacy shutdown failed mode={mode} pid={pid} managed={} err={shutdown_res:?}",
        registry.is_pid_managed(pid)
    );
    assert_no_reverse_reply(&log, false);
    assert!(rx.is_empty() && seen.load(Ordering::SeqCst) == 0);
    assert!(!registry.is_pid_managed(pid));
}

async fn check_mux_boundary(mode: &str, raw: bool) {
    let registry = ManagedProcessRegistry::new();
    let dir = TempTestDir::new("ndc-mux-invalid");
    let log = dir.path.join("log");
    let cfg = CodexMultiplexConfig::new(mock_spec(
        &format!("ndc-frame-{mode}"),
        Some(&log),
        None,
        None,
    ));
    let mux = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
        .await
        .unwrap();
    let pid = mux.pid().unwrap();
    let seen = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&seen);
    let observer: CodexRoutedNotificationObserver = Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let count = Arc::clone(&seen);
    let config = CodexThreadRouteConfig {
        unknown_reverse_request_observer: Some(Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        })),
        ..Default::default()
    };
    let (_, route, mut rx) = if raw {
        mux.thread_start_with_unknown_frames(&start("A"), config, Some(observer))
            .await
            .unwrap()
    } else {
        mux.thread_start_routed(&start("A"), config, Some(observer))
            .await
            .unwrap()
    };
    let result = timeout(WAIT, mux.thread_list(&ThreadListParams::default()))
        .await
        .expect("mux framing timeout");
    if matches!(mode, "lf" | "crlf") {
        result.unwrap();
        let n = rx.try_recv().unwrap();
        let bytes = large(MAX_CODEX_LINE_BYTES - usize::from(mode == "crlf"));
        assert!(
            route.matches_notification(&n) && n.unknown_frame() == Some(bytes.as_slice()),
            "mux boundary {mode}"
        );
    } else {
        assert!(result.is_err());
        let error = mux.transport_error();
        check_debug(&error);
        if matches!(mode, "over" | "over-crlf" | "unfinished") {
            assert!(
                matches!(error, DriverError::LineTooLarge { .. }),
                "mux limit {mode}"
            );
        } else {
            assert!(
                matches!(error, DriverError::InvalidPayload { .. }),
                "invalid mux {mode}"
            );
        }
    }
    assert!(rx.is_empty());
    let shutdown_res = mux.shutdown().await;
    assert!(
        shutdown_res.is_ok(),
        "NDC-012 mux(raw={raw}) shutdown failed mode={mode} pid={pid} managed={} err={shutdown_res:?}",
        registry.is_pid_managed(pid)
    );
    assert_no_reverse_reply(&log, true);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        u64::from(matches!(mode, "lf" | "crlf"))
    );
    assert!(!registry.is_pid_managed(pid));
}

// 这些调用不会再次解码成功载荷，错误分类不能漏到成功分支。
async fn check_ignored_payloads() {
    for mode in ["ack", "ack-null", "ack-method", "ack-conflict", "ack-array"] {
        for operation in ["delete", "archive", "interrupt"] {
            let registry = ManagedProcessRegistry::new();
            let config = CodexAppServerLaunchConfig::new(mock_spec(
                &format!("ndc-frame-{mode}"),
                None,
                None,
                None,
            ));
            let (conn, rx) =
                connect_codex_app_server_with_unknown_frames(Arc::clone(&registry), config)
                    .await
                    .unwrap();
            let pid = conn.pid().unwrap();
            let result = timeout(WAIT, async {
                match operation {
                    "delete" => {
                        conn.thread_delete(&ThreadDeleteParams {
                            thread_id: "A".into(),
                            extra: BTreeMap::new(),
                        })
                        .await
                    }
                    "archive" => {
                        conn.thread_archive(&ThreadArchiveParams {
                            thread_id: "A".into(),
                            extra: BTreeMap::new(),
                        })
                        .await
                    }
                    _ => {
                        conn.turn_interrupt(&TurnInterruptParams {
                            thread_id: "A".into(),
                            turn_id: "t".into(),
                            extra: BTreeMap::new(),
                        })
                        .await
                    }
                }
            })
            .await
            .unwrap();
            if mode == "ack" {
                result.unwrap();
            } else {
                assert!(
                    result.is_err()
                        && matches!(conn.transport_error(), DriverError::InvalidPayload { .. }),
                    "{operation} accepted {mode}"
                );
            }
            let shutdown_res = conn.shutdown().await;
            assert!(
                shutdown_res.is_ok(),
                "NDC-012 ignored-payload shutdown failed op={operation} mode={mode} pid={pid} managed={} err={shutdown_res:?}",
                registry.is_pid_managed(pid)
            );
            assert!(rx.is_empty() && !registry.is_pid_managed(pid));
        }
    }
}
