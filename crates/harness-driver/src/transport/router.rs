//! 多协议传输路由器：方言编码器特征、泛化关联键、分级超时、在途反向审批同步与读线程原子钩子。

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use serde_json::value::RawValue;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::error::{DriverError, DriverErrorHint};
use crate::transport::framing::MAX_FRAME_BYTES;

/// 有界 `stderr` 尾缓冲最大保留字节数（`4 KiB`）。
const MAX_STDERR_TAIL_BYTES: usize = 4096;
/// `stdout` EOF 后等待 `stderr` 排空的有限最大窗口（`50 ms`）。
const STDERR_DRAIN_WAIT_MAX: Duration = Duration::from_millis(50);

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
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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

impl fmt::Display for RpcCorrelationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::U64(v) => write!(f, "{v}"),
            Self::I64(v) => write!(f, "{v}"),
            Self::Str(v) => f.write_str(v),
        }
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
        if state.closed || state.queue.len() >= state.max_capacity {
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

type RpcRawResult = Result<Box<RawValue>, DriverError>;

struct PendingRpcEntry {
    method: &'static str,
    tx: oneshot::Sender<RpcRawResult>,
    on_response_sync: Option<OnResponseSync>,
}

/// 挂起中的单次 RPC 等待句柄（`Drop` 时自动清理未收口槽位）。
pub struct PendingRpc<'a> {
    id: RpcCorrelationId,
    router: &'a RpcRouter,
    rx: oneshot::Receiver<RpcRawResult>,
    deadline: Option<tokio::time::Instant>,
    method: &'static str,
}

impl PendingRpc<'_> {
    /// 等待响应返回，按 [`RpcTimeout`] 决定是否应用截止计时。
    ///
    /// # Errors
    ///
    /// 超时、传输关闭或对端返回协议错误时返回 [`DriverError`]。
    pub async fn wait(mut self) -> Result<Box<RawValue>, DriverError> {
        match self.deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, &mut self.rx).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err(self.router.transport_error()),
                Err(_) => Err(DriverError::Timeout {
                    operation: self.method,
                }),
            },
            None => match (&mut self.rx).await {
                Ok(outcome) => outcome,
                Err(_) => Err(self.router.transport_error()),
            },
        }
    }
}

impl Drop for PendingRpc<'_> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.router.pending.lock() {
            map.remove(&self.id);
        }
    }
}

/// 连接级通用 JSONL RPC 路由器（管理待决表、错误锁存、写队列与在途反向请求计数）。
pub struct RpcRouter {
    next_id: AtomicU64,
    pending: Mutex<HashMap<RpcCorrelationId, PendingRpcEntry>>,
    pending_permissions: Arc<PendingPermissionRegistry<RpcCorrelationId>>,
    fatal_error: OnceLock<DriverError>,
    stderr_seen: AtomicBool,
    stderr_done: AtomicBool,
    stderr_tail: Mutex<VecDeque<u8>>,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
}

