//! `codex app-server` 受管进程异步连接引擎、双阶段握手与多 `threadId` 路由调度。

use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use auriga_platform::process::{
    ManagedProcessGroup, ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio,
};
use serde::Serialize;
use serde_json::value::RawValue;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::elicitation::{
    DriverElicitationDecision, UnknownReverseRequestNotice, UnknownReverseRequestObserver,
    sanitize_reverse_method_name,
};
use crate::engines::codex_app_server::elicitation::{
    CodexUserInputParamsWire, CodexUserInputRequest, build_codex_user_input_response_value,
    parse_codex_user_input_params,
};
use crate::engines::codex_app_server::protocol::{
    ApprovalDecisionResponseBody, CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME, CodexAppServerCodec,
    CodexApprovalDecision, CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest,
    CodexClientInfo, CodexInitializeCapabilities, CodexInitializeParams, CodexInitializeResult,
    CodexServerNotification, CommandApprovalParamsWire, FileChangeApprovalParamsWire,
    IncomingCodexMessage, JSONRPC_METHOD_NOT_FOUND, MAX_CODEX_LINE_BYTES, ModelListParams,
    ModelListResult, OutgoingCodexEmptyNotification, OutgoingCodexErrorBody,
    OutgoingCodexErrorResponse, OutgoingCodexRequest, OutgoingCodexResponse, ReviewStartParams,
    ReviewStartResult, ThreadArchiveParams, ThreadDeleteParams, ThreadForkParams, ThreadForkResult,
    ThreadListParams, ThreadListResult, ThreadReadParams, ThreadReadResult, ThreadResumeParams,
    ThreadResumeResult, ThreadRevertParams, ThreadRevertResult, ThreadStartParams,
    ThreadStartResult, ThreadUnsubscribeParams, ThreadUnsubscribeResult, TurnInterruptParams,
    TurnStartParams, TurnStartResult, TurnSteerParams, TurnSteerResult, sanitize_codex_rpc_error,
    sanitize_codex_rpc_error_with_data,
};
use crate::error::DriverError;
use crate::transport::framing::read_jsonl_stream;
use crate::transport::router::{
    OnResponseSync, PendingPermissionGuard, PendingPermissionRegistry, ReaderSyncState,
    RpcCorrelationId, RpcRouter, RpcTimeout, StdinWriterQueue, WireEnvelopeCodec,
};
use crate::transport::spawner::spawn_managed_process_async;

/// 有界输入写队列容量。
const STDIN_QUEUE_CAPACITY: usize = 256;

/// 异步反向审批回调签名。
pub type CodexApprovalCallback = Arc<
    dyn Fn(CodexApprovalRequest) -> Pin<Box<dyn Future<Output = CodexApprovalDecision> + Send>>
        + Send
        + Sync,
>;

/// 读线程通知同步观察器（在将通知写入异步通道前同步调用，须迅速返回）。
pub type CodexNotificationObserver = Arc<dyn Fn(&CodexServerNotification) + Send + Sync>;

/// 读线程原生根 `threadId` 同步建连观察器。
pub type CodexThreadEstablishedObserver = Arc<dyn Fn(&str) + Send + Sync>;

/// 读线程反向审批路由选择器（返回 `None` 时立即按 `cancel` 拒绝且不挂起看门狗）。
pub type CodexApprovalRouter =
    Arc<dyn Fn(&CodexApprovalMeta) -> Option<CodexApprovalCallback> + Send + Sync>;

/// 异步反向结构化提问回调签名（`item/tool/requestUserInput`）。
pub type CodexUserInputCallback = Arc<
    dyn Fn(CodexUserInputRequest) -> Pin<Box<dyn Future<Output = DriverElicitationDecision> + Send>>
        + Send
        + Sync,
>;

/// 读线程反向结构化提问路由选择器（返回 `None` 时立即回复空答案且不挂起看门狗）。
pub type CodexUserInputRouter =
    Arc<dyn Fn(&CodexUserInputParamsWire) -> Option<CodexUserInputCallback> + Send + Sync>;

/// 启动并连接原生 `codex app-server` 受管进程的配置。
#[derive(Clone)]
pub struct CodexAppServerLaunchConfig {
    /// 无 Shell 子进程启动规格（强制启用 `Piped` 标准流）。
    pub spec: ManagedProcessSpec,
    /// 短请求超时（握手、`thread/*`、`turn/start` 提交确认）。
    pub request_timeout: Duration,
    /// 停机关闭标准输入后等待进程自然退出的优雅窗口。
    pub shutdown_grace_timeout: Duration,
    /// 超出优雅窗口后强杀整棵受管进程组的兜底超时。
    pub shutdown_force_timeout: Duration,
    /// 入站结构化通知缓冲通道容量。
    pub event_channel_capacity: usize,
    /// 默认审批处理回调（当 `approval_router` 为 `None` 时使用；均未设置则默认返回 `Cancel`）。
    pub approval_handler: Option<CodexApprovalCallback>,
    /// 读线程同步通知观察器（用于子智能体发布栅栏前置登记等原子操作）。
    pub notification_observer: Option<CodexNotificationObserver>,
    /// 读线程根线程同步建立回调（在 `thread/start` / `thread/resume` 响应到达瞬间原子绑定）。
    pub thread_established_observer: Option<CodexThreadEstablishedObserver>,
    /// 读线程反向审批路由选择器（先于任何看门狗登记执行来源归属判定）。
    pub approval_router: Option<CodexApprovalRouter>,
    /// 默认结构化提问处理回调（未设置且无路由器时立即返回空答案）。
    pub user_input_handler: Option<CodexUserInputCallback>,
    /// 读线程反向结构化提问路由选择器（先于任何看门狗登记执行线程归属判定）。
    pub user_input_router: Option<CodexUserInputRouter>,
    /// 收到未知反向 `ServerRequest`（已回写 `-32601`）的只读诊断观察器。
    pub unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
    /// 客户端版本号（透传至 `initialize.params.clientInfo.version`）。
    pub client_version: String,
    /// 是否请求开启实验 API（默认 `false`）。
    pub experimental_api: bool,
}

impl CodexAppServerLaunchConfig {
    /// 创建带默认超时与安全参数的启动配置。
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
            event_channel_capacity: 256,
            approval_handler: None,
            notification_observer: None,
            thread_established_observer: None,
            approval_router: None,
            user_input_handler: None,
            user_input_router: None,
            unknown_reverse_request_observer: None,
            client_version: env!("CARGO_PKG_VERSION").to_owned(),
            experimental_api: false,
        }
    }
}

fn decode_rpc_result<R: serde::de::DeserializeOwned>(raw: &RawValue) -> Result<R, DriverError> {
    serde_json::from_str(raw.get()).map_err(|_| DriverError::InvalidPayload {
        context: "反序列化 Codex App Server 响应结果失败",
    })
}

#[derive(serde::Deserialize)]
struct ThreadIdOnlyProbe {
    thread: ThreadIdInnerProbe,
}

#[derive(serde::Deserialize)]
struct ThreadIdInnerProbe {
    id: String,
}

/// 已完成 `initialize` + `initialized` 双阶段握手的原生 `codex app-server` 连接句柄。
pub struct CodexAppServerConnection {
    initialize_result: CodexInitializeResult,
    io: CodexConnectionIo,
}

struct CodexConnectionIo {
    request_timeout: Duration,
    shutdown_grace_timeout: Duration,
    shutdown_force_timeout: Duration,
    router: Arc<RpcRouter>,
    thread_established_observer: Option<CodexThreadEstablishedObserver>,
    state: Mutex<Option<LiveResources>>,
}

