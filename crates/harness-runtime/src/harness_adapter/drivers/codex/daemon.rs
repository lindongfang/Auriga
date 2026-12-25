//! 节点级唯一共享 `codex app-server --stdio` 守护进程管理与 `HarnessDriverBackend` 实现。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::Duration;

use crate::model::{
    BoxFuture, ExternalPreviewResult, ExternalSessionEntry, ExternalSessionPage,
    HarnessInitialSessionConfig, HarnessLaunchSpec, HarnessStreamEvent, OpenedHarnessSession,
    StartedHarnessSession,
};
use crate::model::{DriverError as DriverFault, HarnessCapabilities};
use auriga_harness_protocol::{
    CodexAppServerConnection, CodexAppServerLaunchConfig, CodexApprovalDecision,
    CodexMultiplexClient, CodexMultiplexConfig, DriverError as ProtocolError, ModelListParams,
    ThreadArchiveParams, ThreadDeleteParams, ThreadForkParams, ThreadListParams, ThreadReadParams,
    ThreadResumeParams, ThreadRevertParams, ThreadStartParams, connect_codex_app_server,
    connect_codex_multiplex_client,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessSpec;
#[cfg(test)]
use tokio::sync::oneshot;
use tokio::sync::{Notify, OnceCell, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
use crate::harness_adapter::BlobPromptBudget;
use crate::harness_adapter::descriptor::HarnessDescriptor;
use crate::harness_adapter::kernel::probe_cache::{
    CapabilityProbeCache, DEFAULT_PROBE_FAILURE_COOLDOWN, ProbeOutcome,
};
use crate::harness_adapter::spi::{DriverRuntimeConfig, HarnessDriverBackend};
#[cfg(test)]
use crate::harness_adapter::topology::shared_server::MAX_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT as MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT;
use crate::harness_adapter::topology::shared_server::{
    DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT, SharedServerDaemon,
    normalize_shared_daemon_idle_sleep_timeout, parse_shared_daemon_idle_sleep_timeout_env,
};
use crate::harness_adapter::{
    AliasedDescriptor, DriverTrack, HarnessRegistryConfig, NativeLifecycle,
};
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::logging::redact_sensitive_text;

use super::CODEX_NATIVE_SESSION_PREFIX;
use super::approvals::{build_codex_thread_route_config, map_codex_driver_error};
use super::config_toml::{
    CodexDiscoveredModels, CodexLocalConfigDefaults, codex_permission_modes,
    extract_codex_models_from_list, extract_observed_sandbox_mode, lookup_env_value,
    merge_codex_models, normalize_initial_session_config, read_codex_local_config_defaults,
    resolve_codex_config_toml_path,
};
use super::descriptor::CodexDescriptor;
use super::preview::collect_codex_thread_preview;
use super::session::{NativeThreadRoute, wrap_opened_codex_session};

// 复用连接断开时，下一次建立必须拥有独立的根登记、交互等待和上行通道。
struct RouteAttempt {
    root: Arc<OnceLock<NativeThreadRoute>>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
}

impl RouteAttempt {
    fn new() -> Self {
        let (events_tx, events_rx) = mpsc::channel(256);
        Self {
            root: Arc::new(OnceLock::new()),
            events_tx,
            events_rx,
        }
    }

    fn established(&self, id: &str) -> Result<NativeThreadRoute, DriverFault> {
        self.root
            .get()
            .filter(|route| route.raw_root_id == id)
            .cloned()
            .ok_or(DriverFault::InternalUnavailable)
    }
}

pub(crate) const DEFAULT_CODEX_PERMISSION_MODE: &str = "workspace-write";
pub(crate) const DEFAULT_UNSUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(3);
pub(crate) const MODEL_DISCOVERY_FAILURE_COOLDOWN: Duration = DEFAULT_PROBE_FAILURE_COOLDOWN;
/// `SharedCodexDaemon` 全路由空置自动休眠默认阈值（30 分钟）。
pub(crate) const DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT: Duration =
    DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT;
/// 环境变量：全路由空置自动休眠秒数（`"0"` 关闭，缺失/非法安全回退默认）。
pub(crate) const ENV_CODEX_DAEMON_IDLE_SLEEP_SECS: &str = "AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS";

/// 归一化空置休眠阈值：`None` 与零时长表示关闭自动休眠，正值钳制至安全上界。
pub(crate) fn normalize_codex_idle_sleep_timeout(timeout: Option<Duration>) -> Option<Duration> {
    normalize_shared_daemon_idle_sleep_timeout(timeout)
}

/// 从环境变量字符串解析空置休眠阈值（缺失/空白/非法值安全回退默认 1800s，`"0"` 关闭）。
pub(crate) fn parse_codex_idle_sleep_timeout_env(raw: Option<&str>) -> Option<Duration> {
    parse_shared_daemon_idle_sleep_timeout_env(raw)
}

use auriga_platform::fs::controlled::{Directory, Exclusive};
/// 幂等构造携带 `codex-thread:` 前缀的 Codex 原生会话 ID。
#[must_use]
pub fn encode_codex_native_id(raw_thread_id: &str) -> String {
    let trimmed = raw_thread_id.trim();
    if trimmed.starts_with(CODEX_NATIVE_SESSION_PREFIX) {
        trimmed.to_owned()
    } else {
        format!("{CODEX_NATIVE_SESSION_PREFIX}{trimmed}")
    }
}

/// 幂等剥离 `codex-thread:` 前缀还原底层 `threadId`。
#[must_use]
pub fn decode_codex_native_id(native_session_id: &str) -> &str {
    let trimmed = native_session_id.trim();
    trimmed
        .strip_prefix(CODEX_NATIVE_SESSION_PREFIX)
        .unwrap_or(trimmed)
}

fn resolve_config_toml_path_for_spec(
    commands: &HarnessRegistryConfig,
    harness_id: &str,
    env_snap: &LoginEnvSnapshot,
    home_env_key: &str,
    rel_dir: &str,
) -> Option<PathBuf> {
    if let Some(spec) = commands.get(harness_id)
        && let Some(custom_home) = lookup_env_value(&spec.env_overrides, home_env_key)
    {
        return Some(PathBuf::from(custom_home).join("config.toml"));
    }
    let env_map = env_snap.as_env_map();
    if let Some(custom_home) = lookup_env_value(env_map, home_env_key) {
        return Some(PathBuf::from(custom_home).join("config.toml"));
    }
    #[cfg(windows)]
    let home =
        lookup_env_value(env_map, "USERPROFILE").or_else(|| lookup_env_value(env_map, "HOME"));
    #[cfg(not(windows))]
    let home = lookup_env_value(env_map, "HOME");
    home.map(|dir| PathBuf::from(dir).join(rel_dir).join("config.toml"))
}

/// 依据登录环境与显式注册表静态解析可执行的 Codex 原生启动配置（按动态 `harness_id` 查表与探测，Windows 优先解析 `.exe`）。
#[must_use]
pub fn resolve_codex_native_command(
    commands: &HarnessRegistryConfig,
    harness_id: &str,
    login_env: &LoginEnvSnapshot,
) -> Option<crate::harness_adapter::HarnessCommandSpec> {
    let trimmed = harness_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == CodexDescriptor.harness_id() {
        CodexDescriptor
            .detect_command(commands, login_env)
            .ok()
            .flatten()
    } else {
        AliasedDescriptor::new(&CodexDescriptor, trimmed)
            .detect_command(commands, login_env)
            .ok()
            .flatten()
    }
}

/// 依据 `staging_base` 解析守护进程中立空目录 `<data_dir>/runtime/codex-empty-cwd`（含相对路径兜底）。
pub(crate) fn resolve_neutral_empty_cwd(staging_base: Option<&Path>) -> Option<PathBuf> {
    let blobs = staging_base?;
    let abs_blobs = if blobs.is_absolute() {
        blobs.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(blobs)
    };
    let data_dir = abs_blobs;
    Some(data_dir.join("runtime").join("codex-empty-cwd"))
}

pub(crate) struct InFlightOpGate {
    ops: AtomicUsize,
    activity_epoch: AtomicU64,
    notify: Notify,
}

impl InFlightOpGate {
    fn new() -> Self {
        Self {
            ops: AtomicUsize::new(0),
            activity_epoch: AtomicU64::new(0),
            notify: Notify::new(),
        }
    }

    fn count(&self) -> usize {
        self.ops.load(Ordering::Acquire)
    }

    fn activity_epoch(&self) -> u64 {
        self.activity_epoch.load(Ordering::Acquire)
    }

    fn acquire_lease(self: &Arc<Self>) -> DaemonOpLease {
        self.ops.fetch_add(1, Ordering::AcqRel);
        self.activity_epoch.fetch_add(1, Ordering::AcqRel);
        self.notify.notify_waiters();
        DaemonOpLease {
            gate: Arc::clone(self),
        }
    }

    fn notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.notify.notified()
    }
}

pub(crate) struct SharedDaemonInstance {
    id: u64,
    command_generation: u64,
    pub(crate) client: CodexMultiplexClient,
    op_gate: Arc<InFlightOpGate>,
    draining_cancel: CancellationToken,
    idle_watcher_spawned: AtomicBool,
    draining: AtomicBool,
    retired: AtomicBool,
    shutdown_started: AtomicBool,
    shutdown_once: OnceCell<()>,
}

impl SharedDaemonInstance {
    fn new(id: u64, command_generation: u64, client: CodexMultiplexClient) -> Self {
        Self {
            id,
            command_generation,
            client,
            op_gate: Arc::new(InFlightOpGate::new()),
            draining_cancel: CancellationToken::new(),
            idle_watcher_spawned: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            retired: AtomicBool::new(false),
            shutdown_started: AtomicBool::new(false),
            shutdown_once: OnceCell::new(),
        }
    }

    fn is_reusable_for(&self, expected_generation: u64) -> bool {
        self.command_generation == expected_generation
            && !self.retired.load(Ordering::Acquire)
            && !self.draining.load(Ordering::Acquire)
            && !self.shutdown_started.load(Ordering::Acquire)
    }

    pub(crate) fn is_shutdown_started(&self) -> bool {
        self.shutdown_started.load(Ordering::Acquire)
    }

    fn in_flight_ops(&self) -> usize {
        self.op_gate.count()
    }

    async fn shutdown_once(&self) {
        self.shutdown_started.store(true, Ordering::Release);
        let () = self
            .shutdown_once
            .get_or_init(|| async {
                let _ = self.client.shutdown().await;
            })
            .await;
    }
}

/// 保护在途操作与 `unregister() -> thread/unsubscribe()` 窗口不被 `Draining` 提前强杀的 RAII 租约。
pub(crate) struct DaemonOpLease {
    gate: Arc<InFlightOpGate>,
}

impl DaemonOpLease {
    /// 对给定实例原子递增在途操作计数并构造租约（必须优先于或替代空窗口操作获取）。
    pub(crate) fn acquire_existing(instance: &Arc<SharedDaemonInstance>) -> Self {
        instance.op_gate.acquire_lease()
    }
}

impl Drop for DaemonOpLease {
    fn drop(&mut self) {
        let prev = self.gate.ops.fetch_sub(1, Ordering::AcqRel);
        if prev <= 1 {
            self.gate.notify.notify_waiters();
        }
    }
}

pub(crate) struct ConnectingFlight {
    generation: u64,
    cancel: CancellationToken,
    done_tx: watch::Sender<Option<Result<(), DriverFault>>>,
}

pub(crate) struct ConnectFlightGuard {
    daemon: Arc<SharedCodexDaemon>,
    flight: Arc<ConnectingFlight>,
    armed: bool,
}

impl ConnectFlightGuard {
    fn new(daemon: Arc<SharedCodexDaemon>, flight: Arc<ConnectingFlight>) -> Self {
        Self {
            daemon,
            flight,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ConnectFlightGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut guard) = self.daemon.inner.lock()
            && guard
                .connecting
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &self.flight))
        {
            guard.connecting = None;
        }
        let _ = self
            .flight
            .done_tx
            .send(Some(Err(DriverFault::InternalUnavailable)));
    }
}

