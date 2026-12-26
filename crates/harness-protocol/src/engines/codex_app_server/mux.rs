//! `codex app-server` 单连接多会话按 `threadId` 多路分流总线（Mux）。
//!
//! 负责在同一受管 `codex app-server` 守护进程连接上并发承载多个独立根会话树：
//! - 复用读线程 `OnResponseSync` 同步钩子，在 `thread/start` / `thread/resume` 响应到达瞬间
//!   零窗口将根 `thread.id` 原子登记至路由表，并在取消或失败时经 RAII 守卫确定性回滚；
//! - 在读线程观察到合法 `collabAgentToolCall`（严格校验外层 `thread_id == sender_thread_id`
//!   且拒绝自指、回指根线程及跨树抢占）时动态将 `receiverThreadIds` 归属至同一父会话句柄；
//! - 按 `threadId` 精准分流 `CodexServerNotification`、四态权限审批、多题提问卡与
//!   `serverRequest/resolved`，对未绑定来源的越权反向请求在读线程立即回写取消响应；
//! - 为每个 `CodexThreadRouteHandle` 独立维护在途人工交互挂起计数与有界通知通道，实现
//!   单会话注销/`Drop` 舱壁隔离与底层致命传输错误的全局广播。

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use super::notification::UnknownFrame;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};
use serde_json::value::RawValue;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::elicitation::{
    DriverElicitationDecision, UnknownReverseRequestNotice, UnknownReverseRequestObserver,
    sanitize_reverse_method_name,
};
use crate::engines::codex_app_server::connection::{
    CodexAppServerConnection, CodexApprovalCallback, CodexApprovalRouter,
    CodexConnectionCoreConfig, CodexInboundDispatcher, CodexNotificationObserver,
    CodexThreadEstablishedObserver, CodexUserInputCallback, CodexUserInputRouter,
    connect_codex_app_server_with_dispatcher, extract_codex_thread_id, parse_approval_params,
    send_approval_response, send_error_response, send_user_input_response,
};
use crate::engines::codex_app_server::elicitation::{
    CodexUserInputParamsWire, CodexUserInputRequest, build_codex_user_input_response_value,
    parse_codex_user_input_params,
};
use crate::engines::codex_app_server::protocol::{
    CodexApprovalDecision, CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest,
    CodexInitializeResult, CodexServerNotification, CodexThreadItem, JSONRPC_METHOD_NOT_FOUND,
    ModelListParams, ModelListResult, ReviewStartParams, ReviewStartResult, ThreadArchiveParams,
    ThreadDeleteParams, ThreadForkParams, ThreadForkResult, ThreadListParams, ThreadListResult,
    ThreadReadParams, ThreadReadResult, ThreadResumeParams, ThreadResumeResult, ThreadRevertParams,
    ThreadRevertResult, ThreadStartParams, ThreadStartResult, ThreadUnsubscribeParams,
    ThreadUnsubscribeResult, TurnInterruptParams, TurnStartParams, TurnStartResult,
    TurnSteerParams, TurnSteerResult,
};
use crate::error::{DriverError, DriverErrorHint};
use crate::transport::router::{PendingPermissionRegistry, RpcCorrelationId, StdinWriterQueue};

/// 单根会话通知通道默认容量（兼顾高频流式增量突发与内存安全边界）。
pub const DEFAULT_MUX_EVENT_CHANNEL_CAPACITY: usize = 1024;
/// 单根会话通知通道最小钳位容量。
pub const MIN_MUX_EVENT_CHANNEL_CAPACITY: usize = 16;

/// 读线程在同一次路由判定中产生的只读通知。标识只关联本次绑定，不延长路由生命周期。
pub struct CodexRoutedNotification {
    notification: CodexServerNotification,
    unknown_frame: Option<UnknownFrame>,
    confirmed: Option<Vec<String>>,
    binding: Arc<()>,
}

impl CodexRoutedNotification {
    /// 未裁剪的原生通知，含被拒绝的接收者。归属以 [`Self::confirmed_receivers`] 为准。
    #[must_use]
    pub fn notification(&self) -> &CodexServerNotification {
        &self.notification
    }

    /// 仅本次绑定显式选择且收到未知通知时可读。原始帧不含分隔符，可能包含敏感信息。
    #[must_use]
    pub fn unknown_frame(&self) -> Option<&[u8]> {
        self.unknown_frame.as_ref().map(UnknownFrame::bytes)
    }

    /// 委派按首次出现顺序返回本树确认的线程键。全拒返回空切片，非委派返回 `None`。
    #[must_use]
    pub fn confirmed_receivers(&self) -> Option<&[String]> {
        self.confirmed.as_deref()
    }
}

