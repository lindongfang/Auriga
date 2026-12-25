//! L1 统一的受管进程三线程管道运行时（`StdioPipeRuntime`）与诊断缓冲。
//!
//! 封装 `ManagedProcessGroup` 生命周期、有界 `StdinWriterQueue` 写线程、严格 LF 单行上限
//! `stdout` 读线程、`stderr` 4 KiB 尾部风控缓冲与 50ms 有界排空等待，以及优雅关闭至强杀
//! 进程树并 `join` 全部 I/O 线程的确定性回收路径。

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use auriga_platform::process::{
    ManagedProcessGroup, ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio,
};
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use crate::error::{DriverError, DriverErrorHint};
use crate::transport::framing::{MAX_FRAME_BYTES, read_jsonl_stream_with_limit};
use crate::transport::process_adapter::spawn_managed_process_async;
use crate::transport::router::{StdinWriterQueue, WireDialect};

/// 默认 `stdin` 有界写队列最大帧数。
pub const DEFAULT_STDIN_QUEUE_CAPACITY: usize = 256;
/// `Drop` 阶段强制回收进程树的默认兜底等待超时。
pub const DEFAULT_DROP_FORCE_TIMEOUT: Duration = Duration::from_millis(500);
/// 有界 `stderr` 尾缓冲最大保留字节数（`4 KiB`）。
pub const MAX_STDERR_TAIL_BYTES: usize = 4096;
/// `stdout` EOF 后等待 `stderr` 排空的有限最大窗口（`50 ms`）。
pub const STDERR_DRAIN_WAIT_MAX: Duration = Duration::from_millis(50);

/// 连接级传输致命错误锁存与有界 `stderr` 尾部风控诊断缓冲。
pub struct TransportDiagnostics {
    fatal_error: OnceLock<DriverError>,
    stderr_seen: AtomicBool,
    stderr_done: (Mutex<bool>, Condvar),
    stderr_tail: Mutex<VecDeque<u8>>,
}

impl Default for TransportDiagnostics {
    fn default() -> Self {
        Self::new()
    }
}

impl TransportDiagnostics {
    /// 创建新的传输诊断状态容器。
    #[must_use]
    pub fn new() -> Self {
        Self {
            fatal_error: OnceLock::new(),
            stderr_seen: AtomicBool::new(false),
            stderr_done: (Mutex::new(false), Condvar::new()),
            stderr_tail: Mutex::new(VecDeque::new()),
        }
    }

    /// 标记标准错误流曾收到输出。
    pub fn mark_stderr_seen(&self) {
        self.stderr_seen.store(true, Ordering::Relaxed);
    }

    /// 写入标准错误输出尾部有界缓冲区（最多保留末尾 `4 KiB`），用于脱敏风控信号识别。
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

    /// 标记 `stderr` 读线程已完成 EOF 排空并唤醒等待方。
    pub fn mark_stderr_done(&self) {
        let (lock, cv) = &self.stderr_done;
        if let Ok(mut done) = lock.lock() {
            *done = true;
            cv.notify_all();
        }
    }

