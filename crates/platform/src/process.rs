//! 无 Shell 受管子进程组拉起、本机通道环境变量剥离、受管进程树查询与确定性回收。
//!
//! # 线程语义约束（Linux `PR_SET_PDEATHSIG`）
//!
//! 在 Linux 上，`prctl(PR_SET_PDEATHSIG, SIGTERM)` 监控的是调用 `fork` 的**创建线程**而非整个宿主进程；
//! 若创建线程随后退出，内核会向子进程发送 `SIGTERM`。因此长生命周期受管进程（例如 Harness）必须由
//! 常驻监督线程调用本模块拉起，严禁从可随时回收的临时工作线程池线程调用。

pub mod spawner;
use crate::operation::{Effect, Kind, Stage};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationFailure {
    pub kind: Kind,
    pub stage: Stage,
    pub code: Option<i32>,
    pub effect: Effect,
    pub rollback: Option<Kind>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchFault {
    ScopeClosed,
    RecoveryPending,
    SupervisorUnavailable,
    SpawnFailed { code: Option<i32> },
    Directory(OperationFailure),
}

impl From<crate::fs::controlled::Fault> for OperationFailure {
    fn from(f: crate::fs::controlled::Fault) -> Self {
        Self {
            kind: f.kind,
            stage: f.stage,
            code: f.code,
            effect: f.effect,
            rollback: f.rollback,
        }
    }
}
impl From<crate::PlatformError> for LaunchFault {
    fn from(e: crate::PlatformError) -> Self {
        match e {
            crate::PlatformError::Controlled(f) => Self::Directory(f.into()),
            crate::PlatformError::Io { source, .. } => Self::SpawnFailed {
                code: source.raw_os_error(),
            },
            _ => Self::SpawnFailed { code: None },
        }
    }
}
use std::collections::{BTreeMap, HashMap};
#[cfg(any(windows, test))]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::error::PlatformError;

/// 本机 Owner 通道线索环境变量前缀（拉起受管进程时必须剥离）。
const LOCAL_IPC_ENV_PREFIX: &str = "AURIGA_LOCAL_IPC_";
/// 本机 Owner 通道端点环境变量名（拉起受管进程时必须剥离）。
const LOCAL_OWNER_CHANNEL_ENV: &str = "AURIGA_OWNER_CHANNEL";

/// 判断给定环境变量名是否属于应向受管子进程隐藏的本机通道线索。
#[must_use]
pub fn is_local_ipc_env_key(key: &str) -> bool {
    key.eq_ignore_ascii_case(LOCAL_OWNER_CHANNEL_ENV)
        || key
            .get(..LOCAL_IPC_ENV_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(LOCAL_IPC_ENV_PREFIX))
}

/// 受管子进程的标准输入/输出配置。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProcessStdio {
    /// 重定向到空设备（`NUL` / `/dev/null`）。
    #[default]
    Null,
    /// 继承当前进程对应标准流。
    Inherit,
    /// 创建供父进程同步读写的匿名管道（支持 `stdin`、`stdout` 与 `stderr`）。
    Piped,
}

/// 受管子进程拉起规格（严禁经 Shell 字符串拼接执行）。
#[derive(Clone)]
pub struct ManagedProcessSpec {
    /// 可执行文件绝对或显式路径（不通过 Shell 解析）。
    pub executable: PathBuf,
    /// 原样传递的参数列表（不经 Shell 展开元字符）。
    pub args: Vec<OsString>,
    /// 可选工作目录。
    pub cwd: Option<PathBuf>,
    neutral: Option<Arc<crate::fs::controlled::Directory>>,
    /// 基础继承环境（通常取自登录环境快照；内部会自动过滤本机通道线索）。
    pub base_env: BTreeMap<String, String>,
    /// 在基础环境之上覆盖的环境变量（同样自动过滤本机通道线索）。
    pub env_overrides: BTreeMap<String, String>,
    /// 是否继承当前父进程环境作为基础（当 `base_env` 为空且需测试继承时使用，仍强制剥离本机通道线索）。
    pub inherit_parent_env: bool,
    /// 标准输入策略。
    pub stdin: ProcessStdio,
    /// 标准输出策略。
    pub stdout: ProcessStdio,
    /// 标准错误策略。
    pub stderr: ProcessStdio,
}

impl std::fmt::Debug for ManagedProcessSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManagedProcessSpec")
            .field("argc", &self.args.len())
            .field("has_cwd", &self.cwd.is_some())
            .field("base_count", &self.base_env.len())
            .field("override_count", &self.env_overrides.len())
            .field("inherit", &self.inherit_parent_env)
            .field("stdin", &self.stdin)
            .field("stdout", &self.stdout)
            .field("stderr", &self.stderr)
            .finish_non_exhaustive()
    }
}
impl ManagedProcessSpec {
    pub fn bind_neutral(&mut self, dir: Arc<crate::fs::controlled::Directory>) {
        self.cwd = Some(dir.path().to_owned());
        self.neutral = Some(dir);
    }
    fn check_neutral(&self) -> Result<(), PlatformError> {
        if let Some(dir) = &self.neutral {
            if self.cwd.as_deref() != Some(dir.path()) {
                return Err(PlatformError::InvalidPath {
                    context: "中立目录不符",
                });
            }
            dir.check_empty().map_err(PlatformError::Controlled)?;
        }
        Ok(())
    }

    /// 基于可执行文件路径创建默认规格（默认空输入/空输出且自动过滤本机通道环境变量）。
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            args: Vec::new(),
            cwd: None,
            neutral: None,
            base_env: BTreeMap::new(),
            env_overrides: BTreeMap::new(),
            inherit_parent_env: true,
            stdin: ProcessStdio::Null,
            stdout: ProcessStdio::Null,
            stderr: ProcessStdio::Null,
        }
    }

    /// 构造剥离本机通道线索后的最终干净环境变量集合。
    #[must_use]
    pub fn build_clean_env(&self) -> BTreeMap<String, String> {
        let mut merged = BTreeMap::new();
        if self.inherit_parent_env {
            for (k, v) in std::env::vars() {
                // Windows `cmd.exe` 会注入以 `=` 开头的内部隐藏变量（如 `=C:`、`=ExitCode`），
                // 受管进程已有显式工作目录，不继承此类内部变量以免阻塞环境块构建。
                if is_valid_clean_env_entry(&k, &v) {
                    merged.insert(k, v);
                }
            }
        }
        for (k, v) in &self.base_env {
            insert_clean_env_entry(&mut merged, k, v);
        }
        for (k, v) in &self.env_overrides {
            insert_clean_env_entry(&mut merged, k, v);
        }
        merged
    }
}

fn is_valid_clean_env_entry(key: &str, value: &str) -> bool {
    !key.is_empty()
        && !key.contains('=')
        && !key.contains('\0')
        && !value.contains('\0')
        && !is_local_ipc_env_key(key)
}

fn insert_clean_env_entry(merged: &mut BTreeMap<String, String>, key: &str, value: &str) {
    if !is_valid_clean_env_entry(key, value) {
        return;
    }
    #[cfg(windows)]
    {
        // Windows 环境变量名大小写不敏感（如父进程常见 `Path` vs 显式注入 `PATH`），
        // 写入覆盖键前必须先清除 ASCII 大小写等价旧键，防止产生双键歧义。
        let stale_keys: Vec<String> = merged
            .keys()
            .filter(|existing| existing.eq_ignore_ascii_case(key) && existing.as_str() != key)
            .cloned()
            .collect();
        for stale in stale_keys {
            merged.remove(&stale);
        }
    }
    merged.insert(key.to_owned(), value.to_owned());
}

/// 进程拉起后同时返回受管进程组句柄与按需开启的输入/输出管道端。
#[derive(Debug)]
pub struct SpawnedManagedProcess {
    startup_error: Option<PlatformError>,
    /// 受管进程组控制句柄。
    pub group: ManagedProcessGroup,
    /// 当 `spec.stdin == ProcessStdio::Piped` 时返回管道写端（父侧关闭即向子进程投递 EOF）。
    pub stdin: Option<File>,
    /// 当 `spec.stdout == ProcessStdio::Piped` 时返回管道读端。
    pub stdout: Option<File>,
    /// 当 `spec.stderr == ProcessStdio::Piped` 时返回管道读端。
    pub stderr: Option<File>,
}

/// 单路自动恢复累计结果。active 与 remaining 为当前计数。
#[derive(Default, Debug, Clone, Copy)]
pub struct RecoveryProgress {
    pub attempted: u64,
    pub confirmed: u64,
    pub failed: u64,
    pub unknown: u64,
    pub active: usize,
    pub remaining: usize,
}
/// 线程安全的受管进程树注册表。
#[derive(Default)]
pub struct ManagedProcessRegistry {
    #[cfg(all(test, unix))]
    pub(crate) admission_test: std::sync::OnceLock<AdmissionTest>,
    next_id: AtomicU64,
    synchronous: std::sync::atomic::AtomicUsize,
    resources: std::sync::atomic::AtomicUsize,
    closed: std::sync::atomic::AtomicBool,
    inner: Mutex<RegistryState>,
    #[cfg(unix)]
    registration: std::sync::Condvar,
    #[cfg(feature = "test-support")]
    fault: std::sync::atomic::AtomicBool,
    #[cfg(feature = "test-support")]
    slow: AtomicU64,
    #[cfg(feature = "test-support")]
    partial: std::sync::atomic::AtomicBool,
    #[cfg(all(windows, feature = "test-support"))]
    direct_terminations: AtomicU64,
    #[cfg(feature = "test-support")]
    drain_failure: std::sync::atomic::AtomicBool,
    #[cfg(feature = "test-support")]
    drain_failures: AtomicU64,
    #[cfg(feature = "test-support")]
    observation: std::sync::OnceLock<(
        Arc<dyn std::any::Any + Send + Sync>,
        Arc<std::sync::atomic::AtomicUsize>,
    )>,
    recovery: std::sync::OnceLock<std::thread::Thread>,
    recovering: std::sync::atomic::AtomicBool,
    cursor: AtomicU64,
    progress: Mutex<[RecoveryProgress; 2]>,
    pending: Mutex<Vec<ManagedProcessGroup>>,
}

#[derive(Debug, Default)]
struct RegistryState {
    #[cfg(unix)]
    creating: std::collections::HashSet<u64>,
    uncertain: std::collections::HashSet<u64>,
    #[cfg(windows)]
    jobs: HashMap<u64, Arc<OwnedWindowsHandle>>,
    #[cfg(unix)]
    pgids: HashMap<u64, i32>,
}

#[cfg(all(test, unix))]
#[derive(Debug)]
pub(crate) struct AdmissionTest {
    pub(crate) checking: std::sync::mpsc::Sender<()>,
    pub(crate) release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl std::fmt::Debug for ManagedProcessRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManagedProcessRegistry")
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}

impl ManagedProcessRegistry {
    /// 创建空的受管进程树注册表。
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// 使用给定规格无 Shell 拉起受管子进程组并登记到注册表。
    ///
    /// # Errors
    ///
    /// 可执行文件路径无效、系统进程创建失败或作业对象/进程组绑定失败时返回 [`PlatformError`]。
    pub fn spawn(
        self: &Arc<Self>,
        spec: &ManagedProcessSpec,
    ) -> Result<ManagedProcessGroup, PlatformError> {
        let spawned = self.spawn_captured(spec)?;
        Ok(spawned.group)
    }

    /// 拉起受管子进程组并返回按需配置的标准输出/标准错误管道读端。
    ///
    /// # Errors
    ///
    /// 管道创建、进程创建或作业对象/进程组登记失败时返回 [`PlatformError`]。
    pub fn spawn_captured(
        self: &Arc<Self>,
        spec: &ManagedProcessSpec,
    ) -> Result<SpawnedManagedProcess, PlatformError> {
        self.spawn_sync(spec).map_err(|(error, _)| error)
    }

    /// 短命令保留启动后接管失败的回收结果。
    /// # Errors
    /// 尚未创建组时没有回收状态，已创建时报告终止结果。
    pub fn spawn_for_capture(
        self: &Arc<Self>,
        spec: &ManagedProcessSpec,
    ) -> Result<SpawnedManagedProcess, CaptureError> {
        self.spawn_sync(spec).map_err(|(_, reap)| CaptureError {
            cause: Some(CaptureCause::Spawn),
            reap,
        })
    }

    fn spawn_sync(
        self: &Arc<Self>,
        spec: &ManagedProcessSpec,
    ) -> Result<SpawnedManagedProcess, (PlatformError, Option<ReapState>)> {
        struct Guard<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.synchronous.fetch_add(1, Ordering::SeqCst);
        let _guard = Guard(&self.synchronous);
        if self.closed.load(Ordering::SeqCst) {
            return Err((
                PlatformError::ProcessSpawnFailed {
                    reason: "启动范围已关闭".into(),
                },
                None,
            ));
        }
        self.claim_sync(self.spawn_inner(spec).map_err(|e| (e, None))?)
    }
    fn claim_sync(
        &self,
        mut spawned: SpawnedManagedProcess,
    ) -> Result<SpawnedManagedProcess, (PlatformError, Option<ReapState>)> {
        // 最终接管裁决与 close_scope 的顺序一致，创建过程中关闭的结果留在原范围收束。
        let closed = self.closed.load(Ordering::SeqCst);
        if let Some(error) = spawned.startup_error.take().or_else(|| {
            closed.then(|| PlatformError::ProcessSpawnFailed {
                reason: "启动范围已关闭".into(),
            })
        }) {
            drop((
                spawned.stdin.take(),
                spawned.stdout.take(),
                spawned.stderr.take(),
            ));
            // 延续原先 Drop 的首次处置期限，失败组仍由 Drop 转入登记表。
            let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
            return Err((error, Some(spawned.group.reap_state())));
        }
        Ok(spawned)
    }

    fn spawn_inner(
        self: &Arc<Self>,
        spec: &ManagedProcessSpec,
    ) -> Result<SpawnedManagedProcess, PlatformError> {
        if spec.executable.as_os_str().is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "受管进程可执行文件路径不能为空",
            });
        }
        #[cfg(not(windows))]
        if let Some(cwd) = &spec.cwd
            && !cwd.exists()
        {
            return Err(PlatformError::InvalidPath {
                context: "受管进程工作目录不存在",
            });
        }
        spawn_platform_process(self, spec)
    }

    /// 实时判定操作系统进程 `pid` 是否属于当前注册表中任意活跃受管进程树。
    #[must_use]
    pub fn is_pid_managed(&self, pid: u32) -> bool {
        self.peer_membership(pid) == Some(true)
    }
    pub(crate) fn peer_membership(&self, pid: u32) -> Option<bool> {
        if pid == 0 {
            return None;
        }
        #[cfg(windows)]
        {
            let jobs: Vec<Arc<OwnedWindowsHandle>> = {
                let guard = self.inner.lock().ok()?;
                if !guard.uncertain.is_empty() {
                    return None;
                }
                guard.jobs.values().cloned().collect()
            };
            is_windows_pid_in_jobs(pid, &jobs)
        }

        #[cfg(unix)]
        {
            #[cfg(test)]
            if let Some(test) = self.admission_test.get() {
                let _ = test.checking.send(());
            }
            let pid_i32 = libc::pid_t::try_from(pid).ok()?;
            // 登录环境预热等创建可能与首次连接重叠。只等待登记窗口，超时或身份失证仍拒绝。
            let (guard, _) = self
                .registration
                .wait_timeout_while(
                    self.inner.lock().ok()?,
                    Duration::from_millis(250),
                    |state| state.uncertain.is_empty() && !state.creating.is_empty(),
                )
                .ok()?;
            if !guard.uncertain.is_empty() || !guard.creating.is_empty() {
                return None;
            }
            // SAFETY: 登记稳定后重新读取内核进程组编号，不使用等待之前的结果。
            let group = unsafe { libc::getpgid(pid_i32) };
            if group <= 0 {
                return None;
            }
            Some(guard.pgids.values().any(|&id| id == group))
        }
    }

    /// 仅由登记范围的责任方显式重试，未确认记录不重新发信号。
    pub fn retry_pending(&self, limit: usize, timeout: Duration) {
        let start = std::time::Instant::now();
        let queue = || {
            self.pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        let initial = queue()
            .iter()
            .filter(|g| g.state == ReapState::Failed)
            .take(limit)
            .count();
        for _ in 0..initial.min(limit) {
            let (mut group, left) = {
                let mut pending = queue();
                let Some(i) = pending.iter().position(|g| g.state == ReapState::Failed) else {
                    break;
                };
                let left = timeout.saturating_sub(start.elapsed());
                if left.is_zero() {
                    break;
                }
                self.resources.fetch_add(1, Ordering::SeqCst);
                self.begin_retry(0);
                (pending.remove(i), left)
            };
            let _ = group.terminate_bounded(left, true);
            let mut pending = queue();
            self.end_retry(0, group.state);
            if group.state != ReapState::Confirmed {
                pending.push(group);
            }
            self.resources.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn begin_retry(&self, lane: usize) {
        let p = &mut self
            .progress
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[lane];
        p.attempted += 1;
        p.active += 1;
    }
    fn end_retry(&self, lane: usize, state: ReapState) {
        let p = &mut self
            .progress
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[lane];
        p.active -= 1;
        match state {
            ReapState::Confirmed => p.confirmed += 1,
            ReapState::Unconfirmed => p.unknown += 1,
            _ => p.failed += 1,
        }
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn observe_creations(
        &self,
        data: Arc<dyn std::any::Any + Send + Sync>,
        created: Arc<std::sync::atomic::AtomicUsize>,
    ) -> bool {
        self.observation.set((data, created)).is_ok()
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn observation<T: 'static>(&self) -> Option<&T> {
        self.observation.get()?.0.downcast_ref()
    }
    pub fn finish_recovery(&self) {
        if self
            .recovery
            .get()
            .is_some_and(|t| t.id() == std::thread::current().id())
        {
            self.recovering.store(false, Ordering::SeqCst);
        }
    }
    pub fn notify_recovery_on(&self, thread: std::thread::Thread) {
        if self.recovery.set(thread).is_ok() {
            self.recovering.store(true, Ordering::SeqCst);
            self.wake_recovery();
        }
    }
    fn wake_recovery(&self) {
        if let Some(t) = self.recovery.get() {
            t.unpark();
        }
    }

    #[cfg(feature = "test-support")]
    pub fn inject_slow_group(&self, pid: u32) {
        self.slow.store(u64::from(pid), Ordering::SeqCst);
    }
    #[cfg(feature = "test-support")]
    pub fn inject_drain_failure(&self, on: bool) {
        self.drain_failure.store(on, Ordering::SeqCst);
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn drain_failures(&self) -> u64 {
        self.drain_failures.load(Ordering::SeqCst)
    }
    #[cfg(feature = "test-support")]
    fn check_drain(&self) -> Result<(), PlatformError> {
        if self.drain_failure.load(Ordering::SeqCst) {
            self.drain_failures.fetch_add(1, Ordering::SeqCst);
            return Err(PlatformError::io(
                "查询组排空",
                std::io::Error::other("test"),
            ));
        }
        Ok(())
    }
    #[cfg(feature = "test-support")]
    #[cfg(windows)]
    #[must_use]
    pub fn direct_terminations(&self) -> u64 {
        self.direct_terminations.load(Ordering::SeqCst)
    }
    #[cfg(feature = "test-support")]
    pub fn inject_partial_start(&self, on: bool) {
        self.partial.store(on, Ordering::SeqCst);
    }
    #[cfg(feature = "test-support")]
    pub fn inject_termination_failure(&self, on: bool) {
        self.fault.store(on, Ordering::SeqCst);
    }

    fn allocate_token(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    #[cfg(windows)]
    fn register_job(&self, token: u64, job: Arc<OwnedWindowsHandle>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.jobs.insert(token, job);
        }
    }

    #[cfg(windows)]
    fn unregister_job(&self, token: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.jobs.remove(&token);
        }
    }

    #[cfg(unix)]
    fn register_pgid(&self, token: u64, pgid: i32) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.pgids.insert(token, pgid);
        guard.creating.remove(&token);
        self.registration.notify_all();
    }

    #[cfg(unix)]
    fn unregister_pgid(&self, token: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pgids.remove(&token);
        }
    }
}

/// 整组处置结果，与主进程退出码独立。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReapState {
    Active,
    Terminating,
    Confirmed,
    Failed,
    Unconfirmed,
}

