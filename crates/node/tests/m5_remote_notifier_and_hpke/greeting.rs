//! CPN-004 与 IMB-003 的原始控制连接。只使用本次私有临时根和固定证书指纹的回环 WSS。
use super::*;
use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::{PROTOCOL_VERSION, SessionListParams, SubscriptionCloseReason};
use futures_util::FutureExt as _;
use local_pump::Trace;
use std::{panic::AssertUnwindSafe, time::Instant};
use tokio::sync::{mpsc, oneshot};

const DEVICE: &str = "greeting-client";
const KEY: &str = "greeting-command";
const SUB: &str = "greeting-watch";
const WAIT: Duration = Duration::from_secs(8);

enum Route {
    Embedded,
    Ipc,
    Wss {
        addr: SocketAddr,
        spki: String,
        key: Box<SigningKey>,
    },
}

enum Wire {
    Embedded(mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>),
    Ipc(LocalOwnerStream),
    Wss(Box<WebSocketStream<TlsStream<TcpStream>>>),
}

impl Route {
    fn profile(&self) -> (ClientKind, AccessScope, &'static str) {
        match self {
            Self::Embedded => (
                ClientKind::LocalWorkbench,
                AccessScope::LocalOwner,
                "local:owner",
            ),
            Self::Ipc => (
                ClientKind::LocalAdminCli,
                AccessScope::LocalAdmin,
                "local:admin",
            ),
            Self::Wss { .. } => (
                ClientKind::RemoteSessionClient,
                AccessScope::RemoteClient,
                "device:greeting-client",
            ),
        }
    }

    async fn open(&self, host: &HeadlessHost) -> Wire {
        match self {
            Self::Embedded => {
                let (tx, rx) = host.open_in_process_channel();
                Wire::Embedded(tx, rx)
            }
            Self::Ipc => Wire::Ipc(LocalOwnerStream::connect(host.endpoint()).unwrap()),
            Self::Wss { addr, spki, .. } => {
                Wire::Wss(Box::new(connect_remote_wss(*addr, spki).await))
            }
        }
    }

    fn hello(&self, host: &HeadlessHost, kind: ClientKind, version: u32, tag: &str) -> ClientFrame {
        let mut hello = HelloFrame::current(kind);
        hello.protocol_version = version;
        let device_assertion = if let Self::Wss { spki, key, .. } = self {
            let now = current_unix_secs();
            Some(DeviceAssertion {
                device_id: DEVICE.into(),
                compact_jws: sign_device_es256_jws(
                    key,
                    DEVICE,
                    host.node_id(),
                    spki,
                    now,
                    now + 60,
                    &format!("cpn-004-greeting-{tag}"),
                    "ws",
                ),
            })
        } else {
            None
        };
        ClientFrame::Hello {
            hello,
            device_assertion,
        }
    }

    fn request(&self, id: &str) -> ClientFrame {
        match self {
            Self::Wss { .. } => ClientFrame::Command {
                request_id: id.into(),
                command: CommandPayload::SessionList(SessionListParams::default()),
            },
            Self::Embedded | Self::Ipc => local_pump::status(id),
        }
    }

    async fn check(&self, wire: &mut Wire, id: &str) -> Duration {
        let start = Instant::now();
        wire.send(self.request(id)).await;
        let result = wire.frame().await;
        if matches!(self, Self::Wss { .. }) {
            let ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionList(list),
                    },
            } = result
            else {
                panic!("远程会话列表请求未成功");
            };
            assert!(request_id == id && list.sessions.is_empty());
        } else {
            local_pump::assert_status(&result, id);
        }

        start.elapsed()
    }

    async fn admitted(&self, host: &HeadlessHost, tag: &str) -> Wire {
        let mut wire = self.open(host).await;
        let (kind, scope, client) = self.profile();
        wire.send(self.hello(host, kind, PROTOCOL_VERSION, tag))
            .await;
        assert!(matches!(
            wire.frame().await, ServerFrame::Welcome { welcome }
                if welcome.node_id == host.node_id() && welcome.granted_scope == scope
                    && welcome.protocol_version == PROTOCOL_VERSION
        ));
        assert_eq!(
            host.connection_registry()
                .active_client_connection_count(client)
                .await,
            1
        );
        wire
    }
}

