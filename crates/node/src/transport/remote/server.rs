//! Direct TLS 1.3 Only 单端口 `hyper` HTTP/1.1 + WSS + `/blobs` + `/pair` 纯协议网关服务器。
//!
//! 严格安全边界：
//! - 严禁托管或返回任何静态网页（HTML/JS/CSS），非协议白名单路径一律返回 `404`；
//! - `/api/access/v1/ws` 强制 5 秒首帧 `Hello` 超时、`256 KiB` 帧/消息硬上限（`WebSocketConfig` 分配前拒绝）及心跳超时 `Goodbye(HeartbeatTimeout)`；
//! - `POST /api/access/v1/blobs` 先调用 `authorize_blob_write` 核验头鉴权与写权后再流式读取请求体（超 `16 MiB` 立即中止返 `413`）；
//! - `POST /api/access/v1/pair` 流式读取上限 `8 KiB`（超限返 `413`）。

use std::convert::Infallible;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use auriga_protocol::{
    ClientFrame, ContractErrorCategory, DeviceAssertion, DisconnectReason, MAX_CONTROL_FRAME_BYTES,
    ServerFrame,
};
use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt as _, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_util::sync::CancellationToken;

use super::{
    BLOB_ROUTE_PREFIX, PAIR_ROUTE_PATH, PAIR_ROUTE_PREFIX, ProvisionedTlsMaterials, RemoteBackend,
    RemoteBlobUploadInput, RemoteGatewayConfig, RemoteHttpError, RemotePairingSubmitInput,
    RemoteWsChannel, TlsProvisioningMode, WS_ROUTE_PATH,
};

type ConnectionTask = super::BoxFuture<'static, ()>;
type GatewayResponse = Response<Full<Bytes>>;

/// 正在监听运行的远程纯协议网关生命周期句柄（支持热关闭与排空释放端口）。
pub struct RunningRemoteGateway {
    listen_addr: SocketAddr,
    mode: TlsProvisioningMode,
    spki_fingerprint_hex: String,
    active_connections: Arc<AtomicU32>,
    accept_cancel: CancellationToken,
    conn_cancel: CancellationToken,
    accept_task: Mutex<Option<JoinHandle<()>>>,
    supervisor_task: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for RunningRemoteGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningRemoteGateway")
            .field("listen_addr", &self.listen_addr)
            .field("mode", &self.mode)
            .field("spki_fingerprint_hex", &self.spki_fingerprint_hex)
            .field("active_connections", &self.active_remote_connections())
            .finish_non_exhaustive()
    }
}

impl RunningRemoteGateway {
    /// 返回当前实际绑定的本地监听地址。
    #[must_use]
    pub const fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    /// 返回当前 TLS 供应模式。
    #[must_use]
    pub const fn mode(&self) -> TlsProvisioningMode {
        self.mode
    }

    /// 返回当前活跃叶证书的 SPKI SHA-256 64 位小写十六进制指纹。
    #[must_use]
    pub fn spki_fingerprint_hex(&self) -> &str {
        &self.spki_fingerprint_hex
    }

    /// 返回当前活跃远程连接数（含活跃 WSS 与在途升级连接）。
    #[must_use]
    pub fn active_remote_connections(&self) -> u32 {
        self.active_connections.load(Ordering::Acquire)
    }

    /// 立即停止受理新连接并关闭 `TcpListener` 释放监听端口。
    pub async fn stop_accepting(&self) {
        self.accept_cancel.cancel();
        let handle = self.accept_task.lock().await.take();
        if let Some(h) = handle {
            let _ = h.await;
        }
    }

    /// 停止受理新连接、取消活跃连接并等待排空退出（超时后强制中止剩余任务）。
    pub async fn shutdown_and_drain(&self, drain_timeout: Duration) {
        self.stop_accepting().await;
        self.conn_cancel.cancel();
        let sup = self.supervisor_task.lock().await.take();
        if let Some(mut h) = sup
            && tokio::time::timeout(drain_timeout, &mut h).await.is_err()
        {
            // 监督任务直接拥有连接，超时回收 JoinSet 时一并取消剩余任务。
            h.abort();
            let _ = h.await;
        }
    }

    /// 非阻塞触发取消（供宿主 `Drop` 安全网使用）。
    pub fn cancel_now(&self) {
        self.accept_cancel.cancel();
        self.conn_cancel.cancel();
    }
}

/// 绑定目标地址并启动 Direct TLS 1.3 单端口纯协议远程网关。
///
/// # Errors
///
/// TCP 绑定失败时返回可读错误说明。
pub async fn start_remote_gateway<B>(
    listen_addr: SocketAddr,
    tls: ProvisionedTlsMaterials,
    backend: Arc<B>,
    config: RemoteGatewayConfig,
) -> Result<RunningRemoteGateway, String>
where
    B: RemoteBackend + 'static,
    B::Session: Into<RemoteWsChannel>,
{
    let listener = TcpListener::bind(listen_addr)
        .await
        .map_err(|err| format!("绑定远程网关监听地址 {listen_addr} 失败：{err}"))?;
    let actual_addr = listener
        .local_addr()
        .map_err(|err| format!("读取远程网关实际监听端口失败：{err}"))?;

    let acceptor = TlsAcceptor::from(Arc::clone(&tls.server_config));
    let active_connections = Arc::new(AtomicU32::new(0));
    let accept_cancel = CancellationToken::new();
    let conn_cancel = CancellationToken::new();
    let (conn_tx, mut conn_rx) = mpsc::unbounded_channel::<ConnectionTask>();

    let supervisor_task = tokio::spawn(async move {
        let mut join_set: JoinSet<()> = JoinSet::new();
        loop {
            tokio::select! {
                maybe_handle = conn_rx.recv() => {
                    if let Some(handle) = maybe_handle {
                        join_set.spawn(handle);
                    } else {
                        break;
                    }
                }
                Some(_) = join_set.join_next(), if !join_set.is_empty() => {}
            }
        }
        while join_set.join_next().await.is_some() {}
    });

    let spki_hex = tls.spki_fingerprint_hex.clone();
    let accept_cancel_loop = accept_cancel.clone();
    let conn_cancel_loop = conn_cancel.clone();
    let active_for_loop = Arc::clone(&active_connections);
    let spki_for_loop = spki_hex.clone();

    let accept_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                () = accept_cancel_loop.cancelled() => break,
                accepted = listener.accept() => {
                    let Ok((tcp, _peer_addr)) = accepted else {
                        continue;
                    };
                    let _ = tcp.set_nodelay(true);
                    let handle = Box::pin(serve_accepted_tls_connection(
                        tcp,
                        acceptor.clone(),
                        Arc::clone(&backend),
                        spki_for_loop.clone(),
                        config,
                        Arc::clone(&active_for_loop),
                        conn_cancel_loop.clone(),
                        conn_tx.clone(),
                    ));
                    let _ = conn_tx.send(handle);
                }
            }
        }
        drop(listener);
        drop(conn_tx);
    });

    Ok(RunningRemoteGateway {
        listen_addr: actual_addr,
        mode: tls.mode,
        spki_fingerprint_hex: spki_hex,
        active_connections,
        accept_cancel,
        conn_cancel,
        accept_task: Mutex::new(Some(accept_task)),
        supervisor_task: Mutex::new(Some(supervisor_task)),
    })
}