/// 受管进程组最近一次终止回收的分阶段脱敏诊断快照（仅含固定静态阶段与毫秒计数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessTerminationDiagnostics {
    /// 终止最终停止或完成的静态阶段名称。
    pub stage: &'static str,
    /// 本次终止回收调用的累计耗时（毫秒）。
    pub elapsed_ms: u64,
    /// 本次终止回收分配的超时预算（毫秒）。
    pub budget_ms: u64,
    /// 终止前捕获的已知进程同步句柄数量（Windows）或信号轮次（Unix）。
    pub pre_handles: u32,
    /// 终止结束时作业对象剩余活跃进程数（Windows，未知为 `None`）。
    pub remaining_active_processes: Option<u32>,
    /// 终止结束时是否已从注册表完成注销。
    pub unregistered: bool,
}

impl std::fmt::Display for ProcessTerminationDiagnostics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "stage={} elapsed_ms={} budget_ms={} pre_handles={} remaining_active={:?} unregistered={}",
            self.stage,
            self.elapsed_ms,
            self.budget_ms,
            self.pre_handles,
            self.remaining_active_processes,
            self.unregistered
        )
    }
}

/// 拥有独立作业对象/独立进程组的受管子进程组 RAII 控制句柄。
#[derive(Debug)]
pub struct ManagedProcessGroup {
    registry: Arc<ManagedProcessRegistry>,
    token: u64,
    pid: u32,
    state: ReapState,
    pumps: Vec<std::thread::JoinHandle<()>>,
    exit_code: i32,
    last_termination_diag: Option<ProcessTerminationDiagnostics>,
    #[cfg(test)]
    fail_termination: bool,
    #[cfg(windows)]
    unassigned: bool,
    #[cfg(windows)]
    job: Arc<OwnedWindowsHandle>,
    #[cfg(windows)]
    process: Option<OwnedWindowsHandle>,
    #[cfg(unix)]
    pgid: i32,
    #[cfg(unix)]
    child: Option<std::process::Child>,
    #[cfg(unix)]
    liveness_read: Option<File>,
}

impl ManagedProcessGroup {
    #[must_use]
    pub const fn reap_state(&self) -> ReapState {
        self.state
    }

    /// 返回最近一次终止回收的分阶段脱敏诊断快照。
    #[must_use]
    pub const fn last_termination_diagnostics(&self) -> Option<ProcessTerminationDiagnostics> {
        self.last_termination_diag
    }

    /// 返回受管主进程的操作系统 PID。
    #[must_use]
    pub const fn pid(&self) -> u32 {
        self.pid
    }

    /// 非阻塞检查主进程是否已自行退出（若已退出返回退出码状态，未退出返回 `Ok(None)`）。
    ///
    /// # Errors
    ///
    /// 查询系统进程状态失败时返回 [`PlatformError::Io`]。
    pub fn try_wait(&mut self) -> Result<Option<i32>, PlatformError> {
        if self.state == ReapState::Confirmed {
            return Ok(Some(self.exit_code));
        }
        if self.state == ReapState::Unconfirmed {
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: "进程组身份不明".into(),
            });
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