impl std::fmt::Debug for CodexRoutedNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodexRoutedNotification")
            .field("confirmed_count", &self.confirmed.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

/// 在释放路由锁后、入队前同步观察本次结果。回调不应阻塞读线程。
pub type CodexRoutedNotificationObserver = Arc<dyn Fn(&CodexRoutedNotification) + Send + Sync>;

/// 启动并连接共享 `codex app-server` 多路分流客户端的配置。
#[derive(Clone)]
pub struct CodexMultiplexConfig {
    /// 无 Shell 子进程启动规格（强制启用 `Piped` 标准流）。
    pub spec: ManagedProcessSpec,
    /// 短请求超时（握手、`thread/*`、`turn/start` 提交确认等）。
    pub request_timeout: Duration,
    /// 停机关闭标准输入后等待进程自然退出的优雅窗口。
    pub shutdown_grace_timeout: Duration,
    /// 超出优雅窗口后强杀整棵受管进程组的兜底超时。
    pub shutdown_force_timeout: Duration,
    /// 客户端版本号（透传至 `initialize.params.clientInfo.version`）。
    pub client_version: String,
    /// 是否请求开启实验 API（默认 `false`）。
    pub experimental_api: bool,
}

impl CodexMultiplexConfig {
    /// 创建带默认超时与安全参数的共享多路复用启动配置。
    #[must_use]
    pub fn new(mut spec: ManagedProcessSpec) -> Self {
        spec.stdin = ProcessStdio::Piped;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;
        Self {
            spec,
            request_timeout: Duration::from_secs(30),
            shutdown_grace_timeout: Duration::from_millis(500),
            shutdown_force_timeout: Duration::from_secs(3),
            client_version: env!("CARGO_PKG_VERSION").to_owned(),
            experimental_api: false,
        }
    }
}

/// 挂载单根会话订阅路由时的会话级回调与缓冲配置。
#[derive(Clone)]
pub struct CodexThreadRouteConfig {
    /// 本会话专属入站通知有界通道容量（小于 `16` 时自动钳位至 `16`）。
    pub event_channel_capacity: usize,
    /// 默认审批处理回调（当 `approval_router` 为 `None` 时使用；均未设置则立即回写 `Cancel`）。
    pub approval_handler: Option<CodexApprovalCallback>,
    /// 读线程反向审批路由选择器（优先于 `approval_handler`，在锁外执行）。
    pub approval_router: Option<CodexApprovalRouter>,
    /// 默认结构化提问处理回调（当 `user_input_router` 为 `None` 时使用；均未设置则立即回写空答案）。
    pub user_input_handler: Option<CodexUserInputCallback>,
    /// 读线程反向结构化提问路由选择器（优先于 `user_input_handler`，在锁外执行）。
    pub user_input_router: Option<CodexUserInputRouter>,
    /// 读线程同步通知观察器（在确认通知归属本会话后、写入通道前于锁外同步触发）。
    pub notification_observer: Option<CodexNotificationObserver>,
    /// 读线程根 `threadId` 原子登记完成后的同步通知观察器（在锁外同步触发）。
    pub thread_established_observer: Option<CodexThreadEstablishedObserver>,
    /// 本会话收到未知反向 `ServerRequest`（已回写 `-32601`）时的同步诊断观察器（在锁外触发）。
    pub unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
}

impl Default for CodexThreadRouteConfig {
    fn default() -> Self {
        Self {
            event_channel_capacity: DEFAULT_MUX_EVENT_CHANNEL_CAPACITY,
            approval_handler: None,
            approval_router: None,
            user_input_handler: None,
            user_input_router: None,
            notification_observer: None,
            thread_established_observer: None,
            unknown_reverse_request_observer: None,
        }
    }
}

/// 拉起受管共享 `codex app-server` 进程组、完成双阶段握手并构建多会话分流客户端。
///
/// # Errors
///
/// 子进程拉起失败、协议握手拒绝/超时或帧格式错误时自动强杀整棵进程组并返回 [`DriverError`]。
pub async fn connect_codex_multiplex_client(
    registry: Arc<ManagedProcessRegistry>,
    config: CodexMultiplexConfig,
) -> Result<CodexMultiplexClient, DriverError> {
    CodexMultiplexClient::connect(registry, config).await
}

/// 共享单 `codex app-server` 连接的多会话分流客户端（内部 `Arc` 共享，支持廉价 `Clone`）。
#[derive(Clone)]
pub struct CodexMultiplexClient {
    inner: Arc<CodexMultiplexClientInner>,
}

struct CodexMultiplexClientInner {
    conn: CodexAppServerConnection,
    core: Arc<MuxRouterCore>,
}

impl CodexMultiplexClient {
    /// 拉起受管 `codex app-server` 进程组并初始化多路分流器。
    ///
    /// # Errors
    ///
    /// 拉起失败、握手超时或对端拒绝时回收受管进程组并返回 [`DriverError`]。
    pub async fn connect(
        registry: Arc<ManagedProcessRegistry>,
        config: CodexMultiplexConfig,
    ) -> Result<Self, DriverError> {
        let core = Arc::new(MuxRouterCore::new());
        let dispatcher_core = Arc::clone(&core);
        let core_config = CodexConnectionCoreConfig {
            spec: config.spec,
            request_timeout: config.request_timeout,
            shutdown_grace_timeout: config.shutdown_grace_timeout,
            shutdown_force_timeout: config.shutdown_force_timeout,
            thread_established_observer: None,
            client_version: config.client_version,
            experimental_api: config.experimental_api,
        };

        let conn = connect_codex_app_server_with_dispatcher(
            registry,
            core_config,
            move |runtime_handle, router| MuxInboundDispatcher {
                runtime_handle,
                stdin_queue: router.stdin_queue().clone(),
                conn_cancel: router.cancel_token().clone(),
                core: dispatcher_core,
            },
        )
        .await?;

        Ok(Self {
            inner: Arc::new(CodexMultiplexClientInner { conn, core }),
        })
    }

    /// 返回底层已握手的 [`CodexAppServerConnection`] 引用（用于直接发起任意连接级一元 RPC）。
    #[must_use]
    pub fn connection(&self) -> &CodexAppServerConnection {
        &self.inner.conn
    }

    /// 返回初始化响应中保留的元信息与未知扩展字段。
    #[must_use]
    pub fn initialize_result(&self) -> &CodexInitializeResult {
        self.inner.conn.initialize_result()
    }

    /// 返回底层存活共享 `codex app-server` 受管根进程的操作系统 PID（停机回收后返回 `None`）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.inner.conn.pid()
    }

    /// 返回当前底层连接锁存的传输错误或默认通道关闭错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.inner.conn.transport_error()
    }

    /// 返回当前已登记且尚未注销的活跃根会话路由数量。
    #[must_use]
    pub fn active_route_count(&self) -> usize {
        self.inner.core.active_route_count()
    }

    /// 订阅当前活跃根会话路由数量变化（供上层平滑排空 `Draining` 代实例观察归零）。
    #[must_use]
    pub fn subscribe_active_route_count(&self) -> watch::Receiver<usize> {
        self.inner.core.subscribe_active_route_count()
    }

    /// 发起 `thread/start`，在读线程响应瞬间零窗口原子绑定根 `thread.id` 并返回专属路由句柄。
    ///
    /// # Errors
    ///
    /// 超时、RPC 报错、响应缺失有效 `thread.id` 或与既有活跃路由冲突时自动回滚并返回 [`DriverError`]。
    pub async fn thread_start(
        &self,
        params: &ThreadStartParams,
        route_config: CodexThreadRouteConfig,
    ) -> Result<
        (
            ThreadStartResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexServerNotification>,
        ),
        DriverError,
    > {
        let (slot, notification_rx) = self.inner.core.allocate_slot(route_config);
        let (result, handle) = self.start_slot(params, slot).await?;
        Ok((result, handle, notification_rx))
    }

    /// 建立新线程，观察器与有界队列接收同一份带归属判定的结果。
    ///
    /// # Errors
    ///
    /// 除 [`Self::thread_start`] 的错误外，配置旧通知观察器会在发送前返回 `InvalidPayload`。
    pub async fn thread_start_routed(
        &self,
        params: &ThreadStartParams,
        route_config: CodexThreadRouteConfig,
        observer: Option<CodexRoutedNotificationObserver>,
    ) -> Result<
        (
            ThreadStartResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexRoutedNotification>,
        ),
        DriverError,
    > {
        let (slot, rx) = self
            .inner
            .core
            .allocate_routed_slot(route_config, observer, false)?;
        let (result, handle) = self.start_slot(params, slot).await?;
        Ok((result, handle, rx))
    }

    /// 创建线程并仅为这次绑定的未知通知保留原帧。观察器与接收端共享同一结果。
    ///
    /// # Errors
    /// 错误及回滚行为同 [`Self::thread_start_routed`]。
    pub async fn thread_start_with_unknown_frames(
        &self,
        params: &ThreadStartParams,
        route_config: CodexThreadRouteConfig,
        observer: Option<CodexRoutedNotificationObserver>,
    ) -> Result<
        (
            ThreadStartResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexRoutedNotification>,
        ),
        DriverError,
    > {
        let (slot, rx) = self
            .inner
            .core
            .allocate_routed_slot(route_config, observer, true)?;
        let (result, handle) = self.start_slot(params, slot).await?;
        Ok((result, handle, rx))
    }

    fn registration(&self, slot: Arc<MuxSessionSlot>) -> RouteRegistrationGuard {
        RouteRegistrationGuard::new(
            Arc::clone(&self.inner.core),
            self.inner.conn.router().stdin_queue().clone(),
            self.inner.conn.router().cancel_token().clone(),
            slot,
        )
    }

    async fn start_slot(
        &self,
        params: &ThreadStartParams,
        slot: Arc<MuxSessionSlot>,
    ) -> Result<(ThreadStartResult, CodexThreadRouteHandle), DriverError> {
        let guard = self.registration(slot);
        let result = self
            .inner
            .conn
            .thread_start_with_hook(params, guard.hook())
            .await?;
        Ok((result, guard.finish()?))
    }

    /// 发起 `thread/resume`，在读线程响应瞬间零窗口原子绑定根 `thread.id` 并返回专属路由句柄。
    ///
    /// # Errors
    ///
    /// 当 `params.thread_id` 为空、已被另一活跃会话路由占用、超时或对端拒绝时自动回滚并返回 [`DriverError`]。
    pub async fn thread_resume(
        &self,
        params: &ThreadResumeParams,
        route_config: CodexThreadRouteConfig,
    ) -> Result<
        (
            ThreadResumeResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexServerNotification>,
        ),
        DriverError,
    > {
        self.validate_resume(params)?;
        let (slot, rx) = self.inner.core.allocate_slot(route_config);
        let (result, handle) = self.resume_slot(params, slot).await?;
        Ok((result, handle, rx))
    }

    /// 恢复线程，观察器与有界队列接收同一份带归属判定的结果。
    ///
    /// # Errors
    ///
    /// 除 [`Self::thread_resume`] 的错误外，配置旧通知观察器会在发送前返回 `InvalidPayload`。
    pub async fn thread_resume_routed(
        &self,
        params: &ThreadResumeParams,
        route_config: CodexThreadRouteConfig,
        observer: Option<CodexRoutedNotificationObserver>,
    ) -> Result<
        (
            ThreadResumeResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexRoutedNotification>,
        ),
        DriverError,
    > {
        self.validate_resume(params)?;
        let (slot, rx) = self
            .inner
            .core
            .allocate_routed_slot(route_config, observer, false)?;
        let (result, handle) = self.resume_slot(params, slot).await?;
        Ok((result, handle, rx))
    }

    /// 恢复线程并仅为新绑定的未知通知保留原帧。之前的绑定选择和积压不会继承。
    ///
    /// # Errors
    /// 错误及回滚行为同 [`Self::thread_resume_routed`]。
    pub async fn thread_resume_with_unknown_frames(
        &self,
        params: &ThreadResumeParams,
        route_config: CodexThreadRouteConfig,
        observer: Option<CodexRoutedNotificationObserver>,
    ) -> Result<
        (
            ThreadResumeResult,
            CodexThreadRouteHandle,
            mpsc::Receiver<CodexRoutedNotification>,
        ),
        DriverError,
    > {
        self.validate_resume(params)?;
        let (slot, rx) = self
            .inner
            .core
            .allocate_routed_slot(route_config, observer, true)?;
        let (result, handle) = self.resume_slot(params, slot).await?;
        Ok((result, handle, rx))
    }

    fn validate_resume(&self, params: &ThreadResumeParams) -> Result<(), DriverError> {
        let requested_id = params.thread_id.trim();
        if requested_id.is_empty() {
            return Err(DriverError::InvalidPayload {
                context: "Codex thread/resume 请求缺少非空 threadId",
            });
        }
        if self.inner.core.is_thread_bound(requested_id) {
            return Err(DriverError::InvalidPayload {
                context: "目标 Codex threadId 已存在活跃订阅路由",
            });
        }

        Ok(())
    }

    async fn resume_slot(
        &self,
        params: &ThreadResumeParams,
        slot: Arc<MuxSessionSlot>,
    ) -> Result<(ThreadResumeResult, CodexThreadRouteHandle), DriverError> {
        let guard = self.registration(slot);
        let result = self
            .inner
            .conn
            .thread_resume_with_hook(params, guard.hook())
            .await?;
        Ok((result, guard.finish()?))
    }

    /// 发起 `thread/unsubscribe` 通知共享守护进程卸载指定原生线程（遇 `-32601` 精确映射为 `CapabilityUnsupported`）。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、拒绝或超时时返回 [`DriverError`]。
    pub async fn thread_unsubscribe(
        &self,
        params: &ThreadUnsubscribeParams,
    ) -> Result<ThreadUnsubscribeResult, DriverError> {
        self.inner.conn.thread_unsubscribe(params).await
    }

    /// 发起 `turn/start` 提交新一轮输入。
    ///
    /// # Errors
    ///
    /// 帧超限、对端拒绝或提交确认超时时返回 [`DriverError`]。
    pub async fn turn_start(
        &self,
        params: &TurnStartParams,
    ) -> Result<TurnStartResult, DriverError> {
        self.inner.conn.turn_start(params).await
    }

    /// 异步发起 `turn/interrupt` 并等待确认响应。
    ///
    /// # Errors
    ///
    /// 请求失败或超时时返回 [`DriverError`]。
    pub async fn turn_interrupt(&self, params: &TurnInterruptParams) -> Result<(), DriverError> {
        self.inner.conn.turn_interrupt(params).await
    }

    /// 非阻塞投递 `turn/interrupt` 帧到写队列并立即返回。
    ///
    /// # Errors
    ///
    /// 写队列已关闭、已取消或单帧超限时返回 [`DriverError`]。
    pub fn turn_interrupt_nonblocking(
        &self,
        params: &TurnInterruptParams,
    ) -> Result<(), DriverError> {
        self.inner.conn.turn_interrupt_nonblocking(params)
    }

    /// 在活跃回合执行中发送 `turn/steer` 实时插话纠偏指令。
    ///
    /// # Errors
    ///
    /// 帧超限、`activeTurnNotSteerable` 或超时时返回 [`DriverError`]。
    pub async fn turn_steer(
        &self,
        params: &TurnSteerParams,
    ) -> Result<TurnSteerResult, DriverError> {
        self.inner.conn.turn_steer(params).await
    }

    /// 调用 `review/start` 启动内联代码审查回合。
    ///
    /// # Errors
    ///
    /// 帧超限、对端不支持/拒绝或超时时返回 [`DriverError`]。
    pub async fn review_start(
        &self,
        params: &ReviewStartParams,
    ) -> Result<ReviewStartResult, DriverError> {
        self.inner.conn.review_start(params).await
    }

    /// 发起 `thread/list` 分页列举历史线程。
    ///
    /// # Errors
    ///
    /// 请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_list(
        &self,
        params: &ThreadListParams,
    ) -> Result<ThreadListResult, DriverError> {
        self.inner.conn.thread_list(params).await
    }

    /// 发起 `thread/read` 读取指定原生线程历史快照。
    ///
    /// # Errors
    ///
    /// 请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_read(
        &self,
        params: &ThreadReadParams,
    ) -> Result<ThreadReadResult, DriverError> {
        self.inner.conn.thread_read(params).await
    }

    /// 发起 `thread/delete` 删除原生线程（`-32601` 映射为 `CapabilityUnsupported`）。
    ///
    /// # Errors
    ///
    /// 对端不支持、请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_delete(&self, params: &ThreadDeleteParams) -> Result<(), DriverError> {
        self.inner.conn.thread_delete(params).await
    }

    /// 发起 `thread/archive` 归档原生线程。
    ///
    /// # Errors
    ///
    /// 对端不支持、请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_archive(&self, params: &ThreadArchiveParams) -> Result<(), DriverError> {
        self.inner.conn.thread_archive(params).await
    }

    /// 发起 `thread/fork` 派生独立子分支线程。
    ///
    /// # Errors
    ///
    /// 对端不支持、拒绝或超时时返回 [`DriverError`]。
    pub async fn thread_fork(
        &self,
        params: &ThreadForkParams,
    ) -> Result<ThreadForkResult, DriverError> {
        self.inner.conn.thread_fork(params).await
    }

    /// 发起 `thread/revert` 逻辑回退线程历史。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、拒绝或超时时返回 [`DriverError`]。
    pub async fn thread_revert(
        &self,
        params: &ThreadRevertParams,
    ) -> Result<ThreadRevertResult, DriverError> {
        self.inner.conn.thread_revert(params).await
    }

    /// 发起 `model/list` 查询模型清单。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、拒绝或超时时返回 [`DriverError`]。
    pub async fn model_list(
        &self,
        params: &ModelListParams,
    ) -> Result<ModelListResult, DriverError> {
        self.inner.conn.model_list(params).await
    }

    /// 关闭全部活跃会话路由、排空取消所有在途反向请求，并优雅关闭/强杀回收底层受管进程组。
    ///
    /// # Errors
    ///
    /// 强制终止受管进程树失败时返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.inner
            .core
            .fail_all_routes(&DriverError::TransportClosed {
                hint: DriverErrorHint::None,
                stderr_summary: None,
            });
        self.inner.conn.shutdown().await
    }
}