pub(crate) struct DaemonInner {
    active: Option<Arc<SharedDaemonInstance>>,
    connecting: Option<Arc<ConnectingFlight>>,
    draining: HashMap<u64, Arc<SharedDaemonInstance>>,
    command_generation: u64,
    idle_sleep_timeout: Option<Duration>,
    shutting_down: bool,
    next_instance_id: u64,
}

impl DaemonInner {
    fn new() -> Self {
        Self {
            active: None,
            connecting: None,
            draining: HashMap::new(),
            command_generation: 0,
            idle_sleep_timeout: Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT),
            shutting_down: false,
            next_instance_id: 1,
        }
    }
}

pub(crate) enum AcquireStep {
    Reused(Arc<SharedDaemonInstance>, DaemonOpLease),
    Wait(
        Arc<ConnectingFlight>,
        watch::Receiver<Option<Result<(), DriverFault>>>,
    ),
    BecomeLeader(Arc<ConnectingFlight>, u64),
}

pub(crate) struct SharedCodexDaemon {
    inner: Mutex<DaemonInner>,
    drain_tasks: Mutex<Vec<JoinHandle<()>>>,
    pub(crate) idle_config_notify: Arc<Notify>,
    pub(crate) shutdown_cancel: CancellationToken,
    fallback_empty_cwd: OnceLock<Exclusive>,
}

impl Drop for SharedCodexDaemon {
    fn drop(&mut self) {
        self.cancel_now();
        // 必须先取出并销毁全部活跃与 Draining 实例以强杀进程树、释放 Windows 目录句柄，再清理后备目录。
        let instances = self.take_all_instances_for_drop();
        drop(instances);
        if let Some(dir) = self.fallback_empty_cwd.get() {
            let _ = dir.remove_empty();
        }
    }
}

impl SharedCodexDaemon {
    fn new() -> Self {
        Self {
            inner: Mutex::new(DaemonInner::new()),
            drain_tasks: Mutex::new(Vec::new()),
            idle_config_notify: Arc::new(Notify::new()),
            shutdown_cancel: CancellationToken::new(),
            fallback_empty_cwd: OnceLock::new(),
        }
    }

    fn idle_sleep_timeout(&self) -> Option<Duration> {
        self.inner.lock().ok().and_then(|g| g.idle_sleep_timeout)
    }

