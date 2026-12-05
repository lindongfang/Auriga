//! 宿主下行多驱动门面与 `HarnessPort` 统一装配入口（L3）。
//!
//! 按「① 门面统一守卫槽位（风控熔断预检 / 并发信号量 / 只读去重）-> ② `DriverTrack` 静态选路
//! -> ③ `HarnessDriverBackend` 异步执行」三段式流水线组织调度，严禁运行期报错静默跨轨回退。

pub mod blob_bridge;
pub mod drivers;
pub mod read_pool;
pub mod spi;
pub mod watchdog;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use auriga_contract::ContractErrorCategory;
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewEntry, ExternalSessionPage, HarnessConnectionHealth,
    HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, OpenedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_transcript::TranscriptStore;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::harness_adapter::blob_bridge::{
    AttachmentAccessGuard, BlobPromptBudget, TranscriptAttachmentGuard,
};
use crate::harness_adapter::drivers::acp_backend::AcpBackend;
pub use crate::harness_adapter::drivers::acp_backend::DEFAULT_EXTERNAL_READ_WARMER_TTL;
use crate::harness_adapter::drivers::codex_app_server_backend::{
    CodexAppServerBackend, resolve_codex_native_command,
};
pub use crate::harness_adapter::spi::DriverTrack;
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, HarnessDriverBackend, validate_native_session_track_isolation,
};
use crate::login_env::LoginEnvProvider;

/// 宿主 ACP/驱动回合流式空闲看门狗默认超时（5 分钟）。
const DEFAULT_TURN_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// 本地软取消后默认等待受管进程优雅收口的宽限期。
const DEFAULT_SOFT_CANCEL_GRACE_TIMEOUT: Duration = Duration::from_secs(10);

/// 单个已知 Harness 的可执行路径、固定参数及可选覆写环境变量配置。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessCommandSpec {
    /// Harness 可执行文件路径（直接以 `Command::new` 拉起，禁止 Shell 字符串拼接）。
    pub program: PathBuf,
    /// 启动附带参数列表。
    pub args: Vec<OsString>,
    /// 测试或诊断覆写环境变量（严禁打印至日志）。
    pub env_overrides: BTreeMap<String, String>,
}

/// 宿主可配置 Harness 命令注册表（同时承载标准 ACP 与厂商原生协议通道）。
#[derive(Clone, Debug, Default)]
pub struct HarnessRegistryConfig {
    entries: BTreeMap<String, HarnessCommandSpec>,
    native_entries: BTreeMap<String, HarnessCommandSpec>,
    track_hints: BTreeMap<String, DriverTrack>,
}

impl HarnessRegistryConfig {
    /// 创建空的注册表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 从标准环境变量构建默认注册表（支持 `AURIGA_CODEX_APP_SERVER_CMD`、`AURIGA_CODEX_ACP_CMD`、`AURIGA_CODEX_DRIVER` 与 `AURIGA_PI_ACP_CMD`/`AURIGA_PI_ACP_ARGS`）。
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// 基于给定键值读取回调构建注册表（内部及无竞态测试共用）。
    #[must_use]
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::new();
        if let Some(cmd) = lookup("AURIGA_CODEX_ACP_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                cfg.register(
                    "codex",
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args: Vec::new(),
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }
        if let Some(cmd) = lookup("AURIGA_CODEX_APP_SERVER_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let mut args = parse_env_args(lookup("AURIGA_CODEX_APP_SERVER_ARGS").as_deref());
                if args.is_empty() {
                    args = vec![OsString::from("app-server"), OsString::from("--stdio")];
                }
                cfg.register_native(
                    "codex",
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }
        if let Some(driver_mode) = lookup("AURIGA_CODEX_DRIVER")
            && let Some(track) = parse_codex_driver_track(&driver_mode)
            && track != DriverTrack::Auto
        {
            cfg.set_track_hint("codex", track);
        }
        if let Some(cmd) = lookup("AURIGA_PI_ACP_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let args = parse_env_args(lookup("AURIGA_PI_ACP_ARGS").as_deref());
                cfg.register(
                    "pi",
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }
        cfg
    }

    /// 登记或覆盖指定 `harness_id` 的标准 ACP 可执行启动配置。
    pub fn register(&mut self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        self.entries.insert(harness_id.into(), spec);
    }

    /// 查询指定 `harness_id` 的标准 ACP 启动配置。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&HarnessCommandSpec> {
        self.entries.get(harness_id)
    }