    /// 在 `stdout` 读线程结束前按有界窗口（`50ms`）等待 `stderr` 读线程排空，避免瞬态风控报文竞争丢失。
    pub fn wait_stderr_drained(&self) {
        let (lock, cv) = &self.stderr_done;
        let Ok(guard) = lock.lock() else {
            return;
        };
        if *guard {
            return;
        }
        let deadline = Instant::now() + STDERR_DRAIN_WAIT_MAX;
        let mut current = guard;
        while !*current {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let Ok((next, wait_res)) = cv.wait_timeout(current, remaining) else {
                break;
            };
            current = next;
            if wait_res.timed_out() {
                break;
            }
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

    /// 锁存首个致命传输/分帧错误（仅保留首错）。
    pub fn set_fatal_error(&self, err: DriverError) {
        let _ = self.fatal_error.set(err);
    }

    /// 返回当前锁存的传输错误或根据 `stderr` 诊断推导的脱敏关闭错误。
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
}

/// 受管进程 stdio 三线程管道运行时配置。
#[derive(Clone)]
pub struct StdioPipeConfig {
    /// 平台无 Shell 子进程启动规格（拉起前强制设标准流为 `Piped`）。
    pub spec: ManagedProcessSpec,
    /// `stdin` 有界写队列容量。
    pub stdin_queue_capacity: usize,
    /// `stdout` 单帧字节硬上限（被钳制在 `1..=MAX_FRAME_BYTES`）。
    pub max_frame_bytes: usize,
    /// 是否容忍纯空白/空行心跳帧。
    pub allow_blank_lines: bool,
    /// 优雅停机关闭 `stdin` 后等待子进程自然退出的窗口。
    pub shutdown_grace_timeout: Duration,
    /// 超出优雅窗口后强杀整棵受管进程树的兜底超时。
    pub shutdown_force_timeout: Duration,
    /// `Drop` 兜底强杀进程树的等待上限。
    pub drop_force_timeout: Duration,
    /// 三个专用 I/O 线程名称前缀（实际命名为 `<prefix>-stdin` / `-stdout` / `-stderr`）。
    pub thread_name_prefix: &'static str,
}

impl StdioPipeConfig {
    /// 基于子进程规格、线格式方言与线程名前缀创建默认管道配置。
    #[must_use]
    pub fn new(
        mut spec: ManagedProcessSpec,
        dialect: WireDialect,
        thread_name_prefix: &'static str,
    ) -> Self {
        spec.stdin = ProcessStdio::Piped;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;
        Self {
            spec,
            stdin_queue_capacity: DEFAULT_STDIN_QUEUE_CAPACITY,
            max_frame_bytes: MAX_FRAME_BYTES,
            allow_blank_lines: dialect.allow_blank_lines(),
            shutdown_grace_timeout: Duration::from_millis(500),
            shutdown_force_timeout: Duration::from_secs(3),
            drop_force_timeout: DEFAULT_DROP_FORCE_TIMEOUT,
            thread_name_prefix,
        }
    }

    pub(crate) fn effective_max_frame_bytes(&self) -> usize {
        self.max_frame_bytes.clamp(1, MAX_FRAME_BYTES)
    }
}

/// 管道构建阶段向帧处理器注入的共享运行上下文。
pub struct StdioPipeContext {
    runtime_handle: Handle,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
    diagnostics: Arc<TransportDiagnostics>,
    max_frame_bytes: usize,
}

impl StdioPipeContext {
    /// 返回关联的 Tokio 运行时句柄。
    #[must_use]
    pub fn runtime_handle(&self) -> &Handle {
        &self.runtime_handle
    }

    /// 返回绑定 `stdin` 有界写队列。
    #[must_use]
    pub fn stdin_queue(&self) -> &StdinWriterQueue {
        &self.stdin_queue
    }

    /// 返回连接级取消令牌。
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    /// 返回共享诊断状态容器。
    #[must_use]
    pub fn diagnostics(&self) -> &Arc<TransportDiagnostics> {
        &self.diagnostics
    }

    /// 返回生效的单帧字节上限。
    #[must_use]
    pub const fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }
}

/// 同步 `stdout` 读线程逐帧处理回调契约。
pub trait StdioPipeHandler: Send + 'static {
    /// 处理单行 UTF-8 字节帧（不含行尾换行符）。
    ///
    /// # Errors
    ///
    /// 返回致命协议或分帧错误以终止读循环并锁存至 [`TransportDiagnostics`]。
    fn on_frame(&mut self, frame: &[u8]) -> Result<(), DriverError>;

    /// 在读循环退出、取消并完成 `stderr` 有界排空后触发一次。
    fn on_closed(&mut self, error: &DriverError);
}

