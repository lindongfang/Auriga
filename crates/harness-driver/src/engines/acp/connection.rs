//! ACP 受管进程异步连接引擎、三线程同步管道桥接与防 OOM 换行读取。

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use auriga_platform::process::{
    ManagedProcessGroup, ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::elicitation::{
    DriverElicitationDecision, UnknownReverseRequestNotice, UnknownReverseRequestObserver,
    sanitize_reverse_method_name,
};
use crate::engines::acp::elicitation::{
    AcpElicitationParams, AcpElicitationParseOutcome, AcpElicitationPayload, AcpElicitationRequest,
    BlockedUrlAuthNotice, BlockedUrlAuthObserver, PendingReverseKind,
    build_acp_elicitation_response_value, parse_acp_elicitation_params,
};
use crate::engines::acp::protocol::{
    AcpNegotiatedInfo, AcpPermissionDecision, AcpPermissionParams, AcpPermissionRequest,
    AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration, AcpUpdateEvent, ClientInfo,
    IncomingRpcMessage, InitializeParams, InitializeResult, JSONRPC_METHOD_NOT_FOUND, JsonRpcId,
    MAX_ACP_LINE_BYTES, OutgoingRpcErrorResponse, OutgoingRpcNotification, OutgoingRpcRequest,
    OutgoingRpcResponse, PermissionDecisionOutcome, RpcErrorObject, SessionCancelParams,
    SessionCreated, SessionDeleteParams, SessionDeleteResult, SessionListParams, SessionListResult,
    SessionLoadParams, SessionNewParams, SessionPromptParams, SessionResumeParams, SessionResumed,
    SessionSetModeParams, SessionSetModeResult, SessionSetModelParams, SessionSetModelResult,
    StandardAcpCodec,
};
use crate::error::DriverError;
use crate::transport::framing::read_jsonl_stream;
use crate::transport::router::{
    OnResponseSync, PendingPermissionGuard, PendingPermissionRegistry, RpcCorrelationId, RpcRouter,
    RpcTimeout, StdinWriterQueue, WireEnvelopeCodec,
};
use crate::transport::spawner::spawn_managed_process_async;

/// 有界输入写队列最大帧数。
const STDIN_QUEUE_CAPACITY: usize = 256;

/// 异步反向权限审批回调签名。
pub type PermissionCallback = Arc<
    dyn Fn(AcpPermissionRequest) -> Pin<Box<dyn Future<Output = AcpPermissionDecision> + Send>>
        + Send
        + Sync,
>;

/// 在读取线程上按接收顺序观察已解析的会话更新。
pub type UpdateObserver = Arc<dyn Fn(&AcpUpdateEvent) + Send + Sync>;

/// 在读取线程上观察已建立的原生会话，参数为会话标识和协商的协议版本。
pub type SessionEstablishedObserver = Arc<dyn Fn(&str, AcpProtocolGeneration) + Send + Sync>;

/// 在读取线程上为反向权限请求选择审批回调。
pub type PermissionRouter =
    Arc<dyn Fn(&AcpPermissionParams) -> Option<PermissionCallback> + Send + Sync>;

/// 异步反向结构化提问回调签名。
pub type AcpElicitationCallback = Arc<
    dyn Fn(AcpElicitationRequest) -> Pin<Box<dyn Future<Output = DriverElicitationDecision> + Send>>
        + Send
        + Sync,
>;

/// 在读取线程上为反向结构化提问选择回调；返回 `None` 时立即回复取消且不挂起看门狗。
pub type AcpElicitationRouter =
    Arc<dyn Fn(&AcpElicitationParams) -> Option<AcpElicitationCallback> + Send + Sync>;

/// 启动并连接 ACP 受管 Harness 的配置参数。
#[derive(Clone)]
pub struct AcpLaunchConfig {
    /// 平台无 Shell 子进程规格（内部会自动将 `stdin` 与 `stdout` 强制为 `ProcessStdio::Piped`）。
    pub spec: ManagedProcessSpec,
    /// 单次 JSON-RPC 请求默认超时上限。
    pub request_timeout: Duration,
    /// 优雅停机阶段关闭 `stdin` 后等待子进程自然退出的窗口。
    pub shutdown_grace_timeout: Duration,
    /// 超出优雅窗口后强杀整棵受管进程树的兜底超时。
    pub shutdown_force_timeout: Duration,
    /// `session/update` 通知异步消费通道容量。
    pub event_channel_capacity: usize,
    /// 可选反向权限审批处理器（未配置时一律默认取消，绝不自动放行）。
    pub permission_handler: Option<PermissionCallback>,
    /// 将更新放入异步通道前调用的同步观察器，必须迅速返回。
    pub update_observer: Option<UpdateObserver>,
    /// 在返回会话建立结果及处理后续帧前调用的同步观察器，必须迅速返回。
    pub session_established_observer: Option<SessionEstablishedObserver>,
    /// 在读取线程上选择审批回调，返回 `None` 时回复取消，必须迅速返回。
    /// 未配置路由器时使用 `permission_handler`。
    pub permission_router: Option<PermissionRouter>,
    /// 可选反向结构化提问默认处理器（未配置时一律默认取消，绝不自动放行）。
    pub elicitation_handler: Option<AcpElicitationCallback>,
    /// 在读取线程上选择结构化提问回调，返回 `None` 时立即回复取消且不计入看门狗挂起。
    pub elicitation_router: Option<AcpElicitationRouter>,
    /// 是否在 `initialize` 协商中同时声明支持 `elicitation.url` 外部受控网页授权确认。
    pub announce_elicitation_url: bool,
    /// 收到未知反向 `ServerRequest`（已回写 `-32601`）的只读诊断观察器。
    pub unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
    /// 拦截到非法/危险 `mode: "url"` 授权链接（已回写取消）的脱敏诊断观察器。
    pub blocked_url_auth_observer: Option<BlockedUrlAuthObserver>,
}

impl AcpLaunchConfig {
    /// 以默认超时和有界容量创建启动配置。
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
            permission_handler: None,
            update_observer: None,
            session_established_observer: None,
            permission_router: None,
            elicitation_handler: None,
            elicitation_router: None,
            announce_elicitation_url: false,
            unknown_reverse_request_observer: None,
            blocked_url_auth_observer: None,
        }
    }
}