    fn set_idle_sleep_timeout(self: &Arc<Self>, timeout: Option<Duration>) {
        let normalized = normalize_codex_idle_sleep_timeout(timeout);
        let active_to_watch = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.idle_sleep_timeout = normalized;
            if normalized.is_some() {
                guard.active.as_ref().map(Arc::clone)
            } else {
                None
            }
        };
        if let Some(active) = active_to_watch {
            self.ensure_idle_sleep_watcher(active);
        }
        self.idle_config_notify.notify_waiters();
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutdown_cancel.is_cancelled() || self.inner.lock().map_or(true, |g| g.shutting_down)
    }

    fn cancel_now(&self) {
        self.shutdown_cancel.cancel();
        if let Ok(mut guard) = self.inner.lock() {
            guard.shutting_down = true;
            if let Some(ref active) = guard.active {
                active.draining_cancel.cancel();
            }
            for inst in guard.draining.values() {
                inst.draining_cancel.cancel();
            }
            if let Some(flight) = guard.connecting.take() {
                flight.cancel.cancel();
                let _ = flight
                    .done_tx
                    .send(Some(Err(DriverFault::InternalUnavailable)));
            }
        }
    }

    fn take_all_instances_for_drop(&self) -> Vec<Arc<SharedDaemonInstance>> {
        let mut all = Vec::new();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(active) = guard.active.take() {
                active.draining_cancel.cancel();
                active.shutdown_started.store(true, Ordering::Release);
                all.push(active);
            }
            for (_, inst) in guard.draining.drain() {
                inst.draining_cancel.cancel();
                inst.shutdown_started.store(true, Ordering::Release);
                all.push(inst);
            }
        }
        all
    }

    async fn resolve_or_create_empty_cwd(
        &self,
        staging_base: Option<&Path>,
    ) -> Result<Arc<Directory>, DriverFault> {
        let preferred = resolve_neutral_empty_cwd(staging_base);
        let base = preferred
            .as_deref()
            .and_then(Path::parent)
            .and_then(Path::parent);
        super::super::prepare_neutral_cwd(base, "codex-empty-cwd", &self.fallback_empty_cwd).await
    }

    fn record_drain_task(&self, handle: JoinHandle<()>) {
        if let Ok(mut guard) = self.drain_tasks.lock() {
            guard.retain(|h| !h.is_finished());
            guard.push(handle);
        }
    }

    fn spawn_drain_task(self: &Arc<Self>, instance: Arc<SharedDaemonInstance>) {
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            let weak = Arc::downgrade(self);
            let handle = rt.spawn(drain_instance(weak, instance));
            self.record_drain_task(handle);
        }
    }

    fn ensure_idle_sleep_watcher(self: &Arc<Self>, instance: Arc<SharedDaemonInstance>) {
        if self.shutdown_cancel.is_cancelled()
            || instance.draining_cancel.is_cancelled()
            || instance.draining.load(Ordering::Acquire)
            || instance.retired.load(Ordering::Acquire)
            || instance.is_shutdown_started()
        {
            return;
        }
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if !instance.idle_watcher_spawned.swap(true, Ordering::AcqRel) {
            let weak = Arc::downgrade(self);
            let handle = rt.spawn(watch_active_idle_sleep(weak, instance));
            self.record_drain_task(handle);
        }
    }

    /// 若实例仍处于纯净全空置状态（`active_route_count == 0 && in_flight_ops == 0` 且活动纪元未变），
    /// 则在互斥锁内将其原子切出至 `draining` 并启动排空回收。返回 `true` 表示监督任务应退出。
    fn try_sleep_idle_active_instance(
        self: &Arc<Self>,
        instance: &Arc<SharedDaemonInstance>,
        expected_epoch: u64,
    ) -> bool {
        let moved = {
            let Ok(mut guard) = self.inner.lock() else {
                return true;
            };
            if guard.shutting_down {
                return true;
            }
            if guard
                .active
                .as_ref()
                .is_none_or(|cur| cur.id != instance.id)
            {
                return true;
            }
            if guard.idle_sleep_timeout.is_none() {
                return false;
            }
            if instance.client.active_route_count() != 0
                || instance.in_flight_ops() != 0
                || instance.op_gate.activity_epoch() != expected_epoch
            {
                return false;
            }
            let Some(inst) = guard.active.take() else {
                return true;
            };
            Self::move_to_draining_locked(&mut guard, Arc::clone(&inst)).then_some(inst)
        };
        if let Some(inst) = moved {
            self.spawn_drain_task(inst);
        }
        true
    }

    fn move_to_draining_locked(
        guard: &mut DaemonInner,
        instance: Arc<SharedDaemonInstance>,
    ) -> bool {
        instance.draining.store(true, Ordering::Release);
        instance.draining_cancel.cancel();
        let id = instance.id;
        if guard.draining.contains_key(&id) {
            return false;
        }
        guard.draining.insert(id, instance);
        true
    }

    fn bump_codex_generation(self: &Arc<Self>) {
        let moved_active = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.command_generation = guard.command_generation.wrapping_add(1);
            if let Some(flight) = guard.connecting.take() {
                flight.cancel.cancel();
                let _ = flight
                    .done_tx
                    .send(Some(Err(DriverFault::InternalUnavailable)));
            }
            if let Some(active) = guard.active.take() {
                let inserted = Self::move_to_draining_locked(&mut guard, Arc::clone(&active));
                inserted.then_some(active)
            } else {
                None
            }
        };
        if let Some(old_active) = moved_active {
            self.spawn_drain_task(old_active);
        }
    }

    /// 将指定实例标记为 `Draining`（若仍为 `active` 则切出并启动排空任务）。
    fn mark_instance_draining(self: &Arc<Self>, instance: &Arc<SharedDaemonInstance>) {
        let moved = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            instance.draining.store(true, Ordering::Release);
            if guard
                .active
                .as_ref()
                .is_some_and(|cur| cur.id == instance.id)
            {
                let taken = guard.active.take();
                if let Some(inst) = taken {
                    Self::move_to_draining_locked(&mut guard, Arc::clone(&inst)).then_some(inst)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(inst) = moved {
            self.spawn_drain_task(inst);
        }
    }

    /// 标记崩溃/失活实例退役：从 `active` 摘除并移入 `draining` 排空回收，绝不跳过 `shutdown_once()`。
    pub(crate) fn retire_dead_instance(self: &Arc<Self>, instance: &Arc<SharedDaemonInstance>) {
        instance.retired.store(true, Ordering::Release);
        self.mark_instance_draining(instance);
    }

    fn remove_drained_instance(&self, instance_id: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.draining.remove(&instance_id);
        }
    }

    fn next_acquire_step(&self) -> Result<AcquireStep, DriverFault> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| DriverFault::InternalUnavailable)?;
        if guard.shutting_down {
            return Err(DriverFault::InternalUnavailable);
        }
        let current_gen = guard.command_generation;
        if let Some(ref active) = guard.active
            && active.is_reusable_for(current_gen)
        {
            let lease = DaemonOpLease::acquire_existing(active);
            return Ok(AcquireStep::Reused(Arc::clone(active), lease));
        }
        if let Some(ref flight) = guard.connecting
            && flight.generation == current_gen
            && !flight.cancel.is_cancelled()
        {
            let rx = flight.done_tx.subscribe();
            return Ok(AcquireStep::Wait(Arc::clone(flight), rx));
        }
        let (done_tx, _) = watch::channel(None);
        let flight = Arc::new(ConnectingFlight {
            generation: current_gen,
            cancel: self.shutdown_cancel.child_token(),
            done_tx,
        });
        guard.connecting = Some(Arc::clone(&flight));
        Ok(AcquireStep::BecomeLeader(flight, current_gen))
    }

    async fn wait_connecting_flight(
        &self,
        runtime: &DriverRuntimeConfig,
        flight: &ConnectingFlight,
        rx: &mut watch::Receiver<Option<Result<(), DriverFault>>>,
    ) -> Result<(), DriverFault> {
        let wait_res = tokio::select! {
            biased;
            () = self.shutdown_cancel.cancelled() => Err(DriverFault::InternalUnavailable),
            () = runtime.shutdown_token.cancelled() => Err(DriverFault::InternalUnavailable),
            () = flight.cancel.cancelled() => Ok(None),
            changed = rx.wait_for(Option::is_some) => match changed {
                Ok(v) => Ok(*v),
                Err(_) => Err(DriverFault::InternalUnavailable),
            }
        }?;
        match wait_res {
            Some(Ok(())) | None => Ok(()),
            Some(Err(err)) => Err(err),
        }
    }

    async fn connect_as_leader<F, Fut>(
        self: &Arc<Self>,
        runtime: &DriverRuntimeConfig,
        flight: Arc<ConnectingFlight>,
        leader_gen: u64,
        build_cfg: &F,
    ) -> Result<Option<(Arc<SharedDaemonInstance>, DaemonOpLease)>, DriverFault>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<CodexMultiplexConfig, DriverFault>>,
    {
        let mut guard_drop = ConnectFlightGuard::new(Arc::clone(self), Arc::clone(&flight));
        let connect_res = tokio::select! {
            biased;
            () = self.shutdown_cancel.cancelled() => Err(DriverFault::InternalUnavailable),
            () = runtime.shutdown_token.cancelled() => Err(DriverFault::InternalUnavailable),
            () = flight.cancel.cancelled() => Err(DriverFault::InternalUnavailable),
            res = async {
                let cfg = build_cfg().await?;
                connect_codex_multiplex_client(Arc::clone(&runtime.registry), cfg)
                    .await
                    .map_err(|err| map_codex_driver_error(&err))
            } => res,
        };

        let client = match connect_res {
            Ok(c) => c,
            Err(err) => {
                if let Ok(mut guard) = self.inner.lock()
                    && guard
                        .connecting
                        .as_ref()
                        .is_some_and(|cur| Arc::ptr_eq(cur, &flight))
                {
                    guard.connecting = None;
                }
                guard_drop.disarm();
                let stale_or_cancelled = flight.cancel.is_cancelled()
                    && !self.shutdown_cancel.is_cancelled()
                    && !runtime.shutdown_token.is_cancelled();
                if stale_or_cancelled {
                    let _ = flight.done_tx.send(Some(Ok(())));
                    return Ok(None);
                }
                let _ = flight.done_tx.send(Some(Err(err)));
                return Err(err);
            }
        };

        let (commit, idle_sleep_enabled) = {
            let Ok(mut guard) = self.inner.lock() else {
                let _ = client.shutdown().await;
                return Err(DriverFault::InternalUnavailable);
            };
            if guard
                .connecting
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &flight))
            {
                guard.connecting = None;
            }
            let enabled = guard.idle_sleep_timeout.is_some();
            let res = if guard.shutting_down {
                Err((true, client))
            } else if guard.command_generation != leader_gen {
                Err((false, client))
            } else {
                let inst_id = guard.next_instance_id;
                guard.next_instance_id = guard.next_instance_id.wrapping_add(1);
                let instance = Arc::new(SharedDaemonInstance::new(inst_id, leader_gen, client));
                let lease = DaemonOpLease::acquire_existing(&instance);
                guard.active = Some(Arc::clone(&instance));
                Ok((instance, lease))
            };
            (res, enabled)
        };

        guard_drop.disarm();
        match commit {
            Ok((instance, lease)) => {
                if idle_sleep_enabled {
                    self.ensure_idle_sleep_watcher(Arc::clone(&instance));
                }
                let _ = flight.done_tx.send(Some(Ok(())));
                Ok(Some((instance, lease)))
            }
            Err((is_shutting_down, stale_client)) => {
                let _ = stale_client.shutdown().await;
                if is_shutting_down {
                    let _ = flight
                        .done_tx
                        .send(Some(Err(DriverFault::InternalUnavailable)));
                    return Err(DriverFault::InternalUnavailable);
                }
                // 建连期间配置已切换至新代：通知并发等待者随自己重入下一代。
                let _ = flight.done_tx.send(Some(Ok(())));
                Ok(None)
            }
        }
    }

    async fn acquire_lease<F, Fut>(
        self: &Arc<Self>,
        runtime: &DriverRuntimeConfig,
        build_cfg: F,
    ) -> Result<(Arc<SharedDaemonInstance>, DaemonOpLease, bool), DriverFault>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<CodexMultiplexConfig, DriverFault>>,
    {
        loop {
            if self.shutdown_cancel.is_cancelled() || runtime.shutdown_token.is_cancelled() {
                return Err(DriverFault::InternalUnavailable);
            }

            match self.next_acquire_step()? {
                AcquireStep::Reused(inst, lease) => return Ok((inst, lease, true)),
                AcquireStep::Wait(flight, mut rx) => {
                    self.wait_connecting_flight(runtime, &flight, &mut rx)
                        .await?;
                }
                AcquireStep::BecomeLeader(flight, leader_gen) => {
                    if let Some((instance, lease)) = self
                        .connect_as_leader(runtime, flight, leader_gen, &build_cfg)
                        .await?
                    {
                        return Ok((instance, lease, false));
                    }
                }
            }
        }
    }

    async fn shutdown(&self) {
        self.cancel_now();
        let instances = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.shutting_down = true;
            let mut list = Vec::new();
            if let Some(active) = guard.active.take() {
                active.draining_cancel.cancel();
                list.push(active);
            }
            for (_, inst) in guard.draining.drain() {
                inst.draining_cancel.cancel();
                list.push(inst);
            }
            list
        };
        for inst in instances {
            inst.shutdown_once().await;
        }
        loop {
            let tasks = self
                .drain_tasks
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if tasks.is_empty() {
                break;
            }
            for handle in tasks {
                let _ = handle.await;
            }
        }
        if let Some(dir) = self.fallback_empty_cwd.get() {
            let _ = dir.remove_empty();
        }
    }
}

/// 跟踪共享守护连续全空置状态的起点与活动纪元，防止虚假唤醒重置休眠截止点。
#[derive(Default)]
struct IdleSleepDeadline {
    since: Option<(tokio::time::Instant, u64)>,
}

impl IdleSleepDeadline {
    fn clear(&mut self) {
        self.since = None;
    }

    fn deadline_for(
        &mut self,
        now: tokio::time::Instant,
        epoch: u64,
        sleep_dur: Duration,
    ) -> tokio::time::Instant {
        let started = match self.since {
            Some((started, idle_epoch)) if idle_epoch == epoch => started,
            _ => {
                self.since = Some((now, epoch));
                now
            }
        };
        started
            .checked_add(sleep_dur)
            .unwrap_or_else(|| now + sleep_dur)
    }
}