struct LiveResources {
    group: ManagedProcessGroup,
    writer_thread: JoinHandle<()>,
    stdout_thread: JoinHandle<()>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl LiveResources {
    fn terminate_and_join(self, force: Duration) -> Result<(), DriverError> {
        let mut group = self.group;
        group
            .terminate_and_wait(force)
            .map_err(|err| DriverError::ShutdownFailed {
                reason: err.to_string(),
            })?;
        let _ = self.writer_thread.join();
        let _ = self.stdout_thread.join();
        if let Some(thread) = self.stderr_thread {
            let _ = thread.join();
        }
        Ok(())
    }
}

/// 单次 `thread/start` 或 `thread/resume` 请求专属的读线程根 `threadId` 同步钩子。
pub(crate) type PerCallThreadEstablishedHook = Box<dyn FnOnce(&str) + Send>;

/// 连接层通用基础启动参数（供单会话连接与多路复用分流器共享底层进程与握手编排）。
pub(crate) struct CodexConnectionCoreConfig {
    pub spec: ManagedProcessSpec,
    pub request_timeout: Duration,
    pub shutdown_grace_timeout: Duration,
    pub shutdown_force_timeout: Duration,
    pub thread_established_observer: Option<CodexThreadEstablishedObserver>,
    pub client_version: String,
    pub experimental_api: bool,
}

/// `stdout` 同步读线程入站帧分发策略（供单会话通道与多路分流器各自实现）。
pub(crate) trait CodexInboundDispatcher: Send + 'static {
    /// 处理已解析的结构化服务端通知。
    fn on_notification(&mut self, notif: CodexServerNotification);

    /// 处理服务端发起的反向请求。
    fn on_server_request(
        &mut self,
        raw_id: Box<RawValue>,
        id: RpcCorrelationId,
        method: &str,
        params: Option<&RawValue>,
    );

    /// 当底层 `stdout` 读线程因 EOF、超限帧、畸形载荷或取消退出时触发一次。
    fn on_transport_closed(&mut self, error: &DriverError);
}

/// 拉起受管 `codex app-server` 子进程组并完成 `initialize` + `initialized` 双阶段握手。
///
/// # Errors
///
/// 拉起失败、协议握手拒绝/超时或帧格式错误时自动强杀整棵受管进程组并返回 [`DriverError`]。
pub async fn connect_codex_app_server(
    registry: Arc<ManagedProcessRegistry>,
    config: CodexAppServerLaunchConfig,
) -> Result<
    (
        CodexAppServerConnection,
        mpsc::Receiver<CodexServerNotification>,
    ),
    DriverError,
> {
    let (notification_tx, notification_rx) = mpsc::channel(config.event_channel_capacity.max(16));
    let approval_handler = config.approval_handler;
    let notification_observer = config.notification_observer;
    let approval_router = config.approval_router;
    let user_input_handler = config.user_input_handler;
    let user_input_router = config.user_input_router;
    let unknown_reverse_request_observer = config.unknown_reverse_request_observer;

    let core_config = CodexConnectionCoreConfig {
        spec: config.spec,
        request_timeout: config.request_timeout,
        shutdown_grace_timeout: config.shutdown_grace_timeout,
        shutdown_force_timeout: config.shutdown_force_timeout,
        thread_established_observer: config.thread_established_observer,
        client_version: config.client_version,
        experimental_api: config.experimental_api,
    };

    let conn = connect_codex_app_server_with_dispatcher(
        registry,
        core_config,
        move |runtime_handle, router| SingleSessionDispatcher {
            runtime_handle,
            pending_permissions: Arc::clone(router.pending_permissions()),
            stdin_queue: router.stdin_queue().clone(),
            conn_cancel: router.cancel_token().clone(),
            notification_tx,
            approval_handler,
            notification_observer,
            approval_router,
            user_input_handler,
            user_input_router,
            unknown_reverse_request_observer,
        },
    )
    .await?;
    Ok((conn, notification_rx))
}

pub(crate) async fn connect_codex_app_server_with_dispatcher<F, D>(
    registry: Arc<ManagedProcessRegistry>,
    mut config: CodexConnectionCoreConfig,
    build_dispatcher: F,
) -> Result<CodexAppServerConnection, DriverError>
where
    F: FnOnce(Handle, Arc<RpcRouter>) -> D,
    D: CodexInboundDispatcher,
{
    config.spec.stdin = ProcessStdio::Piped;
    config.spec.stdout = ProcessStdio::Piped;
    config.spec.stderr = ProcessStdio::Piped;

    let mut spawned = spawn_managed_process_async(registry, config.spec).await?;
    let Some(stdin_file) = spawned.stdin.take() else {
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(DriverError::ProcessSpawnFailed {
            reason: "未返回受管 Codex App Server 进程 stdin 写端".to_owned(),
        });
    };
    let Some(stdout_file) = spawned.stdout.take() else {
        drop(stdin_file);
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(DriverError::ProcessSpawnFailed {
            reason: "未返回受管 Codex App Server 进程 stdout 读端".to_owned(),
        });
    };
    let stderr_file = spawned.stderr.take();

    let runtime_handle = Handle::current();
    let cancel = CancellationToken::new();
    let router = Arc::new(RpcRouter::new(STDIN_QUEUE_CAPACITY, cancel));
    let dispatcher = build_dispatcher(runtime_handle, Arc::clone(&router));

    let stderr_thread = stderr_file
        .map(|f| spawn_stderr_reader_thread(f, Arc::clone(&router)))
        .transpose()?;
    let stdout_thread = spawn_stdout_reader_thread(stdout_file, Arc::clone(&router), dispatcher)?;

    let writer_thread = spawn_stdin_writer_thread(
        stdin_file,
        router.stdin_queue().clone(),
        router.cancel_token().clone(),
    )?;

    let io = CodexConnectionIo {
        request_timeout: config.request_timeout,
        shutdown_grace_timeout: config.shutdown_grace_timeout,
        shutdown_force_timeout: config.shutdown_force_timeout,
        router,
        thread_established_observer: config.thread_established_observer,
        state: Mutex::new(Some(LiveResources {
            group: spawned.group,
            writer_thread,
            stdout_thread,
            stderr_thread,
        })),
    };

    let init_params = CodexInitializeParams {
        client_info: CodexClientInfo {
            name: CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME.to_owned(),
            title: Some("Auriga".to_owned()),
            version: config.client_version,
        },
        capabilities: Some(CodexInitializeCapabilities {
            experimental_api: config.experimental_api,
            opt_out_notification_methods: None,
        }),
        extra: std::collections::BTreeMap::new(),
    };

    match io.perform_handshake(&init_params).await {
        Ok(initialize_result) => Ok(CodexAppServerConnection {
            initialize_result,
            io,
        }),
        Err(err) => {
            let _ = io.shutdown().await;
            Err(err)
        }
    }
}

impl CodexAppServerConnection {
    /// 返回初始化响应中保留的元信息与未知扩展字段。
    #[must_use]
    pub const fn initialize_result(&self) -> &CodexInitializeResult {
        &self.initialize_result
    }

