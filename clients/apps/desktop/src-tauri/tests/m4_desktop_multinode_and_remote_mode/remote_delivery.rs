//! IVS-005 / IVS-012 的原生层。真实连接池、回环 TLS 网关和隔离节点。
//! 用回调替身接收窗口事件，模拟驱动只作冷会话配置。测试所有者经本机协议批准临时身份。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use auriga_desktop::desktop::blob_protocol::BlobProtocolResponse;
use auriga_protocol::{
    CommandOutcome, DeviceRevokeParams, DisconnectReason, SessionListParams, SessionRenameParams,
    SubscriptionCloseReason, SubscriptionTarget, WatchState, WatchTopic,
};
use tokio::sync::broadcast;

use super::support::InProcessProtocolClient;
use super::{
    AttachedClientConfig, AttachedOwnerClient, ClientFrame, CommandPayload, CommandResponse,
    ControllableHalfOpenProxy, DesktopClientConfig, DesktopClientSlot, DesktopDeviceKeyPolicy,
    HeadlessHost, MAIN_ORIGIN, NoopRemoteEventEmitter, PairingRequestStatusWire,
    RemoteDisconnectCategory, RemoteEventEmitter, RemoteNodeConnectionStatus, RemoteNodePool,
    RemoteNodeSnapshot, RemotePoolOptions, ServerFrame, SessionCreateParams, TempTestDir,
    blob_ingress_endpoint_for_data_dir, build_test_paths, decide_latest_pairing_on_host,
    enable_remote_gateway_on_host, handle_multinode_blob_request, issue_pairing_code_on_host,
    start_test_host, upload_ephemeral_blob_via_ingress,
};

const WAIT: Duration = Duration::from_secs(6);
const SHARED_BLOB: &str = "ivs005-shared-0001";
const SHARED_WATCH: &str = "same-watch";

fn test_pool(
    tmp: &TempTestDir,
    namespace: &str,
    local: Option<Arc<DesktopClientSlot>>,
) -> Arc<RemoteNodePool> {
    let dir = tmp.sub("client");
    std::fs::create_dir_all(&dir).expect("isolated client");
    let mut key = DesktopDeviceKeyPolicy::for_data_dir(&dir, true);
    key.prefer_hardware = false;
    key.isolated_namespace = Some(namespace.into());
    RemoteNodePool::new(
        dir,
        key,
        local,
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    )
}

async fn pair(
    pool: &Arc<RemoteNodePool>,
    inbox: &mut Inbox,
    host: &HeadlessHost,
    address: &str,
    label: &str,
) -> RemoteNodeSnapshot {
    let code = issue_pairing_code_on_host(host, Some(&format!("https://{address}"))).await;
    let pending = pool
        .submit_pairing_async(&code, Some(label))
        .await
        .expect("submit");
    assert_eq!(pending.status, PairingRequestStatusWire::Pending);
    assert!(
        decide_latest_pairing_on_host(host, true).await == pending.request_id,
        "unexpected pending request"
    );
    let result = pool
        .poll_pairing_async(&pending.pairing_session_id)
        .await
        .expect("poll");
    assert!(
        result.request_id == pending.request_id,
        "unexpected pairing result"
    );
    assert_eq!(result.status, PairingRequestStatusWire::Approved);
    let node = result.node.expect("approved connection");
    assert_eq!(node.node_id, host.node_id());
    for status in [
        RemoteNodeConnectionStatus::Connecting,
        RemoteNodeConnectionStatus::Connected,
    ] {
        let event = inbox.state(&node.node_id, status).await;
        assert_eq!(event.connection_generation, node.connection_generation);
    }
    assert_eq!(node.status, RemoteNodeConnectionStatus::Connected);
    assert_eq!(node.granted_scope.as_deref(), Some("remote_client"));
    node
}

// 所有帧按抵达顺序逐条消费。迟到、误投、重复、漏收和队列溢出都不能跳过。
type Delivery = (String, u64, ServerFrame);
struct WindowSink {
    frames: broadcast::Sender<Delivery>,
    states: broadcast::Sender<RemoteNodeSnapshot>,
}

impl RemoteEventEmitter for WindowSink {
    fn emit_remote_frame(&self, node_id: &str, generation: u64, frame: &ServerFrame) {
        let _ = self
            .frames
            .send((node_id.to_owned(), generation, frame.clone()));
    }

    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        let _ = self.states.send(snapshot.clone());
    }
}

struct Inbox {
    frames: broadcast::Receiver<Delivery>,
    states: broadcast::Receiver<RemoteNodeSnapshot>,
}

