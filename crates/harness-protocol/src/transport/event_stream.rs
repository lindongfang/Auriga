//! 面向 `WireDialect::TaggedRecordJsonl` 的可组合流式事件 + 控制关联传输。
//!
//! 真实流式原生方言（如 Pi `--mode rpc`、Claude Code `stream-json`）并非单纯无 ID 事件流，
//! 而是「无 ID 流式事件帧 + 带请求/关联 ID 的控制响应与反向权限审批/UI 提问请求」混合模型。
//! 本模块基于 [`StdioPipeRuntime`]、[`CorrelationTable`] 与 [`PendingPermissionRegistry`]
//! 提供统一传输基座，不耦合具体厂商方言字段语义。

use std::fmt;
use std::sync::Arc;

use auriga_platform::process::ManagedProcessRegistry;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::error::DriverError;
use crate::transport::router::{
    CorrelationTable, OnCorrelationSync, PendingCorrelation, PendingPermissionGuard,
    PendingPermissionRegistry, RpcCorrelationId, RpcTimeout, StdinWriterQueue, WireDialect,
};
use crate::transport::runtime::{
    StdioPipeConfig, StdioPipeHandler, StdioPipeRuntime, validate_outgoing_frame,
};

/// `EventStreamTransport` 默认事件通道容量。
pub const DEFAULT_EVENT_CHANNEL_CAPACITY: usize = 256;
/// `EventStreamTransport` 默认反向控制请求通道容量。
pub const DEFAULT_REVERSE_REQUEST_CHANNEL_CAPACITY: usize = 64;

/// `EventStreamTransport` 启动配置。
#[derive(Clone)]
pub struct EventStreamConfig {
    /// 底层 stdio 三线程管道配置（默认使用 [`WireDialect::TaggedRecordJsonl`]）。
    pub pipe: StdioPipeConfig,
    /// 入站无 ID 事件流异步通道容量（最小钳制为 `1`）。
    pub event_channel_capacity: usize,
    /// 入站反向控制请求异步通道容量；设为 `0` 时不创建活动反向通道（返回已关闭的接收端）。
    pub reverse_request_channel_capacity: usize,
}

impl EventStreamConfig {
    /// 基于子进程规格与线程名前缀创建默认 `TaggedRecordJsonl` 传输配置。
    #[must_use]
    pub fn new(
        spec: auriga_platform::process::ManagedProcessSpec,
        thread_name_prefix: &'static str,
    ) -> Self {
        Self {
            pipe: StdioPipeConfig::new(spec, WireDialect::TaggedRecordJsonl, thread_name_prefix),
            event_channel_capacity: DEFAULT_EVENT_CHANNEL_CAPACITY,
            reverse_request_channel_capacity: DEFAULT_REVERSE_REQUEST_CHANNEL_CAPACITY,
        }
    }
}

/// 同步读线程对单行入站 `TaggedRecordJsonl` 帧的分类结果。
pub enum TaggedInboundFrame<E, R, C> {
    /// 无 ID 流式事件帧，投递到事件流接收端。
    Event(E),
    /// 带关联 ID 的出站控制请求响应。
    ControlResponse {
        /// 出站请求关联标识。
        id: RpcCorrelationId,
        /// 解码/风控映射后的结果或错误。
        outcome: Result<R, DriverError>,
    },
    /// 对端发起的带关联 ID 反向控制请求（如权限审批或 UI 提问），计入在途反向请求看门狗计数。
    ReverseRequest {
        /// 对端请求关联标识。
        id: RpcCorrelationId,
        /// 方言解析后的反向请求载荷。
        request: C,
    },
    /// 对端主动取消某条在途反向控制请求。
    ReverseRequestCancel {
        /// 被对端取消的请求关联标识。
        id: RpcCorrelationId,
    },
    /// 可安全忽略的帧（如方言特定心跳/无关类型）。
    Ignore,
}

impl<E: fmt::Debug, R: fmt::Debug, C: fmt::Debug> fmt::Debug for TaggedInboundFrame<E, R, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Event(_) => "Event",
            Self::ControlResponse { .. } => "ControlResponse",
            Self::ReverseRequest { .. } => "ReverseRequest",
            Self::ReverseRequestCancel { .. } => "ReverseRequestCancel",
            Self::Ignore => "Ignore",
        })
    }
}

/// 方言单帧分类结果别名。
pub type TaggedClassification<E, R, C> = Result<TaggedInboundFrame<E, R, C>, DriverError>;