struct LiveResources {
    group: ManagedProcessGroup,
    writer_thread: JoinHandle<()>,
    stdout_thread: JoinHandle<()>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl LiveResources {
    fn terminate_and_join(mut self, force: Duration) -> Result<(), DriverError> {
        self.group.attach_pumps(
            [self.writer_thread, self.stdout_thread]
                .into_iter()
                .chain(self.stderr_thread),
        );
        let term_res = self.group.terminate_and_wait(force);
        let diag = self.group.last_termination_diagnostics();
        term_res.map_err(|err| DriverError::ShutdownFailed {
            reason: match diag {
                Some(diag) => format!("{err} ({diag})"),
                None => err.to_string(),
            },
        })
    }
}

/// 校验出站 JSONL 单行帧长度与裸换行符约束。
///
/// # Errors
///
/// 帧长度超过 `max_frame_bytes` 返回 [`DriverError::LineTooLarge`]；包含 `\n` 或 `\r` 返回
/// [`DriverError::InvalidPayload`]。
pub(crate) fn validate_outgoing_frame(
    bytes: &[u8],
    max_frame_bytes: usize,
) -> Result<(), DriverError> {
    if bytes.len() > max_frame_bytes {
        return Err(DriverError::LineTooLarge {
            limit: max_frame_bytes,
        });
    }
    if bytes.contains(&b'\n') || bytes.contains(&b'\r') {
        return Err(DriverError::InvalidPayload {
            context: "出站 JSONL 帧不得包含裸换行符",
        });
    }
    Ok(())
}

type ShutdownReceipt = tokio::sync::watch::Receiver<Option<Result<(), DriverError>>>;
async fn await_shutdown(mut receipt: ShutdownReceipt) -> Result<(), DriverError> {
    loop {
        if let Some(result) = receipt.borrow_and_update().clone() {
            return result;
        }
        receipt
            .changed()
            .await
            .map_err(|_| DriverError::ShutdownFailed {
                reason: "回收任务未确认".into(),
            })?;
    }
}

/// 受管子进程三线程 stdio 管道运行时。
pub struct StdioPipeRuntime {
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
    diagnostics: Arc<TransportDiagnostics>,
    max_frame_bytes: usize,
    shutdown_grace_timeout: Duration,
    shutdown_force_timeout: Duration,
    drop_force_timeout: Duration,
    state: Mutex<Option<LiveResources>>,
    completion: OnceLock<ShutdownReceipt>,
}

impl StdioPipeRuntime {
    /// 拉起受管进程并启动 `stdin` / `stdout` / `stderr` 专用 I/O 线程。
    ///
    /// # Errors
    ///
    /// 进程拉起失败、管道缺失或线程启动失败时自动强杀进程树并返回 [`DriverError::ProcessSpawnFailed`]。
    pub async fn spawn<F, H>(
        registry: Arc<ManagedProcessRegistry>,
        mut config: StdioPipeConfig,
        build_handler: F,
    ) -> Result<Self, DriverError>
    where
        F: FnOnce(&StdioPipeContext) -> H,
        H: StdioPipeHandler,
    {
        config.spec.stdin = ProcessStdio::Piped;
        config.spec.stdout = ProcessStdio::Piped;
        config.spec.stderr = ProcessStdio::Piped;

        let max_frame_bytes = config.effective_max_frame_bytes();
        let queue_capacity = config.stdin_queue_capacity.max(1);
        let allow_blank_lines = config.allow_blank_lines;
        let grace = config.shutdown_grace_timeout;
        let force = config.shutdown_force_timeout;
        let drop_force = config.drop_force_timeout;
        let prefix = config.thread_name_prefix;

        #[cfg(feature = "test-support")]
        let observer = super::observer::start(&registry, &config.spec);
        let mut spawned = spawn_managed_process_async(registry, config.spec).await?;
        let Some(stdin_file) = spawned.stdin.take() else {
            terminate_group_async(spawned.group, force).await;
            return Err(DriverError::ProcessSpawnFailed {
                reason: "未返回受管进程 stdin 管道写端".to_owned(),
            });
        };
        let Some(stdout_file) = spawned.stdout.take() else {
            drop(stdin_file);
            terminate_group_async(spawned.group, force).await;
            return Err(DriverError::ProcessSpawnFailed {
                reason: "未返回受管进程 stdout 管道读端".to_owned(),
            });
        };
        let stderr_file = spawned.stderr.take();

        let runtime_handle = Handle::current();
        let stdin_queue = StdinWriterQueue::new(queue_capacity);
        let cancel = CancellationToken::new();
        let diagnostics = Arc::new(TransportDiagnostics::new());
        let ctx = StdioPipeContext {
            runtime_handle,
            stdin_queue: stdin_queue.clone(),
            cancel: cancel.clone(),
            diagnostics: Arc::clone(&diagnostics),
            max_frame_bytes,
        };
        let handler = build_handler(&ctx);
        let pipes = PipeFiles {
            stdin: stdin_file,
            stdout: stdout_file,
            stderr: stderr_file,
        };
        let live = spawn_io_threads(
            spawned.group,
            pipes,
            PipeThreadParams {
                #[cfg(feature = "test-support")]
                observer,
                prefix,
                max_frame_bytes,
                allow_blank_lines,
                force_timeout: force,
            },
            &stdin_queue,
            &cancel,
            &diagnostics,
            handler,
        )
        .await?;

        Ok(Self {
            stdin_queue,
            cancel,
            diagnostics,
            max_frame_bytes,
            shutdown_grace_timeout: grace,
            shutdown_force_timeout: force,
            drop_force_timeout: drop_force,
            state: Mutex::new(Some(live)),
            completion: OnceLock::new(),
        })
    }

    /// 返回绑定 `stdin` 有界写队列。
    #[must_use]
    pub fn stdin_queue(&self) -> &StdinWriterQueue {
        &self.stdin_queue
    }

