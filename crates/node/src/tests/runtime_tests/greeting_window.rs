//! SESS-003。由服务端任务自己计时，客户端一直保留发送端，直到证实服务端退出。
use super::*;
use auriga_protocol::{AccessScope, ClientKind, EmptyCommandParams};
use std::sync::Mutex;
use tokio::task::JoinSet;

struct Connection {
    tx: mpsc::Sender<ClientFrame>,
    rx: mpsc::Receiver<ServerFrame>,
    server: JoinSet<Duration>,
}

impl Connection {
    fn start(app: &Arc<ControlPlaneApp>, registry: &Arc<ConnectionRegistry>) -> Self {
        let (tx, input) = mpsc::channel(8);
        let (output, rx) = mpsc::channel(8);
        let serve = serve_connection(
            Arc::clone(app),
            Arc::clone(registry),
            IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            input,
            output,
            CancellationToken::new(),
        );
        let mut server = JoinSet::new();
        server.spawn(async move {
            let start = Instant::now();
            serve.await;
            start.elapsed()
        });
        Self { tx, rx, server }
    }

    async fn check(&mut self, id: &str) -> Duration {
        let start = Instant::now();
        self.tx.send(status(id)).await.expect("健康连接发送");
        assert!(matches!(
            self.rx.recv().await,
            Some(ServerFrame::CommandResult {
                request_id,
                outcome: CommandOutcome::Ok { response: CommandResponse::HostStatus(snapshot) },
            }) if request_id == id && snapshot.node_id == "node-test"
        ));
        start.elapsed()
    }
}

fn hello(client_kind: ClientKind, version: u32) -> ClientFrame {
    let mut hello = HelloFrame::current(client_kind);
    hello.protocol_version = version;
    ClientFrame::Hello {
        hello,
        device_assertion: None,
    }
}

fn status(id: &str) -> ClientFrame {
    ClientFrame::Command {
        request_id: id.into(),
        command: CommandPayload::HostStatus(EmptyCommandParams {}),
    }
}

async fn rejected(
    app: &Arc<ControlPlaneApp>,
    registry: &Arc<ConnectionRegistry>,
    healthy: &mut Connection,
    case: &str,
    first: Option<ClientFrame>,
    expected: Option<DisconnectReason>,
) {
    let before = healthy.check(&format!("{case}-before")).await;
    let mut bad = Connection::start(app, registry);
    if let Some(frame) = first {
        bad.tx.send(frame).await.expect("提交首帧");
    }
    // 静默期中点实收业务回复。其余三组并发等待异常任务退出和健康连接回复。
    let (exit, during) = tokio::join!(bad.server.join_next(), async {
        if expected.is_none() {
            tokio::time::sleep(Duration::from_millis(2500)).await;
        }
        let elapsed = healthy.check(case).await;
        if expected.is_none() {
            assert!(!bad.tx.is_closed(), "静默连接提前结束");
        }
        elapsed
    });
    let elapsed = exit.expect("应有一个连接任务").expect("服务端异常退出");
    assert!(bad.tx.is_closed());
    if let Some(want) = expected {
        assert!(matches!(
            bad.rx.recv().await, Some(ServerFrame::Goodbye { reason }) if reason == want
        ));
    }
    assert!(bad.rx.recv().await.is_none(), "拒绝后有额外下行帧");
    assert_eq!(registry.active_count().await, 1);
    let after = healthy.check(&format!("{case}-after")).await;
    eprintln!(
        "SESS-003 case={case} server_exit_us={} goodbye={expected:?} eof=true healthy_us=[{},{},{}]",
        elapsed.as_micros(),
        before.as_micros(),
        during.as_micros(),
        after.as_micros()
    );
    if expected.is_none() {
        assert!((Duration::from_secs(5)..=Duration::from_millis(5500)).contains(&elapsed));
    } else {
        assert!(elapsed < Duration::from_secs(1), "未立即拒绝首帧");
    }
}

#[tokio::test]
#[ignore = "SESS-003 真实 5.0–5.5 秒窗口，单独串行运行"]
async fn sess_003_server_exit_and_concurrent_healthy_connection() {
    let (app, registry, _, _, _) = build_test_app(
        FakeMode::EmitAndFinish { count: 1 },
        super::super::fresh_session(),
        64,
        1024 * 1024,
    );
    assert_eq!(HANDSHAKE_TIMEOUT, Duration::from_secs(5));
    assert_eq!(app.config().handshake_timeout, HANDSHAKE_TIMEOUT);
    let log = Arc::new(Mutex::new(Vec::new()));
    let events = Arc::clone(&log);
    registry
        .observe_handshake(move |stage, id| {
            events.lock().unwrap().push((stage, id));
        })
        .await;
    let work = async {
        let mut healthy = Connection::start(&app, &registry);
        healthy
            .tx
            .send(hello(ClientKind::LocalWorkbench, PROTOCOL_VERSION))
            .await
            .unwrap();
        assert!(matches!(
            healthy.rx.recv().await,
            Some(ServerFrame::Welcome { welcome })
                if welcome.granted_scope == AccessScope::LocalOwner && welcome.node_id == "node-test"
        ));
        for (case, first, reason) in [
            ("silent", None, None),
            (
                "command",
                Some(status("invalid-first")),
                Some(DisconnectReason::Unauthorized),
            ),
            (
                "version",
                Some(hello(ClientKind::LocalWorkbench, PROTOCOL_VERSION + 1)),
                Some(DisconnectReason::ProtocolIncompatible),
            ),
            (
                "unknown",
                Some(hello(ClientKind::Unknown, PROTOCOL_VERSION)),
                Some(DisconnectReason::Unauthorized),
            ),
        ] {
            rejected(&app, &registry, &mut healthy, case, first, reason).await;
        }
        drop(healthy.tx);
        healthy.server.join_next().await.unwrap().unwrap();
        assert!(healthy.rx.recv().await.is_none());
        assert_eq!(registry.active_count().await, 0);
    };
    let result = tokio::time::timeout(Duration::from_secs(15), work).await;
    app.shutdown_sessions().await;
    result.expect("连接任务或健康对照未按时完成");
    assert_eq!(
        log.lock().unwrap().as_slice(),
        &[("registered", 1), ("checked", 1), ("removed", 1)]
    );
}
