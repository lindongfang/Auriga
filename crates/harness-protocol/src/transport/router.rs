//! 多协议传输路由器：方言编码器特征、泛化关联键、分级超时、在途反向审批同步与读线程原子钩子。

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::hash::Hash;
use std::io::Write as _;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde_json::value::RawValue;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::error::{DriverError, DriverErrorHint};
use crate::transport::framing::MAX_FRAME_BYTES;
use crate::transport::runtime::{StdioPipeContext, TransportDiagnostics, validate_outgoing_frame};

/// L1 传输支持的 JSONL 线格式方言策略类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireDialect {
    /// 标准 JSON-RPC 2.0（严格拒收空行以触发 `InvalidPayload`）。
    StandardJsonRpc2,
    /// 省略 `"jsonrpc": "2.0"` 头的 JSON-RPC 方言（如 Codex `app-server`，容忍空行心跳）。
    HeaderlessJsonRpc,
    /// 带类型标签的流式 JSONL 方言（如 Pi `--mode rpc` / Claude `stream-json`，容忍空行心跳）。
    TaggedRecordJsonl,
}

impl WireDialect {
    /// 该方言是否允许在管道上跳过纯空白/空行心跳帧。
    #[must_use]
    pub const fn allow_blank_lines(self) -> bool {
        match self {
            Self::StandardJsonRpc2 => false,
            Self::HeaderlessJsonRpc | Self::TaggedRecordJsonl => true,
        }
    }
}

/// 传输信封编解码器契约（由各 L2 协议引擎实现）。
pub trait WireEnvelopeCodec {
    /// 方言空行容忍策略开关：`StandardJsonRpc2` 设为 `false`，原生方言设为 `true`。
    const ALLOW_BLANK_LINES: bool;
    /// 解析后的入站消息枚举。
    type IncomingMessage;

    /// 从单行 UTF-8 字节帧解析出站分类消息。
    ///
    /// # Errors
    ///
    /// 非法 JSON 或不符合方言信封约束时返回 [`DriverError::InvalidPayload`]。
    fn parse_line(line: &[u8]) -> Result<Self::IncomingMessage, DriverError>;
}

/// 泛化 RPC 请求关联键（整数零堆分配，同时兼容字符串 ID 协议方言）。
/// `Display` 与 `Debug` 仅说明类型。关联和回写使用枚举中的原值。
#[derive(Clone, Eq, Hash, PartialEq)]
pub enum RpcCorrelationId {
    /// 无符号 64 位整数关联键（零堆分配）。
    U64(u64),
    /// 有符号 64 位负整数关联键（零堆分配，用于对端反向请求）。
    I64(i64),
    /// 字符串关联键（供 `pi --mode rpc` / `claude` 等字符串请求 ID 使用）。
    Str(Box<str>),
}

impl From<u64> for RpcCorrelationId {
    fn from(value: u64) -> Self {
        Self::U64(value)
    }
}

impl From<&str> for RpcCorrelationId {
    fn from(value: &str) -> Self {
        Self::Str(Box::from(value))
    }
}

impl From<String> for RpcCorrelationId {
    fn from(value: String) -> Self {
        Self::Str(value.into_boxed_str())
    }
}

impl fmt::Debug for RpcCorrelationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::U64(_) => "U64",
            Self::I64(_) => "I64",
            Self::Str(_) => "Str",
        })
    }
}

impl fmt::Display for RpcCorrelationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// 单次 RPC 调用的超时策略分级。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpcTimeout {
    /// 受明确截止时长约束（如握手、建/续会话、v2 插入确认与 Codex `turn/start`）。
    Bounded(Duration),
    /// 解除底层 RPC 固定等待上限（如 ACP v1 长回合 `session/prompt`，由 L3 看门狗托管）。
    Unbounded,
}

impl RpcTimeout {
    /// 从可选 `Duration` 构造超时策略。
    #[must_use]
    pub const fn from_opt(timeout: Option<Duration>) -> Self {
        match timeout {
            Some(dur) => Self::Bounded(dur),
            None => Self::Unbounded,
        }
    }

    /// 转换为具体 `tokio::time::Instant` 截止时间点。
    #[must_use]
    pub fn into_deadline(self) -> Option<tokio::time::Instant> {
        match self {
            Self::Bounded(dur) => Some(tokio::time::Instant::now() + dur),
            Self::Unbounded => None,
        }
    }
}

