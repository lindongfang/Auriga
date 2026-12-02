//! 传输无关的控制面统一连接受理循环、限流、幂等去重与慢流背压保护。

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use auriga_contract::{
    ClientFrame, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
    CursorStreamFrame, DisconnectReason, HelloFrame, PRODUCT_VERSION, PROTOCOL_VERSION,
    ServerFrame, StreamResumeCursor, SubscriptionCloseReason, SubscriptionTarget, TimelineDelta,
    TimelineItemKind, WatchTopic, WelcomeFrame,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::app::ControlPlaneApp;
use crate::domain::ops::{ConnectionIdempotencyWindow, IdempotencyLookup};
use crate::domain::session_hub::{CursorSubscription, SessionStreamEvent};
use crate::domain::trust::{ConnectionGrant, LocalPeerEvidence};
use crate::ingress::coalescer::{CoalesceOutcome, IndexedStreamCoalescer};

/// 控制面连接首帧 `Hello` 握手超时硬上限（5 秒，见 ADR-0011）。
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// 单条连接最大并发活跃订阅数上限（见 ADR-0011）。
pub const MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN: usize = 16;

/// 单条连接最大在途并发命令数上限（见 ADR-0011）。
pub const MAX_IN_FLIGHT_COMMANDS_PER_CONN: usize = 16;

/// 接入控制面协议入口时的对端准入证据。
#[derive(Debug)]
pub enum IngressPeerAuth {
    /// 本机连接（由平台层或进程内通道提交证据，经 `TrustGate::admit_local` 核验）。
    Local(LocalPeerEvidence),
    /// 预先通过外围认证闸门签发的不可伪造连接授权（供远程网关或受控权限测试使用）。
    PreAuthorized(ConnectionGrant),
}

/// 活跃协议连接注册表（支持停机 `Goodbye` 广播与按批排空）。
#[derive(Default)]
pub struct ConnectionRegistry {
    next_id: AtomicU64,
    conns: tokio::sync::Mutex<HashMap<u64, mpsc::Sender<ServerFrame>>>,
}

impl ConnectionRegistry {
    /// 创建空连接注册表。
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// 登记一条已通过握手的连接并分配唯一连接标识。
    pub async fn register(&self, tx: mpsc::Sender<ServerFrame>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut guard = self.conns.lock().await;
        guard.insert(id, tx);
        id
    }

    /// 从注册表注销已关闭的连接。
    pub async fn unregister(&self, conn_id: u64) {
        let mut guard = self.conns.lock().await;
        guard.remove(&conn_id);
    }

    /// 返回当前已登记的活跃连接数。
    pub async fn active_count(&self) -> usize {
        self.conns.lock().await.len()
    }

    /// 向当前全部活跃连接广播停机 `Goodbye` 并等待排空退出。
    pub async fn broadcast_goodbye_and_drain(
        &self,
        reason: DisconnectReason,
        drain_timeout: Duration,
    ) {
        let senders: Vec<mpsc::Sender<ServerFrame>> = {
            let guard = self.conns.lock().await;
            guard.values().cloned().collect()
        };
        for tx in senders {
            let _ = tx.try_send(ServerFrame::Goodbye { reason });
        }
        let deadline = tokio::time::Instant::now() + drain_timeout;
        while tokio::time::Instant::now() < deadline {
            if self.active_count().await == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// 打开一条直连 `ingress::serve_connection` 的进程内双工测试/桌面帧通道。
#[must_use]
pub fn open_in_process_channel(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown: CancellationToken,
) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
    let (client_tx, server_rx) = mpsc::channel(64);
    let (server_tx, client_rx) = mpsc::channel(64);
    tokio::spawn(async move {
        serve_connection(
            app,
            registry,
            IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            server_rx,
            server_tx,
            shutdown,
        )
        .await;
    });
    (client_tx, client_rx)
}

/// 控制面统一连接处理循环：强制首帧 `Hello` 握手、能力令牌校验、并发限流、幂等去重与背压下发。
#[allow(clippy::too_many_lines)]
pub async fn serve_connection(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    peer_auth: IngressPeerAuth,
    mut rx_frames: mpsc::Receiver<ClientFrame>,
    tx_frames: mpsc::Sender<ServerFrame>,
    shutdown_token: CancellationToken,
) {
    let Some(grant) =
        perform_handshake(&app, peer_auth, &mut rx_frames, &tx_frames, &shutdown_token).await
    else {
        return;
    };
    let grant = Arc::new(grant);
    let conn_id = registry.register(tx_frames.clone()).await;

    let mut idempotency = ConnectionIdempotencyWindow::default();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let (cmd_done_tx, mut cmd_done_rx) = mpsc::channel::<(String, String, CommandOutcome)>(64);
    let (sub_done_tx, mut sub_done_rx) = mpsc::channel::<String>(32);
    let mut subscriptions: HashMap<String, CancellationToken> = HashMap::new();
    let mut goodbye_sent = false;

    loop {
        tokio::select! {
            biased;
            () = shutdown_token.cancelled() => {
                while let Ok((req_id, fp, outcome)) = cmd_done_rx.try_recv() {
                    idempotency.record(&req_id, fp, outcome.clone());
                    let _ = tx_frames.try_send(ServerFrame::CommandResult {
                        request_id: req_id,
                        outcome,
                    });
                }
                if !goodbye_sent {
                    let _ = tx_frames.try_send(ServerFrame::Goodbye {
                        reason: DisconnectReason::HostShutdown,
                    });
                    goodbye_sent = true;
                }
                break;
            }
            done = cmd_done_rx.recv() => {
                if let Some((req_id, fp, outcome)) = done {
                    idempotency.record(&req_id, fp, outcome.clone());
                    let _ = tx_frames.send(ServerFrame::CommandResult {
                        request_id: req_id,
                        outcome,
                    }).await;
                }
            }
            ended_sub = sub_done_rx.recv() => {
                if let Some(sub_id) = ended_sub {
                    subscriptions.remove(&sub_id);
                }
            }
            maybe_frame = rx_frames.recv() => {
                let Some(frame) = maybe_frame else {
                    break;
                };
                match frame {
                    ClientFrame::Hello { .. } => {
                        let _ = tx_frames.try_send(ServerFrame::Goodbye {
                            reason: DisconnectReason::Unauthorized,
                        });
                        goodbye_sent = true;
                        break;
                    }
                    ClientFrame::Command { request_id, command } => {
                        handle_command_frame(
                            &app,
                            &grant,
                            &mut idempotency,
                            &in_flight,
                            &cmd_done_tx,
                            &tx_frames,
                            request_id,
                            command,
                        ).await;
                    }
                    ClientFrame::Subscribe { subscription_id, target } => {
                        handle_subscribe_frame(
                            &app,
                            &grant,
                            &mut subscriptions,
                            &sub_done_tx,
                            &tx_frames,
                            &shutdown_token,
                            subscription_id,
                            target,
                        ).await;
                    }
                    ClientFrame::Unsubscribe { subscription_id } => {
                        if let Some(cancel) = subscriptions.remove(&subscription_id) {
                            cancel.cancel();
                            let _ = tx_frames.send(ServerFrame::SubscriptionClosed {
                                subscription_id,
                                reason: SubscriptionCloseReason::Unsubscribed,
                            }).await;
                        }
                    }
                }
            }
        }
    }

    for (_, sub_cancel) in subscriptions.drain() {
        sub_cancel.cancel();
    }
    let _ = goodbye_sent;
    registry.unregister(conn_id).await;
}

async fn perform_handshake(
    app: &Arc<ControlPlaneApp>,
    peer_auth: IngressPeerAuth,
    rx_frames: &mut mpsc::Receiver<ClientFrame>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    shutdown_token: &CancellationToken,
) -> Option<ConnectionGrant> {
    let first_frame = tokio::select! {
        () = shutdown_token.cancelled() => return None,
        res = tokio::time::timeout(app.config().handshake_timeout, rx_frames.recv()) => {
            match res {
                Ok(Some(frame)) => frame,
                Ok(None) | Err(_) => return None,
            }
        }
    };

    let ClientFrame::Hello { hello, .. } = first_frame else {
        let _ = tx_frames.try_send(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized,
        });
        return None;
    };

    let grant = match peer_auth {
        IngressPeerAuth::Local(evidence) => match app.trust().admit_local(&hello, &evidence) {
            Ok(g) => g,
            Err(ContractErrorCategory::ProtocolIncompatible) => {
                let _ = tx_frames
                    .send(ServerFrame::Goodbye {
                        reason: DisconnectReason::ProtocolIncompatible,
                    })
                    .await;
                return None;
            }
            Err(_) => {
                let _ = tx_frames
                    .send(ServerFrame::Goodbye {
                        reason: DisconnectReason::Unauthorized,
                    })
                    .await;
                return None;
            }
        },
        IngressPeerAuth::PreAuthorized(g) => {
            if let Err(ContractErrorCategory::ProtocolIncompatible) = hello.validate_version() {
                let _ = tx_frames
                    .send(ServerFrame::Goodbye {
                        reason: DisconnectReason::ProtocolIncompatible,
                    })
                    .await;
                return None;
            }
            if !app.trust().is_grant_current(&g) || !g.access_scope().is_known() {
                let _ = tx_frames
                    .send(ServerFrame::Goodbye {
                        reason: DisconnectReason::Unauthorized,
                    })
                    .await;
                return None;
            }
            g
        }
    };

    let welcome = WelcomeFrame {
        node_id: app.config().node_id.clone(),
        protocol_version: PROTOCOL_VERSION,
        product_version: PRODUCT_VERSION.to_owned(),
        granted_scope: grant.access_scope(),
        accepted_features: accepted_features(&hello),
    };
    if tx_frames
        .send(ServerFrame::Welcome { welcome })
        .await
        .is_err()
    {
        return None;
    }
    Some(grant)
}

const fn accepted_features(_hello: &HelloFrame) -> Vec<String> {
    Vec::new()
}

#[allow(clippy::too_many_arguments)]
async fn handle_command_frame(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    idempotency: &mut ConnectionIdempotencyWindow,
    in_flight: &Arc<AtomicUsize>,
    cmd_done_tx: &mpsc::Sender<(String, String, CommandOutcome)>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    request_id: String,
    command: CommandPayload,
) {
    if request_id.trim().is_empty() {
        let _ = tx_frames
            .send(ServerFrame::CommandResult {
                request_id,
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    message: "requestId 不能为空".to_owned(),
                },
            })
            .await;
        return;
    }

    let fingerprint = format!("{command:?}");
    match idempotency.check(&request_id, &fingerprint) {
        IdempotencyLookup::Replay(outcome) => {
            let _ = tx_frames
                .send(ServerFrame::CommandResult {
                    request_id,
                    outcome,
                })
                .await;
            return;
        }
        IdempotencyLookup::Conflict => {
            let _ = tx_frames
                .send(ServerFrame::CommandResult {
                    request_id,
                    outcome: ConnectionIdempotencyWindow::conflict_outcome(),
                })
                .await;
            return;
        }
        IdempotencyLookup::Fresh => {}
    }

    let max_in_flight = app.config().max_in_flight_commands_per_conn.max(1);
    let prev = in_flight.fetch_add(1, Ordering::AcqRel);
    if prev >= max_in_flight {
        in_flight.fetch_sub(1, Ordering::AcqRel);
        let _ = tx_frames
            .send(ServerFrame::CommandResult {
                request_id,
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    message: "单连接在途命令数已达上限".to_owned(),
                },
            })
            .await;
        return;
    }

    let app_cloned = Arc::clone(app);
    let grant_cloned = Arc::clone(grant);
    let in_flight_cloned = Arc::clone(in_flight);
    let done_tx = cmd_done_tx.clone();
    tokio::spawn(async move {
        let outcome = dispatch_command(&app_cloned, &grant_cloned, command).await;
        in_flight_cloned.fetch_sub(1, Ordering::AcqRel);
        let _ = done_tx.send((request_id, fingerprint, outcome)).await;
    });
}

