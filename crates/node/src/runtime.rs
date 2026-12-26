//! 无头守护宿主装配与确定性五步停机运行时。
//!
//! 严格按职责边界装配：
//! `HostPaths` → `DirectoryLock` → `SqliteControlStore` + `TranscriptStore` →
//! `TrustGate` → `ControlPlaneApp` → `LocalOwnerListener`。
//! 收到停机信号（Ctrl+C / SIGTERM / `HostShutdown`）后严格执行五步确定性停机，
//! 确保活跃连接送出 `Goodbye`、全部 `SessionActor` 与受管子进程树归零、双轨 SQLite 安全排空并释放目录锁。

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::transport::remote::RemoteGatewayConfig;
use super::transport::{
    embedded,
    local::{pump_local_owner_stream, write_contract_frame},
};
use crate::app::{AppConfig, ControlPlaneApp};
use crate::domain::session_hub::{SessionResourcePolicy, WorkspacePathError};
use crate::domain::trust::{
    DeviceSignatureVerifier, LocalPeerEvidence, NodeKeySigner, OsUserId,
    P256DeviceSignatureVerifier, TrustGate,
};
use crate::ingress::{
    ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection,
};
use crate::internal::host_paths::HostPaths;
use crate::ports::blob::BlobLeasePort;
use crate::ports::browser::ExternalBrowserPort;
use crate::ports::control_store::{ControlStore, HostBackupPort};
use crate::ports::harness::HarnessPort;
use crate::ports::remote_gateway::RemoteGatewayPort;
use crate::ports::snapshot::{
    SnapshotReadSource, SnapshotRecoverySource, SnapshotWriteSink, StorageMaintenancePort,
};
use crate::ports::workspace::WorkspaceFsPort;
#[cfg(feature = "test-support")]
use crate::{domain::trust::ConnectionGrant, ports::blob::StagedBlobInfo};
use auriga_harness_protocol::engines::acp::external_auth::validate_external_auth_url;
use auriga_platform::browser::open_external_url;
use auriga_platform::error::PlatformError;
use auriga_platform::ipc::{
    LocalOwnerEndpoint, LocalOwnerListener, LocalOwnerStream, LocalPeerIdentity,
    current_os_user_id, resolve_peer_executable_path,
};
use auriga_platform::keyvault::{PlatformSigningKey, load_or_init_node_key};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_platform::random::generate_host_boot_id;
use auriga_protocol::{
    ClientFrame, ContractErrorCategory, HostDoctorSummary, HostLogLevel, KeyProtectionLevel,
    MAX_CONTROL_FRAME_BYTES, ServerFrame,
};
use auriga_transcript_store::{ColdCompactionRequest, TranscriptStore, TranscriptStoreConfig};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::backup::HostBackupService;
use crate::blob_adapter::HostBlobLeaseAdapter;
use crate::blob_ingress::{blob_ingress_endpoint_for_data_dir, spawn_blob_ingress_accept_thread};
use crate::control_store::{ControlStoreConfig, ControlStoreInitError, SqliteControlStore};
use crate::harness_adapter::{
    HarnessRegistryConfig, HostHarnessAdapter, HostStartContext, PluginHostOptions,
    RegistrationError, SharedDaemonIdleSleepOverride,
};
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::keyvault_adapter::{
    PlatformNodeKeySigner, build_keyvault_policy, is_keyring_available, map_key_protection_level,
    resolve_allow_linux_keyfile_fallback,
};
use crate::logging::{EffectiveLogLevelSummary, recorded_effective_log_level_summary};
use crate::login_env::LoginEnvProvider;
use crate::remote_gateway_adapter::HostRemoteGatewayController;
use crate::snapshot_adapter::{
    HostSnapshotReadAdapter, HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter,
};
use crate::storage_ops::{
    HostStorageMaintenanceAdapter, StorageOpsConfig, filter_expired_archived_sessions,
    load_storage_ops_config,
};
use crate::workspace_fs::HostWorkspaceFsAdapter;
use crate::worktree_adapter::{DEFAULT_MANAGED_WORKTREES_DIR_NAME, HostWorktreeAdapter};

/// 无头守护宿主启动配置。
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone)]
pub struct HeadlessHostConfig {
    /// 跨平台目录布局。
    pub paths: HostPaths,
    /// 宿主权威节点名称（空字符串表示默认使用平台节点公钥派生 `nodeId`）。
    pub node_id: String,
    /// 会话与输入队列策略。
    pub policy: SessionResourcePolicy,
    /// 可配置下行 ACP 命令注册表。
    pub harness_registry: HarnessRegistryConfig,
    /// 下行 ACP RPC 短请求超时（控制面握手/元数据及 v2 插入确认，默认 30 秒）。
    pub harness_request_timeout: Duration,
    /// 下行 ACP 回合流式空闲看门狗超时（无有效归属流式进展且无在途审批挂起时触发，默认 600 秒）。
    pub harness_turn_idle_timeout: Duration,
    /// 在途待决权限审批有限超时（`None` 表示审批期间挂起看门狗并在归零后重起算，默认 `None`）。
    pub harness_approval_timeout: Option<Duration>,
    /// 本地软取消后等待子进程收敛的后台异步强杀宽限期（默认 10 秒）。
    pub harness_soft_cancel_grace_timeout: Duration,
    /// 共享守护全路由空置自动休眠覆盖策略（默认 `Inherit` 由插件自行读取各自环境变量）。
    pub shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride,
    /// 是否监听本机 Owner IPC 端点（测试可关闭或开启）。
    pub bind_local_ipc: bool,
    /// 孤儿过期临时 `Blob` 周期回收间隔（默认 60 秒）。
    pub ephemeral_blob_purge_interval: Duration,
    /// 展示快照库空闲期有界微步物理自愈检查周期（默认 300 秒）。
    pub idle_maintenance_interval: Duration,
    /// 展示快照库空闲期单次增量页回收上限（默认 256 页）。
    pub idle_maintenance_max_pages: u32,
    /// 测试可控的空闲自动卸载周期覆写（默认 `None` 按策略秒数计算）。
    pub idle_reclaim_override: Option<Duration>,
    /// 测试可控的 `SharedServer` 单会话空闲卸载周期覆写（默认 `None` 按控制面 2 小时规则执行）。
    pub shared_server_idle_reclaim_override: Option<Duration>,
    /// 受控桌面可执行程序白名单（`None` 时按生产规则自动发现同目录规范化 `auri-desktop`）。
    pub trusted_desktop_executables: Option<Vec<PathBuf>>,
    /// 测试可控登录环境异步预热提供器（默认 `None` 使用宿主托管后台采样）。
    pub login_env_provider: Option<Arc<LoginEnvProvider>>,
    /// 是否优先尝试硬件密钥保管（生产默认 `true`，无硬件隔离集成测试可设为 `false`）。
    pub keyvault_prefer_hardware: bool,
    /// Linux 无可用桌面密钥环时是否显式允许降级为 `0600` 本地密钥文件（默认由策略解析）。
    pub allow_linux_keyfile_fallback: bool,
    /// 密钥存储隔离命名空间（供测试隔离操作系统密钥库条目）。
    pub keyvault_isolated_namespace: Option<String>,
    /// 远程纯协议网关运行期参数（允许测试缩短心跳/握手超时）。
    pub remote_gateway_config: RemoteGatewayConfig,
    /// 可选 2A 在线配对窗口最小 TTL 秒数覆写（默认使用控制面 30 秒下限）。
    pub min_pairing_ttl_seconds: Option<u32>,
    /// 存储拆解账单、软水位与可选后台自动冷态折叠策略（默认从 `<data_dir>/auriga.toml` `[storage]` 节解析）。
    pub storage_policy: StorageOpsConfig,
    /// 测试可控的后台自动冷态折叠周期覆写（默认 `None` 按 `storage_policy.auto_compact_interval_seconds` 计算）。
    pub auto_compact_interval_override: Option<Duration>,
    /// 测试可控的外部 Harness 原生目录路径覆写（`None` 时按 `$CODEX_HOME` / `$PI_CODING_AGENT_DIR` 默认探测）。
    pub native_harness_dir_overrides: Option<Vec<(String, PathBuf)>>,
    /// 可选进程内确定性模拟探针驱动覆写（`auri probe` 与联调测试专用，生产保持 `None`）。
    pub probe_harness: Option<Arc<dyn HarnessPort>>,
    /// 可选外部默认浏览器安全打开端口覆写（默认 `None` 时装配 `PlatformExternalBrowserAdapter`）。
    pub external_browser_port: Option<Arc<dyn ExternalBrowserPort>>,
    /// 宿主生效日志级别脱敏摘要（默认读取已记录的全局日志初始化结果，支持显式注入与测试隔离）。
    pub log_level_summary: EffectiveLogLevelSummary,
}

impl fmt::Debug for HeadlessHostConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeadlessHostConfig")
            .field("paths", &self.paths)
            .field("node_id", &self.node_id)
            .field("policy", &self.policy)
            .field(
                "shared_daemon_idle_sleep_timeout",
                &self.shared_daemon_idle_sleep_timeout,
            )
            .field("bind_local_ipc", &self.bind_local_ipc)
            .field("keyvault_prefer_hardware", &self.keyvault_prefer_hardware)
            .field(
                "allow_linux_keyfile_fallback",
                &self.allow_linux_keyfile_fallback,
            )
            .field(
                "keyvault_isolated_namespace",
                &self.keyvault_isolated_namespace.as_ref().map(|_| "[SET]"),
            )
            .field("has_probe_harness", &self.probe_harness.is_some())
            .field(
                "has_external_browser_port",
                &self.external_browser_port.is_some(),
            )
            .field("log_level_summary", &self.log_level_summary)
            .finish_non_exhaustive()
    }
}

impl HeadlessHostConfig {
    /// 构建指定路径的默认无头守护启动配置（接入三平台 P-256 密钥保管）。
    ///
    /// # Errors
    ///
    /// 内置驱动目录存在冲突时返回 [`HostStartError::Runtime`]。
    pub fn for_paths(paths: HostPaths) -> Result<Self, HostStartError> {
        let allow_linux_keyfile_fallback =
            resolve_allow_linux_keyfile_fallback(&paths.data_dir, false);
        let storage_policy = load_storage_ops_config(&paths.data_dir);
        Ok(Self {
            paths,
            node_id: String::new(),
            policy: SessionResourcePolicy::standard(),
            harness_registry: HarnessRegistryConfig::from_env()?,
            harness_request_timeout: Duration::from_secs(30),
            harness_turn_idle_timeout: Duration::from_secs(600),
            harness_approval_timeout: None,
            harness_soft_cancel_grace_timeout: Duration::from_secs(10),
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::Inherit,
            bind_local_ipc: true,
            ephemeral_blob_purge_interval: Duration::from_secs(60),
            idle_maintenance_interval: Duration::from_secs(300),
            idle_maintenance_max_pages: 256,
            idle_reclaim_override: None,
            shared_server_idle_reclaim_override: None,
            trusted_desktop_executables: None,
            login_env_provider: None,
            keyvault_prefer_hardware: true,
            allow_linux_keyfile_fallback,
            keyvault_isolated_namespace: None,
            remote_gateway_config: RemoteGatewayConfig::default(),
            min_pairing_ttl_seconds: None,
            storage_policy,
            auto_compact_interval_override: None,
            native_harness_dir_overrides: None,
            probe_harness: None,
            external_browser_port: None,
            log_level_summary: recorded_effective_log_level_summary(),
        })
    }
}

/// 宿主启动阶段错误。
#[derive(Debug)]
pub enum HostStartError {
    /// 平台目录、锁或本机通道绑定错误。
    Platform(auriga_platform::PlatformError),
    /// 核心控制面数据库打开或迁移错误。
    ControlStore(ControlStoreInitError),
    /// 运行时状态初始化错误。
    Runtime(String),
}

impl fmt::Display for HostStartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Platform(err) => write!(f, "宿主平台初始化失败：{err}"),
            Self::ControlStore(err) => write!(f, "控制面数据库初始化失败：{err}"),
            Self::Runtime(msg) => write!(f, "宿主运行时初始化失败：{msg}"),
        }
    }
}

impl std::error::Error for HostStartError {}

impl From<auriga_platform::PlatformError> for HostStartError {
    fn from(value: auriga_platform::PlatformError) -> Self {
        Self::Platform(value)
    }
}

impl From<ControlStoreInitError> for HostStartError {
    fn from(value: ControlStoreInitError) -> Self {
        Self::ControlStore(value)
    }
}

impl From<RegistrationError> for HostStartError {
    fn from(value: RegistrationError) -> Self {
        Self::Runtime(format!("驱动目录装配失败：{value}"))
    }
}

/// 宿主限时停机等待结果的脱敏分类。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostShutdownOutcome {
    /// 尚未观测到限时等待终态，或停机仍在进行中。
    #[default]
    Pending,
    /// 停机任务正常完成。
    Completed,
    /// 等待达到调用方超时上限，后台停机任务仍继续收束。
    WaitTimeout,
    /// 后台停机任务异常结束（仅保留安全分类，严禁包含 panic 或错误原文）。
    TaskFailed(HostShutdownTaskErrorKind),
}

impl HostShutdownOutcome {
    /// 返回用于结构化日志的稳定脱敏分类标识。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Completed => "completed",
            Self::WaitTimeout => "wait_timeout",
            Self::TaskFailed(kind) => kind.as_str(),
        }
    }
}

/// 后台停机异步任务异常退出的安全错误分类（不含敏感正文）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostShutdownTaskErrorKind {
    /// 后台停机任务发生 panic。
    Panicked,
    /// 后台停机任务被取消或中止。
    Cancelled,
    /// 其他未归类的任务连接错误。
    Other,
}

impl HostShutdownTaskErrorKind {
    /// 仅依据 `JoinError` 状态标志分类，绝不提取或格式化异常正文。
    fn from_join_error(err: &tokio::task::JoinError) -> Self {
        if err.is_panic() {
            Self::Panicked
        } else if err.is_cancelled() {
            Self::Cancelled
        } else {
            Self::Other
        }
    }

    /// 返回用于结构化日志的稳定脱敏错误分类。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panicked => "task_panicked",
            Self::Cancelled => "task_cancelled",
            Self::Other => "task_other",
        }
    }
}

/// 宿主五步停机的分阶段脱敏诊断快照（仅含结果分类、阶段编号、布尔结果与毫秒计数）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostShutdownDiagnostics {
    /// 最近一次限时停机等待或停机收敛的脱敏结果分类。
    pub outcome: HostShutdownOutcome,
    /// 最近一次 `shutdown_with_timeout` 调用的等待耗时（毫秒）。
    pub wait_elapsed_ms: Option<u64>,
    /// 最近一次 `shutdown_with_timeout` 调用的超时上限（毫秒）。
    pub wait_limit_ms: Option<u64>,
    /// 最近进入的停机阶段编号（`0` 表示尚未进入，`1..=5` 对应五步停机）。
    pub current_step: u8,
    /// 当前未完成阶段自进入以来的耗时（毫秒；正常完成后为 `None`，任务异常结束时冻结）。
    pub current_step_elapsed_ms: Option<u64>,
    /// Step 3 内当前所处子阶段（`"git_wait"` / `"sessions"` / `"harness"` / `"registry"` / `"done"`）。
    pub step3_substage: Option<&'static str>,
    /// Step 3 当前未完成子阶段自进入以来的耗时（毫秒；完成后为 `None`，任务异常结束时冻结）。
    pub step3_substage_elapsed_ms: Option<u64>,
    /// 五步停机是否已全部完成。
    pub completed: bool,
    /// Step 1..=5 各阶段完成耗时（毫秒，`None` 表示尚未完成该阶段）。
    pub step_ms: [Option<u64>; 5],
    /// Step 3 等待 Git 工作区主机空闲耗时（毫秒）。
    pub step3_git_wait_ms: Option<u64>,
    /// Step 3 收敛全部 `SessionActor` 耗时（毫秒）。
    pub step3_sessions_ms: Option<u64>,
    /// Step 3 关闭多驱动适配器与共享守护耗时（毫秒）。
    pub step3_harness_ms: Option<u64>,
    /// Step 3 等待受管进程注册表排空耗时（毫秒）。
    pub step3_wait_registry_ms: Option<u64>,
    /// Step 4 快照写队列 `drain_timeout(5s)` 是否成功。
    pub step4_drain_ok: Option<bool>,
    /// Step 4 `TranscriptStore::shutdown()` 是否成功。
    pub step4_store_shutdown_ok: Option<bool>,
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[derive(Default)]
struct ShutdownDiagnosticsState {
    diag: HostShutdownDiagnostics,
    current_step_started: Option<Instant>,
    step3_substage_started: Option<Instant>,
}