/// 响应到达 `stdout` 同步读线程时立即触发的协议中立原子完成钩子。
pub type OnResponseSync = Box<dyn FnOnce(&RawValue) + Send>;

/// 泛化关联响应到达 `stdout` 同步读线程时触发的原子完成钩子。
pub type OnCorrelationSync<T> = Box<dyn FnOnce(&T) + Send>;

/// 带显式关闭标志的有界同步写队列（避免阻塞 Tokio worker 及 `shutdown()` `join()` 死锁）。
#[derive(Clone)]
pub struct StdinWriterQueue {
    inner: Arc<(Mutex<StdinQueueState>, Condvar)>,
}

struct StdinQueueState {
    queue: VecDeque<Vec<u8>>,
    closed: bool,
    max_capacity: usize,
}

impl StdinQueueState {
    fn can_push(&self) -> bool {
        !self.closed && self.queue.len() < self.max_capacity
    }
}

impl StdinWriterQueue {
    /// 创建指定容量的有界同步写队列。
    #[must_use]
    pub fn new(max_capacity: usize) -> Self {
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

    /// 追加一行报文（自动附带 `\n`）到写队列。
    ///
    /// # Errors
    ///
    /// 队列已关闭或满队时返回 [`DriverError::TransportClosed`]。
    pub fn push_line(&self, mut line: Vec<u8>) -> Result<(), DriverError> {
        line.push(b'\n');
        let (lock, cv) = &*self.inner;
        let Ok(mut state) = lock.lock() else {
            return Err(DriverError::TransportClosed {
                hint: DriverErrorHint::None,
                stderr_summary: None,
            });
        };
        if !state.can_push() {
            return Err(DriverError::TransportClosed {
                hint: DriverErrorHint::None,
                stderr_summary: None,
            });
        }
        state.queue.push_back(line);
        cv.notify_one();
        Ok(())
    }

    /// 关闭写队列并唤醒所有等待写线程。
    pub fn close(&self) {
        let (lock, cv) = &*self.inner;
        if let Ok(mut state) = lock.lock() {
            state.closed = true;
            state.queue.clear();
            cv.notify_all();
        }
    }

    /// 非阻塞检查写队列是否已关闭。
    #[must_use]
    pub fn is_closed(&self) -> bool {
        let (lock, _) = &*self.inner;
        lock.lock().is_ok_and(|state| state.closed)
    }

    /// 在专有写线程阻塞弹出下一行待发送报文。
    #[must_use]
    pub fn pop_blocking(&self) -> Option<Vec<u8>> {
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

/// 在途待决反向请求注册表（同 `Mutex` 锁同步维护 `watch::Receiver<usize>` 计数）。
///
/// 所有对内部映射表的插入、移除与清空操作，均在同一把 `Mutex` 锁作用域内计算最新
/// `entries.len()` 并调用 `count_tx.send_replace(count)`，保证多线程下的计数一致性。
pub struct PendingPermissionRegistry<K> {
    next_seq: AtomicU64,
    entries: Mutex<HashMap<K, (u64, CancellationToken)>>,
    count_tx: watch::Sender<usize>,
}

impl<K> Default for PendingPermissionRegistry<K> {
    fn default() -> Self {
        Self {
            next_seq: AtomicU64::new(1),
            entries: Mutex::new(HashMap::new()),
            count_tx: watch::Sender::new(0),
        }
    }
}

impl<K: Clone + Eq + Hash> PendingPermissionRegistry<K> {
    /// 订阅当前在途反向请求数量变化。
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<usize> {
        self.count_tx.subscribe()
    }

    /// 查询指定关联键是否已存在在途记录。
    #[must_use]
    pub fn contains(&self, id: &K) -> bool {
        self.entries
            .lock()
            .is_ok_and(|entries| entries.contains_key(id))
    }

    /// 尝试登记一条新的在途请求；若同名 `id` 已存在则返回 `None`。
    pub fn try_insert(&self, id: &K, cancellation: &CancellationToken) -> Option<u64> {
        let mut entries = self.entries.lock().ok()?;
        if entries.contains_key(id) {
            return None;
        }
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        entries.insert(id.clone(), (seq, cancellation.clone()));
        self.count_tx.send_replace(entries.len());
        Some(seq)
    }

    /// 对端发来取消通知时按 `id` 移除并同步刷新计数。
    pub fn remove_by_peer_cancel(&self, id: &K) -> Option<CancellationToken> {
        let mut entries = self.entries.lock().ok()?;
        let (_, token) = entries.remove(id)?;
        self.count_tx.send_replace(entries.len());
        Some(token)
    }

    /// 在同一把锁内校验令牌并完成回调提交；一旦成功提交或已被取消即同步移除并刷新计数。
    pub fn complete_if_active(
        &self,
        id: &K,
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

    /// 仅当仍持有同 `seq` 槽位时移除并归还计数（防 ID 重用误删）。
    pub fn remove_if_seq(&self, id: &K, seq: u64) {
        if let Ok(mut entries) = self.entries.lock()
            && entries.get(id).is_some_and(|(s, _)| *s == seq)
        {
            entries.remove(id);
            self.count_tx.send_replace(entries.len());
        }
    }

    /// 传输关闭或连接停机时清空全部待决条目并通知计数归零。
    pub fn clear_all(&self) {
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

/// 保护异步反向请求处理任务的 `Drop` 计数归还守卫。
pub struct PendingPermissionGuard<K: Clone + Eq + Hash> {
    registry: Arc<PendingPermissionRegistry<K>>,
    id: K,
    seq: u64,
    cancellation: CancellationToken,
    armed: bool,
}

impl<K: Clone + Eq + Hash> PendingPermissionGuard<K> {
    /// 构造守卫。
    #[must_use]
    pub fn new(
        registry: Arc<PendingPermissionRegistry<K>>,
        id: K,
        seq: u64,
        cancellation: CancellationToken,
    ) -> Self {
        Self {
            registry,
            id,
            seq,
            cancellation,
            armed: true,
        }
    }

    /// 解除守卫（在已明确完成提交后调用）。
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl<K: Clone + Eq + Hash> Drop for PendingPermissionGuard<K> {
    fn drop(&mut self) {
        if self.armed {
            self.cancellation.cancel();
            self.registry.remove_if_seq(&self.id, self.seq);
        }
    }
}

struct PendingCorrelationEntry<T> {
    operation: &'static str,
    tx: oneshot::Sender<Result<T, DriverError>>,
    on_response_sync: Option<OnCorrelationSync<T>>,
}

type PendingMap<T> = HashMap<RpcCorrelationId, PendingCorrelationEntry<T>>;

fn ensure_available<T>(pending: &PendingMap<T>, id: &RpcCorrelationId) -> Result<(), DriverError> {
    if pending.contains_key(id) {
        return Err(DriverError::InvalidPayload {
            context: "重复的出站 RPC 关联标识",
        });
    }
    Ok(())
}

/// 挂起中的单次关联等待句柄（`Drop` 时自动清理未收口槽位）。
pub struct PendingCorrelation<'a, T> {
    id: RpcCorrelationId,
    table: &'a CorrelationTable<T>,
    rx: oneshot::Receiver<Result<T, DriverError>>,
    deadline: Option<tokio::time::Instant>,
    operation: &'static str,
}

impl<T> PendingCorrelation<'_, T> {
    /// 等待响应返回，按 [`RpcTimeout`] 决定是否应用截止计时。
    ///
    /// # Errors
    ///
    /// 超时、传输关闭或对端返回协议错误时返回 [`DriverError`]。
    pub async fn wait(mut self) -> Result<T, DriverError> {
        match self.deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, &mut self.rx).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err(self.table.diagnostics.transport_error()),
                Err(_) => Err(DriverError::Timeout {
                    operation: self.operation,
                }),
            },
            None => match (&mut self.rx).await {
                Ok(outcome) => outcome,
                Err(_) => Err(self.table.diagnostics.transport_error()),
            },
        }
    }
}

impl<T> Drop for PendingCorrelation<'_, T> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.table.pending.lock() {
            map.remove(&self.id);
        }
    }
}

