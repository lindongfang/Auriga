//! ACP 受管进程异步连接引擎、三线程同步管道桥接与防 OOM 换行读取。

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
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

use crate::error::{AcpDriverError, classify_acp_risk_signal};
use crate::protocol::{
    AcpNegotiatedInfo, AcpPermissionDecision, AcpPermissionParams, AcpPermissionRequest,
    AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration, AcpUpdateEvent, ClientInfo,
    IncomingRpcMessage, InitializeParams, InitializeResult, JSONRPC_METHOD_NOT_FOUND, JsonRpcId,
    MAX_ACP_LINE_BYTES, OutgoingRpcErrorResponse, OutgoingRpcNotification, OutgoingRpcRequest,
    OutgoingRpcResponse, PermissionDecisionOutcome, RpcErrorObject, SessionCancelParams,
    SessionCreated, SessionDeleteParams, SessionDeleteResult, SessionListParams, SessionListResult,
    SessionLoadParams, SessionNewParams, SessionPromptParams, SessionResumeParams, SessionResumed,
    parse_incoming_rpc_line,
};
use crate::spawner::spawn_managed_process_async;

/// 有界输入写队列最大帧数。
const STDIN_QUEUE_CAPACITY: usize = 256;
/// `stdout` 每次系统读调用块大小（`16 KiB`）。
const STDOUT_READ_CHUNK_BYTES: usize = 16 * 1024;
/// 有界 `stderr` 尾缓冲最大保留字节数（`4 KiB`）。
const MAX_STDERR_TAIL_BYTES: usize = 4096;
/// `stdout` EOF 后等待 `stderr` 排空的有限最大窗口（`50 ms`）。
const STDERR_DRAIN_WAIT_MAX: Duration = Duration::from_millis(50);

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
        }
    }
}

/// 带显式关闭标志的有界同步写队列（避免阻塞 Tokio worker 及 `shutdown()` `join()` 死锁）。
struct StdinQueueState {
    queue: VecDeque<Vec<u8>>,
    closed: bool,
    max_capacity: usize,
}

#[derive(Clone)]
struct StdinWriterQueue {
    inner: Arc<(Mutex<StdinQueueState>, Condvar)>,
}

impl StdinWriterQueue {
    fn new(max_capacity: usize) -> Self {
        Self {
            inner: Arc::new((
                Mutex::new(StdinQueueState {
                    queue: VecDeque::new(),
                    closed: false,
                    max_capacity,
                }),
                Condvar::new(),
            )),
        }
    }

    fn push_line(&self, mut line: Vec<u8>) -> Result<(), AcpDriverError> {
        line.push(b'\n');
        let (lock, cv) = &*self.inner;
        let Ok(mut state) = lock.lock() else {
            return Err(AcpDriverError::TransportClosed {
                stderr_summary: None,
            });
        };
        if state.closed || state.queue.len() >= state.max_capacity {
            return Err(AcpDriverError::TransportClosed {
                stderr_summary: None,
            });
        }
        state.queue.push_back(line);
        cv.notify_one();
        Ok(())
    }

    fn close(&self) {
        let (lock, cv) = &*self.inner;
        if let Ok(mut state) = lock.lock() {
            state.closed = true;
            state.queue.clear();
            cv.notify_all();
        }
    }

    fn pop_blocking(&self) -> Option<Vec<u8>> {
        let (lock, cv) = &*self.inner;
        let mut state = lock.lock().ok()?;
        loop {
            if state.closed {
                return None;
            }
            if let Some(msg) = state.queue.pop_front() {
                return Some(msg);
            }
            state = cv.wait(state).ok()?;
        }
    }
}

type RpcResult<T> = Result<T, AcpDriverError>;
type PendingRpcMap = Mutex<HashMap<u64, PendingRpcSender>>;

/// 在途待决反向权限审批注册表。
///
/// 所有对内部映射表的插入、移除与清空操作，均在同一把 `Mutex` 锁作用域内计算最新
/// `entries.len()` 并调用 `count_tx.send_replace(count)`，保证多线程下的计数一致性。
struct PendingPermissionRegistry {
    next_seq: AtomicU64,
    entries: Mutex<HashMap<JsonRpcId, (u64, CancellationToken)>>,
    count_tx: watch::Sender<usize>,
}

impl Default for PendingPermissionRegistry {
    fn default() -> Self {
        Self {
            next_seq: AtomicU64::new(1),
            entries: Mutex::new(HashMap::new()),
            count_tx: watch::Sender::new(0),
        }
    }
}

impl PendingPermissionRegistry {
    fn subscribe(&self) -> watch::Receiver<usize> {
        self.count_tx.subscribe()
    }