impl ShutdownDiagnosticsState {
    fn snapshot(&self) -> HostShutdownDiagnostics {
        let mut snap = self.diag.clone();
        if let Some(started) = self.current_step_started {
            snap.current_step_elapsed_ms = Some(duration_ms(started.elapsed()));
        }
        if let Some(started) = self.step3_substage_started {
            snap.step3_substage_elapsed_ms = Some(duration_ms(started.elapsed()));
        }
        snap
    }

    fn enter_step(&mut self, step: u8) {
        self.diag.current_step = step;
        self.diag.current_step_elapsed_ms = None;
        self.current_step_started = Some(Instant::now());
    }

    fn finish_step(&mut self, idx: usize, started: Instant) {
        self.diag.step_ms[idx] = Some(duration_ms(started.elapsed()));
        self.diag.current_step_elapsed_ms = None;
        self.current_step_started = None;
    }

    fn enter_step3_substage(&mut self, substage: &'static str) {
        self.diag.step3_substage = Some(substage);
        self.diag.step3_substage_elapsed_ms = None;
        self.step3_substage_started = Some(Instant::now());
    }

    fn finish_step3_git_wait(&mut self, started: Instant) {
        self.diag.step3_git_wait_ms = Some(duration_ms(started.elapsed()));
        self.enter_step3_substage("sessions");
    }

    fn finish_step3_sessions(&mut self, started: Instant) {
        self.diag.step3_sessions_ms = Some(duration_ms(started.elapsed()));
        self.enter_step3_substage("harness");
    }

    fn finish_step3_harness(&mut self, started: Instant) {
        self.diag.step3_harness_ms = Some(duration_ms(started.elapsed()));
        self.enter_step3_substage("registry");
    }

    fn finish_step3_registry(&mut self, started: Instant) {
        self.diag.step3_wait_registry_ms = Some(duration_ms(started.elapsed()));
        self.diag.step3_substage = Some("done");
        self.diag.step3_substage_elapsed_ms = None;
        self.step3_substage_started = None;
    }

    fn record_step4_results(&mut self, drain_ok: bool, store_ok: bool) {
        self.diag.step4_drain_ok = Some(drain_ok);
        self.diag.step4_store_shutdown_ok = Some(store_ok);
    }

    fn mark_completed(&mut self) {
        self.diag.completed = true;
        self.diag.outcome = HostShutdownOutcome::Completed;
        self.diag.current_step_elapsed_ms = None;
        self.diag.step3_substage_elapsed_ms = None;
        self.current_step_started = None;
        self.step3_substage_started = None;
    }

    fn record_wait_completed(&mut self, elapsed: Duration, limit: Duration) {
        self.diag.outcome = HostShutdownOutcome::Completed;
        self.diag.wait_elapsed_ms = Some(duration_ms(elapsed));
        self.diag.wait_limit_ms = Some(duration_ms(limit));
    }

    fn record_wait_timeout(
        &mut self,
        elapsed: Duration,
        limit: Duration,
    ) -> HostShutdownDiagnostics {
        self.diag.outcome = HostShutdownOutcome::WaitTimeout;
        self.diag.wait_elapsed_ms = Some(duration_ms(elapsed));
        self.diag.wait_limit_ms = Some(duration_ms(limit));
        self.snapshot()
    }

    fn record_task_failed(
        &mut self,
        kind: HostShutdownTaskErrorKind,
        elapsed: Duration,
        limit: Duration,
    ) -> HostShutdownDiagnostics {
        self.diag.outcome = HostShutdownOutcome::TaskFailed(kind);
        self.diag.wait_elapsed_ms = Some(duration_ms(elapsed));
        self.diag.wait_limit_ms = Some(duration_ms(limit));
        if let Some(started) = self.current_step_started.take() {
            self.diag.current_step_elapsed_ms = Some(duration_ms(started.elapsed()));
        }
        if let Some(started) = self.step3_substage_started.take() {
            self.diag.step3_substage_elapsed_ms = Some(duration_ms(started.elapsed()));
        }
        self.snapshot()
    }
}

/// 跨平台无头守护宿主运行时实例。
pub struct HeadlessHost {
    git_host: Arc<auriga_workspace::GitHost>,
    paths: HostPaths,
    node_id: String,
    identity_fingerprint: String,
    key_protection_level: KeyProtectionLevel,
    endpoint: LocalOwnerEndpoint,
    blob_ingress_endpoint: LocalOwnerEndpoint,
    control_store: Arc<SqliteControlStore>,
    transcript_store: Option<Arc<TranscriptStore>>,
    #[cfg(feature = "test-support")]
    test_reader: Arc<HostSnapshotReadAdapter>,
    snapshot_write_adapter: Arc<HostSnapshotWriteAdapter>,
    #[cfg_attr(
        not(feature = "test-support"),
        expect(dead_code, reason = "节点持有实例生命周期，只有测试读取内部句柄")
    )]
    blob_lease_adapter: Arc<HostBlobLeaseAdapter>,
    _recovery: Recovery,
    process_registry: Arc<ManagedProcessRegistry>,
    harness_adapter: Arc<HostHarnessAdapter>,
    #[cfg_attr(
        not(feature = "test-support"),
        expect(dead_code, reason = "节点持有实例生命周期，只有测试读取内部句柄")
    )]
    trust: Arc<TrustGate>,
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    remote_gateway: Arc<HostRemoteGatewayController>,
    shutdown_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
    env_cancel_flag: Arc<AtomicBool>,
    dir_lock: Mutex<Option<DirectoryLock>>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
    blob_ingress_thread: Mutex<Option<JoinHandle<()>>>,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    bg_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    shutdown_waiter: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    shutdown_gate: tokio::sync::Mutex<()>,
    shutdown_started: AtomicBool,
    shutdown_completed: AtomicBool,
    shutdown_diag: Mutex<ShutdownDiagnosticsState>,
}

impl HeadlessHost {
    /// 按架构初始化顺序启动无头守护宿主（默认使用真实平台节点密钥与 [`P256DeviceSignatureVerifier`]，必须在 Tokio 运行时上下文内调用）。
    ///
    /// # Errors
    ///
    /// 当数据目录被其他存活宿主独占、系统环境不合法、平台密钥保管不可用（如 Linux 无密钥环且未显式允许降级）
    /// 或 `control.db` 初始化失败时立即拒启并返回 [`HostStartError`]。
    pub fn start(config: HeadlessHostConfig) -> Result<Self, HostStartError> {
        Self::start_inner(config, None)
    }

    /// 按架构初始化顺序并以显式设备签名核验器启动无头守护宿主（必须在 Tokio 运行时上下文内调用）。
    ///
    /// # Errors
    ///
    /// 当数据目录被其他存活宿主独占、系统环境不合法、平台密钥保管不可用或 `control.db` 初始化失败时立即拒启并返回 [`HostStartError`]。
    #[cfg(feature = "test-support")]
    pub fn start_with_device_verifier(
        config: HeadlessHostConfig,
        verifier: Box<dyn DeviceSignatureVerifier>,
    ) -> Result<Self, HostStartError> {
        Self::start_inner(config, Some(verifier))
    }

    fn startup_endpoints(
        config: &HeadlessHostConfig,
    ) -> Result<(Handle, LocalOwnerEndpoint, LocalOwnerEndpoint), HostStartError> {
        let handle = Handle::try_current()
            .map_err(|err| HostStartError::Runtime(format!("缺少活跃 Tokio 运行时：{err}")))?;
        let data_dir = &config.paths.data_dir;
        Ok((
            handle,
            LocalOwnerEndpoint::for_data_dir(data_dir)?,
            blob_ingress_endpoint_for_data_dir(data_dir)?,
        ))
    }

    fn start_inner(
        config: HeadlessHostConfig,
        verifier_override: Option<Box<dyn DeviceSignatureVerifier>>,
    ) -> Result<Self, HostStartError> {
        // 每次尝试只消费本次装配，拒启也不能把它留给同线程的另一个宿主。
        #[cfg(feature = "test-support")]
        let extension_probe = super::extensions::probe::take_next();
        let (rt_handle, endpoint, blob_ingress_endpoint) = Self::startup_endpoints(&config)?;
        let persist = init_host_persistence(&config, &endpoint)?;

        let (trust, node_id, identity_fingerprint, key_protection_level, node_key_signer) =
            init_trust_and_signer(&config, &persist, verifier_override)?;

        let process_registry = ManagedProcessRegistry::new();
        let recovery = Recovery::start(&process_registry)?;
        let stop_flag = Arc::new(AtomicBool::new(false));
        let env_cancel_flag = Arc::new(AtomicBool::new(false));
        let (login_env_provider, harness_adapter) =
            build_harness_and_env(&process_registry, &env_cancel_flag, &config, &persist)?;
        // 宿主持有独占 DirectoryLock 且尚未装配控制面/活跃会话前，触发插件一次性启动清理钩子。
        #[cfg(feature = "test-support")]
        if let Some(p) = &extension_probe {
            p.register_drivers(&harness_adapter);
        }
        notify_start(&harness_adapter, &persist.dir_lock, &config.paths.data_dir);

        let assembly_inputs = HostRuntimeAssemblyInputs::from_config(
            &config,
            &node_id,
            key_protection_level,
            &identity_fingerprint,
        );
        let (assembled, remote_gateway) = assemble_host_control_plane(
            assembly_inputs,
            config.remote_gateway_config,
            &persist,
            &trust,
            node_key_signer,
            Arc::clone(&login_env_provider),
            &process_registry,
            &harness_adapter,
            config.probe_harness.clone(),
        );
        let extensions = super::extensions::prepare(
            &assembled.app,
            persist.control_store.clone(),
            &assembled.shutdown_token,
            #[cfg(feature = "test-support")]
            extension_probe,
        );
        // 优先绑定并监听本机 Owner 通道与 Blob 上行旁路，然后再异步后台预热登录环境快照。
        #[cfg(feature = "test-support")]
        let test_reader = persist.snapshot_read_adapter.clone();
        let listeners = bind_listeners_or_cleanup(
            config.bind_local_ipc,
            &endpoint,
            &blob_ingress_endpoint,
            &process_registry,
            &assembled.app,
            &assembled.registry,
            &assembled.shutdown_token,
            &stop_flag,
            &env_cancel_flag,
            &assembled.conn_threads,
            &assembled.bg_tasks,
            rt_handle,
            persist,
        )?;

        assembled.start_background(&login_env_provider, extensions);

        let host = Self {
            paths: config.paths,
            node_id,
            identity_fingerprint,
            key_protection_level,
            endpoint,
            blob_ingress_endpoint,
            control_store: listeners.control_store,
            transcript_store: listeners.transcript_store,
            #[cfg(feature = "test-support")]
            test_reader,
            snapshot_write_adapter: listeners.snapshot_write_adapter,
            blob_lease_adapter: listeners.blob_lease_adapter,
            _recovery: recovery,
            process_registry,
            harness_adapter,
            trust,
            git_host: assembled.git_host,
            app: assembled.app,
            registry: assembled.registry,
            remote_gateway,
            shutdown_token: assembled.shutdown_token,
            stop_flag,
            env_cancel_flag,
            dir_lock: Mutex::new(Some(listeners.dir_lock)),
            accept_thread: Mutex::new(listeners.accept_thread),
            blob_ingress_thread: Mutex::new(listeners.blob_ingress_thread),
            conn_threads: assembled.conn_threads,
            bg_tasks: assembled.bg_tasks,
            shutdown_waiter: tokio::sync::Mutex::new(None),
            shutdown_gate: tokio::sync::Mutex::new(()),
            shutdown_started: AtomicBool::new(false),
            shutdown_completed: AtomicBool::new(false),
            shutdown_diag: Mutex::new(ShutdownDiagnosticsState::default()),
        };
        host.report_started();
        Ok(host)
    }
    fn report_started(&self) {
        #[cfg(windows)]
        let data_dir = auriga_platform::redaction::Redacted::new(&self.paths.data_dir);
        #[cfg(not(windows))]
        let data_dir = self.paths.data_dir.display();
        info!(
            endpoint = %self.endpoint.as_display_path(),
            blob_ingress_endpoint = %self.blob_ingress_endpoint.as_display_path(),
            data_dir = %data_dir,
            node_id = %self.node_id,
            key_protection = ?self.key_protection_level,
            "Auriga 无头守护宿主初始化完成"
        );
    }

