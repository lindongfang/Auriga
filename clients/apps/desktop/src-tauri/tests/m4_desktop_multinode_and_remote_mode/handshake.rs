//! DCN-008。桌面连接槽和池使用真实节点；错误 Welcome 使用单独的 TLS 1.3 回环对端。
use super::{
    super::test_tls_acceptor, AttachedClientConfig, AttachedOwnerClient, ClientFrame,
    CommandOutcome, CommandPayload, CommandResponse, DesktopClientSlot, DeviceRevokeParams,
    DisconnectReason, HeadlessHost, InProcessProtocolClient, Inbox, PairingRequestStatusWire,
    RemoteDisconnectCategory, RemoteNodeConnectionStatus, RemoteNodePool, RemoteNodeSnapshot,
    SHARED_WATCH, ServerFrame, SessionListParams, SessionRenameParams, SubscriptionCloseReason,
    TempTestDir, WAIT, WatchState, build_test_paths, cancel, create_session,
    decide_latest_pairing_on_host, enable_remote_gateway_on_host, issue_pairing_code_on_host, send,
    start_test_host, test_pool, watch,
};
use auriga_client::{local, remote};
use auriga_node::test_support::FRAME_OBSERVER;
use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::{AccessScope, ClientKind, DeviceAssertion, PROTOCOL_VERSION, WelcomeFrame};
use futures_util::{SinkExt as _, StreamExt as _};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::ThreadId,
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, sync::broadcast, time::timeout};
use tokio_tungstenite::tungstenite::Message;

// M4 当前只有这一项安装网关观察器。只统计随机隔离测试身份，无其他连接共享该身份。
static DEVICE: OnceLock<String> = OnceLock::new();
static POST_HELLO: AtomicUsize = AtomicUsize::new(0);
const LIST: &str = "dcn008-same-list";
type Trace = broadcast::Receiver<(Instant, ThreadId, &'static str, usize, usize)>;

fn counts(rx: &mut Trace) -> [usize; 5] {
    let mut hits = [0; 5];
    loop {
        match rx.try_recv() {
            Ok((_, _, stage, _, _)) => {
                if let Some(i) = ["input", "registered", "welcome", "dispatch", "result"]
                    .iter()
                    .position(|s| *s == stage)
                {
                    hits[i] += 1;
                }
            }
            Err(broadcast::error::TryRecvError::Empty) => return hits,
            Err(e) => panic!("incomplete ingress observations: {e}"),
        }
    }
}

fn list(id: &str) -> ClientFrame {
    ClientFrame::Command {
        request_id: id.into(),
        command: CommandPayload::SessionList(SessionListParams::default()),
    }
}

fn assert_list(frame: ServerFrame, id: &str, session: &str, title: &str) {
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(rows),
            },
    } = frame
    else {
        panic!("missing list reply")
    };
    assert_eq!(request_id, id);
    assert_eq!(rows.sessions.len(), 1);
    assert_eq!(rows.sessions[0].session_id, session);
    assert!(rows.sessions[0].title.as_deref().eq(&Some(title)));
}

fn reject_missing_hello(host: &HeadlessHost) {
    let mut trace = host.connection_registry().observe_frames();
    let mut pipe = LocalOwnerStream::connect(host.endpoint()).unwrap();
    local::write_client_frame(&mut pipe, &list(LIST)).unwrap();
    assert!(matches!(
        local::read_server_frame_poll(&mut pipe, WAIT, &AtomicBool::new(false)).unwrap(),
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        })
    ));
    assert_eq!(pipe.read_with_timeout(&mut [0; 1], WAIT).unwrap(), Some(0));
    assert_eq!(counts(&mut trace), [1, 0, 0, 0, 0]);
}