fn decode_rpc_result<R: serde::de::DeserializeOwned>(raw: &RawValue) -> Result<R, DriverError> {
    serde_json::from_str(raw.get()).map_err(|_| DriverError::InvalidPayload {
        context: "反序列化 ACP 响应结果失败",
    })
}

#[derive(Serialize)]
struct WithEmptyMcpServers<'a, T> {
    #[serde(flatten)]
    params: &'a T,
    #[serde(rename = "mcpServers")]
    mcp_servers: [(); 0],
}

/// 已建立并完成 ACP 协议协商的受管 Harness 连接句柄。
pub struct AcpConnection {
    initialize_result: InitializeResult,
    generation: AcpProtocolGeneration,
    session_capabilities: SessionCapabilities,
    prompt_capabilities: AcpPromptCapabilities,
    io: ConnectionIo,
}

struct ConnectionIo {
    request_timeout: Duration,
    shutdown_grace_timeout: Duration,
    shutdown_force_timeout: Duration,
    router: Arc<RpcRouter>,
    session_established_observer: Option<SessionEstablishedObserver>,
    negotiated_generation: Arc<OnceLock<AcpProtocolGeneration>>,
    after_session_established: Arc<AtomicBool>,
    state: Mutex<Option<LiveResources>>,
}

struct LiveResources {
    group: ManagedProcessGroup,
    writer_thread: JoinHandle<()>,
    stdout_thread: JoinHandle<()>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl LiveResources {
    fn terminate_and_join(mut self, force: Duration) -> Result<(), DriverError> {
        // If the process tree did not exit, its pipes may still hold the I/O threads open.
        self.group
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

/// 启动并建立一条完成 `initialize` 协商的 ACP 连接及流式更新接收端。
///
/// # Errors
///
/// 进程拉起失败、协议握手不兼容或超时时返回 [`DriverError`]（失败时自动回收受管进程树）。
pub async fn connect_acp(
    registry: Arc<ManagedProcessRegistry>,
    mut config: AcpLaunchConfig,
) -> Result<(AcpConnection, mpsc::Receiver<AcpUpdateEvent>), DriverError> {
    config.spec.stdin = ProcessStdio::Piped;
    config.spec.stdout = ProcessStdio::Piped;
    config.spec.stderr = ProcessStdio::Piped;

    let mut spawned = spawn_managed_process_async(registry, config.spec).await?;
    let Some(stdin_file) = spawned.stdin.take() else {
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(DriverError::ProcessSpawnFailed {
            reason: "未返回受管进程 stdin 管道写端".to_owned(),
        });
    };
    let Some(stdout_file) = spawned.stdout.take() else {
        drop(stdin_file);
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(DriverError::ProcessSpawnFailed {
            reason: "未返回受管进程 stdout 管道读端".to_owned(),
        });
    };
    let stderr_file = spawned.stderr.take();

    let runtime_handle = Handle::current();
    let cancel = CancellationToken::new();
    let router = Arc::new(RpcRouter::new(STDIN_QUEUE_CAPACITY, cancel));
    let negotiated_generation = Arc::new(OnceLock::new());
    let after_session_established = Arc::new(AtomicBool::new(false));
    let (update_tx, update_rx) = mpsc::channel(config.event_channel_capacity.max(16));

    let announce_elicitation_form =
        config.elicitation_handler.is_some() || config.elicitation_router.is_some();
    let announce_elicitation_url = announce_elicitation_form && config.announce_elicitation_url;
    let pending_reverse_kinds = Arc::new(Mutex::new(HashMap::new()));
    let stderr_thread = stderr_file
        .map(|f| spawn_stderr_reader_thread(f, Arc::clone(&router)))
        .transpose()?;
    let stdout_thread = spawn_stdout_reader_thread(
        stdout_file,
        StdoutDispatchContext {
            runtime_handle,
            router: Arc::clone(&router),
            negotiated_generation: Arc::clone(&negotiated_generation),
            after_session_established: Arc::clone(&after_session_established),
            pending_permissions: Arc::clone(router.pending_permissions()),
            pending_reverse_kinds: Arc::clone(&pending_reverse_kinds),
            update_tx,
            permission_handler: config.permission_handler,
            update_observer: config.update_observer,
            permission_router: config.permission_router,
            elicitation_handler: config.elicitation_handler,
            elicitation_router: config.elicitation_router,
            announce_elicitation_url,
            unknown_reverse_request_observer: config.unknown_reverse_request_observer,
            blocked_url_auth_observer: config.blocked_url_auth_observer,
        },
    )?;

    let writer_thread = spawn_stdin_writer_thread(
        stdin_file,
        router.stdin_queue().clone(),
        router.cancel_token().clone(),
    )?;
    let io = ConnectionIo {
        request_timeout: config.request_timeout,
        shutdown_grace_timeout: config.shutdown_grace_timeout,
        shutdown_force_timeout: config.shutdown_force_timeout,
        router,
        session_established_observer: config.session_established_observer,
        negotiated_generation: Arc::clone(&negotiated_generation),
        after_session_established,
        state: Mutex::new(Some(LiveResources {
            group: spawned.group,
            writer_thread,
            stdout_thread,
            stderr_thread,
        })),
    };

    match io
        .negotiate_initialize(announce_elicitation_form, announce_elicitation_url)
        .await
    {
        Ok((generation, initialize_result)) => {
            let _ = negotiated_generation.set(generation);
            let session_capabilities =
                SessionCapabilities::from_initialize(generation, &initialize_result);
            let prompt_capabilities = AcpPromptCapabilities::from_initialize(&initialize_result);
            Ok((
                AcpConnection {
                    initialize_result,
                    generation,
                    session_capabilities,
                    prompt_capabilities,
                    io,
                },
                update_rx,
            ))
        }
        Err(err) => {
            io.shutdown().await?;
            Err(err)
        }
    }
}

impl AcpConnection {
    /// 返回本次握手最终协商定版的 ACP 协议主版本。
    #[must_use]
    pub const fn protocol_generation(&self) -> AcpProtocolGeneration {
        self.generation
    }

    /// 返回握手响应中的实现信息、能力和原始扩展。
    #[must_use]
    pub const fn initialize_result(&self) -> &InitializeResult {
        &self.initialize_result
    }

    /// 返回对端在 `initialize` 中声明的提示词内容块支持能力摘要。
    #[must_use]
    pub const fn prompt_capabilities(&self) -> AcpPromptCapabilities {
        self.prompt_capabilities
    }

    /// 订阅当前在途待决反向权限审批数量（与待决映射表同锁同步更新）。
    #[must_use]
    pub fn subscribe_pending_permissions(&self) -> watch::Receiver<usize> {
        self.io.router.subscribe_pending_permissions()
    }

    /// 返回对端实现信息及实际协商的会话能力。
    #[must_use]
    pub fn negotiated_info(&self) -> AcpNegotiatedInfo {
        let result = self.initialize_result();
        let agent_info = result
            .agent_info
            .as_deref()
            .or_else(|| result.extra.get("agentInfo").map(Box::as_ref))
            .and_then(|raw| serde_json::from_str(raw.get()).ok());
        AcpNegotiatedInfo {
            protocol_generation: self.generation,
            agent_info,
            supports_load_session: self.session_capabilities.load,
            supports_resume_session: self.session_capabilities.resume,
        }
    }

    /// 返回导致更新流关闭的传输错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.io.router.transport_error()
    }

    /// 返回受管主进程的操作系统 PID（若连接尚未关闭）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        let guard = self.io.state.lock().ok()?;
        guard.as_ref().map(|live| live.group.pid())
    }

    /// 创建新 ACP 会话（`session/new`）。
    ///
    /// # Errors
    ///
    /// 超时、对端拒绝或通道关闭时返回 [`DriverError`]。
    pub async fn session_new(
        &self,
        params: &SessionNewParams,
    ) -> Result<SessionCreated, DriverError> {
        let mcp_servers_missing =
            params.mcp_servers.is_none() && !params.extra.contains_key("mcpServers");
        let hook = self.make_session_sync_hook(|raw| {
            decode_rpc_result::<SessionCreated>(raw)
                .ok()
                .map(|c| c.session_id)
        });
        let raw = self
            .call_session_rpc("session/new", params, mcp_servers_missing, Some(hook))
            .await?;
        decode_rpc_result(&raw)
    }

    /// 恢复既有原生 ACP 会话（`session/resume`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/resume` 时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_resume(
        &self,
        params: &SessionResumeParams,
    ) -> Result<SessionResumed, DriverError> {
        if !self.session_capabilities.resume {
            return Err(DriverError::CapabilityUnsupported {
                capability: "session/resume".to_owned(),
            });
        }
        let requested_id = params.session_id.clone();
        let hook = self.make_session_sync_hook(move |raw| {
            decode_rpc_result::<SessionResumed>(raw)
                .ok()
                .map(|r| r.session_id.unwrap_or(requested_id))
        });
        let raw = self
            .call_session_rpc(
                "session/resume",
                params,
                !params.extra.contains_key("mcpServers"),
                Some(hook),
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 加载并重放既有原生 ACP 会话（`session/load`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/load` 时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_load(
        &self,
        params: &SessionLoadParams,
    ) -> Result<SessionResumed, DriverError> {
        if !self.session_capabilities.load {
            return Err(DriverError::CapabilityUnsupported {
                capability: "session/load".to_owned(),
            });
        }
        let requested_id = params.session_id.clone();
        let hook = self.make_session_sync_hook(move |raw| {
            decode_rpc_result::<SessionResumed>(raw)
                .ok()
                .map(|r| r.session_id.unwrap_or(requested_id))
        });
        let raw = self
            .call_session_rpc(
                "session/load",
                params,
                !params.extra.contains_key("mcpServers"),
                Some(hook),
            )
            .await?;
        decode_rpc_result(&raw)
    }

    /// 枚举指定工作区下的原生 ACP 会话列表（`session/list`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/list`（`-32601`）时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_list(
        &self,
        params: &SessionListParams,
    ) -> Result<SessionListResult, DriverError> {
        self.io.call_rpc("session/list", params).await
    }

    /// 请求删除指定原生 ACP 会话（`session/delete`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/delete`（`-32601`）时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_delete(
        &self,
        params: &SessionDeleteParams,
    ) -> Result<SessionDeleteResult, DriverError> {
        self.io.call_rpc("session/delete", params).await
    }

    /// 运行期切换指定原生 ACP 会话权限模式（`session/set_mode`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/set_mode`（`-32601`）时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_set_mode(
        &self,
        params: &SessionSetModeParams,
    ) -> Result<SessionSetModeResult, DriverError> {
        self.io.call_rpc("session/set_mode", params).await
    }