/// 线格式无关的请求-响应关联表（供 JSON-RPC 与流式控制方言复用）。
pub struct CorrelationTable<T> {
    next_id: AtomicU64,
    pending: Mutex<PendingMap<T>>,
    cancel: CancellationToken,
    diagnostics: Arc<TransportDiagnostics>,
}

impl<T> CorrelationTable<T> {
    /// 构造绑定连接取消令牌与传输诊断的关联表。
    #[must_use]
    pub fn new(cancel: CancellationToken, diagnostics: Arc<TransportDiagnostics>) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            cancel,
            diagnostics,
        }
    }

    /// 分配下一个单调递增的无符号整数关联键（零堆分配）。
    #[must_use]
    pub fn next_u64_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// 查询当前是否仍有挂起等待中的关联请求。
    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.pending.lock().is_ok_and(|pending| !pending.is_empty())
    }

    /// 在持锁状态下原子校验重号/取消并执行入队闭包，成功后登记待决槽位。
    ///
    /// # Errors
    ///
    /// 重复在途 ID 返回 [`DriverError::InvalidPayload`]；取消或入队闭包失败返回对应 [`DriverError`]。
    pub fn register_and_enqueue(
        &self,
        id: RpcCorrelationId,
        operation: &'static str,
        timeout: RpcTimeout,
        on_response_sync: Option<OnCorrelationSync<T>>,
        enqueue: impl FnOnce() -> Result<(), DriverError>,
    ) -> Result<PendingCorrelation<'_, T>, DriverError> {
        self.register(operation, timeout, on_response_sync, |entry| {
            let mut pending = self.lock_pending()?;
            ensure_available(&pending, &id)?;
            enqueue()?;
            pending.insert(id.clone(), entry);
            Ok(id)
        })
    }

    fn lock_pending(&self) -> Result<std::sync::MutexGuard<'_, PendingMap<T>>, DriverError> {
        let pending = self
            .pending
            .lock()
            .map_err(|_| self.diagnostics.transport_error())?;
        if self.cancel.is_cancelled() {
            return Err(self.diagnostics.transport_error());
        }
        Ok(pending)
    }

    fn register(
        &self,
        operation: &'static str,
        timeout: RpcTimeout,
        on_response_sync: Option<OnCorrelationSync<T>>,
        submit: impl FnOnce(PendingCorrelationEntry<T>) -> Result<RpcCorrelationId, DriverError>,
    ) -> Result<PendingCorrelation<'_, T>, DriverError> {
        let (tx, rx) = oneshot::channel();
        let id = submit(PendingCorrelationEntry {
            operation,
            tx,
            on_response_sync,
        })?;
        Ok(PendingCorrelation {
            id,
            table: self,
            rx,
            deadline: timeout.into_deadline(),
            operation,
        })
    }

    /// 在同步读线程收到入站结果时提取待决条目、触发 `on_response_sync` 并交付映射后的结果。
    pub fn complete_with<E>(
        &self,
        id: &RpcCorrelationId,
        outcome: Result<T, E>,
        map_error: impl FnOnce(E, &'static str) -> DriverError,
    ) -> bool {
        let entry = {
            let Ok(mut map) = self.pending.lock() else {
                return false;
            };
            map.remove(id)
        };
        let Some(entry) = entry else {
            return false;
        };
        let mapped = match outcome {
            Ok(value) => {
                if let Some(hook) = entry.on_response_sync {
                    hook(&value);
                }
                Ok(value)
            }
            Err(err) => Err(map_error(err, entry.operation)),
        };
        let _ = entry.tx.send(mapped);
        true
    }

    /// 在同步读线程收到标准 [`DriverError`] 结果时直接完成待决条目。
    pub fn complete(&self, id: &RpcCorrelationId, outcome: Result<T, DriverError>) -> bool {
        self.complete_with(id, outcome, |err, _| err)
    }

    /// 以指定错误排空并拒绝全部待决关联请求。
    pub fn fail_all(&self, error: &DriverError) {
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        if !pending.is_empty() {
            for (_, entry) in pending.drain() {
                let _ = entry.tx.send(Err(error.clone()));
            }
        }
    }
}