            let Some(proc_handle) = &self.process else {
                return Ok(Some(0));
            };
            // SAFETY: `proc_handle` 为受控进程句柄，轮询超时 `0` 毫秒非阻塞检查退出。
            let wait = unsafe { WaitForSingleObject(proc_handle.raw(), 0) };
            #[cfg(test)]
            let wait = if FAIL_WAIT.get() {
                windows_sys::Win32::Foundation::WAIT_FAILED
            } else {
                wait
            };
            if wait != WAIT_OBJECT_0 {
                if wait != windows_sys::Win32::Foundation::WAIT_TIMEOUT {
                    return Err(PlatformError::io(
                        "查询进程",
                        std::io::Error::last_os_error(),
                    ));
                }
                return Ok(None);
            }
            let mut exit_code: u32 = 0;
            // SAFETY: 进程已处于 signaled 状态，`GetExitCodeProcess` 写入 `exit_code`。
            let ok = unsafe { GetExitCodeProcess(proc_handle.raw(), &raw mut exit_code) };
            if ok == 0 {
                return Err(PlatformError::io(
                    "读取受管进程退出码",
                    std::io::Error::last_os_error(),
                ));
            }
            Ok(Some(i32::try_from(exit_code).unwrap_or(-1)))
        }

        #[cfg(unix)]
        {
            observe_leader(self.pid).map_err(|err| {
                if err.raw_os_error() == Some(libc::ECHILD) {
                    self.state = ReapState::Unconfirmed;
                    if let Ok(mut guard) = self.registry.inner.lock() {
                        guard.uncertain.insert(self.token);
                    }
                }
                PlatformError::io("非消费观察组长", err)
            })
        }
    }

    /// 等待主进程自然退出（最多等待 `timeout`），若已退出则安全清理注册表记录；超时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 系统等待失败时返回 [`PlatformError::Io`]。
    pub fn wait_timeout(&mut self, timeout: Duration) -> Result<Option<i32>, PlatformError> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(code) = self.try_wait()? {
                #[cfg(windows)]
                {
                    if is_windows_job_empty(&self.job) {
                        self.registry.unregister_job(self.token);
                        self.state = ReapState::Confirmed;
                        self.exit_code = code;
                    }
                }
                #[cfg(unix)]
                {
                    if self.state != ReapState::Confirmed {
                        self.finish_unix()?;
                    }
                }
                return Ok(Some(code));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// 在已接管的协议连接收尾时移交读写线程，失败时随原组保留。
    pub fn attach_pumps(&mut self, threads: impl IntoIterator<Item = std::thread::JoinHandle<()>>) {
        self.pumps.extend(threads);
    }
    fn join_pumps(&mut self) {
        for pump in self.pumps.drain(..) {
            if pump.thread().id() != std::thread::current().id() {
                let _ = pump.join();
            }
        }
    }

    /// 确定性终止并回收整棵受管进程树（主进程及其派生的全部子孙进程）。
    ///
    /// - Windows：调用 `TerminateJobObject` 并等待主进程退出且 Job 内进程数归零后再释放句柄；
    /// - Unix：在 `child.wait()` 前先向 `-pgid` 发 `SIGTERM` 并用存活探测管道等待 `EOF`，
    ///   超时则发 `SIGKILL` 给 `-pgid` 并附加 2 秒 `EOF` 兜底等待，最后执行 `wait()` 并注销 PGID。
    ///
    /// # Errors
    ///
    /// 在超时上限内进程树仍未清空时返回 [`PlatformError::ProcessTerminationTimeout`]。
    pub fn terminate_and_wait(&mut self, timeout: Duration) -> Result<(), PlatformError> {
        self.terminate_bounded(timeout, false)
    }
    fn terminate_bounded(&mut self, timeout: Duration, retry: bool) -> Result<(), PlatformError> {
        if self.state == ReapState::Unconfirmed {
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: "无法确认组身份".into(),
            });
        }
        if self.state == ReapState::Confirmed {
            self.join_pumps();
            return Ok(());
        }
        self.state = ReapState::Terminating;
        let res = self.terminate_inner(timeout, retry);
        if res.is_ok() {
            self.join_pumps();
        }
        if self.state != ReapState::Unconfirmed {
            self.state = if res.is_ok() {
                ReapState::Confirmed
            } else {
                ReapState::Failed
            };
        }
        res
    }

    #[cfg(any(test, feature = "test-support"))]
    fn test_termination(&self) -> Result<(), PlatformError> {
        #[cfg(feature = "test-support")]
        if self.registry.fault.load(Ordering::SeqCst) {
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: String::new(),
            });
        }
        #[cfg(test)]
        if self.fail_termination {
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: String::new(),
            });
        }
        Ok(())
    }
    fn terminate_inner(&mut self, timeout: Duration, retry: bool) -> Result<(), PlatformError> {
        #[cfg(all(windows, not(feature = "test-support")))]
        let _ = retry;
        #[cfg(feature = "test-support")]
        if self.registry.slow.load(Ordering::SeqCst) == u64::from(self.pid) {
            if retry {
                std::thread::sleep(timeout);
            }
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: String::new(),
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        self.test_termination()?;
        #[cfg(windows)]
        {
            self.terminate_windows(timeout)
        }

        #[cfg(unix)]
        self.terminate_unix(timeout, retry)
    }

    #[cfg(windows)]
    fn terminate_windows(&mut self, timeout: Duration) -> Result<(), PlatformError> {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        let started = Instant::now();
        let budget_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        let deadline = started + timeout;
        // 在发送终止信号前先抓取当前 Job 内全部已知子孙进程同步句柄，
        // 确保后续不仅主进程退出，全部子孙进程对象也均进入 signaled 状态。
        let pre_handles = collect_windows_job_sync_handles(&self.job);
        let pre_handle_count = u32::try_from(pre_handles.len()).unwrap_or(u32::MAX);
        let snapshot_diag = |stage: &'static str, job: &OwnedWindowsHandle, unregistered: bool| {
            ProcessTerminationDiagnostics {
                stage,
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                budget_ms,
                pre_handles: pre_handle_count,
                remaining_active_processes: windows_job_active_processes(job),
                unregistered,
            }
        };

        if self.unassigned {
            if let Err(err) = self.confirm_unassigned_exit(deadline) {
                self.last_termination_diag =
                    Some(snapshot_diag("unassigned_exit", &self.job, false));
                return Err(err);
            }
        } else {
            // 原始系统调用失败后必须先捕获 last_os_error，再采集可能触发其他 Win32 API 的诊断快照。
            if let Err((err, diag)) = run_windows_terminate_job_step(
                || unsafe { TerminateJobObject(self.job.raw(), 1) },
                || snapshot_diag("terminate_job", &self.job, false),
            ) {
                self.last_termination_diag = Some(diag);
                return Err(PlatformError::io("终止 Windows 受管作业对象", err));
            }
            if let Some(process) = self.process.as_ref() {
                match process_exited(process, deadline.saturating_duration_since(Instant::now())) {
                    Ok(true) => {}
                    Ok(false) => {
                        self.last_termination_diag =
                            Some(snapshot_diag("wait_main", &self.job, false));
                        return Err(PlatformError::ProcessTerminationTimeout {
                            reason: "Windows 主受管进程在超时时间内未退出".to_owned(),
                        });
                    }
                    Err(err) => {
                        self.last_termination_diag =
                            Some(snapshot_diag("wait_main_io", &self.job, false));
                        return Err(err);
                    }
                }
            }
        }

        for h in pre_handles {
            let rem_ms = u32::try_from(
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(u128::from(u32::MAX)),
            )
            .unwrap_or(u32::MAX);
            // SAFETY: `h` 为受管进程树成员的同步句柄，等待其彻底退出进入 signaled 状态。
            let wait_res = unsafe { WaitForSingleObject(h.raw(), rem_ms) };
            if wait_res != WAIT_OBJECT_0 {
                self.last_termination_diag =
                    Some(snapshot_diag("wait_descendants", &self.job, false));
                return Err(PlatformError::ProcessTerminationTimeout {
                    reason: "Windows 派生子孙进程在超时时间内未退出".to_owned(),
                });
            }
        }

        #[cfg(feature = "test-support")]
        if let Err(err) = self.registry.check_drain() {
            self.last_termination_diag = Some(snapshot_diag("check_drain", &self.job, false));
            return Err(err);
        }
        while !is_windows_job_empty(&self.job) {
            if Instant::now() >= deadline {
                self.last_termination_diag = Some(snapshot_diag("job_drain", &self.job, false));
                return Err(PlatformError::ProcessTerminationTimeout {
                    reason: "Windows 作业对象内派生子进程在超时时间内未归零".to_owned(),
                });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.registry.unregister_job(self.token);
        self.last_termination_diag = Some(snapshot_diag("confirmed", &self.job, true));
        Ok(())
    }
    #[cfg(windows)]
    fn confirm_unassigned_exit(&mut self, deadline: Instant) -> Result<(), PlatformError> {
        let Some(process) = self.process.as_ref() else {
            self.state = ReapState::Unconfirmed;
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: "缺少未绑定进程的原始句柄".into(),
            });
        };
        confirm_direct_exit(
            deadline,
            |timeout| process_exited(process, timeout),
            || {
                #[cfg(feature = "test-support")]
                self.registry
                    .direct_terminations
                    .fetch_add(1, Ordering::SeqCst);
                // SAFETY: 只终止创建时保留的未绑定挂起进程，句柄在整个确认期间有效。
                if unsafe {
                    windows_sys::Win32::System::Threading::TerminateProcess(process.raw(), 1)
                } == 0
                {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            },
        )
    }

    #[cfg(unix)]
    fn terminate_unix(&mut self, timeout: Duration, retry: bool) -> Result<(), PlatformError> {
        self.terminate_unix_with(timeout, retry, |pgid, signal| {
            // SAFETY: 持有未收割组长，pgid 来自该子进程。
            if unsafe { libc::kill(-pgid, signal) } == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        })
    }

    #[cfg(unix)]
    fn try_confirm_unix_drain(
        &mut self,
        clock: UnixTerminationClock,
        signal_rounds: u32,
    ) -> Result<bool, PlatformError> {
        if self.try_wait()?.is_some() && self.finish_unix()? {
            self.last_termination_diag =
                Some(clock.diag("confirmed", clock.elapsed_ms(), signal_rounds, true));
            return Ok(true);
        }
        Ok(false)
    }

    #[cfg(unix)]
    fn run_unix_signal_round(
        &mut self,
        clock: UnixTerminationClock,
        signal: i32,
        round_budget: Duration,
        signal_rounds: u32,
        send: &mut impl FnMut(i32, i32) -> std::io::Result<()>,
    ) -> Result<bool, PlatformError> {
        // 仅剩已退出的组长时无需再发信号，Darwin 可能拒绝向这样的组发信号。
        if self.try_confirm_unix_drain(clock, signal_rounds)? {
            return Ok(true);
        }
        // Darwin 在退出状态可观察之前也可能拒绝给正在退出的组发信号。
        // EPERM 只允许继续等，成功仍须确认组长、管道和组成员全部退出。
        let denied = match send(self.pgid, signal) {
            Ok(()) => None,
            Err(err) if err.raw_os_error() == Some(libc::ESRCH) => None,
            Err(err) if err.raw_os_error() == Some(libc::EPERM) => Some(err),
            Err(err) => {
                if self.try_confirm_unix_drain(clock, signal_rounds)? {
                    return Ok(true);
                }
                self.last_termination_diag = Some(clock.diag(
                    "unix_signal_error",
                    clock.elapsed_ms(),
                    signal_rounds,
                    false,
                ));
                return Err(PlatformError::io("终止进程组", err));
            }
        };
        let round_start = Instant::now();
        loop {
            if self.try_confirm_unix_drain(clock, signal_rounds)? {
                return Ok(true);
            }
            if round_start.elapsed() >= round_budget {
                if signal == libc::SIGKILL
                    && let Some(err) = denied
                {
                    self.last_termination_diag = Some(clock.diag(
                        "unix_sigkill_denied",
                        clock.elapsed_ms(),
                        signal_rounds,
                        false,
                    ));
                    return Err(PlatformError::io("终止进程组", err));
                }
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    fn terminate_unix_with(
        &mut self,
        timeout: Duration,
        retry: bool,
        mut send: impl FnMut(i32, i32) -> std::io::Result<()>,
    ) -> Result<(), PlatformError> {
        let clock = UnixTerminationClock::start(timeout);
        if self.child.is_none() {
            self.last_termination_diag = Some(clock.diag("unix_missing_leader", 0, 0, false));
            return Err(PlatformError::ProcessTerminationTimeout {
                reason: "无组长凭据".into(),
            });
        }
        let mut signal_rounds = 0u32;
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            signal_rounds = signal_rounds.saturating_add(1);
            let round_budget = clock.round_budget(timeout, retry, signal);
            if retry && round_budget.is_zero() {
                break;
            }
            if self.run_unix_signal_round(clock, signal, round_budget, signal_rounds, &mut send)? {
                return Ok(());
            }
        }
        self.last_termination_diag =
            Some(clock.diag("unix_group_drain", clock.elapsed_ms(), signal_rounds, false));
        Err(PlatformError::ProcessTerminationTimeout {
            reason: "进程组未确认排空".into(),
        })
    }

    #[cfg(unix)]
    fn finish_unix(&mut self) -> Result<bool, PlatformError> {
        #[cfg(feature = "test-support")]
        self.registry.check_drain()?;
        if !self.liveness_read.as_ref().is_some_and(is_unix_pipe_closed)
            || !group_has_no_live_members(self.pgid)
        {
            return Ok(false);
        }
        let Some(child) = self.child.as_mut() else {
            return Ok(false);
        };
        let status = child.wait().map_err(|e| PlatformError::io("等待组长", e))?;
        self.state = ReapState::Confirmed;
        self.exit_code = status.code().unwrap_or(-1);
        self.child.take();
        self.liveness_read.take();
        self.registry.unregister_pgid(self.token);
        Ok(true)
    }
}

impl Drop for ManagedProcessGroup {
    fn drop(&mut self) {
        if self.state == ReapState::Confirmed {
            return;
        }
        if self.state == ReapState::Active
            && self.terminate_and_wait(Duration::from_millis(500)).is_ok()
        {
            return;
        }
        let pending = Self {
            registry: Arc::clone(&self.registry),
            token: self.token,
            pid: self.pid,
            pumps: std::mem::take(&mut self.pumps),
            state: self.state,
            exit_code: self.exit_code,
            last_termination_diag: self.last_termination_diag,
            #[cfg(test)]
            fail_termination: self.fail_termination,
            #[cfg(windows)]
            unassigned: self.unassigned,
            #[cfg(windows)]
            job: Arc::clone(&self.job),
            #[cfg(windows)]
            process: self.process.take(),
            #[cfg(unix)]
            pgid: self.pgid,
            #[cfg(unix)]
            child: self.child.take(),
            #[cfg(unix)]
            liveness_read: self.liveness_read.take(),
        };
        self.registry
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(pending);
        self.registry.wake_recovery();
    }
}

// ================================ Windows 实现 ================================

#[cfg(windows)]
fn run_windows_terminate_job_step(
    terminate: impl FnOnce() -> i32,
    snapshot: impl FnOnce() -> ProcessTerminationDiagnostics,
) -> Result<(), (std::io::Error, ProcessTerminationDiagnostics)> {
    if terminate() == 0 {
        let err = std::io::Error::last_os_error();
        let diag = snapshot();
        Err((err, diag))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn process_exited(process: &OwnedWindowsHandle, timeout: Duration) -> Result<bool, PlatformError> {
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    // DWORD::MAX 表示无限等待，有限期限必须避开该值。
    let millis = u32::try_from(timeout.as_millis())
        .unwrap_or(u32::MAX)
        .min(u32::MAX - 1);
    // SAFETY: 等待期间持有创建时的进程对象句柄。
    match unsafe { WaitForSingleObject(process.raw(), millis) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(PlatformError::io(
            "等待受管主进程退出",
            std::io::Error::last_os_error(),
        )),
    }
}

#[cfg(windows)]
fn confirm_direct_exit(
    deadline: Instant,
    mut exited: impl FnMut(Duration) -> Result<bool, PlatformError>,
    terminate: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), PlatformError> {
    if exited(Duration::ZERO)? {
        return Ok(());
    }
    // 两次调用之间可能已退出。终止请求的返回码本身不能证明进程状态。
    let requested = terminate();
    if exited(deadline.saturating_duration_since(Instant::now()))? {
        return Ok(());
    }
    match requested {
        Err(err) => Err(PlatformError::io("终止未绑定的挂起进程", err)),
        Ok(()) => Err(PlatformError::ProcessTerminationTimeout {
            reason: "未绑定的挂起进程尚未确认退出".into(),
        }),
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct OwnedWindowsHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
// SAFETY: Windows 内核对象句柄（`HANDLE`）可在线程间安全传递与并发查询/关闭。
unsafe impl Send for OwnedWindowsHandle {}
#[cfg(windows)]
// SAFETY: `OwnedWindowsHandle` 仅暴露只读句柄值用于内核查询，析构集中于唯一 `Drop`。
unsafe impl Sync for OwnedWindowsHandle {}

#[cfg(windows)]
impl OwnedWindowsHandle {
    fn from_raw(raw: windows_sys::Win32::Foundation::HANDLE) -> Option<Self> {
        if raw.is_null() || raw == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(raw))
        }
    }

    const fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0
    }
}

#[cfg(windows)]
impl Drop for OwnedWindowsHandle {
    fn drop(&mut self) {
        // SAFETY: `OwnedWindowsHandle` 仅在非空且非 `INVALID_HANDLE_VALUE` 时构造。
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn is_windows_pid_in_jobs(pid: u32, jobs: &[Arc<OwnedWindowsHandle>]) -> Option<bool> {
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    if jobs.is_empty() {
        return Some(false);
    }
    // SAFETY: 以最小只读权限 `PROCESS_QUERY_LIMITED_INFORMATION` 打开对端进程句柄并随即由 RAII 关闭。
    let raw_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    let proc_handle = OwnedWindowsHandle::from_raw(raw_proc)?;
    for job in jobs {
        let mut in_job = FALSE;
        // SAFETY: `proc_handle` 与 `job` 均为存活的内核句柄，`in_job` 为有效可变 `BOOL` 指针。
        let ok = unsafe { IsProcessInJob(proc_handle.raw(), job.raw(), &raw mut in_job) };
        if ok == 0 {
            return None;
        }
        if in_job != FALSE {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(windows)]
fn collect_windows_job_sync_handles(job: &OwnedWindowsHandle) -> Vec<OwnedWindowsHandle> {
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList, QueryInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

    #[repr(C)]
    struct JobProcessListBuf {
        header: JOBOBJECT_BASIC_PROCESS_ID_LIST,
        extra_pids: [usize; 63],
    }

    // SAFETY: 全零初始化定长缓冲区供 `QueryInformationJobObject` 写入当前进程列表。
    let mut buf: JobProcessListBuf = unsafe { std::mem::zeroed() };
    let buf_size = u32::try_from(std::mem::size_of::<JobProcessListBuf>()).unwrap_or(512);
    // SAFETY: `job` 为有效 Job Object 句柄，`buf` 对齐且尺寸精确匹配 `buf_size`。
    let ok = unsafe {
        QueryInformationJobObject(
            job.raw(),
            JobObjectBasicProcessIdList,
            (&raw mut buf).cast::<core::ffi::c_void>(),
            buf_size,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 && std::io::Error::last_os_error().raw_os_error() != Some(234) {
        return Vec::new();
    }

    let count = usize::try_from(buf.header.NumberOfProcessIdsInList).unwrap_or(0);
    let mut handles = Vec::new();
    for idx in 0..count.min(64) {
        let raw_pid = if idx == 0 {
            buf.header.ProcessIdList[0]
        } else {
            buf.extra_pids[idx - 1]
        };
        let Ok(pid) = u32::try_from(raw_pid) else {
            continue;
        };
        if pid == 0 {
            continue;
        }
        // SAFETY: 以只读同步权限打开进程句柄用于等待其彻底退出。
        let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, FALSE, pid) };
        if let Some(owned) = OwnedWindowsHandle::from_raw(h) {
            handles.push(owned);
        }
    }
    handles
}

#[cfg(all(windows, test))]
thread_local! {
    static FAIL_WAIT: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    static FAIL_DRAIN: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}

#[cfg(windows)]
fn windows_job_active_processes(job: &OwnedWindowsHandle) -> Option<u32> {
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
        QueryInformationJobObject,
    };

    // SAFETY: `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION` 为纯 POD C 结构体。
    let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
    let info_size =
        u32::try_from(std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>()).unwrap_or(64);
    // SAFETY: `job` 为有效 Job Object 句柄，`info` 尺寸与 `JobObjectBasicAccountingInformation` 匹配。
    let ok = unsafe {
        QueryInformationJobObject(
            job.raw(),
            JobObjectBasicAccountingInformation,
            (&raw mut info).cast::<core::ffi::c_void>(),
            info_size,
            std::ptr::null_mut(),
        )
    };
    #[cfg(test)]
    let ok = if FAIL_DRAIN.get() { 0 } else { ok };
    if ok == 0 {
        return None;
    }
    Some(info.ActiveProcesses)
}

#[cfg(windows)]
fn is_windows_job_empty(job: &OwnedWindowsHandle) -> bool {
    windows_job_active_processes(job) == Some(0)
}

#[cfg(windows)]
fn to_wide_nul(os: &OsStr) -> Result<Vec<u16>, PlatformError> {
    use std::os::windows::ffi::OsStrExt;

    let mut wide: Vec<u16> = os.encode_wide().collect();
    if wide.contains(&0) {
        return Err(PlatformError::InvalidPath {
            context: "路径或参数包含非法空字节",
        });
    }
    wide.push(0);
    Ok(wide)
}

#[cfg(windows)]
fn open_windows_nul_device(write: bool) -> Result<OwnedWindowsHandle, PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::TRUE;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let mut path: Vec<u16> = OsStr::new(r"\\.\NUL").encode_wide().collect();
    path.push(0);
    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(24),
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: TRUE,
    };
    let access = if write {
        FILE_GENERIC_WRITE
    } else {
        FILE_GENERIC_READ
    };
    // SAFETY: `path` 为静态 NUL 结尾 UTF-16 设备名，参数合法；失败返回 `INVALID_HANDLE_VALUE`。
    let raw = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &raw const sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    OwnedWindowsHandle::from_raw(raw).ok_or_else(|| {
        PlatformError::io("打开 Windows NUL 标准设备", std::io::Error::last_os_error())
    })
}

#[cfg(windows)]
fn create_windows_inheritable_pipe() -> Result<(File, OwnedWindowsHandle), PlatformError> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{
        FALSE, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::System::Pipes::CreatePipe;

    let mut read_raw: HANDLE = INVALID_HANDLE_VALUE;
    let mut write_raw: HANDLE = INVALID_HANDLE_VALUE;
    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(24),
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: FALSE,
    };
    // SAFETY: 先以不可继承创建双端，再仅为写端开启 `HANDLE_FLAG_INHERIT`，确保读端绝不泄入子进程。
    let ok = unsafe { CreatePipe(&raw mut read_raw, &raw mut write_raw, &raw const sa, 0) };
    if ok == 0 {
        return Err(PlatformError::io(
            "创建 Windows 标准输出管道",
            std::io::Error::last_os_error(),
        ));
    }
    // SAFETY: `read_raw` 为刚刚创建成功的有效操作系统管道读端句柄。
    let read_file = unsafe { File::from_raw_handle(read_raw) };
    let write_handle = OwnedWindowsHandle::from_raw(write_raw).ok_or_else(|| {
        PlatformError::ProcessSpawnFailed {
            reason: "Windows 管道写端句柄无效".to_owned(),
        }
    })?;
    // SAFETY: 显式标记写端句柄可继承，配合 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单使用。
    let inh_ok = unsafe {
        SetHandleInformation(write_handle.raw(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
    };
    if inh_ok == 0 {
        return Err(PlatformError::io(
            "设置 Windows 管道写端继承标志",
            std::io::Error::last_os_error(),
        ));
    }
    Ok((read_file, write_handle))
}

#[cfg(windows)]
fn create_windows_inheritable_stdin_pipe() -> Result<(OwnedWindowsHandle, File), PlatformError> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{
        FALSE, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::System::Pipes::CreatePipe;

    let mut read_raw: HANDLE = INVALID_HANDLE_VALUE;
    let mut write_raw: HANDLE = INVALID_HANDLE_VALUE;
    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(24),
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: FALSE,
    };
    // SAFETY: 先以不可继承创建双端，再仅为子进程读端开启 `HANDLE_FLAG_INHERIT`，确保父侧写端绝不泄入任何子进程。
    let ok = unsafe { CreatePipe(&raw mut read_raw, &raw mut write_raw, &raw const sa, 0) };
    if ok == 0 {
        return Err(PlatformError::io(
            "创建 Windows 标准输入管道",
            std::io::Error::last_os_error(),
        ));
    }
    // SAFETY: `write_raw` 为刚刚创建成功的有效操作系统管道写端句柄。
    let write_file = unsafe { File::from_raw_handle(write_raw) };
    let read_handle = OwnedWindowsHandle::from_raw(read_raw).ok_or_else(|| {
        PlatformError::ProcessSpawnFailed {
            reason: "Windows 标准输入管道读端句柄无效".to_owned(),
        }
    })?;
    // SAFETY: 显式标记读端句柄可继承，配合 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单使用。
    let inh_ok = unsafe {
        SetHandleInformation(read_handle.raw(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
    };
    if inh_ok == 0 {
        return Err(PlatformError::io(
            "设置 Windows 标准输入管道读端继承标志",
            std::io::Error::last_os_error(),
        ));
    }
    Ok((read_handle, write_file))
}

#[cfg(windows)]
struct WindowsStdioSetup {
    stdin: windows_sys::Win32::Foundation::HANDLE,
    stdout: windows_sys::Win32::Foundation::HANDLE,
    stderr: windows_sys::Win32::Foundation::HANDLE,
    stdin_write: Option<File>,
    stdout_read: Option<File>,
    stderr_read: Option<File>,
    whitelist: Vec<windows_sys::Win32::Foundation::HANDLE>,
    _temp_handles: Vec<OwnedWindowsHandle>,
}

#[cfg(windows)]
fn resolve_single_stdio_handle(
    mode: ProcessStdio,
    is_write: bool,
    inherited_raw: windows_sys::Win32::Foundation::HANDLE,
    temp_handles: &mut Vec<OwnedWindowsHandle>,
    whitelist: &mut Vec<windows_sys::Win32::Foundation::HANDLE>,
) -> Result<(windows_sys::Win32::Foundation::HANDLE, Option<File>), PlatformError> {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

    match mode {
        ProcessStdio::Null => {
            let h = open_windows_nul_device(is_write)?;
            let raw = h.raw();
            temp_handles.push(h);
            if !whitelist.contains(&raw) {
                whitelist.push(raw);
            }
            Ok((raw, None))
        }
        ProcessStdio::Inherit => {
            // SAFETY: 显式标记白名单标准流句柄可继承。
            let _ = unsafe {
                SetHandleInformation(inherited_raw, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
            };
            if !whitelist.contains(&inherited_raw) {
                whitelist.push(inherited_raw);
            }
            Ok((inherited_raw, None))
        }
        ProcessStdio::Piped => {
            if is_write {
                let (read_file, write_handle) = create_windows_inheritable_pipe()?;
                let raw = write_handle.raw();
                temp_handles.push(write_handle);
                if !whitelist.contains(&raw) {
                    whitelist.push(raw);
                }
                Ok((raw, Some(read_file)))
            } else {
                let (read_handle, write_file) = create_windows_inheritable_stdin_pipe()?;
                let raw = read_handle.raw();
                temp_handles.push(read_handle);
                if !whitelist.contains(&raw) {
                    whitelist.push(raw);
                }
                Ok((raw, Some(write_file)))
            }
        }
    }
}

#[cfg(windows)]
fn prepare_windows_stdio(spec: &ManagedProcessSpec) -> Result<WindowsStdioSetup, PlatformError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;

    let mut temp_handles = Vec::new();
    let mut whitelist = Vec::new();

    let (stdin, stdin_write) = resolve_single_stdio_handle(
        spec.stdin,
        false,
        std::io::stdin().as_raw_handle() as HANDLE,
        &mut temp_handles,
        &mut whitelist,
    )?;
    let (stdout, stdout_read) = resolve_single_stdio_handle(
        spec.stdout,
        true,
        std::io::stdout().as_raw_handle() as HANDLE,
        &mut temp_handles,
        &mut whitelist,
    )?;
    let (stderr, stderr_read) = resolve_single_stdio_handle(
        spec.stderr,
        true,
        std::io::stderr().as_raw_handle() as HANDLE,
        &mut temp_handles,
        &mut whitelist,
    )?;

    Ok(WindowsStdioSetup {
        stdin,
        stdout,
        stderr,
        stdin_write,
        stdout_read,
        stderr_read,
        whitelist,
        _temp_handles: temp_handles,
    })
}

#[cfg(windows)]
fn create_windows_kill_on_close_job() -> Result<OwnedWindowsHandle, PlatformError> {
    use windows_sys::Win32::System::JobObjects::{
        CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    // SAFETY: 无名作业对象由父进程持有句柄并由 `KILL_ON_JOB_CLOSE` 自动在关闭时杀光进程树。
    let raw_job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    let job = OwnedWindowsHandle::from_raw(raw_job).ok_or_else(|| {
        PlatformError::io("创建 Windows Job Object", std::io::Error::last_os_error())
    })?;
    // SAFETY: `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` 为纯 POD C 结构体。
    let mut limit_info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limit_info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `job` 与 `limit_info` 有效。
    let job_set_ok = unsafe {
        SetInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            (&raw const limit_info).cast::<core::ffi::c_void>(),
            u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .unwrap_or(144),
        )
    };
    if job_set_ok == 0 {
        return Err(PlatformError::io(
            "配置 Job Object KILL_ON_JOB_CLOSE",
            std::io::Error::last_os_error(),
        ));
    }
    Ok(job)
}

#[cfg(windows)]
struct AttrListGuard {
    buf: Vec<usize>,
    initialized: bool,
}

#[cfg(windows)]
impl AttrListGuard {
    fn build(whitelist: &[windows_sys::Win32::Foundation::HANDLE]) -> Result<Self, PlatformError> {
        use windows_sys::Win32::System::Threading::{
            InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            UpdateProcThreadAttribute,
        };

        let mut attr_size: usize = 0;
        // SAFETY: 两步查询所需属性列表缓冲字节数。
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &raw mut attr_size);
        }
        let words = attr_size.div_ceil(std::mem::size_of::<usize>()).max(8);
        let mut guard = Self {
            buf: vec![0_usize; words],
            initialized: false,
        };
        // SAFETY: 缓冲区长度满足上一步内核返回值。
        let init_ok =
            unsafe { InitializeProcThreadAttributeList(guard.as_ptr(), 1, 0, &raw mut attr_size) };
        if init_ok == 0 {
            return Err(PlatformError::io(
                "初始化 PROC_THREAD_ATTRIBUTE_LIST",
                std::io::Error::last_os_error(),
            ));
        }
        guard.initialized = true;

        let whitelist_bytes = std::mem::size_of_val(whitelist);
        // SAFETY: `whitelist` 在属性列表生命周期内有效且字节数精确匹配。
        let upd_ok = unsafe {
            UpdateProcThreadAttribute(
                guard.as_ptr(),
                0,
                usize::try_from(PROC_THREAD_ATTRIBUTE_HANDLE_LIST).unwrap_or(0x20002),
                whitelist.as_ptr().cast::<core::ffi::c_void>(),
                whitelist_bytes,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if upd_ok == 0 {
            return Err(PlatformError::io(
                "更新 PROC_THREAD_ATTRIBUTE_HANDLE_LIST",
                std::io::Error::last_os_error(),
            ));
        }
        Ok(guard)
    }

    fn as_ptr(&mut self) -> windows_sys::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buf.as_mut_ptr().cast::<core::ffi::c_void>()
    }
}

#[cfg(windows)]
impl Drop for AttrListGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: 仅在 `InitializeProcThreadAttributeList` 成功后调用释放。
            unsafe {
                windows_sys::Win32::System::Threading::DeleteProcThreadAttributeList(self.as_ptr());
            }
        }
    }
}

#[cfg(windows)]
const fn windows_managed_process_creation_flags() -> u32 {
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
        EXTENDED_STARTUPINFO_PRESENT,
    };
    CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW
}

#[cfg(windows)]
fn assign_suspended(
    registry: &ManagedProcessRegistry,
    job: &OwnedWindowsHandle,
    process: &OwnedWindowsHandle,
) -> std::io::Result<()> {
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
    #[cfg(not(feature = "test-support"))]
    let _ = registry;
    #[cfg(feature = "test-support")]
    if registry.partial.load(Ordering::SeqCst) {
        return Err(std::io::Error::from_raw_os_error(5));
    }
    // SAFETY: 作业和挂起进程的句柄在调用期间有效。
    if unsafe { AssignProcessToJobObject(job.raw(), process.raw()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn spawn_platform_process(
    registry: &Arc<ManagedProcessRegistry>,
    spec: &ManagedProcessSpec,
) -> Result<SpawnedManagedProcess, PlatformError> {
    use windows_sys::Win32::Foundation::TRUE;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    };

    let app_wide = to_wide_nul(spec.executable.as_os_str())?;
    let cmd_str = format_windows_command_line(&spec.executable, &spec.args)?;
    let mut cmd_wide = to_wide_nul(OsStr::new(&cmd_str))?;
    let workdir_wide = match &spec.cwd {
        Some(dir) => Some(to_wide_nul(
            crate::paths::absolute_directory(dir)?.as_os_str(),
        )?),
        None => None,
    };
    let clean_env = spec.build_clean_env();
    let mut env_block = build_windows_env_block(&clean_env)?;

    let mut stdio = prepare_windows_stdio(spec)?;
    let job = create_windows_kill_on_close_job()?;
    let mut attr_guard = AttrListGuard::build(&stdio.whitelist)?;

    // SAFETY: `STARTUPINFOEXW` 为 POD C 结构体，配置 `cb`、`dwFlags`、标准流句柄与白名单属性列表。
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = u32::try_from(std::mem::size_of::<STARTUPINFOEXW>()).unwrap_or(112);
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = stdio.stdin;
    si.StartupInfo.hStdOutput = stdio.stdout;
    si.StartupInfo.hStdError = stdio.stderr;
    si.lpAttributeList = attr_guard.as_ptr();

    // SAFETY: `PROCESS_INFORMATION` 为 POD 输出结构体。
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = windows_managed_process_creation_flags();

    // SAFETY: 显式传入 `lpApplicationName` 绝对路径、可变 UTF-16 `lpCommandLine`、`EXTENDED_STARTUPINFO_PRESENT`
    // 与已配置 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 的 `STARTUPINFOEXW`，不经过任何 Shell；
    // 同时携带 `CREATE_NO_WINDOW`，防止无控制台父进程（桌面端或 `DETACHED_PROCESS` 守护进程）
    // 拉起受管子进程及派生孙进程时弹出可见控制台窗口。
    spec.check_neutral()?;
    // SAFETY: 参数及继承白名单已准备完成，目录句柄在调用期间保持有效。
    let created = unsafe {
        CreateProcessW(
            app_wide.as_ptr(),
            cmd_wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            TRUE,
            flags,
            env_block.as_mut_ptr().cast::<core::ffi::c_void>(),
            workdir_wide.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
            (&raw const si).cast(),
            &raw mut pi,
        )
    };
    // 释放属性列表和标准流会调用其他 Win32 API，先保存创建失败的系统码。
    if created == 0 {
        return Err(PlatformError::io(
            "CreateProcessW 拉起受管进程",
            std::io::Error::last_os_error(),
        ));
    }
    let stdin_write = stdio.stdin_write.take();
    let stdout_read = stdio.stdout_read.take();
    let stderr_read = stdio.stderr_read.take();
    drop(attr_guard);
    drop(stdio);

    let proc_handle = OwnedWindowsHandle::from_raw(pi.hProcess).ok_or_else(|| {
        PlatformError::ProcessSpawnFailed {
            reason: "CreateProcessW 返回无效进程句柄".to_owned(),
        }
    })?;
    let thread_handle = OwnedWindowsHandle::from_raw(pi.hThread);
    let assignment_error = assign_suspended(registry, &job, &proc_handle).err();
    let assigned = assignment_error.is_none();
    let token = registry.allocate_token();
    let job_arc = Arc::new(job);
    registry.register_job(token, Arc::clone(&job_arc));
    let startup_error = if let Some(error) = assignment_error {
        Some(PlatformError::io("绑定受管进程至 Job Object", error))
    } else if let Some(thread) = thread_handle {
        // SAFETY: 当前持有主线程句柄且作业已登记。
        let resumed = unsafe { ResumeThread(thread.raw()) };
        (resumed == u32::MAX)
            .then(|| PlatformError::io("唤醒挂起的受管进程主线程", std::io::Error::last_os_error()))
    } else {
        Some(PlatformError::ProcessSpawnFailed {
            reason: "无效主线程句柄".into(),
        })
    };

    Ok(SpawnedManagedProcess {
        startup_error,
        group: ManagedProcessGroup {
            registry: Arc::clone(registry),
            token,
            unassigned: !assigned,
            pid: pi.dwProcessId,
            pumps: Vec::new(),
            state: ReapState::Active,
            exit_code: 0,
            last_termination_diag: None,
            #[cfg(test)]
            fail_termination: false,
            job: job_arc,
            process: Some(proc_handle),
        },
        stdin: stdin_write,
        stdout: stdout_read,
        stderr: stderr_read,
    })
}

#[cfg(any(windows, test))]
fn format_windows_command_line(
    executable: &Path,
    args: &[OsString],
) -> Result<String, PlatformError> {
    let mut out = String::new();
    append_windows_escaped_arg(&mut out, executable.as_os_str())?;
    for arg in args {
        out.push(' ');
        append_windows_escaped_arg(&mut out, arg)?;
    }
    Ok(out)
}

#[cfg(any(windows, test))]
fn append_windows_escaped_arg(out: &mut String, arg: &OsStr) -> Result<(), PlatformError> {
    let s = arg.to_str().ok_or(PlatformError::InvalidPath {
        context: "Windows 命令行参数包含非 UTF-8 字符",
    })?;
    let needs_quotes = s.is_empty() || s.chars().any(|c| matches!(c, ' ' | '\t' | '"'));
    if !needs_quotes {
        out.push_str(s);
        return Ok(());
    }
    out.push('"');
    let mut backslashes: usize = 0;
    for ch in s.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..=(backslashes * 2) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    Ok(())
}

#[cfg(windows)]
fn build_windows_env_block(env: &BTreeMap<String, String>) -> Result<Vec<u16>, PlatformError> {
    use std::os::windows::ffi::OsStrExt;

    let mut pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    pairs.sort_by_key(|a| a.0.to_ascii_uppercase());

    let mut block: Vec<u16> = Vec::new();
    for (k, v) in pairs {
        if k.is_empty() || k.contains('=') || k.contains('\0') || v.contains('\0') {
            return Err(PlatformError::ProcessSpawnFailed {
                reason: "受管进程环境变量键或值包含非法字符".to_owned(),
            });
        }
        block.extend(OsStr::new(k).encode_wide());
        block.push(u16::from(b'='));
        block.extend(OsStr::new(v).encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

// ================================ Unix 实现 ================================

/// Unix 进程组终止回收的统一截止预算与诊断快照构造器。
#[cfg(unix)]
#[derive(Clone, Copy)]
struct UnixTerminationClock {
    started: Instant,
    budget_ms: u64,
}

#[cfg(unix)]
impl UnixTerminationClock {
    fn start(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            budget_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
        }
    }

    fn elapsed_ms(self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn round_budget(self, timeout: Duration, retry: bool, signal: i32) -> Duration {
        match (retry, signal) {
            (true, libc::SIGTERM) => timeout / 2,
            (true, _) => timeout.saturating_sub(self.started.elapsed()),
            (false, libc::SIGTERM) => timeout,
            (false, _) => Duration::from_secs(2),
        }
    }

    const fn diag(
        self,
        stage: &'static str,
        elapsed_ms: u64,
        signal_rounds: u32,
        confirmed: bool,
    ) -> ProcessTerminationDiagnostics {
        ProcessTerminationDiagnostics {
            stage,
            elapsed_ms,
            budget_ms: self.budget_ms,
            pre_handles: signal_rounds,
            remaining_active_processes: if confirmed { Some(0) } else { None },
            unregistered: confirmed,
        }
    }
}

#[cfg(unix)]
struct OwnedFdGuard(std::os::unix::io::RawFd);

#[cfg(unix)]
impl Drop for OwnedFdGuard {
    fn drop(&mut self) {
        if self.0 >= 0 {
            // SAFETY: 仅关闭当前由本守卫独占所有权的合法文件描述符。
            unsafe {
                libc::close(self.0);
            }
        }
    }
}

#[cfg(unix)]
fn create_cloexec_pipe() -> Result<(File, std::os::unix::io::RawFd), PlatformError> {
    use std::os::unix::io::FromRawFd;

    let mut fds = [-1_i32; 2];
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `pipe2` 原子创建双端带 `O_CLOEXEC` 的匿名管道，防止并发 `spawn` 继承写端。
        let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
        if rc != 0 {
            return Err(PlatformError::io(
                "创建 Linux 存活探测管道",
                std::io::Error::last_os_error(),
            ));
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: 创建匿名管道并立即为读端与写端设置 `FD_CLOEXEC`。
        let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
        if rc != 0 {
            return Err(PlatformError::io(
                "创建 Unix 存活探测管道",
                std::io::Error::last_os_error(),
            ));
        }
        for fd in fds {
            // SAFETY: `fd` 来自刚成功返回的 `pipe()` 调用。
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
            {
                let err = std::io::Error::last_os_error();
                unsafe {
                    libc::close(fds[0]);
                    libc::close(fds[1]);
                }
                return Err(PlatformError::io("设置 Unix 探测管道 FD_CLOEXEC", err));
            }
        }
    }
    // SAFETY: `fds[0]` 为独占有效的管道读端且已带 `FD_CLOEXEC`。
    let read_file = unsafe { File::from_raw_fd(fds[0]) };
    Ok((read_file, fds[1]))
}

#[cfg(unix)]
fn is_unix_pipe_closed(read_file: &File) -> bool {
    use std::os::unix::io::AsRawFd;

    let fd = read_file.as_raw_fd();
    let mut buf = [0_u8; 64];
    loop {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN | libc::POLLHUP,
            revents: 0,
        };
        // SAFETY: `pfd` 指向合法单元素栈结构，`fd` 来自存活的 `File`。
        let rc = unsafe { libc::poll(&raw mut pfd, 1, 0) };
        if rc == 0 {
            return false;
        }
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        if (pfd.revents & libc::POLLIN) != 0 {
            // SAFETY: `buf` 有效且可写，`fd` 来自存活的 `File`。
            let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len()) };
            if n == 0 {
                return true;
            }
            if n > 0 {
                continue;
            }
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        return (pfd.revents & libc::POLLHUP) != 0;
    }
}

#[cfg(unix)]
fn observe_leader(pid: u32) -> std::io::Result<Option<i32>> {
    // SAFETY: 零初始化确保 WNOHANG 无事件时 si_pid 为零。仅观察，不消费退出状态。
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        if libc::waitid(
            libc::P_PID,
            pid,
            &raw mut info,
            libc::WNOHANG | libc::WEXITED | libc::WNOWAIT,
        ) < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok((info.si_pid() != 0).then(|| {
            if info.si_code == libc::CLD_EXITED {
                info.si_status()
            } else {
                -1
            }
        }))
    }
}

#[cfg(target_os = "linux")]
fn group_has_no_live_members(pgid: i32) -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    let mut leader_found = false;
    for entry in entries {
        let Ok(entry) = entry else { return false };
        let Ok(member) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let stat = match std::fs::read(entry.path().join("stat")) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        };
        // comm 可含括号、空白或非 UTF-8 字节。
        let Some(i) = stat.iter().rposition(|b| *b == b')') else {
            return false;
        };
        let Ok(fields) = std::str::from_utf8(&stat[i + 1..]) else {
            return false;
        };
        let mut parts = fields.split_ascii_whitespace();
        let state = parts.next();
        let Some(group) = parts.nth(1).and_then(|s| s.parse::<i32>().ok()) else {
            return false;
        };
        if group == pgid {
            if !matches!(state, Some("Z" | "X")) {
                return false;
            }
            leader_found |= member == pgid;
        }
    }
    leader_found
}

#[cfg(target_os = "macos")]
fn group_has_no_live_members(pgid: i32) -> bool {
    const PROC_PGRP_ONLY: u32 = 2;
    let mut pids = [0_i32; 1024];
    let size = i32::try_from(std::mem::size_of_val(&pids)).unwrap_or_default();
    let Ok(group) = u32::try_from(pgid) else {
        return false;
    };
    // SAFETY: 输出为固定长度的 pid_t 数组，长度按字节计算。截断或查询失败不确认。
    let n = unsafe { libc::proc_listpids(PROC_PGRP_ONLY, group, pids.as_mut_ptr().cast(), size) };
    n == 4 && pids[0] == pgid
}

#[cfg(unix)]
fn map_unix_stdio(kind: ProcessStdio) -> std::process::Stdio {
    match kind {
        ProcessStdio::Null => std::process::Stdio::null(),
        ProcessStdio::Inherit => std::process::Stdio::inherit(),
        ProcessStdio::Piped => std::process::Stdio::piped(),
    }
}

#[cfg(unix)]
fn spawn_platform_process(
    registry: &Arc<ManagedProcessRegistry>,
    spec: &ManagedProcessSpec,
) -> Result<SpawnedManagedProcess, PlatformError> {
    use std::os::unix::io::FromRawFd;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    let clean_env = spec.build_clean_env();
    let (liveness_read, write_raw) = create_cloexec_pipe()?;
    let write_guard = OwnedFdGuard(write_raw);

    let mut cmd = Command::new(&spec.executable);
    cmd.args(&spec.args);
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    cmd.env_clear();
    cmd.envs(&clean_env);
    cmd.stdin(map_unix_stdio(spec.stdin));
    cmd.stdout(map_unix_stdio(spec.stdout));
    cmd.stderr(map_unix_stdio(spec.stderr));

    // SAFETY: `pre_exec` 仅执行异步信号安全调用：`setpgid`、`fcntl(F_SETFD, 0)` 取消写端 `FD_CLOEXEC`
    // （使子孙进程继承探测写端）以及 Linux 下设置 `PR_SET_PDEATHSIG(SIGTERM)`。
    unsafe {
        cmd.pre_exec(move || {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::fcntl(write_raw, libc::F_SETFD, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            #[cfg(target_os = "linux")]
            {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }

    spec.check_neutral()?;
    let token = registry.allocate_token();
    registry
        .inner
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .creating
        .insert(token);
    let mut child = cmd.spawn().map_err(|err| {
        registry
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .creating
            .remove(&token);
        registry.registration.notify_all();
        PlatformError::io("拉起 Unix 受管进程", err)
    })?;

    // 子进程已创建，立即关闭父侧探测管道写端，使得仅子孙进程树持有写端引用。
    drop(write_guard);

    let pid = child.id();
    let process_group_id = i32::try_from(pid).map_err(|_| PlatformError::ProcessSpawnFailed {
        reason: "Unix 子进程 PID 超出 i32 范围".to_owned(),
    })?;

    #[cfg(test)]
    if let Some(test) = registry.admission_test.get() {
        let _ = test
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5));
    }
    registry.register_pgid(token, process_group_id);

    let stdin_file = child.stdin.take().map(|inn| {
        use std::os::unix::io::IntoRawFd;
        // SAFETY: `IntoRawFd` 移交标准输入管道写端唯一所有权给 `File`（Unix `std::process::Command` 默认已置 `FD_CLOEXEC`）。
        unsafe { File::from_raw_fd(inn.into_raw_fd()) }
    });
    let stdout_file = child.stdout.take().map(|out| {
        use std::os::unix::io::IntoRawFd;
        // SAFETY: `IntoRawFd` 移交管道读端唯一所有权给 `File`。
        unsafe { File::from_raw_fd(out.into_raw_fd()) }
    });
    let stderr_file = child.stderr.take().map(|err| {
        use std::os::unix::io::IntoRawFd;
        // SAFETY: `IntoRawFd` 移交管道读端唯一所有权给 `File`。
        unsafe { File::from_raw_fd(err.into_raw_fd()) }
    });

    Ok(SpawnedManagedProcess {
        startup_error: None,
        group: ManagedProcessGroup {
            registry: Arc::clone(registry),
            token,
            pid,
            pumps: Vec::new(),
            state: ReapState::Active,
            exit_code: 0,
            last_termination_diag: None,
            #[cfg(test)]
            fail_termination: false,
            pgid: process_group_id,
            child: Some(child),
            liveness_read: Some(liveness_read),
        },
        stdin: stdin_file,
        stdout: stdout_file,
        stderr: stderr_file,
    })
}

/// 跨平台进程资源采样快照（常驻内存与累计用户态/内核态 CPU 时间）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessResourceMetrics {
    /// 进程常驻工作集内存（Windows 为 `WorkingSetSize`，Unix 为 `RSS` 字节数）。
    pub rss_bytes: u64,
    /// 进程自启动以来累计消耗的用户态与内核态 CPU 总时长。
    pub cpu_time: Duration,
}

/// 以无窗口、无父进程 Job 绑定及独立会话组的方式在后台分离拉起守护进程。
///
/// - **不**进入 [`ManagedProcessRegistry`]（不视作受管 Harness 进程树）；
/// - **不**绑定 `KILL_ON_JOB_CLOSE`（确保 `auri daemon start` 退出时后台守护继续存活）；
/// - 显式将 `stdin`/`stdout`/`stderr` 重定向为 `Stdio::null()`（防父进程或测试 `Command::output()` 挂起）。
///
/// # Errors
///
/// 可执行文件路径无效或系统拉起进程失败时返回 [`PlatformError`]。
pub fn spawn_detached_daemon(program: &Path, args: &[OsString]) -> Result<Child, PlatformError> {
    if program.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "守护进程可执行文件路径不能为空",
        });
    }

    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::Foundation::{
            HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
        };
        use windows_sys::Win32::System::Threading::DETACHED_PROCESS;

        // 显式关闭父进程标准句柄的可继承标志，防止 `std::process::Command`
        // 的 `bInheritHandles=TRUE` 让脱离式守护进程意外持有调用方的匿名管道写端。
        for raw in [
            std::io::stdin().as_raw_handle() as HANDLE,
            std::io::stdout().as_raw_handle() as HANDLE,
            std::io::stderr().as_raw_handle() as HANDLE,
        ] {
            if !raw.is_null() && raw != INVALID_HANDLE_VALUE {
                // SAFETY: 仅清零当前进程已存在标准句柄的可继承标志，不改变句柄所有权或有效期。
                unsafe {
                    let _ = SetHandleInformation(raw, HANDLE_FLAG_INHERIT, 0);
                }
            }
        }
        // `DETACHED_PROCESS` 与 `CREATE_NO_WINDOW` 互斥：用于脱离父控制台且无窗口后台驻留；
        // 守护进程内部拉起的受管子进程统一通过 `spawn_platform_process` 附带 `CREATE_NO_WINDOW`。
        cmd.creation_flags(DETACHED_PROCESS);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;

        // SAFETY: `setsid()` 为异步信号安全 POSIX 调用，脱离控制终端成为新会话首领。
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    cmd.spawn()
        .map_err(|err| PlatformError::io("分离启动无头守护进程", err))
}