    /// 登记或覆盖指定 `harness_id` 的厂商原生控制面可执行启动配置。
    pub fn register_native(&mut self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        self.native_entries.insert(harness_id.into(), spec);
    }

    /// 查询指定 `harness_id` 的厂商原生启动配置。
    #[must_use]
    pub fn get_native(&self, harness_id: &str) -> Option<&HarnessCommandSpec> {
        self.native_entries.get(harness_id)
    }

    /// 配置指定 `harness_id` 的驱动轨道提示（由环境变量解析或代码显式指定）。
    pub fn set_track_hint(&mut self, harness_id: impl Into<String>, track: DriverTrack) {
        self.track_hints.insert(harness_id.into(), track);
    }

    /// 查询指定 `harness_id` 的轨道提示。
    #[must_use]
    pub fn get_track_hint(&self, harness_id: &str) -> Option<DriverTrack> {
        self.track_hints.get(harness_id).copied()
    }
}

fn parse_codex_driver_track(raw: &str) -> Option<DriverTrack> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some(DriverTrack::Auto),
        "acp" | "standard-acp" | "codex-acp" => Some(DriverTrack::StandardAcp),
        "native" | "app-server" | "codex-app-server" => Some(DriverTrack::Native),
        _ => None,
    }
}

fn parse_env_args(raw: Option<&str>) -> Vec<OsString> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[')
        && let Ok(items) = serde_json::from_str::<Vec<String>>(trimmed)
    {
        return items.into_iter().map(OsString::from).collect();
    }
    trimmed.split_whitespace().map(OsString::from).collect()
}

/// 门面风控与熔断预检槽位（供后续 #273 熔断策略实现，当前默认放行）。
pub trait HarnessCircuitBreaker: Send + Sync {
    /// 校验目标 `harness_id` 当前是否允许拉起或继续交互。
    ///
    /// # Errors
    ///
    /// 处于熔断冷却期时返回对应公开错误分类。
    fn check_allowed(&self, harness_id: &str) -> Result<(), ContractErrorCategory>;
}

struct AllowAllCircuitBreaker;

impl HarnessCircuitBreaker for AllowAllCircuitBreaker {
    fn check_allowed(&self, _harness_id: &str) -> Result<(), ContractErrorCategory> {
        Ok(())
    }
}

/// 门面按 `harness_id` 维度的并发槽位守卫。
#[derive(Default)]
struct ConcurrencyGate {
    limits: RwLock<HashMap<String, Arc<Semaphore>>>,
}

impl ConcurrencyGate {
    fn set_limit(&self, harness_id: impl Into<String>, max_concurrent: usize) {
        if let Ok(mut guard) = self.limits.write() {
            guard.insert(
                harness_id.into(),
                Arc::new(Semaphore::new(max_concurrent.max(1))),
            );
        }
    }

    async fn acquire(
        &self,
        harness_id: &str,
    ) -> Result<Option<OwnedSemaphorePermit>, ContractErrorCategory> {
        let sem = {
            let guard = self
                .limits
                .read()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            guard.get(harness_id).cloned()
        };
        match sem {
            Some(s) => s
                .acquire_owned()
                .await
                .map(Some)
                .map_err(|_| ContractErrorCategory::InternalUnavailable),
            None => Ok(None),
        }
    }
}