    /// 返回当前宿主目录布局。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn paths(&self) -> &HostPaths {
        &self.paths
    }

    /// 返回当前宿主权威节点 `nodeId`。
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// 返回当前节点身份 P-256 SPKI 公钥的 64 位小写十六进制 SHA-256 指纹。
    #[must_use]
    pub fn identity_fingerprint(&self) -> &str {
        &self.identity_fingerprint
    }

    /// 返回当前生效的节点密钥保管保护级别。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn key_protection_level(&self) -> KeyProtectionLevel {
        self.key_protection_level
    }

    /// 在宿主测试中精确控制已准入但尚未运行的任务。
    #[cfg(feature = "test-support")]
    #[must_use]
    pub const fn workspace_git_host(&self) -> &Arc<auriga_workspace::GitHost> {
        &self.git_host
    }

    /// 返回当前绑定的本机 Owner 通道端点。
    #[must_use]
    pub const fn endpoint(&self) -> &LocalOwnerEndpoint {
        &self.endpoint
    }

    /// 返回当前绑定的本机 `Blob` 上行旁路端点。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn blob_ingress_endpoint(&self) -> &LocalOwnerEndpoint {
        &self.blob_ingress_endpoint
    }

    /// 返回控制面应用门面引用。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn app(&self) -> &Arc<ControlPlaneApp> {
        &self.app
    }

    /// 返回连接注册表引用。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn connection_registry(&self) -> &Arc<ConnectionRegistry> {
        &self.registry
    }

    #[cfg(feature = "test-support")]
    pub fn set_history_delivery_hook(&self, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
        if let Ok(mut h) = self.test_reader.before_delivery.lock() {
            *h = hook;
        }
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn wait_for_snapshot_writer(&self, timeout: Duration) -> bool {
        self.snapshot_write_adapter.wait_queue_synced(timeout)
    }
    /// 返回可选 `TranscriptStore` 句柄引用（仅当初始化未损坏降级时存在）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn transcript_store(&self) -> Option<&Arc<TranscriptStore>> {
        self.transcript_store.as_ref()
    }

    /// 返回控制面 SQLite 存储句柄引用。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn control_store(&self) -> &Arc<SqliteControlStore> {
        &self.control_store
    }

    /// 返回下行 Harness 适配器（支持测试覆盖桩路径）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn harness_adapter(&self) -> &Arc<HostHarnessAdapter> {
        &self.harness_adapter
    }

    /// 返回受管进程树注册表。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.process_registry
    }

    /// 返回唯一信任闸门引用（供测试及配对准入控制使用）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn trust_gate(&self) -> &Arc<TrustGate> {
        &self.trust
    }

    /// 返回临时 `Blob` 租约旁路适配器引用。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn blob_lease_adapter(&self) -> &Arc<HostBlobLeaseAdapter> {
        &self.blob_lease_adapter
    }

    /// 返回远程纯协议网关热插拔控制器引用。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn remote_gateway(&self) -> &Arc<HostRemoteGatewayController> {
        &self.remote_gateway
    }

    /// 开启一条直接接入本宿主控制面的进程内双工测试/内部通道。
    #[must_use]
    pub fn open_in_process_channel(
        &self,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        embedded::open(self.shutdown_started.load(Ordering::Acquire), || {
            open_in_process_channel(
                Arc::clone(&self.app),
                Arc::clone(&self.registry),
                self.shutdown_token.child_token(),
            )
        })
    }

    /// 以已由 `TrustGate` 预授权的不可伪造 [`ConnectionGrant`] 开启受控协议通道（测试多客户端协同专用）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn open_pre_authorized_channel(
        &self,
        grant: ConnectionGrant,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        let (client_tx, server_rx) = mpsc::channel(64);
        let (server_tx, client_rx) = mpsc::channel(64);
        let app = Arc::clone(&self.app);
        let registry = Arc::clone(&self.registry);
        let cancel = self.shutdown_token.child_token();
        tokio::spawn(async move {
            serve_connection(
                app,
                registry,
                IngressPeerAuth::PreAuthorized(grant),
                server_rx,
                server_tx,
                cancel,
            )
            .await;
        });
        (client_tx, client_rx)
    }

    /// 受控测试旁路：按已授权 [`ConnectionGrant`] 的权威 `client_id` 暂存临时上行 `Blob`。
    ///
    /// # Errors
    ///
    /// 当授权缺少会话写权限、参数超限、标识冲突或底层存储不可用时返回 [`ContractErrorCategory`]。
    #[cfg(feature = "test-support")]
    pub async fn stage_ephemeral_blob_for_grant(
        &self,
        grant: &ConnectionGrant,
        blob_id: String,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let Some(write) = grant.write_token() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        self.app
            .stage_ephemeral_blob(
                self.app.lease_owner(grant),
                write,
                blob_id,
                media_type,
                bytes,
                expires_at_ms,
            )
            .await
    }

    /// 受控测试的显式时间认领，和上传使用同一宿主当前组。
    ///
    /// # Errors
    /// 授权失效、租约已过期或不在当前组时拒绝。
    #[cfg(feature = "test-support")]
    pub fn claim_for_grant_for_test(
        &self,
        grant: &ConnectionGrant,
        ids: &[String],
        sid: &str,
        now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.app.claim_for_grant(grant, ids, sid, now_ms)
    }

    /// 单次通知本宿主下一次合法本机上传即将读取正文。无正文、身份或文件信息。
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn watch_local_blob_body_for_test(&self) -> std::sync::mpsc::Receiver<()> {
        self.app.watch_local_blob_body()
    }

    /// 阻塞运行宿主主循环，直至通过 `HostShutdown` 或外部 `os_signal` 触发停机，随后完成五步确定性退出。
    pub async fn run_until_shutdown<F>(&self, os_signal: F)
    where
        F: std::future::Future<Output = ()>,
    {
        let ctrl_trigger = self.app.shutdown_trigger();
        tokio::select! {
            () = ctrl_trigger.cancelled() => {
                info!("收到控制面 HostShutdown 指令，准备停机");
                // 让出短暂调度时间，确保 HostShutdown CommandResult 先入站写出后再触发停机广播。
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            () = os_signal => {
                info!("收到系统终止信号，准备停机");
            }
        }
        self.shutdown().await;
    }

    #[cfg(any(test, feature = "test-support"))]
    fn shutdown_diagnostics_snapshot(&self) -> HostShutdownDiagnostics {
        self.shutdown_diag
            .lock()
            .map(|g| g.snapshot())
            .unwrap_or_default()
    }

    /// 返回宿主五步停机的分阶段脱敏诊断快照（测试辅助）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn shutdown_diagnostics_for_test(&self) -> HostShutdownDiagnostics {
        self.shutdown_diagnostics_snapshot()
    }

    fn log_shutdown_failure(
        diag: &HostShutdownDiagnostics,
        snapshot: &auriga_platform::process::spawner::Snapshot,
        error_kind: &'static str,
        message: &'static str,
    ) {
        warn!(
            outcome = diag.outcome.as_str(),
            error_kind,
            elapsed_ms = diag.wait_elapsed_ms.unwrap_or(u64::MAX),
            limit_ms = diag.wait_limit_ms.unwrap_or(u64::MAX),
            current_step = diag.current_step,
            current_step_elapsed_ms = ?diag.current_step_elapsed_ms,
            step3_substage = ?diag.step3_substage,
            step3_substage_elapsed_ms = ?diag.step3_substage_elapsed_ms,
            completed = diag.completed,
            step_ms = ?diag.step_ms,
            step3_git_wait_ms = ?diag.step3_git_wait_ms,
            step3_sessions_ms = ?diag.step3_sessions_ms,
            step3_harness_ms = ?diag.step3_harness_ms,
            step3_wait_registry_ms = ?diag.step3_wait_registry_ms,
            step4_drain_ok = ?diag.step4_drain_ok,
            step4_store_shutdown_ok = ?diag.step4_store_shutdown_ok,
            process_snapshot = ?snapshot,
            "{message}"
        );
    }

    /// 截止时间仅限制等待，收束任务持有实例直到真正完成。
    /// # Errors
    /// 等待超时或后台停机任务异常结束时返回本实例仍在处置的资源摘要；
    /// 具体安全错误分类与阶段耗时记录在停机诊断快照和脱敏告警日志中。
    pub async fn shutdown_with_timeout(
        self: &Arc<Self>,
        limit: Duration,
    ) -> Result<(), Box<auriga_platform::process::spawner::Snapshot>> {
        let started = std::time::Instant::now();
        self.git_host.close();
        self.process_registry.close_scope();
        let wait = async {
            let mut guard = self.shutdown_waiter.lock().await;
            if self.shutdown_completed.load(Ordering::Acquire) {
                return Ok(());
            }
            let handle = guard.get_or_insert_with(|| {
                let host = Arc::clone(self);
                tokio::spawn(async move {
                    host.shutdown().await;
                })
            });
            let result = handle.await;
            guard.take();
            result
        };
        match tokio::time::timeout(limit, wait).await {
            Ok(Ok(())) => {
                let elapsed = started.elapsed();
                if let Ok(mut state) = self.shutdown_diag.lock() {
                    state.record_wait_completed(elapsed, limit);
                }
                Ok(())
            }
            Ok(Err(join_err)) => {
                let kind = HostShutdownTaskErrorKind::from_join_error(&join_err);
                let elapsed = started.elapsed();
                let snapshot = self.process_registry.snapshot();
                let diag = self
                    .shutdown_diag
                    .lock()
                    .map(|mut state| state.record_task_failed(kind, elapsed, limit))
                    .unwrap_or_default();
                Self::log_shutdown_failure(
                    &diag,
                    &snapshot,
                    kind.as_str(),
                    "宿主 shutdown_with_timeout 后台停机任务异常完成",
                );
                Err(Box::new(snapshot))
            }
            Err(_elapsed) => {
                let elapsed = started.elapsed();
                let snapshot = self.process_registry.snapshot();
                let diag = self
                    .shutdown_diag
                    .lock()
                    .map(|mut state| state.record_wait_timeout(elapsed, limit))
                    .unwrap_or_default();
                Self::log_shutdown_failure(
                    &diag,
                    &snapshot,
                    "wait_timeout",
                    "宿主 shutdown_with_timeout 等待超时",
                );
                Err(Box::new(snapshot))
            }
        }
    }

    fn mark_shutdown_step(&self, step: u8) {
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.enter_step(step);
        }
    }

    fn finish_shutdown_step(&self, idx: usize, started: std::time::Instant) {
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.finish_step(idx, started);
        }
    }

    async fn shutdown_listeners_and_connections(&self) {
        // Step 1: 停止受理新连接并立即唤醒主本机监听、Blob 上行旁路监听与远程网关监听器。
        self.mark_shutdown_step(1);
        let step1_start = std::time::Instant::now();
        self.remote_gateway.stop_accepting().await;
        self.stop_flag.store(true, Ordering::Release);
        self.env_cancel_flag.store(true, Ordering::Release);
        LocalOwnerListener::wake_for_shutdown(&self.endpoint, &self.stop_flag);
        LocalOwnerListener::wake_for_shutdown(&self.blob_ingress_endpoint, &self.stop_flag);
        let accept_join = self.accept_thread.lock().ok().and_then(|mut g| g.take());
        let blob_join = self
            .blob_ingress_thread
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(handle) = accept_join {
            let _ = tokio::task::spawn_blocking(move || handle.join()).await;
        }
        if let Some(handle) = blob_join {
            let _ = tokio::task::spawn_blocking(move || handle.join()).await;
        }
        self.finish_shutdown_step(0, step1_start);

        // Step 2: 广播停机取消令牌并在宽限窗口内等待各通道送出 Goodbye 并排空注销（含远程 WSS）。
        self.mark_shutdown_step(2);
        let step2_start = std::time::Instant::now();
        self.registry.begin_shutdown();
        #[cfg(feature = "test-support")]
        self.registry.sample("global", 0, 0);
        self.shutdown_token.cancel();
        let bg_joins = self
            .bg_tasks
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for task in bg_joins {
            let _ = task.await;
        }
        self.registry
            .broadcast_goodbye_and_drain(
                auriga_protocol::DisconnectReason::HostShutdown,
                Duration::from_secs(1),
            )
            .await;
        self.remote_gateway
            .drain_and_close(Duration::from_secs(1))
            .await;
        let conn_joins = self
            .conn_threads
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if !conn_joins.is_empty() {
            let _ = tokio::task::spawn_blocking(move || {
                for handle in conn_joins {
                    let _ = handle.join();
                }
            })
            .await;
        }
        self.finish_shutdown_step(1, step2_start);
    }

    async fn shutdown_stores_and_lock(&self) {
        // Step 4: 排空 SnapshotWriteAdapter FIFO 队列，并关闭 TranscriptStore 专用写线程。
        self.mark_shutdown_step(4);
        let step4_start = std::time::Instant::now();
        let sink = Arc::clone(&self.snapshot_write_adapter);
        let ts = self.transcript_store.clone();
        let step4_res = tokio::task::spawn_blocking(move || {
            let drain_ok = sink.drain_timeout(Duration::from_secs(5)).is_ok();
            if !drain_ok {
                warn!("展示队列未完成排空，保留恢复标记");
            }
            let store_ok = ts.is_none_or(|store| {
                let ok = store.shutdown().is_ok();
                if !ok {
                    warn!("展示写线程未确认全部提交");
                }
                ok
            });
            (drain_ok, store_ok)
        })
        .await;
        if let Ok((drain_ok, store_ok)) = step4_res
            && let Ok(mut state) = self.shutdown_diag.lock()
        {
            state.record_step4_results(drain_ok, store_ok);
        }
        self.finish_shutdown_step(3, step4_start);

        // Step 5: 排空关闭 ControlStore 独占单写线程并释放文件目录锁。
        self.mark_shutdown_step(5);
        let step5_start = std::time::Instant::now();
        let cs = Arc::clone(&self.control_store);
        let _ = tokio::task::spawn_blocking(move || cs.shutdown()).await;
        if let Ok(mut guard) = self.dir_lock.lock() {
            guard.take();
        }
        self.finish_shutdown_step(4, step5_start);
    }

    /// 严格按架构五步顺序执行确定性停机（幂等可重入）：
    /// 1. 停止受理新连接并唤醒监听器退出；
    /// 2. 触发全局停机广播，向活跃连接发送 `Goodbye(HostShutdown)` 并等待排空；
    /// 3. 收敛全部 `SessionActor` 并整树终止回收受管子进程组；
    /// 4. 排空快照 FIFO 队列并退出 `TranscriptStore`（同步清理干净脏标）；
    /// 5. 退出 `SqliteControlStore` 并释放目录独占锁。
    pub async fn shutdown(&self) {
        let _shutdown = self.shutdown_gate.lock().await;
        if self.shutdown_completed.load(Ordering::Acquire) {
            return;
        }

        self.git_host.close();
        self.shutdown_started.store(true, Ordering::Release);
        self.process_registry.close_scope();
        self.shutdown_listeners_and_connections().await;

        // Step 3: 收敛全部 SessionActor 并调用各自 HarnessSessionHandle::shutdown() 回收整树进程，同时排空多驱动后端缓存与共享守护句柄。
        self.mark_shutdown_step(3);
        let step3_start = std::time::Instant::now();

        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.enter_step3_substage("git_wait");
        }
        let git_start = std::time::Instant::now();
        let host = self.git_host.clone();
        let _ = tokio::task::spawn_blocking(move || host.wait_idle()).await;
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.finish_step3_git_wait(git_start);
        }

        let sessions_start = std::time::Instant::now();
        self.app.shutdown_sessions().await;
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.finish_step3_sessions(sessions_start);
        }

        let harness_start = std::time::Instant::now();
        self.harness_adapter.shutdown().await;
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.finish_step3_harness(harness_start);
        }

        let wait_reg_start = std::time::Instant::now();
        while !self.process_registry.snapshot().drained() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.finish_step3_registry(wait_reg_start);
        }
        self.finish_shutdown_step(2, step3_start);

        self.shutdown_stores_and_lock().await;
        if let Ok(mut state) = self.shutdown_diag.lock() {
            state.mark_completed();
        }
        self.shutdown_completed.store(true, Ordering::Release);
        info!("Auriga 无头守护宿主已完成五步确定性停机");
    }
}

impl Drop for HeadlessHost {
    fn drop(&mut self) {
        if !self.shutdown_completed.load(Ordering::Acquire) {
            self.git_host.close();
            self.process_registry.close_scope();
            self.remote_gateway.cancel_now();
            self.harness_adapter.cancel_shared_daemon_now();
            self.stop_flag.store(true, Ordering::Release);
            self.env_cancel_flag.store(true, Ordering::Release);
            LocalOwnerListener::wake_for_shutdown(&self.endpoint, &self.stop_flag);
            LocalOwnerListener::wake_for_shutdown(&self.blob_ingress_endpoint, &self.stop_flag);
            self.registry.begin_shutdown();
            self.shutdown_token.cancel();
            if let Ok(mut guard) = self.bg_tasks.lock() {
                for task in std::mem::take(&mut *guard) {
                    task.abort();
                }
            }
            if let Some(handle) = self.accept_thread.lock().ok().and_then(|mut g| g.take()) {
                let _ = handle.join();
            }
            if let Some(handle) = self
                .blob_ingress_thread
                .lock()
                .ok()
                .and_then(|mut g| g.take())
            {
                let _ = handle.join();
            }
            if let Ok(mut guard) = self.conn_threads.lock() {
                for handle in std::mem::take(&mut *guard) {
                    let _ = handle.join();
                }
            }
            self.git_host.wait_idle();
            if !self.process_registry.snapshot().drained() {
                let registry = Arc::clone(&self.process_registry);
                let lock = self
                    .dir_lock
                    .get_mut()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                let sink = Arc::clone(&self.snapshot_write_adapter);
                let transcript = self.transcript_store.clone();
                let control = Arc::clone(&self.control_store);
                let release = move || {
                    while !registry.snapshot().drained() {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    sink.drain_and_shutdown();
                    if let Some(store) = transcript {
                        let _ = store.shutdown();
                    }
                    let _ = control.shutdown();
                    drop(lock);
                };
                defer_release(release);
                return;
            }
            self.snapshot_write_adapter.drain_and_shutdown();
            if let Some(store) = &self.transcript_store {
                let _ = store.shutdown();
            }
            let _ = self.control_store.shutdown();
            if let Ok(mut guard) = self.dir_lock.lock() {
                guard.take();
            }
        }
    }
}

// 回收线程无法创建时保留原闭包，在调用线程收束，防止提前释放目录锁。
fn defer_release(release: impl FnOnce() + Send + 'static) {
    let slot = Arc::new(Mutex::new(Some(release)));
    let worker = Arc::clone(&slot);
    if std::thread::Builder::new()
        .name("auriga-host-drain".into())
        .spawn(move || {
            if let Some(run) = worker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                run();
            }
        })
        .is_err()
        && let Some(run) = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    {
        run();
    }
}