async fn dispatch_command(
    app: &ControlPlaneApp,
    grant: &ConnectionGrant,
    command: CommandPayload,
) -> CommandOutcome {
    if !app.trust().is_grant_current(grant) {
        return CommandOutcome::Err {
            category: ContractErrorCategory::Unauthorized,
            message: "连接授权已失效".to_owned(),
        };
    }

    match command {
        CommandPayload::HostStatus(_) => {
            let Some(admin) = grant.admin_token() else {
                return unauthorized_outcome("缺少本机管理令牌");
            };
            match app.host_status(admin).await {
                Ok(snap) => CommandOutcome::Ok {
                    response: CommandResponse::HostStatus(snap),
                },
                Err(category) => err_outcome(category, "查询宿主状态失败"),
            }
        }
        CommandPayload::HostDoctor(_) => {
            let Some(admin) = grant.admin_token() else {
                return unauthorized_outcome("缺少本机管理令牌");
            };
            match app.host_doctor(admin) {
                Ok(summary) => CommandOutcome::Ok {
                    response: CommandResponse::HostDoctor(summary),
                },
                Err(category) => err_outcome(category, "执行宿主诊断失败"),
            }
        }
        CommandPayload::HostShutdown(_) => {
            let Some(admin) = grant.admin_token() else {
                return unauthorized_outcome("缺少本机管理令牌");
            };
            match app.request_host_shutdown(admin) {
                Ok(ack) => CommandOutcome::Ok {
                    response: CommandResponse::HostShutdown(ack),
                },
                Err(category) => err_outcome(category, "请求宿主停机失败"),
            }
        }
        CommandPayload::SessionCreate(params) => {
            let Some(write) = grant.write_token() else {
                return unauthorized_outcome("当前连接范围无会话写入权限");
            };
            match app.session_create(write, params).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(res),
                },
                Err(category) => err_outcome(category, "创建会话失败"),
            }
        }
        CommandPayload::SessionPrompt(params) => {
            let Some(write) = grant.write_token() else {
                return unauthorized_outcome("当前连接范围无会话写入权限");
            };
            match app.session_prompt(write, params).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::SessionPrompt(res),
                },
                Err(category) => err_outcome(category, "提交提示词失败"),
            }
        }
        CommandPayload::SessionCancel(params) => {
            let Some(write) = grant.write_token() else {
                return unauthorized_outcome("当前连接范围无会话写入权限");
            };
            match app.session_cancel(write, params).await {
                Ok(ack) => CommandOutcome::Ok {
                    response: CommandResponse::SessionCancel(ack),
                },
                Err(category) => err_outcome(category, "取消会话失败"),
            }
        }
    }
}