/// 在单条已受理 TCP 连接上完成 TLS 1.3 握手并伺服 HTTP/1.1 与 WebSocket 升级路由。
#[allow(clippy::too_many_arguments)]
async fn serve_accepted_tls_connection<B>(
    tcp: tokio::net::TcpStream,
    tls_acc: TlsAcceptor,
    backend: Arc<B>,
    spki_hex: String,
    config: RemoteGatewayConfig,
    active_connections: Arc<AtomicU32>,
    c_cancel: CancellationToken,
    supervisor_tx: mpsc::UnboundedSender<ConnectionTask>,
) where
    B: RemoteBackend + 'static,
    B::Session: Into<RemoteWsChannel>,
{
    let Ok(tls_res) = tokio::select!(()=c_cancel.cancelled()=>return,res=tokio::time::timeout(config.handshake_timeout,tls_acc.accept(tcp))=>res)
    else {
        return;
    };
    let Ok(tls_stream) = tls_res else {
        return;
    };
    let ctx = Arc::new(GatewayConnContext {
        backend,
        spki_hex,
        config,
        active_connections,
        conn_cancel: c_cancel.clone(),
    });
    let io = TokioIo::new(tls_stream);
    let svc = service_fn(move |req: Request<Incoming>| {
        let ctx = Arc::clone(&ctx);
        let sup_tx = supervisor_tx.clone();
        async move { Ok::<_, Infallible>(route_http_request(ctx, sup_tx, req).await) }
    });
    let conn = http1::Builder::new()
        .keep_alive(true)
        .serve_connection(io, svc)
        .with_upgrades();
    let mut pinned = pin!(conn);
    tokio::select! {
        _ = &mut pinned => {}
        () = c_cancel.cancelled() => {
            pinned.as_mut().graceful_shutdown();
            let _ = tokio::time::timeout(Duration::from_millis(500), pinned).await;
        }
    }
}

struct GatewayConnContext<B> {
    backend: Arc<B>,
    spki_hex: String,
    config: RemoteGatewayConfig,
    active_connections: Arc<AtomicU32>,
    conn_cancel: CancellationToken,
}

struct ActiveConnectionGuard {
    counter: Arc<AtomicU32>,
}

impl ActiveConnectionGuard {
    fn enter(counter: Arc<AtomicU32>) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self { counter }
    }
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn route_http_request<B>(
    ctx: Arc<GatewayConnContext<B>>,
    supervisor_tx: mpsc::UnboundedSender<ConnectionTask>,
    req: Request<Incoming>,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
    B::Session: Into<RemoteWsChannel>,
{
    let path = req.uri().path().to_owned();
    let method = req.method().clone();

    if path == WS_ROUTE_PATH {
        if method != Method::GET {
            return method_not_allowed("GET");
        }
        return handle_ws_upgrade(ctx, &supervisor_tx, req);
    }

    if path == BLOB_ROUTE_PREFIX {
        if method != Method::POST {
            return method_not_allowed("POST");
        }
        return handle_blob_post(ctx, req).await;
    }

    if let Some(blob_id) = path.strip_prefix(&format!("{BLOB_ROUTE_PREFIX}/")) {
        if method != Method::GET {
            return method_not_allowed("GET");
        }
        return handle_blob_get(ctx, req, blob_id).await;
    }

    if path == PAIR_ROUTE_PATH {
        if method != Method::POST {
            return method_not_allowed("POST");
        }
        return handle_pair_post(ctx, req).await;
    }

    if let Some(request_id) = path.strip_prefix(PAIR_ROUTE_PREFIX) {
        if method != Method::GET {
            return method_not_allowed("GET");
        }
        return handle_pair_get(ctx, req, request_id).await;
    }

    text_response(StatusCode::NOT_FOUND, "not found")
}

fn handle_ws_upgrade<B>(
    ctx: Arc<GatewayConnContext<B>>,
    supervisor_tx: &mpsc::UnboundedSender<ConnectionTask>,
    req: Request<Incoming>,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
    B::Session: Into<RemoteWsChannel>,
{
    let headers = req.headers();
    let upgrade_ok = headers
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("websocket"));
    let connection_ok = headers
        .get(header::CONNECTION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("upgrade"))
        });
    let version_ok = headers
        .get("sec-websocket-version")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == "13");
    let Some(ws_key) = headers
        .get("sec-websocket-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return text_response(StatusCode::BAD_REQUEST, "missing sec-websocket-key");
    };

    if !upgrade_ok || !connection_ok || !version_ok {
        return text_response(StatusCode::BAD_REQUEST, "invalid websocket upgrade headers");
    }

    let accept_key = derive_accept_key(ws_key.as_bytes());
    let upgraded = hyper::upgrade::on(req);

    // 将升级后的 WS 会话任务注册到监督 JoinSet（ctx 本身不持有 supervisor_tx，避免停机通道关闭形成引用环）。
    let ws_handle = Box::pin(async move {
        let upgraded_io = tokio::select! {
            biased;
            () = ctx.conn_cancel.cancelled() => return,
            res = upgraded => match res {
                Ok(io) => io,
                Err(_) => return,
            },
        };
        let mut ws_cfg = WebSocketConfig::default();
        ws_cfg.max_frame_size = Some(MAX_CONTROL_FRAME_BYTES);
        ws_cfg.max_message_size = Some(MAX_CONTROL_FRAME_BYTES);
        let ws =
            WebSocketStream::from_raw_socket(TokioIo::new(upgraded_io), Role::Server, Some(ws_cfg))
                .await;
        run_ws_session(ctx, ws).await;
    });
    let _ = supervisor_tx.send(ws_handle);

    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "Upgrade")
        .header("Sec-WebSocket-Accept", accept_key)
        .body(Full::new(Bytes::new()))
        .unwrap_or_else(|_| {
            text_response(StatusCode::INTERNAL_SERVER_ERROR, "upgrade build failed")
        })
}

async fn send_ws_server_frame<S>(ws: &mut WebSocketStream<S>, frame: &ServerFrame) -> bool
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let Ok(json) = serde_json::to_string(frame) else {
        return false;
    };
    ws.send(Message::Text(json.into())).await.is_ok()
}

async fn close_ws_gracefully<S>(ws: &mut WebSocketStream<S>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let _ = ws.close(None).await;
    // 短暂等待对端收完下行 Goodbye/Close 并回复 Close 帧或关闭写端，避免立即 drop socket 触发 Windows TCP RST 吞掉末尾帧。
    let _ = tokio::time::timeout(Duration::from_millis(150), async {
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, Message::Close(_)) {
                break;
            }
        }
    })
    .await;
}