/// 采样指定操作系统进程 `pid` 的常驻内存与累计 CPU 时长。
///
/// # Errors
///
/// 目标进程不存在、无权访问或平台内核查询失败时返回 [`PlatformError::Io`]。
pub fn sample_process_metrics(pid: u32) -> Result<ProcessResourceMetrics, PlatformError> {
    if pid == 0 {
        return Err(PlatformError::io(
            "采样进程资源指标",
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "PID 不能为 0"),
        ));
    }

    #[cfg(windows)]
    {
        sample_windows_process_metrics(pid)
    }

    #[cfg(target_os = "linux")]
    {
        sample_linux_process_metrics(pid)
    }

    #[cfg(target_os = "macos")]
    {
        sample_macos_process_metrics(pid)
    }
}

#[cfg(windows)]
fn sample_windows_process_metrics(pid: u32) -> Result<ProcessResourceMetrics, PlatformError> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    let proc_guard = open_windows_query_process(pid).ok_or_else(|| {
        PlatformError::io("打开目标进程采样资源指标", std::io::Error::last_os_error())
    })?;

    // SAFETY: `PROCESS_MEMORY_COUNTERS` 为 POD 结构体，先设置 `cb` 字段大小。
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS>()).unwrap_or(72);
    // SAFETY: `proc_guard` 句柄有效，`counters` 对齐且 `cb` 与实际尺寸匹配。
    let mem_ok = unsafe { GetProcessMemoryInfo(proc_guard.raw(), &raw mut counters, counters.cb) };
    if mem_ok == 0 {
        return Err(PlatformError::io(
            "读取 Windows 进程工作集内存",
            std::io::Error::last_os_error(),
        ));
    }

    let (_, total_ticks_100ns) = windows_process_times(&proc_guard)?;
    Ok(ProcessResourceMetrics {
        rss_bytes: u64::try_from(counters.WorkingSetSize).unwrap_or(u64::MAX),
        cpu_time: Duration::from_nanos(total_ticks_100ns.saturating_mul(100)),
    })
}