async fn assert_embedded_closed(
    tx: &mpsc::Sender<ClientFrame>,
    rx: &mut mpsc::Receiver<ServerFrame>,
) {
    assert!(rx.recv().await.is_none());
    // 同一连接有两个独立通道。下行终止时，上行接收端可能仍在析构。
    tx.closed().await;
    assert!(tx.is_closed());
    assert!(matches!(
        tx.try_send(subscribe()),
        Err(mpsc::error::TrySendError::Closed(_))
    ));
}

impl Wire {
    async fn send(&mut self, frame: ClientFrame) {
        match self {
            Self::Embedded(tx, _) => tx.send(frame).await.expect("进程内发送失败"),
            Self::Ipc(stream) => local_pump::send(stream, &frame),
            Self::Wss(ws) => ws_send_frame(ws, &frame).await,
        }
    }

    // 严格按收到的顺序检查每一帧。超时、无法解析或网络错误一律失败。
    async fn frame(&mut self) -> ServerFrame {
        match self {
            Self::Embedded(_, rx) => rx.recv().await.expect("缺少下行帧"),
            Self::Ipc(stream) => local_pump::receive(stream),
            Self::Wss(ws) => {
                let Some(Ok(Message::Text(text))) = ws.next().await else {
                    panic!("缺少 WSS 文本帧");
                };
                serde_json::from_str(text.as_str()).expect("非法协议帧")
            }
        }
    }

    async fn goodbye(mut self, expected: DisconnectReason) {
        assert!(
            matches!(self.frame().await, ServerFrame::Goodbye { reason } if reason == expected)
        );
        match &mut self {
            Self::Embedded(tx, rx) => assert_embedded_closed(tx, rx).await,
            Self::Ipc(stream) => local_pump::assert_closed(stream),
            Self::Wss(ws) => {
                assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
                // tungstenite 已排队应答，冲刷后释放连接。
                ws.flush().await.expect("应答 WSS Close");
            }
        }
    }
}

fn subscribe() -> ClientFrame {
    ClientFrame::Subscribe {
        subscription_id: SUB.into(),
        target: SubscriptionTarget::Watch {
            topic: WatchTopic::HostStatus,
        },
    }
}

fn phases(trace: &mut Trace) -> Vec<&'static str> {
    trace.drain();
    trace
        .events
        .iter()
        .map(|e| e.2)
        .filter(|stage| matches!(*stage, "registered" | "welcome" | "dispatch" | "result"))
        .collect()
}

async fn reject(
    host: &HeadlessHost,
    route: &Route,
    case: &str,
    frame: ClientFrame,
    reason: DisconnectReason,
) {
    let mut trace = Trace::new(host);
    let mut wire = route.open(host).await;
    let start = Instant::now();
    wire.send(frame).await;
    wire.goodbye(reason).await;
    let elapsed = start.elapsed();
    assert!(phases(&mut trace).is_empty(), "非法连接进入登记或派发阶段");
    assert_eq!(host.connection_registry().active_count().await, 0);
    eprintln!(
        "CPN-004 route={:?} first={case} goodbye={reason:?} closed_us={} registered=0 welcome=0 dispatch=0",
        route.profile().0,
        elapsed.as_micros()
    );
}