/// 方言帧分类器契约（由各流式原生 L2 引擎实现）。
pub trait TaggedFrameClassifier: Send + 'static {
    /// 无 ID 事件类型。
    type Event: Send + 'static;
    /// 控制响应类型。
    type ControlResponse: Send + 'static;
    /// 反向控制请求类型。
    type ReverseRequest: Send + 'static;

    /// 在同步 `stdout` 读线程解析并分类单行 UTF-8 字节帧（不含行尾换行符）。
    ///
    /// # Errors
    ///
    /// 载荷非法或协议损坏时返回 [`DriverError`] 以触发致命关闭。
    fn classify(
        &mut self,
        frame: &[u8],
    ) -> TaggedClassification<Self::Event, Self::ControlResponse, Self::ReverseRequest>;
}

/// 原始字节帧直通分类器：将每行完整帧原样作为 `Vec<u8>` 事件投递，适用于纯事件流场景。
#[derive(Clone, Copy, Debug, Default)]
pub struct RawTaggedFrameClassifier;

impl TaggedFrameClassifier for RawTaggedFrameClassifier {
    type Event = Vec<u8>;
    type ControlResponse = ();
    type ReverseRequest = ();

    fn classify(
        &mut self,
        frame: &[u8],
    ) -> TaggedClassification<Self::Event, Self::ControlResponse, Self::ReverseRequest> {
        Ok(TaggedInboundFrame::Event(frame.to_vec()))
    }
}

/// 已计入 [`PendingPermissionRegistry`] 的在途反向控制请求许可句柄。
///
/// 在调用 [`Self::respond`] 成功原子提交或 [`Self::dismiss`] 显式放弃前，`Drop` 守卫
/// 会自动取消子令牌并从注册表归还计数，防止异步处理 task 取消或 panic 导致看门狗永久挂起。
pub struct ReverseControlPermit<C> {
    registry: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    max_frame_bytes: usize,
    id: RpcCorrelationId,
    seq: u64,
    cancellation: CancellationToken,
    guard: PendingPermissionGuard<RpcCorrelationId>,
    request: C,
}

impl<C> ReverseControlPermit<C> {
    /// 返回反向请求关联 ID。
    #[must_use]
    pub fn id(&self) -> &RpcCorrelationId {
        &self.id
    }

    /// 返回方言解析后的反向请求载荷引用。
    #[must_use]
    pub const fn request(&self) -> &C {
        &self.request
    }

    /// 拆出载荷并消费许可（用于需要转移 `C` 所有权的场景；注意请先按需读取取消令牌）。
    #[must_use]
    pub fn into_parts(self) -> (C, ReverseControlResponder) {
        let responder = ReverseControlResponder {
            registry: self.registry,
            stdin_queue: self.stdin_queue,
            conn_cancel: self.conn_cancel,
            max_frame_bytes: self.max_frame_bytes,
            id: self.id,
            seq: self.seq,
            cancellation: self.cancellation,
            guard: self.guard,
        };
        (self.request, responder)
    }

    /// 返回随对端取消通知或连接停机触发的派生取消令牌。
    #[must_use]
    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.child_token()
    }

    /// 原子提交序列化后的响应行（单行校验 + 同锁移除计数 + 写入 `stdin` 队列）。
    ///
    /// 返回 `Ok(true)` 表示在本许可仍活跃且未取消时成功写入；`Ok(false)` 表示已被对端取消、
    /// 连接关闭或写队列已满未能提交。
    ///
    /// # Errors
    ///
    /// 当 `response_line` 超过 `max_frame_bytes` 或包含裸 `\n`/`\r` 时返回 [`DriverError`]
    /// （同时清理在途槽位）。
    pub fn respond(self, response_line: Vec<u8>) -> Result<bool, DriverError> {
        let (_, responder) = self.into_parts();
        responder.respond(response_line)
    }

    /// 显式放弃回复（不写回任何帧），立即取消并归还看门狗计数。
    pub fn dismiss(self) {
        let (_, responder) = self.into_parts();
        responder.dismiss();
    }
}

/// 从 [`ReverseControlPermit`] 拆出的响应提交句柄（保留 `Drop` 守卫以防遗漏归还计数）。
pub struct ReverseControlResponder {
    registry: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    max_frame_bytes: usize,
    id: RpcCorrelationId,
    seq: u64,
    cancellation: CancellationToken,
    guard: PendingPermissionGuard<RpcCorrelationId>,
}

impl ReverseControlResponder {
    /// 返回关联请求 ID。
    #[must_use]
    pub fn id(&self) -> &RpcCorrelationId {
        &self.id
    }

