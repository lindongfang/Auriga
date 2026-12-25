//! ACP 受管进程异步连接引擎、三线程同步管道桥接与防 OOM 换行读取。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};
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
use crate::transport::router::{
    OnResponseSync, PendingPermissionGuard, PendingPermissionRegistry, RpcCorrelationId, RpcRouter,
    RpcTimeout, StdinWriterQueue, WireDialect, WireEnvelopeCodec,
};
use crate::transport::rpc::RpcTransport;
use crate::transport::runtime::{StdioPipeConfig, StdioPipeHandler};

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
    transport: RpcTransport,
    session_established_observer: Option<SessionEstablishedObserver>,
    negotiated_generation: Arc<OnceLock<AcpProtocolGeneration>>,
    after_session_established: Arc<AtomicBool>,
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

    let negotiated_generation = Arc::new(OnceLock::new());
    let after_session_established = Arc::new(AtomicBool::new(false));
    let (update_tx, update_rx) = mpsc::channel(config.event_channel_capacity.max(16));

    let announce_elicitation_form =
        config.elicitation_handler.is_some() || config.elicitation_router.is_some();
    let announce_elicitation_url = announce_elicitation_form && config.announce_elicitation_url;
    let pending_reverse_kinds = Arc::new(Mutex::new(HashMap::new()));

    let mut pipe_cfg = StdioPipeConfig::new(config.spec, WireDialect::StandardJsonRpc2, "acp");
    pipe_cfg.stdin_queue_capacity = STDIN_QUEUE_CAPACITY;
    pipe_cfg.allow_blank_lines = StandardAcpCodec::ALLOW_BLANK_LINES;
    pipe_cfg.shutdown_grace_timeout = config.shutdown_grace_timeout;
    pipe_cfg.shutdown_force_timeout = config.shutdown_force_timeout;
    pipe_cfg.drop_force_timeout = Duration::from_millis(500);

    let permission_handler = config.permission_handler;
    let update_observer = config.update_observer;
    let permission_router = config.permission_router;
    let elicitation_handler = config.elicitation_handler;
    let elicitation_router = config.elicitation_router;
    let unknown_reverse_request_observer = config.unknown_reverse_request_observer;
    let blocked_url_auth_observer = config.blocked_url_auth_observer;
    let ctx_generation = Arc::clone(&negotiated_generation);
    let ctx_established = Arc::clone(&after_session_established);

    let transport = RpcTransport::spawn(registry, pipe_cfg, |runtime_handle, router| {
        let pending_permissions = Arc::clone(router.pending_permissions());
        StdoutDispatchContext {
            runtime_handle,
            router,
            negotiated_generation: ctx_generation,
            after_session_established: ctx_established,
            pending_permissions,
            pending_reverse_kinds,
            update_tx,
            permission_handler,
            update_observer,
            permission_router,
            elicitation_handler,
            elicitation_router,
            announce_elicitation_url,
            unknown_reverse_request_observer,
            blocked_url_auth_observer,
        }
    })
    .await?;

    let io = ConnectionIo {
        request_timeout: config.request_timeout,
        transport,
        session_established_observer: config.session_established_observer,
        negotiated_generation: Arc::clone(&negotiated_generation),
        after_session_established,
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
        self.io.transport.subscribe_pending_permissions()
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
            supports_list_sessions: self.session_capabilities.list,
        }
    }

    /// 非阻塞检查当前 ACP 连接通道与受管子进程是否仍存活。
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.io.transport.is_alive()
    }

    /// 返回导致更新流关闭的传输错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.io.transport.transport_error()
    }

    /// 返回受管主进程的操作系统 PID（若连接尚未关闭）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.io.transport.pid()
    }

    /// 非阻塞检查当前连接是否仍有待决出站 RPC 请求槽位未释放。
    #[must_use]
    pub fn has_pending_requests(&self) -> bool {
        self.io.transport.has_pending_requests()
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
            SessionPromptParams::METHOD,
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
            .transport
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
        let router = self.transport.router();
        let id = router.next_u64_id();
        let req = OutgoingRpcRequest::new(id, method, params);
        let bytes = serde_json::to_vec(&req).map_err(|_| DriverError::InvalidPayload {
            context: "序列化 JSON-RPC 请求失败",
        })?;
        if bytes.len() > MAX_ACP_LINE_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_ACP_LINE_BYTES,
            });
        }
        router.enqueue_rpc(
            RpcCorrelationId::U64(id),
            method,
            bytes,
            timeout,
            on_response_sync,
        )
    }

    async fn shutdown(&self) -> Result<(), DriverError> {
        self.transport.shutdown().await
    }
}