impl RpcRouter {
    /// 构建传输路由器。
    #[must_use]
    pub fn new(stdin_capacity: usize, cancel: CancellationToken) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            pending_permissions: Arc::new(PendingPermissionRegistry::default()),
            fatal_error: OnceLock::new(),
            stderr_seen: AtomicBool::new(false),
            stderr_done: AtomicBool::new(false),
            stderr_tail: Mutex::new(VecDeque::new()),
            stdin_queue: StdinWriterQueue::new(stdin_capacity),
            cancel,
        }
    }

    /// 分配下一个单调递增的无符号整数关联键（零堆分配）。
    #[must_use]
    pub fn next_u64_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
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
        self.stderr_seen.store(true, Ordering::Relaxed);
    }

    /// 写入标准错误输出尾部有界缓冲区（最多保留末尾 4 KiB），用于脱敏风控信号识别。
    pub fn push_stderr_chunk(&self, bytes: &[u8]) {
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

    /// 标记 `stderr` 读线程已完成 EOF 排空。
    pub fn mark_stderr_done(&self) {
        self.stderr_done.store(true, Ordering::Release);
    }

    /// 在 `stdout` 读线程结束前按有界窗口等待 `stderr` 读线程排空，避免瞬态风控报文竞争丢失。
    pub fn wait_stderr_drained(&self) {
        let deadline = std::time::Instant::now() + STDERR_DRAIN_WAIT_MAX;
        while !self.stderr_done.load(Ordering::Acquire) {
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn stderr_risk_diagnosis(&self) -> (DriverErrorHint, Option<String>) {
        if !self.stderr_seen.load(Ordering::Relaxed) {
            return (DriverErrorHint::None, None);
        }
        let text = self.stderr_tail.lock().ok().map(|tail| {
            let bytes: Vec<u8> = tail.iter().copied().collect();
            String::from_utf8_lossy(&bytes).into_owned()
        });
        if let Some(raw) = text.as_deref() {
            let hint = DriverError::classify_text(raw);
            if let Some(label) = hint.safe_label() {
                return (hint, Some(label.to_owned()));
            }
        }
        (
            DriverErrorHint::None,
            Some("Harness 在 stderr 上输出了诊断".to_owned()),
        )
    }

    /// 锁存首个致命传输/分帧错误。
    pub fn set_fatal_error(&self, err: DriverError) {
        let _ = self.fatal_error.set(err);
    }

    /// 返回当前锁存的传输错误或默认通道关闭错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.fatal_error.get().cloned().unwrap_or_else(|| {
            let (hint, stderr_summary) = self.stderr_risk_diagnosis();
            DriverError::TransportClosed {
                hint,
                stderr_summary,
            }
        })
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
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(DriverError::LineTooLarge {
                limit: MAX_FRAME_BYTES,
            });
        }
        let (tx, rx) = oneshot::channel();
        let mut pending = self.pending.lock().map_err(|_| self.transport_error())?;
        if self.cancel.is_cancelled() {
            return Err(self.transport_error());
        }
        if pending.contains_key(&id) {
            return Err(DriverError::InvalidPayload {
                context: "重复的出站 RPC 关联标识",
            });
        }
        self.stdin_queue
            .push_line(bytes)
            .map_err(|_| self.transport_error())?;
        pending.insert(
            id.clone(),
            PendingRpcEntry {
                method,
                tx,
                on_response_sync,
            },
        );
        Ok(PendingRpc {
            id,
            router: self,
            rx,
            deadline: timeout.into_deadline(),
            method,
        })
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
        let entry = {
            let Ok(mut map) = self.pending.lock() else {
                return;
            };
            map.remove(id)
        };
        let Some(entry) = entry else {
            return;
        };
        let mapped = match outcome {
            Ok(raw) => {
                if let Some(hook) = entry.on_response_sync {
                    hook(&raw);
                }
                Ok(raw)
            }
            Err((code, msg, _)) => Err(map_error(code, msg, entry.method)),
        };
        let _ = entry.tx.send(mapped);
    }

    /// 在连接关闭或异常中断时排空所有待决请求与待决反向审批。
    pub fn fail_pending(&self) {
        self.pending_permissions.clear_all();
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        if !pending.is_empty() {
            let error = self.transport_error();
            for (_, entry) in pending.drain() {
                let _ = entry.tx.send(Err(error.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::acp::protocol::StandardAcpCodec;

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
    }

    #[test]
    fn router_stderr_diagnosis_populates_structured_hint_and_blocks_false_positives() {
        let router_tos = RpcRouter::new(8, CancellationToken::new());
        router_tos.push_stderr_chunk(b"HTTP 403 Terms of Service restricted SYN_SECRET_ROUTER");
        let err_tos = router_tos.transport_error();
        assert_eq!(err_tos.risk_hint(), DriverErrorHint::PolicyRestricted);
        assert!(!err_tos.to_string().contains("SYN_SECRET_ROUTER"));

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
}