    /// 返回连接级取消令牌。
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    /// 返回诊断缓冲容器。
    #[must_use]
    pub fn diagnostics(&self) -> &Arc<TransportDiagnostics> {
        &self.diagnostics
    }

    /// 返回生效的单帧字节硬上限。
    #[must_use]
    pub const fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    /// 返回当前锁存的传输错误或 `stderr` 诊断关闭错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.diagnostics.transport_error()
    }

    /// 返回受管主进程的操作系统 PID（若尚未关闭）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|live| live.group.pid()))
    }

    /// 检查底层管道通道与受管进程句柄是否仍处于未停机、未关闭活跃态（非阻塞且零进程收割）。
    #[must_use]
    pub fn is_alive(&self) -> bool {
        !self.cancel.is_cancelled()
            && !self.stdin_queue.is_closed()
            && self.state.lock().is_ok_and(|guard| guard.is_some())
    }

    /// 校验出站帧长度与换行边界后投入写队列。
    ///
    /// # Errors
    ///
    /// 单行超限返回 [`DriverError::LineTooLarge`]，含裸换行符返回 [`DriverError::InvalidPayload`]，
    /// 已取消或队列已关闭返回 [`Self::transport_error`]。
    pub fn send_line(&self, bytes: Vec<u8>) -> Result<(), DriverError> {
        validate_outgoing_frame(&bytes, self.max_frame_bytes)?;
        if self.cancel.is_cancelled() {
            return Err(self.transport_error());
        }
        self.stdin_queue
            .push_line(bytes)
            .map_err(|_| self.transport_error())
    }

    /// 确定性优雅停机并在超期后强杀整棵进程树、回收全部 I/O 线程。
    ///
    /// # Errors
    ///
    /// 若进程树强制回收超时或阻塞任务异常退出返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.shutdown_with(|| {}).await
    }

    /// 在关闭写队列后、等待进程退出前执行清理钩子的确定性停机流程。
    ///
    /// # Errors
    ///
    /// 若进程树强制回收超时或阻塞任务异常退出返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown_with(&self, on_begin: impl FnOnce()) -> Result<(), DriverError> {
        self.cancel.cancel();
        self.stdin_queue.close();
        let receipt = self.completion.get_or_init(|| {
            on_begin();
            let (send, receive) = tokio::sync::watch::channel(None);
            let live = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(mut live) = live {
                let grace = self.shutdown_grace_timeout;
                let force = self.shutdown_force_timeout;
                tokio::task::spawn_blocking(move || {
                    let _ = live.group.wait_timeout(grace);
                    send.send_replace(Some(live.terminate_and_join(force)));
                });
            }
            receive
        });
        await_shutdown(receipt.clone()).await
    }
}

impl Drop for StdioPipeRuntime {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.stdin_queue.close();
        if let Ok(mut guard) = self.state.lock()
            && let Some(live) = guard.take()
        {
            let _ = live.terminate_and_join(self.drop_force_timeout);
        }
    }
}

struct PipeFiles {
    stdin: File,
    stdout: File,
    stderr: Option<File>,
}

struct PipeThreadParams {
    #[cfg(feature = "test-support")]
    observer: Option<Box<dyn super::observer::Connection>>,
    prefix: &'static str,
    max_frame_bytes: usize,
    allow_blank_lines: bool,
    force_timeout: Duration,
}

async fn terminate_group_async(mut group: ManagedProcessGroup, force: Duration) {
    let _ = tokio::task::spawn_blocking(move || group.terminate_and_wait(force)).await;
}

async fn rollback_failed_spawn(
    mut group: ManagedProcessGroup,
    force: Duration,
    cancel: &CancellationToken,
    stdin_queue: &StdinWriterQueue,
    writer_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
) {
    cancel.cancel();
    stdin_queue.close();
    let _ = tokio::task::spawn_blocking(move || {
        group.attach_pumps(writer_thread.into_iter().chain(stderr_thread));
        let _ = group.terminate_and_wait(force);
    })
    .await;
}