#[derive(Default)]
struct SessionCapabilities {
    load: bool,
    resume: bool,
    list: bool,
}

fn parses_session_cap_enabled(raw: Option<&RawValue>) -> bool {
    raw.is_some_and(|v| v.get() == "true" || is_raw_object(v))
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

        let list_from_caps = claims.list_sessions.is_some_and(|raw| raw.get() == "true")
            || parses_session_cap_enabled(
                claims
                    .session_capabilities
                    .and_then(|raw| serde_json::from_str::<V1SessionClaims<'_>>(raw.get()).ok())
                    .and_then(|session| session.list),
            )
            || parses_session_cap_enabled(
                claims
                    .session
                    .and_then(|raw| serde_json::from_str::<V1SessionClaims<'_>>(raw.get()).ok())
                    .and_then(|session| session.list),
            );

        if generation == AcpProtocolGeneration::V2 && canonical.is_some() {
            return Self {
                load: false,
                resume: claims.session.is_some_and(is_raw_object),
                list: list_from_caps,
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
            list: list_from_caps,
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
    list_sessions: Option<&'a RawValue>,
    #[serde(borrow)]
    session_capabilities: Option<&'a RawValue>,
    #[serde(borrow)]
    session: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct V1SessionClaims<'a> {
    #[serde(borrow)]
    resume: Option<&'a RawValue>,
    #[serde(borrow)]
    list: Option<&'a RawValue>,
}

fn is_raw_object(raw: &RawValue) -> bool {
    raw.get().starts_with('{')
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

impl StdioPipeHandler for StdoutDispatchContext {
    fn on_frame(&mut self, frame: &[u8]) -> Result<(), DriverError> {
        handle_incoming_line(self, frame)
    }

    fn on_closed(&mut self, _error: &DriverError) {
        if let Ok(mut kinds) = self.pending_reverse_kinds.lock() {
            kinds.clear();
        }
    }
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

    #[test]
    fn redact_mapped_rpc_errors() {
        use crate::DriverErrorHint;
        for (code, hint) in [
            (-32601, DriverErrorHint::None),
            (401, DriverErrorHint::AuthInvalid),
            (402, DriverErrorHint::QuotaExceeded),
            (403, DriverErrorHint::PolicyRestricted),
            (429, DriverErrorHint::RateLimited),
            (-1, DriverErrorHint::None),
        ] {
            let suffix = if code == -32601 { "quota" } else { "ordinary" };
            let raw = format!("hdzmessage\n\t{} {suffix}", "x".repeat(5000));
            let error = map_rpc_error(code, "session/prompt", &raw);
            assert_eq!(
                matches!(error, DriverError::CapabilityUnsupported { .. }),
                code == -32601
            );
            crate::redact::check_error(&error, hint);
        }
    }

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

    #[test]
    fn acp_061_session_capabilities_parses_list_and_preserves_v2_load_invariant() {
        let make_init = |caps_json: Option<&str>, v1_caps_json: Option<&str>| InitializeResult {
            protocol_version: 2,
            agent_info: None,
            agent_capabilities: caps_json
                .map(|s| serde_json::value::RawValue::from_string(s.to_owned()).expect("raw")),
            extra: v1_caps_json
                .map(|v1| {
                    let mut map = std::collections::BTreeMap::new();
                    map.insert(
                        "agentCapabilities".to_owned(),
                        serde_json::value::RawValue::from_string(v1.to_owned()).expect("raw"),
                    );
                    map
                })
                .unwrap_or_default(),
        };

        // 1. v2 capabilities: {"session": {}} 维持 load == false, resume == true, list == false
        let v2_empty = make_init(Some(r#"{"session":{}}"#), None);
        let caps = SessionCapabilities::from_initialize(AcpProtocolGeneration::V2, &v2_empty);
        assert!(!caps.load);
        assert!(caps.resume);
        assert!(!caps.list);

        // 2. v2 capabilities: {"session": {"list": {}}} 与 listSessions 均解析出 list == true
        let v2_list_obj = make_init(Some(r#"{"session":{"list":{}}}"#), None);
        let caps = SessionCapabilities::from_initialize(AcpProtocolGeneration::V2, &v2_list_obj);
        assert!(!caps.load);
        assert!(caps.resume);
        assert!(caps.list);

        let v2_list_bool = make_init(Some(r#"{"listSessions":true,"session":{}}"#), None);
        let caps = SessionCapabilities::from_initialize(AcpProtocolGeneration::V2, &v2_list_bool);
        assert!(caps.list);

        // 3. v1 agentCapabilities: loadSession + sessionCapabilities.{resume,list}
        let v1_rich = make_init(
            None,
            Some(r#"{"loadSession":true,"sessionCapabilities":{"resume":{},"list":{}}}"#),
        );
        let caps = SessionCapabilities::from_initialize(AcpProtocolGeneration::V1, &v1_rich);
        assert!(caps.load);
        assert!(caps.resume);
        assert!(caps.list);

        // 4. 省略能力字段保守全 false
        let omitted = make_init(None, None);
        let caps = SessionCapabilities::from_initialize(AcpProtocolGeneration::V2, &omitted);
        assert!(!caps.load);
        assert!(!caps.resume);
        assert!(!caps.list);
    }

    fn dispatch_invalid_elicitations_for_acp045(ctx: &StdoutDispatchContext) {
        handle_elicitation_request(ctx, JsonRpcId::Number(101), None);
        for (id, payload) in [
            (
                102,
                r#"{"sessionId":"   ","mode":"form","message":"blank sid"}"#,
            ),
            (
                105,
                r#"{"sessionId":"s1","mode":"unsupported-mode","message":"bad mode"}"#,
            ),
            (
                103,
                r#"{"sessionId":"s1","mode":"url","message":"bad","url":"javascript:alert(1)"}"#,
            ),
            (
                104,
                r#"{"sessionId":"s1","mode":"url","message":"unannounced","url":"https://example.com/auth"}"#,
            ),
        ] {
            let raw = serde_json::value::RawValue::from_string(payload.to_owned()).expect("raw");
            handle_elicitation_request(ctx, JsonRpcId::Number(id), Some(raw));
        }
    }

    #[tokio::test]
    async fn acp_045_elicitation_rejects_invalid_and_reports_uncommitted_on_broken_pipe() {
        use std::sync::atomic::Ordering;

        let router = Arc::new(RpcRouter::new(16, CancellationToken::new()));
        let pending_permissions = Arc::clone(router.pending_permissions());
        let mut pending_rx = router.subscribe_pending_permissions();
        let pending_reverse_kinds = Arc::new(Mutex::new(HashMap::new()));
        let (update_tx, _update_rx) = mpsc::channel(8);

        let handler_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let blocked_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (started_tx, started_rx) =
            oneshot::channel::<(CancellationToken, oneshot::Receiver<bool>)>();
        let started_slot = Arc::new(Mutex::new(Some(started_tx)));
        let (release_tx, release_rx) = oneshot::channel::<()>();
        let release_slot = Arc::new(Mutex::new(Some(release_rx)));

        let handler_hits_cb = Arc::clone(&handler_hits);
        let elicitation_handler: AcpElicitationCallback = Arc::new(move |req| {
            handler_hits_cb.fetch_add(1, Ordering::SeqCst);
            let started_slot = Arc::clone(&started_slot);
            let release_slot = Arc::clone(&release_slot);
            Box::pin(async move {
                let AcpElicitationRequest {
                    cancellation,
                    response_committed,
                    ..
                } = req;
                if let Ok(mut guard) = started_slot.lock()
                    && let Some(tx) = guard.take()
                {
                    let _ = tx.send((cancellation, response_committed));
                }
                if let Some(rx) = release_slot.lock().ok().and_then(|mut g| g.take()) {
                    let _ = rx.await;
                }
                DriverElicitationDecision::Submit {
                    answers: vec![crate::elicitation::DriverElicitationAnswer {
                        question_id: "env".to_owned(),
                        selected_option_ids: vec!["staging".to_owned()],
                    }],
                    custom_note: None,
                }
            })
        });
        let blocked_hits_cb = Arc::clone(&blocked_hits);
        let ctx = StdoutDispatchContext {
            runtime_handle: Handle::current(),
            router: Arc::clone(&router),
            negotiated_generation: Arc::new(OnceLock::new()),
            after_session_established: Arc::new(AtomicBool::new(true)),
            pending_permissions,
            pending_reverse_kinds: Arc::clone(&pending_reverse_kinds),
            update_tx,
            permission_handler: None,
            update_observer: None,
            permission_router: None,
            elicitation_handler: Some(elicitation_handler),
            elicitation_router: None,
            announce_elicitation_url: false,
            unknown_reverse_request_observer: None,
            blocked_url_auth_observer: Some(Arc::new(move |_| {
                blocked_hits_cb.fetch_add(1, Ordering::SeqCst);
            })),
        };

        // 1. 非法或受阻请求均不得递增 pending_permissions，也不得调用业务回调。
        dispatch_invalid_elicitations_for_acp045(&ctx);
        assert_eq!(*pending_rx.borrow_and_update(), 0);
        assert_eq!(handler_hits.load(Ordering::SeqCst), 0);
        assert_eq!(blocked_hits.load(Ordering::SeqCst), 1);

        // 2. 合法表单请求入队后关闭 stdin 写队列模拟写管道失败，必须回报 response_committed == false 并清零待决计数。
        let valid_form = serde_json::value::RawValue::from_string(
            r#"{"sessionId":"s1","mode":"form","message":"choose env","requestedSchema":{"type":"object","properties":{"env":{"type":"string","enum":["staging","prod"]}}}}"#
                .to_owned(),
        )
        .expect("raw valid form");
        handle_elicitation_request(&ctx, JsonRpcId::Number(200), Some(valid_form));

        let (req_cancel, committed_rx) = tokio::time::timeout(Duration::from_secs(2), started_rx)
            .await
            .expect("handler started timeout")
            .expect("handler started recv");
        assert_eq!(handler_hits.load(Ordering::SeqCst), 1);
        assert_eq!(*pending_rx.borrow_and_update(), 1);

        router.stdin_queue().close();
        let _ = release_tx.send(());

        let committed = tokio::time::timeout(Duration::from_secs(2), committed_rx)
            .await
            .expect("response_committed timeout")
            .expect("response_committed recv");
        assert!(!committed, "写管道失败时 response_committed 必须为 false");
        assert!(req_cancel.is_cancelled(), "回滚后关联取消令牌必须置位");
        tokio::time::timeout(Duration::from_secs(2), pending_rx.wait_for(|&n| n == 0))
            .await
            .expect("pending_permissions zero timeout")
            .expect("pending_permissions watch open");
        assert!(pending_reverse_kinds.lock().expect("lock").is_empty());
    }
}