/// 挂起中的单次 JSON-RPC 等待句柄（`Drop` 时自动清理未收口槽位）。
pub type PendingRpc<'a> = PendingCorrelation<'a, Box<RawValue>>;

// 数字位置由方言按自己的信封核定。这里只修改该段，绝不重新解释参数。
pub(crate) struct PreparedRequest {
    line: Vec<u8>,
    digits: Range<usize>,
    max_id: u64,
}

impl PreparedRequest {
    pub(crate) fn new(
        mut line: Vec<u8>,
        digits: Range<usize>,
        max_id: u64,
    ) -> Result<Self, DriverError> {
        validate_outgoing_frame(&line, MAX_FRAME_BYTES)?;
        if !line.get(digits.clone()).is_some_and(|slot| {
            (1..=20).contains(&slot.len()) && slot.iter().all(u8::is_ascii_digit)
        }) {
            return Err(DriverError::InvalidPayload {
                context: "出站 RPC 请求编号位置无效",
            });
        }
        line.push(b'\n');
        Ok(Self {
            line,
            digits,
            max_id,
        })
    }

    // 跨十进制位宽时才需要移动尾部，调用方须先释放待决表和写队列。
    fn widen(&mut self, width: usize) -> Result<(), DriverError> {
        let extra = width - self.digits.len();
        if self.line.len() - 1 + extra > MAX_FRAME_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_FRAME_BYTES,
            });
        }
        let end = self.digits.end;
        self.line.splice(end..end, std::iter::repeat_n(b'0', extra));
        self.digits.end += extra;
        Ok(())
    }
}