fn unauthorized_outcome(msg: &str) -> CommandOutcome {
    CommandOutcome::Err {
        category: ContractErrorCategory::Unauthorized,
        message: msg.to_owned(),
    }
}

fn err_outcome(category: ContractErrorCategory, msg: &str) -> CommandOutcome {
    CommandOutcome::Err {
        category,
        message: msg.to_owned(),
    }
}

async fn reject_subscription(
    tx_frames: &mpsc::Sender<ServerFrame>,
    subscription_id: String,
    category: ContractErrorCategory,
    message: &str,
) {
    let _ = tx_frames
        .send(ServerFrame::SubscriptionRejected {
            subscription_id,
            category,
            message: message.to_owned(),
        })
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn handle_subscribe_frame(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, CancellationToken>,
    sub_done_tx: &mpsc::Sender<String>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    shutdown_token: &CancellationToken,
    subscription_id: String,
    target: SubscriptionTarget,
) {
    if subscription_id.trim().is_empty() || subscriptions.contains_key(&subscription_id) {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::InvalidRequest,
            "subscriptionId 非法或重复",
        )
        .await;
        return;
    }

    match target {
        SubscriptionTarget::Watch { topic } => {
            subscribe_watch(
                app,
                grant,
                subscriptions,
                tx_frames,
                shutdown_token,
                subscription_id,
                topic,
            )
            .await;
        }
        SubscriptionTarget::CursorStream {
            stream_id,
            resume_cursor,
        } => {
            subscribe_cursor(
                app,
                grant,
                subscriptions,
                sub_done_tx,
                tx_frames,
                shutdown_token,
                subscription_id,
                stream_id,
                resume_cursor,
            )
            .await;
        }
    }
}