pub(crate) async fn watch_active_idle_sleep(
    weak_daemon: Weak<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
) {
    let mut route_rx = instance.client.subscribe_active_route_count();
    let mut idle_deadline = IdleSleepDeadline::default();
    loop {
        let Some(daemon) = weak_daemon.upgrade() else {
            return;
        };
        if daemon.shutdown_cancel.is_cancelled()
            || instance.draining_cancel.is_cancelled()
            || instance.draining.load(Ordering::Acquire)
            || instance.retired.load(Ordering::Acquire)
            || instance.is_shutdown_started()
        {
            return;
        }
        let shutdown_cancel = daemon.shutdown_cancel.clone();
        let draining_cancel = instance.draining_cancel.clone();
        let cfg_notify = Arc::clone(&daemon.idle_config_notify);
        let timeout = daemon.idle_sleep_timeout();

        // 先注册全部异步通知再读取状态快照，并在进入 .await 前释放 Arc<SharedCodexDaemon> 防止阻塞 Drop。
        let op_notified = instance.op_gate.notified();
        tokio::pin!(op_notified);
        op_notified.as_mut().enable();

        let cfg_notified = cfg_notify.notified();
        tokio::pin!(cfg_notified);
        cfg_notified.as_mut().enable();

        let route_count = *route_rx.borrow_and_update();
        let in_flight = instance.in_flight_ops();
        let epoch = instance.op_gate.activity_epoch();
        drop(daemon);

        let Some(sleep_dur) = timeout else {
            idle_deadline.clear();
            tokio::select! {
                biased;
                () = shutdown_cancel.cancelled() => return,
                () = draining_cancel.cancelled() => return,
                () = &mut cfg_notified => {}
            }
            continue;
        };

        if route_count > 0 || in_flight > 0 {
            idle_deadline.clear();
            tokio::select! {
                biased;
                () = shutdown_cancel.cancelled() => return,
                () = draining_cancel.cancelled() => return,
                res = route_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                () = &mut op_notified => {}
                () = &mut cfg_notified => {}
            }
            continue;
        }

        let deadline = idle_deadline.deadline_for(tokio::time::Instant::now(), epoch, sleep_dur);
        let sleep = tokio::time::sleep_until(deadline);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            () = shutdown_cancel.cancelled() => return,
            () = draining_cancel.cancelled() => return,
            res = route_rx.changed() => {
                if res.is_err() {
                    return;
                }
            }
            () = &mut op_notified => {}
            () = &mut cfg_notified => {}
            () = &mut sleep => {
                let Some(daemon) = weak_daemon.upgrade() else {
                    return;
                };
                if daemon.try_sleep_idle_active_instance(&instance, epoch) {
                    return;
                }
            }
        }
    }
}

pub(crate) async fn drain_instance(
    weak_daemon: Weak<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
) {
    let mut route_rx = instance.client.subscribe_active_route_count();
    loop {
        let Some(daemon) = weak_daemon.upgrade() else {
            instance.shutdown_once().await;
            return;
        };
        let cancel = daemon.shutdown_cancel.clone();
        // 先注册 Notify 与刷新 watch 版本，再读取原子计数，防止最后租约释放造成丢唤醒。
        let notified = instance.op_gate.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let _ = route_rx.borrow_and_update();

        let route_count = instance.client.active_route_count();
        let in_flight = instance.in_flight_ops();
        if route_count == 0 && in_flight == 0 {
            instance.shutdown_once().await;
            daemon.remove_drained_instance(instance.id);
            return;
        }
        drop(daemon);

        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                instance.shutdown_once().await;
                if let Some(d) = weak_daemon.upgrade() {
                    d.remove_drained_instance(instance.id);
                }
                return;
            }
            res = route_rx.changed() => {
                if res.is_err() && instance.in_flight_ops() == 0 {
                    instance.shutdown_once().await;
                    if let Some(d) = weak_daemon.upgrade() {
                        d.remove_drained_instance(instance.id);
                    }
                    return;
                }
            }
            () = &mut notified => {}
        }
    }
}

impl SharedServerDaemon for SharedCodexDaemon {
    fn idle_sleep_timeout(&self) -> Option<Duration> {
        Self::idle_sleep_timeout(self)
    }

    fn cancel_now(&self) {
        Self::cancel_now(self);
    }
}

/// 原生 `codex app-server` 协议节点级共享守护下行后端实现。
///
/// # 多别名隔离契约
///
/// 同一主插件的显式别名共享守护世代和模型缓存，不能据别名创建独立后端。
pub struct CodexAppServerBackend {
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    descriptor: Arc<dyn HarnessDescriptor>,
    daemon: Arc<SharedCodexDaemon>,
    model_cache: CapabilityProbeCache<(), CodexDiscoveredModels>,
}

impl CodexAppServerBackend {
    /// 创建绑定默认 [`CodexDescriptor`] 与共享命令注册表的原生 Codex App Server 后端。
    #[must_use]
    pub fn new(commands: Arc<RwLock<HarnessRegistryConfig>>) -> Self {
        Self::with_descriptor(commands, Arc::new(CodexDescriptor))
    }

    /// 创建绑定指定 `harness_id` 的独立原生 Codex App Server 后端。
    #[must_use]
    pub fn with_harness_id(
        commands: Arc<RwLock<HarnessRegistryConfig>>,
        harness_id: impl Into<String>,
    ) -> Self {
        Self::with_descriptor(
            commands,
            Arc::new(super::plugin::CodexBoundDescriptor::new(harness_id)),
        )
    }

    /// 创建绑定自定义描述符与共享命令注册表的原生 Codex App Server 后端。
    #[must_use]
    pub fn with_descriptor(
        commands: Arc<RwLock<HarnessRegistryConfig>>,
        descriptor: Arc<dyn HarnessDescriptor>,
    ) -> Self {
        Self {
            commands,
            descriptor,
            daemon: Arc::new(SharedCodexDaemon::new()),
            model_cache: CapabilityProbeCache::new(
                MODEL_DISCOVERY_FAILURE_COOLDOWN,
                |_existing, incoming| incoming,
            ),
        }
    }

    /// 配置共享守护全路由空置自动休眠阈值（`None` 或 `Duration::ZERO` 关闭自动休眠）。
    pub fn set_idle_sleep_timeout(&self, timeout: Option<Duration>) {
        self.daemon.set_idle_sleep_timeout(timeout);
    }