async fn compare_first_frames(host: &HeadlessHost, route: &Route) {
    let (kind, scope, client) = route.profile();
    let (tx, mut execution) = mpsc::channel(8);
    let (release, gate) = oneshot::channel();
    assert!(host.app().observe_test_command(client, KEY, tx, gate));
    // 预先放行，任何错误准入都能进入实际业务，不能由测试闸门替产品拦截。
    release.send(()).unwrap();
    let denied = DisconnectReason::Unauthorized;
    reject(host, route, "command", route.request(KEY), denied).await;
    reject(host, route, "subscribe", subscribe(), denied).await;
    reject(
        host,
        route,
        "version",
        route.hello(host, kind, PROTOCOL_VERSION + 1, "bad-version"),
        DisconnectReason::ProtocolIncompatible,
    )
    .await;
    reject(
        host,
        route,
        "unknown",
        route.hello(host, ClientKind::Unknown, PROTOCOL_VERSION, "unknown"),
        denied,
    )
    .await;
    if matches!(route, Route::Wss { .. }) {
        reject(
            host,
            route,
            "ledger-mismatch",
            route.hello(
                host,
                ClientKind::RemoteNotifierRelay,
                PROTOCOL_VERSION,
                "wrong-role",
            ),
            denied,
        )
        .await;
    }
    assert_eq!(execution.try_recv(), Err(mpsc::error::TryRecvError::Empty));

    let mut trace = Trace::new(host);
    let mut wire = route.admitted(host, "accepted").await;
    route.check(&mut wire, KEY).await;
    assert_eq!(execution.try_recv(), Ok("leader"));
    assert_eq!(execution.try_recv(), Ok("dispatch"));
    wire.send(subscribe()).await;
    assert!(matches!(wire.frame().await, ServerFrame::WatchUpdate {
        subscription_id, revision: 1, state: WatchState::HostStatus(snapshot)
    } if subscription_id == SUB && snapshot.node_id == host.node_id()));
    wire.send(ClientFrame::Unsubscribe {
        subscription_id: SUB.into(),
    })
    .await;
    assert!(matches!(
        wire.frame().await,
        ServerFrame::SubscriptionClosed {
            subscription_id, reason: SubscriptionCloseReason::Unsubscribed
        } if subscription_id == SUB
    ));
    wire.send(route.hello(host, kind, PROTOCOL_VERSION, "second"))
        .await;
    wire.goodbye(denied).await;

    // 同一连接不会二次登记。每条通道独占一台空闲测试宿主，便于核对全量事件。
    trace.through(|e| e.2 == "cleaned").await;
    assert_eq!(
        phases(&mut trace),
        ["registered", "welcome", "dispatch", "result"]
    );
    assert_eq!(host.connection_registry().active_count().await, 0);
    assert_eq!(execution.try_recv(), Err(mpsc::error::TryRecvError::Empty));
    eprintln!(
        "CPN-004 IMB-003 route={kind:?} scope={scope:?} registered=1 welcome=1 execution=1 watch=1 unsubscribed=1 second_hello=denied active=0"
    );
}

async fn revoke(host: &HeadlessHost, route: &Route) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let wire = route.admitted(host, "before-revoke").await;
    let command = CommandPayload::DeviceRevoke(DeviceRevokeParams {
        device_id: DEVICE.into(),
    });
    assert!(matches!(
        owner.send_command(command).await, Ok(CommandResponse::DeviceRevoke(record)) if record.revoked
    ));
    wire.goodbye(DisconnectReason::DeviceRevoked).await;
    assert!(owner.finish_sending().recv().await.is_none());
    reject(
        host,
        route,
        "revoked",
        route.hello(host, route.profile().0, PROTOCOL_VERSION, "revoked"),
        DisconnectReason::Unauthorized,
    )
    .await;
}