fn notify_start(adapter: &HostHarnessAdapter, lock: &DirectoryLock, data_dir: &std::path::Path) {
    adapter.notify_host_started(&HostStartContext { lock, data_dir });
}

struct AcceptLoopContext {
    listener: LocalOwnerListener,
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
    rt_handle: Handle,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

fn run_ipc_accept_loop(mut ctx: AcceptLoopContext) {
    while !ctx.stop_flag.load(Ordering::Acquire) {
        match ctx.listener.accept_interruptible(&ctx.stop_flag) {
            Ok(Some((stream, peer))) => {
                spawn_ipc_connection(&ctx, stream, peer);
            }
            Ok(None) => break,
            Err(err) => {
                if ctx.stop_flag.load(Ordering::Acquire) {
                    break;
                }
                match err {
                    auriga_platform::PlatformError::PeerRejected { .. } => {
                        warn!("拒绝非法本机 Owner 通道连接: {err}");
                    }
                    other => {
                        // 单次客户端在内核读取对端凭据前秒断等瞬时 I/O 异常不得终止监听器或删除套接字。
                        warn!("本机 Owner 通道单次连接受理异常（保持监听）: {other}");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        }
    }
}

fn spawn_ipc_connection(
    ctx: &AcceptLoopContext,
    stream: LocalOwnerStream,
    peer: LocalPeerIdentity,
) {
    let Some(peer_uid) = OsUserId::new(peer.os_user_id) else {
        return;
    };
    let evidence = match resolve_peer_executable_path(peer.pid) {
        Ok(peer_executable) => LocalPeerEvidence::VerifiedDesktopPeer {
            user: peer_uid,
            peer_executable,
        },
        Err(_) => LocalPeerEvidence::OsPeerCredential(peer_uid),
    };
    let (in_tx, in_rx) = mpsc::channel::<ClientFrame>(64);
    let (out_tx, out_rx) = mpsc::channel::<ServerFrame>(256);
    let conn_cancel = ctx.shutdown_token.child_token();

    ctx.rt_handle.spawn(serve_connection(
        Arc::clone(&ctx.app),
        Arc::clone(&ctx.registry),
        IngressPeerAuth::Local(evidence),
        in_rx,
        out_tx,
        conn_cancel.clone(),
    ));

    let registry = Arc::clone(&ctx.registry);
    if let Ok(handle) = std::thread::Builder::new()
        .name("auriga-ipc-conn".to_owned())
        .spawn(move || {
            pump_local_owner_stream(
                stream,
                &in_tx,
                out_rx,
                || {
                    if conn_cancel.is_cancelled() {
                        registry.begin_shutdown();
                    }
                    registry.shutdown_deadline()
                },
                #[cfg(feature = "test-support")]
                |at, stage, a, b| registry.sample_at(at, stage, a, b),
            );
            #[cfg(feature = "test-support")]
            registry.sample("closed", 0, 0);
        })
        && let Ok(mut guard) = ctx.conn_threads.lock()
    {
        guard.retain(|h| !h.is_finished());
        guard.push(handle);
    }
}

type InitializedTrustBundle = (
    Arc<TrustGate>,
    String,
    String,
    KeyProtectionLevel,
    Arc<dyn NodeKeySigner>,
);

fn init_trust_and_signer(
    config: &HeadlessHostConfig,
    persist: &HostPersistenceState,
    verifier_override: Option<Box<dyn DeviceSignatureVerifier>>,
) -> Result<InitializedTrustBundle, HostStartError> {
    let verifier = verifier_override.unwrap_or_else(|| {
        Box::new(P256DeviceSignatureVerifier::new(
            persist.node_id.clone(),
            persist.signing_key.metadata().fingerprint_sha256.clone(),
        ))
    });
    let trusted_desktop_executables =
        resolve_trusted_desktop_executables(config.trusted_desktop_executables.as_deref());
    let trust = init_trust_gate(verifier, trusted_desktop_executables)?;
    load_initial_trust_ledger(persist, &trust)?;

    let node_id = persist.node_id.clone();
    let identity_fingerprint = persist.signing_key.metadata().fingerprint_sha256.clone();
    let key_protection_level =
        map_key_protection_level(persist.signing_key.metadata().protection_level);
    let node_key_signer: Arc<dyn NodeKeySigner> = Arc::new(PlatformNodeKeySigner::new(
        node_id.clone(),
        Arc::clone(&persist.signing_key),
    ));
    Ok((
        trust,
        node_id,
        identity_fingerprint,
        key_protection_level,
        node_key_signer,
    ))
}

fn load_initial_trust_ledger(
    persist: &HostPersistenceState,
    trust: &TrustGate,
) -> Result<(), HostStartError> {
    let cleanup_persist = || {
        persist.snapshot_write_adapter.drain_and_shutdown();
        let _ = persist.control_store.shutdown();
        if let Some(ts) = persist.transcript_store.as_ref() {
            let _ = ts.shutdown();
        }
    };
    let stored_devices = match persist.control_store.list_paired_device_records() {
        Ok(records) => records,
        Err(err) => {
            cleanup_persist();
            return Err(HostStartError::Runtime(format!(
                "读取持久化信任账本失败：{err}"
            )));
        }
    };
    let load_report = match trust.load_verified_records(
        &persist.node_id,
        &persist.signing_key.metadata().spki_der,
        &stored_devices,
    ) {
        Ok(report) => report,
        Err(err) => {
            cleanup_persist();
            return Err(HostStartError::Runtime(format!(
                "初始化内存信任账本失败：{err:?}"
            )));
        }
    };
    if !load_report.tampered_notices.is_empty() {
        warn!(
            tampered_count = load_report.tampered_notices.len(),
            notices = ?load_report.tampered_notices,
            "检测到离线篡改或损坏的信任账本记录，已拒绝加载并保留原行供审计（请核查后重新配对批准）"
        );
    }

    let stored_push_targets = match persist.control_store.list_push_target_records() {
        Ok(records) => records,
        Err(err) => {
            cleanup_persist();
            return Err(HostStartError::Runtime(format!(
                "读取持久化推送绑定记录失败：{err}"
            )));
        }
    };
    let push_report = match trust.load_verified_push_targets(
        &persist.node_id,
        &persist.signing_key.metadata().spki_der,
        &stored_push_targets,
    ) {
        Ok(report) => report,
        Err(err) => {
            cleanup_persist();
            return Err(HostStartError::Runtime(format!(
                "初始化内存推送绑定表失败：{err:?}"
            )));
        }
    };
    if !push_report.tampered_notices.is_empty() {
        warn!(
            tampered_count = push_report.tampered_notices.len(),
            notices = ?push_report.tampered_notices,
            "检测到离线篡改或孤立无效的推送目标绑定记录，已拒绝加载并保留原行供审计"
        );
    }
    Ok(())
}

fn init_trust_gate(
    verifier: Box<dyn DeviceSignatureVerifier>,
    trusted_desktop_executables: Vec<PathBuf>,
) -> Result<Arc<TrustGate>, HostStartError> {
    let host_boot_id = generate_host_boot_id()?;
    let raw_uid = current_os_user_id()?;
    let owner_uid = OsUserId::new(raw_uid)
        .ok_or_else(|| HostStartError::Runtime("当前操作系统用户标识为空".to_owned()))?;
    Ok(Arc::new(
        TrustGate::new(host_boot_id, owner_uid, verifier)
            .with_trusted_desktop_executables(trusted_desktop_executables),
    ))
}

fn resolve_trusted_desktop_executables(explicit: Option<&[PathBuf]>) -> Vec<PathBuf> {
    if let Some(paths) = explicit {
        return paths
            .iter()
            .map(|p| canonicalize_workspace_path(p).unwrap_or_else(|_| p.clone()))
            .collect();
    }
    discover_default_trusted_desktop_executables()
}

/// 生产默认桌面程序白名单：仅从当前规范化宿主二进制同级目录探测官方 `auri-desktop`，严禁读取环境变量。
fn discover_default_trusted_desktop_executables() -> Vec<PathBuf> {
    let Ok(current) = std::env::current_exe() else {
        return Vec::new();
    };
    let canonical_current = canonicalize_workspace_path(&current).unwrap_or(current);
    let Some(parent) = canonical_current.parent() else {
        return Vec::new();
    };

    #[cfg(windows)]
    let candidates = [parent.join("auri-desktop.exe")];
    #[cfg(target_os = "macos")]
    let candidates = [
        parent.join("auri-desktop"),
        parent.join("auri-desktop.app/Contents/MacOS/auri-desktop"),
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates = [parent.join("auri-desktop")];

    let mut out = Vec::new();
    for cand in candidates {
        if cand.is_file()
            && let Ok(canonical) = canonicalize_workspace_path(&cand)
            && !out.contains(&canonical)
        {
            out.push(canonical);
        }
    }
    out
}

struct HostPersistenceState {
    harness_store: Arc<HarnessRuntimeStore>,
    dir_lock: DirectoryLock,
    signing_key: Arc<PlatformSigningKey>,
    control_store: Arc<SqliteControlStore>,
    node_id: String,
    transcript_store: Option<Arc<TranscriptStore>>,
    recovery_adapter: Arc<HostSnapshotRecoveryAdapter>,
    snapshot_read_adapter: Arc<HostSnapshotReadAdapter>,
    snapshot_write_adapter: Arc<HostSnapshotWriteAdapter>,
    blob_lease_adapter: Arc<HostBlobLeaseAdapter>,
}

fn init_host_persistence(
    config: &HeadlessHostConfig,
    endpoint: &LocalOwnerEndpoint,
) -> Result<HostPersistenceState, HostStartError> {
    config.paths.prepare_storage_dirs()?;
    let meta = endpoint.as_display_path();
    let dir_lock = DirectoryLock::try_acquire_scoped(
        &config.paths.lock_file,
        Some(&meta),
        auriga_harness_runtime::harness_adapter::drivers::startup_scopes()
            .map_err(|_| HostStartError::Runtime("驱动清单无效".into()))?,
    )?;
    let harness_store = Arc::new(
        HarnessRuntimeStore::load_for_data_dir(&config.paths.data_dir)
            .map_err(|err| HostStartError::Runtime(err.to_string()))?,
    );

    // 先加载或初始化平台 P-256 节点身份密钥：Linux 无可用密钥环且未显式允许降级时立即拒启，避免在空目录留库。
    let kv_policy = build_keyvault_policy(
        &config.paths.data_dir,
        config.keyvault_prefer_hardware,
        config.allow_linux_keyfile_fallback,
        config.keyvault_isolated_namespace.clone(),
    );
    let signing_key = Arc::new(load_or_init_node_key(&kv_policy)?);

    let control_store = Arc::new(SqliteControlStore::open(
        &config.paths.control_db,
        ControlStoreConfig::default(),
    )?);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let default_node_id = if config.node_id.trim().is_empty() {
        signing_key.metadata().derived_node_id.as_str()
    } else {
        config.node_id.trim()
    };
    let identity = control_store
        .get_or_init_node_identity(
            default_node_id,
            &signing_key.metadata().fingerprint_sha256,
            now_ms,
        )
        .map_err(|err| HostStartError::Runtime(format!("加载持久化节点身份失败：{err}")))?;

    let (transcript_store, recovery_adapter, snapshot_read_adapter, snapshot_write_adapter) =
        open_transcript_adapters(&config.paths, &control_store);
    let blob_lease_adapter = transcript_store.as_ref().map_or_else(
        || Arc::new(HostBlobLeaseAdapter::unavailable()),
        |ts| Arc::new(HostBlobLeaseAdapter::new(Arc::clone(ts))),
    );

    Ok(HostPersistenceState {
        harness_store,
        dir_lock,
        signing_key,
        control_store,
        node_id: identity.node_id,
        transcript_store,
        recovery_adapter,
        snapshot_read_adapter,
        snapshot_write_adapter,
        blob_lease_adapter,
    })
}

struct BoundIpcListeners {
    accept_thread: Option<JoinHandle<()>>,
    blob_ingress_thread: Option<JoinHandle<()>>,
    dir_lock: DirectoryLock,
    control_store: Arc<SqliteControlStore>,
    transcript_store: Option<Arc<TranscriptStore>>,
    snapshot_write_adapter: Arc<HostSnapshotWriteAdapter>,
    blob_lease_adapter: Arc<HostBlobLeaseAdapter>,
}

fn cleanup_failed_start(
    registry: &Arc<ManagedProcessRegistry>,
    stop_flag: &AtomicBool,
    env_cancel_flag: &AtomicBool,
    shutdown_token: &CancellationToken,
    bg_tasks: &Mutex<Vec<tokio::task::JoinHandle<()>>>,
    persist: HostPersistenceState,
) {
    stop_flag.store(true, Ordering::Release);
    env_cancel_flag.store(true, Ordering::Release);
    shutdown_token.cancel();
    if let Ok(mut guard) = bg_tasks.lock() {
        for task in std::mem::take(&mut *guard) {
            task.abort();
        }
    }
    registry.close_scope();
    if !registry.snapshot().drained() {
        let scope = Arc::clone(registry);
        defer_release(move || {
            while !scope.snapshot().drained() {
                std::thread::sleep(Duration::from_millis(50));
            }
            release_failed_start(persist);
        });
        return;
    }
    release_failed_start(persist);
}
struct Recovery(Arc<ManagedProcessRegistry>);
impl Drop for Recovery {
    fn drop(&mut self) {
        self.0.close_scope();
    }
}
impl Recovery {
    fn start(scope: &Arc<ManagedProcessRegistry>) -> Result<Self, HostStartError> {
        let worker = Arc::clone(scope);
        let handle = std::thread::Builder::new()
            .name("host-recovery".into())
            .spawn(move || {
                std::thread::park();
                Self::run(&worker);
                worker.finish_recovery();
            })
            .map_err(|_| HostStartError::Runtime("无法启动实例回收线程".into()))?;
        scope.notify_recovery_on(handle.thread().clone());
        Ok(Self(Arc::clone(scope)))
    }

    fn run(scope: &ManagedProcessRegistry) {
        let initial = Duration::from_millis(100);
        let mut delay = initial;
        loop {
            let mut state = scope.snapshot();
            let closing = state.recovery_stopping;
            state.recovery_stopping = false;
            if closing && state.drained() {
                return;
            }
            if state.failed == 0 {
                if state.retired.active == 0 {
                    delay = initial;
                }
                if closing {
                    std::thread::park_timeout(initial);
                } else {
                    std::thread::park();
                }
                continue;
            }
            scope.retry_retired(8);
            scope.retry_pending(8, Duration::from_millis(500));
            let deadline = std::time::Instant::now() + delay;
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                if !closing && scope.snapshot().recovery_stopping {
                    break;
                }
                std::thread::park_timeout(left);
            }
            delay = (delay * 2).min(Duration::from_secs(5));
        }
    }
}

fn release_failed_start(persist: HostPersistenceState) {
    persist.snapshot_write_adapter.drain_and_shutdown();
    if let Some(store) = persist.transcript_store {
        let _ = store.shutdown();
    }
    let _ = persist.control_store.shutdown();
    drop(persist.dir_lock);
}

#[allow(clippy::too_many_arguments)]
fn bind_listeners_or_cleanup(
    bind_local_ipc: bool,
    endpoint: &LocalOwnerEndpoint,
    blob_ingress_endpoint: &LocalOwnerEndpoint,
    process_registry: &Arc<ManagedProcessRegistry>,
    app: &Arc<ControlPlaneApp>,
    registry: &Arc<ConnectionRegistry>,
    shutdown_token: &CancellationToken,
    stop_flag: &Arc<AtomicBool>,
    env_cancel_flag: &AtomicBool,
    conn_threads: &Arc<Mutex<Vec<JoinHandle<()>>>>,
    bg_tasks: &Mutex<Vec<tokio::task::JoinHandle<()>>>,
    rt_handle: Handle,
    persist: HostPersistenceState,
) -> Result<BoundIpcListeners, HostStartError> {
    if !bind_local_ipc {
        return Ok(BoundIpcListeners {
            accept_thread: None,
            blob_ingress_thread: None,
            dir_lock: persist.dir_lock,
            control_store: persist.control_store,
            transcript_store: persist.transcript_store,
            snapshot_write_adapter: persist.snapshot_write_adapter,
            blob_lease_adapter: persist.blob_lease_adapter,
        });
    }
    let main_thread = match spawn_ipc_accept_thread(
        endpoint,
        process_registry,
        app,
        registry,
        shutdown_token,
        stop_flag,
        rt_handle.clone(),
        conn_threads,
    ) {
        Ok(thread) => thread,
        Err(err) => {
            process_registry.close_scope();
            cleanup_failed_start(
                process_registry,
                stop_flag,
                env_cancel_flag,
                shutdown_token,
                bg_tasks,
                persist,
            );
            return Err(err);
        }
    };
    let blob_thread = match spawn_blob_ingress_accept_thread(
        blob_ingress_endpoint,
        process_registry,
        app,
        stop_flag,
        conn_threads,
        rt_handle,
    ) {
        Ok(thread) => thread,
        Err(err) => {
            stop_flag.store(true, Ordering::Release);
            LocalOwnerListener::wake_for_shutdown(endpoint, stop_flag);
            let _ = main_thread.join();
            process_registry.close_scope();
            cleanup_failed_start(
                process_registry,
                stop_flag,
                env_cancel_flag,
                shutdown_token,
                bg_tasks,
                persist,
            );
            return Err(HostStartError::Runtime(err));
        }
    };
    Ok(BoundIpcListeners {
        accept_thread: Some(main_thread),
        blob_ingress_thread: Some(blob_thread),
        dir_lock: persist.dir_lock,
        control_store: persist.control_store,
        transcript_store: persist.transcript_store,
        snapshot_write_adapter: persist.snapshot_write_adapter,
        blob_lease_adapter: persist.blob_lease_adapter,
    })
}

#[derive(Clone, Copy)]
struct HostRuntimeAssemblyInputs<'a> {
    paths: &'a HostPaths,
    data_dir: &'a std::path::Path,
    blobs_dir: &'a std::path::Path,
    node_id: &'a str,
    policy: SessionResourcePolicy,
    idle_reclaim_override: Option<Duration>,
    shared_server_idle_reclaim_override: Option<Duration>,
    purge_interval: Duration,
    idle_maintenance_interval: Duration,
    idle_maintenance_max_pages: u32,
    key_protection: KeyProtectionLevel,
    identity_fingerprint: &'a str,
    min_pairing_ttl_seconds: Option<u32>,
    storage_policy: StorageOpsConfig,
    auto_compact_interval_override: Option<Duration>,
    native_harness_dir_overrides: Option<&'a [(String, PathBuf)]>,
    external_browser_port: Option<&'a Arc<dyn ExternalBrowserPort>>,
    log_level_summary: EffectiveLogLevelSummary,
}

impl<'a> HostRuntimeAssemblyInputs<'a> {
    fn from_config(
        config: &'a HeadlessHostConfig,
        node_id: &'a str,
        key_protection: KeyProtectionLevel,
        identity_fingerprint: &'a str,
    ) -> Self {
        Self {
            paths: &config.paths,
            data_dir: &config.paths.data_dir,
            blobs_dir: &config.paths.blobs_dir,
            node_id,
            policy: config.policy,
            idle_reclaim_override: config.idle_reclaim_override,
            shared_server_idle_reclaim_override: config.shared_server_idle_reclaim_override,
            purge_interval: config.ephemeral_blob_purge_interval,
            idle_maintenance_interval: config.idle_maintenance_interval,
            idle_maintenance_max_pages: config.idle_maintenance_max_pages,
            key_protection,
            identity_fingerprint,
            min_pairing_ttl_seconds: config.min_pairing_ttl_seconds,
            storage_policy: config.storage_policy.clamped(),
            auto_compact_interval_override: config.auto_compact_interval_override,
            native_harness_dir_overrides: config.native_harness_dir_overrides.as_deref(),
            external_browser_port: config.external_browser_port.as_ref(),
            log_level_summary: config.log_level_summary,
        }
    }
}

#[derive(Debug, Default)]
struct PlatformExternalBrowserAdapter;

fn resolve_external_browser_port(
    override_port: Option<&Arc<dyn ExternalBrowserPort>>,
) -> Arc<dyn ExternalBrowserPort> {
    override_port
        .cloned()
        .unwrap_or_else(|| Arc::new(PlatformExternalBrowserAdapter))
}

impl ExternalBrowserPort for PlatformExternalBrowserAdapter {
    fn open_external_url(&self, raw_url: &str) -> Result<(), ContractErrorCategory> {
        open_authorization_url(raw_url, open_external_url)
    }
}

fn open_authorization_url(
    raw_url: &str,
    open: impl FnOnce(&str) -> Result<(), PlatformError>,
) -> Result<(), ContractErrorCategory> {
    let validated =
        validate_external_auth_url(raw_url).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    open(validated.as_str()).map_err(|err| {
        warn!(
            category = "external_browser",
            error = %err,
            "拉起系统默认浏览器打开外部授权链接失败"
        );
        ContractErrorCategory::InternalUnavailable
    })
}

struct AssembledControlPlane {
    git_host: Arc<auriga_workspace::GitHost>,
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    bg_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl AssembledControlPlane {
    fn start_background(
        &self,
        login: &Arc<LoginEnvProvider>,
        extensions: impl FnOnce() -> Vec<tokio::task::JoinHandle<()>>,
    ) {
        if let Ok(mut guard) = self.bg_tasks.lock() {
            guard.push(login.spawn_prewarm(self.shutdown_token.child_token()));
            guard.extend(extensions());
        }
    }
}

fn build_harness_and_env(
    process_registry: &Arc<ManagedProcessRegistry>,
    env_cancel_flag: &Arc<AtomicBool>,
    config: &HeadlessHostConfig,
    persist: &HostPersistenceState,
) -> Result<(Arc<LoginEnvProvider>, Arc<HostHarnessAdapter>), RegistrationError> {
    let login_env_provider = config.login_env_provider.clone().unwrap_or_else(|| {
        Arc::new(LoginEnvProvider::managed(
            Arc::clone(process_registry),
            Arc::clone(env_cancel_flag),
            Duration::from_secs(3),
        ))
    });
    let mut adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        Arc::clone(process_registry),
        config.harness_registry.clone(),
        Arc::clone(&login_env_provider),
        config.harness_request_timeout,
    )?
    .with_runtime_store(Arc::clone(&persist.harness_store))
    .with_turn_idle_timeout(config.harness_turn_idle_timeout)
    .with_approval_timeout(config.harness_approval_timeout)
    .with_soft_cancel_grace_timeout(config.harness_soft_cancel_grace_timeout)
    .with_plugin_host_options(PluginHostOptions {
        shared_daemon_idle_sleep_timeout: config.shared_daemon_idle_sleep_timeout,
    })
    .with_blobs_dir(config.paths.blobs_dir.clone());
    if let Some(store) = persist.transcript_store.clone() {
        adapter = adapter.with_transcript_store(store);
    }
    let harness_adapter = Arc::new(adapter);
    Ok((login_env_provider, harness_adapter))
}

#[allow(clippy::too_many_arguments)]
fn assemble_host_control_plane(
    inputs: HostRuntimeAssemblyInputs<'_>,
    remote_gateway_config: RemoteGatewayConfig,
    persist: &HostPersistenceState,
    trust: &Arc<TrustGate>,
    node_key_signer: Arc<dyn NodeKeySigner>,
    login_env_provider: Arc<LoginEnvProvider>,
    process_registry: &Arc<ManagedProcessRegistry>,
    harness_adapter: &Arc<HostHarnessAdapter>,
    probe_harness: Option<Arc<dyn HarnessPort>>,
) -> (AssembledControlPlane, Arc<HostRemoteGatewayController>) {
    let (remote_gateway, requests) = HostRemoteGatewayController::channel();
    let blobs_dir = inputs.blobs_dir.to_path_buf();
    let remote_gateway_port: Arc<dyn RemoteGatewayPort> =
        Arc::clone(&remote_gateway) as Arc<dyn RemoteGatewayPort>;
    let assembled = assemble_control_plane_runtime(
        inputs,
        Arc::clone(&persist.control_store),
        Arc::clone(trust),
        node_key_signer,
        login_env_provider,
        remote_gateway_port,
        (
            Arc::clone(&persist.recovery_adapter),
            Arc::clone(&persist.snapshot_read_adapter),
            Arc::clone(&persist.snapshot_write_adapter),
        ),
        persist.transcript_store.clone(),
        Arc::clone(process_registry),
        (
            Arc::clone(harness_adapter),
            Arc::clone(&persist.blob_lease_adapter),
        ),
        probe_harness,
    );
    let backend = crate::remote_gateway_adapter::HostRemoteBackend::new(
        Arc::clone(trust),
        &assembled.app,
        Arc::clone(&assembled.registry),
        blobs_dir,
        assembled.shutdown_token.child_token(),
    );
    remote_gateway.start(
        requests,
        Arc::clone(&persist.signing_key),
        remote_gateway_config,
        Arc::new(backend),
    );
    harness_adapter.bind_runtime_controls(assembled.shutdown_token.child_token());
    (assembled, remote_gateway)
}

fn build_storage_maintenance_port(
    inputs: &HostRuntimeAssemblyInputs<'_>,
    transcript_store: Option<Arc<TranscriptStore>>,
) -> Arc<dyn StorageMaintenancePort> {
    let mut storage_adapter = HostStorageMaintenanceAdapter::new(
        inputs.paths.clone(),
        transcript_store,
        inputs.storage_policy.clamped(),
    );
    if let Some(overrides) = inputs.native_harness_dir_overrides {
        storage_adapter = storage_adapter.with_native_harness_dir_overrides(overrides.to_vec());
    }
    Arc::new(storage_adapter)
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
fn assemble_control_plane_runtime(
    inputs: HostRuntimeAssemblyInputs<'_>,
    control_store: Arc<SqliteControlStore>,
    trust: Arc<TrustGate>,
    node_key_signer: Arc<dyn NodeKeySigner>,
    login_env_provider: Arc<LoginEnvProvider>,
    remote_gateway_port: Arc<dyn RemoteGatewayPort>,
    snapshot_adapters: (
        Arc<HostSnapshotRecoveryAdapter>,
        Arc<HostSnapshotReadAdapter>,
        Arc<HostSnapshotWriteAdapter>,
    ),
    transcript_store: Option<Arc<TranscriptStore>>,
    process_registry: Arc<ManagedProcessRegistry>,
    io_adapters: (Arc<HostHarnessAdapter>, Arc<HostBlobLeaseAdapter>),
    probe_harness: Option<Arc<dyn HarnessPort>>,
) -> AssembledControlPlane {
    let (recovery_adapter, snapshot_read_adapter, snapshot_write_adapter) = snapshot_adapters;
    let (harness_adapter, blob_lease_adapter) = io_adapters;
    let login_env_for_ws = Arc::clone(&login_env_provider);
    let backup_port: Arc<dyn HostBackupPort> = Arc::new(HostBackupService::new(
        inputs.data_dir.to_path_buf(),
        Arc::clone(&control_store),
    ));
    let storage_policy = inputs.storage_policy.clamped();
    let storage_maintenance_port =
        build_storage_maintenance_port(&inputs, transcript_store.clone());
    let git_host = crate::worktree_adapter::git_host(process_registry.clone());
    let worktree_port: Arc<dyn crate::ports::worktree::WorktreePort> =
        Arc::new(HostWorktreeAdapter::new(
            git_host.clone(),
            inputs.data_dir.join(DEFAULT_MANAGED_WORKTREES_DIR_NAME),
            Arc::clone(&login_env_provider),
        ));
    let mut app_cfg = build_app_config(
        inputs.node_id.to_owned(),
        inputs.policy,
        inputs.idle_reclaim_override,
        inputs.shared_server_idle_reclaim_override,
        backup_port,
        storage_maintenance_port,
        login_env_provider,
        node_key_signer,
        Arc::clone(&trust),
        inputs.key_protection,
        inputs.identity_fingerprint.to_owned(),
        remote_gateway_port,
        inputs.min_pairing_ttl_seconds,
        Arc::clone(&harness_adapter),
        inputs.log_level_summary,
    );
    app_cfg.worktree_port = worktree_port;
    app_cfg.external_browser_port = resolve_external_browser_port(inputs.external_browser_port);
    let rec_port: Arc<dyn SnapshotRecoverySource> = recovery_adapter;
    let read_port: Arc<dyn SnapshotReadSource> = snapshot_read_adapter;
    let sink_port: Arc<dyn SnapshotWriteSink> = snapshot_write_adapter;
    let harness_port: Arc<dyn HarnessPort> =
        probe_harness.unwrap_or(harness_adapter as Arc<dyn HarnessPort>);
    let registry = ConnectionRegistry::new();
    let shutdown_token = CancellationToken::new();
    let conn_threads = Arc::new(Mutex::new(Vec::new()));
    let invalidation_task =
        registry.spawn_invalidation_listener(Arc::clone(&trust), shutdown_token.child_token());
    let purge_task = spawn_ephemeral_blob_purge_task(
        Arc::clone(&blob_lease_adapter),
        Arc::clone(&control_store),
        inputs.purge_interval,
        shutdown_token.child_token(),
    );
    let blob_port: Arc<dyn BlobLeasePort> = blob_lease_adapter;
    let workspace_fs_port: Arc<dyn WorkspaceFsPort> = Arc::new(
        HostWorkspaceFsAdapter::new(process_registry, Arc::clone(&blob_port))
            .with_git_host(git_host.clone())
            .with_login_env(login_env_for_ws),
    );
    let control_store_for_compact = Arc::clone(&control_store);
    let app = Arc::new(
        ControlPlaneApp::with_blob_lease(
            app_cfg,
            trust,
            control_store,
            rec_port,
            sink_port,
            harness_port,
            blob_port,
        )
        .with_snapshot_reader(read_port)
        .with_workspace_fs(workspace_fs_port),
    );
    let mut task_handles = vec![invalidation_task, purge_task];
    if let Some(store) = transcript_store {
        task_handles.push(spawn_transcript_idle_maintenance_task(
            Arc::clone(&app),
            Arc::clone(&store),
            inputs.idle_maintenance_interval,
            inputs.idle_maintenance_max_pages,
            shutdown_token.child_token(),
        ));
        if storage_policy.auto_compact_enabled {
            let compact_interval = inputs.auto_compact_interval_override.unwrap_or_else(|| {
                Duration::from_secs(storage_policy.auto_compact_interval_seconds)
            });
            task_handles.push(spawn_auto_cold_compaction_task(
                Arc::clone(&app),
                control_store_for_compact,
                store,
                storage_policy,
                compact_interval,
                shutdown_token.child_token(),
            ));
        }
    }
    let bg_tasks = Mutex::new(task_handles);
    AssembledControlPlane {
        git_host,
        app,
        registry,
        shutdown_token,
        conn_threads,
        bg_tasks,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_app_config(
    node_id: String,
    policy: SessionResourcePolicy,
    idle_reclaim_override: Option<Duration>,
    shared_server_idle_reclaim_override: Option<Duration>,
    host_backup_port: Arc<dyn HostBackupPort>,
    storage_maintenance_port: Arc<dyn StorageMaintenancePort>,
    login_env_provider: Arc<LoginEnvProvider>,
    node_key_signer: Arc<dyn NodeKeySigner>,
    trust_for_probe: Arc<TrustGate>,
    key_protection: KeyProtectionLevel,
    identity_fingerprint: String,
    remote_gateway_port: Arc<dyn RemoteGatewayPort>,
    min_pairing_ttl_seconds: Option<u32>,
    harness_adapter: Arc<HostHarnessAdapter>,
    log_level_summary: EffectiveLogLevelSummary,
) -> AppConfig {
    let mut app_cfg = AppConfig::new(node_id);
    app_cfg.policy = policy;
    app_cfg.idle_reclaim_override = idle_reclaim_override;
    app_cfg.shared_server_idle_reclaim_override = shared_server_idle_reclaim_override;
    app_cfg.host_backup_port = host_backup_port;
    app_cfg.storage_maintenance_port = storage_maintenance_port;
    app_cfg.node_key_signer = Some(node_key_signer);
    app_cfg.remote_gateway_port = remote_gateway_port;
    if let Some(min_ttl) = min_pairing_ttl_seconds {
        app_cfg.min_pairing_ttl_seconds = min_ttl;
    }
    app_cfg.workspace_canonicalizer = Arc::new(canonicalize_host_workspace_dir);
    let effective_log_level: HostLogLevel = log_level_summary.effective_log_level;
    let log_level_elevated = log_level_summary.log_level_elevated;
    app_cfg.effective_log_level = effective_log_level;
    app_cfg.log_level_elevated = log_level_elevated;
    let keyring_available = is_keyring_available(key_protection);
    let key_degraded = matches!(key_protection, KeyProtectionLevel::DegradedKeyFile);
    app_cfg.doctor_probe = Arc::new(move || {
        let provider = Arc::clone(&login_env_provider);
        let trust_gate = Arc::clone(&trust_for_probe);
        let fp = identity_fingerprint.clone();
        let adapter = Arc::clone(&harness_adapter);
        Box::pin(async move {
            let env = provider.get_or_capture().await;
            let path_count_u32 = u32::try_from(env.path_entries().len()).unwrap_or(u32::MAX);
            let harnesses = adapter.inspect_harness_doctor_entries(false).await?;
            Ok(HostDoctorSummary {
                os: std::env::consts::OS.to_owned(),
                arch: std::env::consts::ARCH.to_owned(),
                data_dir_ok: true,
                path_entries_count: path_count_u32,
                keyring_available,
                key_protection,
                key_degraded,
                identity_fingerprint: Some(fp),
                trust_tampered_count: trust_gate.tampered_record_count(),
                harnesses,
                effective_log_level,
                log_level_elevated,
            })
        })
    });
    app_cfg
}

#[allow(clippy::too_many_arguments)]
fn spawn_ipc_accept_thread(
    endpoint: &LocalOwnerEndpoint,
    process_registry: &Arc<ManagedProcessRegistry>,
    app: &Arc<ControlPlaneApp>,
    registry: &Arc<ConnectionRegistry>,
    shutdown_token: &CancellationToken,
    stop_flag: &Arc<AtomicBool>,
    rt_handle: Handle,
    conn_threads: &Arc<Mutex<Vec<JoinHandle<()>>>>,
) -> Result<JoinHandle<()>, HostStartError> {
    let listener = LocalOwnerListener::bind(endpoint.clone(), Arc::clone(process_registry))?;
    let ctx = AcceptLoopContext {
        listener,
        app: Arc::clone(app),
        registry: Arc::clone(registry),
        shutdown_token: shutdown_token.clone(),
        stop_flag: Arc::clone(stop_flag),
        rt_handle,
        conn_threads: Arc::clone(conn_threads),
    };
    std::thread::Builder::new()
        .name("auriga-local-ipc-accept".to_owned())
        .spawn(move || run_ipc_accept_loop(ctx))
        .map_err(|err| HostStartError::Runtime(format!("启动 IPC 监听线程失败: {err}")))
}

fn spawn_ephemeral_blob_purge_task(
    blob_lease: Arc<HostBlobLeaseAdapter>,
    control: Arc<SqliteControlStore>,
    interval: Duration,
    shutdown: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let tick_interval = if interval.is_zero() {
        Duration::from_millis(20)
    } else {
        interval
    };
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(tick_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut receipts = tokio::time::interval(Duration::from_secs(60));
        receipts.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let lease = Arc::clone(&blob_lease);
                    let now_ms = current_unix_ms();
                    let _ = tokio::task::spawn_blocking(move || lease.purge_expired(now_ms)).await;
                }
                _ = receipts.tick() => {
                    let store=Arc::clone(&control);
                    let cutoff=current_unix_ms().saturating_sub(crate::domain::ops::DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS);
                    let _=tokio::task::spawn_blocking(move||store.0.purge_receipts(cutoff)).await;
                }
            }
        }
    })
}

fn spawn_transcript_idle_maintenance_task(
    app: Arc<ControlPlaneApp>,
    transcript_store: Arc<TranscriptStore>,
    interval: Duration,
    max_pages: u32,
    shutdown: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let tick_interval = if interval.is_zero() {
        Duration::from_millis(20)
    } else {
        interval
    };
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(tick_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // 消耗首次立即触发的空 tick，等待冷却周期后再检测是否处于空闲态。
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    if app.active_session_count().await > 0 {
                        continue;
                    }
                    let store = Arc::clone(&transcript_store);
                    let _ = tokio::task::spawn_blocking(move || store.run_idle_maintenance(max_pages)).await;
                }
            }
        }
    })
}