    /// 返回当前存活受管 `codex app-server` 根子进程的操作系统 PID（停机回收后返回 `None`）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.io
            .state
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|live| live.group.pid()))
    }

    /// 订阅当前在途合法反向权限审批数量变化（供看门狗挂起/有限超时同步）。
    #[must_use]
    pub fn subscribe_pending_approvals(&self) -> watch::Receiver<usize> {
        self.io.router.subscribe_pending_permissions()
    }

    /// 返回当前锁存的传输或分帧错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.io.router.transport_error()
    }

    pub(crate) fn router(&self) -> &Arc<RpcRouter> {
        &self.io.router
    }

    /// 发起 `thread/start` 并通过读线程钩子在响应瞬间原子绑定原生根 `threadId`。
    ///
    /// # Errors
    ///
    /// 超时、能力不支持或传输故障时返回 [`DriverError`]。
    pub async fn thread_start(
        &self,
        params: &ThreadStartParams,
    ) -> Result<ThreadStartResult, DriverError> {
        self.io
            .call_thread_establish("thread/start", params, None, None)
            .await
    }

    pub(crate) async fn thread_start_with_hook<F>(
        &self,
        params: &ThreadStartParams,
        per_call_hook: F,
    ) -> Result<ThreadStartResult, DriverError>
    where
        F: FnOnce(&str) + Send + 'static,
    {
        self.io
            .call_thread_establish("thread/start", params, None, Some(Box::new(per_call_hook)))
            .await
    }

    /// 发起 `thread/resume` 并通过读线程钩子在响应瞬间原子绑定原生根 `threadId`。
    ///
    /// # Errors
    ///
    /// 超时、能力不支持或传输故障时返回 [`DriverError`]。
    pub async fn thread_resume(
        &self,
        params: &ThreadResumeParams,
    ) -> Result<ThreadResumeResult, DriverError> {
        self.io
            .call_thread_establish("thread/resume", params, None, None)
            .await
    }

    pub(crate) async fn thread_resume_with_hook<F>(
        &self,
        params: &ThreadResumeParams,
        per_call_hook: F,
    ) -> Result<ThreadResumeResult, DriverError>
    where
        F: FnOnce(&str) + Send + 'static,
    {
        let fallback_id = params.thread_id.trim().to_owned();
        self.io
            .call_thread_establish(
                "thread/resume",
                params,
                Some(fallback_id),
                Some(Box::new(per_call_hook)),
            )
            .await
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
        let raw = self
            .io
            .call_rpc(
                "thread/list",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 发起 `thread/read`（通常设置 `include_turns: Some(true)` 执行无流式重放同步预览）。
    ///
    /// # Errors
    ///
    /// 请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_read(
        &self,
        params: &ThreadReadParams,
    ) -> Result<ThreadReadResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "thread/read",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 发起 `thread/delete`（对端返回 `-32601` 时映射为 [`DriverError::CapabilityUnsupported`]）。
    ///
    /// # Errors
    ///
    /// 对端不支持、请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_delete(&self, params: &ThreadDeleteParams) -> Result<(), DriverError> {
        let _ = self
            .io
            .call_rpc(
                "thread/delete",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        Ok(())
    }

    /// 发起 `thread/archive`（当 `thread/delete` 返回 `-32601` 时降级调用）。
    ///
    /// # Errors
    ///
    /// 对端不支持、请求失败或超时时返回 [`DriverError`]。
    pub async fn thread_archive(&self, params: &ThreadArchiveParams) -> Result<(), DriverError> {
        let _ = self
            .io
            .call_rpc(
                "thread/archive",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        Ok(())
    }

    /// 发起 `thread/unsubscribe` 卸载当前连接对指定原生线程的订阅（遇 `-32601` 精确映射为 [`DriverError::CapabilityUnsupported`]）。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、拒绝、载荷无效或超时时返回 [`DriverError`]。
    pub async fn thread_unsubscribe(
        &self,
        params: &ThreadUnsubscribeParams,
    ) -> Result<ThreadUnsubscribeResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "thread/unsubscribe",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 发起 `model/list` 查询当前受管实例支持的模型清单（遇 `-32601` 精确映射 `CapabilityUnsupported`）。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、请求失败或超时时返回 [`DriverError`]。
    pub async fn model_list(
        &self,
        params: &ModelListParams,
    ) -> Result<ModelListResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "model/list",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 发起 `turn/start` 提交新一轮输入（受短请求超时约束，立即返回 `inProgress` 回合句柄）。
    ///
    /// # Errors
    ///
    /// 帧超限、对端拒绝或提交确认超时时返回 [`DriverError`]。
    pub async fn turn_start(
        &self,
        params: &TurnStartParams,
    ) -> Result<TurnStartResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "turn/start",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 异步发起 `turn/interrupt` 并等待对端确认响应。
    ///
    /// # Errors
    ///
    /// 请求失败或超时时返回 [`DriverError`]。
    pub async fn turn_interrupt(&self, params: &TurnInterruptParams) -> Result<(), DriverError> {
        let _ = self
            .io
            .call_rpc(
                "turn/interrupt",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        Ok(())
    }

    /// 非阻塞投递 `turn/interrupt` 帧到写队列并立即返回（不等待对端回执，供两阶段软取消使用）。
    ///
    /// # Errors
    ///
    /// 当发送队列已关闭、已取消或单帧超限时返回 [`DriverError`]。
    pub fn turn_interrupt_nonblocking(
        &self,
        params: &TurnInterruptParams,
    ) -> Result<(), DriverError> {
        self.io
            .send_fire_and_forget_request("turn/interrupt", params)
    }

    /// 在活跃回合执行中发送 `turn/steer` 实时插话纠偏指令并等待确认。
    ///
    /// # Errors
    ///
    /// 当帧超限、活跃回合不可插话（`activeTurnNotSteerable`）或请求超时时返回 [`DriverError`]。
    pub async fn turn_steer(
        &self,
        params: &TurnSteerParams,
    ) -> Result<TurnSteerResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "turn/steer",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 调用 `thread/fork` 从指定原生线程派生独立子分支线程。
    ///
    /// # Errors
    ///
    /// 对端不支持（`-32601`）、拒绝或超时时返回 [`DriverError`]。
    pub async fn thread_fork(
        &self,
        params: &ThreadForkParams,
    ) -> Result<ThreadForkResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "thread/fork",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 调用 `thread/revert` 回退原生线程历史（仅逻辑回退，遇 `-32601` 严禁降级 `thread/rollback`）。
    ///
    /// # Errors
    ///
    /// 对端不支持 `thread/revert`（`-32601`）、拒绝或超时时返回 [`DriverError`]。
    pub async fn thread_revert(
        &self,
        params: &ThreadRevertParams,
    ) -> Result<ThreadRevertResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "thread/revert",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 调用 `review/start` 在原线程内联启动代码审查回合。
    ///
    /// # Errors
    ///
    /// 帧超限、对端不支持/拒绝或超时时返回 [`DriverError`]。
    pub async fn review_start(
        &self,
        params: &ReviewStartParams,
    ) -> Result<ReviewStartResult, DriverError> {
        let raw = self
            .io
            .call_rpc(
                "review/start",
                params,
                RpcTimeout::Bounded(self.io.request_timeout),
                None,
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 优雅关闭标准输入并等待进程退出；超期则强杀整棵受管进程组并回收所有 I/O 线程。
    ///
    /// # Errors
    ///
    /// 强制终止进程树失败时返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.io.shutdown().await
    }
}

impl CodexConnectionIo {
    async fn perform_handshake(
        &self,
        params: &CodexInitializeParams,
    ) -> Result<CodexInitializeResult, DriverError> {
        let raw = self
            .call_rpc(
                "initialize",
                params,
                RpcTimeout::Bounded(self.request_timeout),
                None,
            )
            .await?;
        let init_result: CodexInitializeResult = decode_rpc_result(&raw)?;
        self.send_empty_notification("initialized")?;
        Ok(init_result)
    }

    async fn call_thread_establish<P, R>(
        &self,
        method: &'static str,
        params: &P,
        fallback_thread_id: Option<String>,
        per_call_hook: Option<PerCallThreadEstablishedHook>,
    ) -> Result<R, DriverError>
    where
        P: Serialize + Sync,
        R: serde::de::DeserializeOwned,
    {
        let observer = self.thread_established_observer.clone();
        let sync_hook: OnResponseSync = Box::new(move |raw, state| {
            state.after_session_established = true;
            let parsed_id = serde_json::from_str::<ThreadIdOnlyProbe>(raw.get())
                .ok()
                .map(|probe| probe.thread.id.trim().to_owned())
                .filter(|id| !id.is_empty())
                .or_else(|| fallback_thread_id.filter(|id| !id.is_empty()));
            if let Some(id) = parsed_id {
                if let Some(hook) = per_call_hook {
                    hook(&id);
                }
                if let Some(cb) = observer {
                    cb(&id);
                }
            }
        });
        let raw = self
            .call_rpc(
                method,
                params,
                RpcTimeout::Bounded(self.request_timeout),
                Some(sync_hook),
            )
            .await?;
        decode_rpc_result(&raw)
    }

    fn send_empty_notification(&self, method: &'static str) -> Result<(), DriverError> {
        let msg = OutgoingCodexEmptyNotification { method };
        let bytes = serde_json::to_vec(&msg).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 Codex 通知失败",
        })?;
        if bytes.len() > MAX_CODEX_LINE_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_CODEX_LINE_BYTES,
            });
        }
        self.router
            .stdin_queue()
            .push_line(bytes)
            .map_err(|_| self.router.transport_error())
    }

    fn send_fire_and_forget_request<P: Serialize>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<(), DriverError> {
        if self.router.cancel_token().is_cancelled() {
            return Err(self.router.transport_error());
        }
        let id = self.router.next_u64_id();
        let msg = OutgoingCodexRequest { id, method, params };
        let bytes = serde_json::to_vec(&msg).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 Codex 非阻塞请求失败",
        })?;
        if bytes.len() > MAX_CODEX_LINE_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_CODEX_LINE_BYTES,
            });
        }
        self.router
            .stdin_queue()
            .push_line(bytes)
            .map_err(|_| self.router.transport_error())
    }

    async fn call_rpc<P: Serialize + Sync>(
        &self,
        method: &'static str,
        params: &P,
        timeout: RpcTimeout,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<Box<RawValue>, DriverError> {
        let id = self.router.next_u64_id();
        let msg = OutgoingCodexRequest { id, method, params };
        let bytes = serde_json::to_vec(&msg).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 Codex 请求失败",
        })?;
        let pending = self.router.enqueue_rpc(
            RpcCorrelationId::U64(id),
            method,
            bytes,
            timeout,
            on_response_sync,
        )?;
        pending.wait().await
    }

    async fn shutdown(&self) -> Result<(), DriverError> {
        self.router.cancel_token().cancel();
        self.router.stdin_queue().close();
        self.router.fail_pending();

        let resources = {
            let Ok(mut guard) = self.state.lock() else {
                return Ok(());
            };
            guard.take()
        };
        let Some(mut resources) = resources else {
            return Ok(());
        };

        let grace = self.shutdown_grace_timeout;
        let force = self.shutdown_force_timeout;
        tokio::task::spawn_blocking(move || {
            let start = std::time::Instant::now();
            while start.elapsed() < grace {
                if let Ok(Some(_)) = resources.group.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            resources.terminate_and_join(force)
        })
        .await
        .map_err(|err| DriverError::ShutdownFailed {
            reason: err.to_string(),
        })?
    }
}