// 实际通道按单调时钟登记客户端观测，服务端独立任务的起止由 SESS-003 另测。
async fn silent(host: &HeadlessHost, route: &Route) {
    let (kind, _, _) = route.profile();
    let mut trace = Trace::new(host);
    let mut healthy = route.admitted(host, "healthy").await;
    let before = route.check(&mut healthy, "before").await;
    let start = Instant::now();
    let mut idle = route.open(host).await;
    let connected = start.elapsed();
    tokio::time::sleep_until((start + Duration::from_millis(2500)).into()).await;
    let during = route.check(&mut healthy, "during").await;
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "未在静默窗口内取得对照回复"
    );
    match &mut idle {
        Wire::Embedded(tx, rx) => assert_embedded_closed(tx, rx).await,
        Wire::Ipc(stream) => local_pump::assert_closed(stream),
        Wire::Wss(_) => idle.goodbye(DisconnectReason::Unauthorized).await,
    }
    let elapsed = start.elapsed();
    assert_eq!(host.connection_registry().active_count().await, 1);
    let after = route.check(&mut healthy, "after").await;
    healthy
        .send(route.hello(host, kind, PROTOCOL_VERSION, "finish"))
        .await;
    healthy.goodbye(DisconnectReason::Unauthorized).await;
    trace.through(|e| e.2 == "cleaned").await;
    assert_eq!(
        phases(&mut trace),
        [
            "registered",
            "welcome",
            "dispatch",
            "result",
            "dispatch",
            "result",
            "dispatch",
            "result"
        ]
    );
    assert_eq!(host.connection_registry().active_count().await, 0);
    eprintln!(
        "CPN-004 route={kind:?} connect_us={} start_to_close_us={} healthy_us=[{},{},{}] silent_registered=0",
        connected.as_micros(),
        elapsed.as_micros(),
        before.as_micros(),
        during.as_micros(),
        after.as_micros()
    );
    assert!((Duration::from_secs(5)..=Duration::from_millis(5500)).contains(&elapsed));
}

async fn exercise(host: &HeadlessHost, kind: ClientKind, timed: bool) {
    let route = match kind {
        ClientKind::LocalWorkbench => Route::Embedded,
        ClientKind::LocalAdminCli => Route::Ipc,
        ClientKind::RemoteSessionClient => {
            let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
            let (addr, spki) = enable_gateway_via_owner(&mut owner).await;
            assert!(addr.ip().is_loopback());
            let (key, public, _) = generate_p256_device_material(84);
            approve_device_via_owner(&mut owner, DEVICE, RemotePeerRole::Client, &public).await;
            assert!(owner.finish_sending().recv().await.is_none());
            Route::Wss {
                addr,
                spki,
                key: Box::new(key),
            }
        }
        _ => unreachable!(),
    };
    assert_eq!(host.connection_registry().active_count().await, 0);
    if timed {
        silent(host, &route).await;
        return;
    }
    compare_first_frames(host, &route).await;
    if matches!(route, Route::Wss { .. }) {
        revoke(host, &route).await;
    }
}

async fn run_routes(timed: bool) {
    for (name, kind) in [
        ("cpn-embedded", ClientKind::LocalWorkbench),
        ("cpn-owner", ClientKind::LocalAdminCli),
        ("cpn-remote", ClientKind::RemoteSessionClient),
    ] {
        let mut root = TempTestDir::new_private(name);
        let ns = format!("{name}-{}-{}", std::process::id(), u8::from(timed));
        let mut config = new_host_config(build_test_paths(&root), &ns);
        config.native_harness_dir_overrides = Some(Vec::new());
        assert_eq!(
            config.remote_gateway_config.handshake_timeout,
            Duration::from_secs(5)
        );
        let host = Arc::new(HeadlessHost::start(config).expect("启动测试宿主"));
        let work = tokio::time::timeout(Duration::from_secs(30), exercise(&host, kind, timed));
        let result = AssertUnwindSafe(work).catch_unwind().await;
        let drained = host.shutdown_with_timeout(WAIT).await.is_ok()
            && host.process_registry().snapshot().drained();
        if !drained {
            let _ = root.preserve();
        }
        assert!(drained, "测试宿主未排空，保留临时根");
        result
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
            .expect("通道检查超时");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cpn_004_imb_003_raw_channels_and_ledger() {
    run_routes(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "CPN-004 三种通道的真实 5 秒静默窗口，单独串行运行"]
async fn cpn_004_silent_routes_with_healthy_control() {
    run_routes(true).await;
}