    fn contains(&self, id: &JsonRpcId) -> bool {
        self.entries
            .lock()
            .is_ok_and(|entries| entries.contains_key(id))
    }

    /// 尝试登记一条新的在途权限请求；若同名 `id` 已存在则返回 `None`。
    fn try_insert(&self, id: &JsonRpcId, cancellation: &CancellationToken) -> Option<u64> {
        let mut entries = self.entries.lock().ok()?;
        if entries.contains_key(id) {
            return None;
        }
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        entries.insert(id.clone(), (seq, cancellation.clone()));
        self.count_tx.send_replace(entries.len());
        Some(seq)
    }

    /// 对端发来 `$/cancel_request` 时按 `id` 移除并同步刷新计数。
    fn remove_by_peer_cancel(&self, id: &JsonRpcId) -> Option<CancellationToken> {
        let mut entries = self.entries.lock().ok()?;
        let (_, token) = entries.remove(id)?;
        self.count_tx.send_replace(entries.len());
        Some(token)
    }

    /// 在同一把锁内校验令牌并完成回调提交；一旦成功提交或发现已被取消即同步移除并刷新计数。
    fn complete_if_active(
        &self,
        id: &JsonRpcId,
        seq: u64,
        cancellation: &CancellationToken,
        try_send: impl FnOnce() -> bool,
    ) -> bool {
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        if cancellation.is_cancelled() {
            if entries.get(id).is_some_and(|(s, _)| *s == seq) {
                entries.remove(id);
                self.count_tx.send_replace(entries.len());
            }
            return false;
        }
        let Some((current_seq, _)) = entries.get(id) else {
            return false;
        };
        if *current_seq != seq {
            return false;
        }
        entries.remove(id);
        self.count_tx.send_replace(entries.len());
        try_send()
    }

    /// 供异步任务 `Drop` 守卫使用：仅当仍持有同 `seq` 槽位时移除并归还计数（防 ID 重用误删）。
    fn remove_if_seq(&self, id: &JsonRpcId, seq: u64) {
        if let Ok(mut entries) = self.entries.lock()
            && entries.get(id).is_some_and(|(s, _)| *s == seq)
        {
            entries.remove(id);
            self.count_tx.send_replace(entries.len());
        }
    }

    /// 传输关闭或连接停机时清空全部待决权限并通知计数归零。
    fn clear_all(&self) {
        if let Ok(mut entries) = self.entries.lock()
            && !entries.is_empty()
        {
            for (_, (_, token)) in entries.drain() {
                token.cancel();
            }
            self.count_tx.send_replace(0);
        }
    }
}

struct PendingPermissionGuard {
    registry: Arc<PendingPermissionRegistry>,
    id: JsonRpcId,
    seq: u64,
    cancellation: CancellationToken,
    armed: bool,
}

impl PendingPermissionGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PendingPermissionGuard {
    fn drop(&mut self) {
        if self.armed {
            self.cancellation.cancel();
            self.registry.remove_if_seq(&self.id, self.seq);
        }
    }
}

struct PendingRpcSender {
    method: &'static str,
    response: PendingRpcResponse,
}

enum PendingRpcResponse {
    Raw(oneshot::Sender<RpcResult<Box<RawValue>>>),
    SessionCreated(oneshot::Sender<RpcResult<SessionCreated>>),
    SessionRestored(oneshot::Sender<RpcResult<SessionResumed>>, String),
}

impl PendingRpcResponse {
    fn complete(self, outcome: RpcResult<Box<RawValue>>, ctx: Option<&mut StdoutReaderContext>) {
        match self {
            Self::Raw(tx) => {
                let _ = tx.send(outcome);
            }
            Self::SessionCreated(tx) => {
                let result = outcome.and_then(|raw| decode_rpc_result::<SessionCreated>(&raw));
                if let (Some(ctx), Ok(created)) = (ctx, &result) {
                    ctx.observe_session(&created.session_id);
                }
                let _ = tx.send(result);
            }
            Self::SessionRestored(tx, requested_id) => {
                let result = outcome.and_then(|raw| decode_rpc_result::<SessionResumed>(&raw));
                if let (Some(ctx), Ok(restored)) = (ctx, &result) {
                    ctx.observe_session(restored.session_id.as_deref().unwrap_or(&requested_id));
                }
                let _ = tx.send(result);
            }
        }
    }
}

fn decode_rpc_result<R: serde::de::DeserializeOwned>(raw: &RawValue) -> RpcResult<R> {
    serde_json::from_str(raw.get()).map_err(|_| AcpDriverError::InvalidPayload {
        context: "反序列化 ACP 响应结果失败",
    })
}