impl Inbox {
    fn attach(pool: &RemoteNodePool) -> Self {
        let (frames, rx_frames) = broadcast::channel(16);
        let (states, rx_states) = broadcast::channel(16);
        pool.set_event_emitter(Arc::new(WindowSink { frames, states }));
        Self {
            frames: rx_frames,
            states: rx_states,
        }
    }

    async fn frame(&mut self, node: &RemoteNodeSnapshot) -> ServerFrame {
        let (id, generation, frame) = tokio::time::timeout(WAIT, self.frames.recv())
            .await
            .expect("missing remote frame")
            .expect("frame queue closed or lagged");
        assert_eq!(id, node.node_id);
        assert_eq!(generation, node.connection_generation);
        frame
    }

    async fn state(
        &mut self,
        node_id: &str,
        status: RemoteNodeConnectionStatus,
    ) -> RemoteNodeSnapshot {
        let next = tokio::time::timeout(WAIT, self.states.recv())
            .await
            .expect("missing transition")
            .expect("state queue closed or lagged");
        assert_eq!(next.node_id, node_id);
        assert_eq!(next.status, status);
        next
    }

    fn assert_drained(&mut self) {
        assert!(matches!(
            self.frames.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        assert!(matches!(
            self.states.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
    }
}

async fn read_part(
    local: &DesktopClientSlot,
    pool: &Arc<RemoteNodePool>,
    node_id: &str,
    range: &str,
) -> BlobProtocolResponse {
    let response = handle_multinode_blob_request(
        Some(local),
        pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{node_id}/{SHARED_BLOB}"),
        Some(range),
    )
    .await
    .expect("blob protocol");
    for (key, value) in [
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cross-Origin-Resource-Policy", "same-site"),
        ("Access-Control-Allow-Origin", MAIN_ORIGIN),
    ] {
        assert!(
            response
                .headers
                .iter()
                .any(|(k, v)| *k == key && v == value)
        );
    }
    response
}

fn assert_part(response: &BlobProtocolResponse, content_range: &str, expected: &[u8]) {
    assert_eq!(response.status, 206);
    assert!(
        response
            .headers
            .iter()
            .any(|(k, v)| *k == "Content-Range" && v == content_range)
    );
    assert!(
        response
            .headers
            .iter()
            .any(|(k, v)| *k == "Content-Type" && v == "text/plain; charset=utf-8")
    );
    assert!(response.body.as_slice() == expected, "wrong node or range");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivs_005_next_range_after_revoke_or_disconnect_never_falls_back_to_local() {
    let tmp = TempTestDir::new("ivs005-range");
    let (paths, _) = build_test_paths(&tmp, "local");
    let local_host = start_test_host(paths.clone());
    let config = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let client = Arc::new(AttachedOwnerClient::connect_or_spawn(&config, None).expect("attach"));
    let local = Arc::new(DesktopClientSlot::new(config, client, None));
    let pool = test_pool(&tmp, "ivs005-client", Some(Arc::clone(&local)));
    let device = pool
        .desktop_identity_snapshot()
        .0
        .expect("test identity")
        .device_id;
    let ingress = blob_ingress_endpoint_for_data_dir(&paths.data_dir).expect("ingress");
    upload_ephemeral_blob_via_ingress(
        &ingress,
        SHARED_BLOB,
        "text/plain",
        b"LOCAL-01LOCAL-02",
        600,
        WAIT,
    )
    .expect("local fixture");
    let local_id = local.current_local_node_id();
    assert_part(
        &read_part(&local, &pool, &local_id, "bytes=0-7").await,
        "bytes 0-7/16",
        b"LOCAL-01",
    );

    let mut inbox = Inbox::attach(&pool);
    // 分别从正常在线、可读取的节点开始，断开组不继承撤权状态。
    for (label, bytes, category, status) in [
        (
            "revoked",
            b"REVOKE01REVOKE02",
            RemoteDisconnectCategory::AuthRejected,
            403,
        ),
        (
            "offline",
            b"DETACH01DETACH02",
            RemoteDisconnectCategory::UserDisconnected,
            503,
        ),
    ] {
        let (paths, _) = build_test_paths(&tmp, label);
        let host = start_test_host(paths);
        let (_, address, _) = enable_remote_gateway_on_host(&host).await;
        let node = pair(&pool, &mut inbox, &host, &address, label).await;
        assert_ne!(node.node_id, local_id);
        let lease = pool
            .stage_remote_blob_async(
                &node.node_id,
                SHARED_BLOB,
                "text/plain",
                bytes::Bytes::from_static(bytes),
            )
            .await
            .expect("stage on signed HTTPS connection");
        assert_eq!(lease.blob_id, SHARED_BLOB);
        assert!(lease.owner_client_id.contains(&device));
        assert_part(
            &read_part(&local, &pool, &node.node_id, "bytes=0-7").await,
            "bytes 0-7/16",
            &bytes[..8],
        );
        if category == RemoteDisconnectCategory::AuthRejected {
            let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
            let result = owner
                .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
                    device_id: device.clone(),
                }))
                .await
                .expect("revoke test device");
            assert!(matches!(result, CommandResponse::DeviceRevoke(ack)
                if ack.device_id == device && ack.revoked && ack.auth_generation.is_some()));
            assert!(matches!(
                inbox.frame(&node).await,
                ServerFrame::Goodbye {
                    reason: DisconnectReason::DeviceRevoked
                }
            ));
        } else {
            pool.disconnect_node(&node.node_id);
        }
        let closed = inbox
            .state(&node.node_id, RemoteNodeConnectionStatus::Disconnected)
            .await;
        assert_eq!(closed.disconnect_category, Some(category));
        let denied = read_part(&local, &pool, &node.node_id, "bytes=8-15").await;
        assert_eq!(denied.status, status);
        assert!(denied.body.is_empty());
        assert!(
            !denied
                .headers
                .iter()
                .any(|(key, _)| *key == "Content-Range")
        );
        assert_part(
            &read_part(&local, &pool, &local_id, "bytes=8-15").await,
            "bytes 8-15/16",
            b"LOCAL-02",
        );
        inbox.assert_drained();
        host.shutdown().await;
    }
    pool.shutdown();
    local.close_current();
    local_host.shutdown().await;
}

async fn create_session(host: &HeadlessHost, workspace: &Path, title: &str) -> String {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            session_options: std::collections::BTreeMap::new(),
            workspace_path: workspace.display().to_string(),
            harness_id: "mock".to_owned(),
            title: Some(title.into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create session")
    else {
        panic!("expected session creation");
    };
    created.session_id
}

async fn rename(host: &HeadlessHost, session: &str, title: &str) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let result = owner
        .send_command(CommandPayload::SessionRename(SessionRenameParams {
            session_id: session.into(),
            title: Some(title.into()),
        }))
        .await
        .expect("rename");
    assert!(matches!(result, CommandResponse::SessionRename(ack) if ack.session_id == session));
}

fn watch(id: &str) -> ClientFrame {
    ClientFrame::Subscribe {
        subscription_id: id.into(),
        target: SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    }
}

fn cancel(id: &str) -> ClientFrame {
    ClientFrame::Unsubscribe {
        subscription_id: id.into(),
    }
}

async fn send(pool: &RemoteNodePool, node: &RemoteNodeSnapshot, frame: ClientFrame) {
    pool.send_frame_for_generation(&node.node_id, node.connection_generation, frame)
        .await
        .expect("write to current generation");
}

impl Inbox {
    async fn summary(
        &mut self,
        node: &RemoteNodeSnapshot,
        id: &str,
        revision: u64,
        session: &str,
        title: &str,
    ) {
        let ServerFrame::WatchUpdate {
            subscription_id,
            revision: actual,
            state: WatchState::SessionsSummary(rows),
        } = self.frame(node).await
        else {
            panic!("expected a session summary on the active subscription");
        };
        assert_eq!(subscription_id, id);
        assert_eq!(actual, revision);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].session_id, session);
        assert!(
            rows[0].title.as_deref() == Some(title),
            "unexpected title in summary"
        );
    }