fn spawn_auto_cold_compaction_task(
    app: Arc<ControlPlaneApp>,
    control_store: Arc<SqliteControlStore>,
    transcript_store: Arc<TranscriptStore>,
    policy: StorageOpsConfig,
    interval: Duration,
    shutdown: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let tick_interval = if interval.is_zero() {
        Duration::from_millis(20)
    } else {
        interval
    };
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(tick_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // 消耗首次立即触发的空 tick，等待实际调度窗口后再评估空闲与超期折叠。
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    if app.active_session_count().await > 0 {
                        continue;
                    }
                    let cs = Arc::clone(&control_store);
                    let ts = Arc::clone(&transcript_store);
                    let _ = tokio::task::spawn_blocking(move || {
                        let now_ms = current_unix_ms();
                        let Some(archived_session_ids) = filter_expired_archived_sessions(
                            &cs,
                            policy.auto_compact_archived_after_days,
                            now_ms,
                        ) else {
                            return;
                        };
                        let subagent_age_ms =
                            i64::from(policy.auto_compact_subagent_after_days)
                                .saturating_mul(86_400_000);
                        let subagent_cutoff_ms = Some(now_ms.saturating_sub(subagent_age_ms));
                        let _ = ts.compact_cold_history(ColdCompactionRequest {
                            archived_session_ids,
                            subagent_cutoff_ms,
                            min_inline_bytes: policy.cold_compact_min_inline_bytes,
                            max_vacuum_pages: policy.auto_compact_max_vacuum_pages,
                            now_ms,
                        });
                    })
                    .await;
                }
            }
        }
    })
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