/// 门面只读 Singleflight 去重槽位（预留供后续读请求并发合并扩展）。
#[derive(Default)]
struct ReadSingleflightSlot;

/// 基于多驱动 SPI 与 [`ManagedProcessRegistry`] 的宿主下行统一门面适配器。
pub struct HostHarnessAdapter {
    registry: Arc<ManagedProcessRegistry>,
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    login_env: Arc<LoginEnvProvider>,
    request_timeout: Duration,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    track_overrides: RwLock<HashMap<String, DriverTrack>>,
    default_track: DriverTrack,
    acp_backend: Arc<AcpBackend>,
    codex_backend: Arc<CodexAppServerBackend>,
    native_backends: RwLock<HashMap<String, Arc<dyn HarnessDriverBackend>>>,
    explicit_native_backends: RwLock<HashSet<String>>,
    circuit_breaker: Arc<dyn HarnessCircuitBreaker>,
    concurrency_gate: Arc<ConcurrencyGate>,
    _read_singleflight: ReadSingleflightSlot,
}

impl HostHarnessAdapter {
    /// 构造默认宿主下行适配器（托管异步登录环境变量提供器，默认请求超时 30 秒、回合空闲看门狗 300 秒）。
    #[must_use]
    pub fn new(registry: Arc<ManagedProcessRegistry>, commands: HarnessRegistryConfig) -> Self {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let login_env = Arc::new(LoginEnvProvider::managed(
            Arc::clone(&registry),
            cancel,
            Duration::from_secs(3),
        ));
        Self::with_env_provider_and_timeout(registry, commands, login_env, Duration::from_secs(30))
    }