    /// 运行期切换指定原生 ACP 会话模型（`session/set_model`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/set_model`（`-32601`）时精确返回 [`DriverError::CapabilityUnsupported`]。
    pub async fn session_set_model(
        &self,
        params: &SessionSetModelParams,
    ) -> Result<SessionSetModelResult, DriverError> {
        self.io.call_rpc("session/set_model", params).await
    }

    /// 提交提示词并等待所协商协议版本的 RPC 响应（始终保留默认请求超时防止无限挂起）。
    ///
    /// # Errors
    ///
    /// 超时、对端返回错误或管道意外断开时返回 [`DriverError`]。
    pub async fn session_prompt(
        &self,
        params: &SessionPromptParams,
    ) -> Result<AcpPromptResponse, DriverError> {
        self.submit_prompt_with_timeout(params, Some(self.io.request_timeout))?
            .await
    }

    /// 同步将提示词请求加入写队列，返回等待相应 RPC 响应的 future。
    ///
    /// - ACP v2：`session/prompt` 仅用于快速插入确认，保留 `request_timeout` 短超时；
    /// - ACP v1：`session/prompt` 代表整轮执行期，解除固定 30s 截止限制，交由上层回合看门狗托管。
    ///
    /// # Errors
    ///
    /// 请求无法加入写队列、超单行上限或序列化失败时返回 [`DriverError`]。
    pub fn submit_prompt<'a>(
        &'a self,
        params: &SessionPromptParams,
    ) -> Result<
        impl Future<Output = Result<AcpPromptResponse, DriverError>> + Send + use<'a>,
        DriverError,
    > {
        let timeout = match self.protocol_generation() {
            AcpProtocolGeneration::V2 => Some(self.io.request_timeout),
            AcpProtocolGeneration::V1 => None,
        };
        self.submit_prompt_with_timeout(params, timeout)
    }

    /// 以显式可选超时将提示词请求加入写队列，返回等待对应 RPC 响应的 future。
    ///
    /// # Errors
    ///
    /// 请求无法加入写队列、单行超过 [`MAX_ACP_LINE_BYTES`] 或序列化失败时返回 [`DriverError`]。
    pub fn submit_prompt_with_timeout<'a>(
        &'a self,
        params: &SessionPromptParams,
        timeout: Option<Duration>,
    ) -> Result<
        impl Future<Output = Result<AcpPromptResponse, DriverError>> + Send + use<'a>,
        DriverError,
    > {
        let pending = self.io.enqueue_rpc_with_timeout(
            "session/prompt",
            params,
            RpcTimeout::from_opt(timeout),
            None,
        )?;
        let generation = self.protocol_generation();
        Ok(async move {
            let result = pending.wait().await?;
            match generation {
                AcpProtocolGeneration::V1 => {
                    decode_rpc_result(&result).map(AcpPromptResponse::Finished)
                }
                AcpProtocolGeneration::V2 => {
                    decode_rpc_result(&result).map(AcpPromptResponse::Inserted)
                }
            }
        })
    }

    /// 向目标会话发送取消运行通知（`session/cancel`）。
    ///
    /// # Errors
    ///
    /// 当输出队列已关闭或序列化失败时返回 [`DriverError`]。
    pub fn session_cancel(&self, params: &SessionCancelParams) -> Result<(), DriverError> {
        let notif = OutgoingRpcNotification {
            jsonrpc: "2.0",
            method: "session/cancel",
            params,
        };
        let bytes = serde_json::to_vec(&notif).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 session/cancel 通知失败",
        })?;
        self.io
            .router
            .stdin_queue()
            .push_line(bytes)
            .map_err(|_| self.transport_error())
    }

    fn make_session_sync_hook(
        &self,
        extract_id: impl FnOnce(&RawValue) -> Option<String> + Send + 'static,
    ) -> OnResponseSync {
        let observer = self.io.session_established_observer.clone();
        let negotiated = Arc::clone(&self.io.negotiated_generation);
        let after_session_established = Arc::clone(&self.io.after_session_established);
        Box::new(move |raw| {
            let Some(session_id) = extract_id(raw) else {
                return;
            };
            if session_id.trim().is_empty() {
                return;
            }
            after_session_established.store(true, Ordering::Release);
            if let Some(obs) = observer
                && let Some(&generation) = negotiated.get()
            {
                obs(&session_id, generation);
            }
        })
    }

    async fn call_session_rpc<P: Serialize>(
        &self,
        method: &'static str,
        params: &P,
        mcp_servers_missing: bool,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<Box<RawValue>, DriverError> {
        if self.protocol_generation() == AcpProtocolGeneration::V1 && mcp_servers_missing {
            self.io
                .enqueue_rpc(
                    method,
                    &WithEmptyMcpServers {
                        params,
                        mcp_servers: [],
                    },
                    on_response_sync,
                )?
                .wait()
                .await
        } else {
            self.io
                .enqueue_rpc(method, params, on_response_sync)?
                .wait()
                .await
        }
    }

    /// 确定性关闭 ACP 连接并回收全部受管子进程及专用 I/O 线程。
    ///
    /// # Errors
    ///
    /// 若受管进程树强杀等待超限则返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.io.shutdown().await
    }
}