#[allow(clippy::too_many_lines)]
async fn run_ws_session<B, S>(ctx: Arc<GatewayConnContext<B>>, mut ws: WebSocketStream<S>)
where
    B: RemoteBackend + 'static,
    B::Session: Into<RemoteWsChannel>,
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let _guard = ActiveConnectionGuard::enter(Arc::clone(&ctx.active_connections));

    // 1. 首帧握手（限定 handshake_timeout，仅读取一次 Hello）。
    let first_hello = tokio::select! {
        biased;
        () = ctx.conn_cancel.cancelled() => {
            let _ = send_ws_server_frame(&mut ws, &ServerFrame::Goodbye {
                reason: DisconnectReason::HostShutdown,
            }).await;
            close_ws_gracefully(&mut ws).await;
            return;
        }
        res = tokio::time::timeout(ctx.config.handshake_timeout, read_first_hello(&mut ws)) => {
            match res {
                Ok(Ok(pair)) => pair,
                Ok(Err(reason)) => {
                    let _ = send_ws_server_frame(&mut ws, &ServerFrame::Goodbye { reason }).await;
                    close_ws_gracefully(&mut ws).await;
                    return;
                }
                Err(_) => {
                    let _ = send_ws_server_frame(&mut ws, &ServerFrame::Goodbye {
                        reason: DisconnectReason::Unauthorized,
                    }).await;
                    close_ws_gracefully(&mut ws).await;
                    return;
                }
            }
        }
    };

    let (hello, assertion) = first_hello;
    if let Err(err_cat) = hello.validate_version() {
        let reason = match err_cat {
            ContractErrorCategory::ProtocolIncompatible => DisconnectReason::ProtocolIncompatible,
            _ => DisconnectReason::Unauthorized,
        };
        let _ = send_ws_server_frame(&mut ws, &ServerFrame::Goodbye { reason }).await;
        close_ws_gracefully(&mut ws).await;
        return;
    }
    if !hello.client_kind.is_known_remote() {
        let _ = send_ws_server_frame(
            &mut ws,
            &ServerFrame::Goodbye {
                reason: DisconnectReason::Unauthorized,
            },
        )
        .await;
        close_ws_gracefully(&mut ws).await;
        return;
    }

    #[cfg(feature = "test-support")]
    let peer_id = assertion.device_id.clone();
    let admitted = match ctx
        .backend
        .authenticate_ws(hello, assertion, &ctx.spki_hex)
        .await
    {
        Ok(peer) => peer,
        Err(ContractErrorCategory::ProtocolIncompatible) => {
            let _ = send_ws_server_frame(
                &mut ws,
                &ServerFrame::Goodbye {
                    reason: DisconnectReason::ProtocolIncompatible,
                },
            )
            .await;
            close_ws_gracefully(&mut ws).await;
            return;
        }
        Err(_) => {
            let _ = send_ws_server_frame(
                &mut ws,
                &ServerFrame::Goodbye {
                    reason: DisconnectReason::Unauthorized,
                },
            )
            .await;
            close_ws_gracefully(&mut ws).await;
            return;
        }
    };

    pump_ws(
        &mut ws,
        admitted.into_session().into(),
        &ctx.conn_cancel,
        ctx.config,
        #[cfg(feature = "test-support")]
        &peer_id,
    )
    .await;
}

#[cfg(test)]
mod revoke_tests;

#[cfg(test)]
pub(crate) async fn pump_test_channel(stream: tokio::io::DuplexStream, channel: RemoteWsChannel) {
    let mut ws = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
    pump_ws(
        &mut ws,
        channel,
        &CancellationToken::new(),
        RemoteGatewayConfig::default(),
        #[cfg(feature = "test-support")]
        "test",
    )
    .await;
}

const INVALIDATION_GRACE: Duration = Duration::from_millis(500);

async fn finish_ws<S>(
    ws: &mut WebSocketStream<S>,
    reason: Option<DisconnectReason>,
    check: impl Fn() -> Option<(DisconnectReason, std::time::Instant)>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // 停机、心跳等候选原因也须在实际写之前让位于已经发生的失效。
    let candidate =
        reason.and_then(|reason| serde_json::to_string(&ServerFrame::Goodbye { reason }).ok());
    let cause = check();
    let until = cause.map_or_else(std::time::Instant::now, |(_, start)| start) + INVALIDATION_GRACE;
    if std::time::Instant::now() >= until {
        return;
    }
    let _ = tokio::time::timeout_at(until.into(), async {
        if let Some((reason, _)) = cause {
            if !send_ws_server_frame(ws, &ServerFrame::Goodbye { reason }).await {
                return;
            }
        } else if let Some(json) = candidate
            && ws.send(Message::Text(json.into())).await.is_err()
        {
            return;
        }
        close_ws_gracefully(ws).await;
    })
    .await;
}

// 不取消再重试可能已经部分写出的帧。失效前已开始的写、告别和 Close 共用一个截止点。
async fn close_deadline(
    invalidated: &CancellationToken,
    shutdown: &CancellationToken,
    check: impl Fn() -> Option<(DisconnectReason, std::time::Instant)>,
) {
    let start = tokio::select! {
        biased;
        () = invalidated.cancelled() => {
            let Some((_, at)) = check() else { return };
            at
        }
        () = shutdown.cancelled() => std::time::Instant::now(),
    };
    tokio::time::sleep_until((start + INVALIDATION_GRACE).into()).await;
}

// 宿主开始排空比网关停止更早。不能等到网关热关闭时才重新计时。
async fn host_deadline(
    mut shutdown: watch::Receiver<Option<std::time::Instant>>,
) -> std::time::Instant {
    let until = shutdown
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|at| *at);
    match until {
        Some(at) => at,
        None => std::future::pending().await,
    }
}

async fn host_expiry(shutdown: watch::Receiver<Option<std::time::Instant>>) {
    let at = host_deadline(shutdown).await;
    if at > std::time::Instant::now() {
        tokio::time::sleep_until(at.into()).await;
    }
}

async fn handoff_frame(sender: &mpsc::Sender<ClientFrame>, frame: ClientFrame) -> bool {
    #[cfg(test)]
    let _ = revoke_tests::BEFORE_HANDOFF.try_with(|run| run());
    sender.send(frame).await.is_ok()
}

fn queued_goodbye(rx: &mut mpsc::Receiver<ServerFrame>) -> Option<DisconnectReason> {
    match rx.try_recv() {
        Ok(ServerFrame::Goodbye { reason }) => Some(reason),
        _ => None,
    }
}

async fn pump_ws<S>(
    ws: &mut WebSocketStream<S>,
    channel: RemoteWsChannel,
    shutdown: &CancellationToken,
    config: RemoteGatewayConfig,
    #[cfg(feature = "test-support")] peer_id: &str,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let expired = close_deadline(&channel.invalidated, shutdown, channel.check.as_ref());
    let host_expired = host_expiry(channel.host_shutdown.clone());
    let pump = async {
        let mut stopping = pin!(host_deadline(channel.host_shutdown.clone()));
        let mut tx = Some(channel.tx);
        let mut rx = channel.rx;
        let mut last_activity = tokio::time::Instant::now();
        let interval = config.ping_interval.max(Duration::from_millis(10));
        let timeout = config.pong_timeout.max(Duration::from_millis(20));
        let mut ping = tokio::time::interval_at(last_activity + interval, interval);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        let reason = loop {
            let outbound = if tx.is_none() {
                // 上行交接失败可能发生在轮询停机信号之后，须重新核对再处理队首。
                if !shutdown.is_cancelled() && channel.host_shutdown.borrow().is_none() {
                    break queued_goodbye(&mut rx);
                }
                // 停机时保留原有短暂排空，但失效优先于任何待发业务。
                tokio::select! {
                    biased;
                    () = channel.invalidated.cancelled() => break None,
                    result = tokio::time::timeout(Duration::from_millis(40), rx.recv()) => {
                        let Ok(Some(frame)) = result else {break Some(DisconnectReason::HostShutdown)};
                        frame
                    }
                }
            } else {
                tokio::select! {
                    biased;
                    () = channel.invalidated.cancelled() => break None,
                    _ = &mut stopping => { drop(tx.take()); continue; }
                    () = shutdown.cancelled() => {
                        drop(tx.take());
                        continue;
                    }
                    () = tokio::time::sleep_until(last_activity + timeout) => break Some(DisconnectReason::HeartbeatTimeout),
                    _ = ping.tick() => {
                        if ws.send(Message::Ping(Bytes::new())).await.is_err() {return;}
                        continue;
                    }
                    next = rx.recv() => {
                        let Some(frame) = next else {break None};
                        frame
                    }
                    message = ws.next() => {
                        let Some(Ok(message)) = message else {return};
                        last_activity = tokio::time::Instant::now();
                        match message {
                            Message::Text(text) => {
                                let Ok(frame) = serde_json::from_str::<ClientFrame>(text.as_str()) else {
                                    break Some(DisconnectReason::Unauthorized);
                                };
                                #[cfg(feature="test-support")]
                                if let Some(observe) = FRAME_OBSERVER.get() {observe(peer_id);}
                                if (channel.check)().is_some() {break None;}
                                if let Some(sender) = &tx {
                                    tokio::select! {
                                        biased;
                                        () = channel.invalidated.cancelled() => break None,
                                        _ = &mut stopping => {drop(tx.take());}
                                        () = shutdown.cancelled() => {drop(tx.take());}
                                        delivered = handoff_frame(sender, frame) => {
                                            if !delivered {drop(tx.take());}
                                        }
                                    }
                                }
                            }
                            Message::Ping(payload) => {
                                if ws.send(Message::Pong(payload)).await.is_err() {return;}
                            }
                            Message::Binary(_) => break Some(DisconnectReason::Unauthorized),
                            Message::Close(_) => return,
                            Message::Pong(_) | Message::Frame(_) => {}
                        }
                        continue;
                    }
                }
            };
            if let ServerFrame::Goodbye { reason } = outbound {
                break Some(reason);
            }
            let Ok(json) = serde_json::to_string(&outbound) else {
                return;
            };
            // 业务交付边界放在编码之后，失效广播还在排队时也不能把旧业务交给网络。
            if (channel.check)().is_some() {
                break None;
            }
            if ws.send(Message::Text(json.into())).await.is_err() {
                return;
            }
        };

        drop((tx, rx));
        finish_ws(ws, reason, channel.check.as_ref()).await;
    };
    tokio::select! {
        biased;
        () = host_expired => {}
        () = expired => {}
        () = pump => {}
    }
}