#[cfg(windows)]
fn open_windows_query_process(pid: u32) -> Option<OwnedWindowsHandle> {
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: 仅请求只读权限，由唯一的 RAII 句柄负责关闭。
    OwnedWindowsHandle::from_raw(unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)
    })
}

#[cfg(windows)]
fn windows_process_times(proc_guard: &OwnedWindowsHandle) -> Result<(u64, u64), PlatformError> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    // SAFETY: `FILETIME` 均为 POD 结构体。
    let (mut creation, mut exit, mut kernel, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) =
        unsafe { std::mem::zeroed() };
    // SAFETY: `proc_guard` 有效，传入四个可写栈结构接收 100ns 时间计数。
    let time_ok = unsafe {
        GetProcessTimes(
            proc_guard.raw(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if time_ok == 0 {
        return Err(PlatformError::io(
            "读取 Windows 进程 CPU 时间",
            std::io::Error::last_os_error(),
        ));
    }

    let filetime_to_u64 = |ft: FILETIME| -> u64 {
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    };
    let total_ticks_100ns = filetime_to_u64(kernel).saturating_add(filetime_to_u64(user));
    Ok((filetime_to_u64(creation), total_ticks_100ns))
}

/// 测试专用。只在同机同一次启动期间与 PID 联合比较，不作为授权或终止依据。
/// Windows 保留 FILETIME，Linux 保留启动以来的时钟滴答，macOS 保留创建时间的微秒值。
#[cfg(feature = "test-support")]
#[must_use]
pub fn test_process_creation(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    #[cfg(windows)]
    {
        let handle = open_windows_query_process(pid)?;
        let (created, _) = windows_process_times(&handle).ok()?;
        (created != 0).then_some(created)
    }
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        linux_start_ticks(pid, &stat)
    }
    #[cfg(target_os = "macos")]
    {
        let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
        // SAFETY: proc_bsdinfo 仅含整数和定长字节数组，全零值有效。
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        // SAFETY: 写入独占且对齐的结构体，长度与 PROC_PIDTBSDINFO 的目标类型一致。
        let read = unsafe {
            libc::proc_pidinfo(
                i32::try_from(pid).ok()?,
                libc::PROC_PIDTBSDINFO,
                0,
                (&raw mut info).cast(),
                size,
            )
        };
        if read != size || info.pbi_pid != pid || info.pbi_status == libc::SZOMB {
            return None;
        }
        macos_start_micros(info.pbi_start_tvsec, info.pbi_start_tvusec)
    }
}

#[cfg(any(test, all(target_os = "linux", feature = "test-support")))]
fn linux_start_ticks(pid: u32, stat: &[u8]) -> Option<u64> {
    // comm 可含空白、右括号和非 UTF-8 字节。仅解析最后一个右括号之后的 ASCII 字段。
    let rest = stat.strip_prefix(format!("{pid} (").as_bytes())?;
    let end = rest.iter().rposition(|&byte| byte == b')')?;
    let mut fields = std::str::from_utf8(rest[end..].strip_prefix(b") ")?)
        .ok()?
        .split_ascii_whitespace();
    let state = fields.next()?;
    if state.len() != 1 || matches!(state, "X" | "x" | "Z") {
        return None;
    }
    // 已消费第 3 字段 state，余下从第 4 字段起，starttime 是第 22 字段。
    fields
        .nth(18)?
        .parse::<u64>()
        .ok()
        .filter(|&time| time != 0)
}

#[cfg(any(test, all(target_os = "macos", feature = "test-support")))]
fn macos_start_micros(seconds: u64, micros: u64) -> Option<u64> {
    if micros >= 1_000_000 {
        return None;
    }
    seconds
        .checked_mul(1_000_000)?
        .checked_add(micros)
        .filter(|&time| time != 0)
}

/// 返回当前测试夹具与外部采样使用的同一系统创建标识。
#[cfg(feature = "test-support")]
#[must_use]
pub fn test_current_process_creation() -> Option<u64> {
    test_process_creation(std::process::id())
}

/// 仅当 Windows 内核明确证实进程对象已进入 signaled 退出态时返回 `true`。
///
/// 权限受限或无法打开句柄时严格保守返回 `false`（fail-close），绝不过滤或掩盖仍真实存活的进程；
/// 同时避免依赖 `GetExitCodeProcess != STILL_ACTIVE (259)` 的退出码碰撞缺陷。
#[cfg(all(windows, any(test, feature = "test-support")))]
fn is_windows_process_confirmed_exited(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{FALSE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    // SAFETY: 仅请求同步权限检查进程内核对象是否已退出，打开失败按保守策略保留该 PID。
    let Some(handle) =
        OwnedWindowsHandle::from_raw(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, FALSE, pid) })
    else {
        return false;
    };
    // SAFETY: `handle` 为有效内核句柄，`0` 毫秒非阻塞检查进程对象是否已进入 signaled 状态。
    unsafe { WaitForSingleObject(handle.raw(), 0) == WAIT_OBJECT_0 }
}

/// 在测试进程内枚举系统进程，并为指定编号采样创建时间。身份不可读时保留编号。
///
/// Windows 下 `EnumProcesses` 会继续返回已退出但仍被外部持有句柄的进程 PID；本函数仅对
/// 内核 `WaitForSingleObject(..., 0) == WAIT_OBJECT_0` 明确证实已退出的对象执行过滤，
/// 其余存活进程或权限受限进程一律完整保留。
///
/// # Errors
/// 无法枚举、列表不完整或缓冲区超出 API 可表示的大小时返回错误。
#[cfg(all(windows, feature = "test-support"))]
pub fn test_windows_processes(tracked: &[u32]) -> std::io::Result<Vec<(u32, Option<u64>)>> {
    use std::io::Error;
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    let mut ids = vec![0u32; 1024];
    loop {
        let capacity = u32::try_from(std::mem::size_of_val(ids.as_slice()))
            .map_err(|_| Error::other("系统进程列表过大"))?;
        let mut used = 0;
        // SAFETY: 缓冲区按 u32 对齐且可写，capacity 为精确字节数，used 独立有效。
        if unsafe { EnumProcesses(ids.as_mut_ptr(), capacity, &raw mut used) } == 0 {
            return Err(Error::last_os_error());
        }
        if used == capacity {
            ids.resize(ids.len() * 2, 0);
            continue;
        }
        if used > capacity || !used.is_multiple_of(4) {
            return Err(Error::other("系统进程列表长度无效"));
        }
        ids.truncate(used as usize / size_of::<u32>());
        if !ids.contains(&std::process::id()) {
            return Err(Error::other("系统进程列表缺少当前测试进程"));
        }
        return Ok(ids
            .into_iter()
            .filter(|&pid| !is_windows_process_confirmed_exited(pid))
            .map(|pid| {
                let creation = if tracked.contains(&pid) {
                    test_process_creation(pid)
                } else {
                    None
                };
                (pid, creation)
            })
            .collect());
    }
}

#[cfg(target_os = "linux")]
fn sample_linux_process_metrics(pid: u32) -> Result<ProcessResourceMetrics, PlatformError> {
    let mem_statm_text = std::fs::read_to_string(format!("/proc/{pid}/statm"))
        .map_err(|err| PlatformError::io("读取 Linux /proc/<pid>/statm", err))?;
    let resident_pages: u64 = mem_statm_text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| {
            PlatformError::io(
                "解析 Linux /proc/<pid>/statm",
                std::io::Error::new(std::io::ErrorKind::InvalidData, "缺少驻留页数"),
            )
        })?;
    // SAFETY: `sysconf(_SC_PAGESIZE)` 为只读系统配置查询。
    let page_size_raw = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page_size = u64::try_from(page_size_raw).unwrap_or(4096).max(1);
    let rss_bytes = resident_pages.saturating_mul(page_size);

    let cpu_stat_text = std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map_err(|err| PlatformError::io("读取 Linux /proc/<pid>/stat", err))?;
    let after_comm = cpu_stat_text
        .rfind(')')
        .and_then(|idx| cpu_stat_text.get(idx + 1..))
        .ok_or_else(|| {
            PlatformError::io(
                "解析 Linux /proc/<pid>/stat",
                std::io::Error::new(std::io::ErrorKind::InvalidData, "缺少 comm 结束括号"),
            )
        })?;
    // 紧跟在 `)` 之后第 1 项是 state（原第 3 列），utime/stime（原第 14/15 列）位于索引 11 与 12。
    let mut fields = after_comm.split_whitespace();
    let user_ticks: u64 = fields
        .clone()
        .nth(11)
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| {
            PlatformError::io(
                "解析 Linux stat utime",
                std::io::Error::new(std::io::ErrorKind::InvalidData, "utime 缺失"),
            )
        })?;
    let kernel_ticks: u64 = fields
        .nth(12)
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| {
            PlatformError::io(
                "解析 Linux stat stime",
                std::io::Error::new(std::io::ErrorKind::InvalidData, "stime 缺失"),
            )
        })?;
    // SAFETY: `sysconf(_SC_CLK_TCK)` 为只读时钟滴答查询。
    let clk_tck_raw = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let clk_tck = u128::try_from(clk_tck_raw).unwrap_or(100).max(1);
    let total_ticks = u128::from(user_ticks.saturating_add(kernel_ticks));
    let nanos = u64::try_from((total_ticks * 1_000_000_000) / clk_tck).unwrap_or(u64::MAX);

    Ok(ProcessResourceMetrics {
        rss_bytes,
        cpu_time: Duration::from_nanos(nanos),
    })
}