#[allow(clippy::borrowed_box)]
fn map_rpc_hook(hook: OnResponseSync) -> OnCorrelationSync<Box<RawValue>> {
    Box::new(move |raw: &Box<RawValue>| hook(raw.as_ref()))
}

/// 连接级通用 JSONL RPC 路由器（组合请求关联表、错误诊断、写队列与在途反向请求计数）。
pub struct RpcRouter {
    correlations: CorrelationTable<Box<RawValue>>,
    pending_permissions: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    diagnostics: Arc<TransportDiagnostics>,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
}

impl RpcRouter {
    /// 构建传输路由器（独立创建诊断容器与关联表）。
    #[must_use]
    pub fn new(stdin_capacity: usize, cancel: CancellationToken) -> Self {
        let diagnostics = Arc::new(TransportDiagnostics::new());
        Self {
            correlations: CorrelationTable::new(cancel.clone(), Arc::clone(&diagnostics)),
            pending_permissions: Arc::new(PendingPermissionRegistry::default()),
            diagnostics,
            stdin_queue: StdinWriterQueue::new(stdin_capacity),
            cancel,
        }
    }

    /// 基于 [`StdioPipeContext`] 共享底层管道写队列、取消令牌与传输诊断构建传输路由器。
    #[must_use]
    pub fn from_pipe_context(ctx: &StdioPipeContext) -> Self {
        let cancel = ctx.cancel_token().clone();
        let diagnostics = Arc::clone(ctx.diagnostics());
        Self {
            correlations: CorrelationTable::new(cancel.clone(), Arc::clone(&diagnostics)),
            pending_permissions: Arc::new(PendingPermissionRegistry::default()),
            diagnostics,
            stdin_queue: ctx.stdin_queue().clone(),
            cancel,
        }
    }

    /// 分配下一个单调递增的无符号整数关联键（零堆分配）。
    #[must_use]
    pub fn next_u64_id(&self) -> u64 {
        self.correlations.next_u64_id()
    }