    /// 返回派生取消令牌。
    #[must_use]
    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.child_token()
    }

    /// 原子校验并提交序列化后的响应行。
    ///
    /// # Errors
    ///
    /// 当 `response_line` 超过帧上限或包含裸换行符时返回 [`DriverError`]（并清理在途槽位）。
    pub fn respond(mut self, response_line: Vec<u8>) -> Result<bool, DriverError> {
        if let Err(err) = validate_outgoing_frame(&response_line, self.max_frame_bytes) {
            self.dismiss();
            return Err(err);
        }
        let committed =
            self.registry
                .complete_if_active(&self.id, self.seq, &self.cancellation, || {
                    !self.conn_cancel.is_cancelled()
                        && self.stdin_queue.push_line(response_line).is_ok()
                });
        self.guard.disarm();
        if !committed {
            self.cancellation.cancel();
        }
        Ok(committed)
    }

    /// 显式放弃回复并立即归还看门狗计数。
    pub fn dismiss(mut self) {
        self.cancellation.cancel();
        self.registry.remove_if_seq(&self.id, self.seq);
        self.guard.disarm();
    }
}

struct EventStreamHandler<Cl: TaggedFrameClassifier> {
    runtime_handle: Handle,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
    max_frame_bytes: usize,
    correlations: Arc<CorrelationTable<Cl::ControlResponse>>,
    pending_reverse_requests: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    event_tx: mpsc::Sender<Cl::Event>,
    reverse_tx: Option<mpsc::Sender<ReverseControlPermit<Cl::ReverseRequest>>>,
    classifier: Cl,
}

impl<Cl: TaggedFrameClassifier> StdioPipeHandler for EventStreamHandler<Cl> {
    fn on_frame(&mut self, frame: &[u8]) -> Result<(), DriverError> {
        match self.classifier.classify(frame)? {
            TaggedInboundFrame::Event(event) => {
                let tx = &self.event_tx;
                let cancel = &self.cancel;
                let _ = self.runtime_handle.block_on(async {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => Err(()),
                        res = tx.send(event) => res.map_err(|_| ()),
                    }
                });
            }
            TaggedInboundFrame::ControlResponse { id, outcome } => {
                let _ = self.correlations.complete(&id, outcome);
            }
            TaggedInboundFrame::ReverseRequest { id, request } => {
                let Some(tx) = &self.reverse_tx else {
                    return Ok(());
                };
                if self.cancel.is_cancelled()
                    || tx.is_closed()
                    || self.pending_reverse_requests.contains(&id)
                {
                    return Ok(());
                }
                let req_cancel = CancellationToken::new();
                let Some(seq) = self.pending_reverse_requests.try_insert(&id, &req_cancel) else {
                    return Ok(());
                };
                let guard = PendingPermissionGuard::new(
                    Arc::clone(&self.pending_reverse_requests),
                    id.clone(),
                    seq,
                    req_cancel.clone(),
                );
                let permit = ReverseControlPermit {
                    registry: Arc::clone(&self.pending_reverse_requests),
                    stdin_queue: self.stdin_queue.clone(),
                    conn_cancel: self.cancel.clone(),
                    max_frame_bytes: self.max_frame_bytes,
                    id,
                    seq,
                    cancellation: req_cancel,
                    guard,
                    request,
                };
                let cancel = &self.cancel;
                let _ = self.runtime_handle.block_on(async {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => Err(()),
                        res = tx.send(permit) => res.map_err(|_| ()),
                    }
                });
            }
            TaggedInboundFrame::ReverseRequestCancel { id } => {
                if let Some(token) = self.pending_reverse_requests.remove_by_peer_cancel(&id) {
                    token.cancel();
                }
            }
            TaggedInboundFrame::Ignore => {}
        }
        Ok(())
    }

    fn on_closed(&mut self, error: &DriverError) {
        self.pending_reverse_requests.clear_all();
        self.correlations.fail_all(error);
    }
}

/// 面向「无 ID 流式事件帧 + 带 ID 控制关联与反向审批」混合模型的传输运行时。
pub struct EventStreamTransport<R: Send + 'static> {
    runtime: StdioPipeRuntime,
    correlations: Arc<CorrelationTable<R>>,
    pending_reverse_requests: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
}