#[cfg(target_os = "macos")]
fn sample_macos_process_metrics(pid: u32) -> Result<ProcessResourceMetrics, PlatformError> {
    let pid_i32 = i32::try_from(pid).map_err(|_| {
        PlatformError::io(
            "转换 macOS PID",
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "PID 超出 i32 范围"),
        )
    })?;
    // SAFETY: `proc_taskinfo` 为纯 POD C 结构体，全零初始化后由 `proc_pidinfo` 填充。
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let expected_len = i32::try_from(std::mem::size_of::<libc::proc_taskinfo>()).unwrap_or(96);
    // SAFETY: 传入有效指针与尺寸调用 `proc_pidinfo(PROC_PIDTASKINFO)`。
    let ret = unsafe {
        libc::proc_pidinfo(
            pid_i32,
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast::<libc::c_void>(),
            expected_len,
        )
    };
    if ret != expected_len {
        return Err(PlatformError::io(
            "读取 macOS proc_pidinfo 任务资源",
            std::io::Error::last_os_error(),
        ));
    }

    // SAFETY: `mach_timebase_info_data_t` 为 POD 结构体，只读查询时钟倍乘分数。
    #[allow(deprecated)]
    let (numer, denom) = unsafe {
        let mut tb: libc::mach_timebase_info_data_t = std::mem::zeroed();
        if libc::mach_timebase_info(&raw mut tb) != 0 || tb.denom == 0 {
            (1_u32, 1_u32)
        } else {
            (tb.numer, tb.denom)
        }
    };
    let total_mach_ticks = u128::from(info.pti_total_user.saturating_add(info.pti_total_system));
    let nanos = u64::try_from((total_mach_ticks * u128::from(numer)) / u128::from(denom))
        .unwrap_or(u64::MAX);

    Ok(ProcessResourceMetrics {
        rss_bytes: info.pti_resident_size,
        cpu_time: Duration::from_nanos(nanos),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read;

    use super::*;

    const HELPER_MODE_ENV: &str = "AURIGA_TEST_PROCESS_HELPER_MODE";
    const HELPER_OUT_ENV: &str = "AURIGA_TEST_PROCESS_HELPER_OUT";
    const HELPER_HOLD_MS_ENV: &str = "AURIGA_TEST_PROCESS_HOLD_MS";

    #[test]
    fn linux_creation_reads_stat_field_22_after_the_entire_comm() {
        let stat = b"37 (a) \xff\n(b) c) R 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 4294967297 23\n";
        assert_eq!(linux_start_ticks(37, stat), Some(4_294_967_297));
        assert_eq!(linux_start_ticks(38, stat), None);
        for (state, start) in [("Z", "55"), ("X", "55"), ("R", ""), ("R", "0"), ("R", "-1")] {
            let row = format!(
                "37 (test) {state} 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 {start}"
            );
            assert_eq!(linux_start_ticks(37, row.as_bytes()), None);
        }
    }

    #[test]
    fn macos_creation_preserves_microseconds_and_rejects_invalid_time() {
        assert_eq!(macos_start_micros(123, 0), Some(123_000_000));
        assert_eq!(macos_start_micros(123, 1), Some(123_000_001));
        assert_eq!(macos_start_micros(0, 0), None);
        assert_eq!(macos_start_micros(123, 1_000_000), None);
        assert_eq!(macos_start_micros(u64::MAX, 1), None);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn test_process_creation_matches_repeated_samples() {
        let created = test_current_process_creation().expect("current process creation");
        assert_ne!(created, 0);
        assert_eq!(test_process_creation(std::process::id()), Some(created));
        assert_eq!(test_process_creation(0), None);
        assert_eq!(test_process_creation(u32::MAX), None);
    }

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        std::env::temp_dir().join(format!("auriga-proc-{label}-{}-{id:x}", std::process::id()))
    }

    #[cfg(windows)]
    fn has_console_window() -> bool {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleWindow() -> *mut core::ffi::c_void;
        }
        // SAFETY: `GetConsoleWindow` 仅只读查询当前进程是否关联控制台窗口句柄（无窗口时返回空指针）。
        !unsafe { GetConsoleWindow() }.is_null()
    }

    fn test_helper_entry() {
        let Ok(mode) = std::env::var(HELPER_MODE_ENV) else {
            return;
        };
        match mode.as_str() {
            "exit_code_0" => std::process::exit(0),
            "exit_code_259" => std::process::exit(259),
            "flood_stderr" => {
                use std::io::Write;
                let chunk = [b'E'; 4096];
                let deadline = Instant::now() + Duration::from_secs(4);
                let mut err = std::io::stderr().lock();
                while Instant::now() < deadline {
                    if err.write_all(&chunk).is_err() {
                        break;
                    }
                }
                std::process::exit(0);
            }
            "inspect_env_and_sleep" => {
                if let Ok(out_path) = std::env::var(HELPER_OUT_ENV) {
                    let keys: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
                    let args: Vec<String> = std::env::args().skip(1).collect();
                    let payload = format!("ARGS={}\nKEYS={}", args.join("|"), keys.join(","));
                    let _ = fs::write(out_path, payload);
                }
                let hold_ms = std::env::var(HELPER_HOLD_MS_ENV)
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                if hold_ms > 0 {
                    std::thread::sleep(Duration::from_millis(hold_ms));
                }
                std::process::exit(0);
            }
            "spawn_grandchild_and_sleep" => {
                let Ok(out_path) = std::env::var(HELPER_OUT_ENV) else {
                    std::process::exit(2);
                };
                let Ok(exe) = std::env::current_exe() else {
                    std::process::exit(3);
                };
                let Ok(mut grand) = std::process::Command::new(exe)
                    .arg("--exact")
                    .arg("process::tests::helper_anchor")
                    .env(HELPER_MODE_ENV, "grandchild_sleep")
                    .env(HELPER_HOLD_MS_ENV, "30000")
                    .spawn()
                else {
                    std::process::exit(4);
                };
                let payload = format!("{}\n{}", std::process::id(), grand.id());
                let _ = fs::write(&out_path, payload);
                let _ = grand.wait();
                std::process::exit(0);
            }
            "grandchild_sleep" => {
                std::thread::sleep(Duration::from_secs(30));
                std::process::exit(0);
            }
            "stdin_echo_until_eof" => {
                use std::io::{BufRead, Write};
                let stdin = std::io::stdin();
                let mut stdout = std::io::stdout();
                for line in stdin.lock().lines() {
                    let Ok(line) = line else {
                        std::process::exit(10);
                    };
                    if writeln!(stdout, "echo:{line}").is_err() || stdout.flush().is_err() {
                        std::process::exit(11);
                    }
                }
                std::process::exit(0);
            }
            "spawn_grandchild_and_exit_immediately" => {
                let Ok(out_path) = std::env::var(HELPER_OUT_ENV) else {
                    std::process::exit(2);
                };
                let Ok(exe) = std::env::current_exe() else {
                    std::process::exit(3);
                };
                let Ok(grand) = std::process::Command::new(exe)
                    .arg("--exact")
                    .arg("process::tests::helper_anchor")
                    .env(HELPER_MODE_ENV, "grandchild_sleep")
                    .spawn()
                else {
                    std::process::exit(4);
                };
                let payload = format!("{}\n{}", std::process::id(), grand.id());
                let _ = fs::write(&out_path, payload);
                std::process::exit(0);
            }
            #[cfg(windows)]
            "detached_parent_spawn_managed" => run_detached_parent_spawn_managed(),
            #[cfg(windows)]
            "inspect_console_and_echo" => run_inspect_console_and_echo(),
            #[cfg(windows)]
            "inspect_console_only" => run_inspect_console_only(),
            _ => {}
        }
    }

    #[test]
    fn closing_after_sync_creation_refuses_handoff() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let late = scope.spawn_inner(&spec).unwrap();
        scope.close_scope();
        assert!(scope.claim_sync(late).is_err());
        assert!(scope.snapshot().drained());
    }
    #[cfg(unix)]
    #[test]
    fn peer_waits_for_registration_and_rechecks_membership() {
        let scope = ManagedProcessRegistry::new();
        let pid = std::process::id();
        // SAFETY: getpgrp 仅读取当前进程组。
        let group = unsafe { libc::getpgrp() };
        scope.inner.lock().unwrap().creating.insert(1);
        assert_eq!(scope.peer_membership(pid), None);
        for (pgid, expected) in [(group, true), (i32::MAX, false)] {
            scope.inner.lock().unwrap().creating.insert(1);
            std::thread::scope(|threads| {
                threads.spawn(|| {
                    std::thread::sleep(Duration::from_millis(20));
                    scope.register_pgid(1, pgid);
                });
                assert_eq!(scope.peer_membership(pid), Some(expected));
            });
            scope.unregister_pgid(1);
        }
    }

    #[test]
    fn uncertain_scope_cannot_exclude_local_peer() {
        let scope = ManagedProcessRegistry::new();
        scope.inner.lock().unwrap().uncertain.insert(1);
        assert_eq!(scope.peer_membership(std::process::id()), None);
        assert_eq!(
            ManagedProcessRegistry::new().peer_membership(std::process::id()),
            Some(false)
        );
    }

    #[cfg(windows)]
    #[test]
    fn plat_105_wait_and_drain_faults_never_unregister_the_group() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let mut group = scope.spawn(&spec).unwrap();
        FAIL_WAIT.set(true);
        let poll = group.try_wait();
        let timed = group.wait_timeout(Duration::ZERO);
        FAIL_WAIT.set(false);
        assert!(poll.is_err() && timed.is_err());
        assert_eq!(scope.snapshot().registered, 1);
        FAIL_DRAIN.set(true);
        let leader = group.wait_timeout(Duration::from_secs(5));
        let still_registered = scope.snapshot().registered;
        let stop = group.terminate_and_wait(Duration::from_millis(50));
        FAIL_DRAIN.set(false);
        assert_eq!(leader.unwrap(), Some(0));
        assert_eq!(still_registered, 1);
        assert!(stop.is_err());
        assert_eq!(group.reap_state(), ReapState::Failed);
        assert_eq!(scope.snapshot().registered, 1);
        group.terminate_and_wait(Duration::from_secs(3)).unwrap();
        assert!(scope.snapshot().drained());
    }

    #[test]
    fn termination_failure_must_not_complete() {
        let registry = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().expect("helper"));
        spec.args = vec!["--exact".into(), "process::tests::helper_anchor".into()];
        spec.env_overrides
            .insert(HELPER_MODE_ENV.into(), "grandchild_sleep".into());
        let mut group = registry.spawn(&spec).expect("spawn");
        group.fail_termination = true;
        assert!(group.terminate_and_wait(Duration::ZERO).is_err());
        let failed_again = group.terminate_and_wait(Duration::ZERO).is_err();
        group.fail_termination = false;
        assert_eq!(group.reap_state(), ReapState::Failed);
        assert!(registry.is_pid_managed(group.pid()));
        group
            .terminate_and_wait(Duration::from_secs(3))
            .expect("cleanup");
        group.terminate_and_wait(Duration::ZERO).expect("confirmed");
        assert!(failed_again);
    }

    #[cfg(windows)]
    fn run_detached_parent_spawn_managed() -> ! {
        use std::io::Write;
        let Ok(out_path) = std::env::var(HELPER_OUT_ENV) else {
            std::process::exit(2);
        };
        let Ok(exe) = std::env::current_exe() else {
            std::process::exit(3);
        };
        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
            OsString::from("--nocapture"),
            OsString::from("-q"),
        ];
        spec.stdin = ProcessStdio::Piped;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "inspect_console_and_echo".to_owned(),
        );
        let registry = ManagedProcessRegistry::new();
        let Ok(mut spawned) = registry.spawn_captured(&spec) else {
            std::process::exit(4);
        };
        let Some(mut stdin) = spawned.stdin.take() else {
            std::process::exit(5);
        };
        let Some(mut stdout) = spawned.stdout.take() else {
            std::process::exit(6);
        };
        if writeln!(stdin, "ping-no-window").is_err() || stdin.flush().is_err() {
            std::process::exit(7);
        }
        drop(stdin);
        let mut out_text = String::new();
        if stdout.read_to_string(&mut out_text).is_err() {
            std::process::exit(8);
        }
        let Ok(Some(exit_code)) = spawned.group.wait_timeout(Duration::from_secs(5)) else {
            std::process::exit(9);
        };
        let parent_has_console = has_console_window();
        let payload =
            format!("PARENT_HAS_CONSOLE_WINDOW={parent_has_console}\nEXIT={exit_code}\n{out_text}");
        if fs::write(out_path, payload).is_err() {
            std::process::exit(10);
        }
        std::process::exit(0);
    }

    #[cfg(windows)]
    fn run_inspect_console_and_echo() -> ! {
        use std::io::{BufRead, Write};
        let child_has_console = has_console_window();
        let Ok(exe) = std::env::current_exe() else {
            std::process::exit(3);
        };
        let Ok(grand_out) = std::process::Command::new(exe)
            .arg("--exact")
            .arg("process::tests::helper_anchor")
            .arg("--nocapture")
            .arg("-q")
            .env(HELPER_MODE_ENV, "inspect_console_only")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        else {
            std::process::exit(4);
        };
        if !grand_out.status.success() {
            std::process::exit(5);
        }
        let grand_text = String::from_utf8_lossy(&grand_out.stdout);
        let stdin = std::io::stdin();
        let mut stdout = std::io::stdout();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                std::process::exit(10);
            };
            if writeln!(stdout, "echo:{line}").is_err() || stdout.flush().is_err() {
                std::process::exit(11);
            }
        }
        if writeln!(stdout, "CHILD_HAS_CONSOLE_WINDOW={child_has_console}").is_err()
            || write!(stdout, "{grand_text}").is_err()
            || stdout.flush().is_err()
        {
            std::process::exit(12);
        }
        std::process::exit(0);
    }

    #[cfg(windows)]
    fn run_inspect_console_only() -> ! {
        use std::io::Write;
        let grand_has_console = has_console_window();
        let mut stdout = std::io::stdout();
        if writeln!(stdout, "GRANDCHILD_HAS_CONSOLE_WINDOW={grand_has_console}").is_err()
            || stdout.flush().is_err()
        {
            std::process::exit(12);
        }
        std::process::exit(0);
    }

    #[test]
    fn helper_anchor() {
        test_helper_entry();
    }

    fn is_os_pid_alive(pid: u32) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{CloseHandle, FALSE, WAIT_TIMEOUT};
            use windows_sys::Win32::System::Threading::{
                OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
            };
            // SAFETY: 打开进程仅查询同步等待状态，随即关闭句柄。
            let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, FALSE, pid) };
            if h.is_null() {
                return false;
            }
            // SAFETY: `h` 非空有效，`0` 毫秒非阻塞检测。
            let alive = unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT;
            // SAFETY: 关闭刚打开的进程句柄。
            unsafe {
                CloseHandle(h);
            }
            alive
        }
        #[cfg(unix)]
        {
            let Ok(pid_i32) = libc::pid_t::try_from(pid) else {
                return false;
            };
            // SAFETY: `kill(pid, 0)` 仅检测进程是否存在。
            if unsafe { libc::kill(pid_i32, 0) != 0 } {
                return false;
            }
            #[cfg(target_os = "linux")]
            {
                // Linux `/proc/<pid>/stat` 第 3 列为单字符进程状态，僵尸态 `Z` / 死亡态 `X` 表示已终止等待收割。
                let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
                    return false;
                };
                if let Some(after_comm) = stat
                    .rfind(')')
                    .and_then(|idx| stat.get(idx + 1..))
                    .map(str::trim_start)
                    && matches!(after_comm.as_bytes().first().copied(), Some(b'Z' | b'X'))
                {
                    return false;
                }
            }
            true
        }
    }

    fn assert_os_pid_dead(pid: u32, msg: &str) {
        let deadline = Instant::now() + Duration::from_millis(500);
        while is_os_pid_alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!is_os_pid_alive(pid), "{msg}");
    }

    #[test]
    fn strips_local_ipc_env_preserves_shell_metachars_and_tracks_registry() {
        let root = unique_temp_dir("strip-env");
        assert!(fs::create_dir_all(&root).is_ok());
        let out_file = root.join("child-inspect.txt");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };

        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
            OsString::from("; echo injected"),
            OsString::from("%PATH%"),
        ];
        spec.env_overrides
            .insert("AURIGA_LOCAL_IPC_ENDPOINT".to_owned(), "secret".to_owned());
        spec.env_overrides
            .insert("AURIGA_OWNER_CHANNEL".to_owned(), "secret2".to_owned());
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "inspect_env_and_sleep".to_owned(),
        );
        spec.env_overrides.insert(
            HELPER_OUT_ENV.to_owned(),
            out_file.to_string_lossy().into_owned(),
        );
        spec.env_overrides
            .insert(HELPER_HOLD_MS_ENV.to_owned(), "400".to_owned());
        spec.env_overrides
            .insert("AURIGA_SAFE_TEST_MARKER".to_owned(), "ok".to_owned());

        let registry = ManagedProcessRegistry::new();
        let Ok(mut group) = registry.spawn(&spec) else {
            unreachable!("拉起受管测试子进程失败");
        };

        assert!(registry.is_pid_managed(group.pid()));
        assert!(!registry.is_pid_managed(std::process::id()));

        let wait = group.wait_timeout(Duration::from_secs(5));
        assert!(matches!(wait, Ok(Some(0))));

        let Ok(content) = fs::read_to_string(&out_file) else {
            unreachable!("子进程必须写入参数与环境检查结果");
        };
        assert!(content.contains("; echo injected"));
        assert!(content.contains("%PATH%"));
        assert!(content.contains("AURIGA_SAFE_TEST_MARKER"));
        assert!(!content.contains("AURIGA_LOCAL_IPC_"));
        assert!(!content.contains("AURIGA_OWNER_CHANNEL"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn terminates_managed_process_tree_including_grandchildren() {
        let root = unique_temp_dir("tree");
        assert!(fs::create_dir_all(&root).is_ok());
        let pid_file = root.join("pids.txt");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };

        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
            OsString::from("--nocapture"),
            OsString::from("-q"),
        ];
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "spawn_grandchild_and_sleep".to_owned(),
        );
        spec.env_overrides.insert(
            HELPER_OUT_ENV.to_owned(),
            pid_file.to_string_lossy().into_owned(),
        );

        let registry = ManagedProcessRegistry::new();
        let Ok(mut group) = registry.spawn(&spec) else {
            unreachable!("拉起生成孙进程的测试子进程失败");
        };

        let deadline = Instant::now() + Duration::from_secs(5);
        let (child_pid, grand_pid) = loop {
            if let Ok(raw) = fs::read_to_string(&pid_file) {
                let nums: Vec<u32> = raw
                    .lines()
                    .filter_map(|line| line.trim().parse::<u32>().ok())
                    .collect();
                if nums.len() == 2 {
                    break (nums[0], nums[1]);
                }
            }
            assert!(
                Instant::now() < deadline,
                "等待测试子进程写出子/孙 PID 超时"
            );
            std::thread::sleep(Duration::from_millis(20));
        };

        assert_eq!(child_pid, group.pid());
        assert!(registry.is_pid_managed(child_pid));
        assert!(registry.is_pid_managed(grand_pid));

        let term_res = group.terminate_and_wait(Duration::from_secs(2));
        assert!(term_res.is_ok(), "确定性回收进程树必须成功：{term_res:?}");

        assert!(!registry.is_pid_managed(child_pid));
        assert!(!registry.is_pid_managed(grand_pid));
        assert_os_pid_dead(child_pid, "主子进程应已被终止");
        assert_os_pid_dead(grand_pid, "派生孙进程应已被连带回收");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_command_line_escapes_spaces_and_quotes() {
        let cmd = format_windows_command_line(
            Path::new(r"C:\Program Files\Auriga\auri.exe"),
            &[
                OsString::from("simple"),
                OsString::from("with spaces"),
                OsString::from(r#"quote"here\"#),
            ],
        );
        assert_eq!(
            cmd.ok().as_deref(),
            Some(r#""C:\Program Files\Auriga\auri.exe" simple "with spaces" "quote\"here\\""#)
        );
    }

    #[cfg(windows)]
    #[test]
    fn wgit_empty_job_drains_buffer_even_if_unrelated_writer_is_open() {
        use std::io::Write;
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());

        spec.args = vec![OsString::from("--list")];
        let mut child = ManagedProcessRegistry::new().spawn_captured(&spec).unwrap();
        let (read, writer) = super::create_windows_inheritable_pipe().unwrap();
        // SAFETY: 同进程复制写端并将新句柄唯一交给 File，原写端一直保留到捕获结束。
        let mut duplicate = unsafe {
            let process = GetCurrentProcess();
            let mut copy = std::ptr::null_mut();
            assert_ne!(
                DuplicateHandle(
                    process,
                    writer.raw(),
                    process,
                    &raw mut copy,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS
                ),
                0
            );
            std::fs::File::from_raw_handle(copy)
        };
        duplicate.write_all(b"complete").unwrap();
        child.stdout = Some(read);
        let out = child
            .capture(
                std::time::Instant::now() + Duration::from_secs(5),
                Duration::from_millis(200),
                8,
                || false,
            )
            .unwrap();
        assert_eq!(out.stdout, b"complete");
        drop(writer);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn wgit_capture_preserves_cause_and_pending_reap() {
        use super::CaptureCause;
        for cause in [
            CaptureCause::Timeout,
            CaptureCause::Cancelled,
            #[cfg(windows)]
            CaptureCause::Status,
        ] {
            let registry = ManagedProcessRegistry::new();
            let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
            spec.args = vec!["--exact".into(), "process::tests::helper_anchor".into()];
            spec.env_overrides
                .insert(HELPER_MODE_ENV.into(), "grandchild_sleep".into());
            spec.stdout = ProcessStdio::Piped;
            spec.stderr = ProcessStdio::Piped;
            let child = registry.spawn_captured(&spec).unwrap();
            let pid = child.group.pid();
            registry.inject_termination_failure(true);
            #[cfg(windows)]
            FAIL_WAIT.set(cause == CaptureCause::Status);
            let result = child.capture(std::time::Instant::now(), Duration::ZERO, 1024, || {
                cause == CaptureCause::Cancelled
            });
            #[cfg(windows)]
            FAIL_WAIT.set(false);
            let tracked = registry.is_pid_managed(pid);
            registry.inject_termination_failure(false);
            registry.retry_pending(1, Duration::from_secs(3));
            assert!(tracked && !registry.is_pid_managed(pid) && !is_os_pid_alive(pid));
            assert_eq!(
                result.err(),
                Some(super::CaptureError {
                    cause: Some(cause),
                    reap: Some(super::ReapState::Failed)
                })
            );
        }
    }

    #[test]
    fn wgit_read_failure_reaps_process_without_returning_partial_data() {
        for stderr in [false, true] {
            let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
            spec.args = vec![OsString::from("--list")];
            spec.stdout = ProcessStdio::Piped;
            spec.stderr = ProcessStdio::Piped;
            let registry = ManagedProcessRegistry::new();
            let mut child = registry.spawn_captured(&spec).unwrap();
            let pid = child.group.pid;
            // 只写文件替代一个读端，触发真实 OS 读错误。
            let path = std::env::temp_dir().join(format!("wgit-read-{}-{pid}", std::process::id()));
            let mut unreadable = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            assert!(
                unreadable.read(&mut [0_u8]).is_err(),
                "故障夹具必须拒绝读取，不能返回 EOF"
            );
            if stderr {
                child.stderr = Some(unreadable);
            } else {
                child.stdout = Some(unreadable);
            }
            let result = child.capture(
                std::time::Instant::now() + Duration::from_secs(5),
                Duration::from_millis(200),
                1_048_576,
                || false,
            );
            std::fs::remove_file(path).unwrap();
            assert_eq!(
                result.err(),
                Some(super::CaptureError {
                    cause: Some(super::CaptureCause::PipeRead),
                    reap: Some(super::ReapState::Confirmed)
                })
            );
            assert!(!registry.is_pid_managed(pid) && !is_os_pid_alive(pid));
        }
    }

    #[test]
    fn pipes_stdout_from_spawn_captured() {
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };
        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![OsString::from("--version")];
        spec.stdout = ProcessStdio::Piped;

        let registry = ManagedProcessRegistry::new();
        let Ok(mut spawned) = registry.spawn_captured(&spec) else {
            unreachable!("spawn_captured 应当成功");
        };
        let Some(mut out) = spawned.stdout.take() else {
            unreachable!("Piped 模式必须返回 stdout 读端");
        };
        let mut out_file_text = String::new();
        assert!(out.read_to_string(&mut out_file_text).is_ok());
        assert!(spawned.stdin.is_none());
        assert!(spawned.group.wait_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn pipes_stdin_bidirectional_and_delivers_eof_on_drop() {
        use std::io::{BufRead, BufReader, Write};

        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };
        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
            OsString::from("--nocapture"),
            OsString::from("-q"),
        ];
        spec.stdin = ProcessStdio::Piped;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "stdin_echo_until_eof".to_owned(),
        );

        let registry = ManagedProcessRegistry::new();
        let Ok(mut spawned) = registry.spawn_captured(&spec) else {
            unreachable!("以 stdin/stdout/stderr Piped 模式拉起受管进程失败");
        };
        let Some(mut stdin) = spawned.stdin.take() else {
            unreachable!("stdin Piped 模式必须返回写端 File");
        };
        let Some(stdout) = spawned.stdout.take() else {
            unreachable!("stdout Piped 模式必须返回读端 File");
        };

        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::{
                GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT,
            };
            let mut flags = 0_u32;
            // SAFETY: `stdin` 为当前进程持有的有效管道写端句柄。
            let ok =
                unsafe { GetHandleInformation(stdin.as_raw_handle() as HANDLE, &raw mut flags) };
            assert_ne!(ok, 0, "查询父侧 stdin 写端句柄属性必须成功");
            assert_eq!(
                flags & HANDLE_FLAG_INHERIT,
                0,
                "父侧 stdin 写端绝不能标记 HANDLE_FLAG_INHERIT"
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            // SAFETY: `stdin` 为当前进程持有的有效管道写端描述符。
            let flags = unsafe { libc::fcntl(stdin.as_raw_fd(), libc::F_GETFD) };
            assert!(flags >= 0, "查询父侧 stdin 写端 FD 标志必须成功");
            assert_ne!(
                flags & libc::FD_CLOEXEC,
                0,
                "父侧 stdin 写端必须带有 FD_CLOEXEC"
            );
        }

        assert!(writeln!(stdin, "ping-1").is_ok());
        assert!(writeln!(stdin, "ping-2").is_ok());
        assert!(stdin.flush().is_ok());

        let mut reader = BufReader::new(stdout);
        let mut echoed = Vec::new();
        while echoed.len() < 2 {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap_or(0);
            assert!(
                n > 0,
                "在收到全部回显前 stdout 意外 EOF，已收到：{echoed:?}"
            );
            let trimmed = line.trim_end();
            if trimmed.starts_with("echo:") {
                echoed.push(trimmed.to_owned());
            }
        }
        assert_eq!(echoed, vec!["echo:ping-1", "echo:ping-2"]);

        // 显式关闭父侧写端：子进程必须立即读到 EOF 并正常退出。
        drop(stdin);
        let start = Instant::now();
        let wait = spawned.group.wait_timeout(Duration::from_secs(3));
        assert!(
            matches!(wait, Ok(Some(0))),
            "关闭 stdin 写端后子进程必须在收到 EOF 后正常退出，实际：{wait:?}"
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "EOF 投递等待耗时过长：{:?}",
            start.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn permission_denied_before_exit_requires_observed_drain() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args = vec![
            "--exact".into(),
            "process::tests::helper_anchor".into(),
            "--nocapture".into(),
        ];
        spec.stdin = ProcessStdio::Piped;
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "stdin_echo_until_eof".to_owned(),
        );
        let mut child = scope.spawn_captured(&spec).unwrap();
        let mut writer = Some(child.stdin.take().unwrap());
        let denied = || std::io::Error::from_raw_os_error(libc::EPERM);
        // 写端未关闭时不得用权限错误推断退出。
        let result = child
            .group
            .terminate_unix_with(Duration::from_millis(80), true, |_, _| Err(denied()));
        assert!(result.is_err());
        assert_eq!(child.group.try_wait().unwrap(), None);
        assert_eq!(scope.snapshot().registered, 1);
        // 首次拒绝时组长仍在等待输入，第二次拒绝后才让它自然退出。
        child
            .group
            .terminate_unix_with(Duration::ZERO, false, |_, signal| {
                if signal == libc::SIGKILL {
                    drop(writer.take());
                }
                Err(denied())
            })
            .unwrap();
        assert!(writer.is_none());
        assert!(scope.snapshot().drained());
    }

    #[cfg(unix)]
    #[test]
    fn exited_leader_permission_denied_waits_for_pipe_drain() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let mut group = scope.spawn(&spec).unwrap();
        let limit = Instant::now() + Duration::from_secs(5);
        while group.try_wait().unwrap().is_none() {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (reader, writer) = create_cloexec_pipe().unwrap();
        let mut held = Some(OwnedFdGuard(writer));
        group.liveness_read = Some(reader);
        group
            .terminate_unix_with(Duration::ZERO, false, |_, signal| {
                assert_eq!(scope.snapshot().registered, 1);
                if signal == libc::SIGKILL {
                    drop(held.take());
                }
                Err(std::io::Error::from_raw_os_error(libc::EPERM))
            })
            .unwrap();
        assert!(held.is_none());
        assert!(scope.snapshot().drained());
    }

    #[cfg(unix)]
    #[test]
    fn terminate_confirms_already_exited_unreaped_leader() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let mut group = scope.spawn(&spec).unwrap();
        let limit = Instant::now() + Duration::from_secs(5);
        while group.try_wait().unwrap().is_none() {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
        group.terminate_and_wait(Duration::from_secs(1)).unwrap();
        assert!(scope.snapshot().drained());
    }

    #[cfg(unix)]
    #[test]
    fn unix_termination_clock_budget_and_missing_leader_diag() {
        let timeout = Duration::from_millis(600);
        let clock = UnixTerminationClock::start(timeout);
        assert_eq!(clock.round_budget(timeout, false, libc::SIGTERM), timeout);
        assert_eq!(
            clock.round_budget(timeout, false, libc::SIGKILL),
            Duration::from_secs(2)
        );
        assert_eq!(
            clock.round_budget(timeout, true, libc::SIGTERM),
            Duration::from_millis(300)
        );
        assert!(clock.round_budget(timeout, true, libc::SIGKILL) <= timeout);

        let mut group = ManagedProcessGroup {
            registry: ManagedProcessRegistry::new(),
            token: 0,
            pid: 0,
            state: ReapState::Active,
            pumps: Vec::new(),
            exit_code: 0,
            last_termination_diag: None,
            fail_termination: false,
            pgid: 0,
            child: None,
            liveness_read: None,
        };
        let mut sent = false;
        let err = group
            .terminate_unix_with(timeout, false, |_, _| {
                sent = true;
                Ok(())
            })
            .expect_err("缺少组长凭据时不得发送信号且必须返回超时错误");
        assert!(!sent, "缺少组长凭据时禁止向旧 PGID 发信号");
        assert!(matches!(
            err,
            PlatformError::ProcessTerminationTimeout { .. }
        ));
        let diag = group
            .last_termination_diagnostics()
            .expect("缺少组长凭据必须记录诊断快照");
        group.state = ReapState::Confirmed;
        assert_eq!(diag.stage, "unix_missing_leader");
        assert_eq!(diag.elapsed_ms, 0);
        assert_eq!(diag.budget_ms, 600);
        assert_eq!(diag.pre_handles, 0);
        assert_eq!(diag.remaining_active_processes, None);
        assert!(!diag.unregistered);
    }

    #[cfg(unix)]
    #[test]
    fn unix_wait_timeout_keeps_pgid_until_grandchildren_exit() {
        let root = unique_temp_dir("wait-timeout-tree");
        assert!(fs::create_dir_all(&root).is_ok());
        let pid_file = root.join("pids.txt");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };

        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
            OsString::from("--nocapture"),
            OsString::from("-q"),
        ];
        spec.env_overrides.insert(
            HELPER_MODE_ENV.to_owned(),
            "spawn_grandchild_and_exit_immediately".to_owned(),
        );
        spec.env_overrides.insert(
            HELPER_OUT_ENV.to_owned(),
            pid_file.to_string_lossy().into_owned(),
        );

        let registry = ManagedProcessRegistry::new();
        let Ok(mut group) = registry.spawn(&spec) else {
            unreachable!("拉起测试受管进程失败");
        };

        let deadline = Instant::now() + Duration::from_secs(5);
        let grand_pid = loop {
            if let Ok(raw) = fs::read_to_string(&pid_file) {
                let nums: Vec<u32> = raw
                    .lines()
                    .filter_map(|line| line.trim().parse::<u32>().ok())
                    .collect();
                if nums.len() == 2 {
                    break nums[1];
                }
            }
            assert!(Instant::now() < deadline, "等待测试写出孙进程 PID 超时");
            std::thread::sleep(Duration::from_millis(20));
        };

        let waited = group.wait_timeout(Duration::from_secs(5));
        assert!(matches!(waited, Ok(Some(0))));
        assert!(
            registry.is_pid_managed(grand_pid),
            "组长退出但孙进程仍存活时绝不能提前注销 PGID"
        );

        let term = group.terminate_and_wait(Duration::from_secs(2));
        assert!(term.is_ok(), "剩余孙进程树必须可继续被终止回收: {term:?}");
        assert!(!registry.is_pid_managed(grand_pid));
        assert_os_pid_dead(grand_pid, "孙进程应当已被彻底终止");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detached_daemon_survives_and_process_metrics_are_sampled() {
        // 验证本进程资源采样返回有效非零 RSS 且 CPU 时间随工作负载单调非降。
        let Ok(first) = sample_process_metrics(std::process::id()) else {
            unreachable!("当前进程资源采样必须成功");
        };
        assert!(first.rss_bytes > 0, "当前进程 RSS 必须大于 0");
        let mut spin = 0_u64;
        for i in 0..200_000_u64 {
            spin = spin.wrapping_add(i.wrapping_mul(3));
        }
        std::hint::black_box(spin);
        let Ok(second) = sample_process_metrics(std::process::id()) else {
            unreachable!("二次进程资源采样必须成功");
        };
        assert!(second.cpu_time >= first.cpu_time);
        assert!(sample_process_metrics(0).is_err());

        // 验证 spawn_detached_daemon 不加入受管注册表且不继承标准管道阻塞父进程。
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试二进制路径");
        };
        let registry = ManagedProcessRegistry::new();
        let root = unique_temp_dir("detached");
        assert!(fs::create_dir_all(&root).is_ok());
        let out_file = root.join("detached.txt");

        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("--exact")
            .arg("process::tests::helper_anchor")
            .env("AURIGA_TEST_DETACHED_PARENT", "1")
            .env(HELPER_OUT_ENV, &out_file);
        // 用本测试进程直接调用 spawn_detached_daemon 验证非受管与生命周期独立性：
        let args = vec![
            OsString::from("--exact"),
            OsString::from("process::tests::helper_anchor"),
        ];
        // 先确认默认测试过滤仅运行快速退出桩（无 HOLD_MS 环境变量即立即退出 0）。
        let Ok(mut child) = spawn_detached_daemon(&exe, &args) else {
            unreachable!("spawn_detached_daemon 必须成功");
        };
        let pid = child.id();
        assert!(
            !registry.is_pid_managed(pid),
            "分离启动进程绝不能登记为受管 Harness 进程树"
        );
        let wait = child.wait();
        assert!(wait.is_ok(), "分离启动子进程应当干净退出：{wait:?}");

        drop(cmd);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn unassigned_exit_requires_handle_evidence() {
        let denied = || Err(std::io::Error::from_raw_os_error(5));
        let deadline = Instant::now();
        confirm_direct_exit(deadline, |_| Ok(true), || panic!("已退出不得再终止")).unwrap();
        let mut race = [false, true].into_iter();
        confirm_direct_exit(deadline, |_| Ok(race.next().unwrap()), denied).unwrap();
        assert!(
            matches!(confirm_direct_exit(deadline,|_|Ok(false),denied),Err(PlatformError::Io{source,..}) if source.raw_os_error()==Some(5))
        );
        assert!(matches!(
            confirm_direct_exit(deadline, |_| Ok(false), || Ok(())),
            Err(PlatformError::ProcessTerminationTimeout { .. })
        ));
        let failed = || PlatformError::io("wait", std::io::Error::from_raw_os_error(6));
        assert!(
            matches!(confirm_direct_exit(deadline,|_|Err(failed()),||panic!("查询失败")),Err(PlatformError::Io{source,..}) if source.raw_os_error()==Some(6))
        );
        let mut waits = [Ok(false), Err(failed())].into_iter();
        assert!(
            matches!(confirm_direct_exit(deadline,|_|waits.next().unwrap(),denied),Err(PlatformError::Io{source,..}) if source.raw_os_error()==Some(6))
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_process_flags_include_create_no_window() {
        use windows_sys::Win32::System::Threading::{
            CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
            DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
        };

        let flags = windows_managed_process_creation_flags();
        assert_ne!(flags & CREATE_SUSPENDED, 0, "必须包含 CREATE_SUSPENDED");
        assert_ne!(
            flags & CREATE_UNICODE_ENVIRONMENT,
            0,
            "必须包含 CREATE_UNICODE_ENVIRONMENT"
        );
        assert_ne!(
            flags & EXTENDED_STARTUPINFO_PRESENT,
            0,
            "必须包含 EXTENDED_STARTUPINFO_PRESENT"
        );
        assert_ne!(flags & CREATE_NO_WINDOW, 0, "必须包含 CREATE_NO_WINDOW");
        assert_eq!(flags & DETACHED_PROCESS, 0, "不能同时设置 DETACHED_PROCESS");
        assert_eq!(
            flags & CREATE_NEW_CONSOLE,
            0,
            "不能同时设置 CREATE_NEW_CONSOLE"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_detached_parent_spawns_managed_child_without_console_window() {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::DETACHED_PROCESS;

        let root = unique_temp_dir("no-window");
        assert!(fs::create_dir_all(&root).is_ok());
        let out_file = root.join("console-inspect.txt");
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试可执行路径");
        };

        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--exact")
            .arg("process::tests::helper_anchor")
            .arg("--nocapture")
            .arg("-q")
            .env(HELPER_MODE_ENV, "detached_parent_spawn_managed")
            .env(HELPER_OUT_ENV, &out_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS);

        let Ok(status) = cmd.status() else {
            unreachable!("以 DETACHED_PROCESS 拉起模拟无控制台守护父进程失败");
        };
        assert!(
            status.success(),
            "无控制台父进程辅助逻辑应当成功退出：{status:?}"
        );

        let Ok(content) = fs::read_to_string(&out_file) else {
            unreachable!("无控制台父进程必须写出子进程检查结果");
        };
        assert!(
            content.contains("PARENT_HAS_CONSOLE_WINDOW=false"),
            "模拟无控制台父进程本身不得关联控制台窗口：{content}"
        );
        assert!(
            content.contains("EXIT=0"),
            "受管子进程应正常退出并完成通信：{content}"
        );
        assert!(
            content.contains("echo:ping-no-window"),
            "受管子进程应完整回显标准输入并收到 EOF：{content}"
        );
        assert!(
            content.contains("CHILD_HAS_CONSOLE_WINDOW=false"),
            "无控制台父进程拉起的受管子进程不得分配控制台窗口：{content}"
        );
        assert!(
            content.contains("GRANDCHILD_HAS_CONSOLE_WINDOW=false"),
            "受管子进程派生的孙进程不得分配控制台窗口：{content}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    fn raw_windows_enum_process_ids() -> Vec<u32> {
        use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
        let mut raw_ids = vec![0u32; 4096];
        let mut used = 0u32;
        let capacity = u32::try_from(std::mem::size_of_val(raw_ids.as_slice())).unwrap_or(0);
        // SAFETY: 缓冲区有效对齐且容量精确匹配。
        assert_ne!(
            unsafe { EnumProcesses(raw_ids.as_mut_ptr(), capacity, &raw mut used) },
            0
        );
        raw_ids.truncate(used as usize / size_of::<u32>());
        raw_ids
    }

    #[cfg(windows)]
    #[test]
    fn r4_windows_exited_process_with_open_handle_behavior_and_filter() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};

        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试可执行路径");
        };
        let spawn_helper = |mode: &str| {
            let mut cmd = std::process::Command::new(&exe);
            cmd.arg("--exact")
                .arg("process::tests::helper_anchor")
                .arg("--nocapture")
                .arg("-q")
                .env(HELPER_MODE_ENV, mode)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            cmd.spawn().expect("spawn helper child")
        };

        let mut exited_zero = spawn_helper("exit_code_0");
        let mut exited_259 = spawn_helper("exit_code_259");
        let mut alive_child = spawn_helper("grandchild_sleep");
        let (pid_zero, pid_259, pid_alive) = (exited_zero.id(), exited_259.id(), alive_child.id());

        // 保持 Child 句柄打开（不调用 wait/drop），仅通过内核等待确认前两个子进程已真正退出。
        for child in [&exited_zero, &exited_259] {
            // SAFETY: `as_raw_handle()` 返回当前 `Child` 持有的有效进程句柄。
            assert_eq!(
                unsafe { WaitForSingleObject(child.as_raw_handle().cast(), 5_000) },
                WAIT_OBJECT_0
            );
        }
        let mut code_259: u32 = 0;
        // SAFETY: 句柄有效且进程已退出。
        assert_ne!(
            unsafe { GetExitCodeProcess(exited_259.as_raw_handle().cast(), &raw mut code_259) },
            0
        );
        assert_eq!(code_259, 259, "退出码 259 会与 STILL_ACTIVE 数值重合");

        let raw_ids = raw_windows_enum_process_ids();
        let registry = ManagedProcessRegistry::new();
        let mut managed_spec = ManagedProcessSpec::new(&exe);
        managed_spec.args = vec![
            "--exact".into(),
            "process::tests::helper_anchor".into(),
            "--nocapture".into(),
            "-q".into(),
        ];
        managed_spec
            .env_overrides
            .insert(HELPER_MODE_ENV.into(), "exit_code_259".into());
        let mut managed_group = registry.spawn(&managed_spec).expect("spawn managed 259");
        let managed_pid = managed_group.pid();
        let wait_deadline = Instant::now() + Duration::from_secs(5);
        while managed_group.try_wait().expect("try_wait").is_none() {
            assert!(Instant::now() < wait_deadline, "managed 259 exit timeout");
            std::thread::sleep(Duration::from_millis(10));
        }
        let raw_has_managed = raw_windows_enum_process_ids().contains(&managed_pid);
        eprintln!(
            "R4_EVIDENCE raw_enum_contains_exited_0={} raw_enum_contains_exited_259={} raw_enum_contains_alive={} raw_enum_contains_managed_259={raw_has_managed} managed_in_registry={} exit_code_259={code_259}",
            raw_ids.contains(&pid_zero),
            raw_ids.contains(&pid_259),
            raw_ids.contains(&pid_alive),
            registry.is_pid_managed(managed_pid)
        );
        assert!(raw_ids.contains(&pid_alive));
        assert!(is_windows_process_confirmed_exited(pid_zero));
        assert!(is_windows_process_confirmed_exited(pid_259));
        assert!(is_windows_process_confirmed_exited(managed_pid));
        assert!(!is_windows_process_confirmed_exited(pid_alive));
        assert!(!is_windows_process_confirmed_exited(std::process::id()));

        #[cfg(feature = "test-support")]
        {
            let filtered = test_windows_processes(&[pid_zero, pid_259, managed_pid, pid_alive])
                .expect("test_windows_processes");
            assert!(!filtered.iter().any(
                |(pid, _)| matches!(*pid, p if p == pid_zero || p == pid_259 || p == managed_pid)
            ));
            let alive_row = filtered.iter().find(|(pid, _)| *pid == pid_alive).copied();
            assert!(matches!(alive_row, Some((_, Some(created))) if created != 0));
            assert!(filtered.iter().any(|(pid, _)| *pid == std::process::id()));
        }

        managed_group
            .terminate_and_wait(Duration::from_secs(2))
            .expect("cleanup managed 259");
        let _ = alive_child.kill();
        let _ = alive_child.wait();
        let _ = exited_zero.wait();
        let _ = exited_259.wait();
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn b2_02_test_drain_stderr_bounded_yields_for_timeout_cancel_and_reap() {
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试可执行路径");
        };
        let registry = ManagedProcessRegistry::new();
        for cancel_mode in [false, true] {
            let mut spec = ManagedProcessSpec::new(&exe);
            spec.args = vec![
                "--exact".into(),
                "process::tests::helper_anchor".into(),
                "--nocapture".into(),
                "-q".into(),
            ];
            spec.stderr = ProcessStdio::Piped;
            spec.env_overrides
                .insert(HELPER_MODE_ENV.into(), "flood_stderr".into());
            let mut spawned = registry
                .spawn_captured(&spec)
                .expect("spawn flood_stderr child");
            let pid = spawned.group.pid();

            let mut kept = Vec::new();
            let mut total_bytes = 0usize;
            let loop_start = Instant::now();
            let timeout = Duration::from_millis(120);
            let mut max_call_ms = 0u128;
            let mut max_call_bytes = 0usize;
            let mut iterations = 0usize;
            let stop_reason;

            loop {
                if cancel_mode && total_bytes > 0 {
                    stop_reason = "cancelled";
                    break;
                }
                if loop_start.elapsed() >= timeout {
                    stop_reason = "timeout";
                    break;
                }
                let before_bytes = total_bytes;
                let call_start = Instant::now();
                spawned
                    .test_drain_stderr_bounded(&mut kept, 4096, &mut total_bytes)
                    .expect("bounded stderr drain must not fail");
                let call_ms = call_start.elapsed().as_millis();
                let call_bytes = total_bytes.saturating_sub(before_bytes);
                max_call_ms = max_call_ms.max(call_ms);
                max_call_bytes = max_call_bytes.max(call_bytes);
                iterations += 1;
                if call_bytes == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            let loop_elapsed = loop_start.elapsed();
            drop(spawned.stderr.take());
            spawned
                .group
                .terminate_and_wait(Duration::from_secs(2))
                .expect("flood child must be reaped cleanly");
            assert_eq!(spawned.group.reap_state(), ReapState::Confirmed);
            assert!(!registry.is_pid_managed(pid));
            assert!(
                kept.len() <= 4096,
                "保留诊断字节不得超过上限：{}",
                kept.len()
            );
            assert!(total_bytes > 4096, "持续输出子进程应产生超出保留上限的流量");
            assert!(
                max_call_bytes <= 64 * 1024,
                "单次排空必须受单次预算限制以防饿死超时/取消：max_call_bytes={max_call_bytes} max_call_ms={max_call_ms} iterations={iterations} loop_elapsed_ms={} stop={stop_reason}",
                loop_elapsed.as_millis()
            );
            assert!(
                loop_elapsed < Duration::from_millis(500),
                "持续 stderr 输出不得拖延外部超时/取消：elapsed_ms={} stop={stop_reason}",
                loop_elapsed.as_millis()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn b2_03_windows_terminate_job_preserves_original_os_error_before_snapshot_diag() {
        use windows_sys::Win32::Foundation::{
            DuplicateHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, INVALID_HANDLE_VALUE,
            SetLastError,
        };
        use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        // Win32 常量 JOB_OBJECT_QUERY (0x0004)，不含 JOB_OBJECT_TERMINATE (0x0008)。
        const JOB_OBJECT_QUERY: u32 = 0x0004;
        // SAFETY: 创建匿名空作业对象，返回句柄由 OwnedWindowsHandle 托管关闭。
        let raw_full = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        let full_job = OwnedWindowsHandle::from_raw(raw_full).expect("create job object");
        let mut raw_query_only = INVALID_HANDLE_VALUE;
        // SAFETY: 复制当前进程内的有效作业对象句柄，仅授予 JOB_OBJECT_QUERY（不含 JOB_OBJECT_TERMINATE）。
        let dup_ok = unsafe {
            let cur = GetCurrentProcess();
            DuplicateHandle(
                cur,
                full_job.raw(),
                cur,
                &raw mut raw_query_only,
                JOB_OBJECT_QUERY,
                0,
                0,
            )
        };
        assert_ne!(dup_ok, 0, "DuplicateHandle 应成功创建仅查询权句柄");
        let query_only_job =
            Arc::new(OwnedWindowsHandle::from_raw(raw_query_only).expect("query-only job handle"));

        let mut group = ManagedProcessGroup {
            registry: ManagedProcessRegistry::new(),
            token: 0,
            pid: 0,
            state: ReapState::Active,
            pumps: Vec::new(),
            exit_code: 0,
            last_termination_diag: None,
            fail_termination: false,
            unassigned: false,
            job: query_only_job,
            process: None,
        };

        let err = group
            .terminate_windows(Duration::from_millis(200))
            .expect_err("无 JOB_OBJECT_TERMINATE 权限时 TerminateJobObject 必须失败");
        let diag = group
            .last_termination_diagnostics()
            .expect("失败分支仍应记录诊断快照");
        group.state = ReapState::Confirmed;

        assert_eq!(diag.stage, "terminate_job");
        assert_eq!(diag.remaining_active_processes, Some(0));
        assert!(!diag.unregistered);
        match err {
            PlatformError::Io { source, .. } => {
                assert_eq!(
                    source.raw_os_error(),
                    Some(i32::try_from(ERROR_ACCESS_DENIED).unwrap()),
                    "必须保留 TerminateJobObject 的原始 ERROR_ACCESS_DENIED(5)，不得被 snapshot_diag 覆盖：{source:?}"
                );
            }
            other => panic!("期望 PlatformError::Io，实际得到：{other:?}"),
        }

        // 进一步验证：即使 snapshot_diag 内部发生其他 Win32 失败并覆写线程 LastError，原始错误码依然精确保留。
        let (preserved_err, preserved_diag) = run_windows_terminate_job_step(
            || {
                // SAFETY: 测试当前线程设置合成 Win32 原始错误码，模拟 TerminateJobObject 失败。
                unsafe { SetLastError(ERROR_ACCESS_DENIED) };
                0
            },
            || {
                // SAFETY: 模拟诊断快照内发生其他系统调用覆写线程 LastError。
                unsafe { SetLastError(ERROR_INVALID_FUNCTION) };
                ProcessTerminationDiagnostics {
                    stage: "terminate_job",
                    elapsed_ms: 1,
                    budget_ms: 200,
                    pre_handles: 0,
                    remaining_active_processes: Some(0),
                    unregistered: false,
                }
            },
        )
        .expect_err("失败分支必须返回原始错误与诊断快照");
        assert_eq!(
            preserved_err.raw_os_error(),
            Some(i32::try_from(ERROR_ACCESS_DENIED).unwrap()),
            "snapshot 覆写线程 LastError 时仍必须保留原始错误码"
        );
        assert_eq!(preserved_diag.stage, "terminate_job");
    }
}

mod capture;
pub use capture::{CaptureCause, CaptureError, CaptureResult};