async fn read_first_hello<S>(
    ws: &mut WebSocketStream<S>,
) -> Result<(auriga_protocol::HelloFrame, DeviceAssertion), DisconnectReason>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => {
                let Ok(frame) = serde_json::from_str::<ClientFrame>(text.as_str()) else {
                    return Err(DisconnectReason::Unauthorized);
                };
                match frame {
                    ClientFrame::Hello {
                        hello,
                        device_assertion: Some(assertion),
                    } => return Ok((hello, assertion)),
                    _ => return Err(DisconnectReason::Unauthorized),
                }
            }
            Some(Ok(Message::Ping(payload))) => {
                if ws.send(Message::Pong(payload)).await.is_err() {
                    return Err(DisconnectReason::Unauthorized);
                }
            }
            Some(Ok(Message::Pong(_))) => {}
            _ => return Err(DisconnectReason::Unauthorized),
        }
    }
}

fn extract_device_assertion_from_headers(req: &Request<Incoming>) -> Option<DeviceAssertion> {
    let auth_raw = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let mut parts = auth_raw.splitn(2, ' ');
    let scheme = parts.next()?.trim();
    let token = parts.next()?.trim();
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
        return None;
    }
    let device_id = req
        .headers()
        .get("x-auriga-device-id")?
        .to_str()
        .ok()?
        .trim();
    if device_id.is_empty() {
        return None;
    }
    Some(DeviceAssertion {
        device_id: device_id.to_owned(),
        compact_jws: token.to_owned(),
    })
}

async fn handle_blob_get<B>(
    ctx: Arc<GatewayConnContext<B>>,
    req: Request<Incoming>,
    blob_id: &str,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
{
    let Some(assertion) = extract_device_assertion_from_headers(&req) else {
        return http_error_response(&RemoteHttpError::unauthorized("缺少设备鉴权请求头"));
    };
    if blob_id.is_empty() {
        return http_error_response(&RemoteHttpError::bad_request("缺少 blobId"));
    }
    let range_header = req
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());

    match ctx
        .backend
        .read_blob_range(assertion, &ctx.spki_hex, blob_id, range_header)
        .await
    {
        Ok(outcome) => {
            let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::OK);
            let mut builder = Response::builder()
                .status(status)
                .header(header::CACHE_CONTROL, "no-store")
                .header("X-Content-Type-Options", "nosniff")
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_TYPE, outcome.content_type);
            if let Some(content_range) = outcome.content_range {
                builder = builder.header(header::CONTENT_RANGE, content_range);
            }
            builder
                .body(Full::new(Bytes::from(outcome.body)))
                .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "build err"))
        }
        Err(err) => {
            let mut resp = http_error_response(&err);
            let headers = resp.headers_mut();
            headers.insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-store"),
            );
            headers.insert(
                "x-content-type-options",
                header::HeaderValue::from_static("nosniff"),
            );
            resp
        }
    }
}