    /// 非阻塞检查当前是否仍有未收口的待决出站 RPC 请求槽位。
    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.correlations.has_pending()
    }

    /// 返回绑定写队列句柄。
    #[must_use]
    pub fn stdin_queue(&self) -> &StdinWriterQueue {
        &self.stdin_queue
    }

    /// 返回连接级取消令牌。
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    /// 返回关联的传输诊断状态容器。
    #[must_use]
    pub fn diagnostics(&self) -> &Arc<TransportDiagnostics> {
        &self.diagnostics
    }

    /// 返回在途反向请求注册表。
    #[must_use]
    pub fn pending_permissions(&self) -> &Arc<PendingPermissionRegistry<RpcCorrelationId>> {
        &self.pending_permissions
    }

    /// 订阅在途反向请求数量变化。
    #[must_use]
    pub fn subscribe_pending_permissions(&self) -> watch::Receiver<usize> {
        self.pending_permissions.subscribe()
    }

    /// 标记标准错误流曾收到输出。
    pub fn mark_stderr_seen(&self) {
        self.diagnostics.mark_stderr_seen();
    }

    /// 写入标准错误输出尾部有界缓冲区（最多保留末尾 4 KiB），用于脱敏风控信号识别。
    pub fn push_stderr_chunk(&self, bytes: &[u8]) {
        self.diagnostics.push_stderr_chunk(bytes);
    }

    /// 标记 `stderr` 读线程已完成 EOF 排空。
    pub fn mark_stderr_done(&self) {
        self.diagnostics.mark_stderr_done();
    }

    /// 在 `stdout` 读线程结束前按有界窗口等待 `stderr` 读线程排空，避免瞬态风控报文竞争丢失。
    pub fn wait_stderr_drained(&self) {
        self.diagnostics.wait_stderr_drained();
    }

    /// 锁存首个致命传输/分帧错误。
    pub fn set_fatal_error(&self, err: DriverError) {
        self.diagnostics.set_fatal_error(err);
    }

    /// 返回当前锁存的传输错误或默认通道关闭错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.diagnostics.transport_error()
    }

    /// 将已序列化报文加入待决映射与写队列（在入队前先执行单行硬上限校验）。
    ///
    /// # Errors
    ///
    /// 单行超过 `MAX_FRAME_BYTES` 返回 [`DriverError::LineTooLarge`]；取消或写队列满返回传输错误。
    pub fn enqueue_rpc(
        &self,
        id: RpcCorrelationId,
        method: &'static str,
        bytes: Vec<u8>,
        timeout: RpcTimeout,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<PendingRpc<'_>, DriverError> {
        validate_outgoing_frame(&bytes, MAX_FRAME_BYTES)?;
        self.correlations.register_and_enqueue(
            id,
            method,
            timeout,
            on_response_sync.map(map_rpc_hook),
            || {
                self.stdin_queue
                    .push_line(bytes)
                    .map_err(|_| self.transport_error())
            },
        )
    }

    /// 只供预编码估算位宽。使用此路径的连接，所有主动请求统一在入队时领号。
    pub(crate) fn request_id_hint(&self) -> u64 {
        self.correlations.next_id.load(Ordering::Relaxed)
    }

    pub(crate) fn enqueue_prepared_rpc(
        &self,
        request: PreparedRequest,
        method: &'static str,
        timeout: RpcTimeout,
        on_response_sync: Option<OnResponseSync>,
    ) -> Result<PendingRpc<'_>, DriverError> {
        self.correlations.register(
            method,
            timeout,
            on_response_sync.map(map_rpc_hook),
            |entry| self.submit_prepared(request, Some(entry)),
        )
    }

    pub(crate) fn send_prepared(&self, request: PreparedRequest) -> Result<(), DriverError> {
        self.submit_prepared(request, None).map(|_| ())
    }

    fn submit_prepared(
        &self,
        mut request: PreparedRequest,
        entry: Option<PendingCorrelationEntry<Box<RawValue>>>,
    ) -> Result<RpcCorrelationId, DriverError> {
        let (lock, cv) = &*self.stdin_queue.inner;
        loop {
            // 普通调用仍按待决表 → 写队列加锁。中断只取写队列，不等应答或空位。
            let mut pending = entry
                .as_ref()
                .map(|_| self.correlations.lock_pending())
                .transpose()?;
            let mut queue = lock.lock().map_err(|_| self.transport_error())?;
            if self.cancel.is_cancelled() || !queue.can_push() {
                drop(queue);
                drop(pending);
                return Err(self.transport_error());
            }
            let number = self.request_id_hint();
            if !(1..=request.max_id).contains(&number) || number == u64::MAX {
                return Err(DriverError::InvalidPayload {
                    context: "出站 RPC 请求编号已耗尽",
                });
            }
            let width = number.ilog10() as usize + 1;
            if width > request.digits.len() {
                drop(queue);
                drop(pending);
                request.widen(width)?;
                continue;
            }
            let id = RpcCorrelationId::U64(number);
            if let Some(map) = &pending {
                ensure_available(map, &id)?;
            }
            let mut digits = &mut request.line[request.digits.clone()];
            write!(digits, "{number}").map_err(|_| DriverError::InvalidPayload {
                context: "出站 RPC 请求编号无效",
            })?;
            if !digits.is_empty() {
                return Err(DriverError::InvalidPayload {
                    context: "出站 RPC 请求编号位宽无效",
                });
            }
            if let (Some(map), Some(entry)) = (pending.as_mut(), entry) {
                map.insert(id.clone(), entry);
            }
            queue.queue.push_back(request.line);
            self.correlations
                .next_id
                .store(number + 1, Ordering::Relaxed);
            cv.notify_one();
            return Ok(id);
        }
    }

    /// 在同步读线程收到入站响应时提取待决条目、触发 `on_response_sync` 并交付结果。
    pub fn complete_response<F>(
        &self,
        id: &RpcCorrelationId,
        outcome: Result<Box<RawValue>, (i64, String, &'static str)>,
        map_error: F,
    ) where
        F: FnOnce(i64, String, &'static str) -> DriverError,
    {
        let _ = self
            .correlations
            .complete_with(id, outcome, |(code, msg, _), method| {
                map_error(code, msg, method)
            });
    }

    /// 在连接关闭或异常中断时排空所有待决请求与待决反向审批。
    pub fn fail_pending(&self) {
        self.pending_permissions.clear_all();
        if self.correlations.has_pending() {
            let error = self.transport_error();
            self.correlations.fail_all(&error);
        }
    }
}

#[cfg(test)]
impl RpcRouter {
    pub(crate) fn with_request_id_for_test(next: u64) -> Self {
        let router = Self::new(8, CancellationToken::new());
        router.correlations.next_id.store(next, Ordering::Relaxed);
        router
    }

    pub(crate) fn take_test_frame(&self) -> Option<Vec<u8>> {
        self.stdin_queue.inner.0.lock().unwrap().queue.pop_front()
    }

    pub(crate) fn pending_test_count(&self) -> usize {
        self.correlations.pending.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::acp::protocol::StandardAcpCodec;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn vi022_number_slot_validation_and_rejected_hook_cleanup() {
        struct DropProbe(Arc<RpcRouter>);
        impl Drop for DropProbe {
            fn drop(&mut self) {
                assert!(self.0.correlations.pending.try_lock().is_ok());
                assert!(self.0.stdin_queue.inner.0.try_lock().is_ok());
            }
        }

        for range in [0..0, 0..2, 0..3, 0..usize::MAX] {
            assert!(matches!(
                PreparedRequest::new(b"1x".to_vec(), range, 9),
                Err(DriverError::InvalidPayload { .. })
            ));
        }
        let router = Arc::new(RpcRouter::new(4, CancellationToken::new()));
        let _active = router
            .enqueue_rpc(
                1.into(),
                "first",
                b"{}".to_vec(),
                RpcTimeout::Unbounded,
                None,
            )
            .unwrap();
        let probe = DropProbe(Arc::clone(&router));
        let request = PreparedRequest::new(b"1".to_vec(), 0..1, 9).unwrap();
        let duplicate = router.enqueue_prepared_rpc(
            request,
            "second",
            RpcTimeout::Unbounded,
            Some(Box::new(move |_| drop(probe))),
        );
        assert!(matches!(duplicate, Err(DriverError::InvalidPayload { .. })));
        assert_eq!(router.request_id_hint(), 1);
        assert_eq!(router.pending_test_count(), 1);
    }

    #[test]
    fn dialect_blank_line_policy_and_standard_codec_reject_blank() {
        const {
            assert!(!StandardAcpCodec::ALLOW_BLANK_LINES);
        }
        assert!(!WireDialect::StandardJsonRpc2.allow_blank_lines());
        assert!(WireDialect::HeaderlessJsonRpc.allow_blank_lines());
        assert!(WireDialect::TaggedRecordJsonl.allow_blank_lines());

        assert!(matches!(
            StandardAcpCodec::parse_line(b""),
            Err(DriverError::InvalidPayload { .. })
        ));
        assert!(matches!(
            StandardAcpCodec::parse_line(b"   "),
            Err(DriverError::InvalidPayload { .. })
        ));
    }

    #[tokio::test]
    async fn router_supports_u64_str_ids_sync_hook_and_bounded_vs_unbounded_timeouts() {
        let router = Arc::new(RpcRouter::new(16, CancellationToken::new()));
        let sync_flag = Arc::new(AtomicBool::new(false));
        let sync_flag_hook = Arc::clone(&sync_flag);

        let p_u64 = router
            .enqueue_rpc(
                RpcCorrelationId::U64(1),
                "session/new",
                b"{}".to_vec(),
                RpcTimeout::Bounded(Duration::from_secs(2)),
                Some(Box::new(move |raw| {
                    if raw.get().contains("s1") {
                        sync_flag_hook.store(true, Ordering::Release);
                    }
                })),
            )
            .expect("enqueue u64");
        let p_str = router
            .enqueue_rpc(
                RpcCorrelationId::from("req-str-1"),
                "prompt",
                b"{}".to_vec(),
                RpcTimeout::Unbounded,
                None,
            )
            .expect("enqueue str");

        let raw_s1 = RawValue::from_string("{\"sessionId\":\"s1\"}".to_owned()).expect("raw");
        router.complete_response(&RpcCorrelationId::U64(1), Ok(raw_s1), |c, m, _| {
            DriverError::JsonRpcError {
                code: c,
                hint: DriverErrorHint::None,
                message: m,
            }
        });
        assert!(sync_flag.load(Ordering::Acquire));
        let res_u64 = p_u64.wait().await.expect("wait u64");
        assert!(res_u64.get().contains("s1"));

        // Unbounded 在短时间后仍可正常完成。
        tokio::time::sleep(Duration::from_millis(25)).await;
        let raw_ok = RawValue::from_string("{\"ok\":true}".to_owned()).expect("raw ok");
        router.complete_response(
            &RpcCorrelationId::from("req-str-1"),
            Ok(raw_ok),
            |c, m, _| DriverError::JsonRpcError {
                code: c,
                hint: DriverErrorHint::None,
                message: m,
            },
        );
        assert!(p_str.wait().await.expect("wait str").get().contains("true"));

        // Bounded 超时精确触发 Timeout。
        let p_timeout = router
            .enqueue_rpc(
                RpcCorrelationId::U64(2),
                "bounded_op",
                b"{}".to_vec(),
                RpcTimeout::Bounded(Duration::from_millis(15)),
                None,
            )
            .expect("enqueue timeout");
        assert_eq!(
            p_timeout.wait().await.err(),
            Some(DriverError::Timeout {
                operation: "bounded_op"
            })
        );
        // ACP-005：Bounded 超时返回后待决请求槽位必须立即清理归零。
        assert!(
            !router.has_pending(),
            "Bounded 超时后待决请求槽位必须已清理归零"
        );
    }

    #[test]
    fn router_stderr_diagnosis_populates_structured_hint_and_blocks_false_positives() {
        let router_tos = RpcRouter::new(8, CancellationToken::new());
        router_tos.push_stderr_chunk(b"HTTP 403 Terms of Service restricted SYN_SECRET_ROUTER");
        let err_tos = router_tos.transport_error();
        assert_eq!(err_tos.risk_hint(), DriverErrorHint::PolicyRestricted);
        assert!(
            !err_tos.to_string().contains("SYN_SECRET_ROUTER"),
            "传输错误含标准错误原文"
        );

        let router_rate = RpcRouter::new(8, CancellationToken::new());
        router_rate.push_stderr_chunk(b"429 too many requests");
        assert_eq!(
            router_rate.transport_error().risk_hint(),
            DriverErrorHint::RateLimited
        );

        let router_quota = RpcRouter::new(8, CancellationToken::new());
        router_quota.push_stderr_chunk(b"insufficient_quota on account");
        assert_eq!(
            router_quota.transport_error().risk_hint(),
            DriverErrorHint::QuotaExceeded
        );

        let router_benign = RpcRouter::new(8, CancellationToken::new());
        router_benign
            .push_stderr_chunk(b"author authority oauth listener on port=14010 at line 4290");
        let err_benign = router_benign.transport_error();
        assert_eq!(err_benign.risk_hint(), DriverErrorHint::None);
        assert_eq!(
            err_benign,
            DriverError::TransportClosed {
                hint: DriverErrorHint::None,
                stderr_summary: Some("Harness 在 stderr 上输出了诊断".to_owned()),
            }
        );
    }

    #[test]
    fn stdin_writer_queue_is_closed_tracks_close_state() {
        let q = StdinWriterQueue::new(4);
        assert!(!q.is_closed());
        q.close();
        assert!(q.is_closed());
        assert!(q.push_line(b"{}".to_vec()).is_err());
    }
}
