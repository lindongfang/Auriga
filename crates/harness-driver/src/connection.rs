//! ACP 受管进程异步连接引擎、三线程同步管道桥接与防 OOM 换行读取。

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use auriga_platform::process::{
    ManagedProcessGroup, ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio,
};
use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::error::{AcpDriverError, sanitize_diagnostic_text};
use crate::protocol::{
    AcpNegotiatedInfo, AcpPermissionDecision, AcpPermissionParams, AcpPermissionRequest,
    AcpProtocolGeneration, AcpUpdateEvent, ClientInfo, IncomingRpcError, IncomingRpcMessage,
    InitializeParams, InitializeResult, JSONRPC_METHOD_NOT_FOUND, JsonRpcId, MAX_ACP_LINE_BYTES,
    OutgoingRpcErrorResponse, OutgoingRpcNotification, OutgoingRpcRequest, OutgoingRpcResponse,
    PromptOutcome, RpcErrorObject, SessionCancelParams, SessionCreated, SessionDeleteParams,
    SessionDeleteResult, SessionListParams, SessionListResult, SessionLoadParams, SessionNewParams,
    SessionPromptParams, SessionResumeParams, SessionResumed, parse_incoming_rpc_line,
};
use crate::spawner::spawn_managed_process_async;

/// 有界输入写队列最大帧数。
const STDIN_QUEUE_CAPACITY: usize = 256;
/// `stdout` 每次系统读调用块大小（`16 KiB`）。
const STDOUT_READ_CHUNK_BYTES: usize = 16 * 1024;
/// `stderr` 环形诊断摘要最大保留字节数（`4 KiB`）。
const STDERR_RING_MAX_BYTES: usize = 4 * 1024;

/// 异步反向权限审批回调签名。
pub type PermissionCallback = Arc<
    dyn Fn(AcpPermissionRequest) -> Pin<Box<dyn Future<Output = AcpPermissionDecision> + Send>>
        + Send
        + Sync,
>;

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

type PendingRpcMap = Arc<
    Mutex<HashMap<u64, oneshot::Sender<Result<Box<serde_json::value::RawValue>, AcpDriverError>>>>,
>;

struct StderrRing {
    buf: Mutex<VecDeque<u8>>,
}

impl StderrRing {
    fn new() -> Self {
        Self {
            buf: Mutex::new(VecDeque::with_capacity(STDERR_RING_MAX_BYTES)),
        }
    }

    fn push_bytes(&self, bytes: &[u8]) {
        if let Ok(mut guard) = self.buf.lock() {
            for &b in bytes {
                if guard.len() >= STDERR_RING_MAX_BYTES {
                    guard.pop_front();
                }
                guard.push_back(b);
            }
        }
    }

    fn sanitized_summary(&self) -> Option<String> {
        let guard = self.buf.lock().ok()?;
        if guard.is_empty() {
            return None;
        }
        let bytes: Vec<u8> = guard.iter().copied().collect();
        let text = String::from_utf8_lossy(&bytes);
        let cleaned = sanitize_diagnostic_text(&text);
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    }
}

/// 已建立并完成 ACP 协议协商的受管 Harness 连接句柄。
pub struct AcpConnection {
    generation: AcpProtocolGeneration,
    init_result: Option<InitializeResult>,
    request_timeout: Duration,
    shutdown_grace_timeout: Duration,
    shutdown_force_timeout: Duration,
    next_id: AtomicU64,
    cancel: CancellationToken,
    stdin_queue: StdinWriterQueue,
    pending: PendingRpcMap,
    stderr_ring: Arc<StderrRing>,
    state: Mutex<Option<LiveResources>>,
}

struct LiveResources {
    group: ManagedProcessGroup,
    writer_thread: Option<JoinHandle<()>>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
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
    let pending: PendingRpcMap = Arc::new(Mutex::new(HashMap::new()));
    let stderr_ring = Arc::new(StderrRing::new());
    let (update_tx, update_rx) = mpsc::channel(config.event_channel_capacity.max(16));