struct PendingRpc<'a, R> {
    id: u64,
    connection: &'a ConnectionIo,
    rx: oneshot::Receiver<RpcResult<R>>,
    deadline: Option<tokio::time::Instant>,
    method: &'static str,
}

impl<R> PendingRpc<'_, R> {
    async fn wait(mut self) -> RpcResult<R> {
        match self.deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, &mut self.rx).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err(self.connection.transport.error()),
                Err(_) => Err(AcpDriverError::Timeout {
                    operation: self.method,
                }),
            },
            None => match (&mut self.rx).await {
                Ok(outcome) => outcome,
                Err(_) => Err(self.connection.transport.error()),
            },
        }
    }
}

impl<R> Drop for PendingRpc<'_, R> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.connection.transport.pending.lock() {
            map.remove(&self.id);
        }
    }
}

#[derive(Default)]
struct Transport {
    pending: PendingRpcMap,
    pending_permissions: Arc<PendingPermissionRegistry>,
    session_established_observer: Option<SessionEstablishedObserver>,
    fatal_error: OnceLock<AcpDriverError>,
    stderr_seen: AtomicBool,
    stderr_done: AtomicBool,
    stderr_tail: Mutex<VecDeque<u8>>,
}

impl Transport {
    fn push_stderr_chunk(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.stderr_seen.store(true, Ordering::Relaxed);
        let Ok(mut tail) = self.stderr_tail.lock() else {
            return;
        };
        if bytes.len() >= MAX_STDERR_TAIL_BYTES {
            tail.clear();
            tail.extend(&bytes[bytes.len() - MAX_STDERR_TAIL_BYTES..]);
            return;
        }
        let overflow = (tail.len() + bytes.len()).saturating_sub(MAX_STDERR_TAIL_BYTES);
        for _ in 0..overflow {
            let _ = tail.pop_front();
        }
        tail.extend(bytes);
    }

    fn stderr_risk_summary(&self) -> Option<String> {
        if !self.stderr_seen.load(Ordering::Relaxed) {
            return None;
        }
        let text = self.stderr_tail.lock().ok().map(|tail| {
            let bytes: Vec<u8> = tail.iter().copied().collect();
            String::from_utf8_lossy(&bytes).into_owned()
        });
        if let Some(raw) = text.as_deref()
            && let Some(signal) = classify_acp_risk_signal(None, raw)
        {
            return Some(signal.safe_label().to_owned());
        }
        Some("Harness 在 stderr 上输出了诊断".to_owned())
    }