/// 单根会话（含其动态派生的 `collabAgentToolCall` 子线程树）独占的路由订阅句柄。
///
/// 显式调用 [`Self::unregister`] 或 `Drop` 本句柄时，仅摘除本会话树路由并取消本会话
/// 挂起的反向请求，绝不中断同一共享连接上的其他活跃会话。
pub struct CodexThreadRouteHandle {
    core: Arc<MuxRouterCore>,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    slot: Arc<MuxSessionSlot>,
    root_thread_id: String,
}

impl CodexThreadRouteHandle {
    /// 只比较通知与句柄是否来自同一次绑定。当前存活状态另见 [`Self::is_registered`]。
    #[must_use]
    pub fn matches_notification(&self, notification: &CodexRoutedNotification) -> bool {
        Arc::ptr_eq(&self.slot.binding, &notification.binding)
    }

    /// 返回本句柄绑定的原生根 `threadId`。
    #[must_use]
    pub fn root_thread_id(&self) -> &str {
        &self.root_thread_id
    }

    /// 判断给定 `thread_id` 是否归属于本会话树（根线程或已合法绑定的子智能体线程）。
    #[must_use]
    pub fn owns_thread(&self, thread_id: &str) -> bool {
        let trimmed = thread_id.trim();
        !trimmed.is_empty() && (trimmed == self.root_thread_id || self.owns_subagent(trimmed))
    }

    /// 判断给定 `thread_id` 是否为本会话树已动态绑定的子智能体线程。
    #[must_use]
    pub fn owns_subagent(&self, thread_id: &str) -> bool {
        let trimmed = thread_id.trim();
        !trimmed.is_empty()
            && self
                .slot
                .subagent_threads
                .read()
                .is_ok_and(|set| set.contains(trimmed))
    }

    /// 返回当前已动态绑定至本会话树的全部子智能体 `threadId` 快照。
    #[must_use]
    pub fn subagent_thread_ids(&self) -> Vec<String> {
        self.slot
            .subagent_threads
            .read()
            .map_or_else(|_| Vec::new(), |set| set.iter().cloned().collect())
    }

    /// 订阅仅归属本会话树的在途未决审批与多题提问挂起计数变化（与单会话连接方法名兼容）。
    #[must_use]
    pub fn subscribe_pending_approvals(&self) -> watch::Receiver<usize> {
        self.slot.pending_interactive.subscribe()
    }

    /// 订阅仅归属本会话树的在途未决人工交互（审批 + 提问卡）计数变化。
    #[must_use]
    pub fn subscribe_pending_interactive(&self) -> watch::Receiver<usize> {
        self.slot.pending_interactive.subscribe()
    }

    /// 读取当前时刻本会话树的在途未决人工交互数量。
    #[must_use]
    pub fn pending_interactive_count(&self) -> usize {
        *self.slot.pending_interactive.subscribe().borrow()
    }

    /// 当前路由是否仍处于活跃已注册状态。
    #[must_use]
    pub fn is_registered(&self) -> bool {
        !self.slot.closed.load(Ordering::Acquire)
    }

    /// 非阻塞联合检查本路由槽位与共享底层连接是否仍处于活跃可用状态。
    #[must_use]
    pub fn is_connection_alive(&self) -> bool {
        self.is_registered() && !self.conn_cancel.is_cancelled() && !self.stdin_queue.is_closed()
    }

    /// 若本会话因底层传输断流、超 `4 MiB` 帧、畸形载荷或慢消费溢出而被动终止，返回对应 [`DriverError`]。
    #[must_use]
    pub fn transport_error(&self) -> Option<DriverError> {
        self.slot.terminal_error.get().cloned()
    }

    /// 幂等注销本会话路由：摘除根/子线程映射、关闭本会话通知发送端，并排空取消仅归属本会话的在途反向请求。
    pub fn unregister(&self) {
        self.core.unregister_slot(
            self.slot.slot_id,
            &self.stdin_queue,
            &self.conn_cancel,
            None,
        );
    }
}

impl Drop for CodexThreadRouteHandle {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn finalize_established_slot(slot: &MuxSessionSlot) -> Result<String, DriverError> {
    if slot.conflict_detected.load(Ordering::Acquire) {
        return Err(DriverError::InvalidPayload {
            context: "目标 Codex threadId 已存在活跃订阅路由",
        });
    }
    let Some(root_id) = slot.root_thread_id.get().cloned() else {
        if let Some(err) = slot.terminal_error.get().cloned() {
            return Err(err);
        }
        return Err(DriverError::InvalidPayload {
            context: "Codex thread 建立响应缺少有效 thread.id",
        });
    };
    Ok(root_id)
}

struct RouteRegistrationGuard {
    core: Arc<MuxRouterCore>,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    slot: Arc<MuxSessionSlot>,
    armed: bool,
}

impl RouteRegistrationGuard {
    fn new(
        core: Arc<MuxRouterCore>,
        stdin_queue: StdinWriterQueue,
        conn_cancel: CancellationToken,
        slot: Arc<MuxSessionSlot>,
    ) -> Self {
        Self {
            core,
            stdin_queue,
            conn_cancel,
            slot,
            armed: true,
        }
    }

    fn hook(&self) -> impl FnOnce(&str) + Send + 'static + use<> {
        let core = Arc::clone(&self.core);
        let slot = Arc::clone(&self.slot);
        move |id| core.register_established_root(&slot, id)
    }