    let writer_thread = spawn_stdin_writer_thread(stdin_file, stdin_queue.clone(), cancel.clone())?;
    let stderr_thread = stderr_file
        .map(|f| spawn_stderr_reader_thread(f, Arc::clone(&stderr_ring)))
        .transpose()?;
    let stdout_thread = spawn_stdout_reader_thread(StdoutReaderContext {
        stdout_file,
        runtime_handle,
        cancel: cancel.clone(),
        stdin_queue: stdin_queue.clone(),
        pending: Arc::clone(&pending),
        stderr_ring: Arc::clone(&stderr_ring),
        update_tx,
        permission_handler: config.permission_handler,
    })?;

    let mut conn = AcpConnection {
        generation: AcpProtocolGeneration::preferred_highest(),
        init_result: None,
        request_timeout: config.request_timeout,
        shutdown_grace_timeout: config.shutdown_grace_timeout,
        shutdown_force_timeout: config.shutdown_force_timeout,
        next_id: AtomicU64::new(1),
        cancel,
        stdin_queue,
        pending,
        stderr_ring,
        state: Mutex::new(Some(LiveResources {
            group: spawned.group,
            writer_thread: Some(writer_thread),
            stdout_thread: Some(stdout_thread),
            stderr_thread,
        })),
    };

    match conn.negotiate_initialize().await {
        Ok((gen_ver, init_res)) => {
            conn.generation = gen_ver;
            conn.init_result = Some(init_res);
            Ok((conn, update_rx))
        }
        Err(err) => {
            let _ = conn.shutdown().await;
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

    /// 返回对端 `initialize` 完整握手结果（无损保留 `agentInfo`、`agentCapabilities` 与扩展字段）。
    #[must_use]
    pub const fn initialize_result(&self) -> Option<&InitializeResult> {
        self.init_result.as_ref()
    }

    /// 返回脱敏后的只读握手协商摘要（不锁定特定 Harness 版本号）。
    #[must_use]
    pub fn negotiated_info(&self) -> AcpNegotiatedInfo {
        let mut supports_load_session = false;
        let mut supports_resume_session = false;
        if let Some(raw_caps) = self
            .init_result
            .as_ref()
            .and_then(|res| res.agent_capabilities.as_ref())
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_caps.get())
        {
            supports_load_session = val
                .get("loadSession")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            supports_resume_session = val
                .get("resumeSession")
                .and_then(serde_json::Value::as_bool)
                .or_else(|| {
                    val.get("sessionCapabilities")
                        .and_then(|s| s.get("resume"))
                        .map(|v| v.as_bool().unwrap_or_else(|| v.is_object()))
                })
                .unwrap_or(false);
        }
        AcpNegotiatedInfo {
            protocol_generation: self.generation,
            agent_info: self
                .init_result
                .as_ref()
                .and_then(|res| res.agent_info.clone()),
            supports_load_session,
            supports_resume_session,
        }
    }

    /// 返回受管主进程的操作系统 PID（若连接尚未关闭）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        let guard = self.state.lock().ok()?;
        guard.as_ref().map(|live| live.group.pid())
    }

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
        let res: InitializeResult = match self.call_rpc("initialize", &params).await {
            Ok(ok) => ok,
            Err(AcpDriverError::JsonRpcError { code, message }) => {
                return Err(AcpDriverError::ProtocolIncompatible {
                    detail: format!("初始化被对端拒绝 (code={code}): {message}"),
                });
            }
            Err(other) => return Err(other),
        };
        let gen_ver = AcpProtocolGeneration::from_u32(res.protocol_version).ok_or_else(|| {
            AcpDriverError::ProtocolIncompatible {
                detail: format!("不支持的 ACP 协议版本 {}", res.protocol_version),
            }
        })?;
        Ok((gen_ver, res))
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
        self.call_rpc("session/new", params).await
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
        self.call_rpc("session/resume", params).await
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
        self.call_rpc("session/load", params).await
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
        self.call_rpc("session/list", params).await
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
        self.call_rpc("session/delete", params).await
    }

    /// 向目标会话发送提示词并等待本轮运行终态（流式更新通过 `Receiver<AcpUpdateEvent>` 推送）。
    ///
    /// # Errors
    ///
    /// 超时、对端返回错误或管道意外断开时返回 [`AcpDriverError`]。
    pub async fn session_prompt(
        &self,
        params: &SessionPromptParams,
    ) -> Result<PromptOutcome, AcpDriverError> {
        self.call_rpc("session/prompt", params).await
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
        self.stdin_queue.push_line(bytes)
    }

    async fn call_rpc<P: Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        params: &P,
    ) -> Result<R, AcpDriverError> {
        if self.cancel.is_cancelled() {
            return Err(AcpDriverError::TransportClosed {
                stderr_summary: self.stderr_ring.sanitized_summary(),
            });
        }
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

        let (tx, rx) = oneshot::channel();
        {
            let Ok(mut map) = self.pending.lock() else {
                return Err(AcpDriverError::TransportClosed {
                    stderr_summary: self.stderr_ring.sanitized_summary(),
                });
            };
            map.insert(id, tx);
        }

        if let Err(err) = self.stdin_queue.push_line(bytes) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err(err);
        }

        let wait_res = tokio::time::timeout(self.request_timeout, rx).await;
        let raw_result = match wait_res {
            Ok(Ok(inner)) => inner?,
            Ok(Err(_)) => {
                return Err(AcpDriverError::TransportClosed {
                    stderr_summary: self.stderr_ring.sanitized_summary(),
                });
            }
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                return Err(AcpDriverError::Timeout { operation: method });
            }
        };

        serde_json::from_str::<R>(raw_result.get()).map_err(|err| {
            let _ = err;
            AcpDriverError::InvalidPayload {
                context: "反序列化 ACP 响应结果失败",
            }
        })
    }

    /// 确定性关闭 ACP 连接并回收全部受管子进程及专用 I/O 线程。
    ///
    /// 收敛顺序：① 触发取消与关闭 `stdin` 队列投递 EOF；② 等待优雅退出窗口；
    /// ③ 超时则强杀整棵受管进程树（关闭子进程写端打断读线程阻塞）；④ `join()` 全部 I/O 线程。
    ///
    /// # Errors
    ///
    /// 若受管进程树强杀等待超限则返回 [`AcpDriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), AcpDriverError> {
        self.cancel.cancel();
        self.stdin_queue.close();
        fail_all_pending(&self.pending, &self.stderr_ring, None);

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
            let mut err_out: Result<(), AcpDriverError> = Ok(());
            match live.group.wait_timeout(grace) {
                Ok(Some(_)) => {
                    // 主进程已退出，若仍有存活子孙进程（如 Unix 探测管道未 EOF）需确保树归零。
                    if let Err(err) = live.group.terminate_and_wait(force) {
                        err_out = Err(AcpDriverError::ShutdownFailed {
                            reason: err.to_string(),
                        });
                    }
                }
                Ok(None) | Err(_) => {
                    if let Err(err) = live.group.terminate_and_wait(force) {
                        err_out = Err(AcpDriverError::ShutdownFailed {
                            reason: err.to_string(),
                        });
                    }
                }
            }
            if let Some(h) = live.writer_thread.take() {
                let _ = h.join();
            }
            if let Some(h) = live.stdout_thread.take() {
                let _ = h.join();
            }
            if let Some(h) = live.stderr_thread.take() {
                let _ = h.join();
            }
            err_out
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