fn is_valid_blob_id_header(blob_id: &str) -> bool {
    (16..=64).contains(&blob_id.len())
        && blob_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn handle_blob_post<B>(
    ctx: Arc<GatewayConnContext<B>>,
    req: Request<Incoming>,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
{
    let Some(assertion) = extract_device_assertion_from_headers(&req) else {
        return http_error_response(&RemoteHttpError::unauthorized("缺少设备鉴权请求头"));
    };
    let Some(blob_id) = req
        .headers()
        .get("x-auriga-blob-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|id| is_valid_blob_id_header(id))
        .map(str::to_owned)
    else {
        return http_error_response(&RemoteHttpError::bad_request("X-Auriga-Blob-Id 非法"));
    };
    let Some(media_type) = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|ct| !ct.is_empty() && !ct.chars().any(char::is_control))
        .map(str::to_owned)
    else {
        return http_error_response(&RemoteHttpError::bad_request("缺少合法 Content-Type"));
    };

    if let Some(cl_val) = req.headers().get(header::CONTENT_LENGTH) {
        let Ok(cl_str) = cl_val.to_str() else {
            return http_error_response(&RemoteHttpError::bad_request("Content-Length 非法"));
        };
        let Ok(cl_num) = cl_str.trim().parse::<usize>() else {
            return http_error_response(&RemoteHttpError::bad_request("Content-Length 非法"));
        };
        if cl_num > ctx.config.max_blob_upload_bytes {
            return http_error_response(&RemoteHttpError::payload_too_large(
                "Blob 体积超出 16 MiB 硬上限",
            ));
        }
    }

    // 必须在读取任何 HTTP 请求体字节前完成设备 JWS 与写权限预检，防止未授权大流 DoS。
    let ticket = match ctx
        .backend
        .authorize_blob_write(assertion, &ctx.spki_hex)
        .await
    {
        Ok(t) => t,
        Err(err) => return http_error_response(&err),
    };

    let bytes = match read_body_bounded(req.into_body(), ctx.config.max_blob_upload_bytes).await {
        Ok(b) => b,
        Err(err) => return http_error_response(&err),
    };

    match ctx
        .backend
        .stage_ephemeral_blob(
            ticket,
            RemoteBlobUploadInput {
                blob_id,
                media_type,
                bytes,
            },
        )
        .await
    {
        Ok(staged) => json_response(StatusCode::CREATED, &staged),
        Err(err) => http_error_response(&err),
    }
}

async fn handle_pair_post<B>(
    ctx: Arc<GatewayConnContext<B>>,
    req: Request<Incoming>,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
{
    if let Some(cl_val) = req.headers().get(header::CONTENT_LENGTH)
        && let Ok(cl_str) = cl_val.to_str()
        && let Ok(cl_num) = cl_str.trim().parse::<usize>()
        && cl_num > ctx.config.max_pair_body_bytes
    {
        return http_error_response(&RemoteHttpError::payload_too_large("配对请求体超过 8 KiB"));
    }

    let body_bytes = match read_body_bounded(req.into_body(), ctx.config.max_pair_body_bytes).await
    {
        Ok(b) => b,
        Err(err) => return http_error_response(&err),
    };
    let Ok(input) = serde_json::from_slice::<RemotePairingSubmitInput>(&body_bytes) else {
        return http_error_response(&RemoteHttpError::bad_request("配对请求 JSON 载荷非法"));
    };

    match ctx.backend.submit_pairing_request(input).await {
        Ok(outcome) => json_response(StatusCode::ACCEPTED, &outcome),
        Err(err) => http_error_response(&err),
    }
}

async fn handle_pair_get<B>(
    ctx: Arc<GatewayConnContext<B>>,
    req: Request<Incoming>,
    request_id: &str,
) -> GatewayResponse
where
    B: RemoteBackend + 'static,
{
    if request_id.trim().is_empty() || request_id.contains('/') {
        return http_error_response(&RemoteHttpError::not_found("配对请求不存在"));
    }
    let poll_token = req
        .headers()
        .get("x-auriga-poll-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or_default();

    match ctx
        .backend
        .poll_pairing_request(request_id, poll_token)
        .await
    {
        Ok(outcome) => json_response(StatusCode::OK, &outcome),
        Err(err) => http_error_response(&err),
    }
}

async fn read_body_bounded(
    mut body: Incoming,
    max_bytes: usize,
) -> Result<Vec<u8>, RemoteHttpError> {
    let mut out = Vec::new();
    while let Some(frame_res) = body.frame().await {
        let frame =
            frame_res.map_err(|_| RemoteHttpError::bad_request("读取 HTTP 请求体流失败"))?;
        if let Ok(data) = frame.into_data() {
            if out.len().saturating_add(data.len()) > max_bytes {
                return Err(RemoteHttpError::payload_too_large(
                    "请求体大小超出服务端流式硬上限",
                ));
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

fn text_response(status: StatusCode, body: &str) -> GatewayResponse {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(body.to_owned())))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

fn method_not_allowed(allow: &'static str) -> GatewayResponse {
    Response::builder()
        .status(StatusCode::METHOD_NOT_ALLOWED)
        .header(header::ALLOW, allow)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Full::new(Bytes::from_static(b"method not allowed")))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

fn http_error_response(err: &RemoteHttpError) -> GatewayResponse {
    let status = StatusCode::from_u16(err.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::json!({
        "error": err.message,
        "status": status.as_u16(),
    });
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(bytes)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

fn json_response<T: serde::Serialize>(status: StatusCode, value: &T) -> GatewayResponse {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(bytes)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

/// 仅供集成测试在握手后核对实际进入网关的业务帧数。
#[cfg(feature = "test-support")]
pub static FRAME_OBSERVER: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use auriga_protocol::{
        AccessScope, ClientKind, PROTOCOL_VERSION, PairingRequestStatusWire, WelcomeFrame,
    };
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::verify_tls13_signature;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpStream;
    use tokio_rustls::TlsConnector;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

    use super::super::{
        AdmittedRemotePeer, BoxFuture, RemoteBlobReadOutcome, RemoteBlobStagedOutcome,
        RemotePairingPollOutcome, RemotePairingSubmitOutcome, RemotePeerRole,
        build_self_signed_tls_config, extract_cert_spki_der, sha256_hex,
    };
    use super::*;

    struct TestSigner {
        key_pair: EcdsaKeyPair,
        spki_der: Vec<u8>,
        spki_hex: String,
    }

    impl TestSigner {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
                .unwrap_or_else(|e| panic!("{e}"));
            let key_pair =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
                    .unwrap_or_else(|e| panic!("{e}"));
            let mut spki_der = vec![
                0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
                0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
            ];
            spki_der.extend_from_slice(key_pair.public_key().as_ref());
            let spki_hex = sha256_hex(&spki_der);
            Self {
                key_pair,
                spki_der,
                spki_hex,
            }
        }
    }

    impl super::super::TlsIdentitySigner for TestSigner {
        fn spki_der(&self) -> &[u8] {
            &self.spki_der
        }
        fn spki_fingerprint_hex(&self) -> &str {
            &self.spki_hex
        }
        fn sign_es256_der(&self, message: &[u8]) -> Result<Vec<u8>, String> {
            self.key_pair
                .sign(&SystemRandom::new(), message)
                .map(|s| s.as_ref().to_vec())
                .map_err(|e| e.to_string())
        }
    }

    #[derive(Debug)]
    struct PinnedSpkiVerifier {
        expected: String,
    }

    impl ServerCertVerifier for PinnedSpkiVerifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            let spki = extract_cert_spki_der(end_entity.as_ref()).map_err(|_| {
                rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
            })?;
            if sha256_hex(&spki) == self.expected {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ))
            }
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(rustls::Error::PeerIncompatible(
                rustls::PeerIncompatible::Tls12NotOffered,
            ))
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            #[allow(deprecated)]
            let algs = rustls::crypto::ring::default_provider().signature_verification_algorithms;
            verify_tls13_signature(message, cert, dss, &algs)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ECDSA_NISTP384_SHA384,
            ]
        }
    }

    fn tls13_connector(spki_hex: &str) -> TlsConnector {
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap_or_else(|e| panic!("{e}"))
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedSpkiVerifier {
                expected: spki_hex.to_owned(),
            }))
            .with_no_client_auth();
        TlsConnector::from(Arc::new(cfg))
    }

    struct StubBackend {
        ws_calls: AtomicUsize,
        stage_calls: AtomicUsize,
        pair_open: AtomicBool,
    }

    impl StubBackend {
        fn new() -> Self {
            Self {
                ws_calls: AtomicUsize::new(0),
                stage_calls: AtomicUsize::new(0),
                pair_open: AtomicBool::new(false),
            }
        }
    }

    impl RemoteBackend for StubBackend {
        type Session = RemoteWsChannel;
        type BlobWriteTicket = String;

        fn authenticate_ws<'a>(
            &'a self,
            hello: auriga_protocol::HelloFrame,
            assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<AdmittedRemotePeer<RemoteWsChannel>, ContractErrorCategory>>
        {
            Box::pin(async move {
                self.ws_calls.fetch_add(1, Ordering::AcqRel);
                if assertion.device_id != "dev-ok" || assertion.compact_jws != "jws-ws" {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let (in_tx, mut in_rx) = mpsc::channel::<ClientFrame>(16);
                let (out_tx, out_rx) = mpsc::channel::<ServerFrame>(16);
                let _ = out_tx.try_send(ServerFrame::Welcome {
                    welcome: WelcomeFrame {
                        node_id: "node_gw_test".to_owned(),
                        protocol_version: hello.protocol_version,
                        product_version: "0.1.0".to_owned(),
                        granted_scope: AccessScope::RemoteClient,
                        accepted_features: Vec::new(),
                    },
                });
                tokio::spawn(async move {
                    while let Some(frame) = in_rx.recv().await {
                        if matches!(frame, ClientFrame::Hello { .. }) {
                            let _ = out_tx
                                .send(ServerFrame::Goodbye {
                                    reason: DisconnectReason::Unauthorized,
                                })
                                .await;
                            break;
                        }
                    }
                });
                AdmittedRemotePeer::try_new(
                    RemotePeerRole::Client,
                    RemoteWsChannel {
                        tx: in_tx,
                        rx: out_rx,
                        host_shutdown: watch::channel(None).1,
                        invalidated: CancellationToken::new(),
                        check: Box::new(|| None),
                    },
                )
            })
        }

        fn read_blob_range<'a>(
            &'a self,
            assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
            blob_id: &'a str,
            _range_header: Option<&'a str>,
        ) -> BoxFuture<'a, Result<RemoteBlobReadOutcome, RemoteHttpError>> {
            Box::pin(async move {
                if assertion.device_id == "dev-notifier" {
                    return Err(RemoteHttpError::forbidden("notifier cannot read blobs"));
                }
                if assertion.compact_jws != "jws-blob" {
                    return Err(RemoteHttpError::unauthorized("invalid blob assertion"));
                }
                if blob_id.contains("..") {
                    return Err(RemoteHttpError::bad_request("invalid blob id"));
                }
                Ok(RemoteBlobReadOutcome {
                    status: 200,
                    content_type: "text/plain; charset=utf-8".to_owned(),
                    content_range: None,
                    body: b"hello-blob".to_vec(),
                })
            })
        }

        fn authorize_blob_write<'a>(
            &'a self,
            assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<String, RemoteHttpError>> {
            Box::pin(async move {
                if assertion.device_id == "dev-notifier" {
                    return Err(RemoteHttpError::forbidden("notifier cannot write blobs"));
                }
                if assertion.device_id != "dev-ok" || assertion.compact_jws != "jws-blob" {
                    return Err(RemoteHttpError::unauthorized("invalid blob assertion"));
                }
                Ok(format!("device:{}", assertion.device_id))
            })
        }

        fn stage_ephemeral_blob(
            &self,
            _ticket: String,
            req: RemoteBlobUploadInput,
        ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>> {
            Box::pin(async move {
                self.stage_calls.fetch_add(1, Ordering::AcqRel);
                Ok(RemoteBlobStagedOutcome {
                    blob_id: req.blob_id,
                    byte_len: u64::try_from(req.bytes.len()).unwrap_or(0),
                    expires_at_ms: 1_796_400_300_000,
                })
            })
        }

        fn submit_pairing_request(
            &self,
            input: RemotePairingSubmitInput,
        ) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>> {
            Box::pin(async move {
                if !self.pair_open.load(Ordering::Acquire) {
                    return Err(RemoteHttpError::not_found("pairing window closed"));
                }
                if input.pairing_token != "good-token" {
                    return Err(RemoteHttpError::unauthorized("invalid pairing token"));
                }
                Ok(RemotePairingSubmitOutcome {
                    request_id: "preq_stub_1".to_owned(),
                    poll_token: "poll_stub_1".to_owned(),
                    status: PairingRequestStatusWire::Pending,
                    expires_at_ms: 1_796_400_300_000,
                })
            })
        }

        fn poll_pairing_request<'a>(
            &'a self,
            _request_id: &'a str,
            poll_token: &'a str,
        ) -> BoxFuture<'a, Result<RemotePairingPollOutcome, RemoteHttpError>> {
            Box::pin(async move {
                if poll_token != "poll_stub_1" {
                    return Err(RemoteHttpError::unauthorized("invalid poll token"));
                }
                Ok(RemotePairingPollOutcome {
                    request_id: "preq_stub_1".to_owned(),
                    status: PairingRequestStatusWire::Approved,
                    device_id: "dev-new".to_owned(),
                    role: RemotePeerRole::Client,
                    expires_at_ms: 1_796_400_300_000,
                })
            })
        }
    }

    async fn raw_tls_http_exchange(
        addr: SocketAddr,
        spki: &str,
        raw_req: &[u8],
    ) -> (u16, String, Vec<u8>) {
        let tcp = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let domain = ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let mut tls = tls13_connector(spki)
            .connect(domain, tcp)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        tls.write_all(raw_req)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        tls.flush().await.unwrap_or_else(|e| panic!("{e}"));

        let mut raw_resp = Vec::new();
        let mut buf = [0_u8; 4096];
        loop {
            let Ok(n) = tokio::time::timeout(Duration::from_secs(2), tls.read(&mut buf)).await
            else {
                break;
            };
            let n = n.unwrap_or(0);
            if n == 0 {
                break;
            }
            raw_resp.extend_from_slice(&buf[..n]);
            if let Some(hdr_end) = raw_resp.windows(4).position(|w| w == b"\r\n\r\n") {
                let hdr_text = String::from_utf8_lossy(&raw_resp[..hdr_end]);
                let cl = hdr_text
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if raw_resp.len() >= hdr_end + 4 + cl {
                    break;
                }
            }
        }
        let hdr_end = raw_resp
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or(raw_resp.len());
        let hdr_str = String::from_utf8_lossy(&raw_resp[..hdr_end]).into_owned();
        let status = hdr_str
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let body = if hdr_end + 4 <= raw_resp.len() {
            raw_resp[hdr_end + 4..].to_vec()
        } else {
            Vec::new()
        };
        (status, hdr_str, body)
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn rmtg_002_to_005_gateway_ws_limits_heartbeat_blobs_and_pair() {
        let signer = Arc::new(TestSigner::new());
        let tls = build_self_signed_tls_config(Arc::clone(&signer) as _, None)
            .unwrap_or_else(|e| panic!("{e}"));
        let spki = tls.spki_fingerprint_hex.clone();
        let backend = Arc::new(StubBackend::new());

        let cfg = RemoteGatewayConfig {
            handshake_timeout: Duration::from_millis(300),
            ping_interval: Duration::from_millis(100),
            pong_timeout: Duration::from_millis(260),
            max_blob_upload_bytes: super::super::DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            max_pair_body_bytes: 8 * 1024,
        };
        let gw = start_remote_gateway(
            "127.0.0.1:0".parse().unwrap_or_else(|_| unreachable!()),
            tls,
            Arc::clone(&backend),
            cfg,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let addr = gw.listen_addr();

        // 1. 非白名单路径一律 404（绝不含 HTML），错误 Method 405，缺升级头 GET /ws 400。
        for path in ["/", "/index.html", "/assets/app.js"] {
            let req =
                format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
            let (status, _, body) = raw_tls_http_exchange(addr, &spki, req.as_bytes()).await;
            assert_eq!(status, 404);
            assert!(
                !String::from_utf8_lossy(&body)
                    .to_ascii_lowercase()
                    .contains("<html")
            );
        }
        let (status_405, _, _) = raw_tls_http_exchange(
            addr,
            &spki,
            b"POST /api/access/v1/ws HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status_405, 405);
        let (status_400, _, _) = raw_tls_http_exchange(
            addr,
            &spki,
            b"GET /api/access/v1/ws HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status_400, 400);

        // 2. WSS：单次 Hello 收到 Welcome、超 256 KiB 帧拒绝、握手超时不调 backend、心跳超时断开。
        let connect_ws = |addr: SocketAddr, spki: &str| {
            let spki = spki.to_owned();
            async move {
                let tcp = TcpStream::connect(addr)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"));
                let domain =
                    ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
                let tls_stream = tls13_connector(&spki)
                    .connect(domain, tcp)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"));
                let req = format!("wss://localhost:{}{WS_ROUTE_PATH}", addr.port())
                    .into_client_request()
                    .unwrap_or_else(|e| panic!("{e}"));
                tokio_tungstenite::client_async_with_config(req, tls_stream, None)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"))
                    .0
            }
        };

        // 2a. 静默握手超时断开，且 backend ws_calls 不增。
        let before_calls = backend.ws_calls.load(Ordering::Acquire);
        let mut ws_silent = connect_ws(addr, &spki).await;
        let timeout_msg = tokio::time::timeout(Duration::from_secs(2), ws_silent.next())
            .await
            .unwrap_or_else(|_| panic!("handshake timeout must disconnect"));
        assert!(matches!(
            timeout_msg,
            Some(Ok(Message::Text(_) | Message::Close(_))) | None
        ));
        assert_eq!(backend.ws_calls.load(Ordering::Acquire), before_calls);

        // 2b. 合法单次 Hello -> 收到 Welcome，然后用只读不回 Pong 的原始 WS 帧读取器验证收到 Ping 后触发 HeartbeatTimeout。
        let tcp_hb = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let domain = ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let mut tls_hb = tls13_connector(&spki)
            .connect(domain, tcp_hb)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        tls_hb
            .write_all(
                b"GET /api/access/v1/ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            )
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        tls_hb.flush().await.unwrap_or_else(|e| panic!("{e}"));
        let mut upgrade_buf = Vec::new();
        let mut tmp_b = [0_u8; 1];
        while !upgrade_buf.ends_with(b"\r\n\r\n") {
            tls_hb
                .read_exact(&mut tmp_b)
                .await
                .unwrap_or_else(|e| panic!("{e}"));
            upgrade_buf.push(tmp_b[0]);
        }
        let upgrade_head = String::from_utf8_lossy(&upgrade_buf);
        assert!(upgrade_head.starts_with("HTTP/1.1 101"));
        assert!(
            upgrade_head.contains(&derive_accept_key(b"AAAAAAAAAAAAAAAAAAAAAA==")),
            "101 升级响应必须返回符合 RFC 6455 的 Sec-WebSocket-Accept: {upgrade_head}"
        );

        let hello_json = serde_json::to_string(&ClientFrame::Hello {
            hello: auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-ok".to_owned(),
                compact_jws: "jws-ws".to_owned(),
            }),
        })
        .unwrap_or_default();
        send_masked_ws_text_frame(&mut tls_hb, hello_json.as_bytes()).await;

        let (op1, payload1) = read_server_ws_frame(&mut tls_hb)
            .await
            .unwrap_or_else(|| unreachable!("must receive Welcome"));
        assert_eq!(op1, 0x1);
        let decoded_welcome: ServerFrame =
            serde_json::from_slice(&payload1).unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(decoded_welcome, ServerFrame::Welcome { .. }));

        // 持续只读帧且绝不回发 Pong，应当先收到服务端 Ping，并在超过 pong_timeout 后收到 Goodbye(HeartbeatTimeout)。
        let mut saw_ping = false;
        let mut got_hb_timeout = false;
        while let Some((opcode, payload)) =
            tokio::time::timeout(Duration::from_secs(2), read_server_ws_frame(&mut tls_hb))
                .await
                .unwrap_or(None)
        {
            match opcode {
                0x9 => saw_ping = true, // Ping：故意不回 Pong
                0x1 => {
                    if let Ok(ServerFrame::Goodbye {
                        reason: DisconnectReason::HeartbeatTimeout,
                    }) = serde_json::from_slice(&payload)
                    {
                        got_hb_timeout = true;
                        break;
                    }
                }
                0x8 => break,
                _ => {}
            }
        }
        assert!(saw_ping, "服务端必须下发 WebSocket Ping 心跳探测");
        assert!(got_hb_timeout, "静默不回 Pong 必须收到 HeartbeatTimeout");
        drop(tls_hb);
        drop(ws_silent);

        // 2c. 发送超 256 KiB 单帧（262145 字节）必须在网关 WS 帧解析层被拒绝断开。
        let mut ws_big = connect_ws(addr, &spki).await;
        let hello_big = serde_json::to_string(&ClientFrame::Hello {
            hello: auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-ok".to_owned(),
                compact_jws: "jws-ws".to_owned(),
            }),
        })
        .unwrap_or_default();
        ws_big
            .send(Message::Text(hello_big.into()))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = ws_big.next().await; // Welcome
        let big_payload = "A".repeat(MAX_CONTROL_FRAME_BYTES + 1);
        let _ = ws_big.send(Message::Text(big_payload.into())).await;
        let big_resp = tokio::time::timeout(Duration::from_secs(1), ws_big.next()).await;
        assert!(
            matches!(big_resp, Ok(None | Some(Err(_) | Ok(Message::Close(_))))),
            "超 256 KiB 帧必须立即被拒断开：{big_resp:?}"
        );

        // 2d. 协议不兼容版本与自报本机形态均在握手阶段返 Goodbye 并拒绝调用 backend。
        let calls_before_bad = backend.ws_calls.load(Ordering::Acquire);
        let mut ws_ver = connect_ws(addr, &spki).await;
        let mut future_hello =
            auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient);
        future_hello.protocol_version = PROTOCOL_VERSION + 1;
        let ver_json = serde_json::to_string(&ClientFrame::Hello {
            hello: future_hello,
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-ok".to_owned(),
                compact_jws: "jws-ws".to_owned(),
            }),
        })
        .unwrap_or_default();
        ws_ver
            .send(Message::Text(ver_json.into()))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let msg = ws_ver
            .next()
            .await
            .unwrap_or_else(|| unreachable!())
            .unwrap_or_else(|e| panic!("{e}"));
        let Message::Text(txt) = msg else {
            unreachable!()
        };
        assert_eq!(
            serde_json::from_str::<ServerFrame>(txt.as_str()).ok(),
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::ProtocolIncompatible
            })
        );
        assert_eq!(backend.ws_calls.load(Ordering::Acquire), calls_before_bad);

        // 3. /blobs 预检先于 body（Notifier 403 / 错令牌 401）、Chunked 超 16 MiB 中止 413、GET 安全头与 /pair 8 KiB 上限。
        let notifier_post = b"POST /api/access/v1/blobs HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer jws-blob\r\nX-Auriga-Device-Id: dev-notifier\r\nX-Auriga-Blob-Id: deadbeef01234567\r\nContent-Type: image/png\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest";
        let (st_403, _, _) = raw_tls_http_exchange(addr, &spki, notifier_post).await;
        assert_eq!(st_403, 403);
        assert_eq!(backend.stage_calls.load(Ordering::Acquire), 0);

        // Chunked 流式超过 16 MiB（先发头 + 16 MiB + 1 byte）必须立即返回 413 且不调用 stage。
        let tcp_chunked = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let domain = ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let tls_chunked = tls13_connector(&spki)
            .connect(domain, tcp_chunked)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let (mut rd_chunked, mut wr_chunked) = tokio::io::split(tls_chunked);
        let write_chunked = async move {
            let _ = wr_chunked
                .write_all(
                    b"POST /api/access/v1/blobs HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer jws-blob\r\nX-Auriga-Device-Id: dev-ok\r\nX-Auriga-Blob-Id: deadbeef01234568\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                )
                .await;
            let big_chunk = vec![b'x'; 16 * 1024 * 1024];
            let _ = wr_chunked.write_all(b"1000000\r\n").await;
            let _ = wr_chunked.write_all(&big_chunk).await;
            let _ = wr_chunked.write_all(b"\r\n1\r\nZ").await;
            let _ = wr_chunked.flush().await;
        };
        let read_chunked = async {
            let mut chunk_resp = Vec::new();
            let mut buf = [0_u8; 1024];
            let _ = tokio::time::timeout(Duration::from_secs(10), async {
                while let Ok(n) = rd_chunked.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    chunk_resp.extend_from_slice(&buf[..n]);
                    if chunk_resp.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
            })
            .await;
            chunk_resp
        };
        let ((), chunk_resp) = tokio::join!(write_chunked, read_chunked);
        let chunk_hdr = String::from_utf8_lossy(&chunk_resp);
        assert!(
            chunk_hdr.starts_with("HTTP/1.1 413"),
            "Chunked 超 16 MiB 必须返 413，实际：{chunk_hdr}"
        );
        assert_eq!(backend.stage_calls.load(Ordering::Acquire), 0);

        // GET /blobs 安全响应头校验。
        let (st_get, hdr_get, body_get) = raw_tls_http_exchange(
            addr,
            &spki,
            b"GET /api/access/v1/blobs/deadbeef01234567 HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer jws-blob\r\nX-Auriga-Device-Id: dev-ok\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(st_get, 200);
        assert_eq!(body_get, b"hello-blob");
        let hdr_lower = hdr_get.to_ascii_lowercase();
        assert!(hdr_lower.contains("cache-control: no-store"));
        assert!(hdr_lower.contains("x-content-type-options: nosniff"));
        assert!(hdr_lower.contains("accept-ranges: bytes"));

        // /pair 未开窗返 404，超 8 KiB 返 413，开窗合法返回 202，GET 轮询返 200。
        let pair_payload = br#"{"pairingToken":"good-token","deviceId":"dev-new","role":"client","publicKeyB64":"AAAA"}"#;
        let pair_req = format!(
            "POST /api/access/v1/pair HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            pair_payload.len()
        );
        let mut pair_full = pair_req.into_bytes();
        pair_full.extend_from_slice(pair_payload);
        let (st_pair_closed, _, _) = raw_tls_http_exchange(addr, &spki, &pair_full).await;
        assert_eq!(st_pair_closed, 404);

        backend.pair_open.store(true, Ordering::Release);
        let (st_pair_ok, _, body_pair_ok) = raw_tls_http_exchange(addr, &spki, &pair_full).await;
        assert_eq!(st_pair_ok, 202);
        let submit_out: RemotePairingSubmitOutcome =
            serde_json::from_slice(&body_pair_ok).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(submit_out.request_id, "preq_stub_1");

        let (st_poll, _, _) = raw_tls_http_exchange(
            addr,
            &spki,
            b"GET /api/access/v1/pair/preq_stub_1 HTTP/1.1\r\nHost: localhost\r\nX-Auriga-Poll-Token: poll_stub_1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(st_poll, 200);

        let oversized_pair = format!(
            "POST /api/access/v1/pair HTTP/1.1\r\nHost: localhost\r\nContent-Length: 8193\r\nConnection: close\r\n\r\n{}",
            "x".repeat(8193)
        );
        let (st_pair_413, _, _) =
            raw_tls_http_exchange(addr, &spki, oversized_pair.as_bytes()).await;
        assert_eq!(st_pair_413, 413);

        // 4. 热关闭排空释放端口，后续连接被系统拒绝。
        gw.shutdown_and_drain(Duration::from_secs(2)).await;
        assert_eq!(gw.active_remote_connections(), 0);
        assert!(
            TcpStream::connect(addr).await.is_err(),
            "停机排空后端口必须彻底释放"
        );
    }

    #[tokio::test]
    async fn ws_shutdown_and_drain_supervises_upgraded_ws_tasks() {
        let signer = Arc::new(TestSigner::new());
        let tls = build_self_signed_tls_config(Arc::clone(&signer) as _, None)
            .unwrap_or_else(|e| panic!("{e}"));
        let backend = Arc::new(StubBackend::new());
        let cfg = RemoteGatewayConfig {
            handshake_timeout: Duration::from_secs(5),
            ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_secs(60),
            max_blob_upload_bytes: super::super::DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            max_pair_body_bytes: 8 * 1024,
        };
        let gw = start_remote_gateway(
            "127.0.0.1:0".parse().unwrap_or_else(|_| unreachable!()),
            tls,
            Arc::clone(&backend),
            cfg,
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let addr = gw.listen_addr();
        let spki = gw.spki_fingerprint_hex().to_owned();

        let open_ws = || {
            let spki = spki.clone();
            async move {
                let tcp = TcpStream::connect(addr)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"));
                let domain =
                    ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
                let tls_stream = tls13_connector(&spki)
                    .connect(domain, tcp)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"));
                let req = format!("wss://localhost:{}{WS_ROUTE_PATH}", addr.port())
                    .into_client_request()
                    .unwrap_or_else(|e| panic!("{e}"));
                tokio_tungstenite::client_async_with_config(req, tls_stream, None)
                    .await
                    .unwrap_or_else(|e| panic!("{e}"))
                    .0
            }
        };

        // 连接 1：完成 Hello -> Welcome，处于活跃 WSS 会话泵循环。
        let mut ws_active = open_ws().await;
        let hello_json = serde_json::to_string(&ClientFrame::Hello {
            hello: auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-ok".to_owned(),
                compact_jws: "jws-ws".to_owned(),
            }),
        })
        .unwrap_or_default();
        ws_active
            .send(Message::Text(hello_json.into()))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let welcome_msg = ws_active
            .next()
            .await
            .unwrap_or_else(|| unreachable!())
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(welcome_msg, Message::Text(_)));

        // 连接 2：停留在首帧握手期（未发 Hello），外层 HTTP 101 任务已退出。
        let mut ws_handshake = open_ws().await;

        tokio::time::timeout(Duration::from_secs(2), async {
            while gw.active_remote_connections() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("expected 2 active WS connections"));

        // 停机排空必须等待两条已升级 WS 任务发送 Goodbye(HostShutdown) 并回收后才返回。
        gw.shutdown_and_drain(Duration::from_secs(2)).await;
        assert_eq!(
            gw.active_remote_connections(),
            0,
            "shutdown_and_drain 返回时全部已升级 WS 任务必须已完成排空与清理"
        );

        for ws_conn in [&mut ws_active, &mut ws_handshake] {
            let msg = tokio::time::timeout(Duration::from_secs(1), ws_conn.next())
                .await
                .unwrap_or_else(|_| panic!("expected Goodbye frame after shutdown_and_drain"))
                .unwrap_or_else(|| unreachable!())
                .unwrap_or_else(|e| panic!("{e}"));
            let Message::Text(txt) = msg else {
                unreachable!("expected JSON Goodbye frame, got {msg:?}");
            };
            assert_eq!(
                serde_json::from_str::<ServerFrame>(txt.as_str()).ok(),
                Some(ServerFrame::Goodbye {
                    reason: DisconnectReason::HostShutdown
                })
            );
        }
    }

    async fn send_masked_ws_text_frame<S>(stream: &mut S, payload: &[u8])
    where
        S: tokio::io::AsyncWrite + Unpin,
    {
        let mut hdr = Vec::with_capacity(14);
        hdr.push(0x81); // FIN + Text
        let mask = [0x12_u8, 0x34, 0x56, 0x78];
        if payload.len() < 126 {
            hdr.push(0x80 | u8::try_from(payload.len()).unwrap_or(0));
        } else if u16::try_from(payload.len()).is_ok() {
            hdr.push(0x80 | 0x7e);
            hdr.extend_from_slice(&u16::try_from(payload.len()).unwrap_or(0).to_be_bytes());
        } else {
            hdr.push(0x80 | 0x7f);
            hdr.extend_from_slice(&u64::try_from(payload.len()).unwrap_or(0).to_be_bytes());
        }
        hdr.extend_from_slice(&mask);
        stream
            .write_all(&hdr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let masked: Vec<u8> = payload
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ mask[i % 4])
            .collect();
        stream
            .write_all(&masked)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        stream.flush().await.unwrap_or_else(|e| panic!("{e}"));
    }

    async fn read_server_ws_frame<S>(stream: &mut S) -> Option<(u8, Vec<u8>)>
    where
        S: tokio::io::AsyncRead + Unpin,
    {
        let mut h = [0_u8; 2];
        stream.read_exact(&mut h).await.ok()?;
        let opcode = h[0] & 0x0f;
        let len7 = h[1] & 0x7f;
        let len = match len7.cmp(&126) {
            std::cmp::Ordering::Less => usize::from(len7),
            std::cmp::Ordering::Equal => {
                let mut ext = [0_u8; 2];
                stream.read_exact(&mut ext).await.ok()?;
                usize::from(u16::from_be_bytes(ext))
            }
            std::cmp::Ordering::Greater => {
                let mut ext = [0_u8; 8];
                stream.read_exact(&mut ext).await.ok()?;
                usize::try_from(u64::from_be_bytes(ext)).ok()?
            }
        };
        let mut payload = vec![0_u8; len];
        if len > 0 {
            stream.read_exact(&mut payload).await.ok()?;
        }
        Some((opcode, payload))
    }
}