    fn finish(mut self) -> Result<CodexThreadRouteHandle, DriverError> {
        let root_thread_id = finalize_established_slot(&self.slot)?;
        self.armed = false;
        Ok(CodexThreadRouteHandle {
            core: Arc::clone(&self.core),
            stdin_queue: self.stdin_queue.clone(),
            conn_cancel: self.conn_cancel.clone(),
            slot: Arc::clone(&self.slot),
            root_thread_id,
        })
    }
}

impl Drop for RouteRegistrationGuard {
    fn drop(&mut self) {
        if self.armed {
            self.slot.closed.store(true, Ordering::Release);
            self.core.unregister_slot(
                self.slot.slot_id,
                &self.stdin_queue,
                &self.conn_cancel,
                None,
            );
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ServerRequestCancelKind {
    Approval,
    UserInput,
}

struct InFlightServerRequest {
    slot_id: u64,
    seq: u64,
    raw_id: Box<RawValue>,
    cancel_kind: ServerRequestCancelKind,
    req_cancel: CancellationToken,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NotificationDeliveryFailure {
    Closed,
    Full,
}

// 每槽只持有一条有界队列。观察器与发送端配对，不在回调期间持锁。
enum NotificationChannel {
    Native {
        observer: Option<CodexNotificationObserver>,
        tx: Mutex<Option<mpsc::Sender<CodexServerNotification>>>,
    },
    Routed {
        preserve_unknown: bool,
        observer: Option<CodexRoutedNotificationObserver>,
        tx: Mutex<Option<mpsc::Sender<CodexRoutedNotification>>>,
    },
}

impl NotificationChannel {
    fn close(&self) {
        match self {
            Self::Native { tx, .. } => drop(tx.lock().map(|mut tx| tx.take())),
            Self::Routed { tx, .. } => drop(tx.lock().map(|mut tx| tx.take())),
        }
    }

    fn deliver(
        &self,
        mut routed: CodexRoutedNotification,
        frame: &[u8],
    ) -> Result<(), NotificationDeliveryFailure> {
        match self {
            Self::Native { observer, tx } => {
                if let Some(observe) = observer {
                    observe(routed.notification());
                }
                match Self::send(tx, routed.notification) {
                    // 旧接口允许只使用观察器并放弃接收端。
                    Err(NotificationDeliveryFailure::Closed) => Ok(()),
                    result => result,
                }
            }
            Self::Routed {
                observer,
                tx,
                preserve_unknown,
            } => {
                if *preserve_unknown {
                    routed.unknown_frame = UnknownFrame::capture(&routed.notification, frame);
                }
                if let Some(observe) = observer {
                    observe(&routed);
                }
                Self::send(tx, routed)
            }
        }
    }

    fn send<T>(
        tx: &Mutex<Option<mpsc::Sender<T>>>,
        value: T,
    ) -> Result<(), NotificationDeliveryFailure> {
        let guard = tx.lock().map_err(|_| NotificationDeliveryFailure::Closed)?;
        let sender = guard.as_ref().ok_or(NotificationDeliveryFailure::Closed)?;
        sender.try_send(value).map_err(|err| match err {
            mpsc::error::TrySendError::Closed(_) => NotificationDeliveryFailure::Closed,
            mpsc::error::TrySendError::Full(_) => NotificationDeliveryFailure::Full,
        })
    }
}

pub(crate) struct MuxSessionSlot {
    slot_id: u64,
    binding: Arc<()>,
    root_thread_id: OnceLock<String>,
    subagent_threads: RwLock<BTreeSet<String>>,
    pending_interactive: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    terminal_error: OnceLock<DriverError>,
    closed: AtomicBool,
    conflict_detected: AtomicBool,
    notifications: NotificationChannel,
    approval_handler: Option<CodexApprovalCallback>,
    approval_router: Option<CodexApprovalRouter>,
    user_input_handler: Option<CodexUserInputCallback>,
    user_input_router: Option<CodexUserInputRouter>,
    thread_established_observer: Option<CodexThreadEstablishedObserver>,
    unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
}

impl MuxSessionSlot {
    fn resolve_approval_callback(&self, meta: &CodexApprovalMeta) -> Option<CodexApprovalCallback> {
        if let Some(router_cb) = &self.approval_router {
            router_cb(meta)
        } else {
            self.approval_handler.clone()
        }
    }

    fn resolve_user_input_callback(
        &self,
        wire: &CodexUserInputParamsWire,
    ) -> Option<CodexUserInputCallback> {
        if let Some(router_cb) = &self.user_input_router {
            router_cb(wire)
        } else {
            self.user_input_handler.clone()
        }
    }
}

#[derive(Default)]
struct MuxRoutingTable {
    slots: HashMap<u64, Arc<MuxSessionSlot>>,
    thread_to_slot: HashMap<String, u64>,
    in_flight_requests: HashMap<RpcCorrelationId, InFlightServerRequest>,
    transport_closed_error: Option<DriverError>,
}

pub(crate) struct MuxRouterCore {
    next_slot_id: AtomicU64,
    table: Mutex<MuxRoutingTable>,
    active_route_count_tx: watch::Sender<usize>,
}

impl MuxRouterCore {
    pub(crate) fn new() -> Self {
        Self {
            next_slot_id: AtomicU64::new(1),
            table: Mutex::new(MuxRoutingTable::default()),
            active_route_count_tx: watch::Sender::new(0),
        }
    }

    pub(crate) fn active_route_count(&self) -> usize {
        *self.active_route_count_tx.borrow()
    }

    pub(crate) fn subscribe_active_route_count(&self) -> watch::Receiver<usize> {
        self.active_route_count_tx.subscribe()
    }

    fn sync_active_route_count(&self, count: usize) {
        self.active_route_count_tx.send_if_modified(|current| {
            if *current == count {
                false
            } else {
                *current = count;
                true
            }
        });
    }

    pub(crate) fn is_thread_bound(&self, thread_id: &str) -> bool {
        let trimmed = thread_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.table
            .lock()
            .is_ok_and(|table| table.thread_to_slot.contains_key(trimmed))
    }

    pub(crate) fn allocate_slot(
        &self,
        mut config: CodexThreadRouteConfig,
    ) -> (Arc<MuxSessionSlot>, mpsc::Receiver<CodexServerNotification>) {
        let observer = config.notification_observer.take();
        self.allocate_channel(config, |tx| NotificationChannel::Native { observer, tx })
    }

    fn allocate_routed_slot(
        &self,
        config: CodexThreadRouteConfig,
        observer: Option<CodexRoutedNotificationObserver>,
        preserve_unknown: bool,
    ) -> Result<(Arc<MuxSessionSlot>, mpsc::Receiver<CodexRoutedNotification>), DriverError> {
        if config.notification_observer.is_some() {
            return Err(DriverError::InvalidPayload {
                context: "带路由判定的 Codex 订阅不可同时设置原生通知观察器",
            });
        }
        Ok(
            self.allocate_channel(config, |tx| NotificationChannel::Routed {
                observer,
                tx,
                preserve_unknown,
            }),
        )
    }

    fn allocate_channel<T>(
        &self,
        config: CodexThreadRouteConfig,
        wrap: impl FnOnce(Mutex<Option<mpsc::Sender<T>>>) -> NotificationChannel,
    ) -> (Arc<MuxSessionSlot>, mpsc::Receiver<T>) {
        let (tx, rx) = mpsc::channel(
            config
                .event_channel_capacity
                .max(MIN_MUX_EVENT_CHANNEL_CAPACITY),
        );
        let slot = Arc::new(MuxSessionSlot {
            slot_id: self.next_slot_id.fetch_add(1, Ordering::Relaxed),
            binding: Arc::new(()),
            root_thread_id: OnceLock::new(),
            subagent_threads: RwLock::new(BTreeSet::new()),
            pending_interactive: Arc::new(PendingPermissionRegistry::default()),
            terminal_error: OnceLock::new(),
            closed: AtomicBool::new(false),
            conflict_detected: AtomicBool::new(false),
            notifications: wrap(Mutex::new(Some(tx))),
            approval_handler: config.approval_handler,
            approval_router: config.approval_router,
            user_input_handler: config.user_input_handler,
            user_input_router: config.user_input_router,
            thread_established_observer: config.thread_established_observer,
            unknown_reverse_request_observer: config.unknown_reverse_request_observer,
        });
        (slot, rx)
    }

    pub(crate) fn register_established_root(&self, slot: &Arc<MuxSessionSlot>, raw_root_id: &str) {
        let root_id = raw_root_id.trim();
        if root_id.is_empty() {
            return;
        }

        let registered = {
            let Ok(mut table) = self.table.lock() else {
                return;
            };
            if let Some(err) = &table.transport_closed_error {
                let _ = slot.terminal_error.set(err.clone());
                slot.closed.store(true, Ordering::Release);
                slot.notifications.close();
                return;
            }
            if slot.closed.load(Ordering::Acquire) {
                return;
            }
            if let Some(&existing_slot_id) = table.thread_to_slot.get(root_id)
                && existing_slot_id != slot.slot_id
            {
                slot.conflict_detected.store(true, Ordering::Release);
                return;
            }
            let _ = slot.root_thread_id.set(root_id.to_owned());
            table.slots.insert(slot.slot_id, Arc::clone(slot));
            table
                .thread_to_slot
                .insert(root_id.to_owned(), slot.slot_id);
            self.sync_active_route_count(table.slots.len());
            true
        };

        // 严格在释放路由表锁后调用外部建连观察器，杜绝同线程重入死锁。
        if registered && let Some(observer) = &slot.thread_established_observer {
            observer(root_id);
        }
    }

    pub(crate) fn unregister_slot(
        &self,
        slot_id: u64,
        stdin_queue: &StdinWriterQueue,
        conn_cancel: &CancellationToken,
        terminal_error: Option<DriverError>,
    ) {
        let (removed_slot, orphaned_requests, connection_alive) = {
            let Ok(mut table) = self.table.lock() else {
                return;
            };
            let removed_slot = table.slots.remove(&slot_id);
            table.thread_to_slot.retain(|_, owner| *owner != slot_id);
            self.sync_active_route_count(table.slots.len());

            let orphaned_ids: Vec<RpcCorrelationId> = table
                .in_flight_requests
                .iter()
                .filter(|(_, entry)| entry.slot_id == slot_id)
                .map(|(req_id, _)| req_id.clone())
                .collect();
            let mut orphaned_requests = Vec::with_capacity(orphaned_ids.len());
            for req_id in orphaned_ids {
                if let Some(entry) = table.in_flight_requests.remove(&req_id) {
                    orphaned_requests.push(entry);
                }
            }
            let connection_alive =
                table.transport_closed_error.is_none() && !conn_cancel.is_cancelled();
            (removed_slot, orphaned_requests, connection_alive)
        };

        if let Some(slot) = removed_slot {
            if let Some(err) = terminal_error {
                let _ = slot.terminal_error.set(err);
            }
            slot.closed.store(true, Ordering::Release);
            slot.pending_interactive.clear_all();
            slot.notifications.close();
        }

        for orphaned in orphaned_requests {
            orphaned.req_cancel.cancel();
            if connection_alive {
                write_fail_closed_cancel_response(
                    stdin_queue,
                    &orphaned.raw_id,
                    orphaned.cancel_kind,
                );
            }
        }
    }

    pub(crate) fn fail_all_routes(&self, error: &DriverError) {
        let (effective_error, drained_slots, drained_requests) = {
            let Ok(mut table) = self.table.lock() else {
                return;
            };
            if table.transport_closed_error.is_none() {
                table.transport_closed_error = Some(error.clone());
            }
            let effective_error = table
                .transport_closed_error
                .clone()
                .unwrap_or_else(|| error.clone());
            table.thread_to_slot.clear();
            let drained_requests: Vec<InFlightServerRequest> = table
                .in_flight_requests
                .drain()
                .map(|(_, req)| req)
                .collect();
            let drained_slots: Vec<Arc<MuxSessionSlot>> =
                table.slots.drain().map(|(_, slot)| slot).collect();
            self.sync_active_route_count(0);
            (effective_error, drained_slots, drained_requests)
        };

        for req in drained_requests {
            req.req_cancel.cancel();
        }
        for slot in drained_slots {
            let _ = slot.terminal_error.set(effective_error.clone());
            slot.closed.store(true, Ordering::Release);
            slot.pending_interactive.clear_all();
            slot.notifications.close();
        }
    }

    fn route_notification(
        &self,
        notif: CodexServerNotification,
        frame: &[u8],
        stdin_queue: &StdinWriterQueue,
        conn_cancel: &CancellationToken,
    ) {
        let (slot, routed, peer_cancelled_token) = {
            let Ok(mut table) = self.table.lock() else {
                return;
            };
            let Some(slot) = notif
                .thread_id()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .and_then(|tid| table.thread_to_slot.get(tid).copied())
                .and_then(|slot_id| table.slots.get(&slot_id).cloned())
                .filter(|slot| !slot.closed.load(Ordering::Acquire))
            else {
                return;
            };

            let peer_cancelled_token =
                if let CodexServerNotification::ServerRequestResolved { request_id, .. } = &notif {
                    let owns_request = table
                        .in_flight_requests
                        .get(request_id)
                        .is_some_and(|entry| entry.slot_id == slot.slot_id);
                    if owns_request {
                        table.in_flight_requests.remove(request_id).map(|removed| {
                            slot.pending_interactive
                                .remove_if_seq(request_id, removed.seq);
                            removed.req_cancel
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };

            let routed = CodexRoutedNotification {
                confirmed: confirm_delegation_locked(&mut table, &slot, &notif),
                notification: notif,
                unknown_frame: None,
                binding: Arc::clone(&slot.binding),
            };
            (slot, routed, peer_cancelled_token)
        };

        if let Some(token) = peer_cancelled_token {
            token.cancel();
        }

        if let Err(failure) = slot.notifications.deliver(routed, frame) {
            let reason = match failure {
                NotificationDeliveryFailure::Full => {
                    "Codex 会话通知缓冲区溢出，已隔离关闭该会话路由"
                }
                NotificationDeliveryFailure::Closed => "Codex 会话通知接收端已关闭",
            };
            self.unregister_slot(
                slot.slot_id,
                stdin_queue,
                conn_cancel,
                Some(DriverError::TransportClosed {
                    hint: DriverErrorHint::None,
                    stderr_summary: Some(reason.to_owned()),
                }),
            );
        }
    }

    fn lookup_active_slot(&self, thread_id: &str) -> Option<Arc<MuxSessionSlot>> {
        let trimmed = thread_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        let table = self.table.lock().ok()?;
        if table.transport_closed_error.is_some() {
            return None;
        }
        let slot_id = *table.thread_to_slot.get(trimmed)?;
        let slot = table.slots.get(&slot_id)?.clone();
        (!slot.closed.load(Ordering::Acquire)).then_some(slot)
    }

    fn try_register_in_flight_request(
        &self,
        slot: &Arc<MuxSessionSlot>,
        reg: InFlightRegistrationSpec<'_>,
        conn_cancel: &CancellationToken,
    ) -> Option<u64> {
        let trimmed = reg.thread_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut table = self.table.lock().ok()?;
        if table.transport_closed_error.is_some()
            || conn_cancel.is_cancelled()
            || slot.closed.load(Ordering::Acquire)
            || !table.slots.contains_key(&slot.slot_id)
            || table.thread_to_slot.get(trimmed) != Some(&slot.slot_id)
            || table.in_flight_requests.contains_key(reg.id)
        {
            return None;
        }
        let seq = slot
            .pending_interactive
            .try_insert(reg.id, reg.req_cancel)?;
        table.in_flight_requests.insert(
            reg.id.clone(),
            InFlightServerRequest {
                slot_id: slot.slot_id,
                seq,
                raw_id: reg.raw_id.to_owned(),
                cancel_kind: reg.cancel_kind,
                req_cancel: reg.req_cancel.clone(),
            },
        );
        Some(seq)
    }

    fn complete_in_flight_request(
        &self,
        slot: &MuxSessionSlot,
        id: &RpcCorrelationId,
        seq: u64,
        req_cancel: &CancellationToken,
        conn_cancel: &CancellationToken,
        write_response: impl FnOnce() -> bool,
    ) -> bool {
        let claimed = {
            let Ok(mut table) = self.table.lock() else {
                return false;
            };
            let matches = table
                .in_flight_requests
                .get(id)
                .is_some_and(|entry| entry.slot_id == slot.slot_id && entry.seq == seq);
            if !matches {
                return false;
            }
            let _ = table.in_flight_requests.remove(id);
            slot.pending_interactive.remove_if_seq(id, seq);
            !req_cancel.is_cancelled()
                && !conn_cancel.is_cancelled()
                && table.transport_closed_error.is_none()
                && !slot.closed.load(Ordering::Acquire)
        };

        claimed && write_response()
    }

    fn abort_in_flight_if_seq(&self, slot: &MuxSessionSlot, id: &RpcCorrelationId, seq: u64) {
        if let Ok(mut table) = self.table.lock() {
            let matches = table
                .in_flight_requests
                .get(id)
                .is_some_and(|entry| entry.slot_id == slot.slot_id && entry.seq == seq);
            if matches {
                let _ = table.in_flight_requests.remove(id);
            }
        }
        slot.pending_interactive.remove_if_seq(id, seq);
    }
}

fn confirm_delegation_locked(
    table: &mut MuxRoutingTable,
    slot: &MuxSessionSlot,
    notif: &CodexServerNotification,
) -> Option<Vec<String>> {
    let (CodexServerNotification::ItemStarted {
        thread_id, item, ..
    }
    | CodexServerNotification::ItemCompleted {
        thread_id, item, ..
    }) = notif
    else {
        return None;
    };
    let CodexThreadItem::CollabAgentToolCall {
        sender_thread_id,
        receiver_thread_ids,
        ..
    } = item
    else {
        return None;
    };

    let outer = thread_id.trim();
    let sender = sender_thread_id.trim();
    let mut confirmed = Vec::new();
    if outer != sender {
        return Some(confirmed);
    }
    let Some(parent_root_id) = slot.root_thread_id.get() else {
        return Some(confirmed);
    };

    let mut seen = BTreeSet::new();
    for raw_child in receiver_thread_ids {
        let child = raw_child.trim();
        if child.is_empty() || child == sender || child == parent_root_id || !seen.insert(child) {
            continue;
        }
        match table.thread_to_slot.get(child).copied() {
            None => {
                let Ok(mut set) = slot.subagent_threads.write() else {
                    continue;
                };
                set.insert(child.to_owned());
                table.thread_to_slot.insert(child.to_owned(), slot.slot_id);
            }
            Some(owner) if owner == slot.slot_id => {}
            Some(_) => continue,
        }
        confirmed.push(child.to_owned());
    }
    Some(confirmed)
}

fn write_fail_closed_cancel_response(
    stdin_queue: &StdinWriterQueue,
    raw_id: &RawValue,
    kind: ServerRequestCancelKind,
) {
    match kind {
        ServerRequestCancelKind::Approval => {
            let _ = send_approval_response(stdin_queue, raw_id, &CodexApprovalDecision::Cancel);
        }
        ServerRequestCancelKind::UserInput => {
            let cancel_val =
                build_codex_user_input_response_value(&[], &DriverElicitationDecision::Cancelled);
            let _ = send_user_input_response(stdin_queue, raw_id, &cancel_val);
        }
    }
}

#[derive(Clone, Copy)]
struct InFlightRegistrationSpec<'a> {
    thread_id: &'a str,
    id: &'a RpcCorrelationId,
    raw_id: &'a RawValue,
    cancel_kind: ServerRequestCancelKind,
    req_cancel: &'a CancellationToken,
}

struct MuxInFlightGuard {
    core: Arc<MuxRouterCore>,
    slot: Arc<MuxSessionSlot>,
    id: RpcCorrelationId,
    seq: u64,
    req_cancel: CancellationToken,
    armed: bool,
}

impl MuxInFlightGuard {
    fn new(
        core: Arc<MuxRouterCore>,
        slot: Arc<MuxSessionSlot>,
        id: RpcCorrelationId,
        seq: u64,
        req_cancel: CancellationToken,
    ) -> Self {
        Self {
            core,
            slot,
            id,
            seq,
            req_cancel,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for MuxInFlightGuard {
    fn drop(&mut self) {
        if self.armed {
            self.req_cancel.cancel();
            self.core
                .abort_in_flight_if_seq(&self.slot, &self.id, self.seq);
        }
    }
}

pub(crate) struct MuxInboundDispatcher {
    runtime_handle: Handle,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    core: Arc<MuxRouterCore>,
}

#[cfg(test)]
impl MuxInboundDispatcher {
    fn on_notification(&mut self, notif: CodexServerNotification) {
        self.on_notification_frame(notif, &[]);
    }
}

impl CodexInboundDispatcher for MuxInboundDispatcher {
    fn on_notification_frame(&mut self, notif: CodexServerNotification, frame: &[u8]) {
        self.core
            .route_notification(notif, frame, &self.stdin_queue, &self.conn_cancel);
    }

    fn on_server_request(
        &mut self,
        raw_id: Box<RawValue>,
        id: RpcCorrelationId,
        method: &str,
        params: Option<&RawValue>,
    ) {
        if method == "item/tool/requestUserInput" {
            self.handle_mux_user_input_request(raw_id, id, params);
            return;
        }
        let kind = match method {
            "item/commandExecution/requestApproval" => CodexApprovalKind::CommandExecution,
            "item/fileChange/requestApproval" => CodexApprovalKind::FileChange,
            _ => {
                send_error_response(
                    &self.stdin_queue,
                    &raw_id,
                    JSONRPC_METHOD_NOT_FOUND,
                    "method not supported by Auriga client",
                );
                if let Some(tid) = extract_codex_thread_id(params)
                    && let Some(slot) = self.core.lookup_active_slot(&tid)
                    && let Some(observer) = &slot.unknown_reverse_request_observer
                {
                    observer(UnknownReverseRequestNotice {
                        method: sanitize_reverse_method_name(method),
                        native_session_id: Some(tid),
                    });
                }
                return;
            }
        };
        self.handle_mux_approval_request(raw_id, id, kind, params);
    }

    fn on_transport_closed(&mut self, error: &DriverError) {
        self.core.fail_all_routes(error);
    }
}

impl MuxInboundDispatcher {
    fn handle_mux_approval_request(
        &self,
        raw_id: Box<RawValue>,
        id: RpcCorrelationId,
        kind: CodexApprovalKind,
        params: Option<&RawValue>,
    ) {
        let Some(parsed) = params.and_then(|raw| parse_approval_params(kind, raw)) else {
            let _ =
                send_approval_response(&self.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
            return;
        };

        let Some(slot) = self.core.lookup_active_slot(&parsed.thread_id) else {
            let _ =
                send_approval_response(&self.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
            return;
        };

        let thread_id = parsed.thread_id;
        let meta = CodexApprovalMeta {
            raw_id: raw_id.clone(),
            correlation_id: id.clone(),
            kind,
            thread_id: thread_id.clone(),
            turn_id: parsed.turn_id,
            item_id: parsed.item_id,
            reason: parsed.safe_reason,
            available_decisions: parsed.available_decisions,
        };

        // 锁外执行路由回调解析，随后重新加锁二次复核槽位仍然在册且无重复请求 ID。
        let Some(callback) = slot.resolve_approval_callback(&meta) else {
            let _ =
                send_approval_response(&self.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
            return;
        };

        let req_cancel = CancellationToken::new();
        let Some(seq) = self.core.try_register_in_flight_request(
            &slot,
            InFlightRegistrationSpec {
                thread_id: &thread_id,
                id: &id,
                raw_id: &raw_id,
                cancel_kind: ServerRequestCancelKind::Approval,
                req_cancel: &req_cancel,
            },
            &self.conn_cancel,
        ) else {
            let _ =
                send_approval_response(&self.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
            return;
        };

        let (committed_tx, response_committed) = oneshot::channel();
        let req = CodexApprovalRequest {
            meta,
            cancellation: req_cancel.child_token(),
            response_committed,
        };

        let core = Arc::clone(&self.core);
        let stdin_queue = self.stdin_queue.clone();
        let conn_cancel = self.conn_cancel.clone();
        self.runtime_handle.spawn(async move {
            let mut guard = MuxInFlightGuard::new(
                Arc::clone(&core),
                Arc::clone(&slot),
                id.clone(),
                seq,
                req_cancel.clone(),
            );
            let decision = tokio::select! {
                biased;
                () = req_cancel.cancelled() => None,
                () = conn_cancel.cancelled() => None,
                outcome = callback(req) => Some(outcome),
            };
            let committed =
                core.complete_in_flight_request(&slot, &id, seq, &req_cancel, &conn_cancel, || {
                    decision
                        .as_ref()
                        .is_some_and(|d| send_approval_response(&stdin_queue, &raw_id, d))
                });
            guard.disarm();
            if !committed {
                req_cancel.cancel();
            }
            let _ = committed_tx.send(committed);
        });
    }

    fn handle_mux_user_input_request(
        &self,
        raw_id: Box<RawValue>,
        id: RpcCorrelationId,
        params: Option<&RawValue>,
    ) {
        let Some((wire_params, questions, allow_custom_input)) =
            params.and_then(|raw| parse_codex_user_input_params(raw).ok())
        else {
            write_fail_closed_cancel_response(
                &self.stdin_queue,
                &raw_id,
                ServerRequestCancelKind::UserInput,
            );
            return;
        };

        let Some(slot) = self.core.lookup_active_slot(&wire_params.thread_id) else {
            write_fail_closed_cancel_response(
                &self.stdin_queue,
                &raw_id,
                ServerRequestCancelKind::UserInput,
            );
            return;
        };

        let Some(callback) = slot.resolve_user_input_callback(&wire_params) else {
            write_fail_closed_cancel_response(
                &self.stdin_queue,
                &raw_id,
                ServerRequestCancelKind::UserInput,
            );
            return;
        };

        let req_cancel = CancellationToken::new();
        let Some(seq) = self.core.try_register_in_flight_request(
            &slot,
            InFlightRegistrationSpec {
                thread_id: &wire_params.thread_id,
                id: &id,
                raw_id: &raw_id,
                cancel_kind: ServerRequestCancelKind::UserInput,
                req_cancel: &req_cancel,
            },
            &self.conn_cancel,
        ) else {
            write_fail_closed_cancel_response(
                &self.stdin_queue,
                &raw_id,
                ServerRequestCancelKind::UserInput,
            );
            return;
        };

        let (committed_tx, response_committed) = oneshot::channel();
        let req = CodexUserInputRequest {
            raw_id: raw_id.clone(),
            correlation_id: id.clone(),
            thread_id: wire_params.thread_id,
            turn_id: wire_params.turn_id,
            item_id: wire_params.item_id,
            questions: questions.clone(),
            allow_custom_input,
            cancellation: req_cancel.child_token(),
            response_committed,
        };

        let core = Arc::clone(&self.core);
        let stdin_queue = self.stdin_queue.clone();
        let conn_cancel = self.conn_cancel.clone();
        self.runtime_handle.spawn(async move {
            let mut guard = MuxInFlightGuard::new(
                Arc::clone(&core),
                Arc::clone(&slot),
                id.clone(),
                seq,
                req_cancel.clone(),
            );
            let decision = tokio::select! {
                biased;
                () = req_cancel.cancelled() => None,
                () = conn_cancel.cancelled() => None,
                outcome = callback(req) => Some(outcome),
            };
            let committed =
                core.complete_in_flight_request(&slot, &id, seq, &req_cancel, &conn_cancel, || {
                    decision.is_some_and(|d| {
                        let resp_val = build_codex_user_input_response_value(&questions, &d);
                        send_user_input_response(&stdin_queue, &raw_id, &resp_val)
                    })
                });
            guard.disarm();
            if !committed {
                req_cancel.cancel();
            }
            let _ = committed_tx.send(committed);
        });
    }
}

#[cfg(test)]
mod tests {
    mod routed;

    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::engines::codex_app_server::protocol::{CollabAgentTool, CollabAgentToolCallStatus};

    fn make_handle_for_test(
        core: &Arc<MuxRouterCore>,
        stdin_queue: &StdinWriterQueue,
        conn_cancel: &CancellationToken,
        root_id: &str,
        config: CodexThreadRouteConfig,
    ) -> (
        CodexThreadRouteHandle,
        mpsc::Receiver<CodexServerNotification>,
    ) {
        let (slot, rx) = core.allocate_slot(config);
        core.register_established_root(&slot, root_id);
        let bound = finalize_established_slot(&slot).expect("bound root");
        (
            CodexThreadRouteHandle {
                core: Arc::clone(core),
                stdin_queue: stdin_queue.clone(),
                conn_cancel: conn_cancel.clone(),
                slot,
                root_thread_id: bound,
            },
            rx,
        )
    }

    fn pop_n_json_lines(stdin_queue: &StdinWriterQueue, count: usize) -> Vec<serde_json::Value> {
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let line = stdin_queue.pop_blocking().expect("expected queued line");
            let text = std::str::from_utf8(&line).expect("utf8").trim();
            assert!(!text.contains("\"jsonrpc\""));
            out.push(serde_json::from_str(text).expect("valid json line"));
        }
        out
    }

    fn make_collab_notif(
        outer_thread: &str,
        sender_thread: &str,
        receivers: &[&str],
    ) -> CodexServerNotification {
        CodexServerNotification::ItemStarted {
            thread_id: outer_thread.to_owned(),
            turn_id: "turn_collab".to_owned(),
            item: CodexThreadItem::CollabAgentToolCall {
                id: "item_collab".to_owned(),
                tool: CollabAgentTool::SpawnAgent,
                status: CollabAgentToolCallStatus::InProgress,
                sender_thread_id: sender_thread.to_owned(),
                receiver_thread_ids: receivers.iter().map(|s| (*s).to_owned()).collect(),
                prompt: None,
                agents_states: BTreeMap::new(),
            },
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn cmux_003_observer_reentrancy_conflict_guard_rollback_and_collab_four_checks() {
        let core = Arc::new(MuxRouterCore::new());
        let stdin_queue = StdinWriterQueue::new(64);
        let conn_cancel = CancellationToken::new();
        let mut dispatcher = MuxInboundDispatcher {
            runtime_handle: Handle::current(),
            stdin_queue: stdin_queue.clone(),
            conn_cancel: conn_cancel.clone(),
            core: Arc::clone(&core),
        };

        // 1. 观察器在路由表锁外运行，同步重入查询 active_route_count() 绝不死锁。
        let observed_count_on_establish = Arc::new(AtomicUsize::new(0));
        let observed_count_on_notif = Arc::new(AtomicUsize::new(0));
        let core_for_est = Arc::clone(&core);
        let est_counter = Arc::clone(&observed_count_on_establish);
        let core_for_notif = Arc::clone(&core);
        let notif_counter = Arc::clone(&observed_count_on_notif);

        let cfg_a = CodexThreadRouteConfig {
            thread_established_observer: Some(Arc::new(move |_id| {
                est_counter.store(core_for_est.active_route_count(), Ordering::SeqCst);
            })),
            notification_observer: Some(Arc::new(move |_n| {
                notif_counter.store(core_for_notif.active_route_count(), Ordering::SeqCst);
            })),
            ..CodexThreadRouteConfig::default()
        };
        let (handle_a, mut rx_a) =
            make_handle_for_test(&core, &stdin_queue, &conn_cancel, "thr_a", cfg_a);
        assert_eq!(observed_count_on_establish.load(Ordering::SeqCst), 1);

        let (handle_b, mut rx_b) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_b",
            CodexThreadRouteConfig::default(),
        );
        assert_eq!(core.active_route_count(), 2);

        // 2. 冲突保护：新槽位尝试绑定已被占用的 "thr_a"，必须拒绝且绝不破坏原 handle_a。
        {
            let (dup_slot, _dup_rx) = core.allocate_slot(CodexThreadRouteConfig::default());
            let guard = RouteRegistrationGuard::new(
                Arc::clone(&core),
                stdin_queue.clone(),
                conn_cancel.clone(),
                Arc::clone(&dup_slot),
            );
            core.register_established_root(&dup_slot, "thr_a");
            assert!(matches!(
                finalize_established_slot(&dup_slot),
                Err(DriverError::InvalidPayload { .. })
            ));
            drop(guard);
        }
        assert_eq!(core.active_route_count(), 2);
        assert!(core.is_thread_bound("thr_a"));

        // 3. Future 取消安全：guard drop 在迟到响应到达前关闭槽位，迟到响应不得写入僵尸路由。
        {
            let (cancelled_slot, _rx) = core.allocate_slot(CodexThreadRouteConfig::default());
            let guard = RouteRegistrationGuard::new(
                Arc::clone(&core),
                stdin_queue.clone(),
                conn_cancel.clone(),
                Arc::clone(&cancelled_slot),
            );
            drop(guard);
            core.register_established_root(&cancelled_slot, "thr_late_cancelled");
        }
        assert!(!core.is_thread_bound("thr_late_cancelled"));
        assert_eq!(core.active_route_count(), 2);

        // 4. collabAgentToolCall 四重安全校验矩阵：
        // 合法一级 + 合法二级递归 + 同槽幂等重复声明
        dispatcher.on_notification(make_collab_notif("thr_a", "thr_a", &["sub_a1", "sub_a2"]));
        dispatcher.on_notification(make_collab_notif(
            "sub_a1",
            "sub_a1",
            &["sub_a1_1", "sub_a2"],
        ));
        assert!(handle_a.owns_subagent("sub_a1"));
        assert!(handle_a.owns_subagent("sub_a2"));
        assert!(handle_a.owns_subagent("sub_a1_1"));
        assert_eq!(observed_count_on_notif.load(Ordering::SeqCst), 2);

        // 非法 (a): 外层 threadId 与 senderThreadId 不一致
        dispatcher.on_notification(make_collab_notif("thr_a", "thr_b", &["forged_1"]));
        // 非法 (b): sender 未归属任何活跃槽位
        dispatcher.on_notification(make_collab_notif("thr_ghost", "thr_ghost", &["forged_2"]));
        // 非法 (c): 空白、自指、回指根线程
        dispatcher.on_notification(make_collab_notif(
            "sub_a1",
            "sub_a1",
            &["   ", "sub_a1", "thr_a"],
        ));
        // 非法 (d): 会话 B 企图跨树抢占已归属会话 A 的 "thr_a" 与 "sub_a1"
        dispatcher.on_notification(make_collab_notif("thr_b", "thr_b", &["thr_a", "sub_a1"]));

        assert!(!core.is_thread_bound("forged_1"));
        assert!(!core.is_thread_bound("forged_2"));
        assert!(!handle_b.owns_thread("thr_a"));
        assert!(!handle_b.owns_subagent("sub_a1"));
        assert!(handle_a.owns_subagent("sub_a1"));

        // 向 sub_a1_1 发送流式增量命中会话 A；向 forged_1 发送反向审批立即回写 cancel。
        dispatcher.on_notification(CodexServerNotification::AgentMessageDelta {
            thread_id: "sub_a1_1".to_owned(),
            turn_id: "t1".to_owned(),
            item_id: "m1".to_owned(),
            delta: "from-grandchild".to_owned(),
        });
        let raw_id = RawValue::from_string("701".to_owned()).expect("raw id");
        let raw_params = RawValue::from_string(
            r#"{"threadId":"forged_1","turnId":"t1","itemId":"i1"}"#.to_owned(),
        )
        .expect("raw params");
        dispatcher.on_server_request(
            raw_id,
            RpcCorrelationId::U64(701),
            "item/commandExecution/requestApproval",
            Some(&raw_params),
        );
        let replies = pop_n_json_lines(&stdin_queue, 1);
        assert_eq!(replies[0]["id"], 701);
        assert_eq!(replies[0]["result"]["decision"], "cancel");

        // 排空通知断言会话 A 收到合法子树事件，会话 B 仅收到自身伪造尝试通知但未夺取子线程。
        let mut a_deltas = Vec::new();
        while let Ok(notif) = rx_a.try_recv() {
            if let CodexServerNotification::AgentMessageDelta { delta, .. } = notif {
                a_deltas.push(delta);
            }
        }
        assert_eq!(a_deltas, vec!["from-grandchild".to_owned()]);
        let _ = rx_b.try_recv();

        drop(handle_a);
        drop(handle_b);
        assert_eq!(core.active_route_count(), 0);
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn cmux_004_005_isolated_counts_cross_tree_resolved_slow_consumer_and_fatal_broadcast() {
        let core = Arc::new(MuxRouterCore::new());
        let stdin_queue = StdinWriterQueue::new(64);
        let conn_cancel = CancellationToken::new();
        let mut dispatcher = MuxInboundDispatcher {
            runtime_handle: Handle::current(),
            stdin_queue: stdin_queue.clone(),
            conn_cancel: conn_cancel.clone(),
            core: Arc::clone(&core),
        };

        let (gate_a_tx, gate_a_rx) = oneshot::channel::<CodexApprovalDecision>();
        let gate_a_rx = Arc::new(tokio::sync::Mutex::new(Some(gate_a_rx)));
        let cfg_a = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |_req| {
                let rx_slot = Arc::clone(&gate_a_rx);
                Box::pin(async move {
                    let rx = rx_slot.lock().await.take();
                    if let Some(rx) = rx
                        && let Ok(d) = rx.await
                    {
                        d
                    } else {
                        CodexApprovalDecision::Cancel
                    }
                })
            })),
            user_input_handler: Some(Arc::new(|_req| {
                Box::pin(async {
                    futures_pending().await;
                    DriverElicitationDecision::Cancelled
                })
            })),
            ..CodexThreadRouteConfig::default()
        };
        let (handle_a, _rx_a) =
            make_handle_for_test(&core, &stdin_queue, &conn_cancel, "thr_a", cfg_a);

        // 会话 D 测试最小容量钳位（传入 4 -> 钳位至 16）与慢消费满队隔离熔断。
        let cfg_d = CodexThreadRouteConfig {
            event_channel_capacity: 4,
            ..CodexThreadRouteConfig::default()
        };
        let (handle_d, mut rx_d) =
            make_handle_for_test(&core, &stdin_queue, &conn_cancel, "thr_d", cfg_d);

        let watch_a = handle_a.subscribe_pending_approvals();
        let watch_d = handle_d.subscribe_pending_approvals();

        // 向会话 A 注入 1 条审批 (id=11) + 1 条提问 (id=12)
        dispatcher.on_server_request(
            RawValue::from_string("11".to_owned()).expect("id"),
            RpcCorrelationId::U64(11),
            "item/commandExecution/requestApproval",
            Some(
                RawValue::from_string(
                    r#"{"threadId":"thr_a","turnId":"u1","itemId":"it1"}"#.to_owned(),
                )
                .expect("p")
                .as_ref(),
            ),
        );
        dispatcher.on_server_request(
            RawValue::from_string("12".to_owned()).expect("id"),
            RpcCorrelationId::U64(12),
            "item/tool/requestUserInput",
            Some(
                RawValue::from_string(
                    r#"{"threadId":"thr_a","turnId":"u1","itemId":"it2","questions":[{"id":"q1","question":"Pick?"}]}"#
                        .to_owned(),
                )
                .expect("p")
                .as_ref(),
            ),
        );
        assert_eq!(*watch_a.borrow(), 2);
        assert_eq!(*watch_d.borrow(), 0);

        // 跨树伪造 serverRequest/resolved（外层 thr_d 试图取消会话 A 的 id=11）必须被拦截！
        dispatcher.on_notification(CodexServerNotification::ServerRequestResolved {
            thread_id: "thr_d".to_owned(),
            request_id: RpcCorrelationId::U64(11),
        });
        let _ = rx_d.try_recv(); // 排空刚发给 thr_d 的通知以保持队列全空测钳位
        assert_eq!(*watch_a.borrow(), 2);

        // 连续向 thr_d 发送 16 条不溢出，第 17 条触发 TrySendError::Full 隔离熔断 thr_d，thr_a 毫发无损！
        for idx in 0..16 {
            dispatcher.on_notification(CodexServerNotification::AgentMessageDelta {
                thread_id: "thr_d".to_owned(),
                turn_id: "u_d".to_owned(),
                item_id: "i_d".to_owned(),
                delta: format!("d_{idx}"),
            });
            assert!(handle_d.is_registered());
        }
        dispatcher.on_notification(CodexServerNotification::AgentMessageDelta {
            thread_id: "thr_d".to_owned(),
            turn_id: "u_d".to_owned(),
            item_id: "i_d".to_owned(),
            delta: "overflow_17".to_owned(),
        });
        assert!(!handle_d.is_registered());
        assert!(matches!(
            handle_d.transport_error(),
            Some(DriverError::TransportClosed { .. })
        ));
        assert!(handle_a.is_registered());
        assert_eq!(*watch_a.borrow(), 2);

        // 同树合法 serverRequest/resolved 取消 id=11（不向 stdin 回写），计数变为 1。
        dispatcher.on_notification(CodexServerNotification::ServerRequestResolved {
            thread_id: "thr_a".to_owned(),
            request_id: RpcCorrelationId::U64(11),
        });
        assert_eq!(*watch_a.borrow(), 1);
        let _ = gate_a_tx;

        // 单会话 handle_a 显式 unregister()：连接仍存活，为剩余挂起的提问 id=12 自动补写空答案取消回执！
        handle_a.unregister();
        assert_eq!(*watch_a.borrow(), 0);
        let replies = pop_n_json_lines(&stdin_queue, 1);
        assert_eq!(replies[0]["id"], 12);
        assert_eq!(replies[0]["result"]["answers"], serde_json::json!({}));

        // 再建两个活跃会话验证致命传输错误广播。
        let (handle_e, mut rx_e) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_e",
            CodexThreadRouteConfig::default(),
        );
        let (handle_f, mut rx_f) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_f",
            CodexThreadRouteConfig::default(),
        );
        dispatcher.on_transport_closed(&DriverError::LineTooLarge { limit: 4_194_304 });
        assert_eq!(
            handle_e.transport_error(),
            Some(DriverError::LineTooLarge { limit: 4_194_304 })
        );
        assert_eq!(
            handle_f.transport_error(),
            Some(DriverError::LineTooLarge { limit: 4_194_304 })
        );
        assert!(rx_e.recv().await.is_none());
        assert!(rx_f.recv().await.is_none());
    }

    #[tokio::test]
    async fn mux_routes_unknown_server_request_to_owning_slot_without_cross_leak() {
        let core = Arc::new(MuxRouterCore::new());
        let stdin_queue = StdinWriterQueue::new(32);
        let conn_cancel = CancellationToken::new();
        let mut dispatcher = MuxInboundDispatcher {
            runtime_handle: Handle::current(),
            stdin_queue: stdin_queue.clone(),
            conn_cancel: conn_cancel.clone(),
            core: Arc::clone(&core),
        };

        let first_notices = Arc::new(Mutex::new(Vec::new()));
        let second_notices = Arc::new(Mutex::new(Vec::new()));
        let first_observer = Arc::clone(&first_notices);
        let second_observer = Arc::clone(&second_notices);

        let (_ha, _rxa) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_unk_a",
            CodexThreadRouteConfig {
                unknown_reverse_request_observer: Some(Arc::new(move |notice| {
                    if let Ok(mut guard) = first_observer.lock() {
                        guard.push(notice);
                    }
                })),
                ..CodexThreadRouteConfig::default()
            },
        );
        let (_hb, _rxb) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_unk_b",
            CodexThreadRouteConfig {
                unknown_reverse_request_observer: Some(Arc::new(move |notice| {
                    if let Ok(mut guard) = second_observer.lock() {
                        guard.push(notice);
                    }
                })),
                ..CodexThreadRouteConfig::default()
            },
        );

        let raw_id = RawValue::from_string("91".to_owned()).expect("id");
        let params = RawValue::from_string(
            r#"{"threadId":"thr_unk_a","secret":"DO_NOT_LEAK_PAYLOAD"}"#.to_owned(),
        )
        .expect("params");
        dispatcher.on_server_request(
            raw_id,
            RpcCorrelationId::U64(91),
            "experimental/newInteraction",
            Some(params.as_ref()),
        );

        let rogue_id = RawValue::from_string("92".to_owned()).expect("id2");
        let rogue_params =
            RawValue::from_string(r#"{"threadId":"thr_rogue"}"#.to_owned()).expect("p2");
        dispatcher.on_server_request(
            rogue_id,
            RpcCorrelationId::U64(92),
            "experimental/rogueMethod",
            Some(rogue_params.as_ref()),
        );

        let replies = pop_n_json_lines(&stdin_queue, 2);
        assert_eq!(replies[0]["id"], 91);
        assert_eq!(replies[0]["error"]["code"], JSONRPC_METHOD_NOT_FOUND);
        assert_eq!(replies[1]["id"], 92);
        assert_eq!(replies[1]["error"]["code"], JSONRPC_METHOD_NOT_FOUND);

        let first_captured = first_notices.lock().expect("lock first").clone();
        let second_captured = second_notices.lock().expect("lock second").clone();
        assert_eq!(
            first_captured,
            vec![UnknownReverseRequestNotice {
                method: "experimental/newInteraction".to_owned(),
                native_session_id: Some("thr_unk_a".to_owned()),
            }]
        );
        assert!(second_captured.is_empty());
    }

    #[test]
    fn redundant_unregister_does_not_emit_spurious_active_route_change() {
        let core = Arc::new(MuxRouterCore::new());
        let stdin_queue = StdinWriterQueue::new(8);
        let conn_cancel = CancellationToken::new();
        let mut route_rx = core.subscribe_active_route_count();
        assert_eq!(*route_rx.borrow_and_update(), 0);

        let (handle, _rx) = make_handle_for_test(
            &core,
            &stdin_queue,
            &conn_cancel,
            "thr_idempotent",
            CodexThreadRouteConfig::default(),
        );
        assert!(route_rx.has_changed().expect("watch alive"));
        assert_eq!(*route_rx.borrow_and_update(), 1);

        // 首次注销使活跃路由从 1 归零，必须通知观察者。
        handle.unregister();
        assert!(route_rx.has_changed().expect("watch alive"));
        assert_eq!(*route_rx.borrow_and_update(), 0);

        // 重复幂等注销与随后 Drop、以及空表 fail_all_routes 均不得产生 0 -> 0 虚假变更事件。
        handle.unregister();
        assert!(
            !route_rx.has_changed().expect("watch alive"),
            "重复幂等 unregister 不得向空置监督器发送 0 -> 0 虚假变化"
        );
        drop(handle);
        assert!(
            !route_rx.has_changed().expect("watch alive"),
            "已注销句柄的 Drop 不得发送 0 -> 0 虚假变化"
        );
        core.fail_all_routes(&DriverError::TransportClosed {
            hint: DriverErrorHint::None,
            stderr_summary: None,
        });
        assert!(
            !route_rx.has_changed().expect("watch alive"),
            "空路由表 fail_all_routes 不得发送 0 -> 0 虚假变化"
        );
    }

    async fn futures_pending() {
        std::future::pending::<()>().await;
    }
}