    /// 以显式环境快照和请求超时构造适配器（便于加速集成测试）。
    #[must_use]
    pub fn with_env_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: LoginEnvSnapshot,
        request_timeout: Duration,
    ) -> Self {
        Self::with_env_provider_and_timeout(
            registry,
            commands,
            Arc::new(LoginEnvProvider::ready(login_env)),
            request_timeout,
        )
    }

    /// 以共享异步 [`LoginEnvProvider`] 与请求超时构造适配器（供冷启动后台预热使用）。
    #[must_use]
    pub fn with_env_provider_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: Arc<LoginEnvProvider>,
        request_timeout: Duration,
    ) -> Self {
        let commands = Arc::new(RwLock::new(commands));
        let acp_backend = Arc::new(AcpBackend::new(Arc::clone(&commands)));
        let codex_backend = Arc::new(CodexAppServerBackend::new(Arc::clone(&commands)));
        let mut default_natives: HashMap<String, Arc<dyn HarnessDriverBackend>> = HashMap::new();
        default_natives.insert(
            "codex".to_owned(),
            Arc::clone(&codex_backend) as Arc<dyn HarnessDriverBackend>,
        );
        Self {
            registry,
            commands,
            login_env,
            request_timeout,
            turn_idle_timeout: DEFAULT_TURN_IDLE_TIMEOUT,
            approval_timeout: None,
            soft_cancel_grace_timeout: DEFAULT_SOFT_CANCEL_GRACE_TIMEOUT,
            blobs_dir: None,
            attachment_guard: None,
            attachment_budget: BlobPromptBudget::ACP_DEFAULT,
            track_overrides: RwLock::new(HashMap::new()),
            default_track: DriverTrack::Auto,
            acp_backend,
            codex_backend,
            native_backends: RwLock::new(default_natives),
            explicit_native_backends: RwLock::new(HashSet::new()),
            circuit_breaker: Arc::new(AllowAllCircuitBreaker),
            concurrency_gate: Arc::new(ConcurrencyGate::default()),
            _read_singleflight: ReadSingleflightSlot,
        }
    }

    /// 查询当前回合流式空闲超时配置。
    #[must_use]
    pub const fn turn_idle_timeout(&self) -> Duration {
        self.turn_idle_timeout
    }

    /// 查询当前在途待决权限审批超时配置（`None` 表示审批期间挂起）。
    #[must_use]
    pub const fn approval_timeout(&self) -> Option<Duration> {
        self.approval_timeout
    }

    /// 配置回合流式空闲看门狗超时（零值将被安全钳制为 `1ms` 避免假超时）。
    #[must_use]
    pub fn with_turn_idle_timeout(mut self, timeout: Duration) -> Self {
        self.turn_idle_timeout = timeout.max(Duration::from_millis(1));
        self
    }

    /// 配置在存在合法在途待决权限审批时是否暂停看门狗计时（向后兼容包装：`true => None`，`false => Some(turn_idle_timeout)`）。
    #[must_use]
    pub const fn with_suspend_timeout_during_approval(mut self, enabled: bool) -> Self {
        self.approval_timeout = if enabled {
            None
        } else {
            Some(self.turn_idle_timeout)
        };
        self
    }

    /// 显式配置在途待决权限审批超时（`None` 表示审批期间挂起，默认 `None`）。
    #[must_use]
    pub fn with_approval_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.approval_timeout = timeout.map(|d| d.max(Duration::from_millis(1)));
        self
    }

    /// 显式配置本地软取消后的异步强杀宽限期（默认 10 秒）。
    #[must_use]
    pub fn with_soft_cancel_grace_timeout(mut self, timeout: Duration) -> Self {
        self.soft_cancel_grace_timeout = timeout.max(Duration::from_millis(1));
        self
    }

    /// 配置外部原生会话短 TTL 只读连接池回收超时（`Duration::ZERO` 表示禁用缓存）。
    #[must_use]
    pub fn with_external_read_warmer_ttl(mut self, ttl: Duration) -> Self {
        self.acp_backend = Arc::new(
            AcpBackend::new(Arc::clone(&self.commands)).with_external_read_warmer_ttl(ttl),
        );
        self.codex_backend = Arc::new(
            CodexAppServerBackend::new(Arc::clone(&self.commands))
                .with_external_read_warmer_ttl(ttl),
        );
        let has_explicit_codex = self
            .explicit_native_backends
            .read()
            .is_ok_and(|g| g.contains("codex"));
        if !has_explicit_codex && let Ok(mut guard) = self.native_backends.write() {
            guard.insert(
                "codex".to_owned(),
                Arc::clone(&self.codex_backend) as Arc<dyn HarnessDriverBackend>,
            );
        }
        self
    }

    /// 返回当前外部只读连接池配置的 TTL。
    #[must_use]
    pub fn external_read_warmer_ttl(&self) -> Duration {
        self.acp_backend.external_read_warmer_ttl()
    }

    /// 同步取消外部只读连接池后台回收任务（供宿主未显式 `shutdown` 直接 `Drop` 时兜底调用）。
    pub fn cancel_read_warmer_now(&self) {
        self.acp_backend.cancel_read_warmer_now();
        self.codex_backend.cancel_read_warmer_now();
    }

    /// 注入宿主本地 `Blob` 持久化目录（用于已转正附件块的只读加载与分级透传）。
    #[must_use]
    pub fn with_blobs_dir(mut self, blobs_dir: PathBuf) -> Self {
        self.blobs_dir = Some(blobs_dir);
        self
    }

    /// 注入 `TranscriptStore` 作为只读附件会话归属校验守卫（验证 `session_blob_refs` 与 `storage_kind == 'attachment'`）。
    #[must_use]
    pub fn with_transcript_store(mut self, store: Arc<TranscriptStore>) -> Self {
        self.attachment_guard = Some(Arc::new(TranscriptAttachmentGuard::new(store)));
        self
    }

    /// 显式注入自定义附件归属校验器。
    #[must_use]
    pub fn with_attachment_guard(mut self, guard: Arc<dyn AttachmentAccessGuard>) -> Self {
        self.attachment_guard = Some(guard);
        self
    }

    /// 配置提示词内联附件与出站帧字节预算。
    #[must_use]
    pub const fn with_attachment_budget(mut self, budget: BlobPromptBudget) -> Self {
        self.attachment_budget = budget;
        self
    }

    /// 配置默认与按 `harness_id` 覆盖的驱动轨道策略（仅供建连前静态定轨）。
    #[must_use]
    pub fn with_default_track(mut self, track: DriverTrack) -> Self {
        self.default_track = track;
        self
    }

    /// 为指定 `harness_id` 显式配置轨道策略（如强制 `StandardAcp` 或 `Native`）。
    pub fn set_track(&self, harness_id: impl Into<String>, track: DriverTrack) {
        if let Ok(mut guard) = self.track_overrides.write() {
            guard.insert(harness_id.into(), track);
        }
    }

    /// 注册一个原生协议轨道后端实现（供后续方言扩展与多轨隔离测试使用）。
    pub fn register_native_backend(
        &self,
        harness_id: impl Into<String>,
        backend: Arc<dyn HarnessDriverBackend>,
    ) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.explicit_native_backends.write() {
            guard.insert(harness_id.clone());
        }
        if let Ok(mut guard) = self.native_backends.write() {
            guard.insert(harness_id, backend);
        }
    }

    /// 为指定 `harness_id` 配置并发连接信号量上限（供风控与限流使用）。
    pub fn set_concurrency_limit(&self, harness_id: impl Into<String>, max_concurrent: usize) {
        self.concurrency_gate.set_limit(harness_id, max_concurrent);
    }

    /// 注入自定义门面熔断器实现。
    #[must_use]
    pub fn with_circuit_breaker(mut self, breaker: Arc<dyn HarnessCircuitBreaker>) -> Self {
        self.circuit_breaker = breaker;
        self
    }

    /// 返回关联的受管进程树注册表。
    #[must_use]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 动态更新指定 Harness 标准 ACP 命令配置（仅用于测试或运行时热更新配置），并立即失效对应只读池旧连接。
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id.clone(), spec);
        }
        self.acp_backend.bump_harness_generation(&harness_id);
        self.codex_backend.bump_harness_generation(&harness_id);
    }

    /// 动态更新指定 Harness 原生控制面命令配置，并立即失效对应只读池旧连接。
    pub fn set_native_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register_native(harness_id.clone(), spec);
        }
        self.codex_backend.bump_harness_generation(&harness_id);
    }

    /// 宿主停机 Step 3 钩子：排空所有已注册后端缓存与资源。
    pub async fn shutdown(&self) {
        self.acp_backend.shutdown().await;
        self.codex_backend.shutdown().await;
        let native_list: Vec<Arc<dyn HarnessDriverBackend>> = self
            .native_backends
            .read()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        for backend in native_list {
            backend.shutdown().await;
        }
    }

    fn runtime_config(&self) -> DriverRuntimeConfig {
        DriverRuntimeConfig {
            registry: Arc::clone(&self.registry),
            login_env: Arc::clone(&self.login_env),
            request_timeout: self.request_timeout,
            turn_idle_timeout: self.turn_idle_timeout,
            approval_timeout: self.approval_timeout,
            soft_cancel_grace_timeout: self.soft_cancel_grace_timeout,
            blobs_dir: self.blobs_dir.clone(),
            attachment_guard: self.attachment_guard.clone(),
            attachment_budget: self.attachment_budget,
        }
    }

    fn resolve_track(&self, harness_id: &str) -> DriverTrack {
        if let Ok(guard) = self.track_overrides.read()
            && let Some(track) = guard.get(harness_id).copied()
        {
            return track;
        }
        if let Ok(guard) = self.commands.read()
            && let Some(hint) = guard.get_track_hint(harness_id)
        {
            return hint;
        }
        self.default_track
    }

    /// 第二阶段：静态选路——严禁在运行期出错后静默切换轨道重试。
    async fn select_backend(
        &self,
        harness_id: &str,
    ) -> Result<Arc<dyn HarnessDriverBackend>, ContractErrorCategory> {
        let track = self.resolve_track(harness_id);
        let native = self
            .native_backends
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .get(harness_id)
            .cloned();
        let has_explicit_native = self
            .explicit_native_backends
            .read()
            .is_ok_and(|guard| guard.contains(harness_id));
        match track {
            DriverTrack::StandardAcp => {
                Ok(Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>)
            }
            DriverTrack::Native => native.ok_or(ContractErrorCategory::CapabilityUnsupported),
            DriverTrack::Auto => {
                if has_explicit_native && let Some(backend) = native {
                    return Ok(backend);
                }
                let Some(native_backend) = native else {
                    return Ok(Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>);
                };
                let (has_native_cmd, has_acp_cmd) = {
                    let guard = self
                        .commands
                        .read()
                        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                    (
                        guard.get_native(harness_id).is_some(),
                        guard.get(harness_id).is_some(),
                    )
                };
                if has_native_cmd {
                    return Ok(native_backend);
                }
                if has_acp_cmd {
                    return Ok(Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>);
                }
                let env_snap = self.login_env.get_or_capture().await;
                let probe_hit = {
                    let guard = self
                        .commands
                        .read()
                        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                    resolve_codex_native_command(&guard, harness_id, &env_snap).is_some()
                };
                if probe_hit {
                    Ok(native_backend)
                } else {
                    Ok(Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>)
                }
            }
        }
    }
}