impl ConnectionIo {
    async fn negotiate_initialize(
        &self,
        announce_elicitation_form: bool,
        announce_elicitation_url: bool,
    ) -> Result<(AcpProtocolGeneration, InitializeResult), DriverError> {
        let client_capabilities = if announce_elicitation_form && announce_elicitation_url {
            RawValue::from_string(r#"{"elicitation":{"form":{},"url":{}}}"#.to_owned()).ok()
        } else if announce_elicitation_form {
            RawValue::from_string(r#"{"elicitation":{"form":{}}}"#.to_owned()).ok()
        } else {
            None
        };
        let params = InitializeParams {
            protocol_version: AcpProtocolGeneration::preferred_highest().as_u32(),
            client_info: Some(ClientInfo {
                name: "auriga-harness-driver".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
            client_capabilities,
            extra: BTreeMap::new(),
        };
        let result: InitializeResult = match self.call_rpc("initialize", &params).await {
            Ok(result) => result,
            Err(DriverError::JsonRpcError { code, .. }) => {
                return Err(DriverError::ProtocolIncompatible {
                    detail: format!("初始化被对端拒绝 (code={code})"),
                });
            }
            Err(DriverError::CapabilityUnsupported { .. }) => {
                return Err(DriverError::ProtocolIncompatible {
                    detail: "对端不支持 initialize".to_owned(),
                });
            }
            Err(error) => return Err(error),
        };
        let generation =
            AcpProtocolGeneration::from_u32(result.protocol_version).ok_or_else(|| {
                DriverError::ProtocolIncompatible {
                    detail: format!("不支持的 ACP 协议版本 {}", result.protocol_version),
                }
            })?;
        Ok((generation, result))
    }

    async fn call_rpc<P: Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<R, DriverError> {
        let result = self.enqueue_rpc(method, params, None)?.wait().await?;
        decode_rpc_result(&result)
    }

    fn enqueue_rpc<P: Serialize>(
        &self,
        method: &'static str,
        params: &P,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<crate::transport::router::PendingRpc<'_>, DriverError> {
        self.enqueue_rpc_with_timeout(
            method,
            params,
            RpcTimeout::Bounded(self.request_timeout),
            on_response_sync,
        )
    }

    fn enqueue_rpc_with_timeout<P: Serialize>(
        &self,
        method: &'static str,
        params: &P,
        timeout: RpcTimeout,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<crate::transport::router::PendingRpc<'_>, DriverError> {
        let id = self.router.next_u64_id();
        let req = OutgoingRpcRequest {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        let bytes = serde_json::to_vec(&req).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 JSON-RPC 请求失败",
        })?;
        if bytes.len() > MAX_ACP_LINE_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_ACP_LINE_BYTES,
            });
        }
        self.router.enqueue_rpc(
            RpcCorrelationId::U64(id),
            method,
            bytes,
            timeout,
            on_response_sync,
        )
    }