impl Drop for CodexConnectionIo {
    fn drop(&mut self) {
        self.router.cancel_token().cancel();
        self.router.stdin_queue().close();
        self.router.fail_pending();
        if let Ok(mut guard) = self.state.lock()
            && let Some(resources) = guard.take()
        {
            let _ = resources.terminate_and_join(self.shutdown_force_timeout);
        }
    }
}

struct SingleSessionDispatcher {
    runtime_handle: Handle,
    pending_permissions: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    stdin_queue: StdinWriterQueue,
    conn_cancel: CancellationToken,
    notification_tx: mpsc::Sender<CodexServerNotification>,
    approval_handler: Option<CodexApprovalCallback>,
    notification_observer: Option<CodexNotificationObserver>,
    approval_router: Option<CodexApprovalRouter>,
    user_input_handler: Option<CodexUserInputCallback>,
    user_input_router: Option<CodexUserInputRouter>,
    unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
}

impl CodexInboundDispatcher for SingleSessionDispatcher {
    fn on_notification(&mut self, notif: CodexServerNotification) {
        if let CodexServerNotification::ServerRequestResolved { request_id, .. } = &notif
            && let Some(token) = self.pending_permissions.remove_by_peer_cancel(request_id)
        {
            token.cancel();
        }
        if let Some(observer) = &self.notification_observer {
            observer(&notif);
        }
        if self.notification_tx.blocking_send(notif).is_err() {
            // 接收端已关闭时不阻塞读线程继续服务或回收。
        }
    }

    fn on_server_request(
        &mut self,
        raw_id: Box<RawValue>,
        id: RpcCorrelationId,
        method: &str,
        params: Option<&RawValue>,
    ) {
        handle_single_session_server_request(raw_id, id, method, params, self);
    }

    fn on_transport_closed(&mut self, _error: &DriverError) {}
}

fn spawn_stdin_writer_thread(
    mut stdin_file: File,
    queue: StdinWriterQueue,
    cancel: CancellationToken,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("auriga-codex-stdin".to_owned())
        .spawn(move || {
            while let Some(line) = queue.pop_blocking() {
                if cancel.is_cancelled() {
                    break;
                }
                if stdin_file.write_all(&line).is_err() || stdin_file.flush().is_err() {
                    break;
                }
            }
            drop(stdin_file);
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("创建 Codex App Server stdin 写线程失败：{err}"),
        })
}