fn open_transcript_adapters(
    paths: &HostPaths,
    control: &Arc<SqliteControlStore>,
) -> (
    Option<Arc<TranscriptStore>>,
    Arc<HostSnapshotRecoveryAdapter>,
    Arc<HostSnapshotReadAdapter>,
    Arc<HostSnapshotWriteAdapter>,
) {
    let transcript_res = TranscriptStore::open(
        &paths.transcript_db,
        &paths.blobs_dir,
        TranscriptStoreConfig::default(),
    );
    match transcript_res {
        Ok(ts) => {
            let ts_arc = Arc::new(ts);
            let sink = Arc::new(HostSnapshotWriteAdapter::paired(
                Arc::clone(&ts_arc),
                control.clone(),
            ));
            let rec = Arc::new(HostSnapshotRecoveryAdapter::with_write_barrier(
                Arc::clone(&ts_arc),
                Arc::clone(&sink),
            ));
            let reader = Arc::new(HostSnapshotReadAdapter::new(Arc::clone(&ts_arc)));
            (Some(ts_arc), rec, reader, sink)
        }
        Err(err) => {
            warn!("transcript.db 打开失败，保守降级为不可用状态: {err}");
            (
                None,
                Arc::new(HostSnapshotRecoveryAdapter::unavailable()),
                Arc::new(HostSnapshotReadAdapter::unavailable()),
                Arc::new(HostSnapshotWriteAdapter::degraded(control.clone())),
            )
        }
    }
}

/// 同步通过本机 Owner 通道完成 `LocalAdminCli` 握手并发送一条单发控制指令，随后等待并关闭连接。
///
/// # Errors
///
/// 本机 `LocalAdminCli` RPC 细粒度错误分类（区分连接端点不可达与在线宿主业务拒绝）。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub enum LocalAdminRpcError {
    /// 目标本机通道无在线宿主在监听（可判定当前离线）。
    Connect(String),
    /// 已连上宿主但协议交互或指令执行失败。
    Command(String),
}

impl fmt::Display for LocalAdminRpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(msg) | Self::Command(msg) => f.write_str(msg),
        }
    }
}

/// 经本机 Owner 通道以 `LocalAdminCli` 身份执行单次管理命令并返回细粒度错误分类。
///
/// # Errors
///
/// 区分端点不可达（`Connect`）与已建立通道后的拒绝/报错（`Command`）。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn execute_local_admin_rpc_detailed(
    endpoint: &LocalOwnerEndpoint,
    command: auriga_protocol::CommandPayload,
    timeout: Duration,
) -> Result<auriga_protocol::CommandResponse, LocalAdminRpcError> {
    use auriga_protocol::{ClientKind, CommandOutcome, HelloFrame};

    let mut stream = LocalOwnerStream::connect(endpoint)
        .map_err(|err| LocalAdminRpcError::Connect(format!("连接本机宿主通道失败：{err}")))?;

    write_contract_frame(
        &mut stream,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        },
    )
    .map_err(|err| LocalAdminRpcError::Command(format!("发送握手帧失败：{err}")))?;

    let welcome: ServerFrame =
        read_frame_bounded(&mut stream, timeout).map_err(LocalAdminRpcError::Command)?;
    if !matches!(welcome, ServerFrame::Welcome { .. }) {
        return Err(LocalAdminRpcError::Command(format!(
            "本机宿主拒绝管理连接：{welcome:?}"
        )));
    }

    let req_id = format!(
        "cli-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    write_contract_frame(
        &mut stream,
        &ClientFrame::Command {
            request_id: req_id.clone(),
            command,
        },
    )
    .map_err(|err| LocalAdminRpcError::Command(format!("发送管理指令失败：{err}")))?;

    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(LocalAdminRpcError::Command(
                "等待宿主返回指令结果超时".to_owned(),
            ));
        }
        let frame: ServerFrame =
            read_frame_bounded(&mut stream, rem).map_err(LocalAdminRpcError::Command)?;
        match frame {
            ServerFrame::CommandResult {
                request_id: got_id,
                outcome,
            } if got_id == req_id => match outcome {
                CommandOutcome::Ok { response } => return Ok(response),
                CommandOutcome::Err { category, message } => {
                    return Err(LocalAdminRpcError::Command(format!(
                        "宿主拒绝指令 ({category:?}): {message}"
                    )));
                }
            },
            ServerFrame::Goodbye { reason } => {
                return Err(LocalAdminRpcError::Command(format!(
                    "连接在收到结果前被宿主关闭 ({reason:?})"
                )));
            }
            _ => {}
        }
    }
}

/// 经本机 Owner 通道以 `LocalAdminCli` 身份执行单次管理命令（供 `auri status` / `auri stop` / 集成测试使用）。
///
/// # Errors
///
/// 连接端点失败、握手拒绝、编解码失败或命令被对端拒绝时返回可读错误说明。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn execute_local_admin_rpc(
    endpoint: &LocalOwnerEndpoint,
    command: auriga_protocol::CommandPayload,
    timeout: Duration,
) -> Result<auriga_protocol::CommandResponse, String> {
    execute_local_admin_rpc_detailed(endpoint, command, timeout).map_err(|err| err.to_string())
}

fn read_frame_bounded(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<ServerFrame, String> {
    let deadline = Instant::now() + timeout;
    let mut first = [0u8; 1];
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("读取本机宿主响应超时".to_owned());
        }
        match stream.read_with_timeout(&mut first, rem.min(Duration::from_millis(50))) {
            Ok(Some(0)) => return Err("本机宿主提前关闭了连接".to_owned()),
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(err) => return Err(format!("读取本机宿主响应失败：{err}")),
        }
    }
    let mut hdr = [0u8; 4];
    hdr[0] = first[0];
    stream
        .read_exact(&mut hdr[1..])
        .map_err(|err| format!("读取响应长度头失败：{err}"))?;
    let len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(format!("非法服务端帧长度：{len}"));
    }
    let mut payload = vec![0u8; len];
    stream
        .read_exact(&mut payload)
        .map_err(|err| format!("读取响应载荷失败：{err}"))?;
    serde_json::from_slice::<ServerFrame>(&payload)
        .map_err(|err| format!("解析服务端响应帧失败：{err}"))
}

pub(crate) fn canonicalize_host_workspace_dir(raw: &str) -> Result<String, WorkspacePathError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WorkspacePathError::Empty);
    }
    let canonical = match canonicalize_workspace_path(Path::new(trimmed)) {
        Ok(path) => path,
        Err(PlatformError::Io { source, .. }) => {
            return Err(map_io_error_to_workspace_path_error(&source));
        }
        Err(_) => return Err(WorkspacePathError::Invalid),
    };
    let meta =
        std::fs::metadata(&canonical).map_err(|err| map_io_error_to_workspace_path_error(&err))?;
    if !meta.is_dir() {
        return Err(WorkspacePathError::NotADirectory);
    }
    Ok(canonical.to_string_lossy().into_owned())
}