async fn spawn_io_threads<H: StdioPipeHandler>(
    group: ManagedProcessGroup,
    pipes: PipeFiles,
    params: PipeThreadParams,
    stdin_queue: &StdinWriterQueue,
    cancel: &CancellationToken,
    diagnostics: &Arc<TransportDiagnostics>,
    handler: H,
) -> Result<LiveResources, DriverError> {
    let stderr_thread = if let Some(file) = pipes.stderr {
        match spawn_stderr_thread(params.prefix, file, Arc::clone(diagnostics)) {
            Ok(handle) => Some(handle),
            Err(err) => {
                drop(pipes.stdin);
                drop(pipes.stdout);
                rollback_failed_spawn(group, params.force_timeout, cancel, stdin_queue, None, None)
                    .await;
                return Err(err);
            }
        }
    } else {
        diagnostics.mark_stderr_done();
        None
    };

    let writer_thread = match spawn_stdin_thread(
        #[cfg(feature = "test-support")]
        params.observer,
        params.prefix,
        pipes.stdin,
        stdin_queue.clone(),
        cancel.clone(),
    ) {
        Ok(handle) => handle,
        Err(err) => {
            drop(pipes.stdout);
            rollback_failed_spawn(
                group,
                params.force_timeout,
                cancel,
                stdin_queue,
                None,
                stderr_thread,
            )
            .await;
            return Err(err);
        }
    };

    let stdout_thread = match spawn_stdout_thread(
        params.prefix,
        pipes.stdout,
        params.max_frame_bytes,
        params.allow_blank_lines,
        stdin_queue.clone(),
        cancel.clone(),
        Arc::clone(diagnostics),
        handler,
    ) {
        Ok(handle) => handle,
        Err(err) => {
            rollback_failed_spawn(
                group,
                params.force_timeout,
                cancel,
                stdin_queue,
                Some(writer_thread),
                stderr_thread,
            )
            .await;
            return Err(err);
        }
    };

    Ok(LiveResources {
        group,
        writer_thread,
        stdout_thread,
        stderr_thread,
    })
}

fn spawn_stdin_thread(
    #[cfg(feature = "test-support")] mut observer: Option<Box<dyn super::observer::Connection>>,
    prefix: &str,
    mut stdin_file: File,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name(format!("{prefix}-stdin"))
        .spawn(move || {
            while let Some(line) = stdin_queue.pop_blocking() {
                if cancel.is_cancelled() {
                    break;
                }
                if stdin_file.write_all(&line).is_err() || stdin_file.flush().is_err() {
                    cancel.cancel();
                    break;
                }
                #[cfg(feature = "test-support")]
                if let Some(o) = observer.as_mut() {
                    o.sent(&line);
                }
            }
            drop(stdin_file);
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdin 写线程：{err}"),
        })
}

fn spawn_stderr_thread(
    prefix: &str,
    mut stderr_file: File,
    diagnostics: Arc<TransportDiagnostics>,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name(format!("{prefix}-stderr"))
        .spawn(move || {
            let mut buf = [0_u8; 4096];
            loop {
                match stderr_file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => diagnostics.push_stderr_chunk(&buf[..n]),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            diagnostics.mark_stderr_done();
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stderr 读线程：{err}"),
        })
}

#[allow(clippy::too_many_arguments)]
fn spawn_stdout_thread<H: StdioPipeHandler>(
    prefix: &str,
    mut stdout_file: File,
    max_frame_bytes: usize,
    allow_blank_lines: bool,
    stdin_queue: StdinWriterQueue,
    cancel: CancellationToken,
    diagnostics: Arc<TransportDiagnostics>,
    mut handler: H,
) -> Result<JoinHandle<()>, DriverError> {
    std::thread::Builder::new()
        .name(format!("{prefix}-stdout"))
        .spawn(move || {
            let stream_res = read_jsonl_stream_with_limit(
                &mut stdout_file,
                &cancel,
                max_frame_bytes,
                allow_blank_lines,
                |frame| handler.on_frame(frame),
            );
            if let Err(err) = stream_res {
                diagnostics.set_fatal_error(err);
            }
            cancel.cancel();
            stdin_queue.close();
            diagnostics.wait_stderr_drained();
            let closed_err = diagnostics.transport_error();
            handler.on_closed(&closed_err);
        })
        .map_err(|err| DriverError::ProcessSpawnFailed {
            reason: format!("无法创建 stdout 读线程：{err}"),
        })
}

#[cfg(test)]
mod shutdown_receipt_tests {
    use super::*;
    #[tokio::test]
    async fn cancelled_waiter_and_repeated_shutdown_observe_same_failure() {
        let (sender, receiver) = tokio::sync::watch::channel(None);
        let waiter = tokio::spawn(await_shutdown(receiver.clone()));
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        waiter.abort();
        let failure = Err(DriverError::ShutdownFailed {
            reason: "controlled".into(),
        });
        sender.send_replace(Some(failure.clone()));
        assert_eq!(await_shutdown(receiver.clone()).await, failure);
        assert_eq!(await_shutdown(receiver).await, failure);
    }
}
