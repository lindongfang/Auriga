//! IVS-005 / IVS-012 / IVW-023 的原生层。真实连接池、回环 TLS 网关和隔离节点。
//! 用回调替身接收窗口事件，模拟驱动在 IVW-023 专用场景回送合成工具引用。测试所有者经本机协议批准临时身份。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use auriga_desktop::desktop::blob_protocol::BlobProtocolResponse;
use auriga_protocol::{
    CommandOutcome, DeviceRevokeParams, DisconnectReason, SessionListParams, SessionPromptParams,
    SessionRenameParams, SubscriptionCloseReason, SubscriptionTarget, TimelineItemKind, WatchState,
    WatchTopic, WorkspaceReadFileParams,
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
    configured_pool(tmp, namespace, local, &DesktopClientConfig::default())
}

fn configured_pool(
    tmp: &TempTestDir,
    namespace: &str,
    local: Option<Arc<DesktopClientSlot>>,
    config: &DesktopClientConfig,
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
        config,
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
    read_blob_part(Some(local), pool, node_id, SHARED_BLOB, range).await
}

async fn read_blob_part(
    local: Option<&DesktopClientSlot>,
    pool: &Arc<RemoteNodePool>,
    node_id: &str,
    blob_id: &str,
    range: &str,
) -> BlobProtocolResponse {
    let response = handle_multinode_blob_request(
        local,
        pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{node_id}/{blob_id}"),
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

// VNOD-003 / IVS-012。只通过对端自己的本机协议检查登记和会话，不在回执中输出标识。
async fn peer_registration(
    host: &HeadlessHost,
    device_id: &str,
    session_id: &str,
) -> auriga_protocol::PairedDeviceSummary {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let Ok(CommandResponse::DeviceList(list)) = owner
        .send_command(CommandPayload::DeviceList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
    else {
        panic!("owner could not read the paired device list");
    };
    assert_eq!(list.tampered_record_count, 0);
    let [entry] = list.devices.as_slice() else {
        panic!("expected one registered device");
    };
    assert!(entry.device_id == device_id && !entry.revoked);
    assert_eq!(entry.role, auriga_protocol::RemotePeerRole::Client);
    let Ok(CommandResponse::SessionList(sessions)) = owner
        .send_command(CommandPayload::SessionList(SessionListParams::default()))
        .await
    else {
        panic!("owner could not read the session list");
    };
    assert_eq!(sessions.sessions.len(), 1);
    assert!(
        sessions.sessions[0].session_id == session_id,
        "original peer session is missing"
    );
    entry.clone()
}

fn saved_config(tmp: &TempTestDir) -> DesktopClientConfig {
    super::load_desktop_client_config(&tmp.sub("client")).expect("read isolated desktop directory")
}

async fn manual_connection(
    pool: &Arc<RemoteNodePool>,
    inbox: &mut Inbox,
    id: &str,
) -> RemoteNodeSnapshot {
    let up = pool
        .connect_node_async(id)
        .await
        .expect("manual connection");
    for status in [
        RemoteNodeConnectionStatus::Connecting,
        RemoteNodeConnectionStatus::Connected,
    ] {
        let event = inbox.state(id, status).await;
        assert_eq!(event.connection_generation, up.connection_generation);
    }
    assert_eq!(up.granted_scope.as_deref(), Some("remote_client"));
    assert_eq!(up.auto_reconnect_attempts, 0);
    inbox.assert_drained();
    up
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivs_012_vnod_003_disconnect_reopen_and_remove_preserve_peer_state() {
    let tmp = TempTestDir::new("vnod003");
    let (paths_a, ws_a) = build_test_paths(&tmp, "a");
    let (paths_b, ws_b) = build_test_paths(&tmp, "b");
    let host_a = start_test_host(paths_a);
    let host_b = start_test_host(paths_b);
    let original = create_session(&host_a, &ws_a, "selected").await;
    let other = create_session(&host_b, &ws_b, "other").await;
    let (_, address_a, _) = enable_remote_gateway_on_host(&host_a).await;
    let (_, address_b, _) = enable_remote_gateway_on_host(&host_b).await;
    let namespace = "vnod003-client";
    let pool = test_pool(&tmp, namespace, None);
    let mut inbox = Inbox::attach(&pool);
    let selected = pair(&pool, &mut inbox, &host_a, &address_a, "A").await;
    let healthy = pair(&pool, &mut inbox, &host_b, &address_b, "B").await;
    let id = &selected.node_id;
    let device = pool
        .desktop_identity_snapshot()
        .0
        .expect("identity")
        .device_id;
    let registration = peer_registration(&host_a, &device, &original).await;
    let other_registration = peer_registration(&host_b, &device, &other).await;
    let before = saved_config(&tmp).remote_nodes;
    assert_eq!(before.len(), 2);
    let retained = before
        .iter()
        .find(|n| n.node_id == healthy.node_id)
        .expect("other saved entry");
    assert!(before.iter().any(|n| &n.node_id == id));

    pool.disconnect_node(id);
    let down = inbox
        .state(id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    assert_eq!(
        down.disconnect_category,
        Some(RemoteDisconnectCategory::UserDisconnected)
    );
    pool.probe_all_connections();
    inbox
        .check_list(&pool, &healthy, "unaffected", &other, "other")
        .await;
    // 跨过自动重连的首次退避期。任何多余状态（包括短暂重连）都判失败。
    assert!(
        tokio::time::timeout(Duration::from_millis(5500), inbox.states.recv())
            .await
            .is_err()
    );
    let idle = pool.node_snapshot(id).expect("saved while offline");
    assert_eq!(idle.status, RemoteNodeConnectionStatus::Disconnected);
    assert_eq!(idle.connection_generation, down.connection_generation);
    assert_eq!(idle.auto_reconnect_attempts, 0);
    assert!(
        saved_config(&tmp).remote_nodes == before,
        "manual disconnect changed the saved directory"
    );
    assert!(
        peer_registration(&host_a, &device, &original).await == registration,
        "manual disconnect changed the peer registration"
    );

    let manual = manual_connection(&pool, &mut inbox, id).await;
    assert!(manual.connection_generation > down.connection_generation);
    inbox
        .check_list(&pool, &manual, "reconnected", &original, "selected")
        .await;
    pool.disconnect_node(id);
    let down = inbox
        .state(id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    assert_eq!(
        down.disconnect_category,
        Some(RemoteDisconnectCategory::UserDisconnected)
    );
    inbox.assert_drained();
    pool.shutdown();
    drop(pool);

    let saved = saved_config(&tmp);
    assert!(
        saved.remote_nodes == before,
        "reopening after disconnect lost a saved entry"
    );
    let reopened = configured_pool(&tmp, namespace, None, &saved);
    assert_eq!(reopened.list_nodes().len(), 2);
    assert!(
        reopened
            .desktop_identity_snapshot()
            .0
            .expect("reopened identity")
            .device_id
            == device,
        "desktop identity changed after disconnect"
    );
    assert!(reopened.node_snapshot(&healthy.node_id).is_some());
    let mut after = Inbox::attach(&reopened);
    let active = manual_connection(&reopened, &mut after, id).await;
    after
        .check_list(&reopened, &active, "reopened", &original, "selected")
        .await;
    assert!(
        peer_registration(&host_a, &device, &original).await == registration,
        "manual reconnect changed the peer registration"
    );
    reopened.remove_node(id).expect("confirmed removal");
    let gone = after
        .state(id, RemoteNodeConnectionStatus::Disconnected)
        .await;
    assert_eq!(
        gone.disconnect_category,
        Some(RemoteDisconnectCategory::UserDisconnected)
    );
    assert!(reopened.node_snapshot(id).is_none());
    assert!(reopened.node_snapshot(&healthy.node_id).is_some());
    after.assert_drained();
    reopened.shutdown();
    drop(reopened);

    let reduced = saved_config(&tmp);
    assert!(
        reduced.remote_nodes.as_slice() == std::slice::from_ref(retained),
        "removal did not retain exactly the other entry"
    );
    let final_pool = configured_pool(&tmp, namespace, None, &reduced);
    assert!(final_pool.node_snapshot(id).is_none());
    assert_eq!(final_pool.list_nodes().len(), 1);
    assert!(
        final_pool
            .desktop_identity_snapshot()
            .0
            .expect("final identity")
            .device_id
            == device,
        "desktop identity changed after removal"
    );
    let mut last = Inbox::attach(&final_pool);
    let kept = manual_connection(&final_pool, &mut last, &healthy.node_id).await;
    last.check_list(&final_pool, &kept, "retained", &other, "other")
        .await;
    assert!(
        peer_registration(&host_a, &device, &original).await == registration,
        "removal changed peer registration"
    );
    assert!(
        peer_registration(&host_b, &device, &other).await == other_registration,
        "removal affected the other registration"
    );
    last.assert_drained();
    final_pool.shutdown();
    host_a.shutdown().await;
    host_b.shutdown().await;
}

const FILE_PATH: &str = "ranges.txt";

fn seed_git_file(workspace: &Path, base: &str, current: &str) {
    let git = auriga_node::test_support::resolve_git_executable(&std::collections::BTreeMap::new())
        .expect("git on test PATH");
    // 夹具独立建库，不继承调用者的工作树、索引、模板、钩子和全局配置。
    let run = |args: &[&str]| {
        let mut cmd = std::process::Command::new(&git);
        cmd.current_dir(workspace)
            .env_clear()
            .env("HOME", workspace)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", workspace.join(".gitconfig"))
            .args(["-c", "user.name=Auriga Test"])
            .args(["-c", "user.email=auriga-test@example.invalid"])
            .args(args);
        #[cfg(windows)]
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        assert!(
            cmd.output().expect("run fixture git").status.success(),
            "isolated git setup failed"
        );
    };
    run(&["init", "--template=", "-b", "main"]);
    let file = workspace.join(FILE_PATH);
    std::fs::write(&file, base).expect("write baseline");
    run(&["add", "--", FILE_PATH]);
    run(&["commit", "--no-gpg-sign", "-m", "baseline"]);
    std::fs::write(file, current).expect("write current version");
}

async fn check_two_parts(
    pool: &Arc<RemoteNodePool>,
    node: &RemoteNodeSnapshot,
    id: &str,
    expected: &str,
    page: usize,
) {
    let total = expected.len();
    assert!(page < total && total <= 2 * page && !expected.is_char_boundary(page));
    let mut joined = Vec::with_capacity(total);
    for (start, end) in [(0, page), (page, total)] {
        let span = format!("{start}-{}", end - 1);
        let part = read_blob_part(None, pool, &node.node_id, id, &format!("bytes={span}")).await;
        assert_part(
            &part,
            &format!("bytes {span}/{total}"),
            &expected.as_bytes()[start..end],
        );
        joined.extend_from_slice(&part.body);
    }
    assert!(
        std::str::from_utf8(&joined) == Ok(expected),
        "split UTF-8 did not round-trip"
    );
}

// 同一 WSS 连接上，命令回执与时间线增量可能交错。只接受该订阅实际送达的工具正文。
async fn receive_tool_link(
    pool: &RemoteNodePool,
    node: &RemoteNodeSnapshot,
    inbox: &mut Inbox,
    session: &str,
) -> String {
    const STREAM: &str = "ivw023-stream";
    const PROMPT: &str = "ivw023-prompt";
    let subscribe = ClientFrame::Subscribe {
        subscription_id: STREAM.into(),
        target: SubscriptionTarget::CursorStream {
            stream_id: session.into(),
            resume_cursor: None,
        },
    };
    send(pool, node, subscribe).await;
    let prompt = ClientFrame::Command {
        request_id: PROMPT.into(),
        command: CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session.into(),
            text: "[IVW023_TOOL_LINK]".into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    };
    send(pool, node, prompt).await;
    let mut accepted = false;
    let mut finished = false;
    let mut link = None;
    while !accepted || !finished {
        match inbox.frame(node).await {
            ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionPrompt(ack),
                    },
            } => {
                assert!(!accepted);
                assert_eq!(request_id, PROMPT);
                assert_eq!(ack.session_id, session);
                accepted = true;
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } => {
                assert_eq!(subscription_id, STREAM);
                assert_eq!(frame.stream_id, session);
                let delta = frame.delta;
                assert!(delta.subagent_session_id.is_none());
                if delta.kind == TimelineItemKind::ToolCall {
                    assert!(link.is_none() && delta.is_complete);
                    assert_eq!(
                        delta.item_key,
                        format!("t{}:tool_call:ivw023-read", delta.turn_index)
                    );
                    let id = delta
                        .text_delta
                        .as_deref()
                        .and_then(|text| text.strip_prefix("[Read] auriga-blob://localhost/"))
                        .expect("missing tool resource");
                    assert!(auriga_protocol::sideband::is_valid_blob_id(id));
                    link = Some(id.to_owned());
                } else if delta.item_key.ends_with(":turn_end") {
                    assert_eq!(delta.kind, TimelineItemKind::AssistantMessage);
                    assert!(delta.is_complete && link.is_some());
                    finished = true;
                }
            }
            _ => panic!("unexpected response to the subscribed mock turn"),
        }
    }
    inbox.unsubscribe(pool, node, STREAM).await;
    link.expect("received tool resource")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivw_023_signed_ranges_for_git_versions_and_subscribed_tool_link() {
    const FILE_PAGE: usize = 256 * 1024;
    const TOOL_PAGE: usize = 64 * 1024;
    const TOOL_ID: &str = "ivw023-tool-0001";

    let tmp = TempTestDir::new_private("ivw023-ranges");
    let (paths, workspace) = build_test_paths(&tmp, "remote");
    let base = format!("{}基-base", "B".repeat(FILE_PAGE - 1));
    let current = format!("{}新-current", "C".repeat(FILE_PAGE - 1));
    seed_git_file(&workspace, &base, &current);
    let host = start_test_host(paths);
    let session = create_session(&host, &workspace, "ranges").await;
    let (_, address, _) = enable_remote_gateway_on_host(&host).await;
    let pool = test_pool(&tmp, "ivw023-client", None);
    let mut inbox = Inbox::attach(&pool);
    let node = pair(&pool, &mut inbox, &host, &address, "ranges").await;

    let request = ClientFrame::Command {
        request_id: "ivw023-file".into(),
        command: CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: session.clone(),
            path: FILE_PATH.into(),
            include_base: true,
        }),
    };
    send(&pool, &node, request).await;
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::WorkspaceReadFile(file),
            },
    } = inbox.frame(&node).await
    else {
        panic!("expected remote file result");
    };
    assert_eq!(request_id, "ivw023-file");
    assert_eq!(file.session_id, session);
    assert_eq!(file.path, FILE_PATH);
    assert!(!file.is_binary && !file.exceeds_size_limit);
    assert!(file.content.is_none() && file.base_content.is_none());
    assert_eq!(file.byte_len, current.len() as u64);
    assert_eq!(file.base_byte_len, Some(base.len() as u64));
    let current_id = file.content_blob_id.expect("current file link");
    let base_id = file.base_content_blob_id.expect("baseline file link");
    assert!(current_id.starts_with("ws-") && base_id.starts_with("ws-"));
    assert_ne!(current_id, base_id);
    check_two_parts(&pool, &node, &current_id, &current, FILE_PAGE).await;
    check_two_parts(&pool, &node, &base_id, &base, FILE_PAGE).await;

    // 工具正文来自模拟 ACP；资源授权来自同一远端设备的真实 HTTPS 暂存租约。
    let text = format!("{}文-tool", "T".repeat(TOOL_PAGE - 1));
    let device = pool
        .desktop_identity_snapshot()
        .0
        .expect("test identity")
        .device_id;
    let lease = pool
        .stage_remote_blob_async(
            &node.node_id,
            TOOL_ID,
            "text/plain",
            bytes::Bytes::copy_from_slice(text.as_bytes()),
        )
        .await
        .expect("stage tool text");
    assert!(
        lease.is_ephemeral && lease.owner_client_id == format!("remote:{device}"),
        "unexpected tool lease owner"
    );
    assert_eq!(lease.byte_len, text.len() as u64);
    assert_eq!(lease.blob_id, TOOL_ID);
    let received = receive_tool_link(&pool, &node, &mut inbox, &session).await;
    assert!(
        received == lease.blob_id,
        "tool referenced a different lease"
    );
    check_two_parts(&pool, &node, &received, &text, TOOL_PAGE).await;
    inbox.assert_drained();
    pool.shutdown();
    host.shutdown().await;
}

#[path = "handshake.rs"]
mod handshake;

#[path = "footprint.rs"]
mod footprint;