async fn subscribe_watch(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, CancellationToken>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    shutdown_token: &CancellationToken,
    subscription_id: String,
    topic: WatchTopic,
) {
    if let Err(cat) = check_watch_permission(grant, topic) {
        reject_subscription(
            tx_frames,
            subscription_id,
            cat,
            "订阅 Watch 权限不足或主题未知",
        )
        .await;
        return;
    }
    if subscriptions.len() >= app.config().max_concurrent_subscriptions_per_conn.max(1) {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::InvalidRequest,
            "单连接并发订阅数已达上限",
        )
        .await;
        return;
    }
    match app.read_watch_snapshot(grant, topic).await {
        Ok(state) => {
            subscriptions.insert(subscription_id.clone(), shutdown_token.child_token());
            let _ = tx_frames
                .send(ServerFrame::WatchUpdate {
                    subscription_id,
                    revision: 1,
                    state,
                })
                .await;
        }
        Err(cat) => {
            reject_subscription(tx_frames, subscription_id, cat, "订阅 Watch 失败").await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn subscribe_cursor(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, CancellationToken>,
    sub_done_tx: &mpsc::Sender<String>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    shutdown_token: &CancellationToken,
    subscription_id: String,
    stream_id: String,
    resume_cursor: Option<StreamResumeCursor>,
) {
    let Some(read_tok) = grant.read_token() else {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::Unauthorized,
            "当前连接范围无时间线读取权限",
        )
        .await;
        return;
    };
    if subscriptions.len() >= app.config().max_concurrent_subscriptions_per_conn.max(1) {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::InvalidRequest,
            "单连接并发订阅数已达上限",
        )
        .await;
        return;
    }
    match app
        .subscribe_cursor_stream(read_tok, stream_id.clone(), resume_cursor)
        .await
    {
        Ok(subscription) => {
            let sub_cancel = shutdown_token.child_token();
            subscriptions.insert(subscription_id.clone(), sub_cancel.clone());
            tokio::spawn(run_cursor_subscription_task(
                subscription_id,
                stream_id,
                subscription,
                app.config().stream_coalescer_max_bytes,
                tx_frames.clone(),
                sub_done_tx.clone(),
                sub_cancel,
            ));
        }
        Err(cat) => {
            reject_subscription(tx_frames, subscription_id, cat, "订阅会话增量流失败").await;
        }
    }
}