impl HarnessPort for HostHarnessAdapter {
    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        self.acp_backend.connection_health(connection_id)
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            self.circuit_breaker.check_allowed(&spec.harness_id)?;
            let permit = self.concurrency_gate.acquire(&spec.harness_id).await?;
            let backend = self.select_backend(&spec.harness_id).await?;
            let runtime = self.runtime_config();
            let opened = backend.start_session(spec, runtime).await?;
            Ok(bind_session_permit(opened, permit))
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            self.circuit_breaker.check_allowed(&spec.harness_id)?;
            let permit = self.concurrency_gate.acquire(&spec.harness_id).await?;
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let runtime = self.runtime_config();
            let opened = backend
                .resume_session(spec, native_session_id, runtime)
                .await?;
            Ok(bind_session_permit(opened, permit))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async move {
            self.circuit_breaker.check_allowed(&spec.harness_id)?;
            let _permit = self.concurrency_gate.acquire(&spec.harness_id).await?;
            let backend = self.select_backend(&spec.harness_id).await?;
            let runtime = self.runtime_config();
            backend.list_external_sessions(spec, cursor, runtime).await
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<Vec<ExternalPreviewEntry>, ContractErrorCategory>> {
        Box::pin(async move {
            self.circuit_breaker.check_allowed(&spec.harness_id)?;
            let _permit = self.concurrency_gate.acquire(&spec.harness_id).await?;
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .preview_external_session(spec, native_session_id, runtime)
                .await
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async move {
            self.circuit_breaker.check_allowed(&spec.harness_id)?;
            let _permit = self.concurrency_gate.acquire(&spec.harness_id).await?;
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .delete_native_session(spec, native_session_id, runtime)
                .await
        })
    }
}

struct PermittedSessionHandle {
    inner: Arc<dyn HarnessSessionHandle>,
    _permit: OwnedSemaphorePermit,
}

impl HarnessSessionHandle for PermittedSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.inner.prompt(text, attachment_blob_ids)
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.inner.cancel()
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.inner.shutdown()
    }
}

