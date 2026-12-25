//! 传输无关的控制面统一连接受理循环、限流、幂等去重与慢流背压保护。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use auriga_protocol::{
    ApprovalCardPayload, AttentionUrgency, ClientFrame, CommandOutcome, CommandPayload,
    ContractErrorCategory, CursorStreamFrame, DisconnectReason, FEATURE_ATTENTION_DIGEST_HPKE_V1,
    FEATURE_PUSH_TARGET_BINDING_V1, FileDiffPayload, HelloFrame, PRODUCT_VERSION, PROTOCOL_VERSION,
    ServerFrame, StreamResumeCursor, SubagentDelegationPayload, SubscriptionCloseReason,
    SubscriptionTarget, TimelineDelta, TimelineItemKind, TurnUsagePayload, WatchState, WatchTopic,
    WelcomeFrame,
};
use tokio::sync::{broadcast, mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::app::{ControlPlaneApp, LeaseOwner};
use crate::domain::attention::AttentionTransition;
use crate::domain::session_hub::{CursorSubscription, SessionStreamEvent};
use crate::domain::trust::{ConnectionGrant, LocalPeerEvidence, TrustGate};
use crate::ingress::coalescer::{CoalesceOutcome, IndexedStreamCoalescer};

/// 控制面连接首帧 `Hello` 握手超时硬上限（5 秒，见 ADR-0011）。
#[cfg(test)]
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// 单条连接最大并发活跃订阅数上限（见 ADR-0011）。
#[cfg(test)]
pub const MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN: usize = 16;

/// 单条连接最大在途并发命令数上限（见 ADR-0011）。
#[cfg(test)]
pub const MAX_IN_FLIGHT_COMMANDS_PER_CONN: usize = 16;

/// 接入控制面协议入口时的对端准入证据。
#[derive(Debug)]
pub enum IngressPeerAuth {
    /// 本机连接（由平台层或进程内通道提交证据，经 `TrustGate::admit_local` 核验）。
    Local(LocalPeerEvidence),
    /// 预先通过外围认证闸门签发的不可伪造连接授权（供远程网关或受控权限测试使用）。
    #[cfg(any(test, feature = "test-support"))]
    PreAuthorized(ConnectionGrant),
}

// 失效记录不占用任何普通出站槽位。唤醒写端和停止业务均不依赖对端读取。
struct ConnectionEnd {
    cancel: CancellationToken,
    invalidated: CancellationToken,
    cause: OnceLock<(DisconnectReason, Instant)>,
}

impl ConnectionEnd {
    fn invalidate(&self, reason: DisconnectReason) -> (DisconnectReason, Instant) {
        let first = *self.cause.get_or_init(|| (reason, Instant::now()));
        self.invalidated.cancel();
        self.cancel.cancel();
        first
    }

    fn check(
        &self,
        trust: &TrustGate,
        grant: &ConnectionGrant,
    ) -> Option<(DisconnectReason, Instant)> {
        self.cause.get().copied().or_else(|| {
            trust
                .check_grant_invalidation(grant)
                .map(|reason| self.invalidate(reason))
        })
    }
}

struct RegisteredConnection {
    owner: LeaseOwner,
    device_id: Option<String>,
    auth_generation: u64,
    tx_frames: mpsc::Sender<ServerFrame>,
    end: Arc<ConnectionEnd>,
    goodbye_sent: Arc<AtomicBool>,
}

#[derive(Default)]
struct RegistryState {
    conns: HashMap<u64, RegisteredConnection>,
    client_counts: HashMap<String, usize>,
    #[cfg(test)]
    handshake: Option<Box<dyn Fn(&'static str, u64) + Send + Sync>>,
}

struct ActiveConnection {
    id: u64,
    grant: Arc<ConnectionGrant>,
    owner: LeaseOwner,
    extensions: bool,
    end: Arc<ConnectionEnd>,
    goodbye_sent: Arc<AtomicBool>,
    invalidation_rx: Option<broadcast::Receiver<crate::domain::trust::AuthInvalidationEvent>>,
}

impl RegistryState {
    // 在同一临界区内完成 1 -> 0 和封存，不能将裸主体名传给异步清理。
    fn unregister(&mut self, app: &ControlPlaneApp, id: u64) -> Option<LeaseOwner> {
        let owner = self.conns.remove(&id)?.owner;
        #[cfg(test)]
        if let Some(report) = &self.handshake {
            report("removed", id);
        }
        let count = self.client_counts.get_mut(&owner.client_id)?;
        *count -= 1;
        if *count != 0 {
            return None;
        }
        self.client_counts.remove(&owner.client_id);
        app.seal_leases(&owner);
        Some(owner)
    }
}

/// 仅测试。阶段时刻（until 为实际截止点）、线程和计数。连接只取本宿主的登记顺序，
/// 不保留请求标识、客户端身份或帧内容。
#[cfg(feature = "test-support")]
pub type FrameSample = (Instant, std::thread::ThreadId, &'static str, usize, usize);

/// 活跃协议连接注册表（支持停机 `Goodbye` 广播、设备撤销踢出与同 `clientId` 归零计数）。
#[derive(Default)]
pub struct ConnectionRegistry {
    next_id: AtomicU64,
    state: tokio::sync::Mutex<RegistryState>,
    shutdown_deadline: watch::Sender<Option<Instant>>,
    #[cfg(feature = "test-support")]
    samples: OnceLock<broadcast::Sender<FrameSample>>,
    #[cfg(test)]
    lagged_sweeps: AtomicUsize,
}

impl ConnectionRegistry {
    /// 创建空连接注册表。
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    #[cfg(test)]
    pub(crate) async fn observe_handshake(
        &self,
        observe: impl Fn(&'static str, u64) + Send + Sync + 'static,
    ) {
        self.state.lock().await.handshake = Some(Box::new(observe));
    }

    /// 订阅后再复核。失效查找和登记共享同一把锁，欢迎帧只占用首个空槽，不等待对端。
    async fn register(
        &self,
        app: &ControlPlaneApp,
        grant: ConnectionGrant,
        hello: &HelloFrame,
        tx_frames: &mpsc::Sender<ServerFrame>,
        shutdown: &CancellationToken,
    ) -> Result<ActiveConnection, ContractErrorCategory> {
        let invalidation_rx = grant
            .device_id()
            .map(|_| app.trust().subscribe_invalidations());
        let end = Arc::new(ConnectionEnd {
            cancel: shutdown.child_token(),
            invalidated: CancellationToken::new(),
            cause: OnceLock::new(),
        });
        let goodbye_sent = Arc::new(AtomicBool::new(false));
        let welcome = WelcomeFrame {
            node_id: app.config().node_id.clone(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            granted_scope: grant.access_scope(),
            accepted_features: accepted_features(hello),
        };
        let extensions = hello
            .features
            .iter()
            .any(|v| v == auriga_protocol::FEATURE_READ_ONLY_EXTENSIONS_V1);
        let mut guard = self.state.lock().await;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let owner = app.lease_owner(&grant);
        let entry = RegisteredConnection {
            owner: owner.clone(),
            device_id: grant.device_id().map(str::to_owned),
            auth_generation: grant.auth_generation(),
            tx_frames: tx_frames.clone(),
            end: Arc::clone(&end),
            goodbye_sent: Arc::clone(&goodbye_sent),
        };
        guard.conns.insert(id, entry);
        *guard
            .client_counts
            .entry(owner.client_id.clone())
            .or_default() += 1;
        #[cfg(feature = "test-support")]
        self.sample(
            "registered",
            usize::try_from(id).unwrap_or(usize::MAX),
            tx_frames.max_capacity(),
        );

        #[cfg(test)]
        if let Some(report) = &guard.handshake {
            report("registered", id);
        }
        let result = if let Some(reason) = app.trust().check_grant_invalidation(&grant) {
            send_goodbye_once(tx_frames, &goodbye_sent, reason);
            Err(ContractErrorCategory::Unauthorized)
        } else {
            #[cfg(test)]
            if let Some(report) = &guard.handshake {
                report("checked", id);
            }
            tx_frames
                .try_send(ServerFrame::Welcome { welcome })
                .map_err(|_| ContractErrorCategory::InternalUnavailable)
        };
        if let Err(err) = result {
            let last = guard.unregister(app, id);
            drop(guard);
            end.cancel.cancel();
            if let Some(sealed) = last {
                let _ = app.release_owner_leases(&sealed).await;
            }
            return Err(err);
        }
        #[cfg(feature = "test-support")]
        self.sample("welcome", tx_frames.max_capacity(), tx_frames.capacity());
        Ok(ActiveConnection {
            id,
            grant: Arc::new(grant),
            owner,
            extensions,
            end,
            goodbye_sent,
            invalidation_rx,
        })
    }

    /// 返回当前已登记的活跃连接总数。
    pub async fn active_count(&self) -> usize {
        self.state.lock().await.conns.len()
    }

    /// 返回指定权威 `client_id` 当前活跃连接数。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn active_client_connection_count(&self, client_id: &str) -> usize {
        self.state
            .lock()
            .await
            .client_counts
            .get(client_id)
            .copied()
            .unwrap_or(0)
    }

    /// 仅测试编译：返回监听任务因 `broadcast::RecvError::Lagged` 触发全量扫除的累计次数。
    #[cfg(test)]
    #[must_use]
    pub fn lagged_sweep_count(&self) -> usize {
        self.lagged_sweeps.load(Ordering::Acquire)
    }

    /// 主动踢出指定设备中认证代际低于 `min_valid_generation` 的全部在线连接。
    pub async fn disconnect_device(
        &self,
        device_id: &str,
        min_valid_generation: u64,
        reason: DisconnectReason,
    ) -> usize {
        let targets: Vec<_> = self
            .state
            .lock()
            .await
            .conns
            .values()
            .filter(|c| {
                c.device_id.as_deref() == Some(device_id)
                    && c.auth_generation < min_valid_generation
            })
            .map(|c| Arc::clone(&c.end))
            .collect();
        for end in &targets {
            end.invalidate(reason);
        }
        targets.len()
    }

    /// 全量扫除连接注册表中已受撤销或重配对淘汰的远程连接（应对 `broadcast` `Lagged` 兜底）。
    pub async fn sweep_revoked_connections(&self, trust: &TrustGate) -> usize {
        let targets: Vec<_> = self
            .state
            .lock()
            .await
            .conns
            .values()
            .filter_map(|c| {
                let reason =
                    trust.check_device_invalidation(c.device_id.as_deref()?, c.auth_generation)?;
                Some((Arc::clone(&c.end), reason))
            })
            .collect();
        for (end, reason) in &targets {
            end.invalidate(*reason);
        }
        targets.len()
    }

    /// 启动后台监听任务，实时将 `TrustGate` 的设备撤销与重配对广播转化为连接 `Goodbye` 断连。
    #[must_use]
    pub fn spawn_invalidation_listener(
        self: &Arc<Self>,
        trust: Arc<TrustGate>,
        shutdown: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        let registry = Arc::clone(self);
        tokio::spawn(async move {
            let mut rx = trust.subscribe_invalidations();
            loop {
                tokio::select! {
                    biased;
                    () = shutdown.cancelled() => break,
                    res = rx.recv() => {
                        match res {
                            Ok(ev) => {
                                let _ = registry
                                    .disconnect_device(
                                        &ev.device_id,
                                        ev.min_valid_generation,
                                        ev.reason,
                                    )
                                    .await;
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                #[cfg(test)]
                                registry.lagged_sweeps.fetch_add(1, Ordering::AcqRel);
                                let _ = registry.sweep_revoked_connections(&trust).await;
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        })
    }

    /// 仅显式订阅的测试宿主留存有限样本。溢出由接收端判为证据缺失。
    #[cfg(feature = "test-support")]
    pub fn observe_frames(&self) -> broadcast::Receiver<FrameSample> {
        self.samples
            .get_or_init(|| broadcast::channel(8192).0)
            .subscribe()
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn sample(&self, stage: &'static str, a: usize, b: usize) {
        self.sample_at(Instant::now(), stage, a, b);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn sample_at(&self, at: Instant, stage: &'static str, a: usize, b: usize) {
        if let Some(tx) = self.samples.get() {
            let _ = tx.send((at, std::thread::current().id(), stage, a, b));
        }
    }

    /// 全部连接和帧泵共用取消起点。迟到的广播或重复关闭不延长期限。
    pub(crate) fn begin_shutdown(&self) {
        self.shutdown_deadline.send_if_modified(|deadline| {
            if deadline.is_some() {
                return false;
            }
            let start = Instant::now();
            #[cfg(feature = "test-support")]
            self.sample_at(start, "shutdown", 0, 0);
            let end = start + Duration::from_millis(500);
            #[cfg(feature = "test-support")]
            self.sample_at(end, "shutdown_until", 0, 0);
            *deadline = Some(end);
            true
        });
    }

    pub(crate) fn shutdown_deadline(&self) -> Option<Instant> {
        *self.shutdown_deadline.borrow()
    }

    /// 向当前全部活跃连接广播停机 `Goodbye` 并等待排空退出。
    pub async fn broadcast_goodbye_and_drain(
        &self,
        reason: DisconnectReason,
        drain_timeout: Duration,
    ) {
        if reason == DisconnectReason::HostShutdown {
            self.begin_shutdown();
            #[cfg(feature = "test-support")]
            if let Some(end) = self.shutdown_deadline() {
                self.sample("broadcast", 0, 0);
                self.sample_at(end, "broadcast_until", 0, 0);
            }
        }
        let targets: Vec<_> = {
            let guard = self.state.lock().await;
            guard
                .conns
                .values()
                .map(|c| {
                    (
                        c.end.cancel.clone(),
                        c.tx_frames.clone(),
                        Arc::clone(&c.goodbye_sent),
                    )
                })
                .collect()
        };
        for (cancel, tx, sent) in targets {
            if reason == DisconnectReason::HostShutdown {
                // 与全局取消汇入同一连接循环。各连接并行等待自己的槽位，广播方不抢占尾帧。
                cancel.cancel();
            } else {
                send_goodbye_once(&tx, &sent, reason);
            }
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

fn send_goodbye_once(
    tx_frames: &mpsc::Sender<ServerFrame>,
    goodbye_sent: &AtomicBool,
    reason: DisconnectReason,
) {
    if let Ok(slot) = tx_frames.try_reserve() {
        send_reserved_goodbye(slot, goodbye_sent, reason);
    }
}

fn send_reserved_goodbye(
    slot: mpsc::Permit<'_, ServerFrame>,
    sent: &AtomicBool,
    reason: DisconnectReason,
) -> bool {
    if !sent.swap(true, Ordering::AcqRel) {
        slot.send(ServerFrame::Goodbye { reason });
        return true;
    }
    false
}

// 只有授权仍有效的停机连接可以冲刷完成队列。
fn flush_shutdown_results(
    pending: &mut mpsc::Receiver<(String, CommandOutcome)>,
    tx: &mpsc::Sender<ServerFrame>,
    check: impl Fn() -> Option<(DisconnectReason, Instant)>,
) -> Option<DisconnectReason> {
    loop {
        if let Some((reason, _)) = check() {
            return Some(reason);
        }
        let (request_id, outcome) = pending.try_recv().ok()?;
        let _ = tx.try_send(ServerFrame::CommandResult {
            request_id,
            outcome,
        });
    }
}

/// 仅在实际进入宿主停机分支时返回 true，此时收尾不能让租约清理阻塞通道关闭。
async fn finish_shutdown(
    tx: &mpsc::Sender<ServerFrame>,
    sent: &AtomicBool,
    invalidated: &CancellationToken,
    registry: &ConnectionRegistry,
    #[cfg(feature = "test-support")] order: usize,
) -> bool {
    let reason = DisconnectReason::HostShutdown;
    // 撤权与重配对立即生效。只有宿主停机才等接收端腾出容量。
    if let Some(end) = registry.shutdown_deadline() {
        #[cfg(feature = "test-support")]
        let initial_capacity = tx.capacity();
        #[cfg(feature = "test-support")]
        registry.sample_at(end, "reserve_until", order, initial_capacity);
        if !sent.load(Ordering::Acquire)
            && Instant::now() < end
            && let Some(Ok(Ok(slot))) = invalidated
                .run_until_cancelled(tokio::time::timeout_at(end.into(), tx.reserve()))
                .await
            && !invalidated.is_cancelled()
            && Instant::now() < end
        {
            #[cfg(feature = "test-support")]
            registry.sample("slot", order, initial_capacity);
            if send_reserved_goodbye(slot, sent, reason) {
                #[cfg(feature = "test-support")]
                registry.sample("goodbye", order, initial_capacity);
            }
        }
        true
    } else {
        send_goodbye_once(tx, sent, reason);
        false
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

/// 控制面统一连接处理循环：强制首帧 `Hello` 握手、能力令牌校验、并发限流、两级幂等与撤销断连。
pub async fn serve_connection(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    peer_auth: IngressPeerAuth,
    mut rx_frames: mpsc::Receiver<ClientFrame>,
    tx_frames: mpsc::Sender<ServerFrame>,
    shutdown_token: CancellationToken,
) {
    let Some((grant, hello)) =
        perform_handshake(&app, peer_auth, &mut rx_frames, &tx_frames, &shutdown_token).await
    else {
        return;
    };
    let Ok(active) = registry
        .register(&app, grant, &hello, &tx_frames, &shutdown_token)
        .await
    else {
        return;
    };
    run_authenticated_connection_loop(app, registry, active, rx_frames, tx_frames, false).await;
}

/// 仅向装配层交出帧和终止接口，授权仍由接入层持有。
pub(crate) struct PreAuthenticatedChannel {
    pub tx: mpsc::Sender<ClientFrame>,
    pub rx: mpsc::Receiver<ServerFrame>,
    pub host_shutdown: watch::Receiver<Option<Instant>>,
    pub invalidated: CancellationToken,
    pub check: Box<dyn Fn() -> Option<(DisconnectReason, Instant)> + Send + Sync>,
}

/// 打开一条已由外围网关完成首帧 `Hello` 握手与身份核验的预认证帧通道（直接发送 `Welcome` 并复用主循环，不再等待二次 `Hello`）。
///
/// # Errors
///
/// 协议主版本不兼容返回 [`ContractErrorCategory::ProtocolIncompatible`]；
/// 授权范围未知或设备已在入网前被撤销/淘汰返回 [`ContractErrorCategory::Unauthorized`]；
/// 通道初始化异常返回 [`ContractErrorCategory::InternalUnavailable`]。
pub(crate) async fn open_pre_authenticated_channel(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    grant: ConnectionGrant,
    hello: &HelloFrame,
    shutdown: CancellationToken,
    capacity: usize,
) -> Result<PreAuthenticatedChannel, ContractErrorCategory> {
    hello.validate_version()?;
    if !grant.access_scope().is_known() || app.trust().check_grant_invalidation(&grant).is_some() {
        return Err(ContractErrorCategory::Unauthorized);
    }

    let (client_tx, server_rx) = mpsc::channel(64);
    let (server_tx, client_rx) = mpsc::channel(capacity);
    let active = registry
        .register(&app, grant, hello, &server_tx, &shutdown)
        .await?;
    let end = Arc::clone(&active.end);
    let grant = Arc::clone(&active.grant);
    let authority = Arc::clone(&app);
    let host_shutdown = registry.shutdown_deadline.subscribe();
    tokio::spawn(run_authenticated_connection_loop(
        app, registry, active, server_rx, server_tx, true,
    ));
    Ok(PreAuthenticatedChannel {
        tx: client_tx,
        rx: client_rx,
        host_shutdown,
        invalidated: end.invalidated.clone(),
        check: Box::new(move || end.check(authority.trust(), &grant)),
    })
}

// 宿主取消时注册表监听可能已经退出。连接自己仍须观察正在提交的撤销。
async fn next_invalidation(
    rx: &mut Option<broadcast::Receiver<crate::domain::trust::AuthInvalidationEvent>>,
    trust: &TrustGate,
    grant: &ConnectionGrant,
) -> DisconnectReason {
    let Some(events) = rx else {
        return std::future::pending().await;
    };
    loop {
        match events.recv().await {
            Ok(ev)
                if grant.device_id() == Some(ev.device_id.as_str())
                    && grant.auth_generation() < ev.min_valid_generation =>
            {
                return ev.reason;
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {
                if let Some(reason) = trust.check_grant_invalidation(grant) {
                    return reason;
                }
            }
            Err(broadcast::error::RecvError::Closed) => {
                if let Some(reason) = trust.check_grant_invalidation(grant) {
                    return reason;
                }
                return std::future::pending().await;
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn run_authenticated_connection_loop(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    active: ActiveConnection,
    mut rx_frames: mpsc::Receiver<ClientFrame>,
    tx_frames: mpsc::Sender<ServerFrame>,
    remote_writer: bool,
) {
    let ActiveConnection {
        id: conn_id,
        grant,
        owner,
        extensions,
        end,
        goodbye_sent,
        mut invalidation_rx,
    } = active;
    let conn_cancel = &end.cancel;
    #[cfg(feature = "test-support")]
    let order = usize::try_from(conn_id).unwrap_or(usize::MAX);

    let in_flight = Arc::new(AtomicUsize::new(0));
    let (cmd_done_tx, mut cmd_done_rx) = mpsc::channel::<(String, CommandOutcome)>(64);
    let (sub_done_tx, mut sub_done_rx) = mpsc::channel::<Finished>(32);
    let mut subscriptions: HashMap<String, ActiveSubscription> = HashMap::new();
    let mut host_shutdown = false;
    let mut invalidation = None;

    loop {
        tokio::select! {
            biased;
            () = conn_cancel.cancelled() => {
                #[cfg(feature = "test-support")]
                registry.sample("cancelled",tx_frames.max_capacity(),tx_frames.capacity());
                invalidation = flush_shutdown_results(&mut cmd_done_rx, &tx_frames, || end.check(app.trust(), &grant));
                if invalidation.is_none() {
                    tokio::select! {
                        biased;
                        reason = next_invalidation(&mut invalidation_rx, app.trust(), &grant) => {
                            invalidation = Some(end.invalidate(reason).0);
                        }
                        stopped = finish_shutdown(
                            &tx_frames, &goodbye_sent, &end.invalidated, &registry,
                            #[cfg(feature = "test-support")]
                            order,
                        ) => host_shutdown = stopped,
                    }
                }
                break;
            }
            reason = next_invalidation(&mut invalidation_rx, app.trust(), &grant) => {
                end.invalidate(reason);
            }
            // 分支内也可能因客户端停读而阻塞。取消后回到循环顶部，统一注销并释放租约。
            done = cmd_done_rx.recv() => {
                if let Some((req_id, outcome)) = done
                    && let Some(Ok(())) = conn_cancel.run_until_cancelled(tx_frames.send(ServerFrame::CommandResult {
                        request_id: req_id,
                        outcome,
                    })).await
                {
                    #[cfg(feature = "test-support")]
                    registry.sample("result", tx_frames.max_capacity(), tx_frames.capacity());
                }
            }
            ended_sub = sub_done_rx.recv() => {
                if let Some(done) = ended_sub {
                    let _ = conn_cancel.run_until_cancelled(finish_subscription(&mut subscriptions, done, &tx_frames)).await;
                }
            }
            maybe_frame = rx_frames.recv() => {
                let Some(frame) = maybe_frame else {
                    break;
                };
                if end.check(app.trust(), &grant).is_some() {
                    continue;
                }
                match frame {
                    ClientFrame::Hello { .. } => {
                        send_goodbye_once(&tx_frames, &goodbye_sent, DisconnectReason::Unauthorized);
                        break;
                    }
                    ClientFrame::Command {
                        request_id, command: CommandPayload::ReadOnlyExtension(_)
                    } if !extensions => {
                        let outcome = CommandOutcome::Err {
                            category: ContractErrorCategory::InvalidRequest,
                            message: "未协商扩展管理能力".to_owned(),
                        };
                        let _ = conn_cancel.run_until_cancelled(tx_frames.send(
                            ServerFrame::CommandResult { request_id, outcome }
                        )).await;
                    }
                    ClientFrame::Command { request_id, command } => {
                        #[cfg(feature = "test-support")]
                        registry.sample("dispatch", tx_frames.max_capacity(), tx_frames.capacity());
                        let _ = conn_cancel.run_until_cancelled(handle_command_frame(
                            &app,
                            (&grant, &owner),
                            &in_flight,
                            &cmd_done_tx,
                            &tx_frames,
                            request_id,
                            command,
                        )).await;
                    }
                    ClientFrame::Subscribe { subscription_id, target } => {
                        let _ = conn_cancel.run_until_cancelled(handle_subscribe_frame(
                            &app,
                            &grant,
                            &mut subscriptions,
                            &sub_done_tx,
                            &tx_frames,
                            conn_cancel,
                            subscription_id,
                            target,
                        )).await;
                    }
                    ClientFrame::Unsubscribe { subscription_id } => {
                        if let Some(sub) = subscriptions.remove(&subscription_id) {
                            sub.stop().await;
                            let _ = conn_cancel.run_until_cancelled(tx_frames.send(ServerFrame::SubscriptionClosed {
                                subscription_id,
                                reason: SubscriptionCloseReason::Unsubscribed,
                            })).await;
                        }
                    }
                }
            }
        }
    }

    conn_cancel.cancel();
    for (_, sub_cancel) in subscriptions.drain() {
        sub_cancel.stop().await;
    }
    // 远程写端独立取得原因。裸帧测试通道在订阅全部退出后才尝试写告别。
    if !remote_writer && let Some(reason) = invalidation {
        send_goodbye_once(&tx_frames, &goodbye_sent, reason);
    }
    let last = registry.state.lock().await.unregister(&app, conn_id);
    if let Some(sealed) = last {
        // 普通断开先等该主体的旧租约清理返回，再让等待通道结束的客户端重连。
        // 仅宿主停机时提前释放通道，原任务仍等待已获提交资格的事务和租约清理。
        if host_shutdown {
            drop((rx_frames, tx_frames));
        }
        #[cfg(feature = "test-support")]
        registry.sample("cleanup", order, usize::from(host_shutdown));
        let _ = app.release_owner_leases(&sealed).await;
        #[cfg(feature = "test-support")]
        registry.sample("cleaned", order, usize::from(host_shutdown));
    }
}

async fn perform_handshake(
    app: &Arc<ControlPlaneApp>,
    peer_auth: IngressPeerAuth,
    rx_frames: &mut mpsc::Receiver<ClientFrame>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    shutdown_token: &CancellationToken,
) -> Option<(ConnectionGrant, HelloFrame)> {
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
        #[cfg(any(test, feature = "test-support"))]
        IngressPeerAuth::PreAuthorized(g) => {
            if let Err(ContractErrorCategory::ProtocolIncompatible) = hello.validate_version() {
                let _ = tx_frames
                    .send(ServerFrame::Goodbye {
                        reason: DisconnectReason::ProtocolIncompatible,
                    })
                    .await;
                return None;
            }
            if let Some(reason) = app.trust().check_grant_invalidation(&g) {
                let _ = tx_frames.send(ServerFrame::Goodbye { reason }).await;
                return None;
            }
            if !g.access_scope().is_known() {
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

    Some((grant, hello))
}

fn accepted_features(hello: &HelloFrame) -> Vec<String> {
    const HOST_SUPPORTED_FEATURES: &[&str] = &[
        FEATURE_ATTENTION_DIGEST_HPKE_V1,
        FEATURE_PUSH_TARGET_BINDING_V1,
        auriga_protocol::FEATURE_READ_ONLY_EXTENSIONS_V1,
    ];
    HOST_SUPPORTED_FEATURES
        .iter()
        .copied()
        .filter(|feat| hello.features.iter().any(|client_feat| client_feat == feat))
        .map(str::to_owned)
        .collect()
}

async fn handle_command_frame(
    app: &Arc<ControlPlaneApp>,
    (grant, owner): (&Arc<ConnectionGrant>, &LeaseOwner),
    in_flight: &Arc<AtomicUsize>,
    cmd_done_tx: &mpsc::Sender<(String, CommandOutcome)>,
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
    let origin = owner.clone();
    let in_flight_cloned = Arc::clone(in_flight);
    let done_tx = cmd_done_tx.clone();
    tokio::spawn(async move {
        let query = matches!(
            command,
            CommandPayload::WorkspaceFilesList(_) | CommandPayload::WorkspaceReadFile(_)
        );
        let outcome = tokio::select! {
          result=app_cloned.execute_in_group(origin,&grant_cloned,&request_id,command)=>result,
          ()=done_tx.closed(),if query=>{in_flight_cloned.fetch_sub(1,Ordering::AcqRel);return}
        };
        in_flight_cloned.fetch_sub(1, Ordering::AcqRel);
        let _ = done_tx.send((request_id, outcome)).await;
    });
}

struct ActiveSubscription {
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl ActiveSubscription {
    async fn stop(self) {
        self.cancel.cancel();
        // 确认旧发送者已经退出，再确认退订、允许重用标识。
        let _ = self.task.await;
    }
}

enum CursorEnd {
    Lagged(auriga_protocol::StreamLaggedNotice),
    Deleted,
    Ended,
}

struct Finished {
    id: String,
    cancel: CancellationToken,
    end: Option<CursorEnd>,
}

async fn finish_subscription(
    active: &mut HashMap<String, ActiveSubscription>,
    done: Finished,
    tx: &mpsc::Sender<ServerFrame>,
) {
    // 退订确认前旧令牌已取消。迟到的旧实例不能清理同名新订阅。
    if done.cancel.is_cancelled() || active.remove(&done.id).is_none() {
        return;
    }
    if let Some(end) = done.end {
        send_cursor_end(tx, done.id, end).await;
    }
}

async fn send_cursor_end(tx: &mpsc::Sender<ServerFrame>, subscription_id: String, end: CursorEnd) {
    let reason = match end {
        CursorEnd::Lagged(notice) => {
            if tx
                .send(ServerFrame::StreamLagged {
                    subscription_id: subscription_id.clone(),
                    notice,
                })
                .await
                .is_err()
            {
                return;
            }
            SubscriptionCloseReason::Lagged
        }
        CursorEnd::Deleted => SubscriptionCloseReason::SessionDeleted,
        CursorEnd::Ended => SubscriptionCloseReason::StreamEnded,
    };
    let _ = tx
        .send(ServerFrame::SubscriptionClosed {
            subscription_id,
            reason,
        })
        .await;
}

// 子任务在背压下也必须响应取消。终止原因提交给连接循环，和主动退订串行裁决。
fn spawn_subscription(
    subscriptions: &mut HashMap<String, ActiveSubscription>,
    sub_done_tx: &mpsc::Sender<Finished>,
    id: String,
    cancel: CancellationToken,
    task: impl Future<Output = Option<CursorEnd>> + Send + 'static,
) {
    let done = sub_done_tx.clone();
    let signal = cancel.clone();
    let key = id.clone();
    let task = tokio::spawn(async move {
        let _ = signal
            .run_until_cancelled(async {
                let end = task.await;
                let _ = done
                    .send(Finished {
                        id,
                        cancel: signal.clone(),
                        end,
                    })
                    .await;
            })
            .await;
    });
    subscriptions.insert(key, ActiveSubscription { cancel, task });
}

fn frame_fits(frame: &ServerFrame) -> bool {
    serde_json::to_writer(FrameBudget(auriga_protocol::MAX_CONTROL_FRAME_BYTES), frame).is_ok()
}

fn can_signal_lag(subscription_id: &str) -> bool {
    frame_fits(&ServerFrame::StreamLagged {
        subscription_id: subscription_id.to_owned(),
        notice: auriga_protocol::StreamLaggedNotice {
            generation: auriga_protocol::TimelineGeneration::new(u64::MAX, u64::MAX),
            watermark_event_seq: auriga_protocol::MAX_SAFE_TIMELINE_SEQ,
        },
    })
}

async fn reject_subscription(
    tx_frames: &mpsc::Sender<ServerFrame>,
    subscription_id: String,
    category: ContractErrorCategory,
    message: &str,
) {
    let mut rejection = ServerFrame::SubscriptionRejected {
        subscription_id: subscription_id.clone(),
        category,
        message: message.to_owned(),
    };
    if !frame_fits(&rejection) {
        if let ServerFrame::SubscriptionRejected { message, .. } = &mut rejection {
            message.clear();
        }
        if !frame_fits(&rejection) {
            // 即使原标识加空说明也无法编码时，仍用原标识结束客户端对应的等待。
            rejection = ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: SubscriptionCloseReason::StreamEnded,
            };
            if !frame_fits(&rejection) {
                return;
            }
        }
    }
    let _ = tx_frames.send(rejection).await;
}

#[allow(clippy::too_many_arguments)]
async fn handle_subscribe_frame(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, ActiveSubscription>,
    sub_done_tx: &mpsc::Sender<Finished>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    conn_cancel: &CancellationToken,
    subscription_id: String,
    target: SubscriptionTarget,
) {
    if !can_signal_lag(&subscription_id) {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::InvalidRequest,
            "subscriptionId 超长",
        )
        .await;
        return;
    }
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
                sub_done_tx,
                tx_frames,
                conn_cancel,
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
                conn_cancel,
                subscription_id,
                stream_id,
                resume_cursor,
            )
            .await;
        }
    }
}

async fn reject_excess_subscription(
    app: &ControlPlaneApp,
    count: usize,
    tx_frames: &mpsc::Sender<ServerFrame>,
    subscription_id: &str,
) -> bool {
    if count < app.config().max_concurrent_subscriptions_per_conn.max(1) {
        return false;
    }
    reject_subscription(
        tx_frames,
        subscription_id.to_owned(),
        ContractErrorCategory::InvalidRequest,
        "单连接并发订阅数已达上限",
    )
    .await;
    true
}

#[allow(clippy::too_many_arguments)]
async fn subscribe_watch(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, ActiveSubscription>,
    sub_done_tx: &mpsc::Sender<Finished>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    conn_cancel: &CancellationToken,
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
    if reject_excess_subscription(app, subscriptions.len(), tx_frames, &subscription_id).await {
        return;
    }
    if topic == WatchTopic::AttentionDigest {
        match app.subscribe_attention_digest(grant) {
            Ok((initial_envelopes, initial_has_active_badge, transition_rx)) => {
                let sub_cancel = conn_cancel.child_token();
                let _ = tx_frames
                    .send(ServerFrame::WatchUpdate {
                        subscription_id: subscription_id.clone(),
                        revision: 1,
                        state: WatchState::AttentionDigest(initial_envelopes),
                    })
                    .await;
                spawn_subscription(
                    subscriptions,
                    sub_done_tx,
                    subscription_id.clone(),
                    sub_cancel.clone(),
                    run_attention_digest_subscription_task(
                        Arc::clone(app),
                        Arc::clone(grant),
                        subscription_id,
                        initial_has_active_badge,
                        transition_rx,
                        tx_frames.clone(),
                        sub_cancel,
                    ),
                );
            }
            Err(cat) => {
                reject_subscription(tx_frames, subscription_id, cat, "订阅 Watch 失败").await;
            }
        }
        return;
    }

    // 从首读前开始记录变化。首帧读取或排队期间的通知留给同一接收器消费。
    let Some(revisions) = app.subscribe_topic_revisions(topic) else {
        reject_subscription(
            tx_frames,
            subscription_id,
            ContractErrorCategory::InvalidRequest,
            "未知 Watch 主题",
        )
        .await;
        return;
    };
    let initial = tokio::select! {
        biased;
        () = conn_cancel.cancelled() => return,
        result = app.read_watch_snapshot(grant, topic) => result,
    };
    match initial {
        Ok(initial_state) => {
            if !send_watch_update(
                app,
                grant,
                tx_frames,
                conn_cancel,
                &subscription_id,
                1,
                &initial_state,
            )
            .await
            {
                return;
            }
            let sub_cancel = conn_cancel.child_token();
            spawn_subscription(
                subscriptions,
                sub_done_tx,
                subscription_id.clone(),
                sub_cancel.clone(),
                run_watch_subscription_task(
                    Arc::clone(app),
                    Arc::clone(grant),
                    subscription_id,
                    topic,
                    revisions,
                    initial_state,
                    tx_frames.clone(),
                    sub_cancel,
                ),
            );
        }
        Err(cat) => {
            reject_subscription(tx_frames, subscription_id, cat, "订阅 Watch 失败").await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_attention_watch_update(
    app: &ControlPlaneApp,
    notifier: &crate::domain::trust::NotifierWatchToken,
    urgency: AttentionUrgency,
    snapshot: &crate::domain::attention::AttentionSnapshot,
    target_push_id_filter: Option<&str>,
    subscription_id: &str,
    local_revision: &mut u64,
    tx_frames: &mpsc::Sender<ServerFrame>,
) -> Option<bool> {
    let Ok(envelopes) = app.seal_attention_envelopes_for_notifier(
        notifier,
        urgency,
        snapshot,
        target_push_id_filter,
    ) else {
        return Some(false);
    };
    if envelopes.is_empty() {
        return Some(false);
    }
    *local_revision = local_revision.saturating_add(1);
    if tx_frames
        .send(ServerFrame::WatchUpdate {
            subscription_id: subscription_id.to_owned(),
            revision: *local_revision,
            state: WatchState::AttentionDigest(envelopes),
        })
        .await
        .is_err()
    {
        return None;
    }
    Some(true)
}

#[allow(clippy::too_many_arguments)]
async fn run_attention_digest_subscription_task(
    app: Arc<ControlPlaneApp>,
    grant: Arc<ConnectionGrant>,
    subscription_id: String,
    mut has_active_badge: bool,
    mut transition_rx: broadcast::Receiver<AttentionTransition>,
    tx_frames: mpsc::Sender<ServerFrame>,
    cancel: CancellationToken,
) -> Option<CursorEnd> {
    let notifier = grant.notifier_token()?;
    let mut local_revision = 1_u64;

    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            recv = transition_rx.recv() => {
                match recv {
                    Ok(transition) => {
                        let filter_push_id = match transition.target_filter {
                            Some((ref target_notifier_id, ref target_push_id)) => {
                                if grant.device_id() != Some(target_notifier_id.as_str()) {
                                    continue;
                                }
                                Some(target_push_id.as_str())
                            }
                            None => None,
                        };
                        let Some(sent) = send_attention_watch_update(
                            &app,
                            notifier,
                            transition.urgency,
                            &transition.snapshot,
                            filter_push_id,
                            &subscription_id,
                            &mut local_revision,
                            &tx_frames,
                        )
                        .await
                        else {
                            break;
                        };
                        if !sent {
                            continue;
                        }
                        if filter_push_id.is_none()
                            && transition.urgency == AttentionUrgency::Silent
                            && transition.snapshot.total_count == 0
                        {
                            has_active_badge = false;
                        } else if transition.snapshot.total_count > 0 {
                            has_active_badge = true;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let snapshot = app.current_attention_snapshot();
                        if snapshot.total_count > 0 {
                            let Some(sent) = send_attention_watch_update(
                                &app,
                                notifier,
                                AttentionUrgency::Alert,
                                &snapshot,
                                None,
                                &subscription_id,
                                &mut local_revision,
                                &tx_frames,
                            )
                            .await
                            else {
                                break;
                            };
                            if sent {
                                has_active_badge = true;
                            }
                        } else if has_active_badge {
                            let Some(_) = send_attention_watch_update(
                                &app,
                                notifier,
                                AttentionUrgency::Silent,
                                &snapshot,
                                None,
                                &subscription_id,
                                &mut local_revision,
                                &tx_frames,
                            )
                            .await
                            else {
                                break;
                            };
                            has_active_badge = false;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
    None
}

async fn send_watch_update(
    app: &ControlPlaneApp,
    grant: &ConnectionGrant,
    tx: &mpsc::Sender<ServerFrame>,
    cancel: &CancellationToken,
    subscription_id: &str,
    revision: u64,
    state: &WatchState,
) -> bool {
    let permit = tokio::select! {
        biased;
        () = cancel.cancelled() => return false,
        result = tx.reserve() => match result {
            Ok(permit) => permit,
            Err(_) => return false,
        },
    };
    let frame = ServerFrame::WatchUpdate {
        subscription_id: subscription_id.to_owned(),
        revision,
        state: state.clone(),
    };
    if cancel.is_cancelled() || !app.trust().is_grant_current(grant) {
        return false;
    }
    permit.send(frame);
    true
}

#[allow(clippy::too_many_arguments)]
async fn run_watch_subscription_task(
    app: Arc<ControlPlaneApp>,
    grant: Arc<ConnectionGrant>,
    subscription_id: String,
    topic: WatchTopic,
    mut rev_rx: watch::Receiver<u64>,
    mut last_state: WatchState,
    tx_frames: mpsc::Sender<ServerFrame>,
    cancel: CancellationToken,
) -> Option<CursorEnd> {
    let mut local_revision = 1_u64;

    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => return None,
            changed = rev_rx.changed() => if changed.is_err() { break; },
        }
        let next = tokio::select! {
            biased;
            () = cancel.cancelled() => return None,
            result = app.read_watch_snapshot(&grant, topic) => result,
        };
        match next {
            Ok(state) if state != last_state => {
                local_revision = local_revision.saturating_add(1);
                if !send_watch_update(
                    &app,
                    &grant,
                    &tx_frames,
                    &cancel,
                    &subscription_id,
                    local_revision,
                    &state,
                )
                .await
                {
                    break;
                }
                last_state = state;
            }
            Err(ContractErrorCategory::Unauthorized) => break,
            _ => {}
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn subscribe_cursor(
    app: &Arc<ControlPlaneApp>,
    grant: &Arc<ConnectionGrant>,
    subscriptions: &mut HashMap<String, ActiveSubscription>,
    sub_done_tx: &mpsc::Sender<Finished>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    conn_cancel: &CancellationToken,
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
    if reject_excess_subscription(app, subscriptions.len(), tx_frames, &subscription_id).await {
        return;
    }
    match app
        .subscribe_cursor_stream(read_tok, stream_id.clone(), resume_cursor)
        .await
    {
        Ok(subscription) => {
            let sub_cancel = conn_cancel.child_token();
            spawn_subscription(
                subscriptions,
                sub_done_tx,
                subscription_id.clone(),
                sub_cancel.clone(),
                run_cursor_subscription_task(
                    subscription_id,
                    stream_id,
                    subscription,
                    app.config().stream_coalescer_max_bytes,
                    tx_frames.clone(),
                    sub_cancel,
                ),
            );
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

#[derive(Clone)]
struct AnchorMeta {
    has_text: bool,
    item_key: String,
    kind: TimelineItemKind,
    turn_index: u32,
    is_complete: bool,
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
    file_diff: Option<FileDiffPayload>,
    turn_usage: Option<TurnUsagePayload>,
    prompt_status: Option<auriga_protocol::UserPromptStatus>,
    plan_checklist: Option<auriga_protocol::PlanChecklistPayload>,
    elicitation_card: Option<auriga_protocol::ElicitationCardPayload>,
    diagnostic_notice: Option<auriga_protocol::DiagnosticNoticePayload>,
    created_at_ms: Option<i64>,
}

fn pop_and_build_stream_delta_frame(
    coalescer: &mut IndexedStreamCoalescer,
    meta_by_anchor: &mut HashMap<u64, AnchorMeta>,
    subscription_id: &str,
    stream_id: &str,
) -> Option<ServerFrame> {
    let item = coalescer.pop_front()?;
    let anchor = item.stamp.anchor_seq().get();
    let meta = meta_by_anchor
        .get(&anchor)
        .cloned()
        .unwrap_or_else(|| AnchorMeta {
            has_text: true,
            item_key: format!("item_{anchor}"),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: false,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        });
    if meta.is_complete {
        meta_by_anchor.remove(&anchor);
    }
    Some(ServerFrame::StreamDelta {
        subscription_id: subscription_id.to_owned(),
        frame: CursorStreamFrame {
            stream_id: stream_id.to_owned(),
            stamp: item.stamp,
            merge_mode: item.merge_mode,
            coalesced: item.coalesced,
            delta: TimelineDelta {
                display: None,
                item_key: meta.item_key,
                kind: meta.kind,
                turn_index: meta.turn_index,
                is_complete: meta.is_complete,
                // 未合并的实时帧和回放一样保留无文本与空文本的区别。
                text_delta: (meta.has_text || item.coalesced).then_some(item.payload),
                subagent_session_id: meta.subagent_session_id,
                delegation: meta.delegation,
                approval_card: meta.approval_card,
                file_diff: meta.file_diff,
                turn_usage: meta.turn_usage,
                prompt_status: meta.prompt_status,
                plan_checklist: meta.plan_checklist,
                elicitation_card: meta.elicitation_card,
                diagnostic_notice: meta.diagnostic_notice,
                created_at_ms: meta.created_at_ms,
            },
        },
    })
}

async fn handle_cursor_stream_delta(
    frame: CursorStreamFrame<TimelineDelta>,
    coalescer: &mut IndexedStreamCoalescer,
    meta_by_anchor: &mut HashMap<u64, AnchorMeta>,
    tx_frames: &mpsc::Sender<ServerFrame>,
    subscription_id: &str,
) -> Result<(), auriga_protocol::StreamLaggedNotice> {
    let anchor = frame.stamp.anchor_seq().get();
    let norm_sub = frame
        .delta
        .subagent_session_id
        .filter(|s| !s.trim().is_empty());
    let delta_del = frame.delta.delegation;
    let delta_card = frame.delta.approval_card;
    let delta_diff = frame.delta.file_diff;
    let delta_usage = frame.delta.turn_usage;
    let delta_prompt_status = frame.delta.prompt_status;
    let delta_plan_checklist = frame.delta.plan_checklist;
    let delta_elicitation_card = frame.delta.elicitation_card;
    let delta_diagnostic_notice = frame.delta.diagnostic_notice;
    let delta_created_at_ms = frame.delta.created_at_ms;
    let has_text = frame.delta.text_delta.is_some();
    let payload = frame.delta.text_delta.unwrap_or_default();
    let generation = frame.stamp.generation();
    let outcome = coalescer.push(frame.stamp, frame.merge_mode, payload);

    if matches!(outcome, CoalesceOutcome::GenerationReset { .. }) {
        meta_by_anchor.clear();
    }
    let prev = meta_by_anchor.get(&anchor).cloned();
    let prev_sub = prev.as_ref().and_then(|m| m.subagent_session_id.clone());
    let prev_del = prev.as_ref().and_then(|m| m.delegation.clone());
    let prev_card = prev.as_ref().and_then(|m| m.approval_card.clone());
    let prev_diff = prev.as_ref().and_then(|m| m.file_diff.clone());
    let prev_usage = prev.as_ref().and_then(|m| m.turn_usage);
    let prev_prompt_status = prev.as_ref().and_then(|m| m.prompt_status);
    let prev_plan_checklist = prev.as_ref().and_then(|m| m.plan_checklist.clone());
    let prev_created_at_ms = prev.as_ref().and_then(|m| m.created_at_ms);
    let prev_diagnostic_notice = prev.as_ref().and_then(|m| m.diagnostic_notice.clone());
    let prev_elicitation_card = prev.and_then(|m| m.elicitation_card);
    let is_replace = frame.merge_mode == auriga_protocol::DeltaMergeMode::Replace;
    let next_prompt_status = if is_replace {
        delta_prompt_status
    } else {
        delta_prompt_status.or(prev_prompt_status)
    };
    let next_plan_checklist = if is_replace {
        delta_plan_checklist
    } else {
        delta_plan_checklist.or(prev_plan_checklist)
    };
    let next_elicitation_card = if is_replace {
        delta_elicitation_card
    } else {
        delta_elicitation_card.or(prev_elicitation_card)
    };
    let next_diagnostic_notice = if is_replace {
        delta_diagnostic_notice
    } else {
        delta_diagnostic_notice.or(prev_diagnostic_notice)
    };
    meta_by_anchor.insert(
        anchor,
        AnchorMeta {
            has_text,
            item_key: frame.delta.item_key,
            kind: frame.delta.kind,
            turn_index: frame.delta.turn_index,
            is_complete: frame.delta.is_complete,
            subagent_session_id: norm_sub.or(prev_sub),
            delegation: delta_del.or(prev_del),
            approval_card: delta_card.or(prev_card),
            file_diff: delta_diff.or(prev_diff),
            turn_usage: delta_usage.or(prev_usage),
            prompt_status: next_prompt_status,
            plan_checklist: next_plan_checklist,
            elicitation_card: next_elicitation_card,
            diagnostic_notice: next_diagnostic_notice,
            created_at_ms: prev_created_at_ms.or(delta_created_at_ms),
        },
    );

    match outcome {
        CoalesceOutcome::Buffered => Ok(()),
        CoalesceOutcome::GenerationReset { .. } => {
            let _ = tx_frames
                .send(ServerFrame::StreamReset {
                    subscription_id: subscription_id.to_owned(),
                    generation,
                })
                .await;
            Ok(())
        }
        CoalesceOutcome::Lagged(notice) => Err(notice),
    }
}

// 验证最终线上封装（含订阅标识和 JSON 转义），与待发队列占用独立。
// 仅计数，不为每次实时下发再构造一份序列化缓冲。
struct FrameBudget(usize);
impl std::io::Write for FrameBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or_else(|| std::io::Error::other("frame too large"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 独立测试宿主只观察最终合帧的关联标识、序号和编码字节数。
#[cfg(feature = "test-support")]
pub static CANDIDATE_OBSERVER: std::sync::OnceLock<fn(&str, u64, usize)> =
    std::sync::OnceLock::new();

fn deliver_cursor_frame(
    frame: ServerFrame,
    permit: mpsc::Permit<'_, ServerFrame>,
) -> Result<(), auriga_protocol::StreamLaggedNotice> {
    #[cfg(feature = "test-support")]
    if let Some(observe) = CANDIDATE_OBSERVER.get()
        && let ServerFrame::StreamDelta {
            subscription_id,
            frame: delta,
        } = &frame
        && let Ok(encoded) = serde_json::to_vec(&frame)
    {
        observe(
            subscription_id,
            delta.stamp.event_seq().get(),
            encoded.len(),
        );
    }
    if !frame_fits(&frame)
        && let ServerFrame::StreamDelta { frame, .. } = &frame
    {
        return Err(auriga_protocol::StreamLaggedNotice {
            generation: frame.stamp.generation(),
            watermark_event_seq: frame.stamp.event_seq().get(),
        });
    }
    permit.send(frame);
    Ok(())
}

async fn run_cursor_subscription_task(
    subscription_id: String,
    stream_id: String,
    mut subscription: CursorSubscription,
    coalescer_max_bytes: usize,
    tx_frames: mpsc::Sender<ServerFrame>,
    cancel: CancellationToken,
) -> Option<CursorEnd> {
    let mut coalescer = IndexedStreamCoalescer::with_max_bytes(coalescer_max_bytes);
    let mut meta_by_anchor = HashMap::new();
    let mut stream_closed = false;
    let events = &mut subscription.events;

    loop {
        // 先取得出站许可，再检查换代或终止，避免在队列满时提前消费、合并留存帧。
        if events.has_replay() {
            let permit = tx_frames.reserve().await.ok()?;
            if cancel.is_cancelled() {
                return None;
            }
            match events.recv().await? {
                SessionStreamEvent::Delta(frame) => {
                    let frame = ServerFrame::StreamDelta {
                        subscription_id: subscription_id.clone(),
                        frame: *frame,
                    };
                    if let Err(notice) = deliver_cursor_frame(frame, permit) {
                        return Some(CursorEnd::Lagged(notice));
                    }
                }
                SessionStreamEvent::Reset(generation) => {
                    permit.send(ServerFrame::StreamReset {
                        subscription_id: subscription_id.clone(),
                        generation,
                    });
                }
                SessionStreamEvent::Deleted => return Some(CursorEnd::Deleted),
                SessionStreamEvent::Lagged(notice) => return Some(CursorEnd::Lagged(notice)),
            }
            continue;
        }
        if stream_closed && coalescer.pending_len() == 0 {
            return Some(CursorEnd::Ended);
        }

        tokio::select! {
            biased;
            () = cancel.cancelled() => return None,
            slot = tx_frames.reserve(), if coalescer.pending_len() > 0 && !events.control_pending() => {
                let permit = slot.ok()?;
                if events.control_pending() { continue; }
                if let Some(frame) = pop_and_build_stream_delta_frame(
                    &mut coalescer, &mut meta_by_anchor, &subscription_id, &stream_id,
                ) && let Err(notice) = deliver_cursor_frame(frame, permit) {
                    return Some(CursorEnd::Lagged(notice));
                }
            }
            ev = events.recv(), if !stream_closed => {
                match ev {
                    Some(SessionStreamEvent::Delta(frame)) => {
                        if let Err(notice) = handle_cursor_stream_delta(
                            *frame, &mut coalescer, &mut meta_by_anchor, &tx_frames, &subscription_id,
                        ).await {
                            return Some(CursorEnd::Lagged(notice));
                        }
                    }
                    Some(SessionStreamEvent::Reset(generation)) => {
                        coalescer.clear();
                        meta_by_anchor.clear();
                        tx_frames.send(ServerFrame::StreamReset {
                            subscription_id: subscription_id.clone(), generation,
                        }).await.ok()?;
                    }
                    Some(SessionStreamEvent::Lagged(notice)) => return Some(CursorEnd::Lagged(notice)),
                    Some(SessionStreamEvent::Deleted) => return Some(CursorEnd::Deleted),
                    None => stream_closed = true,
                }
            }
        }
    }
}

#[cfg(test)]
mod c02_stream_tests {
    use std::collections::HashMap;
    use std::num::NonZeroU64;

    use auriga_protocol::{
        CursorStreamFrame, DeltaMergeMode, ElicitationCardPayload, ElicitationCardStatus,
        ElicitationOptionWire, ElicitationQuestionWire, PlanChecklistItem, PlanChecklistItemStatus,
        PlanChecklistPayload, ServerFrame, TimelineDelta, TimelineGeneration, TimelineItemKind,
    };

    use super::*;

    #[tokio::test]
    async fn rvgb_002_pending_results_are_not_flushed_on_invalidation() {
        for revoked in [true, false] {
            let (done, mut pending) = mpsc::channel(1);
            let (tx, mut peer) = mpsc::channel(1);
            done.try_send((
                "id".to_owned(),
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    message: String::new(),
                },
            ))
            .unwrap();
            let cause = revoked.then(|| (DisconnectReason::DeviceRevoked, Instant::now()));
            assert_eq!(
                flush_shutdown_results(&mut pending, &tx, || cause),
                cause.map(|v| v.0)
            );
            assert_eq!(pending.len(), usize::from(revoked));
            drop(tx);
            if !revoked {
                assert!(matches!(
                    peer.recv().await,
                    Some(ServerFrame::CommandResult { .. })
                ));
            }
            assert!(peer.recv().await.is_none());
        }
    }

    #[tokio::test]
    async fn vi040_late_completion_cannot_retire_reused_id() {
        let mut active = HashMap::new();
        let (done, mut finished) = mpsc::channel(1);
        let (tx, mut rx) = mpsc::channel(2);
        let id = String::from("reuse");
        spawn_subscription(
            &mut active,
            &done,
            id.clone(),
            CancellationToken::new(),
            async { Some(CursorEnd::Ended) },
        );
        let late = finished.recv().await.unwrap();
        active.remove(&id).unwrap().stop().await;
        spawn_subscription(
            &mut active,
            &done,
            id.clone(),
            CancellationToken::new(),
            std::future::pending(),
        );
        finish_subscription(&mut active, late, &tx).await;
        assert!(rx.try_recv().is_err());
        active.remove(&id).unwrap().stop().await;
        drop(done);
        assert!(finished.recv().await.is_none());
    }

    #[tokio::test]
    async fn tsref_010_shortest_subscribe_can_always_receive_correlated_closure() {
        // 甚至未知空主题和省略 resumeCursor 的空流名称也按最短线上输入核对。
        for target in [
            r#"{"kind":"watch","topic":""}"#,
            r#"{"kind":"cursor_stream","streamId":""}"#,
        ] {
            let empty = format!(r#"{{"type":"subscribe","subscriptionId":"","target":{target}}}"#);
            let id = "x".repeat(auriga_protocol::MAX_CONTROL_FRAME_BYTES - empty.len());
            let raw = empty.replacen(
                r#""subscriptionId":"""#,
                &format!(r#""subscriptionId":"{id}""#),
                1,
            );
            assert_eq!(raw.len(), auriga_protocol::MAX_CONTROL_FRAME_BYTES);
            assert!(matches!(
                serde_json::from_str::<ClientFrame>(&raw),
                Ok(ClientFrame::Subscribe { .. })
            ));
            assert!(!can_signal_lag(&id));
            let (tx, mut rx) = mpsc::channel(1);
            reject_subscription(&tx, id.clone(), ContractErrorCategory::InvalidRequest, "id").await;
            let closed = rx.try_recv().expect("must terminate");
            assert!(auriga_protocol::codec::encode_frame_bytes(&closed).is_ok());
            assert!(
                matches!(closed, ServerFrame::SubscriptionClosed{subscription_id,reason:SubscriptionCloseReason::StreamEnded} if subscription_id==id)
            );
        }
    }

    #[tokio::test]
    async fn tsref_010_merged_json_overflow_only_closes_its_subscription() {
        let generation = TimelineGeneration::new(3, 5);
        let (tx, mut rx) = mpsc::channel(2);
        let mut queue = IndexedStreamCoalescer::with_max_bytes(1024 * 1024);
        let mut meta = HashMap::new();
        let id = "sub\"escape";
        let anchor = NonZeroU64::MIN;
        for seq in 1..=2 {
            let stamp = auriga_protocol::TimelineEventStamp::try_in_place_update(
                generation,
                NonZeroU64::new(seq).expect("seq"),
                anchor,
            )
            .expect("stamp");
            let delta = TimelineDelta {
                display: None,
                item_key: "a".into(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index: 0,
                is_complete: false,
                text_delta: Some("\"".repeat(65536)),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            };
            assert!(
                handle_cursor_stream_delta(
                    CursorStreamFrame {
                        stream_id: "root".into(),
                        stamp,
                        merge_mode: DeltaMergeMode::Append,
                        coalesced: false,
                        delta
                    },
                    &mut queue,
                    &mut meta,
                    &tx,
                    id
                )
                .await
                .is_ok()
            );
        }
        let frame =
            pop_and_build_stream_delta_frame(&mut queue, &mut meta, id, "root").expect("coalesced");
        assert!(auriga_protocol::codec::encode_frame_bytes(&frame).is_err());
        let notice = deliver_cursor_frame(frame, tx.reserve().await.expect("permit")).unwrap_err();
        send_cursor_end(&tx, id.to_owned(), CursorEnd::Lagged(notice)).await;
        assert!(
            matches!(rx.recv().await,Some(ServerFrame::StreamLagged{subscription_id,notice}) if subscription_id==id && notice.generation==generation && notice.watermark_event_seq==2)
        );
        assert!(
            matches!(rx.recv().await,Some(ServerFrame::SubscriptionClosed{subscription_id,reason:SubscriptionCloseReason::Lagged}) if subscription_id==id)
        );
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn prot_033_034_coalesced_stream_preserves_and_replaces_checklist_and_elicitation() {
        let generation = TimelineGeneration::new(1, 1);
        let plan_anchor = NonZeroU64::new(10).expect("non-zero");
        let card_anchor = NonZeroU64::new(11).expect("non-zero");
        let e1 = NonZeroU64::new(10).expect("non-zero");
        let e2 = NonZeroU64::new(11).expect("non-zero");
        let e3 = NonZeroU64::new(12).expect("non-zero");
        let e4 = NonZeroU64::new(13).expect("non-zero");
        let e5 = NonZeroU64::new(14).expect("non-zero");

        let plan_v1 = PlanChecklistPayload {
            title: Some("阶段 1".to_owned()),
            items: vec![PlanChecklistItem {
                id: "p1".to_owned(),
                text: "步骤 1".to_owned(),
                status: PlanChecklistItemStatus::InProgress,
            }],
        };
        let plan_v2 = PlanChecklistPayload {
            title: Some("阶段 2".to_owned()),
            items: vec![PlanChecklistItem {
                id: "p1".to_owned(),
                text: "步骤 1".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            }],
        };

        let mut coalescer = IndexedStreamCoalescer::with_max_bytes(64 * 1024);
        let mut meta = HashMap::new();
        let (tx, _rx) = mpsc::channel(8);

        assert!(
            handle_cursor_stream_delta(
                CursorStreamFrame {
                    stream_id: "sess-c02".to_owned(),
                    stamp: auriga_protocol::TimelineEventStamp::try_in_place_update(
                        generation,
                        e1,
                        plan_anchor
                    )
                    .expect("stamp"),
                    merge_mode: DeltaMergeMode::Replace,
                    coalesced: false,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "plan:1".to_owned(),
                        kind: TimelineItemKind::PlanChecklist,
                        turn_index: 1,
                        is_complete: false,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: Some(plan_v1.clone()),
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: Some(1_765_260_100_000),
                    },
                },
                &mut coalescer,
                &mut meta,
                &tx,
                "sub-1",
            )
            .await
            .is_ok()
        );
        // Append 增量缺少 plan_checklist 时必须保留前序 plan_v1
        assert!(
            handle_cursor_stream_delta(
                CursorStreamFrame {
                    stream_id: "sess-c02".to_owned(),
                    stamp: auriga_protocol::TimelineEventStamp::try_in_place_update(
                        generation,
                        e2,
                        plan_anchor
                    )
                    .expect("stamp"),
                    merge_mode: DeltaMergeMode::Append,
                    coalesced: false,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "plan:1".to_owned(),
                        kind: TimelineItemKind::PlanChecklist,
                        turn_index: 1,
                        is_complete: false,
                        text_delta: Some("...".to_owned()),
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: Some(1_765_260_999_000),
                    },
                },
                &mut coalescer,
                &mut meta,
                &tx,
                "sub-1",
            )
            .await
            .is_ok()
        );
        assert_eq!(
            meta.get(&plan_anchor.get())
                .and_then(|m| m.plan_checklist.as_ref()),
            Some(&plan_v1)
        );
        // Replace 覆盖更新为 plan_v2
        assert!(
            handle_cursor_stream_delta(
                CursorStreamFrame {
                    stream_id: "sess-c02".to_owned(),
                    stamp: auriga_protocol::TimelineEventStamp::try_in_place_update(
                        generation,
                        e3,
                        plan_anchor
                    )
                    .expect("stamp"),
                    merge_mode: DeltaMergeMode::Replace,
                    coalesced: false,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "plan:1".to_owned(),
                        kind: TimelineItemKind::PlanChecklist,
                        turn_index: 1,
                        is_complete: true,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: Some(plan_v2.clone()),
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                },
                &mut coalescer,
                &mut meta,
                &tx,
                "sub-1",
            )
            .await
            .is_ok()
        );

        let card_payload = ElicitationCardPayload {
            elicitation_id: "el-1".to_owned(),
            mode: auriga_protocol::ElicitationMode::Form,
            status: ElicitationCardStatus::Pending,
            questions: vec![ElicitationQuestionWire {
                id: "q-1".to_owned(),
                short_stem: Some("stem".to_owned()),
                prompt: "prompt".to_owned(),
                multi_select: false,
                options: vec![ElicitationOptionWire {
                    id: "opt-1".to_owned(),
                    label: "opt".to_owned(),
                    description: None,
                    recommended: true,
                }],
            }],
            allow_custom_input: false,
            subagent_session_id: None,
            submitted_answer: None,
            url_auth: None,
        };
        assert!(
            handle_cursor_stream_delta(
                CursorStreamFrame {
                    stream_id: "sess-c02".to_owned(),
                    stamp: auriga_protocol::TimelineEventStamp::try_in_place_update(
                        generation,
                        e4,
                        card_anchor
                    )
                    .expect("stamp"),
                    merge_mode: DeltaMergeMode::Replace,
                    coalesced: false,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "elicit:el-1".to_owned(),
                        kind: TimelineItemKind::ElicitationCard,
                        turn_index: 1,
                        is_complete: false,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: Some(card_payload.clone()),
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                },
                &mut coalescer,
                &mut meta,
                &tx,
                "sub-1",
            )
            .await
            .is_ok()
        );
        assert!(
            handle_cursor_stream_delta(
                CursorStreamFrame {
                    stream_id: "sess-c02".to_owned(),
                    stamp: auriga_protocol::TimelineEventStamp::try_in_place_update(
                        generation,
                        e5,
                        card_anchor
                    )
                    .expect("stamp"),
                    merge_mode: DeltaMergeMode::Append,
                    coalesced: false,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "elicit:el-1".to_owned(),
                        kind: TimelineItemKind::ElicitationCard,
                        turn_index: 1,
                        is_complete: true,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                },
                &mut coalescer,
                &mut meta,
                &tx,
                "sub-1",
            )
            .await
            .is_ok()
        );

        let popped_plan =
            pop_and_build_stream_delta_frame(&mut coalescer, &mut meta, "sub-1", "sess-c02")
                .expect("pop plan frame");
        let popped_card =
            pop_and_build_stream_delta_frame(&mut coalescer, &mut meta, "sub-1", "sess-c02")
                .expect("pop card frame");
        match popped_plan {
            ServerFrame::StreamDelta { frame, .. } => {
                assert_eq!(frame.delta.plan_checklist, Some(plan_v2));
                assert_eq!(frame.delta.created_at_ms, Some(1_765_260_100_000));
            }
            other => panic!("期望 StreamDelta，实际：{other:?}"),
        }
        match popped_card {
            ServerFrame::StreamDelta { frame, .. } => {
                assert_eq!(frame.delta.elicitation_card, Some(card_payload));
            }
            other => panic!("期望 StreamDelta，实际：{other:?}"),
        }
    }
}