fn map_io_error_to_workspace_path_error(err: &std::io::Error) -> WorkspacePathError {
    match err.kind() {
        std::io::ErrorKind::NotFound => WorkspacePathError::NotFound,
        std::io::ErrorKind::PermissionDenied => WorkspacePathError::PermissionDenied,
        std::io::ErrorKind::NotADirectory => WorkspacePathError::NotADirectory,
        _ => WorkspacePathError::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use crate::domain::session_hub::WorkspacePathError;
    use crate::internal::host_paths::HostPaths;
    use auriga_platform::ipc::LocalOwnerStream;
    use auriga_platform::lock::DirectoryLock;

    use super::{
        HeadlessHost, HeadlessHostConfig, HostShutdownOutcome, HostShutdownTaskErrorKind,
        HostStartError, RegistrationError, canonicalize_host_workspace_dir, cleanup_failed_start,
        init_host_persistence,
    };
    use crate::harness_adapter::drivers::builtin_plugin_registry;

    #[test]
    fn authorization_rechecks_before_browser_dispatch() {
        for raw in [
            "http://example.org",
            "https://name@localhost",
            "file:///x",
            "https://a:0",
            "https://a/\n",
        ] {
            let mut called = false;
            let result = super::open_authorization_url(raw, |_| {
                called = true;
                Ok(())
            });
            assert_eq!(result, Err(super::ContractErrorCategory::InvalidRequest));
            assert!(!called);
        }
        for raw in [
            "https://example.org/path?q=sample#part",
            "http://[::1]:3000/login",
        ] {
            let mut forwarded = false;
            let result = super::open_authorization_url(raw, |target| {
                forwarded = target == raw;
                Ok(())
            });
            assert!(result.is_ok() && forwarded);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn daem_039_invalid_config_prevents_publication_and_allows_repair() {
        let root = std::env::temp_dir().join(format!(
            "auriga-private-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("paths");
        paths.prepare_storage_dirs().expect("dirs");
        let file = paths.data_dir.join("harness-config.json");
        let config = || {
            let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("cfg");
            cfg.keyvault_prefer_hardware = false;
            cfg.trusted_desktop_executables = Some(Vec::new());
            cfg
        };
        let endpoint = auriga_platform::ipc::LocalOwnerEndpoint::for_data_dir(&paths.data_dir)
            .expect("endpoint");
        for bytes in [
            b"{\"entries\":{},\"legacy\":\"\xff\"}".as_slice(),
            r#"{"entries":{"private-body":"#.as_bytes(),
            r#"{"entries":{"invalid id private-body":{}}}"#.as_bytes(),
            r#"{"version":99,"private-body":true}"#.as_bytes(),
            r#"{"entries":{"driver":{"source":"private-body"}}}"#.as_bytes(),
        ] {
            std::fs::write(&file, bytes).expect("fixture");
            let failure = HeadlessHost::start(config())
                .err()
                .expect("reject invalid file")
                .to_string();
            assert!(failure.contains("harness-config.json") && !failure.contains("private-"));
            assert_eq!(std::fs::read(&file).expect("read"), bytes);
            assert!(LocalOwnerStream::try_connect(&endpoint).is_err());
            drop(DirectoryLock::try_acquire(&paths.lock_file, None).expect("released"));
        }
        std::fs::remove_file(&file).expect("remove fixture");
        std::fs::create_dir(&file).expect("directory instead of file");
        let msg = HeadlessHost::start(config())
            .err()
            .expect("unreadable")
            .to_string();
        assert!(msg.contains("读取") && !msg.contains("private-"));
        assert!(file.is_dir() && !paths.control_db.exists());
        std::fs::remove_dir(&file).expect("repair fixture");
        std::fs::write(
            &file,
            r#"{"version":1,"entries":{"repaired":{"enabled":false}}}"#,
        )
        .expect("valid");
        let host = HeadlessHost::start(config()).expect("repair and restart");
        let repaired =
            crate::harness_guardrails::HarnessRuntimeStore::load_for_data_dir(&paths.data_dir)
                .expect("read repaired");
        assert!(!repaired.get("repaired").expect("entry").enabled);
        host.shutdown().await;
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn driver_registration_conflict_is_a_sanitized_runtime_error() {
        let mut registry = builtin_plugin_registry(std::sync::Arc::default()).expect("builtins");
        let plugin = registry
            .unique_plugins()
            .into_iter()
            .next()
            .expect("native plugin");
        let plugin_id = plugin.harness_id().to_owned();
        let err = registry
            .register(plugin)
            .expect_err("duplicate registration");
        assert_eq!(err, RegistrationError::DuplicateId);
        let HostStartError::Runtime(message) = HostStartError::from(err) else {
            panic!("driver registration must fail during host startup");
        };
        assert_eq!(message, format!("驱动目录装配失败：{err}"));
        assert!(!message.contains(&plugin_id));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn env_cancel_flag_is_isolated_from_listener_stop_flag_and_failed_start_rolls_back() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-runtime-flag-test-{}-{nanos}",
            std::process::id()
        ));
        let paths =
            HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("create paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
        cfg.trusted_desktop_executables = Some(Vec::new());
        cfg.keyvault_prefer_hardware = false;

        let host = HeadlessHost::start(cfg).expect("start default HeadlessHost");
        assert!(
            !std::sync::Arc::ptr_eq(&host.stop_flag, &host.env_cancel_flag),
            "LoginEnvProvider 取消标志绝不能与监听退出 stop_flag 复用"
        );
        // 即使环境采样因超时/失败置位 env_cancel_flag，本机监听依然保持在线。
        host.env_cancel_flag.store(true, Ordering::Release);
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert!(!host.stop_flag.load(Ordering::Acquire));
        assert!(LocalOwnerStream::try_connect(host.endpoint()).is_ok());
        host.shutdown().await;

        // 校验新看门狗配置默认值。
        let paths_default = HostPaths::from_data_dir(root.join("data-def"), root.join("logs-def"))
            .expect("create paths_default");
        let cfg_default = HeadlessHostConfig::for_paths(paths_default).expect("host config");
        assert_eq!(
            cfg_default.harness_request_timeout,
            std::time::Duration::from_secs(30)
        );
        assert_eq!(
            cfg_default.harness_turn_idle_timeout,
            std::time::Duration::from_secs(600)
        );
        assert!(cfg_default.harness_approval_timeout.is_none());

        // 校验 cleanup_failed_start 能完整取消后台令牌、置位退出标志并释放目录锁。
        let paths2 = HostPaths::from_data_dir(root.join("data2"), root.join("logs2"))
            .expect("create paths2");
        let mut cfg2 = HeadlessHostConfig::for_paths(paths2.clone()).expect("host config");
        cfg2.keyvault_prefer_hardware = false;
        let ep2 =
            auriga_platform::ipc::LocalOwnerEndpoint::for_data_dir(&paths2.data_dir).expect("ep2");
        let persist = init_host_persistence(&cfg2, &ep2).expect("persist");
        let stop2 = std::sync::atomic::AtomicBool::new(false);
        let env2 = std::sync::atomic::AtomicBool::new(false);
        let token2 = tokio_util::sync::CancellationToken::new();
        let bg2 = std::sync::Mutex::new(Vec::new());
        cleanup_failed_start(
            &auriga_platform::process::ManagedProcessRegistry::new(),
            &stop2,
            &env2,
            &token2,
            &bg2,
            persist,
        );
        assert!(stop2.load(Ordering::Acquire));
        assert!(env2.load(Ordering::Acquire));
        assert!(token2.is_cancelled());
        let lock_again = DirectoryLock::try_acquire(&paths2.lock_file, None)
            .expect("回滚清理后目录锁必须已释放");
        drop(lock_again);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn host_recovers_both_queues() {
        use auriga_platform::process::ManagedProcessSpec;
        use std::sync::Arc;
        use std::time::Duration;
        let root = std::env::temp_dir().join(format!(
            "auri-drain-{}",
            auriga_platform::random::generate_host_boot_id().expect("random")
        ));
        let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("config");
        cfg.keyvault_prefer_hardware = false;
        let host = Arc::new(HeadlessHost::start(cfg).expect("start"));
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().expect("test program"));
        spec.args.push("--list".into());
        let scope = &host.process_registry;
        for (shutdown, count) in [(false, 8), (true, 9)] {
            scope.inject_termination_failure(true);
            let mut tickets = Vec::new();
            for _ in 0..count {
                drop(scope.spawn(&spec).unwrap());
                tickets.push(scope.submit(spec.clone()).unwrap());
            }
            tokio::time::timeout(Duration::from_secs(10), async {
                while scope.snapshot().ready != count {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                for ticket in tickets {
                    ticket.cancel();
                }
                while scope.snapshot().failed != 2 * count {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            if shutdown {
                let _log_guard = shutdown_diag_tracing_lock().lock().await;
                assert!(
                    host.shutdown_with_timeout(Duration::from_millis(150))
                        .await
                        .is_err()
                );
                assert!(DirectoryLock::try_acquire(&paths.lock_file, None).is_err());
            }
            scope.inject_termination_failure(false);
            tokio::time::timeout(Duration::from_secs(12), async {
                while !scope.snapshot().drained() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("自动恢复");
        }
        assert_eq!(scope.snapshot().pending.confirmed, 17);
        assert_eq!(scope.snapshot().retired.confirmed, 17);
        let (a, b) = tokio::join!(
            host.shutdown_with_timeout(Duration::from_secs(10)),
            host.shutdown_with_timeout(Duration::from_secs(10))
        );
        a.unwrap();
        b.unwrap();
        drop(DirectoryLock::try_acquire(&paths.lock_file, None).unwrap());
        drop(host);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closing_scope_keeps_directory_lock_until_group_is_confirmed() {
        use auriga_platform::process::ManagedProcessSpec;
        use std::sync::Arc;
        use std::time::Duration;
        let root = std::env::temp_dir().join(format!(
            "auri-drain-{}",
            auriga_platform::random::generate_host_boot_id().expect("random")
        ));
        let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("config");
        cfg.keyvault_prefer_hardware = false;
        let host = Arc::new(HeadlessHost::start(cfg).expect("start"));
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().expect("test program"));
        spec.args.push("--list".into());
        let mut group = host.process_registry.spawn(&spec).expect("group");
        let result = {
            let _log_guard = shutdown_diag_tracing_lock().lock().await;
            host.shutdown_with_timeout(Duration::from_millis(100)).await
        };
        assert!(result.is_err());
        tokio::time::timeout(Duration::from_secs(5), async {
            while !host.shutdown_token.is_cancelled() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("admission closed");
        assert!(host.process_registry.submit(spec).is_err());
        assert!(DirectoryLock::try_acquire(&paths.lock_file, None).is_err());
        group
            .terminate_and_wait(Duration::from_secs(3))
            .expect("reaped");
        host.shutdown_with_timeout(Duration::from_secs(10))
            .await
            .expect("drained");
        assert!(host.process_registry.snapshot().drained());
        drop(DirectoryLock::try_acquire(&paths.lock_file, None).expect("unlocked"));
        drop(host);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn headless_host_start_sweeps_own_codex_attachments_orphans_without_touching_peer() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-runtime-sweep-{}-{nanos}",
            std::process::id()
        ));
        let paths_a =
            HostPaths::from_data_dir(root.join("data-a"), root.join("logs-a")).expect("paths_a");
        let paths_b =
            HostPaths::from_data_dir(root.join("data-b"), root.join("logs-b")).expect("paths_b");

        let unknown = paths_a
            .data_dir
            .join("runtime/staged-attachments/unknown/s-1");
        std::fs::create_dir_all(&unknown).unwrap();
        let unrelated = unknown.join("1-notes.png");
        std::fs::write(&unrelated, b"keep").unwrap();
        let orphan_dir =
            crate::harness_adapter::kernel::attachments::staged_attachments_dir_for_harness(
                &paths_a.data_dir,
                "codex",
            )
            .join("s-321-1-456");
        std::fs::create_dir_all(&orphan_dir).expect("orphan_dir");
        let orphan_file = orphan_dir.join("1-orphan.png");
        std::fs::write(&orphan_file, b"orphan").expect("write orphan");
        let mut perms = std::fs::metadata(&orphan_file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&orphan_file, perms).expect("set ro");

        let legacy_orphan_dir =
            crate::harness_adapter::drivers::codex::attachments::legacy_codex_attachments_runtime_dir_for_data_dir(
                &paths_a.data_dir,
            )
            .join("s-321-2-456");
        std::fs::create_dir_all(&legacy_orphan_dir).expect("legacy_orphan_dir");
        let legacy_orphan_file = legacy_orphan_dir.join("1-legacy-orphan.png");
        std::fs::write(&legacy_orphan_file, b"legacy-orphan").expect("write legacy orphan");
        let mut legacy_perms = std::fs::metadata(&legacy_orphan_file)
            .expect("legacy meta")
            .permissions();
        legacy_perms.set_readonly(true);
        std::fs::set_permissions(&legacy_orphan_file, legacy_perms).expect("set legacy ro");

        let peer_dir =
            crate::harness_adapter::kernel::attachments::staged_attachments_dir_for_harness(
                &paths_b.data_dir,
                "codex",
            )
            .join("s-peer-1");
        std::fs::create_dir_all(&peer_dir).expect("peer_dir");
        let peer_file = peer_dir.join("1-peer.png");
        std::fs::write(&peer_file, b"peer").expect("write peer");

        let legacy_peer_dir =
            crate::harness_adapter::drivers::codex::attachments::legacy_codex_attachments_runtime_dir_for_data_dir(
                &paths_b.data_dir,
            )
            .join("s-legacy-peer-1");
        std::fs::create_dir_all(&legacy_peer_dir).expect("legacy_peer_dir");
        let legacy_peer_file = legacy_peer_dir.join("1-legacy-peer.png");
        std::fs::write(&legacy_peer_file, b"legacy-peer").expect("write legacy peer");

        let mut cfg = HeadlessHostConfig::for_paths(paths_a).expect("host config");
        cfg.bind_local_ipc = false;
        cfg.keyvault_prefer_hardware = false;
        let host = HeadlessHost::start(cfg).expect("start host_a");
        assert!(
            unrelated.is_file() && !orphan_file.exists(),
            "持锁启动后必须清空当前实例新版孤儿附件"
        );
        assert!(
            !orphan_dir.exists(),
            "持锁启动后必须清空当前实例新版孤儿子目录"
        );
        assert!(
            !legacy_orphan_file.exists(),
            "持锁启动后必须兼容清空当前实例旧版孤儿附件"
        );
        assert!(
            !legacy_orphan_dir.exists(),
            "持锁启动后必须兼容清空当前实例旧版孤儿子目录"
        );
        assert!(
            peer_file.is_file(),
            "绝不能误删另一 --data-dir 实例的新版附件"
        );
        assert!(
            legacy_peer_file.is_file(),
            "绝不能误删另一 --data-dir 实例的旧版附件"
        );
        host.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn canonicalize_host_workspace_dir_distinguishes_failure_causes() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-ws-canon-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("mkdir root");
        let file_path = root.join("plain-file.txt");
        std::fs::write(&file_path, b"not-a-dir").expect("write file");
        let missing_dir = root.join("missing-dir");

        assert_eq!(
            canonicalize_host_workspace_dir("   "),
            Err(WorkspacePathError::Empty)
        );
        assert_eq!(
            canonicalize_host_workspace_dir(&missing_dir.to_string_lossy()),
            Err(WorkspacePathError::NotFound)
        );
        assert_eq!(
            canonicalize_host_workspace_dir(&file_path.to_string_lossy()),
            Err(WorkspacePathError::NotADirectory)
        );
        assert!(canonicalize_host_workspace_dir(&root.to_string_lossy()).is_ok());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[derive(Clone, Default)]
    struct TestLogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    struct TestLogWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if let Ok(mut guard) = self.0.lock() {
                guard.extend_from_slice(buf);
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for TestLogBuffer {
        type Writer = TestLogWriter;

        fn make_writer(&'a self) -> Self::Writer {
            TestLogWriter(std::sync::Arc::clone(&self.0))
        }
    }

    impl TestLogBuffer {
        /// 读取当前已捕获日志缓冲区的 UTF-8 快照文本。
        fn contents(&self) -> String {
            let bytes = self.0.lock().map(|g| g.clone()).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        }
    }

    /// 串行化本模块中触发停机告警 `log_shutdown_failure` 与线程局部 `tracing` 订阅者的测试窗口，
    /// 避免并发无订阅线程把共享 `warn!` callsite 静态兴趣缓存误置为 `Interest::never()`。
    fn shutdown_diag_tracing_lock() -> &'static tokio::sync::Mutex<()> {
        static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
    }

    /// 启动用于停机诊断测试的隔离无头宿主（禁用 IPC、硬件密钥库及外部登录 Shell 预热干扰）。
    fn start_shutdown_diag_test_host(
        prefix: &str,
    ) -> (std::path::PathBuf, HostPaths, std::sync::Arc<HeadlessHost>) {
        let ready_env = std::sync::Arc::new(crate::login_env::LoginEnvProvider::ready(
            auriga_platform::env::LoginEnvSnapshot::from_filtered_map(
                std::collections::BTreeMap::new(),
            ),
        ));
        start_shutdown_diag_test_host_with_env(prefix, ready_env)
    }

    /// 使用显式登录环境提供器启动停机诊断测试宿主（供 Step 2 后台任务取消超时回归验证）。
    fn start_shutdown_diag_test_host_with_env(
        prefix: &str,
        login_env_provider: std::sync::Arc<crate::login_env::LoginEnvProvider>,
    ) -> (std::path::PathBuf, HostPaths, std::sync::Arc<HeadlessHost>) {
        let root = std::env::temp_dir().join(format!(
            "{prefix}-{}",
            auriga_platform::random::generate_host_boot_id().expect("random")
        ));
        let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("config");
        cfg.bind_local_ipc = false;
        cfg.keyvault_prefer_hardware = false;
        cfg.login_env_provider = Some(login_env_provider);
        let host = std::sync::Arc::new(HeadlessHost::start(cfg).expect("start"));
        (root, paths, host)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_with_timeout_distinguishes_wait_timeout_and_completed_with_substage_timings()
    {
        use auriga_platform::process::ManagedProcessSpec;
        use std::time::Duration;
        use tracing::instrument::WithSubscriber;

        let _log_guard = shutdown_diag_tracing_lock().lock().await;
        let (root, paths, host) = start_shutdown_diag_test_host("auri-shutdown-diag-timeout");

        let mut spec = ManagedProcessSpec::new(std::env::current_exe().expect("test program"));
        spec.args.push("--list".into());
        let mut group = host.process_registry.spawn(&spec).expect("spawn group");

        // 先发起停机并确定性等待推进至 Step 3 registry 子阶段，
        // 将“阶段到达”与“120 ms 限时等待超时诊断”解耦，避免高负载调度抖动混淆两者。
        let kickoff_res = host.shutdown_with_timeout(Duration::from_millis(20)).await;
        assert!(
            kickoff_res.is_err(),
            "活跃受管进程未释放时首次限时停机等待必须超时"
        );
        let reached_registry = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let snap = host.shutdown_diagnostics_snapshot();
                assert!(
                    !snap.completed,
                    "活跃受管进程未释放前停机不得提前完成：{snap:?}"
                );
                if snap.current_step == 3 && snap.step3_substage == Some("registry") {
                    break snap;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("活跃受管进程未释放时停机必须在有界时间内推进至 Step 3 registry 子阶段");
        assert!(reached_registry.step_ms[0].is_some());
        assert!(reached_registry.step_ms[1].is_some());

        let log_buf = TestLogBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(log_buf.clone())
            .finish();
        tracing::callsite::rebuild_interest_cache();

        let timeout_res = host
            .shutdown_with_timeout(Duration::from_millis(120))
            .with_subscriber(subscriber)
            .await;
        assert!(timeout_res.is_err(), "活跃受管进程未释放时限时停机必须超时");

        let diag_timeout = host.shutdown_diagnostics_snapshot();
        assert_eq!(diag_timeout.outcome, HostShutdownOutcome::WaitTimeout);
        assert!(!diag_timeout.completed);
        assert_eq!(diag_timeout.wait_limit_ms, Some(120));
        assert!(diag_timeout.wait_elapsed_ms.is_some());
        assert_eq!(diag_timeout.current_step, 3);
        assert_eq!(diag_timeout.step3_substage, Some("registry"));
        assert!(diag_timeout.current_step_elapsed_ms.is_some());
        assert!(diag_timeout.step3_substage_elapsed_ms.is_some());
        assert!(diag_timeout.step3_git_wait_ms.is_some());
        assert!(diag_timeout.step3_sessions_ms.is_some());
        assert!(diag_timeout.step3_harness_ms.is_some());
        assert!(diag_timeout.step3_wait_registry_ms.is_none());

        let warn_log = log_buf.contents();
        assert!(
            warn_log.contains("wait_timeout") && warn_log.contains("等待超时"),
            "超时日志必须明确标记 wait_timeout 与等待超时：{warn_log}"
        );
        assert!(
            !warn_log.contains("异常完成"),
            "等待超时日志不得混为任务异常完成：{warn_log}"
        );
        assert!(
            warn_log.contains("step3_substage=Some(\"registry\")")
                && warn_log.contains("step3_substage_elapsed_ms=Some("),
            "超时日志必须保留当前子阶段与进行中耗时：{warn_log}"
        );

        group
            .terminate_and_wait(Duration::from_secs(3))
            .expect("reap group");
        host.shutdown_with_timeout(Duration::from_secs(10))
            .await
            .expect("释放受管进程后继续等待同一次停机必须正常完成");

        let diag_done = host.shutdown_diagnostics_snapshot();
        assert_eq!(diag_done.outcome, HostShutdownOutcome::Completed);
        assert!(diag_done.completed);
        assert_eq!(diag_done.current_step, 5);
        assert_eq!(diag_done.step3_substage, Some("done"));
        assert!(diag_done.current_step_elapsed_ms.is_none());
        assert!(diag_done.step3_substage_elapsed_ms.is_none());
        assert!(diag_done.step3_wait_registry_ms.is_some());
        assert!(diag_done.step_ms.iter().all(Option::is_some));
        assert_eq!(diag_done.step4_drain_ok, Some(true));
        assert_eq!(diag_done.step4_store_shutdown_ok, Some(true));

        drop(host);
        drop(DirectoryLock::try_acquire(&paths.lock_file, None).expect("lock released"));
        let _ = std::fs::remove_dir_all(&root);
    }

    struct BlockingPrewarmFixture {
        provider: std::sync::Arc<crate::login_env::LoginEnvProvider>,
        entered_rx: std::sync::mpsc::Receiver<()>,
        release_tx: std::sync::mpsc::Sender<()>,
        cancel_observed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    /// 构造可受控阻塞并在退出前观察取消标志的登录环境预热夹具。
    fn build_blocking_prewarm_fixture() -> BlockingPrewarmFixture {
        use crate::login_env::LoginEnvProvider;
        use auriga_platform::error::PlatformError;
        use auriga_platform::process::ManagedProcessRegistry;
        use std::sync::atomic::AtomicBool;
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::Duration;

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let entered_tx = Mutex::new(Some(entered_tx));
        let release_rx = Mutex::new(release_rx);
        let cancel_observed = Arc::new(AtomicBool::new(false));
        let cancel_observed_ref = Arc::clone(&cancel_observed);

        let provider = Arc::new(LoginEnvProvider::with_custom_capture(
            ManagedProcessRegistry::new(),
            Arc::new(AtomicBool::new(false)),
            Duration::from_secs(3),
            Arc::new(move |_reg, attempt_cancel| {
                if let Some(tx) = entered_tx.lock().expect("lock entered").take() {
                    let _ = tx.send(());
                }
                let _ = release_rx
                    .lock()
                    .expect("lock release")
                    .recv_timeout(Duration::from_secs(5));
                if attempt_cancel.load(Ordering::Acquire) {
                    cancel_observed_ref.store(true, Ordering::Release);
                }
                Err(PlatformError::EnvCaptureFailed {
                    reason: "test_delayed_cancel".to_owned(),
                })
            }),
        ));

        BlockingPrewarmFixture {
            provider,
            entered_rx,
            release_tx,
            cancel_observed,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_with_timeout_reports_step2_when_background_prewarm_outlasts_wait_limit() {
        use auriga_platform::process::ManagedProcessSpec;
        use std::time::Duration;
        use tracing::instrument::WithSubscriber;

        let _log_guard = shutdown_diag_tracing_lock().lock().await;
        let prewarm = build_blocking_prewarm_fixture();

        let (root, paths, host) =
            start_shutdown_diag_test_host_with_env("auri-shutdown-diag-step2", prewarm.provider);
        prewarm
            .entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("后台预热任务必须进入可控阻塞点");

        let mut spec = ManagedProcessSpec::new(std::env::current_exe().expect("test program"));
        spec.args.push("--list".into());
        let mut group = host.process_registry.spawn(&spec).expect("spawn group");

        let step2_log_buf = TestLogBuffer::default();
        let step2_subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(step2_log_buf.clone())
            .finish();
        tracing::callsite::rebuild_interest_cache();

        let step2_timeout = host
            .shutdown_with_timeout(Duration::from_millis(80))
            .with_subscriber(step2_subscriber)
            .await;
        assert!(
            step2_timeout.is_err(),
            "Step 2 后台任务未退出时限时等待必须超时"
        );

        let diag_step2 = host.shutdown_diagnostics_snapshot();
        assert_eq!(diag_step2.outcome, HostShutdownOutcome::WaitTimeout);
        assert!(!diag_step2.completed);
        assert_eq!(diag_step2.wait_limit_ms, Some(80));
        assert_eq!(diag_step2.current_step, 2);
        assert_eq!(diag_step2.step3_substage, None);

        let step2_warn_log = step2_log_buf.contents();
        assert!(
            step2_warn_log.contains("wait_timeout")
                && step2_warn_log.contains("current_step=2")
                && step2_warn_log.contains("step3_substage=None"),
            "Step 2 超时日志必须如实记录阶段 2 与无 Step 3 子阶段：{step2_warn_log}"
        );

        prewarm.release_tx.send(()).expect("release prewarm");
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let snap = host.shutdown_diagnostics_snapshot();
                if snap.current_step == 3 && snap.step3_substage == Some("registry") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("放行 Step 2 预热任务后必须推进至 Step 3 registry 子阶段");
        assert!(
            prewarm.cancel_observed.load(Ordering::Acquire),
            "停机必须向在途后台预热任务传递取消标志"
        );

        group
            .terminate_and_wait(Duration::from_secs(3))
            .expect("reap group");
        host.shutdown_with_timeout(Duration::from_secs(10))
            .await
            .expect("释放受管进程后同一次停机必须正常完成");

        let diag_done = host.shutdown_diagnostics_snapshot();
        assert_eq!(diag_done.outcome, HostShutdownOutcome::Completed);
        assert!(diag_done.completed);
        assert_eq!(diag_done.current_step, 5);
        assert_eq!(diag_done.step3_substage, Some("done"));

        drop(host);
        drop(DirectoryLock::try_acquire(&paths.lock_file, None).expect("lock released"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 验证停机后台任务 panic 时归类为 TaskFailed(Panicked)、冻结阶段耗时且零敏感正文泄漏。
    async fn assert_shutdown_task_panic_diagnostics() {
        use std::sync::Arc;
        use std::time::Duration;
        use tracing::instrument::WithSubscriber;

        const SENSITIVE_SENTINEL: &str = "TOP_SECRET_PROMPT_BODY_9F42_NEVER_LOG";

        let (root_panic, paths_panic, host_panic) =
            start_shutdown_diag_test_host("auri-shutdown-diag-panic");

        let h_for_panic = Arc::clone(&host_panic);
        let panic_task = tokio::spawn(async move {
            h_for_panic.mark_shutdown_step(3);
            if let Ok(mut state) = h_for_panic.shutdown_diag.lock() {
                state.enter_step3_substage("sessions");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            panic!("{SENSITIVE_SENTINEL}");
        });
        *host_panic.shutdown_waiter.lock().await = Some(panic_task);

        let panic_log_buf = TestLogBuffer::default();
        let panic_subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(panic_log_buf.clone())
            .finish();
        tracing::callsite::rebuild_interest_cache();

        let panic_res = host_panic
            .shutdown_with_timeout(Duration::from_secs(5))
            .with_subscriber(panic_subscriber)
            .await;
        assert!(panic_res.is_err(), "停机任务 panic 必须返回 Err");

        let diag_panic = host_panic.shutdown_diagnostics_snapshot();
        assert_eq!(
            diag_panic.outcome,
            HostShutdownOutcome::TaskFailed(HostShutdownTaskErrorKind::Panicked)
        );
        assert!(!diag_panic.completed);
        assert_eq!(diag_panic.current_step, 3);
        assert_eq!(diag_panic.step3_substage, Some("sessions"));
        assert!(diag_panic.current_step_elapsed_ms.is_some());
        assert!(diag_panic.step3_substage_elapsed_ms.is_some());
        assert!(
            diag_panic.wait_elapsed_ms.is_some_and(|ms| ms < 4_000),
            "后台任务 panic 应立即返回而非耗尽等待超时：{diag_panic:?}"
        );

        tokio::time::sleep(Duration::from_millis(35)).await;
        let diag_panic_later = host_panic.shutdown_diagnostics_snapshot();
        assert_eq!(
            diag_panic_later.current_step_elapsed_ms, diag_panic.current_step_elapsed_ms,
            "任务异常结束后阶段耗时必须冻结"
        );
        assert_eq!(
            diag_panic_later.step3_substage_elapsed_ms, diag_panic.step3_substage_elapsed_ms,
            "任务异常结束后子阶段耗时必须冻结"
        );

        let panic_debug = format!("{diag_panic:?}");
        let panic_log = panic_log_buf.contents();
        assert!(
            !panic_debug.contains(SENSITIVE_SENTINEL) && !panic_log.contains(SENSITIVE_SENTINEL),
            "诊断快照与告警日志绝不能包含异常敏感正文"
        );
        assert!(
            panic_log.contains("task_panicked") && panic_log.contains("异常完成"),
            "panic 日志必须明确标记 task_panicked 与异常完成：{panic_log}"
        );
        assert!(
            !panic_log.contains("等待超时"),
            "任务 panic 日志不得误报为等待超时：{panic_log}"
        );

        host_panic.shutdown().await;
        drop(host_panic);
        drop(
            DirectoryLock::try_acquire(&paths_panic.lock_file, None).expect("panic lock released"),
        );
        let _ = std::fs::remove_dir_all(&root_panic);
    }

    /// 验证停机后台任务被取消时归类为 TaskFailed(Cancelled) 并保留子阶段计时。
    async fn assert_shutdown_task_cancel_diagnostics() {
        use std::sync::Arc;
        use std::time::Duration;
        use tracing::instrument::WithSubscriber;

        let (root_cancel, paths_cancel, host_cancel) =
            start_shutdown_diag_test_host("auri-shutdown-diag-cancel");

        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let h_for_cancel = Arc::clone(&host_cancel);
        let cancel_task = tokio::spawn(async move {
            h_for_cancel.mark_shutdown_step(3);
            if let Ok(mut state) = h_for_cancel.shutdown_diag.lock() {
                state.enter_step3_substage("harness");
            }
            let _ = entered_tx.send(());
            std::future::pending::<()>().await;
        });
        let abort_handle = cancel_task.abort_handle();
        *host_cancel.shutdown_waiter.lock().await = Some(cancel_task);
        entered_rx.await.expect("entered cancel stage");
        tokio::time::sleep(Duration::from_millis(15)).await;
        abort_handle.abort();

        let cancel_log_buf = TestLogBuffer::default();
        let cancel_subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(cancel_log_buf.clone())
            .finish();
        tracing::callsite::rebuild_interest_cache();

        let cancel_res = host_cancel
            .shutdown_with_timeout(Duration::from_secs(5))
            .with_subscriber(cancel_subscriber)
            .await;
        assert!(cancel_res.is_err(), "停机任务被取消必须返回 Err");

        let diag_cancel = host_cancel.shutdown_diagnostics_snapshot();
        assert_eq!(
            diag_cancel.outcome,
            HostShutdownOutcome::TaskFailed(HostShutdownTaskErrorKind::Cancelled)
        );
        assert!(!diag_cancel.completed);
        assert_eq!(diag_cancel.current_step, 3);
        assert_eq!(diag_cancel.step3_substage, Some("harness"));
        assert!(diag_cancel.current_step_elapsed_ms.is_some());
        assert!(diag_cancel.step3_substage_elapsed_ms.is_some());
        assert!(
            diag_cancel.wait_elapsed_ms.is_some_and(|ms| ms < 4_000),
            "后台任务被取消应立即返回而非耗尽等待超时：{diag_cancel:?}"
        );

        let cancel_log = cancel_log_buf.contents();
        assert!(
            cancel_log.contains("task_cancelled") && cancel_log.contains("异常完成"),
            "cancel 日志必须明确标记 task_cancelled 与异常完成：{cancel_log}"
        );
        assert!(
            !cancel_log.contains("等待超时"),
            "任务取消日志不得误报为等待超时：{cancel_log}"
        );

        host_cancel.shutdown().await;
        drop(host_cancel);
        drop(
            DirectoryLock::try_acquire(&paths_cancel.lock_file, None)
                .expect("cancel lock released"),
        );
        let _ = std::fs::remove_dir_all(&root_cancel);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_with_timeout_distinguishes_task_panic_and_cancel_without_leaking_payload() {
        let _log_guard = shutdown_diag_tracing_lock().lock().await;
        assert_shutdown_task_panic_diagnostics().await;
        assert_shutdown_task_cancel_diagnostics().await;
    }
}