impl Drop for AcpConnection {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.stdin_queue.close();
        fail_all_pending(&self.pending, &self.stderr_ring, None);
        if let Ok(mut guard) = self.state.lock()
            && let Some(mut live) = guard.take()
        {
            let _ = live.group.terminate_and_wait(Duration::from_millis(500));
            if let Some(h) = live.writer_thread.take() {
                let _ = h.join();
            }
            if let Some(h) = live.stdout_thread.take() {
                let _ = h.join();
            }
            if let Some(h) = live.stderr_thread.take() {
                let _ = h.join();
            }
        }
    }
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
    ring: Arc<StderrRing>,
) -> Result<JoinHandle<()>, AcpDriverError> {
    std::thread::Builder::new()
        .name("acp-stderr-reader".to_owned())
        .spawn(move || {
            let mut buf = [0_u8; 4096];
            loop {
                match stderr_file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => ring.push_bytes(&buf[..n]),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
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
    pending: PendingRpcMap,
    stderr_ring: Arc<StderrRing>,
    update_tx: mpsc::Sender<AcpUpdateEvent>,
    permission_handler: Option<PermissionCallback>,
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
                    Ok(0) => break,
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
                        if !line_buf.is_empty() {
                            handle_incoming_line(&ctx, &line_buf);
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

            ctx.cancel.cancel();
            ctx.stdin_queue.close();
            fail_all_pending(&ctx.pending, &ctx.stderr_ring, fatal_err.as_ref());
        })
        .map_err(|err| AcpDriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdout 读线程：{err}"),
        })
}

fn handle_incoming_line(ctx: &StdoutReaderContext, line: &[u8]) {
    let Ok(msg) = parse_incoming_rpc_line(line) else {
        return;
    };
    match msg {
        IncomingRpcMessage::Response { id, outcome } => {
            let JsonRpcId::Number(num_id) = id else {
                return;
            };
            let sender = {
                let Ok(mut map) = ctx.pending.lock() else {
                    return;
                };
                map.remove(&num_id)
            };
            if let Some(tx) = sender {
                let mapped = outcome.map_err(|e| map_rpc_error(&e));
                let _ = tx.send(mapped);
            }
        }
        IncomingRpcMessage::Notification { method, params } => {
            if method == "session/update"
                && let Some(raw) = params
                && let Ok(event) = serde_json::from_str::<AcpUpdateEvent>(raw.get())
            {
                let tx = &ctx.update_tx;
                let cancel = &ctx.cancel;
                let _ = ctx.runtime_handle.block_on(async {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => Err(()),
                        res = tx.send(event) => res.map_err(|_| ()),
                    }
                });
            }
        }
        IncomingRpcMessage::Request { id, method, params } => {
            if method == "session/request_permission" {
                handle_permission_request(ctx, id, params);
            } else {
                send_method_not_found(&ctx.stdin_queue, &id);
            }
        }
    }
}