const fn check_watch_permission(
    grant: &ConnectionGrant,
    topic: WatchTopic,
) -> Result<(), ContractErrorCategory> {
    match topic {
        WatchTopic::HostStatus => {
            if grant.read_token().is_some() || grant.admin_token().is_some() {
                Ok(())
            } else {
                Err(ContractErrorCategory::Unauthorized)
            }
        }
        WatchTopic::PairedDevices => {
            if grant.admin_token().is_some() {
                Ok(())
            } else {
                Err(ContractErrorCategory::Unauthorized)
            }
        }
        WatchTopic::SessionsSummary => {
            if grant.read_token().is_some() {
                Ok(())
            } else {
                Err(ContractErrorCategory::Unauthorized)
            }
        }
        WatchTopic::AttentionDigest => {
            if grant.notifier_token().is_some() {
                Ok(())
            } else {
                Err(ContractErrorCategory::Unauthorized)
            }
        }
        WatchTopic::Unknown => Err(ContractErrorCategory::InvalidRequest),
    }
}

#[allow(clippy::too_many_lines)]
async fn run_cursor_subscription_task(
    subscription_id: String,
    stream_id: String,
    mut subscription: CursorSubscription,
    coalescer_max_bytes: usize,
    tx_frames: mpsc::Sender<ServerFrame>,
    sub_done_tx: mpsc::Sender<String>,
    cancel: CancellationToken,
) {
    let mut coalescer = IndexedStreamCoalescer::with_max_bytes(coalescer_max_bytes);
    let mut meta_by_anchor: HashMap<u64, (String, TimelineItemKind, u32, bool)> = HashMap::new();
    let mut stream_closed = false;

    loop {
        while coalescer.pending_len() > 0 {
            match tx_frames.try_reserve() {
                Ok(permit) => {
                    if let Some(item) = coalescer.pop_front() {
                        let (item_key, kind, turn_index, is_complete) = meta_by_anchor
                            .get(&item.stamp.anchor_seq().get())
                            .cloned()
                            .unwrap_or_else(|| {
                                (
                                    format!("item_{}", item.stamp.anchor_seq().get()),
                                    TimelineItemKind::AssistantMessage,
                                    0,
                                    false,
                                )
                            });
                        if is_complete {
                            meta_by_anchor.remove(&item.stamp.anchor_seq().get());
                        }
                        permit.send(ServerFrame::StreamDelta {
                            subscription_id: subscription_id.clone(),
                            frame: CursorStreamFrame {
                                stream_id: stream_id.clone(),
                                stamp: item.stamp,
                                merge_mode: item.merge_mode,
                                coalesced: item.coalesced,
                                delta: TimelineDelta {
                                    item_key,
                                    kind,
                                    turn_index,
                                    is_complete,
                                    text_delta: Some(item.payload),
                                },
                            },
                        });
                    }
                }
                Err(mpsc::error::TrySendError::Full(())) => break,
                Err(mpsc::error::TrySendError::Closed(())) => {
                    let _ = sub_done_tx.try_send(subscription_id);
                    return;
                }
            }
        }

        if stream_closed && coalescer.pending_len() == 0 {
            break;
        }

        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            ev = subscription.events.recv(), if !stream_closed => {
                match ev {
                    Some(SessionStreamEvent::Delta(frame)) => {
                        let anchor = frame.stamp.anchor_seq().get();
                        meta_by_anchor.insert(
                            anchor,
                            (
                                frame.delta.item_key,
                                frame.delta.kind,
                                frame.delta.turn_index,
                                frame.delta.is_complete,
                            ),
                        );
                        let payload = frame.delta.text_delta.unwrap_or_default();
                        match coalescer.push(frame.stamp, frame.merge_mode, payload) {
                            CoalesceOutcome::Buffered => {}
                            CoalesceOutcome::GenerationReset { .. } => {
                                let _ = tx_frames.send(ServerFrame::StreamReset {
                                    subscription_id: subscription_id.clone(),
                                    generation: frame.stamp.generation(),
                                }).await;
                            }
                            CoalesceOutcome::Lagged(notice) => {
                                let _ = tx_frames.send(ServerFrame::StreamLagged {
                                    subscription_id: subscription_id.clone(),
                                    notice,
                                }).await;
                                let _ = tx_frames.send(ServerFrame::SubscriptionClosed {
                                    subscription_id: subscription_id.clone(),
                                    reason: SubscriptionCloseReason::Lagged,
                                }).await;
                                let _ = sub_done_tx.try_send(subscription_id);
                                return;
                            }
                        }
                    }
                    Some(SessionStreamEvent::Reset(generation)) => {
                        meta_by_anchor.clear();
                        let _ = tx_frames.send(ServerFrame::StreamReset {
                            subscription_id: subscription_id.clone(),
                            generation,
                        }).await;
                    }
                    Some(SessionStreamEvent::Lagged(notice)) => {
                        let _ = tx_frames.send(ServerFrame::StreamLagged {
                            subscription_id: subscription_id.clone(),
                            notice,
                        }).await;
                        let _ = tx_frames.send(ServerFrame::SubscriptionClosed {
                            subscription_id: subscription_id.clone(),
                            reason: SubscriptionCloseReason::Lagged,
                        }).await;
                        let _ = sub_done_tx.try_send(subscription_id);
                        return;
                    }
                    None => {
                        stream_closed = true;
                    }
                }
            }
            permit_res = tx_frames.reserve(), if coalescer.pending_len() > 0 => {
                if let Ok(permit) = permit_res {
                    if let Some(item) = coalescer.pop_front() {
                        let (item_key, kind, turn_index, is_complete) = meta_by_anchor
                            .get(&item.stamp.anchor_seq().get())
                            .cloned()
                            .unwrap_or_else(|| {
                                (
                                    format!("item_{}", item.stamp.anchor_seq().get()),
                                    TimelineItemKind::AssistantMessage,
                                    0,
                                    false,
                                )
                            });
                        if is_complete {
                            meta_by_anchor.remove(&item.stamp.anchor_seq().get());
                        }
                        permit.send(ServerFrame::StreamDelta {
                            subscription_id: subscription_id.clone(),
                            frame: CursorStreamFrame {
                                stream_id: stream_id.clone(),
                                stamp: item.stamp,
                                merge_mode: item.merge_mode,
                                coalesced: item.coalesced,
                                delta: TimelineDelta {
                                    item_key,
                                    kind,
                                    turn_index,
                                    is_complete,
                                    text_delta: Some(item.payload),
                                },
                            },
                        });
                    }
                } else {
                    let _ = sub_done_tx.try_send(subscription_id);
                    return;
                }
            }
        }
    }
    let _ = sub_done_tx.try_send(subscription_id);
}