    /// 查询当前生效的全路由空置自动休眠阈值（`None` 表示已关闭）。
    #[must_use]
    pub fn idle_sleep_timeout(&self) -> Option<Duration> {
        let daemon: &dyn SharedServerDaemon = self.daemon.as_ref();
        daemon.idle_sleep_timeout()
    }
    async fn refresh_discovered_models_nonblocking(
        &self,
        client: &CodexMultiplexClient,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), DriverFault> {
        let expected_gen = self.model_cache.current_generation(&());
        let timeout = runtime.request_timeout.min(Duration::from_secs(2));
        let params = ModelListParams::default();
        let outcome = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(DriverFault::InternalUnavailable);
            }
            res = tokio::time::timeout(timeout, client.model_list(&params)) => res,
        };
        if let Ok(Ok(page)) = outcome
            && let Some(discovered) = extract_codex_models_from_list(&page)
        {
            self.store_discovered_models_for_gen(expected_gen, discovered);
        }
        Ok(())
    }

    async fn refresh_probe_models_nonblocking(
        &self,
        conn: &CodexAppServerConnection,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), DriverFault> {
        let expected_gen = self.model_cache.current_generation(&());
        let timeout = runtime.request_timeout.min(Duration::from_secs(2));
        let params = ModelListParams::default();
        let outcome = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(DriverFault::InternalUnavailable);
            }
            res = tokio::time::timeout(timeout, conn.model_list(&params)) => res,
        };
        if let Ok(Ok(page)) = outcome
            && let Some(discovered) = extract_codex_models_from_list(&page)
        {
            self.store_discovered_models_for_gen(expected_gen, discovered);
        }
        Ok(())
    }

    fn store_discovered_models_for_gen(
        &self,
        expected_gen: u64,
        discovered: CodexDiscoveredModels,
    ) {
        let mark_probed = !discovered.models.is_empty();
        let _ =
            self.model_cache
                .record_value_for_generation((), expected_gen, discovered, mark_probed);
    }

    #[cfg(test)]
    pub(super) fn store_discovered_models(&self, discovered: CodexDiscoveredModels) {
        let current_gen = self.model_cache.current_generation(&());
        self.store_discovered_models_for_gen(current_gen, discovered);
    }

    #[cfg(test)]
    fn is_in_model_discovery_cooldown(&self, current_gen: u64) -> bool {
        self.model_cache.current_generation(&()) == current_gen
            && self
                .model_cache
                .is_in_cooldown(&(), std::time::Instant::now())
    }

    #[cfg(test)]
    fn record_model_discovery_failure(&self, failed_gen: u64) {
        self.model_cache
            .record_failure_for_generation((), failed_gen);
    }

    fn resolve_local_config_defaults(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> CodexLocalConfigDefaults {
        let Some((home_env_key, rel_dir)) = self.descriptor.native_storage_dir_spec() else {
            return CodexLocalConfigDefaults::default();
        };
        let Ok(guard) = self.commands.read() else {
            return CodexLocalConfigDefaults::default();
        };
        let path = if home_env_key == "CODEX_HOME" && rel_dir == ".codex" {
            resolve_codex_config_toml_path(&guard, harness_id, env_snap)
        } else {
            resolve_config_toml_path_for_spec(&guard, harness_id, env_snap, home_env_key, rel_dir)
        };
        let Some(path) = path else {
            return CodexLocalConfigDefaults::default();
        };
        read_codex_local_config_defaults(&path)
    }

    fn build_codex_capabilities(
        &self,
        local_config: &CodexLocalConfigDefaults,
    ) -> HarnessCapabilities {
        let cached = self.model_cache.get(&());
        let (models, default_model) =
            merge_codex_models(cached.as_ref(), local_config.model.clone());
        let default_permission_mode = Some(
            local_config
                .sandbox_mode
                .clone()
                .unwrap_or_else(|| DEFAULT_CODEX_PERMISSION_MODE.to_owned()),
        );
        let supported_efforts = cached
            .as_ref()
            .map(|found| found.supported_efforts.clone())
            .unwrap_or_default();
        let supports_effort = !supported_efforts.is_empty();
        HarnessCapabilities {
            driver_track: DriverTrack::Native,
            supports_effort,
            supported_efforts,
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            supports_interactive_approval: true,
            supports_elicitation: true,
            supports_native_resume: true,
            supports_external_sessions: true,
            supports_external_preview: true,
            supports_image_attachments: true,
            models,
            default_model,
            permission_modes: codex_permission_modes(),
            default_permission_mode,
            option_descriptors: Vec::new(),
        }
    }

    /// 结合运行时开关、`custom_program` 覆盖与原生探测结果解析最终启动命令规格。
    ///
    /// # Errors
    ///
    /// Harness 被禁用、未命中原生命令、或路径校验失败时返回 [`DriverFault`]。
    fn resolve_native_command_spec(
        &self,
        descriptor: &dyn HarnessDescriptor,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<crate::harness_adapter::HarnessCommandSpec, DriverFault> {
        let trimmed = harness_id.trim();
        if trimmed.is_empty() {
            return Err(DriverFault::CapabilityUnsupported);
        }
        let guard = self
            .commands
            .read()
            .map_err(|_| DriverFault::InternalUnavailable)?;
        if descriptor.harness_id().trim() == trimmed {
            descriptor.resolve_command(&guard, env_snap, runtime_store)
        } else {
            AliasedDescriptor::new(descriptor, trimmed).resolve_command(
                &guard,
                env_snap,
                runtime_store,
            )
        }
    }

    /// 对原生 `codex app-server` 执行一次受控 `initialize` / `initialized` 独立短握手探针。
    ///
    /// # Errors
    ///
    /// 命令不可用、握手超时或协议不兼容时返回 [`DriverFault`]。
    async fn probe_single_initialize_handshake(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Option<String>, DriverFault> {
        let proc_spec = self.build_shared_process_spec(harness_id, runtime).await?;
        let mut cfg = CodexAppServerLaunchConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout.min(Duration::from_secs(5));
        cfg.approval_handler = Some(Arc::new(|_req| {
            Box::pin(async { CodexApprovalDecision::Cancel })
        }));
        let (conn, _) = connect_codex_app_server(Arc::clone(&runtime.registry), cfg)
            .await
            .map_err(|err| map_codex_driver_error(&err))?;
        let version_summary = conn
            .initialize_result()
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(redact_sensitive_text)
            .or_else(|| Some("codex app-server (native)".to_owned()));
        if let Err(err) = self.refresh_probe_models_nonblocking(&conn, runtime).await {
            let _ = conn.shutdown().await;
            return Err(err);
        }
        let _ = conn.shutdown().await;
        Ok(version_summary)
    }

    async fn build_shared_process_spec(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<ManagedProcessSpec, DriverFault> {
        let env_snap = runtime.login_env.get_or_capture().await;
        let cmd = self.resolve_native_command_spec(
            runtime.descriptor.as_ref(),
            harness_id,
            &env_snap,
            &runtime.runtime_store,
        )?;
        let empty_cwd = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => return Err(DriverFault::InternalUnavailable),
            () = self.daemon.shutdown_cancel.cancelled() => return Err(DriverFault::InternalUnavailable),
            result = self.daemon.resolve_or_create_empty_cwd(runtime.staging_base.as_deref()) => result?,
        };

        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args = cmd.effective_args();
        proc_spec.bind_neutral(empty_cwd);
        proc_spec.base_env = env_snap.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;
        Ok(proc_spec)
    }

    async fn build_shared_multiplex_config(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<CodexMultiplexConfig, DriverFault> {
        let proc_spec = self.build_shared_process_spec(harness_id, runtime).await?;
        let mut cfg = CodexMultiplexConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout;
        Ok(cfg)
    }

    /// 获取或复用共享守护实例并执行一次 RPC/建路由操作；仅当复用旧实例遇 `TransportClosed` 时退役并重试一次。
    async fn run_with_shared_instance<T, F, Fut>(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
        mut op: F,
    ) -> Result<(Arc<SharedDaemonInstance>, DaemonOpLease, T), DriverFault>
    where
        F: FnMut(Arc<SharedDaemonInstance>) -> Fut,
        Fut: Future<Output = Result<T, ProtocolError>>,
    {
        let (instance, lease, reused) = self
            .daemon
            .acquire_lease(runtime, || {
                self.build_shared_multiplex_config(harness_id, runtime)
            })
            .await?;

        match op(Arc::clone(&instance)).await {
            Ok(val) => Ok((instance, lease, val)),
            Err(ProtocolError::TransportClosed { .. })
                if reused && !runtime.shutdown_token.is_cancelled() =>
            {
                drop(lease);
                self.daemon.retire_dead_instance(&instance);
                let (fresh_inst, fresh_lease, _) = self
                    .daemon
                    .acquire_lease(runtime, || {
                        self.build_shared_multiplex_config(harness_id, runtime)
                    })
                    .await?;
                match op(Arc::clone(&fresh_inst)).await {
                    Ok(val) => Ok((fresh_inst, fresh_lease, val)),
                    Err(retry_err) => {
                        if matches!(retry_err, ProtocolError::TransportClosed { .. }) {
                            drop(fresh_lease);
                            self.daemon.retire_dead_instance(&fresh_inst);
                        }
                        Err(map_codex_driver_error(&retry_err))
                    }
                }
            }
            Err(err) => {
                if matches!(err, ProtocolError::TransportClosed { .. }) {
                    drop(lease);
                    self.daemon.retire_dead_instance(&instance);
                }
                Err(map_codex_driver_error(&err))
            }
        }
    }

    async fn open_session_with_initial_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> Result<StartedHarnessSession, DriverFault> {
        let (start_model, start_sandbox) = normalize_initial_session_config(&initial_config)?;
        let initial_config_applied = start_model.is_some() || start_sandbox.is_some();
        let workspace_path = spec.workspace_path.clone();

        let (instance, _op_lease, ((res, route_handle, notif_rx), attempt)) = self
            .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                let attempt = RouteAttempt::new();
                let (route_cfg, observer) =
                    build_codex_thread_route_config(&runtime, &attempt.events_tx, &attempt.root);
                let params = ThreadStartParams {
                    cwd: Some(workspace_path.clone()),
                    model: start_model.clone(),
                    approval_policy: None,
                    sandbox: start_sandbox.clone(),
                    extra: BTreeMap::new(),
                };
                async move {
                    let opened = inst
                        .client
                        .thread_start_routed(&params, route_cfg, Some(observer))
                        .await?;
                    Ok((opened, attempt))
                }
            })
            .await?;

        let route = attempt.established(route_handle.root_thread_id())?;
        if let Err(err) = self
            .refresh_discovered_models_nonblocking(&instance.client, &runtime)
            .await
        {
            route_handle.unregister();
            return Err(err);
        }

        let env_snap = runtime.login_env.get_or_capture().await;
        let mut caps = self.capabilities_with_env(&spec.harness_id, &env_snap);
        let active_res_model = res
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let observed_sandbox = extract_observed_sandbox_mode(res.sandbox.as_deref());
        let observed_reasoning_effort = res
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        tracing::debug!(
            has_observed_model = active_res_model.is_some(),
            has_observed_sandbox = observed_sandbox.is_some(),
            has_observed_approval_policy = res.approval_policy.is_some(),
            has_observed_reasoning_effort = observed_reasoning_effort.is_some(),
            initial_config_applied,
            "codex_thread_start_observed"
        );
        if let Some(ref model_id) = active_res_model
            && !caps.models.iter().any(|existing| existing == model_id)
        {
            caps.models.insert(0, model_id.clone());
        }
        let initial_model = active_res_model
            .or(start_model)
            .or_else(|| caps.default_model.clone());
        let initial_permission_mode = observed_sandbox
            .or(start_sandbox)
            .or_else(|| caps.default_permission_mode.clone());
        let effective_harness_id = if spec.harness_id.trim().is_empty() {
            self.descriptor.harness_id()
        } else {
            spec.harness_id.trim()
        };

        let session = wrap_opened_codex_session(
            Arc::clone(&self.daemon),
            instance,
            route,
            route_handle,
            notif_rx,
            attempt.events_tx,
            attempt.events_rx,
            spec.root_session_id,
            effective_harness_id,
            runtime,
            Some(caps),
            initial_model,
            initial_permission_mode,
        );
        Ok(StartedHarnessSession {
            session,
            initial_config_applied,
        })
    }
}

impl HarnessDriverBackend for CodexAppServerBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn capabilities(&self) -> HarnessCapabilities {
        self.build_codex_capabilities(&CodexLocalConfigDefaults::default())
    }

    fn capabilities_with_env(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        let local_config = self.resolve_local_config_defaults(harness_id, env_snap);
        self.build_codex_capabilities(&local_config)
    }

    fn refresh_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let harness_id = harness_id.trim();
            if harness_id.is_empty()
                || runtime.shutdown_token.is_cancelled()
                || self.daemon.is_shutting_down()
            {
                return;
            }
            let daemon_cancel = &self.daemon.shutdown_cancel;
            tokio::select! {
                biased;
                () = daemon_cancel.cancelled() => {},
                () = self.model_cache.refresh((), &runtime.shutdown_token, |_expected_gen| async move {
                    let timeout = runtime.request_timeout.min(Duration::from_secs(2));
                    let outcome = tokio::select! {
                        biased;
                        () = runtime.shutdown_token.cancelled() => return ProbeOutcome::Cancelled,
                        () = self.daemon.shutdown_cancel.cancelled() => return ProbeOutcome::Cancelled,
                        res = self.run_with_shared_instance(harness_id, runtime, |inst| async move {
                            tokio::time::timeout(timeout, inst.client.model_list(&ModelListParams::default()))
                                .await
                                // 局部探测超时不代表共享连接已断开，不能触发退役重连。
                                .unwrap_or(Err(ProtocolError::Timeout { operation: "model/list" }))
                        }) => res,
                    };
                    if runtime.shutdown_token.is_cancelled() || self.daemon.is_shutting_down() {
                        return ProbeOutcome::Cancelled;
                    }
                    if let Ok((_inst, _lease, page)) = outcome
                        && let Some(discovered) = extract_codex_models_from_list(&page)
                    {
                        ProbeOutcome::Ready(discovered)
                    } else {
                        ProbeOutcome::Failed(DriverFault::InternalUnavailable)
                    }
                }) => {},
            }
        })
    }

    fn native_lifecycle(&self) -> Option<NativeLifecycle> {
        Some(NativeLifecycle::SharedServer)
    }

    fn bump_harness_generation(&self, harness_id: &str) {
        if harness_id.trim().is_empty() {
            return;
        }
        self.daemon.bump_codex_generation();
        let _ = self.model_cache.bump_generation(());
    }

    fn probe_handshake<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, DriverFault>> {
        Box::pin(async move {
            self.probe_single_initialize_handshake(harness_id, runtime)
                .await
        })
    }

    fn cancel_now(&self) {
        let daemon: &dyn SharedServerDaemon = self.daemon.as_ref();
        daemon.cancel_now();
    }

    fn set_shared_daemon_idle_sleep_timeout(&self, timeout: Option<Duration>) {
        self.set_idle_sleep_timeout(timeout);
    }

    fn shared_daemon_idle_sleep_timeout(&self) -> Option<Duration> {
        self.idle_sleep_timeout()
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverFault>> {
        Box::pin(async move {
            let started = self
                .open_session_with_initial_config(
                    spec,
                    HarnessInitialSessionConfig::default(),
                    runtime,
                )
                .await?;
            Ok(started.session)
        })
    }

    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverFault>> {
        Box::pin(async move {
            self.open_session_with_initial_config(spec, initial_config, runtime)
                .await
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverFault>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let workspace_path = spec.workspace_path.clone();
            let (instance, _op_lease, ((res, route_handle, notif_rx), attempt)) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let attempt = RouteAttempt::new();
                    let (route_cfg, observer) = build_codex_thread_route_config(
                        &runtime,
                        &attempt.events_tx,
                        &attempt.root,
                    );
                    let params = ThreadResumeParams {
                        thread_id: raw_id.clone(),
                        cwd: Some(workspace_path.clone()),
                        extra: BTreeMap::new(),
                    };
                    async move {
                        let opened = inst
                            .client
                            .thread_resume_routed(&params, route_cfg, Some(observer))
                            .await?;
                        Ok((opened, attempt))
                    }
                })
                .await?;

            let route = attempt.established(route_handle.root_thread_id())?;
            if let Err(err) = self
                .refresh_discovered_models_nonblocking(&instance.client, &runtime)
                .await
            {
                route_handle.unregister();
                return Err(err);
            }

            let env_snap = runtime.login_env.get_or_capture().await;
            let mut caps = self.capabilities_with_env(&spec.harness_id, &env_snap);
            let active_res_model = res
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let observed_sandbox = extract_observed_sandbox_mode(res.sandbox.as_deref());
            let observed_reasoning_effort = res
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            tracing::debug!(
                has_observed_model = active_res_model.is_some(),
                has_observed_sandbox = observed_sandbox.is_some(),
                has_observed_approval_policy = res.approval_policy.is_some(),
                has_observed_reasoning_effort = observed_reasoning_effort.is_some(),
                "codex_thread_resume_observed_only"
            );
            if let Some(ref model_id) = active_res_model
                && !caps.models.iter().any(|existing| existing == model_id)
            {
                caps.models.insert(0, model_id.clone());
            }
            let initial_model = active_res_model.or_else(|| caps.default_model.clone());
            let initial_permission_mode =
                observed_sandbox.or_else(|| caps.default_permission_mode.clone());
            let effective_harness_id = if spec.harness_id.trim().is_empty() {
                self.descriptor.harness_id()
            } else {
                spec.harness_id.trim()
            };
            Ok(wrap_opened_codex_session(
                Arc::clone(&self.daemon),
                instance,
                route,
                route_handle,
                notif_rx,
                attempt.events_tx,
                attempt.events_rx,
                spec.root_session_id,
                effective_harness_id,
                runtime,
                Some(caps),
                initial_model,
                initial_permission_mode,
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverFault>> {
        Box::pin(async move {
            let canonical_cwd = canonicalize_workspace_path(Path::new(&spec.workspace_path))
                .map_or_else(|_| spec.workspace_path.clone(), |p| p.display().to_string());
            let (_inst, _lease, result) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadListParams {
                        cwd: Some(canonical_cwd.clone()),
                        cursor: cursor.clone(),
                        archived: Some(false),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_list(&params).await }
                })
                .await?;

            let sessions = result
                .data
                .into_iter()
                .map(|thread| ExternalSessionEntry {
                    native_session_id: encode_codex_native_id(&thread.id),
                    workspace_path: thread.cwd.unwrap_or_else(|| spec.workspace_path.clone()),
                    title: thread
                        .name
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| thread.preview.filter(|s| !s.trim().is_empty())),
                    updated_at: thread.updated_at.map(|secs| secs.to_string()),
                })
                .collect();
            Ok(ExternalSessionPage {
                sessions,
                next_cursor: result.next_cursor,
            })
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverFault>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let (_inst, _lease, result) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadReadParams {
                        thread_id: raw_id.clone(),
                        include_turns: Some(true),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_read(&params).await }
                })
                .await?;

            Ok(collect_codex_thread_preview(
                result.thread.turns.unwrap_or_default(),
            ))
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, DriverFault>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let (_inst, _lease, deleted) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let raw_id = raw_id.clone();
                    async move {
                        let delete_outcome = inst
                            .client
                            .thread_delete(&ThreadDeleteParams {
                                thread_id: raw_id.clone(),
                                extra: BTreeMap::new(),
                            })
                            .await;
                        match delete_outcome {
                            Ok(()) => Ok(true),
                            Err(ProtocolError::CapabilityUnsupported { .. }) => inst
                                .client
                                .thread_archive(&ThreadArchiveParams {
                                    thread_id: raw_id,
                                    extra: BTreeMap::new(),
                                })
                                .await
                                .map(|()| false),
                            Err(err) => Err(err),
                        }
                    }
                })
                .await?;
            Ok(deleted)
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.daemon.shutdown().await;
        })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, DriverFault>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&source_native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let workspace_path = spec.workspace_path.clone();
            let (_inst, _lease, forked) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadForkParams {
                        thread_id: raw_id.clone(),
                        cwd: Some(workspace_path.clone()),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_fork(&params).await }
                })
                .await?;
            if forked.thread.id.trim().is_empty() {
                return Err(DriverFault::ProtocolIncompatible);
            }
            Ok(encode_codex_native_id(&forked.thread.id))
        })
    }

    fn revert_thread(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        before_native_turn_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), DriverFault>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            let before_turn_id = before_native_turn_id.trim().to_owned();
            if raw_id.is_empty() || before_turn_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let (_inst, _lease, _) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadRevertParams {
                        thread_id: raw_id.clone(),
                        before_turn_id: before_turn_id.clone(),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_revert(&params).await }
                })
                .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn retry_cannot_reuse_previous_root_publication_or_event_channel() {
        let previous = RouteAttempt::new();
        let fresh = RouteAttempt::new();
        assert!(fresh.established("root").is_err());
        let _ = previous.root.set(NativeThreadRoute::new("root".into()));
        let old = previous.established("root").unwrap();
        old.prepare_publications(&["child".into()]);
        old.subagent_publisher("child").unwrap().send_replace(true);
        let delayed = previous.events_tx.downgrade();
        previous
            .events_tx
            .try_send(HarnessStreamEvent::TurnIdleWarningCleared)
            .unwrap();
        drop(previous);
        assert!(delayed.upgrade().is_none());
        let _ = fresh.root.set(NativeThreadRoute::new("root".into()));
        assert!(fresh.established("other").is_err());
        let current = fresh.established("root").unwrap();
        assert!(!Arc::ptr_eq(
            &old.reverse_requests,
            &current.reverse_requests
        ));
        assert!(fresh.events_rx.is_empty() && current.subagent_publication("child").is_none());
        current.prepare_publications(&["child".into()]);
        assert!(!*current.subagent_publication("child").unwrap().borrow());
    }

    fn shared_process_fixture() -> (PathBuf, CodexAppServerBackend, DriverRuntimeConfig) {
        use std::ffi::OsString;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-cdx-spec-{nanos}"));
        let staging_base = root.join("blobs");
        std::fs::create_dir_all(&staging_base).expect("staging_base");

        let mut reg = HarnessRegistryConfig::new();
        reg.register(
            "codex",
            crate::harness_adapter::HarnessCommandSpec {
                program: root.join("unavailable-codex.exe"),
                args: vec![
                    OsString::from("app-server"),
                    OsString::from("--stdio"),
                    OsString::from("--custom-flag"),
                ],
                env_overrides: BTreeMap::new(),
                ..crate::harness_adapter::HarnessCommandSpec::default()
            },
        );
        let backend = CodexAppServerBackend::new(Arc::new(RwLock::new(reg)));
        let runtime = DriverRuntimeConfig {
            descriptor: Arc::new(CodexDescriptor),
            registry: auriga_platform::process::ManagedProcessRegistry::new(),
            login_env: Arc::new(crate::login_env::LoginEnvProvider::ready(
                LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            )),
            request_timeout: Duration::from_secs(5),
            turn_idle_timeout: Duration::from_secs(600),
            approval_timeout: None,
            soft_cancel_grace_timeout: Duration::from_secs(5),
            staging_base: Some(root.clone()),
            attachment_guard: None,
            attachment_budget: BlobPromptBudget::for_max_line_bytes(
                auriga_harness_protocol::MAX_CODEX_LINE_BYTES,
            ),
            runtime_store: Arc::new(HarnessRuntimeStore::in_memory()),
            shutdown_token: CancellationToken::new(),
            staged_attachment_cleanup_delay:
                crate::harness_adapter::kernel::attachments::DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        };

        (root, backend, runtime)
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn vpd_006_codex_cancel_during_preparation_releases_flight() {
        let (root, backend, mut runtime) = shared_process_fixture();
        crate::harness_adapter::drivers::tests::cancel_during_preparation(
            backend.refresh_capabilities("codex", &runtime),
            &runtime.shutdown_token,
        )
        .await;
        assert!(!backend.model_cache.is_probed(&()));
        assert!(!backend.model_cache.has_failure_recorded(&()));
        assert!(backend.daemon.inner.lock().unwrap().connecting.is_none());
        runtime.shutdown_token = CancellationToken::new();
        let spec = tokio::time::timeout(
            Duration::from_secs(10),
            backend.build_shared_process_spec("codex", &runtime),
        )
        .await
        .unwrap()
        .unwrap();
        drop(spec);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn build_shared_process_spec_omits_thread_unload_delay_and_preserves_custom_args() {
        use std::ffi::OsString;
        let (root, backend, runtime) = shared_process_fixture();
        let proc_spec = backend
            .build_shared_process_spec("codex", &runtime)
            .await
            .expect("build_shared_process_spec");
        assert_eq!(
            proc_spec.args,
            vec![
                OsString::from("app-server"),
                OsString::from("--stdio"),
                OsString::from("--custom-flag"),
            ]
        );
        assert!(
            !proc_spec
                .args
                .iter()
                .any(|arg| arg.to_string_lossy().contains("thread_unload_delay_secs")),
            "绝不能私加 thread_unload_delay_secs 启动参数"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[tokio::test]
    async fn neutral_empty_cwd_resolution_and_fallback_cleanup() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let data_dir = std::env::temp_dir().join(format!("auriga-empty-cwd-unit-{nanos}"));
        let staging_base = data_dir.clone();

        let resolved = resolve_neutral_empty_cwd(Some(&staging_base)).expect("resolved empty cwd");
        assert!(resolved.ends_with(Path::new("runtime").join("codex-empty-cwd")));

        // 单段相对路径如 "blobs" 先拼接 current_dir 转绝对路径，仍可安全解析到非空父目录。
        let single_rel =
            resolve_neutral_empty_cwd(Some(Path::new("blobs"))).expect("single segment relative");
        assert!(single_rel.is_absolute());
        assert!(single_rel.ends_with(Path::new("runtime").join("codex-empty-cwd")));
        let rel_with_parent =
            resolve_neutral_empty_cwd(Some(Path::new("./blobs"))).expect("relative with parent");
        assert!(rel_with_parent.is_absolute());

        // None 回退到隔离临时空目录，且在 Drop 后自动清除。
        let fallback_path = {
            let daemon = SharedCodexDaemon::new();
            let dir = daemon
                .resolve_or_create_empty_cwd(None)
                .await
                .expect("fallback empty cwd");
            assert!(dir.path().is_dir());
            dir.path().to_owned()
        };
        assert!(!fallback_path.exists());
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn bump_harness_generation_accepts_dynamic_ids_and_ignores_blank() {
        let backend =
            CodexAppServerBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let seed_models = || CodexDiscoveredModels {
            models: vec!["gpt-5.4".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            supported_efforts: vec!["medium".to_owned(), "high".to_owned()],
        };
        // 1. 失败冷却写入后，空白 ID 不得递增世代或清除冷却，非空白 ID 正常递增并清空冷却。
        backend.record_model_discovery_failure(0);
        backend.bump_harness_generation("");
        backend.bump_harness_generation("   ");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            0
        );
        assert!(backend.is_in_model_discovery_cooldown(0));

        backend.bump_harness_generation("codex-alias");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            1
        );
        assert!(!backend.model_cache.has_failure_recorded(&()));

        // 2. 已缓存模型后，空白 ID 不得清空模型缓存，非空白 ID 正常递增世代并驱逐缓存。
        backend.store_discovered_models(seed_models());
        backend.bump_harness_generation("");
        backend.bump_harness_generation("   ");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            1
        );
        assert!(backend.model_cache.get(&()).is_some());

        backend.bump_harness_generation("codex");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            2
        );
        assert!(backend.model_cache.get(&()).is_none());
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn resolve_codex_command_and_local_config_respect_dynamic_harness_id_and_descriptor() {
        use crate::harness_guardrails::LaunchSettings;
        use std::ffi::OsString;

        #[derive(Debug)]
        struct CustomStorageDescriptor {
            id: &'static str,
            spec: Option<(&'static str, &'static str)>,
        }

        impl HarnessDescriptor for CustomStorageDescriptor {
            fn harness_id(&self) -> &str {
                self.id
            }

            fn driver_track(&self) -> DriverTrack {
                DriverTrack::Native
            }

            fn native_lifecycle(&self) -> NativeLifecycle {
                NativeLifecycle::SharedServer
            }

            fn default_args(&self) -> Vec<OsString> {
                vec![OsString::from("app-server"), OsString::from("--stdio")]
            }

            fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
                self.spec
            }
        }

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-cdx-alias-unit-{nanos}"));
        let bin_dir = root.join("bin");
        let custom_home = root.join("custom-home");
        std::fs::create_dir_all(&bin_dir).expect("mkdir bin");
        std::fs::create_dir_all(&custom_home).expect("mkdir custom_home");

        #[cfg(windows)]
        let (codex_bin, alias_bin) = (bin_dir.join("codex.exe"), bin_dir.join("codex-path.exe"));
        #[cfg(not(windows))]
        let (codex_bin, alias_bin) = (bin_dir.join("codex"), bin_dir.join("codex-path"));
        std::fs::write(&codex_bin, b"dummy").expect("write codex");
        std::fs::write(&alias_bin, b"dummy").expect("write alias");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&codex_bin, std::fs::Permissions::from_mode(0o755));
            let _ = std::fs::set_permissions(&alias_bin, std::fs::Permissions::from_mode(0o755));
        }

        std::fs::write(
            custom_home.join("config.toml"),
            "model = \"custom-home-model\"\nsandbox_mode = \"read-only\"\n",
        )
        .expect("write config.toml");

        let mut env_map = BTreeMap::new();
        env_map.insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());
        env_map.insert(
            "ALT_CODEX_HOME".to_owned(),
            custom_home.to_string_lossy().into_owned(),
        );
        let login_env = LoginEnvSnapshot::from_filtered_map(env_map);

        let mut reg = HarnessRegistryConfig::new();
        reg.register(
            "codex",
            crate::harness_adapter::HarnessCommandSpec {
                program: PathBuf::from("/explicit/default-codex"),
                args: vec![OsString::from("app-server")],
                env_overrides: BTreeMap::new(),
                ..crate::harness_adapter::HarnessCommandSpec::default()
            },
        );
        reg.register(
            "codex-alias",
            crate::harness_adapter::HarnessCommandSpec {
                program: PathBuf::from("/explicit/alias-codex"),
                args: vec![OsString::from("app-server"), OsString::from("--alias")],
                env_overrides: BTreeMap::new(),
                ..crate::harness_adapter::HarnessCommandSpec::default()
            },
        );

        // 1) resolve_codex_native_command 按动态 harness_id 查表与 PATH，绝不回退 "codex"。
        assert_eq!(resolve_codex_native_command(&reg, "   ", &login_env), None);
        assert_eq!(
            resolve_codex_native_command(&reg, "codex-alias", &login_env)
                .expect("alias spec")
                .program,
            PathBuf::from("/explicit/alias-codex")
        );
        let from_path =
            resolve_codex_native_command(&reg, "codex-path", &login_env).expect("path alias spec");
        assert_eq!(from_path.program, alias_bin);
        assert_eq!(
            from_path.args,
            vec![OsString::from("app-server"), OsString::from("--stdio")]
        );
        assert_eq!(
            resolve_codex_native_command(&reg, "codex-missing", &login_env),
            None,
            "未配置的别名绝不能静默回退到默认 codex 命令"
        );

        // 2) resolve_native_command_spec 严格按入参 harness_id 读取 commands 与 runtime_store。
        let reg_arc = Arc::new(RwLock::new(reg));
        let backend = CodexAppServerBackend::with_harness_id(Arc::clone(&reg_arc), "codex-alias");
        let mut store = HarnessRuntimeStore::in_memory();
        let resolved_alias = backend
            .resolve_native_command_spec(
                backend.descriptor.as_ref(),
                "codex-alias",
                &login_env,
                &store,
            )
            .expect("resolve alias");
        assert_eq!(
            resolved_alias.program,
            PathBuf::from("/explicit/alias-codex")
        );
        assert_eq!(
            backend
                .resolve_native_command_spec(
                    backend.descriptor.as_ref(),
                    "codex-missing",
                    &login_env,
                    &store
                )
                .err(),
            Some(DriverFault::CapabilityUnsupported)
        );

        store.entries.insert(
            "codex-alias".to_owned(),
            LaunchSettings {
                enabled: true,
                custom_program: Some("/override/alias-bin".to_owned()),

                custom_args: None,
            },
        );
        let resolved_override = backend
            .resolve_native_command_spec(
                backend.descriptor.as_ref(),
                "codex-alias",
                &login_env,
                &store,
            )
            .expect("resolve custom_program");
        assert_eq!(
            resolved_override.program,
            PathBuf::from("/override/alias-bin")
        );

        store.entries.insert(
            "codex-alias".to_owned(),
            LaunchSettings {
                enabled: false,
                custom_program: None,

                custom_args: None,
            },
        );
        assert_eq!(
            backend
                .resolve_native_command_spec(
                    backend.descriptor.as_ref(),
                    "codex-alias",
                    &login_env,
                    &store
                )
                .err(),
            Some(DriverFault::CapabilityUnsupported)
        );

        // 3) resolve_local_config_defaults 支持自定义 native_storage_dir_spec 与 None。
        let custom_storage_backend = CodexAppServerBackend::with_descriptor(
            Arc::clone(&reg_arc),
            Arc::new(CustomStorageDescriptor {
                id: "codex-custom-store",
                spec: Some(("ALT_CODEX_HOME", ".alt-codex")),
            }),
        );
        let custom_caps =
            custom_storage_backend.capabilities_with_env("codex-custom-store", &login_env);
        assert_eq!(
            custom_caps.default_model.as_deref(),
            Some("custom-home-model")
        );
        assert_eq!(
            custom_caps.default_permission_mode.as_deref(),
            Some("read-only")
        );

        let no_storage_backend = CodexAppServerBackend::with_descriptor(
            reg_arc,
            Arc::new(CustomStorageDescriptor {
                id: "codex-no-store",
                spec: None,
            }),
        );
        let no_storage_caps =
            no_storage_backend.capabilities_with_env("codex-no-store", &login_env);
        assert!(no_storage_caps.default_model.is_none());
        assert_eq!(
            no_storage_caps.default_permission_mode.as_deref(),
            Some(DEFAULT_CODEX_PERMISSION_MODE)
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn daemon_op_lease_blocks_premature_drain_and_wakes_without_lost_wakeup() {
        let daemon = Arc::new(SharedCodexDaemon::new());
        let gate = Arc::new(InFlightOpGate::new());
        let lease1 = gate.acquire_lease();
        let lease2 = gate.acquire_lease();
        assert_eq!(gate.count(), 2);
        let drained = Arc::new(AtomicBool::new(false));

        let wait_gate = Arc::clone(&gate);
        let drain_flag = Arc::clone(&drained);
        let cancel = daemon.shutdown_cancel.clone();

        let waiter = tokio::spawn(async move {
            loop {
                let notified = wait_gate.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if wait_gate.count() == 0 {
                    drain_flag.store(true, Ordering::Release);
                    return;
                }
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return,
                    () = &mut notified => {}
                }
            }
        });

        // 先释放第一份租约，仍有剩余在途租约时（count == 1）不得提前退出。
        drop(lease1);
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(gate.count(), 1);
        assert!(!drained.load(Ordering::Acquire));

        // 释放最后一份生产 DaemonOpLease，触发生产 Drop::notify_waiters() 立即唤醒退出。
        drop(lease2);

        tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("drain task must wake without lost wakeup")
            .expect("join drain task");
        assert_eq!(gate.count(), 0);
        assert!(drained.load(Ordering::Acquire));
    }

    #[test]
    fn idle_sleep_timeout_normalization_and_env_parsing() {
        assert_eq!(
            DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT,
            Duration::from_mins(30)
        );
        assert_eq!(normalize_codex_idle_sleep_timeout(None), None);
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::ZERO)),
            None
        );
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::from_secs(42))),
            Some(Duration::from_secs(42))
        );
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::MAX)),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );

        assert_eq!(
            parse_codex_idle_sleep_timeout_env(None),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("   ")),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(parse_codex_idle_sleep_timeout_env(Some("0")), None);
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("3600")),
            Some(Duration::from_secs(3600))
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("not-a-number")),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("99999999999999")),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );

        let daemon = Arc::new(SharedCodexDaemon::new());
        assert_eq!(
            daemon.idle_sleep_timeout(),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        daemon.set_idle_sleep_timeout(Some(Duration::from_secs(90)));
        assert_eq!(daemon.idle_sleep_timeout(), Some(Duration::from_secs(90)));
        daemon.set_idle_sleep_timeout(Some(Duration::ZERO));
        assert_eq!(daemon.idle_sleep_timeout(), None);
        daemon.set_idle_sleep_timeout(Some(Duration::MAX));
        assert_eq!(
            daemon.idle_sleep_timeout(),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
    }

    #[tokio::test]
    async fn in_flight_op_gate_activity_epoch_and_acquire_wakes_idle_waiter() {
        let gate = Arc::new(InFlightOpGate::new());
        assert_eq!(gate.activity_epoch(), 0);
        let woken = Arc::new(AtomicBool::new(false));
        let wait_gate = Arc::clone(&gate);
        let woken_flag = Arc::clone(&woken);
        let (armed_tx, armed_rx) = oneshot::channel();

        let waiter = tokio::spawn(async move {
            let inner_notified = wait_gate.notified();
            tokio::pin!(inner_notified);
            inner_notified.as_mut().enable();
            let _ = armed_tx.send(());
            inner_notified.await;
            woken_flag.store(true, Ordering::Release);
        });
        armed_rx.await.expect("waiter armed");

        let lease = gate.acquire_lease();
        assert_eq!(gate.count(), 1);
        assert_eq!(gate.activity_epoch(), 1);

        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("acquire_lease must wake idle watcher immediately")
            .expect("join waiter");
        assert!(woken.load(Ordering::Acquire));

        let release_notified = gate.notified();
        tokio::pin!(release_notified);
        release_notified.as_mut().enable();
        drop(lease);
        tokio::time::timeout(Duration::from_secs(1), release_notified)
            .await
            .expect("drop of last lease must notify waiters");
        assert_eq!(gate.count(), 0);
        assert_eq!(gate.activity_epoch(), 1);
    }

    #[test]
    fn shared_codex_daemon_weak_watcher_pattern_does_not_block_drop() {
        let daemon = Arc::new(SharedCodexDaemon::new());
        let weak = Arc::downgrade(&daemon);
        let cfg_notify = Arc::clone(&daemon.idle_config_notify);
        drop(daemon);
        assert!(weak.upgrade().is_none(), "Arc 释放后 Weak 必须立即失效");
        cfg_notify.notify_waiters();
    }

    #[test]
    fn idle_sleep_deadline_preserves_window_across_spurious_wakes_and_resets_on_new_epoch() {
        let t0 = tokio::time::Instant::now();
        let mut tracker = IdleSleepDeadline::default();
        let five_s = Duration::from_secs(5);

        let first = tracker.deadline_for(t0, 7, five_s);
        assert_eq!(first, t0 + five_s);

        // 同一活动纪元的虚假唤醒不得推迟原截止点。
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(tracker.deadline_for(t1, 7, five_s), first);

        // 运行期缩短/延长超时按既有空置起点重算截止点。
        assert_eq!(
            tracker.deadline_for(t1, 7, Duration::from_secs(3)),
            t0 + Duration::from_secs(3)
        );
        assert_eq!(
            tracker.deadline_for(t1, 7, Duration::from_secs(8)),
            t0 + Duration::from_secs(8)
        );

        // 发生真实新操作（活动纪元递增）后必须重新起算休眠周期。
        let t2 = t0 + Duration::from_secs(3);
        assert_eq!(tracker.deadline_for(t2, 8, five_s), t2 + five_s);

        // 禁用或重新活跃清空后，再次进入空置按新起点计时。
        tracker.clear();
        let t3 = t0 + Duration::from_secs(6);
        assert_eq!(tracker.deadline_for(t3, 8, five_s), t3 + five_s);
    }

    #[test]
    fn build_codex_capabilities_populates_all_six_boundary_flags_and_empty_descriptors() {
        let backend =
            CodexAppServerBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let caps = backend.build_codex_capabilities(&CodexLocalConfigDefaults {
            model: Some("gpt-5.4-codex".to_owned()),
            sandbox_mode: Some("read-only".to_owned()),
        });
        assert_eq!(caps.driver_track, DriverTrack::Native);
        assert!(caps.supports_interactive_approval);
        assert!(caps.supports_elicitation);
        assert!(caps.supports_native_resume);
        assert!(caps.supports_external_sessions);
        assert!(caps.supports_external_preview);
        assert!(caps.supports_image_attachments);
        assert!(caps.option_descriptors.is_empty());
        assert_eq!(caps.default_permission_mode.as_deref(), Some("read-only"));
    }
}