fn bind_session_permit(
    mut opened: OpenedHarnessSession,
    permit: Option<OwnedSemaphorePermit>,
) -> OpenedHarnessSession {
    if let Some(permit) = permit {
        opened.handle = Arc::new(PermittedSessionHandle {
            inner: opened.handle,
            _permit: permit,
        });
    }
    opened
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use auriga_control_plane::ports::harness::HarnessStreamEvent;
    use tokio::sync::mpsc;

    use super::*;

    struct DummyHandle;

    impl HarnessSessionHandle for DummyHandle {
        fn prompt(
            &self,
            _: &str,
            _: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct StubBackend {
        track: DriverTrack,
        calls: AtomicUsize,
        fail_with: Option<ContractErrorCategory>,
        shut_down: AtomicBool,
    }

    impl StubBackend {
        fn new(track: DriverTrack, fail_with: Option<ContractErrorCategory>) -> Self {
            Self {
                track,
                calls: AtomicUsize::new(0),
                fail_with,
                shut_down: AtomicBool::new(false),
            }
        }
    }

    impl HarnessDriverBackend for StubBackend {
        fn track(&self) -> DriverTrack {
            self.track
        }

        fn connection_health(
            &self,
            _connection_id: &str,
        ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
            Ok(HarnessConnectionHealth::Ready)
        }

        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let fail = self.fail_with;
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                let (_tx, rx) = mpsc::channel::<HarnessStreamEvent>(1);
                Ok(OpenedHarnessSession {
                    native_session_id: Some("native-1".to_owned()),
                    handle: Arc::new(DummyHandle),
                    events: rx,
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let fail = self.fail_with;
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                let (_tx, rx) = mpsc::channel::<HarnessStreamEvent>(1);
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::new(DummyHandle),
                    events: rx,
                })
            })
        }

        fn list_external_sessions(
            &self,
            _spec: HarnessLaunchSpec,
            _cursor: Option<String>,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async {
                Ok(ExternalSessionPage {
                    sessions: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn preview_external_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<Vec<ExternalPreviewEntry>, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(Vec::new()) })
        }

        fn delete_native_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(true) })
        }

        fn shutdown(&self) -> BoxFuture<'_, ()> {
            self.shut_down.store(true, Ordering::Release);
            Box::pin(async {})
        }
    }

    #[tokio::test]
    async fn acp_027_static_track_isolation_blocks_cross_track_ids_and_no_fallback() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        );

        let native_failing = Arc::new(StubBackend::new(
            DriverTrack::Native,
            Some(ContractErrorCategory::InternalUnavailable),
        ));
        adapter.register_native_backend(
            "codex",
            Arc::clone(&native_failing) as Arc<dyn HarnessDriverBackend>,
        );

        // 1) Auto 模式静态选中已注册 Native 后端后报错，绝不静默回退到 StandardAcp。
        let err = adapter
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: Some("sess-1".to_owned()),
            })
            .await
            .err();
        assert_eq!(err, Some(ContractErrorCategory::InternalUnavailable));
        assert_eq!(native_failing.calls.load(Ordering::Relaxed), 1);

        // 2) StandardAcp 显式拒绝原生保留前缀会话 ID；Native 显式拒绝 StandardAcp 保留前缀。
        adapter.set_track("codex", DriverTrack::StandardAcp);
        assert_eq!(
            adapter
                .resume_session(
                    HarnessLaunchSpec {
                        harness_id: "codex".to_owned(),
                        workspace_path: ".".to_owned(),
                        root_session_id: Some("sess-1".to_owned()),
                    },
                    "codex-thread:t-123".to_owned(),
                )
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
        adapter.set_track("codex", DriverTrack::Native);
        assert_eq!(
            adapter
                .preview_external_session(
                    HarnessLaunchSpec {
                        harness_id: "codex".to_owned(),
                        workspace_path: ".".to_owned(),
                        root_session_id: None,
                    },
                    "acp:sess-999".to_owned(),
                )
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
        // 跨轨拦截发生在进入后端前，未触发任何额外后端调用。
        assert_eq!(native_failing.calls.load(Ordering::Relaxed), 1);

        // 3) 停机排空全部后端。
        adapter.shutdown().await;
        assert!(native_failing.shut_down.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn acp_035_dual_track_routing_priority_and_env_lookup() {
        let mut map = HashMap::new();
        map.insert("AURIGA_CODEX_ACP_CMD", "/mock/codex-acp");
        map.insert("AURIGA_CODEX_APP_SERVER_CMD", "/mock/codex");
        map.insert(
            "AURIGA_CODEX_APP_SERVER_ARGS",
            "[\"app-server\",\"--stdio\"]",
        );
        map.insert("AURIGA_CODEX_DRIVER", "acp");
        let cfg = HarnessRegistryConfig::from_lookup(|k| map.get(k).map(|v| (*v).to_owned()));
        assert_eq!(
            cfg.get("codex").map(|s| s.program.as_path()),
            Some(std::path::Path::new("/mock/codex-acp"))
        );
        assert_eq!(
            cfg.get_native("codex").map(|s| s.program.as_path()),
            Some(std::path::Path::new("/mock/codex"))
        );
        assert_eq!(cfg.get_track_hint("codex"), Some(DriverTrack::StandardAcp));

        let reg = ManagedProcessRegistry::new();
        let adapter_acp = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(&reg),
            cfg,
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        );
        let selected = adapter_acp.select_backend("codex").await.expect("select");
        assert_eq!(selected.track(), DriverTrack::StandardAcp);

        // 仅显式注册原生命令 + Auto => 静态选定 Native。
        let mut native_only = HarnessRegistryConfig::new();
        native_only.register_native(
            "codex",
            HarnessCommandSpec {
                program: PathBuf::from("/mock/codex"),
                args: vec![OsString::from("app-server"), OsString::from("--stdio")],
                env_overrides: BTreeMap::new(),
            },
        );
        let adapter_native = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(&reg),
            native_only,
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        );
        assert_eq!(
            adapter_native
                .select_backend("codex")
                .await
                .expect("select")
                .track(),
            DriverTrack::Native
        );

        assert_acp_only_vs_path_probe_priority(&reg).await;
    }

    async fn assert_acp_only_vs_path_probe_priority(reg: &Arc<ManagedProcessRegistry>) {
        // 仅显式注册 ACP 命令 + Auto（即使 PATH 中存在原生可执行文件）=> 静态保护 StandardAcp。
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let fake_bin_dir = std::env::temp_dir().join(format!("auriga-bin-probe-{nanos}"));
        std::fs::create_dir_all(&fake_bin_dir).expect("mkdir");
        #[cfg(windows)]
        let bin_name = "codex.exe";
        #[cfg(not(windows))]
        let bin_name = "codex";
        let bin_path = fake_bin_dir.join(bin_name);
        std::fs::write(&bin_path, b"dummy").expect("write dummy bin");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
        }
        let env_with_path = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            fake_bin_dir.display().to_string(),
        )]));

        let mut acp_only = HarnessRegistryConfig::new();
        acp_only.register(
            "codex",
            HarnessCommandSpec {
                program: PathBuf::from("/mock/codex-acp"),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
            },
        );
        let adapter_acp_priority = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(reg),
            acp_only,
            env_with_path.clone(),
            Duration::from_secs(2),
        );
        assert_eq!(
            adapter_acp_priority
                .select_backend("codex")
                .await
                .expect("select")
                .track(),
            DriverTrack::StandardAcp
        );

        // Auto + PATH 可见 codex 且未显式注册 ACP => 静态优先选定 Native。
        let adapter_path_probe = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(reg),
            HarnessRegistryConfig::new(),
            env_with_path,
            Duration::from_secs(2),
        );
        assert_eq!(
            adapter_path_probe
                .select_backend("codex")
                .await
                .expect("select")
                .track(),
            DriverTrack::Native
        );

        let _ = std::fs::remove_dir_all(&fake_bin_dir);
    }
}