    async fn shutdown(&self) -> Result<(), DriverError> {
        self.router.cancel_token().cancel();
        self.router.stdin_queue().close();
        self.router.fail_pending();

        let taken = {
            let Ok(mut guard) = self.state.lock() else {
                return Ok(());
            };
            guard.take()
        };
        let Some(mut live) = taken else {
            return Ok(());
        };

        let grace = self.shutdown_grace_timeout;
        let force = self.shutdown_force_timeout;
        let res = tokio::task::spawn_blocking(move || {
            let _ = live.group.wait_timeout(grace);
            live.terminate_and_join(force)
        })
        .await;

        match res {
            Ok(inner) => inner,
            Err(err) => Err(DriverError::ShutdownFailed {
                reason: format!("回收任务异常退出：{err}"),
            }),
        }
    }
}

impl Drop for ConnectionIo {
    fn drop(&mut self) {
        self.router.cancel_token().cancel();
        self.router.stdin_queue().close();
        self.router.fail_pending();
        if let Ok(mut guard) = self.state.lock()
            && let Some(live) = guard.take()
        {
            let _ = live.terminate_and_join(Duration::from_millis(500));
        }
    }
}

#[derive(Default)]
struct SessionCapabilities {
    load: bool,
    resume: bool,
}

impl SessionCapabilities {
    fn from_initialize(generation: AcpProtocolGeneration, result: &InitializeResult) -> Self {
        let canonical = result.agent_capabilities.as_deref();
        // Some adapters use the legacy response keys even after negotiating version 2.
        let raw = canonical.or_else(|| result.extra.get("agentCapabilities").map(Box::as_ref));
        let Some(claims) =
            raw.and_then(|raw| serde_json::from_str::<SessionClaims<'_>>(raw.get()).ok())
        else {
            return Self::default();
        };

        if generation == AcpProtocolGeneration::V2 && canonical.is_some() {
            return Self {
                load: false,
                resume: claims.session.is_some_and(is_raw_object),
            };
        }

        let resume = match claims.resume_session.map(RawValue::get) {
            Some("true") => true,
            Some("false") => false,
            _ => claims
                .session_capabilities
                .and_then(|raw| serde_json::from_str::<V1SessionClaims<'_>>(raw.get()).ok())
                .and_then(|session| session.resume)
                .is_some_and(|raw| raw.get() == "true" || is_raw_object(raw)),
        };
        Self {
            load: claims.load_session.is_some_and(|raw| raw.get() == "true"),
            resume,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionClaims<'a> {
    #[serde(borrow)]
    load_session: Option<&'a RawValue>,
    #[serde(borrow)]
    resume_session: Option<&'a RawValue>,
    #[serde(borrow)]
    session_capabilities: Option<&'a RawValue>,
    #[serde(borrow)]
    session: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct V1SessionClaims<'a> {
    #[serde(borrow)]
    resume: Option<&'a RawValue>,
}

fn is_raw_object(raw: &RawValue) -> bool {
    raw.get().starts_with('{')
}

fn spawn_stdin_writer_thread(
    mut stdin_file: File,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("acp-stdin-writer".to_owned())
        .spawn(move || {
            while let Some(line) = stdin_queue.pop_blocking() {
                if stdin_file.write_all(&line).is_err() || stdin_file.flush().is_err() {
                    cancel.cancel();
                    break;
                }
            }
            drop(stdin_file);
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdin 写线程：{err}"),
        })
}

fn spawn_stderr_reader_thread(
    mut stderr_file: File,
    router: Arc<RpcRouter>,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("acp-stderr-reader".to_owned())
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
            reason: format!("无法创建 stderr 读线程：{err}"),
        })
}

struct StdoutDispatchContext {
    runtime_handle: Handle,
    router: Arc<RpcRouter>,
    negotiated_generation: Arc<OnceLock<AcpProtocolGeneration>>,
    after_session_established: Arc<AtomicBool>,
    pending_permissions: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    pending_reverse_kinds: Arc<Mutex<HashMap<RpcCorrelationId, (u64, PendingReverseKind)>>>,
    update_tx: mpsc::Sender<AcpUpdateEvent>,
    permission_handler: Option<PermissionCallback>,
    update_observer: Option<UpdateObserver>,
    permission_router: Option<PermissionRouter>,
    elicitation_handler: Option<AcpElicitationCallback>,
    elicitation_router: Option<AcpElicitationRouter>,
    announce_elicitation_url: bool,
    unknown_reverse_request_observer: Option<UnknownReverseRequestObserver>,
    blocked_url_auth_observer: Option<BlockedUrlAuthObserver>,
}

fn spawn_stdout_reader_thread(
    mut stdout_file: File,
    mut ctx: StdoutDispatchContext,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name("acp-stdout-reader".to_owned())
        .spawn(move || {
            let cancel = ctx.router.cancel_token().clone();
            let stream_res = read_jsonl_stream(
                &mut stdout_file,
                &cancel,
                StandardAcpCodec::ALLOW_BLANK_LINES,
                |line| handle_incoming_line(&mut ctx, line),
            );
            if let Err(err) = stream_res {
                ctx.router.set_fatal_error(err);
            }
            ctx.router.cancel_token().cancel();
            ctx.router.stdin_queue().close();
            ctx.router.wait_stderr_drained();
            if let Ok(mut kinds) = ctx.pending_reverse_kinds.lock() {
                kinds.clear();
            }
            ctx.router.fail_pending();
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdout 读线程：{err}"),
        })
}

fn handle_incoming_line(ctx: &mut StdoutDispatchContext, line: &[u8]) -> Result<(), DriverError> {
    let msg = StandardAcpCodec::parse_line(line)?;
    match msg {
        IncomingRpcMessage::Response { id, outcome } => {
            let corr_id = RpcCorrelationId::from(&id);
            let mapped_outcome = outcome.map_err(|err| (err.code, err.message, "rpc"));
            ctx.router
                .complete_response(&corr_id, mapped_outcome, |code, msg, method| {
                    map_rpc_error(code, method, &msg)
                });
        }
        IncomingRpcMessage::Notification { method, params } => {
            if method == "session/update" {
                let mut event: AcpUpdateEvent = params
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw.get()).ok())
                    .ok_or(DriverError::InvalidPayload {
                        context: "无效的 session/update 载荷",
                    })?;
                event.after_session_established =
                    ctx.after_session_established.load(Ordering::Acquire);
                if let Some(observer) = &ctx.update_observer {
                    observer(&event);
                }
                let tx = &ctx.update_tx;
                let cancel = ctx.router.cancel_token();
                let _ = ctx.runtime_handle.block_on(async {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => Err(()),
                        res = tx.send(event) => res.map_err(|_| ()),
                    }
                });
            } else if method == "$/cancel_request"
                && let Some(params) = params
                && is_raw_object(&params)
                && let Ok(cancel_req) = serde_json::from_str::<CancelRequest>(params.get())
            {
                let corr_id = RpcCorrelationId::from(&cancel_req.request_id);
                let reverse_kind = ctx
                    .pending_reverse_kinds
                    .lock()
                    .ok()
                    .and_then(|mut map| map.remove(&corr_id).map(|(_, kind)| kind))
                    .unwrap_or(PendingReverseKind::Permission);
                if let Some(token) = ctx.pending_permissions.remove_by_peer_cancel(&corr_id) {
                    token.cancel();
                    if !ctx.router.cancel_token().is_cancelled() {
                        match reverse_kind {
                            PendingReverseKind::Permission => {
                                send_permission_decision(
                                    ctx.router.stdin_queue(),
                                    &cancel_req.request_id,
                                    &cancelled_permission(),
                                )?;
                            }
                            PendingReverseKind::Elicitation => {
                                let cancel_val = build_acp_elicitation_response_value(
                                    &[],
                                    &DriverElicitationDecision::Cancelled,
                                );
                                send_elicitation_response(
                                    ctx.router.stdin_queue(),
                                    &cancel_req.request_id,
                                    &cancel_val,
                                )?;
                            }
                        }
                    }
                }
            }
        }
        IncomingRpcMessage::Request { id, method, params } => {
            if method == "session/request_permission" {
                handle_permission_request(ctx, id, params);
            } else if method == "elicitation/create" {
                handle_elicitation_request(ctx, id, params);
            } else {
                send_method_not_found(ctx.router.stdin_queue(), &id);
                if let Some(observer) = &ctx.unknown_reverse_request_observer {
                    let native_session_id = extract_acp_session_id(params.as_deref());
                    observer(UnknownReverseRequestNotice {
                        method: sanitize_reverse_method_name(&method),
                        native_session_id,
                    });
                }
            }
        }
        IncomingRpcMessage::UncorrelatedError => {}
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcpSessionIdProbe<'a> {
    #[serde(borrow, default)]
    session_id: Option<&'a str>,
}