async fn reject_welcome(variant: &str) {
    let mut welcome = WelcomeFrame {
        node_id: "probe".into(),
        protocol_version: PROTOCOL_VERSION,
        product_version: "test".into(),
        granted_scope: AccessScope::RemoteClient,
        accepted_features: vec![],
    };
    match variant {
        "node" => welcome.node_id = "other".into(),
        "version" => welcome.protocol_version = PROTOCOL_VERSION + 1,
        "scope" => welcome.granted_scope = AccessScope::LocalOwner,
        _ => unreachable!(),
    }
    let (tls, pin) = test_tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let authority = listener.local_addr().unwrap().to_string();
    let peer = async {
        let (socket, _) = listener.accept().await.unwrap();
        let stream = tls.accept(socket).await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let first = ws.next().await.unwrap().unwrap();
        assert!(matches!(
            serde_json::from_str::<ClientFrame>(first.to_text().unwrap()).unwrap(),
            ClientFrame::Hello { hello, device_assertion: Some(_) }
                if hello.client_kind == ClientKind::RemoteSessionClient
        ));
        let reply = ServerFrame::Welcome { welcome };
        ws.send(Message::Text(serde_json::to_string(&reply).unwrap().into()))
            .await
            .unwrap();
        assert!(matches!(
            ws.next().await,
            None | Some(Err(_) | Ok(Message::Close(_)))
        ));
    };
    let client = async {
        let result = remote::connect(
            &authority,
            "localhost",
            &pin,
            "probe",
            ClientKind::RemoteSessionClient,
            || {
                Some(DeviceAssertion {
                    device_id: "test".into(),
                    compact_jws: "test".into(),
                })
            },
        )
        .await;
        assert!(matches!(
            result,
            Err(remote::ConnectFailure::ProtocolIncompatible(_))
        ));
    };
    timeout(WAIT, Box::pin(async { tokio::join!(peer, client) }))
        .await
        .unwrap();
    eprintln!("DCN-008 wrong_welcome={variant} hello=1 business=0");
}

async fn connect_b(
    host: &HeadlessHost,
    pool: &Arc<RemoteNodePool>,
    inbox: &mut Inbox,
) -> (RemoteNodeSnapshot, Trace) {
    let (_, addr, _) = enable_remote_gateway_on_host(host).await;
    let code = issue_pairing_code_on_host(host, Some(&format!("https://{addr}"))).await;
    let pending = pool
        .submit_pairing_async(&code, Some("dcn008-b"))
        .await
        .unwrap();
    assert_eq!(pending.status, PairingRequestStatusWire::Pending);
    assert!(
        decide_latest_pairing_on_host(host, true)
            .await
            .eq(&pending.request_id)
    );
    // 完成配对准备后才开始统计，窗口内没有其他管理连接进入 B。
    let trace = host.connection_registry().observe_frames();
    let accepted = pool
        .poll_pairing_async(&pending.pairing_session_id)
        .await
        .unwrap();
    assert_eq!(accepted.status, PairingRequestStatusWire::Approved);
    assert!(accepted.request_id.eq(&pending.request_id));
    let node = accepted.node.unwrap();
    assert_eq!(node.node_id, host.node_id());
    assert_eq!(node.granted_scope.as_deref(), Some("remote_client"));
    for status in [
        RemoteNodeConnectionStatus::Connecting,
        RemoteNodeConnectionStatus::Connected,
    ] {
        let snapshot = inbox.state(&node.node_id, status).await;
        assert_eq!(snapshot.connection_generation, node.connection_generation);
    }
    (node, trace)
}

async fn next(rx: &mut broadcast::Receiver<ServerFrame>) -> ServerFrame {
    timeout(WAIT, rx.recv())
        .await
        .unwrap()
        .expect("local queue closed or lagged")
}

async fn summary(
    rx: &mut broadcast::Receiver<ServerFrame>,
    revision: u64,
    session: &str,
    title: &str,
) {
    let ServerFrame::WatchUpdate {
        subscription_id,
        revision: actual,
        state: WatchState::SessionsSummary(rows),
    } = next(rx).await
    else {
        panic!("missing summary")
    };
    assert_eq!(subscription_id, SHARED_WATCH);
    assert_eq!(actual, revision);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].session_id, session);
    assert!(rows[0].title.as_deref().eq(&Some(title)));
}