    async fn unsubscribe(&mut self, pool: &RemoteNodePool, node: &RemoteNodeSnapshot, id: &str) {
        send(pool, node, cancel(id)).await;
        assert!(matches!(self.frame(node).await,
            ServerFrame::SubscriptionClosed {
                subscription_id, reason: SubscriptionCloseReason::Unsubscribed,
            } if subscription_id == id));
    }

    // 同一连接上等待节点实际处理完后续请求，不能仅凭写入完成或短时静默判定。
    async fn check_list(
        &mut self,
        pool: &RemoteNodePool,
        node: &RemoteNodeSnapshot,
        request: &str,
        session: &str,
        title: &str,
    ) {
        send(
            pool,
            node,
            ClientFrame::Command {
                request_id: request.into(),
                command: CommandPayload::SessionList(SessionListParams::default()),
            },
        )
        .await;
        let ServerFrame::CommandResult {
            request_id,
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::SessionList(list),
                },
        } = self.frame(node).await
        else {
            panic!("expected a list response with no intervening subscription frame");
        };
        assert_eq!(request_id, request);
        assert_eq!(list.sessions.len(), 1);
        assert_eq!(list.sessions[0].session_id, session);
        assert!(
            list.sessions[0].title.as_deref() == Some(title),
            "unexpected title in list"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivs_012_late_unsubscribe_preserves_new_generation_and_healthy_node() {
    let tmp = TempTestDir::new("ivs012-watch");
    let (paths_a, ws_a) = build_test_paths(&tmp, "a");
    let (paths_b, ws_b) = build_test_paths(&tmp, "b");
    let host_a = start_test_host(paths_a);
    let host_b = start_test_host(paths_b);
    let session_a = create_session(&host_a, &ws_a, "a1").await;
    let session_b = create_session(&host_b, &ws_b, "b1").await;
    let (_, upstream, _) = enable_remote_gateway_on_host(&host_a).await;
    let (_, address_b, _) = enable_remote_gateway_on_host(&host_b).await;
    let proxy = ControllableHalfOpenProxy::start(upstream.parse().expect("loopback")).await;
    let pool = test_pool(&tmp, "ivs012-client", None);
    let mut inbox = Inbox::attach(&pool);
    let c1 = pair(
        &pool,
        &mut inbox,
        &host_a,
        &proxy.listen_addr.to_string(),
        "A",
    )
    .await;
    let healthy = pair(&pool, &mut inbox, &host_b, &address_b, "B").await;
    assert_ne!(c1.node_id, healthy.node_id);
    send(&pool, &c1, watch(SHARED_WATCH)).await;
    inbox.summary(&c1, SHARED_WATCH, 1, &session_a, "a1").await;
    send(&pool, &healthy, watch(SHARED_WATCH)).await;
    inbox
        .summary(&healthy, SHARED_WATCH, 1, &session_b, "b1")
        .await;

    // 只切断 A 的加密字节流。等待最近入站免探测窗结束，断开和恢复都以事件定序。
    proxy.set_blackhole(true);
    rename(&host_a, &session_a, "a2").await;
    rename(&host_b, &session_b, "b2").await;
    inbox
        .summary(&healthy, SHARED_WATCH, 2, &session_b, "b2")
        .await;
    tokio::time::sleep(RemotePoolOptions::default().probe_recent_skip).await;
    pool.probe_all_connections();
    let down = inbox
        .state(&c1.node_id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    proxy.set_blackhole(false);
    assert_eq!(down.connection_generation, c1.connection_generation);
    assert_eq!(
        down.disconnect_category,
        Some(RemoteDisconnectCategory::NetworkUnreachable)
    );
    let retry = inbox
        .state(&c1.node_id, RemoteNodeConnectionStatus::Connecting)
        .await;
    let c2 = inbox
        .state(&c1.node_id, RemoteNodeConnectionStatus::Connected)
        .await;
    assert_eq!(retry.connection_generation, c2.connection_generation);
    assert!(c2.connection_generation > c1.connection_generation);
    assert_eq!(c2.auto_reconnect_attempts, 1);
    assert_eq!(c2.granted_scope.as_deref(), Some("remote_client"));

    // C2 先收到同号新快照，再把过期退订直接交给原生池。若它抵达 C2，
    // Node 会先回 SubscriptionClosed，随后的列表回执和真实改名更新均无法满足预期。
    send(&pool, &c2, watch(SHARED_WATCH)).await;
    inbox.summary(&c2, SHARED_WATCH, 1, &session_a, "a2").await;
    let denied = pool
        .send_frame_for_generation(&c1.node_id, c1.connection_generation, cancel(SHARED_WATCH))
        .await
        .expect_err("stale unsubscribe must not be sent");
    assert!(denied.starts_with("未发送"));
    inbox
        .check_list(&pool, &c2, "after-stale", &session_a, "a2")
        .await;
    rename(&host_a, &session_a, "a3").await;
    inbox.summary(&c2, SHARED_WATCH, 2, &session_a, "a3").await;

    // 正常退订必须收到对端确认。C2 的另一订阅及 B 原连接均继续接收真实变更。
    send(&pool, &c2, watch("witness")).await;
    inbox.summary(&c2, "witness", 1, &session_a, "a3").await;
    inbox.unsubscribe(&pool, &c2, SHARED_WATCH).await;
    rename(&host_a, &session_a, "a4").await;
    inbox.summary(&c2, "witness", 2, &session_a, "a4").await;
    rename(&host_b, &session_b, "b3").await;
    inbox
        .summary(&healthy, SHARED_WATCH, 3, &session_b, "b3")
        .await;
    inbox
        .check_list(&pool, &c2, "after-close", &session_a, "a4")
        .await;
    inbox.unsubscribe(&pool, &c2, "witness").await;
    inbox.unsubscribe(&pool, &healthy, SHARED_WATCH).await;
    inbox.assert_drained();
    pool.shutdown();
    drop(proxy);
    host_a.shutdown().await;
    host_b.shutdown().await;
}