fn extract_acp_session_id(params: Option<&RawValue>) -> Option<String> {
    let raw = params?;
    let parsed: AcpSessionIdProbe<'_> = serde_json::from_str(raw.get()).ok()?;
    parsed
        .session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CancelRequest {
    request_id: JsonRpcId,
}

fn handle_permission_request(
    ctx: &StdoutDispatchContext,
    id: JsonRpcId,
    params: Option<Box<RawValue>>,
) {
    let corr_id = RpcCorrelationId::from(&id);
    if ctx.router.cancel_token().is_cancelled() || ctx.pending_permissions.contains(&corr_id) {
        return;
    }
    let Some(raw) = params else {
        send_invalid_params(ctx.router.stdin_queue(), &id);
        return;
    };
    let generation = ctx
        .negotiated_generation
        .get()
        .copied()
        .unwrap_or(AcpProtocolGeneration::preferred_highest());
    let Ok(parsed) = AcpPermissionParams::parse(&raw, generation) else {
        send_invalid_params(ctx.router.stdin_queue(), &id);
        return;
    };

    let handler = match &ctx.permission_router {
        Some(router) => router(&parsed),
        None => ctx.permission_handler.clone(),
    };
    let Some(handler) = handler else {
        let _ = send_permission_decision(ctx.router.stdin_queue(), &id, &cancelled_permission());
        return;
    };
    let cancellation = CancellationToken::new();
    let Some(seq) = ctx.pending_permissions.try_insert(&corr_id, &cancellation) else {
        return;
    };
    if let Ok(mut kinds) = ctx.pending_reverse_kinds.lock() {
        kinds.insert(corr_id.clone(), (seq, PendingReverseKind::Permission));
    }
    let (committed_tx, response_committed) = oneshot::channel();
    let req = AcpPermissionRequest {
        request_id: id.clone(),
        params: parsed,
        cancellation: cancellation.child_token(),
        response_committed,
    };

    let stdin_queue = ctx.router.stdin_queue().clone();
    let cancel = ctx.router.cancel_token().clone();
    let pending_permissions = Arc::clone(&ctx.pending_permissions);
    let pending_reverse_kinds = Arc::clone(&ctx.pending_reverse_kinds);
    ctx.runtime_handle.spawn(async move {
        let mut guard = PendingPermissionGuard::new(
            Arc::clone(&pending_permissions),
            corr_id.clone(),
            seq,
            cancellation.clone(),
        );
        let decision = tokio::select! {
            biased;
            () = cancellation.cancelled() => None,
            () = cancel.cancelled() => None,
            decision = async { handler(req).await } => Some(decision),
        };
        let committed =
            pending_permissions.complete_if_active(&corr_id, seq, &cancellation, || {
                !cancel.is_cancelled()
                    && decision.is_some_and(|decision| {
                        send_permission_decision(&stdin_queue, &id, &decision).is_ok()
                    })
            });
        if let Ok(mut kinds) = pending_reverse_kinds.lock()
            && kinds.get(&corr_id).is_some_and(|(s, _)| *s == seq)
        {
            kinds.remove(&corr_id);
        }
        guard.disarm();
        if !committed {
            cancellation.cancel();
        }
        let _ = committed_tx.send(committed);
    });
}

fn resolve_elicitation_payload(
    ctx: &StdoutDispatchContext,
    id: &JsonRpcId,
    parsed_params: &AcpElicitationParams,
    outcome: AcpElicitationParseOutcome,
) -> Option<(
    AcpElicitationPayload,
    Vec<crate::elicitation::DriverElicitationQuestion>,
)> {
    match outcome {
        AcpElicitationParseOutcome::Normalized {
            questions,
            allow_custom_input,
        } => Some((
            AcpElicitationPayload::Form {
                questions: questions.clone(),
                allow_custom_input,
            },
            questions,
        )),
        AcpElicitationParseOutcome::UrlAuth {
            validated_url,
            message,
            upstream_elicitation_id,
        } => {
            if !ctx.announce_elicitation_url {
                let cancel_val = build_acp_elicitation_response_value(
                    &[],
                    &DriverElicitationDecision::Cancelled,
                );
                let _ = send_elicitation_response(ctx.router.stdin_queue(), id, &cancel_val);
                return None;
            }
            Some((
                AcpElicitationPayload::UrlAuth {
                    validated_url,
                    message,
                    upstream_elicitation_id,
                },
                Vec::new(),
            ))
        }
        AcpElicitationParseOutcome::BlockedUrlAuth { reason } => {
            let cancel_val =
                build_acp_elicitation_response_value(&[], &DriverElicitationDecision::Cancelled);
            let _ = send_elicitation_response(ctx.router.stdin_queue(), id, &cancel_val);
            if let Some(observer) = &ctx.blocked_url_auth_observer {
                let native_session_id = {
                    let trimmed = parsed_params.session_id.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                };
                observer(BlockedUrlAuthNotice {
                    reason,
                    native_session_id,
                });
            }
            None
        }
        AcpElicitationParseOutcome::UnsupportedMode => {
            let cancel_val =
                build_acp_elicitation_response_value(&[], &DriverElicitationDecision::Cancelled);
            let _ = send_elicitation_response(ctx.router.stdin_queue(), id, &cancel_val);
            None
        }
    }
}

fn handle_elicitation_request(
    ctx: &StdoutDispatchContext,
    id: JsonRpcId,
    params: Option<Box<RawValue>>,
) {
    let corr_id = RpcCorrelationId::from(&id);
    if ctx.router.cancel_token().is_cancelled() || ctx.pending_permissions.contains(&corr_id) {
        return;
    }
    let Some(raw) = params else {
        send_invalid_params(ctx.router.stdin_queue(), &id);
        return;
    };
    let Ok((parsed_params, outcome)) = parse_acp_elicitation_params(&raw) else {
        send_invalid_params(ctx.router.stdin_queue(), &id);
        return;
    };
    let Some((payload, form_questions_for_response)) =
        resolve_elicitation_payload(ctx, &id, &parsed_params, outcome)
    else {
        return;
    };

    let handler = match &ctx.elicitation_router {
        Some(router) => router(&parsed_params),
        None => ctx.elicitation_handler.clone(),
    };
    let Some(handler) = handler else {
        let cancel_val =
            build_acp_elicitation_response_value(&[], &DriverElicitationDecision::Cancelled);
        let _ = send_elicitation_response(ctx.router.stdin_queue(), &id, &cancel_val);
        return;
    };

    let cancellation = CancellationToken::new();
    let Some(seq) = ctx.pending_permissions.try_insert(&corr_id, &cancellation) else {
        return;
    };
    if let Ok(mut kinds) = ctx.pending_reverse_kinds.lock() {
        kinds.insert(corr_id.clone(), (seq, PendingReverseKind::Elicitation));
    }
    let (committed_tx, response_committed) = oneshot::channel();
    let req = AcpElicitationRequest {
        request_id: id.clone(),
        params: parsed_params,
        payload,
        cancellation: cancellation.child_token(),
        response_committed,
    };

    let stdin_queue = ctx.router.stdin_queue().clone();
    let cancel = ctx.router.cancel_token().clone();
    let pending_permissions = Arc::clone(&ctx.pending_permissions);
    let pending_reverse_kinds = Arc::clone(&ctx.pending_reverse_kinds);
    ctx.runtime_handle.spawn(async move {
        let mut guard = PendingPermissionGuard::new(
            Arc::clone(&pending_permissions),
            corr_id.clone(),
            seq,
            cancellation.clone(),
        );
        let decision = tokio::select! {
            biased;
            () = cancellation.cancelled() => None,
            () = cancel.cancelled() => None,
            decision = async { handler(req).await } => Some(decision),
        };
        let committed =
            pending_permissions.complete_if_active(&corr_id, seq, &cancellation, || {
                !cancel.is_cancelled()
                    && decision.is_some_and(|decision| {
                        let resp_val = build_acp_elicitation_response_value(
                            &form_questions_for_response,
                            &decision,
                        );
                        send_elicitation_response(&stdin_queue, &id, &resp_val).is_ok()
                    })
            });
        if let Ok(mut kinds) = pending_reverse_kinds.lock()
            && kinds.get(&corr_id).is_some_and(|(s, _)| *s == seq)
        {
            kinds.remove(&corr_id);
        }
        guard.disarm();
        if !committed {
            cancellation.cancel();
        }
        let _ = committed_tx.send(committed);
    });
}

fn cancelled_permission() -> AcpPermissionDecision {
    AcpPermissionDecision {
        outcome: PermissionDecisionOutcome::Cancelled,
        extra: BTreeMap::new(),
    }
}

fn send_permission_decision(
    stdin_queue: &StdinWriterQueue,
    id: &JsonRpcId,
    decision: &AcpPermissionDecision,
) -> Result<(), DriverError> {
    let resp = OutgoingRpcResponse {
        jsonrpc: "2.0",
        id,
        result: decision,
    };
    let bytes = serde_json::to_vec(&resp).map_err(|_| DriverError::InvalidPayload {
        context: "序列化权限响应失败",
    })?;
    stdin_queue.push_line(bytes)
}

fn send_elicitation_response(
    stdin_queue: &StdinWriterQueue,
    id: &JsonRpcId,
    result_val: &serde_json::Value,
) -> Result<(), DriverError> {
    let resp = OutgoingRpcResponse {
        jsonrpc: "2.0",
        id,
        result: result_val,
    };
    let bytes = serde_json::to_vec(&resp).map_err(|_| DriverError::InvalidPayload {
        context: "序列化结构化提问响应失败",
    })?;
    if bytes.len() > MAX_ACP_LINE_BYTES {
        return Err(DriverError::LineTooLarge {
            limit: MAX_ACP_LINE_BYTES,
        });
    }
    stdin_queue.push_line(bytes)
}

fn send_method_not_found(stdin_queue: &StdinWriterQueue, id: &JsonRpcId) {
    let resp = OutgoingRpcErrorResponse {
        jsonrpc: "2.0",
        id,
        error: RpcErrorObject {
            code: JSONRPC_METHOD_NOT_FOUND,
            message: "Method not found",
        },
    };
    if let Ok(bytes) = serde_json::to_vec(&resp) {
        let _ = stdin_queue.push_line(bytes);
    }
}

fn send_invalid_params(stdin_queue: &StdinWriterQueue, id: &JsonRpcId) {
    let resp = OutgoingRpcErrorResponse {
        jsonrpc: "2.0",
        id,
        error: RpcErrorObject {
            code: -32602,
            message: "Invalid params",
        },
    };
    if let Ok(bytes) = serde_json::to_vec(&resp) {
        let _ = stdin_queue.push_line(bytes);
    }
}

fn map_rpc_error(code: i64, method: &'static str, raw_message: &str) -> DriverError {
    if code == JSONRPC_METHOD_NOT_FOUND {
        return DriverError::CapabilityUnsupported {
            capability: method.to_owned(),
        };
    }
    let hint = DriverError::classify_code_and_text(code, raw_message);
    let message = hint.safe_label().unwrap_or("对端拒绝请求").to_owned();
    DriverError::JsonRpcError {
        code,
        hint,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pending_permission_registry_syncs_watch_and_recovers_on_panic_drop() {
        let registry = Arc::new(PendingPermissionRegistry::default());
        let mut rx = registry.subscribe();
        assert_eq!(*rx.borrow_and_update(), 0);

        let k1 = RpcCorrelationId::U64(1);
        let t1 = CancellationToken::new();
        let seq1 = registry.try_insert(&k1, &t1).expect("insert 1");
        assert_eq!(*rx.borrow_and_update(), 1);

        // 相同 ID 不得重复插入。
        assert!(registry.try_insert(&k1, &t1).is_none());
        assert_eq!(*rx.borrow_and_update(), 1);

        let k2 = RpcCorrelationId::Str(Box::from("two"));
        let t2 = CancellationToken::new();
        let _seq2 = registry.try_insert(&k2, &t2).expect("insert 2");
        assert_eq!(*rx.borrow_and_update(), 2);

        // 对端取消与显式完成同步递减。
        assert!(registry.remove_by_peer_cancel(&k2).is_some());
        assert_eq!(*rx.borrow_and_update(), 1);

        // 异步回调异常终止（panic）时 Drop 守卫必须回收计数并取消令牌。
        let reg_panic = Arc::clone(&registry);
        let t1_clone = t1.clone();
        let k1_clone = k1.clone();
        let handle = tokio::spawn(async move {
            let _guard = PendingPermissionGuard::new(reg_panic, k1_clone, seq1, t1_clone);
            panic!("模拟回调任务异常退出");
        });
        assert!(handle.await.is_err());
        assert!(t1.is_cancelled());
        assert_eq!(*rx.borrow_and_update(), 0);

        // 验证 seq 隔离：如果 ID 被新请求复用，旧 seq 的 Drop 守卫不得误删新槽位。
        let t_new = CancellationToken::new();
        let _seq_new = registry.try_insert(&k1, &t_new).expect("reuse id 1");
        assert_eq!(*rx.borrow_and_update(), 1);
        registry.remove_if_seq(&k1, seq1);
        assert_eq!(*rx.borrow_and_update(), 1);
        registry.clear_all();
        assert!(t_new.is_cancelled());
        assert_eq!(*rx.borrow_and_update(), 0);
    }
}