async fn revoke(host: &HeadlessHost, inbox: &mut Inbox, node: &RemoteNodeSnapshot) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let device = DEVICE.get().unwrap();
    let ack = owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: device.clone(),
        }))
        .await
        .unwrap();
    assert!(matches!(ack, CommandResponse::DeviceRevoke(r)
        if r.device_id == *device && r.revoked && r.auth_generation.is_some()));
    assert!(matches!(
        inbox.frame(node).await,
        ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked
        }
    ));
    let down = inbox
        .state(&node.node_id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    assert_eq!(
        down.disconnect_category,
        Some(RemoteDisconnectCategory::AuthRejected)
    );
    assert_eq!(down.connection_generation, node.connection_generation);
    inbox.assert_drained();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dcn_008_counted_control_connections_and_wrong_welcome() {
    let tmp = TempTestDir::new("dcn008");
    let (paths, workspace_a) = build_test_paths(&tmp, "a");
    let a = start_test_host(paths.clone());
    let (other, workspace_b) = build_test_paths(&tmp, "b");
    let b = start_test_host(other);
    let sid_a = create_session(&a, &workspace_a, "local-a").await;
    let sid_b = create_session(&b, &workspace_b, "remote-b").await;
    reject_missing_hello(&a);

    let mut trace_a = a.connection_registry().observe_frames();
    let config = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir).unwrap(),
    );
    let client = Arc::new(AttachedOwnerClient::connect_or_spawn(&config, None).unwrap());
    let slot = Arc::new(DesktopClientSlot::new(config, Arc::clone(&client), None));
    let pool = test_pool(&tmp, "dcn008-device", Some(Arc::clone(&slot)));
    assert!(
        DEVICE
            .set(pool.desktop_identity_snapshot().0.unwrap().device_id)
            .is_ok()
    );
    assert!(
        FRAME_OBSERVER
            .set(|id| {
                if DEVICE.get().is_some_and(|test| test == id) {
                    POST_HELLO.fetch_add(1, Ordering::SeqCst);
                }
            })
            .is_ok()
    );
    let mut inbox = Inbox::attach(&pool);
    let (node, mut trace_b) = connect_b(&b, &pool, &mut inbox).await;
    assert_ne!(slot.current_local_node_id(), node.node_id);
    for variant in ["node", "version", "scope"] {
        reject_welcome(variant).await;
    }
    client.send_frame(watch(SHARED_WATCH)).unwrap();
    send(&pool, &node, watch(SHARED_WATCH)).await;
    client.send_frame(list(LIST)).unwrap();
    send(&pool, &node, list(LIST)).await;
    inbox
        .summary(&node, SHARED_WATCH, 1, &sid_b, "remote-b")
        .await;
    assert_list(inbox.frame(&node).await, LIST, &sid_b, "remote-b");
    timeout(WAIT, async {
        while client.buffered_inbound_len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(client.buffered_inbound_len(), 2);
    let (tx, mut rx) = broadcast::channel(16);
    slot.attach_frame_callback_once(Arc::new(move |frame| {
        let _ = tx.send(frame);
    }));
    slot.attach_frame_callback_once(Arc::new(|_| panic!("duplicate listener")));
    let boot = client.bootstrap_state();
    assert!(boot.connected && boot.node_id == a.node_id() && boot.granted_scope == "local_owner");
    summary(&mut rx, 1, &sid_a, "local-a").await;
    assert_list(next(&mut rx).await, LIST, &sid_a, "local-a");

    inbox.unsubscribe(&pool, &node, SHARED_WATCH).await;
    assert_eq!(POST_HELLO.load(Ordering::SeqCst), 3);
    assert_eq!(counts(&mut trace_b), [0, 1, 1, 1, 1]);
    let ack = client
        .send_command(
            CommandPayload::SessionRename(SessionRenameParams {
                session_id: sid_a.clone(),
                title: Some("after-b-unsub".into()),
            }),
            WAIT,
        )
        .unwrap();
    assert!(matches!(ack, CommandResponse::SessionRename(r) if r.session_id == sid_a));
    summary(&mut rx, 2, &sid_a, "after-b-unsub").await;
    revoke(&b, &mut inbox, &node).await;
    client.send_frame(list("after-revoke")).unwrap();
    assert_list(next(&mut rx).await, "after-revoke", &sid_a, "after-b-unsub");
    client.send_frame(cancel(SHARED_WATCH)).unwrap();
    assert!(matches!(next(&mut rx).await,
        ServerFrame::SubscriptionClosed {subscription_id, reason: SubscriptionCloseReason::Unsubscribed}
        if subscription_id == SHARED_WATCH));
    assert!(matches!(
        rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(counts(&mut trace_a), [6, 1, 1, 3, 3]);
    assert_eq!(POST_HELLO.load(Ordering::SeqCst), 3);
    eprintln!(
        "DCN-008 no_hello=denied A input=6 welcome=1 commands=3 B welcome=1 post_hello=3 commands=1 revoked=true"
    );
    pool.shutdown();
    slot.close_current();
    a.shutdown().await;
    b.shutdown().await;
}