fn handle_permission_request(
    ctx: &StdoutReaderContext,
    id: JsonRpcId,
    params: Option<Box<serde_json::value::RawValue>>,
) {
    let Some(raw) = params else {
        send_invalid_params(&ctx.stdin_queue, &id);
        return;
    };
    let Ok(parsed) = serde_json::from_str::<AcpPermissionParams>(raw.get()) else {
        send_invalid_params(&ctx.stdin_queue, &id);
        return;
    };
    let req = AcpPermissionRequest {
        request_id: id.clone(),
        params: parsed,
    };

    let Some(handler) = ctx.permission_handler.clone() else {
        send_permission_decision(
            &ctx.stdin_queue,
            &id,
            &AcpPermissionDecision {
                outcome: crate::protocol::PermissionDecisionOutcome::Cancelled,
                extra: BTreeMap::new(),
            },
        );
        return;
    };

    let stdin_queue = ctx.stdin_queue.clone();
    let cancel = ctx.cancel.clone();
    ctx.runtime_handle.spawn(async move {
        let decision = tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            d = handler(req) => d,
        };
        if !cancel.is_cancelled() {
            send_permission_decision(&stdin_queue, &id, &decision);
        }
    });
}

fn send_permission_decision(
    stdin_queue: &StdinWriterQueue,
    id: &JsonRpcId,
    decision: &AcpPermissionDecision,
) {
    let resp = OutgoingRpcResponse {
        jsonrpc: "2.0",
        id,
        result: decision,
    };
    if let Ok(bytes) = serde_json::to_vec(&resp) {
        let _ = stdin_queue.push_line(bytes);
    }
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

fn map_rpc_error(err: &IncomingRpcError) -> AcpDriverError {
    if err.code == JSONRPC_METHOD_NOT_FOUND {
        return AcpDriverError::CapabilityUnsupported {
            capability: sanitize_diagnostic_text(&err.message),
        };
    }
    AcpDriverError::JsonRpcError {
        code: err.code,
        message: sanitize_diagnostic_text(&err.message),
    }
}

fn fail_all_pending(
    pending: &PendingRpcMap,
    stderr_ring: &StderrRing,
    override_err: Option<&AcpDriverError>,
) {
    let waiters: Vec<_> = {
        let Ok(mut map) = pending.lock() else {
            return;
        };
        map.drain().map(|(_, tx)| tx).collect()
    };
    if waiters.is_empty() {
        return;
    }
    let summary = stderr_ring.sanitized_summary();
    for tx in waiters {
        let err = override_err
            .cloned()
            .unwrap_or_else(|| AcpDriverError::TransportClosed {
                stderr_summary: summary.clone(),
            });
        let _ = tx.send(Err(err));
    }
}