impl<R: Send + 'static> EventStreamTransport<R> {
    /// 拉起受管进程、启动三线程管道并按 `classifier` 分流事件与控制帧。
    ///
    /// 返回 `(EventStreamTransport, 无 ID 事件接收端, 反向控制许可接收端)`。
    /// 当 `config.reverse_request_channel_capacity == 0` 时，反向控制接收端立即处于关闭态且
    /// 入站反向请求不会计入看门狗计数。
    ///
    /// # Errors
    ///
    /// 子进程拉起或管道线程启动失败时自动强杀进程树并返回 [`DriverError`]。
    pub async fn spawn<Cl>(
        registry: Arc<ManagedProcessRegistry>,
        config: EventStreamConfig,
        classifier: Cl,
    ) -> Result<
        (
            Self,
            mpsc::Receiver<Cl::Event>,
            mpsc::Receiver<ReverseControlPermit<Cl::ReverseRequest>>,
        ),
        DriverError,
    >
    where
        Cl: TaggedFrameClassifier<ControlResponse = R>,
    {
        let (event_tx, event_rx) = mpsc::channel(config.event_channel_capacity.max(1));
        let (reverse_tx, reverse_rx) = if config.reverse_request_channel_capacity == 0 {
            let (tx, rx) = mpsc::channel(1);
            drop(tx);
            (None, rx)
        } else {
            let (tx, rx) = mpsc::channel(config.reverse_request_channel_capacity);
            (Some(tx), rx)
        };

        let pending_reverse_requests = Arc::new(PendingPermissionRegistry::default());
        let mut built_correlations: Option<Arc<CorrelationTable<R>>> = None;

        let runtime = StdioPipeRuntime::spawn(registry, config.pipe, |ctx| {
            let correlations = Arc::new(CorrelationTable::new(
                ctx.cancel_token().clone(),
                Arc::clone(ctx.diagnostics()),
            ));
            built_correlations = Some(Arc::clone(&correlations));
            EventStreamHandler {
                runtime_handle: ctx.runtime_handle().clone(),
                stdin_queue: ctx.stdin_queue().clone(),
                cancel: ctx.cancel_token().clone(),
                max_frame_bytes: ctx.max_frame_bytes(),
                correlations,
                pending_reverse_requests: Arc::clone(&pending_reverse_requests),
                event_tx,
                reverse_tx,
                classifier,
            }
        })
        .await?;

        let Some(correlations) = built_correlations else {
            let _ = runtime.shutdown().await;
            return Err(DriverError::ProcessSpawnFailed {
                reason: "未能初始化 EventStream 关联表".to_owned(),
            });
        };

        Ok((
            Self {
                runtime,
                correlations,
                pending_reverse_requests,
            },
            event_rx,
            reverse_rx,
        ))
    }

    /// 分配下一个单调递增的无符号整数关联键。
    #[must_use]
    pub fn next_u64_id(&self) -> u64 {
        self.correlations.next_u64_id()
    }

    /// 发送单向无关联帧（自动附加 `\n` 换行符）。
    ///
    /// # Errors
    ///
    /// 单行超限、含裸换行符或传输已关闭时返回 [`DriverError`]。
    pub fn send_frame(&self, bytes: Vec<u8>) -> Result<(), DriverError> {
        self.runtime.send_line(bytes)
    }

    /// 登记关联键并发送控制请求，返回异步等待对应 [`TaggedInboundFrame::ControlResponse`] 的句柄。
    ///
    /// # Errors
    ///
    /// 单行超限、含裸换行符、重复在途 ID 或写队列关闭时返回 [`DriverError`]。
    pub fn send_control_request(
        &self,
        id: RpcCorrelationId,
        operation: &'static str,
        bytes: Vec<u8>,
        timeout: RpcTimeout,
        on_response_sync: Option<OnCorrelationSync<R>>,
    ) -> Result<PendingCorrelation<'_, R>, DriverError> {
        validate_outgoing_frame(&bytes, self.runtime.max_frame_bytes())?;
        self.correlations
            .register_and_enqueue(id, operation, timeout, on_response_sync, || {
                self.runtime
                    .stdin_queue()
                    .push_line(bytes)
                    .map_err(|_| self.runtime.transport_error())
            })
    }

    /// 订阅当前在途反向控制请求数量变化（与 L3 `TurnIdleWatchdog` 挂起契约对接）。
    #[must_use]
    pub fn subscribe_pending_reverse_requests(&self) -> watch::Receiver<usize> {
        self.pending_reverse_requests.subscribe()
    }

    /// 返回在途反向控制请求注册表句柄。
    #[must_use]
    pub fn pending_reverse_requests(&self) -> &Arc<PendingPermissionRegistry<RpcCorrelationId>> {
        &self.pending_reverse_requests
    }

    /// 返回连接级取消令牌。
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        self.runtime.cancel_token()
    }

    /// 触发传输取消、关闭写队列并排空全部在途控制与反向请求。
    pub fn cancel(&self) {
        self.runtime.cancel_token().cancel();
        self.runtime.stdin_queue().close();
        self.fail_all_pending();
    }

    /// 返回当前锁存的传输错误或 `stderr` 诊断关闭错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.runtime.transport_error()
    }

    /// 返回受管主进程的操作系统 PID（若尚未回收）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.runtime.pid()
    }

    /// 确定性关闭通道并回收受管进程树及全部 I/O 线程。
    ///
    /// # Errors
    ///
    /// 若进程树强制回收超时或阻塞任务异常退出返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.runtime.shutdown_with(|| self.fail_all_pending()).await
    }

    fn fail_all_pending(&self) {
        self.pending_reverse_requests.clear_all();
        if self.correlations.has_pending() {
            let err = self.runtime.transport_error();
            self.correlations.fail_all(&err);
        }
    }
}

impl<R: Send + 'static> Drop for EventStreamTransport<R> {
    fn drop(&mut self) {
        self.cancel();
    }
}