    fn wait_stderr_drained(&self) {
        let deadline = std::time::Instant::now() + STDERR_DRAIN_WAIT_MAX;
        while !self.stderr_done.load(Ordering::Acquire) {
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn error(&self) -> AcpDriverError {
        self.fatal_error
            .get()
            .cloned()
            .unwrap_or_else(|| AcpDriverError::TransportClosed {
                stderr_summary: self.stderr_risk_summary(),
            })
    }

    fn fail_pending(&self) {
        self.pending_permissions.clear_all();
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        if !pending.is_empty() {
            let error = self.error();
            for (_, sender) in pending.drain() {
                sender.response.complete(Err(error.clone()), None);
            }
        }
    }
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
    next_id: AtomicU64,
    cancel: CancellationToken,
    stdin_queue: StdinWriterQueue,
    transport: Arc<Transport>,
    state: Mutex<Option<LiveResources>>,
}

struct LiveResources {
    group: ManagedProcessGroup,
    writer_thread: JoinHandle<()>,
    stdout_thread: JoinHandle<()>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl LiveResources {
    fn terminate_and_join(mut self, force: Duration) -> Result<(), AcpDriverError> {
        // If the process tree did not exit, its pipes may still hold the I/O threads open.
        self.group
            .terminate_and_wait(force)
            .map_err(|err| AcpDriverError::ShutdownFailed {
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
/// 进程拉起失败、协议握手不兼容或超时时返回 [`AcpDriverError`]（失败时自动回收受管进程树）。
pub async fn connect_acp(
    registry: Arc<ManagedProcessRegistry>,
    mut config: AcpLaunchConfig,
) -> Result<(AcpConnection, mpsc::Receiver<AcpUpdateEvent>), AcpDriverError> {
    config.spec.stdin = ProcessStdio::Piped;
    config.spec.stdout = ProcessStdio::Piped;
    config.spec.stderr = ProcessStdio::Piped;

    let mut spawned = spawn_managed_process_async(registry, config.spec).await?;
    let Some(stdin_file) = spawned.stdin.take() else {
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(AcpDriverError::ProcessSpawnFailed {
            reason: "未返回受管进程 stdin 管道写端".to_owned(),
        });
    };
    let Some(stdout_file) = spawned.stdout.take() else {
        drop(stdin_file);
        let mut group = spawned.group;
        let _ = group.terminate_and_wait(config.shutdown_force_timeout);
        return Err(AcpDriverError::ProcessSpawnFailed {
            reason: "未返回受管进程 stdout 管道读端".to_owned(),
        });
    };
    let stderr_file = spawned.stderr.take();

    let runtime_handle = Handle::current();
    let cancel = CancellationToken::new();
    let stdin_queue = StdinWriterQueue::new(STDIN_QUEUE_CAPACITY);
    let transport = Arc::new(Transport {
        session_established_observer: config.session_established_observer,
        ..Transport::default()
    });
    let negotiated_generation = Arc::new(OnceLock::new());
    let (update_tx, update_rx) = mpsc::channel(config.event_channel_capacity.max(16));

    let stderr_thread = stderr_file
        .map(|f| spawn_stderr_reader_thread(f, Arc::clone(&transport)))
        .transpose()?;
    let stdout_thread = spawn_stdout_reader_thread(StdoutReaderContext {
        stdout_file,
        runtime_handle,
        cancel: cancel.clone(),
        stdin_queue: stdin_queue.clone(),
        transport: Arc::clone(&transport),
        negotiated_generation: Arc::clone(&negotiated_generation),
        after_session_established: false,
        pending_permissions: Arc::clone(&transport.pending_permissions),
        update_tx,
        permission_handler: config.permission_handler,
        update_observer: config.update_observer,
        permission_router: config.permission_router,
    })?;

    let writer_thread = spawn_stdin_writer_thread(stdin_file, stdin_queue.clone(), cancel.clone())?;
    let io = ConnectionIo {
        request_timeout: config.request_timeout,
        shutdown_grace_timeout: config.shutdown_grace_timeout,
        shutdown_force_timeout: config.shutdown_force_timeout,
        next_id: AtomicU64::new(1),
        cancel,
        stdin_queue,
        transport,
        state: Mutex::new(Some(LiveResources {
            group: spawned.group,
            writer_thread,
            stdout_thread,
            stderr_thread,
        })),
    };

    match io.negotiate_initialize().await {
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
        self.io.transport.pending_permissions.subscribe()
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
    pub fn transport_error(&self) -> AcpDriverError {
        self.io.transport.error()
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
    /// 超时、对端拒绝或通道关闭时返回 [`AcpDriverError`]。
    pub async fn session_new(
        &self,
        params: &SessionNewParams,
    ) -> Result<SessionCreated, AcpDriverError> {
        let mcp_servers_missing =
            params.mcp_servers.is_none() && !params.extra.contains_key("mcpServers");
        self.call_session_rpc(
            "session/new",
            params,
            mcp_servers_missing,
            PendingRpcResponse::SessionCreated,
        )
        .await
    }

    /// 恢复既有原生 ACP 会话（`session/resume`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/resume` 时精确返回 [`AcpDriverError::CapabilityUnsupported`]。
    pub async fn session_resume(
        &self,
        params: &SessionResumeParams,
    ) -> Result<SessionResumed, AcpDriverError> {
        if !self.session_capabilities.resume {
            return Err(AcpDriverError::CapabilityUnsupported {
                capability: "session/resume".to_owned(),
            });
        }
        self.call_session_rpc(
            "session/resume",
            params,
            !params.extra.contains_key("mcpServers"),
            |tx| PendingRpcResponse::SessionRestored(tx, params.session_id.clone()),
        )
        .await
    }

    /// 加载并重放既有原生 ACP 会话（`session/load`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/load` 时精确返回 [`AcpDriverError::CapabilityUnsupported`]。
    pub async fn session_load(
        &self,
        params: &SessionLoadParams,
    ) -> Result<SessionResumed, AcpDriverError> {
        if !self.session_capabilities.load {
            return Err(AcpDriverError::CapabilityUnsupported {
                capability: "session/load".to_owned(),
            });
        }
        self.call_session_rpc(
            "session/load",
            params,
            !params.extra.contains_key("mcpServers"),
            |tx| PendingRpcResponse::SessionRestored(tx, params.session_id.clone()),
        )
        .await
    }

    /// 枚举指定工作区下的原生 ACP 会话列表（`session/list`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/list`（`-32601`）时精确返回 [`AcpDriverError::CapabilityUnsupported`]。
    pub async fn session_list(
        &self,
        params: &SessionListParams,
    ) -> Result<SessionListResult, AcpDriverError> {
        self.io.call_rpc("session/list", params).await
    }

    /// 请求删除指定原生 ACP 会话（`session/delete`）。
    ///
    /// # Errors
    ///
    /// 当对端不支持 `session/delete`（`-32601`）时精确返回 [`AcpDriverError::CapabilityUnsupported`]。
    pub async fn session_delete(
        &self,
        params: &SessionDeleteParams,
    ) -> Result<SessionDeleteResult, AcpDriverError> {
        self.io.call_rpc("session/delete", params).await
    }

    /// 提交提示词并等待所协商协议版本的 RPC 响应（始终保留默认请求超时防止无限挂起）。
    ///
    /// # Errors
    ///
    /// 超时、对端返回错误或管道意外断开时返回 [`AcpDriverError`]。
    pub async fn session_prompt(
        &self,
        params: &SessionPromptParams,
    ) -> Result<AcpPromptResponse, AcpDriverError> {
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
    /// 请求无法加入写队列、超单行上限或序列化失败时返回 [`AcpDriverError`]。
    pub fn submit_prompt<'a>(
        &'a self,
        params: &SessionPromptParams,
    ) -> Result<
        impl Future<Output = Result<AcpPromptResponse, AcpDriverError>> + Send + use<'a>,
        AcpDriverError,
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
    /// 请求无法加入写队列、单行超过 [`MAX_ACP_LINE_BYTES`] 或序列化失败时返回 [`AcpDriverError`]。
    pub fn submit_prompt_with_timeout<'a>(
        &'a self,
        params: &SessionPromptParams,
        timeout: Option<Duration>,
    ) -> Result<
        impl Future<Output = Result<AcpPromptResponse, AcpDriverError>> + Send + use<'a>,
        AcpDriverError,
    > {
        let pending = self.io.enqueue_rpc_with_timeout(
            "session/prompt",
            params,
            timeout,
            PendingRpcResponse::Raw,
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
    /// 当输出队列已关闭或序列化失败时返回 [`AcpDriverError`]。
    pub fn session_cancel(&self, params: &SessionCancelParams) -> Result<(), AcpDriverError> {
        let notif = OutgoingRpcNotification {
            jsonrpc: "2.0",
            method: "session/cancel",
            params,
        };
        let bytes = serde_json::to_vec(&notif).map_err(|_| AcpDriverError::InvalidPayload {
            context: "序列化 session/cancel 通知失败",
        })?;
        self.io
            .stdin_queue
            .push_line(bytes)
            .map_err(|_| self.transport_error())
    }

    async fn call_session_rpc<P: Serialize, R>(
        &self,
        method: &'static str,
        params: &P,
        mcp_servers_missing: bool,
        response: impl FnOnce(oneshot::Sender<RpcResult<R>>) -> PendingRpcResponse,
    ) -> Result<R, AcpDriverError> {
        if self.protocol_generation() == AcpProtocolGeneration::V1 && mcp_servers_missing {
            self.io
                .enqueue_rpc(
                    method,
                    &WithEmptyMcpServers {
                        params,
                        mcp_servers: [],
                    },
                    response,
                )?
                .wait()
                .await
        } else {
            self.io.enqueue_rpc(method, params, response)?.wait().await
        }
    }

    /// 确定性关闭 ACP 连接并回收全部受管子进程及专用 I/O 线程。
    ///
    /// # Errors
    ///
    /// 若受管进程树强杀等待超限则返回 [`AcpDriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), AcpDriverError> {
        self.io.shutdown().await
    }
}

impl ConnectionIo {
    async fn negotiate_initialize(
        &self,
    ) -> Result<(AcpProtocolGeneration, InitializeResult), AcpDriverError> {
        let params = InitializeParams {
            protocol_version: AcpProtocolGeneration::preferred_highest().as_u32(),
            client_info: Some(ClientInfo {
                name: "auriga-harness-driver".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
            client_capabilities: None,
            extra: BTreeMap::new(),
        };
        let result: InitializeResult = match self.call_rpc("initialize", &params).await {
            Ok(result) => result,
            Err(AcpDriverError::JsonRpcError { code, .. }) => {
                return Err(AcpDriverError::ProtocolIncompatible {
                    detail: format!("初始化被对端拒绝 (code={code})"),
                });
            }
            Err(AcpDriverError::CapabilityUnsupported { .. }) => {
                return Err(AcpDriverError::ProtocolIncompatible {
                    detail: "对端不支持 initialize".to_owned(),
                });
            }
            Err(error) => return Err(error),
        };
        let generation =
            AcpProtocolGeneration::from_u32(result.protocol_version).ok_or_else(|| {
                AcpDriverError::ProtocolIncompatible {
                    detail: format!("不支持的 ACP 协议版本 {}", result.protocol_version),
                }
            })?;
        Ok((generation, result))
    }

    async fn call_rpc<P: Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<R, AcpDriverError> {
        let result = self
            .enqueue_rpc(method, params, PendingRpcResponse::Raw)?
            .wait()
            .await?;
        decode_rpc_result(&result)
    }

    fn enqueue_rpc<P: Serialize, R>(
        &self,
        method: &'static str,
        params: &P,
        response: impl FnOnce(oneshot::Sender<RpcResult<R>>) -> PendingRpcResponse,
    ) -> Result<PendingRpc<'_, R>, AcpDriverError> {
        self.enqueue_rpc_with_timeout(method, params, Some(self.request_timeout), response)
    }

    fn enqueue_rpc_with_timeout<P: Serialize, R>(
        &self,
        method: &'static str,
        params: &P,
        timeout: Option<Duration>,
        response: impl FnOnce(oneshot::Sender<RpcResult<R>>) -> PendingRpcResponse,
    ) -> Result<PendingRpc<'_, R>, AcpDriverError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = OutgoingRpcRequest {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        let bytes = serde_json::to_vec(&req).map_err(|_| AcpDriverError::InvalidPayload {
            context: "序列化 JSON-RPC 请求失败",
        })?;
        // 拦截超单行硬上限的出站请求（预留末尾换行符之前检查，避免污染写队列）。
        if bytes.len() > MAX_ACP_LINE_BYTES {
            return Err(AcpDriverError::LineTooLarge {
                limit: MAX_ACP_LINE_BYTES,
            });
        }

        let (tx, rx) = oneshot::channel();
        let mut pending = self
            .transport
            .pending
            .lock()
            .map_err(|_| self.transport.error())?;
        if self.cancel.is_cancelled() {
            return Err(self.transport.error());
        }
        self.stdin_queue
            .push_line(bytes)
            .map_err(|_| self.transport.error())?;
        pending.insert(
            id,
            PendingRpcSender {
                method,
                response: response(tx),
            },
        );
        Ok(PendingRpc {
            id,
            connection: self,
            rx,
            method,
            deadline: timeout.map(|dur| tokio::time::Instant::now() + dur),
        })
    }

    async fn shutdown(&self) -> Result<(), AcpDriverError> {
        self.cancel.cancel();
        self.stdin_queue.close();
        self.transport.fail_pending();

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
            Err(err) => Err(AcpDriverError::ShutdownFailed {
                reason: format!("回收任务异常退出：{err}"),
            }),
        }
    }
}

impl Drop for ConnectionIo {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.stdin_queue.close();
        self.transport.fail_pending();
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
) -> Result<JoinHandle<()>, AcpDriverError> {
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
        .map_err(|err| AcpDriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdin 写线程：{err}"),
        })
}

fn spawn_stderr_reader_thread(
    mut stderr_file: File,
    transport: Arc<Transport>,
) -> Result<JoinHandle<()>, AcpDriverError> {
    std::thread::Builder::new()
        .name("acp-stderr-reader".to_owned())
        .spawn(move || {
            let mut buf = [0_u8; 4096];
            loop {
                match stderr_file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => transport.push_stderr_chunk(&buf[..n]),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            transport.stderr_done.store(true, Ordering::Release);
        })
        .map_err(|err| AcpDriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stderr 读线程：{err}"),
        })
}

struct StdoutReaderContext {
    stdout_file: File,
    runtime_handle: Handle,
    cancel: CancellationToken,
    stdin_queue: StdinWriterQueue,
    transport: Arc<Transport>,
    negotiated_generation: Arc<OnceLock<AcpProtocolGeneration>>,
    after_session_established: bool,
    pending_permissions: Arc<PendingPermissionRegistry>,
    update_tx: mpsc::Sender<AcpUpdateEvent>,
    permission_handler: Option<PermissionCallback>,
    update_observer: Option<UpdateObserver>,
    permission_router: Option<PermissionRouter>,
}

impl StdoutReaderContext {
    fn observe_session(&mut self, session_id: &str) {
        if session_id.trim().is_empty() {
            return;
        }
        self.after_session_established = true;
        if let Some(observer) = &self.transport.session_established_observer
            && let Some(&generation) = self.negotiated_generation.get()
        {
            observer(session_id, generation);
        }
    }
}

fn spawn_stdout_reader_thread(
    mut ctx: StdoutReaderContext,
) -> Result<JoinHandle<()>, AcpDriverError> {
    std::thread::Builder::new()
        .name("acp-stdout-reader".to_owned())
        .spawn(move || {
            let mut chunk = [0_u8; STDOUT_READ_CHUNK_BYTES];
            let mut line_buf: Vec<u8> = Vec::new();
            let mut fatal_err: Option<AcpDriverError> = None;

            'read_loop: loop {
                if ctx.cancel.is_cancelled() {
                    break;
                }
                let n = match ctx.stdout_file.read(&mut chunk) {
                    Ok(0) => {
                        if !line_buf.is_empty() && !ctx.cancel.is_cancelled() {
                            fatal_err = Some(AcpDriverError::InvalidPayload {
                                context: "标准输出在 JSON-RPC 行报文中途关闭",
                            });
                        }
                        break;
                    }
                    Ok(n) => n,
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };

                let mut start = 0_usize;
                for idx in 0..n {
                    if chunk[idx] == b'\n' {
                        let seg = &chunk[start..idx];
                        if line_buf.len() + seg.len() > MAX_ACP_LINE_BYTES {
                            fatal_err = Some(AcpDriverError::LineTooLarge {
                                limit: MAX_ACP_LINE_BYTES,
                            });
                            line_buf.clear();
                            break 'read_loop;
                        }
                        line_buf.extend_from_slice(seg);
                        if line_buf.last() == Some(&b'\r') {
                            line_buf.pop();
                        }
                        if let Err(err) = handle_incoming_line(&mut ctx, &line_buf) {
                            fatal_err = Some(err);
                            break 'read_loop;
                        }
                        line_buf.clear();
                        start = idx + 1;
                    }
                }

                if start < n {
                    let tail = &chunk[start..n];
                    if line_buf.len() + tail.len() > MAX_ACP_LINE_BYTES {
                        fatal_err = Some(AcpDriverError::LineTooLarge {
                            limit: MAX_ACP_LINE_BYTES,
                        });
                        line_buf.clear();
                        break 'read_loop;
                    }
                    line_buf.extend_from_slice(tail);
                }
            }

            if let Some(err) = fatal_err {
                let _ = ctx.transport.fatal_error.set(err);
            }
            ctx.cancel.cancel();
            ctx.stdin_queue.close();
            ctx.transport.wait_stderr_drained();
            ctx.transport.fail_pending();
        })
        .map_err(|err| AcpDriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdout 读线程：{err}"),
        })
}

fn handle_incoming_line(ctx: &mut StdoutReaderContext, line: &[u8]) -> Result<(), AcpDriverError> {
    let msg = parse_incoming_rpc_line(line)?;
    match msg {
        IncomingRpcMessage::Response { id, outcome } => {
            let JsonRpcId::Number(num_id) = id else {
                return Ok(());
            };
            let sender = {
                let Ok(mut map) = ctx.transport.pending.lock() else {
                    return Ok(());
                };
                map.remove(&num_id)
            };
            if let Some(sender) = sender {
                let mapped = outcome
                    .map_err(|error| map_rpc_error(error.code, sender.method, &error.message));
                sender.response.complete(mapped, Some(ctx));
            }
        }
        IncomingRpcMessage::Notification { method, params } => {
            if method == "session/update" {
                let mut event: AcpUpdateEvent = params
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw.get()).ok())
                    .ok_or(AcpDriverError::InvalidPayload {
                        context: "无效的 session/update 载荷",
                    })?;
                event.after_session_established = ctx.after_session_established;
                if let Some(observer) = &ctx.update_observer {
                    observer(&event);
                }
                let tx = &ctx.update_tx;
                let cancel = &ctx.cancel;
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
                && let Ok(cancel) = serde_json::from_str::<CancelRequest>(params.get())
                && let Some(token) = ctx
                    .pending_permissions
                    .remove_by_peer_cancel(&cancel.request_id)
            {
                token.cancel();
                if !ctx.cancel.is_cancelled() {
                    send_permission_decision(
                        &ctx.stdin_queue,
                        &cancel.request_id,
                        &cancelled_permission(),
                    )?;
                }
            }
        }
        IncomingRpcMessage::Request { id, method, params } => {
            if method == "session/request_permission" {
                handle_permission_request(ctx, id, params);
            } else {
                send_method_not_found(&ctx.stdin_queue, &id);
            }
        }
        IncomingRpcMessage::UncorrelatedError => {}
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CancelRequest {
    request_id: JsonRpcId,
}

fn handle_permission_request(
    ctx: &StdoutReaderContext,
    id: JsonRpcId,
    params: Option<Box<RawValue>>,
) {
    if ctx.cancel.is_cancelled() || ctx.pending_permissions.contains(&id) {
        return;
    }
    let Some(raw) = params else {
        send_invalid_params(&ctx.stdin_queue, &id);
        return;
    };
    let generation = ctx
        .negotiated_generation
        .get()
        .copied()
        .unwrap_or(AcpProtocolGeneration::preferred_highest());
    let Ok(parsed) = AcpPermissionParams::parse(&raw, generation) else {
        send_invalid_params(&ctx.stdin_queue, &id);
        return;
    };

    let handler = match &ctx.permission_router {
        Some(router) => router(&parsed),
        None => ctx.permission_handler.clone(),
    };
    let Some(handler) = handler else {
        let _ = send_permission_decision(&ctx.stdin_queue, &id, &cancelled_permission());
        return;
    };
    let cancellation = CancellationToken::new();
    let Some(seq) = ctx.pending_permissions.try_insert(&id, &cancellation) else {
        return;
    };
    let (committed_tx, response_committed) = oneshot::channel();
    let req = AcpPermissionRequest {
        request_id: id.clone(),
        params: parsed,
        cancellation: cancellation.child_token(),
        response_committed,
    };

    let stdin_queue = ctx.stdin_queue.clone();
    let cancel = ctx.cancel.clone();
    let pending_permissions = Arc::clone(&ctx.pending_permissions);
    ctx.runtime_handle.spawn(async move {
        let mut guard = PendingPermissionGuard {
            registry: Arc::clone(&pending_permissions),
            id: id.clone(),
            seq,
            cancellation: cancellation.clone(),
            armed: true,
        };
        let decision = tokio::select! {
            biased;
            () = cancellation.cancelled() => None,
            () = cancel.cancelled() => None,
            decision = async { handler(req).await } => Some(decision),
        };
        let committed = pending_permissions.complete_if_active(&id, seq, &cancellation, || {
            !cancel.is_cancelled()
                && decision.is_some_and(|decision| {
                    send_permission_decision(&stdin_queue, &id, &decision).is_ok()
                })
        });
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
) -> Result<(), AcpDriverError> {
    let resp = OutgoingRpcResponse {
        jsonrpc: "2.0",
        id,
        result: decision,
    };
    let bytes = serde_json::to_vec(&resp).map_err(|_| AcpDriverError::InvalidPayload {
        context: "序列化权限响应失败",
    })?;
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

fn map_rpc_error(code: i64, method: &'static str, raw_message: &str) -> AcpDriverError {
    if code == JSONRPC_METHOD_NOT_FOUND {
        return AcpDriverError::CapabilityUnsupported {
            capability: method.to_owned(),
        };
    }
    let message = classify_acp_risk_signal(Some(code), raw_message)
        .map_or("对端拒绝请求", |signal| signal.safe_label())
        .to_owned();
    AcpDriverError::JsonRpcError { code, message }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pending_permission_registry_syncs_watch_and_recovers_on_panic_drop() {
        let registry = Arc::new(PendingPermissionRegistry::default());
        let mut rx = registry.subscribe();
        assert_eq!(*rx.borrow_and_update(), 0);

        let t1 = CancellationToken::new();
        let seq1 = registry
            .try_insert(&JsonRpcId::Number(1), &t1)
            .expect("insert 1");
        assert_eq!(*rx.borrow_and_update(), 1);

        // 相同 ID 不得重复插入。
        assert!(registry.try_insert(&JsonRpcId::Number(1), &t1).is_none());
        assert_eq!(*rx.borrow_and_update(), 1);

        let t2 = CancellationToken::new();
        let _seq2 = registry
            .try_insert(&JsonRpcId::String("two".to_owned()), &t2)
            .expect("insert 2");
        assert_eq!(*rx.borrow_and_update(), 2);

        // 对端取消与显式完成同步递减。
        assert!(
            registry
                .remove_by_peer_cancel(&JsonRpcId::String("two".to_owned()))
                .is_some()
        );
        assert_eq!(*rx.borrow_and_update(), 1);

        // 异步回调异常终止（panic）时 Drop 守卫必须回收计数并取消令牌。
        let reg_panic = Arc::clone(&registry);
        let t1_clone = t1.clone();
        let handle = tokio::spawn(async move {
            let _guard = PendingPermissionGuard {
                registry: reg_panic,
                id: JsonRpcId::Number(1),
                seq: seq1,
                cancellation: t1_clone,
                armed: true,
            };
            panic!("模拟回调任务异常退出");
        });
        assert!(handle.await.is_err());
        assert!(t1.is_cancelled());
        assert_eq!(*rx.borrow_and_update(), 0);

        // 验证 seq 隔离：如果 ID 被新请求复用，旧 seq 的 Drop 守卫不得误删新槽位。
        let t_new = CancellationToken::new();
        let _seq_new = registry
            .try_insert(&JsonRpcId::Number(1), &t_new)
            .expect("reuse id 1");
        assert_eq!(*rx.borrow_and_update(), 1);
        registry.remove_if_seq(&JsonRpcId::Number(1), seq1);
        assert_eq!(*rx.borrow_and_update(), 1);
        registry.clear_all();
        assert!(t_new.is_cancelled());
        assert_eq!(*rx.borrow_and_update(), 0);
    }
}