fn spawn_stderr_reader_thread(
    mut stderr_file: File,
    router: Arc<RpcRouter>,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("auriga-codex-stderr".to_owned())
        .spawn(move || {
            let mut buf = [0_u8; 4096];
            loop {
                match stderr_file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => router.push_stderr_chunk(&buf[..n]),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            router.mark_stderr_done();
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("创建 Codex App Server stderr 读线程失败：{err}"),
        })
}

fn spawn_stdout_reader_thread<D: CodexInboundDispatcher>(
    mut stdout_file: File,
    router: Arc<RpcRouter>,
    mut dispatcher: D,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("auriga-codex-stdout".to_owned())
        .spawn(move || {
            let cancel = router.cancel_token().clone();
            let mut sync_state = ReaderSyncState::default();
            let outcome = read_jsonl_stream(
                &mut stdout_file,
                &cancel,
                CodexAppServerCodec::ALLOW_BLANK_LINES,
                |frame| {
                    let msg = CodexAppServerCodec::parse_line(frame)?;
                    dispatch_incoming_message(msg, &router, &mut sync_state, &mut dispatcher)
                },
            );
            if let Err(err) = outcome {
                router.set_fatal_error(err);
                cancel.cancel();
            }
            router.wait_stderr_drained();
            router.stdin_queue().close();
            router.fail_pending();
            let closed_err = router.transport_error();
            dispatcher.on_transport_closed(&closed_err);
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("创建 Codex App Server stdout 读线程失败：{err}"),
        })
}

fn dispatch_incoming_message<D: CodexInboundDispatcher>(
    msg: IncomingCodexMessage,
    router: &RpcRouter,
    sync_state: &mut ReaderSyncState,
    dispatcher: &mut D,
) -> Result<(), DriverError> {
    match msg {
        IncomingCodexMessage::Response { id, result } => {
            router.complete_response(&id, Ok(result), Some(sync_state), |code, msg, op| {
                sanitize_codex_rpc_error(code, &msg, op)
            });
            Ok(())
        }
        IncomingCodexMessage::ErrorResponse { id, error } => {
            let error_data = error.data;
            router.complete_response(
                &id,
                Err((error.code, error.message, "codex_rpc")),
                Some(sync_state),
                move |code, msg, op| {
                    sanitize_codex_rpc_error_with_data(code, &msg, error_data.as_deref(), op)
                },
            );
            Ok(())
        }
        IncomingCodexMessage::Notification { method, params } => {
            let notif = CodexServerNotification::parse(&method, params.as_deref())?;
            dispatcher.on_notification(notif);
            Ok(())
        }
        IncomingCodexMessage::ServerRequest {
            raw_id,
            id,
            method,
            params,
        } => {
            dispatcher.on_server_request(raw_id, id, &method, params.as_deref());
            Ok(())
        }
    }
}

pub(crate) struct ParsedApprovalParams {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    pub safe_reason: Option<String>,
    pub available_decisions: Option<Vec<Box<RawValue>>>,
}

fn normalize_available_decisions(raw: Option<Vec<Box<RawValue>>>) -> Option<Vec<Box<RawValue>>> {
    raw.filter(|items| !items.is_empty())
}

pub(crate) fn parse_approval_params(
    kind: CodexApprovalKind,
    raw_params: &RawValue,
) -> Option<ParsedApprovalParams> {
    match kind {
        CodexApprovalKind::CommandExecution => {
            serde_json::from_str::<CommandApprovalParamsWire>(raw_params.get())
                .ok()
                .map(|p| ParsedApprovalParams {
                    thread_id: p.thread_id,
                    turn_id: p.turn_id,
                    item_id: p.item_id,
                    safe_reason: p.reason.map(|_| "命令执行权限审批".to_owned()),
                    available_decisions: normalize_available_decisions(p.available_decisions),
                })
        }
        CodexApprovalKind::FileChange => {
            serde_json::from_str::<FileChangeApprovalParamsWire>(raw_params.get())
                .ok()
                .map(|p| ParsedApprovalParams {
                    thread_id: p.thread_id,
                    turn_id: p.turn_id,
                    item_id: p.item_id,
                    safe_reason: p.reason.map(|_| "文件修改权限审批".to_owned()),
                    available_decisions: normalize_available_decisions(p.available_decisions),
                })
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexThreadIdProbe<'a> {
    #[serde(borrow, default)]
    thread_id: Option<&'a str>,
}

pub(crate) fn extract_codex_thread_id(params: Option<&RawValue>) -> Option<String> {
    let raw = params?;
    let parsed: CodexThreadIdProbe<'_> = serde_json::from_str(raw.get()).ok()?;
    parsed
        .thread_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn handle_single_session_server_request(
    raw_id: Box<RawValue>,
    id: RpcCorrelationId,
    method: &str,
    params: Option<&RawValue>,
    ctx: &SingleSessionDispatcher,
) {
    if method == "item/tool/requestUserInput" {
        handle_single_session_user_input_request(raw_id, id, params, ctx);
        return;
    }
    let kind = match method {
        "item/commandExecution/requestApproval" => CodexApprovalKind::CommandExecution,
        "item/fileChange/requestApproval" => CodexApprovalKind::FileChange,
        _ => {
            send_error_response(
                &ctx.stdin_queue,
                &raw_id,
                JSONRPC_METHOD_NOT_FOUND,
                "method not supported by Auriga client",
            );
            if let Some(observer) = &ctx.unknown_reverse_request_observer {
                observer(UnknownReverseRequestNotice {
                    method: sanitize_reverse_method_name(method),
                    native_session_id: extract_codex_thread_id(params),
                });
            }
            return;
        }
    };

    let Some(parsed) = params.and_then(|raw| parse_approval_params(kind, raw)) else {
        send_approval_response(&ctx.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
        return;
    };

    let meta = CodexApprovalMeta {
        raw_id: raw_id.clone(),
        correlation_id: id.clone(),
        kind,
        thread_id: parsed.thread_id,
        turn_id: parsed.turn_id,
        item_id: parsed.item_id,
        reason: parsed.safe_reason,
        available_decisions: parsed.available_decisions,
    };

    let callback = if let Some(router_cb) = &ctx.approval_router {
        router_cb(&meta)
    } else {
        ctx.approval_handler.clone()
    };

    let Some(callback) = callback else {
        // 未绑定来源或无审批处理程序时立即直接回传 cancel，严禁登记进 PendingPermissionRegistry 污染看门狗。
        send_approval_response(&ctx.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
        return;
    };

    let req_cancel = CancellationToken::new();
    let Some(seq) = ctx.pending_permissions.try_insert(&id, &req_cancel) else {
        // 相同 requestId 在途重复到达时拒绝并保持既有槽位完整。
        send_approval_response(&ctx.stdin_queue, &raw_id, &CodexApprovalDecision::Cancel);
        return;
    };

    let (committed_tx, response_committed) = oneshot::channel();
    let req = CodexApprovalRequest {
        meta,
        cancellation: req_cancel.child_token(),
        response_committed,
    };

    let pending_permissions = Arc::clone(&ctx.pending_permissions);
    let stdin_queue = ctx.stdin_queue.clone();
    let conn_cancel = ctx.conn_cancel.clone();
    ctx.runtime_handle.spawn(async move {
        let mut guard = PendingPermissionGuard::new(
            Arc::clone(&pending_permissions),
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
        let committed = pending_permissions.complete_if_active(&id, seq, &req_cancel, || {
            !conn_cancel.is_cancelled()
                && decision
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

fn handle_single_session_user_input_request(
    raw_id: Box<RawValue>,
    id: RpcCorrelationId,
    params: Option<&RawValue>,
    ctx: &SingleSessionDispatcher,
) {
    let Some((wire_params, questions, allow_custom_input)) =
        params.and_then(|raw| parse_codex_user_input_params(raw).ok())
    else {
        let cancel_val =
            build_codex_user_input_response_value(&[], &DriverElicitationDecision::Cancelled);
        let _ = send_user_input_response(&ctx.stdin_queue, &raw_id, &cancel_val);
        return;
    };

    let callback = if let Some(router_cb) = &ctx.user_input_router {
        router_cb(&wire_params)
    } else {
        ctx.user_input_handler.clone()
    };

    let Some(callback) = callback else {
        // 未绑定来源或无结构化提问处理器时立即直接回传空答案，严禁登记进 PendingPermissionRegistry 污染看门狗。
        let cancel_val =
            build_codex_user_input_response_value(&[], &DriverElicitationDecision::Cancelled);
        let _ = send_user_input_response(&ctx.stdin_queue, &raw_id, &cancel_val);
        return;
    };

    let req_cancel = CancellationToken::new();
    let Some(seq) = ctx.pending_permissions.try_insert(&id, &req_cancel) else {
        let cancel_val =
            build_codex_user_input_response_value(&[], &DriverElicitationDecision::Cancelled);
        let _ = send_user_input_response(&ctx.stdin_queue, &raw_id, &cancel_val);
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

    let pending_permissions = Arc::clone(&ctx.pending_permissions);
    let stdin_queue = ctx.stdin_queue.clone();
    let conn_cancel = ctx.conn_cancel.clone();
    ctx.runtime_handle.spawn(async move {
        let mut guard = PendingPermissionGuard::new(
            Arc::clone(&pending_permissions),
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
        let committed = pending_permissions.complete_if_active(&id, seq, &req_cancel, || {
            !conn_cancel.is_cancelled()
                && decision.is_some_and(|d| {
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

pub(crate) fn send_user_input_response(
    stdin_queue: &StdinWriterQueue,
    raw_id: &RawValue,
    result_val: &serde_json::Value,
) -> bool {
    let payload = OutgoingCodexResponse {
        id: raw_id,
        result: result_val,
    };
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return false;
    };
    if bytes.len() > MAX_CODEX_LINE_BYTES {
        return false;
    }
    stdin_queue.push_line(bytes).is_ok()
}

pub(crate) fn send_approval_response(
    stdin_queue: &StdinWriterQueue,
    raw_id: &RawValue,
    decision: &CodexApprovalDecision,
) -> bool {
    let payload = OutgoingCodexResponse {
        id: raw_id,
        result: ApprovalDecisionResponseBody { decision },
    };
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return false;
    };
    if bytes.len() > MAX_CODEX_LINE_BYTES || bytes.contains(&b'\n') || bytes.contains(&b'\r') {
        return false;
    }
    stdin_queue.push_line(bytes).is_ok()
}

pub(crate) fn send_error_response(
    stdin_queue: &StdinWriterQueue,
    raw_id: &RawValue,
    code: i64,
    message: &str,
) {
    let payload = OutgoingCodexErrorResponse {
        id: raw_id,
        error: OutgoingCodexErrorBody { code, message },
    };
    if let Ok(bytes) = serde_json::to_vec(&payload)
        && bytes.len() <= MAX_CODEX_LINE_BYTES
    {
        let _ = stdin_queue.push_line(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::codex_app_server::protocol::{
        CodexSandboxPolicy, CodexThread, CodexThreadItem, CodexTurnStatus, CollabAgentStatus,
        CollabAgentTool, parse_incoming_codex_message,
    };
    use crate::error::DriverErrorHint;
    use crate::transport::framing::JsonlFrameReader;

    #[test]
    fn headerless_codec_allows_blank_and_omitted_jsonrpc_and_rejects_bad_version() {
        const {
            assert!(CodexAppServerCodec::ALLOW_BLANK_LINES);
        }
        let msg = CodexAppServerCodec::parse_line(b"{\"id\":1,\"result\":{\"ok\":true}}")
            .expect("headerless response");
        assert!(matches!(
            msg,
            IncomingCodexMessage::Response {
                id: RpcCorrelationId::U64(1),
                ..
            }
        ));

        let with_v2 =
            CodexAppServerCodec::parse_line(b"{\"jsonrpc\":\"2.0\",\"method\":\"turn/started\"}")
                .expect("explicit 2.0");
        assert!(matches!(with_v2, IncomingCodexMessage::Notification { .. }));

        let bad_ver =
            CodexAppServerCodec::parse_line(b"{\"jsonrpc\":\"1.0\",\"id\":1,\"result\":{}}")
                .expect_err("must reject 1.0");
        assert!(matches!(bad_ver, DriverError::InvalidPayload { .. }));

        let req_json = serde_json::to_string(&OutgoingCodexRequest {
            id: 7,
            method: "thread/start",
            params: &ThreadStartParams::default(),
        })
        .expect("serialize request");
        assert!(!req_json.contains("\"jsonrpc\""));

        let init_notif = serde_json::to_string(&OutgoingCodexEmptyNotification {
            method: "initialized",
        })
        .expect("serialize initialized");
        assert_eq!(init_notif, "{\"method\":\"initialized\"}");
    }

    #[test]
    fn strict_lf_and_4mib_limit_preserve_unicode_separators() {
        let mut reader = JsonlFrameReader::with_limit(256, CodexAppServerCodec::ALLOW_BLANK_LINES);
        let mut frames = Vec::new();
        let line = "\n   \r\n{\"method\":\"item/agentMessage/delta\",\"params\":{\"threadId\":\"t1\",\"turnId\":\"u1\",\"itemId\":\"i1\",\"delta\":\"a\u{2028}b\u{2029}c\"}}\n";
        reader
            .feed_chunk(line.as_bytes(), |f| {
                frames.push(f.to_vec());
                Ok(())
            })
            .expect("feed valid chunk");
        assert_eq!(frames.len(), 1);
        let parsed = parse_incoming_codex_message(&frames[0]).expect("parse valid frame");
        assert!(matches!(parsed, IncomingCodexMessage::Notification { .. }));

        let mut capped = JsonlFrameReader::with_limit(32, CodexAppServerCodec::ALLOW_BLANK_LINES);
        let err = capped
            .feed_chunk(&[b'x'; 40], |_| Ok(()))
            .expect_err("must reject before buffering >32 bytes");
        assert_eq!(err, DriverError::LineTooLarge { limit: 32 });
    }

    #[test]
    fn defensive_serde_preserves_unknown_fields_big_ints_and_future_variants() {
        let raw_thread = r#"{
            "id": "thr_1",
            "cwd": "/repo",
            "updatedAt": 1764900000,
            "bigSeq": 900719925474099312345,
            "x_codex_meta": {"nested": true, "big": 900719925474099312345},
            "turns": [{
                "id": "turn_1",
                "status": "brandNewStatus",
                "items": [
                    {
                        "type": "experimentalFutureItem",
                        "id": "item_future_1",
                        "payload": {"deep": [1, 2, 3]}
                    },
                    {
                        "type": "collabAgentToolCall",
                        "id": "item_collab",
                        "tool": "futureCollabAction",
                        "status": "inProgress",
                        "senderThreadId": "thr_1",
                        "receiverThreadIds": ["thr_child_1"],
                        "agentsStates": {
                            "thr_child_1": {"status": "futureAgentState", "message": "ok"}
                        }
                    }
                ]
            }]
        }"#;
        let thread: CodexThread = serde_json::from_str(raw_thread).expect("defensive parse thread");
        assert_eq!(thread.id, "thr_1");
        assert_eq!(
            thread.extra.get("bigSeq").map(|v| v.get()),
            Some("900719925474099312345")
        );
        assert!(
            thread
                .extra
                .get("x_codex_meta")
                .is_some_and(|v| v.get().contains("900719925474099312345"))
        );

        let re_encoded = serde_json::to_string(&thread).expect("re-serialize thread");
        assert!(re_encoded.contains("900719925474099312345"));

        let turns = thread.turns.as_ref().expect("turns");
        assert_eq!(turns[0].status, CodexTurnStatus::Unknown);
        let items = turns[0].items.as_ref().expect("items");
        assert_eq!(
            items[0],
            CodexThreadItem::Unknown {
                id: Some("item_future_1".to_owned()),
                item_type: "experimentalFutureItem".to_owned()
            }
        );
        match &items[1] {
            CodexThreadItem::CollabAgentToolCall {
                tool,
                agents_states,
                ..
            } => {
                assert_eq!(*tool, CollabAgentTool::Unknown);
                assert_eq!(
                    agents_states["thr_child_1"].status,
                    CollabAgentStatus::Unknown
                );
            }
            other => panic!("unexpected item: {other:?}"),
        }

        let unknown_notif = CodexServerNotification::parse(
            "experimental/telemetry",
            Some(
                RawValue::from_string("{\"threadId\":\"thr_1\",\"x\":1}".to_owned())
                    .expect("raw")
                    .as_ref(),
            ),
        )
        .expect("unknown notification tolerated");
        assert_eq!(unknown_notif.thread_id(), Some("thr_1"));
    }

    #[test]
    fn rpc_errors_map_32601_preserve_risk_hint_and_redact_secrets() {
        let cap = sanitize_codex_rpc_error(-32601, "not found", "thread/delete");
        assert_eq!(
            cap,
            DriverError::CapabilityUnsupported {
                capability: "thread/delete".to_owned()
            }
        );

        let auth = sanitize_codex_rpc_error(
            401,
            "unauthorized token sk-secret-12345 at /Users/alice/.codex/auth.json\nsecret prompt",
            "turn/start",
        );
        assert_eq!(auth.risk_hint(), DriverErrorHint::AuthInvalid);
        let rendered = format!("{auth} {auth:?}");
        assert!(!rendered.contains("sk-secret-12345"));
        assert!(!rendered.contains("/Users/alice"));
        assert!(!rendered.contains("secret prompt"));

        let rate = sanitize_codex_rpc_error(429, "rate limit exceeded", "turn/start");
        assert_eq!(rate.risk_hint(), DriverErrorHint::RateLimited);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn acp_039_superset_wire_notifications_redaction_and_error_mapping() {
        use std::collections::BTreeMap;

        use crate::engines::codex_app_server::error::{
            ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE, is_codex_active_turn_not_steerable,
        };
        use crate::engines::codex_app_server::protocol::{
            CodexFilePatchChange, CodexPatchChangeKind, CodexReviewTarget,
        };

        // 1. 请求与响应编解码覆盖 effort / turn/steer / thread/fork / thread/revert / review/start
        let steer_req = TurnSteerParams {
            thread_id: "thr-1".to_owned(),
            expected_turn_id: "turn-1".to_owned(),
            input: vec![
                RawValue::from_string("{\"type\":\"text\",\"text\":\"pivot\"}".to_owned())
                    .expect("raw"),
            ],
            client_user_message_id: Some("msg-9".to_owned()),
            extra: BTreeMap::new(),
        };
        let steer_json = serde_json::to_value(&steer_req).expect("steer req json");
        assert_eq!(steer_json["expectedTurnId"], "turn-1");
        assert_eq!(steer_json["clientUserMessageId"], "msg-9");

        let fork_res: ThreadForkResult =
            serde_json::from_str(r#"{"thread":{"id":"thr-fork-2","turns":[]}}"#).expect("fork res");
        assert_eq!(fork_res.thread.id, "thr-fork-2");

        let revert_res: ThreadRevertResult = serde_json::from_str(
            r#"{"thread":{"id":"thr-1","turns":[]},"turnsBackwardsCursor":"cur-1"}"#,
        )
        .expect("revert res");
        assert_eq!(revert_res.turns_backwards_cursor.as_deref(), Some("cur-1"));

        let custom_target = CodexReviewTarget::Custom {
            instructions: "secret-review-instructions".to_owned(),
        };
        let target_dbg = format!("{custom_target:?}");
        assert!(!target_dbg.contains("secret-review-instructions"));
        assert!(target_dbg.contains("[REDACTED]"));

        let rev_req = ReviewStartParams {
            thread_id: "thr-1".to_owned(),
            target: CodexReviewTarget::BaseBranch {
                branch: "main".to_owned(),
            },
            delivery: Some("inline".to_owned()),
            extra: BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_value(&rev_req).expect("rev")["target"]["type"],
            "baseBranch"
        );

        // 2. 四类增量通知解析 + 脱敏 Debug + cacheWriteInputTokens 省略兼容 + 负值钳位
        let diff_notif = CodexServerNotification::parse(
            "turn/diff/updated",
            Some(
                RawValue::from_string(
                    r#"{"threadId":"thr-1","turnId":"turn-1","diff":"@@ -1 +1 @@\n-old\n+new"}"#
                        .to_owned(),
                )
                .expect("raw")
                .as_ref(),
            ),
        )
        .expect("turn/diff/updated");
        assert!(matches!(
            diff_notif,
            CodexServerNotification::TurnDiffUpdated { ref diff, .. } if diff.contains("+new")
        ));

        let patch_notif = CodexServerNotification::parse(
            "item/fileChange/patchUpdated",
            Some(
                RawValue::from_string(
                    r#"{"threadId":"thr-1","turnId":"turn-1","itemId":"it-1","changes":[{"path":"src/old.rs","kind":{"type":"update","move_path":"src/new.rs"},"diff":"@@ secret-diff @@"}]}"#
                        .to_owned(),
                )
                .expect("raw")
                .as_ref(),
            ),
        )
        .expect("item/fileChange/patchUpdated");
        match patch_notif {
            CodexServerNotification::FileChangePatchUpdated { changes, .. } => {
                assert_eq!(changes.len(), 1);
                assert_eq!(
                    changes[0],
                    CodexFilePatchChange {
                        path: "src/old.rs".to_owned(),
                        kind: CodexPatchChangeKind::Update {
                            move_path: Some("src/new.rs".to_owned())
                        },
                        diff: "@@ secret-diff @@".to_owned(),
                    }
                );
                let dbg = format!("{:?}", changes[0]);
                assert!(!dbg.contains("src/old.rs"));
                assert!(!dbg.contains("src/new.rs"));
                assert!(!dbg.contains("secret-diff"));
            }
            other => panic!("unexpected: {other:?}"),
        }

        let usage_notif = CodexServerNotification::parse(
            "thread/tokenUsage/updated",
            Some(
                RawValue::from_string(
                    r#"{"threadId":"thr-1","turnId":"turn-1","tokenUsage":{"last":{"inputTokens":100,"cachedInputTokens":-5,"outputTokens":40,"reasoningOutputTokens":10,"totalTokens":150},"total":{"inputTokens":500,"cachedInputTokens":120,"cacheWriteInputTokens":25,"outputTokens":200,"reasoningOutputTokens":30,"totalTokens":850},"modelContextWindow":258400}}"#
                        .to_owned(),
                )
                .expect("raw")
                .as_ref(),
            ),
        )
        .expect("thread/tokenUsage/updated");
        match usage_notif {
            CodexServerNotification::ThreadTokenUsageUpdated { token_usage, .. } => {
                assert_eq!(token_usage.last.cache_write_input_tokens, 0);
                assert_eq!(token_usage.last.cached_input_tokens, 0);
                assert_eq!(token_usage.total.cache_write_input_tokens, 25);
                assert_eq!(token_usage.model_context_window, Some(258_400));
            }
            other => panic!("unexpected: {other:?}"),
        }

        let reverted_notif = CodexServerNotification::parse(
            "thread/reverted",
            Some(
                RawValue::from_string(r#"{"threadId":"thr-1"}"#.to_owned())
                    .expect("raw")
                    .as_ref(),
            ),
        )
        .expect("thread/reverted");
        assert!(matches!(
            reverted_notif,
            CodexServerNotification::ThreadReverted { ref thread_id, thread: None } if thread_id == "thr-1"
        ));

        // 3. activeTurnNotSteerable 白名单识别 + 自由文本零泄漏 + thread/revert -32601 禁降级
        let raw_err_data = RawValue::from_string(
            r#"{"activeTurnNotSteerable":{"turnKind":"regular","secretPath":"/Users/bob/repo"}}"#
                .to_owned(),
        )
        .expect("raw");
        let steerable_err = sanitize_codex_rpc_error_with_data(
            -32000,
            "cannot steer active turn because secret prompt foo",
            Some(raw_err_data.as_ref()),
            "turn/steer",
        );
        assert!(is_codex_active_turn_not_steerable(&steerable_err));
        assert_eq!(
            steerable_err,
            DriverError::JsonRpcError {
                code: -32000,
                message: ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE.to_owned()
            }
        );
        let rendered = format!("{steerable_err:?}");
        assert!(!rendered.contains("/Users/bob"));
        assert!(!rendered.contains("secret prompt foo"));

        let revert_unsupported =
            sanitize_codex_rpc_error_with_data(-32601, "Method not found", None, "thread/revert");
        assert_eq!(
            revert_unsupported,
            DriverError::CapabilityUnsupported {
                capability: "thread/revert".to_owned()
            }
        );

        // 4. TurnStartParams 策略线格式精确序列化（含 ReadOnly/WorkspaceWrite/DangerFullAccess 与省略）及 ModelListResult 解析
        let ts_full = TurnStartParams {
            thread_id: "thr-cfg".to_owned(),
            input: vec![
                RawValue::from_string(r#"{"type":"text","text":"hi"}"#.to_owned()).expect("raw"),
            ],
            cwd: None,
            effort: Some("high".to_owned()),
            model: Some("gpt-5.4".to_owned()),
            approval_policy: Some("on-request".to_owned()),
            sandbox_policy: Some(CodexSandboxPolicy::WorkspaceWrite),
            extra: std::collections::BTreeMap::new(),
        };
        let ts_json = serde_json::to_value(&ts_full).expect("serialize TurnStartParams");
        assert_eq!(ts_json["model"], "gpt-5.4");
        assert_eq!(ts_json["approvalPolicy"], "on-request");
        assert_eq!(
            ts_json["sandboxPolicy"],
            serde_json::json!({"type": "workspaceWrite"})
        );
        let ts_ro = TurnStartParams {
            sandbox_policy: Some(CodexSandboxPolicy::ReadOnly),
            ..ts_full.clone()
        };
        assert_eq!(
            serde_json::to_value(&ts_ro).expect("ro")["sandboxPolicy"],
            serde_json::json!({"type": "readOnly"})
        );
        let ts_danger = TurnStartParams {
            approval_policy: Some("never".to_owned()),
            sandbox_policy: Some(CodexSandboxPolicy::DangerFullAccess),
            ..ts_full
        };
        assert_eq!(
            serde_json::to_value(&ts_danger).expect("danger")["sandboxPolicy"],
            serde_json::json!({"type": "dangerFullAccess"})
        );

        let ts_min = TurnStartParams {
            thread_id: "thr-min".to_owned(),
            input: Vec::new(),
            cwd: None,
            effort: None,
            model: None,
            approval_policy: None,
            sandbox_policy: None,
            extra: std::collections::BTreeMap::new(),
        };
        let ts_min_str = serde_json::to_string(&ts_min).expect("min");
        assert!(!ts_min_str.contains("approvalPolicy"));
        assert!(!ts_min_str.contains("sandboxPolicy"));
        assert!(!ts_min_str.contains("\"model\""));

        let ml_res: ModelListResult = serde_json::from_str(
            r#"{
                "data": [
                    {
                        "id": "gpt-5.4",
                        "model": "gpt-5.4",
                        "displayName": "GPT-5.4",
                        "hidden": false,
                        "isDefault": true,
                        "defaultReasoningEffort": "high",
                        "supportedReasoningEfforts": [
                            {"reasoningEffort": "low", "description": "fast"},
                            {"reasoningEffort": "high", "description": "deep"}
                        ],
                        "futureField": 900719925474099312345
                    },
                    {
                        "id": "internal-hidden",
                        "hidden": true
                    }
                ],
                "nextCursor": null,
                "extraMeta": {"v": 1}
            }"#,
        )
        .expect("parse ModelListResult");
        assert_eq!(ml_res.data.len(), 2);
        assert_eq!(ml_res.data[0].canonical_model_id(), Some("gpt-5.4"));
        assert_eq!(ml_res.data[1].canonical_model_id(), Some("internal-hidden"));
        assert_eq!(
            ml_res.data[0].extra["futureField"].get(),
            "900719925474099312345"
        );
        let model_list_unsupported =
            sanitize_codex_rpc_error_with_data(-32601, "Method not found", None, "model/list");
        assert_eq!(
            model_list_unsupported,
            DriverError::CapabilityUnsupported {
                capability: "model/list".to_owned()
            }
        );
    }

    #[test]
    fn p3hd1_parse_available_decisions_and_send_approval_response_boundaries() {
        // 1. CommandExecution 与 FileChange 解析混合 availableDecisions 与大整数
        let cmd_raw = RawValue::from_string(
            r#"{
                "threadId": "thr_cmd",
                "turnId": "turn_1",
                "itemId": "item_1",
                "reason": "SECRET_CMD_REASON --token=abc",
                "availableDecisions": [
                    "accept",
                    {"acceptWithExecpolicyAmendment":{"execpolicy_amendment":["ssh","prod.internal.corp"]}},
                    {"applyNetworkPolicyAmendment":{"network_policy_amendment":{"host":"api.internal.corp","action":"allow"}}},
                    {"futureRule":{"seq":900719925474099312345,"nested":true}},
                    "cancel"
                ]
            }"#
            .to_owned(),
        )
        .expect("cmd_raw");
        let parsed_cmd = parse_approval_params(CodexApprovalKind::CommandExecution, &cmd_raw)
            .expect("parse command approval");
        assert_eq!(parsed_cmd.thread_id, "thr_cmd");
        let decisions = parsed_cmd
            .available_decisions
            .expect("available decisions present");
        assert_eq!(decisions.len(), 5);
        assert_eq!(decisions[0].get(), r#""accept""#);
        assert!(decisions[1].get().contains("prod.internal.corp"));
        assert!(decisions[2].get().contains("api.internal.corp"));
        assert!(decisions[3].get().contains("900719925474099312345"));
        assert_eq!(decisions[4].get(), r#""cancel""#);

        let file_raw = RawValue::from_string(
            r#"{
                "threadId": "thr_fc",
                "turnId": "turn_2",
                "itemId": "item_2",
                "availableDecisions": ["accept", {"futureFileRule":{"id":900719925474099312345}}]
            }"#
            .to_owned(),
        )
        .expect("file_raw");
        let parsed_fc = parse_approval_params(CodexApprovalKind::FileChange, &file_raw)
            .expect("parse file change approval");
        assert_eq!(
            parsed_fc
                .available_decisions
                .as_ref()
                .map(std::vec::Vec::len),
            Some(2)
        );

        // 2. 老版本省略、显式 null 与空数组均归一化为 None
        for empty_case in [
            r#"{"threadId":"t","turnId":"u","itemId":"i"}"#,
            r#"{"threadId":"t","turnId":"u","itemId":"i","availableDecisions":null}"#,
            r#"{"threadId":"t","turnId":"u","itemId":"i","availableDecisions":[]}"#,
        ] {
            let raw = RawValue::from_string(empty_case.to_owned()).expect("raw");
            let parsed = parse_approval_params(CodexApprovalKind::CommandExecution, &raw)
                .expect("parse legacy/empty");
            assert!(parsed.available_decisions.is_none());
        }

        // 3. send_approval_response 精确写回、保留大整数、拦截超限与多行注入
        let queue = StdinWriterQueue::new(16);
        let raw_id = RawValue::from_string("\"req-raw-1\"".to_owned()).expect("raw_id");
        assert!(send_approval_response(
            &queue,
            &raw_id,
            &CodexApprovalDecision::RawJson(decisions[3].clone()),
        ));
        let written = queue.pop_blocking().expect("written line");
        let line_text = std::str::from_utf8(&written).expect("utf8");
        assert!(!line_text.contains("\"jsonrpc\""));
        assert!(line_text.contains(r#""id":"req-raw-1""#));
        assert!(line_text.contains("900719925474099312345"));
        let line_val: serde_json::Value = serde_json::from_str(line_text).expect("valid json");
        assert_eq!(line_val["id"], "req-raw-1");
        assert_eq!(line_val["result"]["decision"]["futureRule"]["nested"], true);

        // 超 MAX_CODEX_LINE_BYTES 拒绝入队
        let huge_payload = format!("\"{}\"", "a".repeat(MAX_CODEX_LINE_BYTES));
        let huge_raw = RawValue::from_string(huge_payload).expect("huge raw");
        assert!(!send_approval_response(
            &queue,
            &raw_id,
            &CodexApprovalDecision::RawJson(huge_raw),
        ));

        // 含裸换行符拒绝入队（防止 JSONL 帧撕裂）
        let multiline_raw = RawValue::from_string("{\n\"x\":1}".to_owned()).expect("multiline raw");
        assert!(!send_approval_response(
            &queue,
            &raw_id,
            &CodexApprovalDecision::RawJson(multiline_raw),
        ));

        queue.close();
        assert!(queue.pop_blocking().is_none());
    }

    #[tokio::test]
    async fn single_session_unknown_server_request_replies_32601_and_observes_sanitized_method() {
        let recorded = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&recorded);
        let (notification_tx, _notification_rx) = mpsc::channel(4);
        let mut dispatcher = SingleSessionDispatcher {
            runtime_handle: Handle::current(),
            pending_permissions: Arc::new(PendingPermissionRegistry::default()),
            stdin_queue: StdinWriterQueue::new(16),
            conn_cancel: CancellationToken::new(),
            notification_tx,
            approval_handler: None,
            notification_observer: None,
            approval_router: None,
            user_input_handler: None,
            user_input_router: None,
            unknown_reverse_request_observer: Some(Arc::new(move |notice| {
                if let Ok(mut guard) = sink.lock() {
                    guard.push(notice);
                }
            })),
        };
        let raw_id = RawValue::from_string("701".to_owned()).expect("id");
        let params = RawValue::from_string(
            r#"{"threadId":"thr_single_unk","secret":"SHOULD_NOT_BE_RECORDED"}"#.to_owned(),
        )
        .expect("params");
        dispatcher.on_server_request(
            raw_id,
            RpcCorrelationId::U64(701),
            "experimental/\r\nsingleUnknown",
            Some(params.as_ref()),
        );

        let reply_bytes = dispatcher.stdin_queue.pop_blocking().expect("reply");
        let reply: serde_json::Value = serde_json::from_slice(&reply_bytes).expect("json");
        assert_eq!(reply["id"], 701);
        assert_eq!(reply["error"]["code"], JSONRPC_METHOD_NOT_FOUND);

        let items = recorded.lock().expect("lock").clone();
        assert_eq!(
            items,
            vec![UnknownReverseRequestNotice {
                method: "experimental/singleUnknown".to_owned(),
                native_session_id: Some("thr_single_unk".to_owned()),
            }]
        );
    }
}
