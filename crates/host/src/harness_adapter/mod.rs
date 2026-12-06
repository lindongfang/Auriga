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
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, DriverTrackWire, HarnessCapabilities, HarnessCircuitStateWire,
    HarnessConfigUpdateParams, HarnessDoctorEntry, HarnessRuntimeConfigItem,
    HostConcurrencyUpdateParams, HostConcurrencyUpdatedResult, ReviewTargetWire,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessConnectionHealth,
    HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, OpenedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_transcript::TranscriptStore;
use tokio_util::sync::CancellationToken;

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
    DriverRuntimeConfig, HarnessDriverBackend, ShortLivedPermitAcquirer,
    validate_native_session_track_isolation,
};
use crate::harness_guardrails::{
    AGY_MAX_CONCURRENT, AGY_MIN_CONCURRENT, BUILTIN_HARNESS_IDS, ConcurrencyPermit,
    HarnessCircuitBreaker, HarnessConcurrencyGate, HarnessConcurrencyView, HarnessRuntimeStore,
    PermitKind, PoolBlockReason, SingleflightGroup, SingleflightRole, await_singleflight_follower,
    build_runtime_config_item, clamp_global_concurrency_limit, effective_agy_concurrency_cap,
    evaluate_deployment_advisory, guardrail_notice_for,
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

    /// 从标准环境变量构建默认注册表（支持 `AURIGA_CODEX_APP_SERVER_CMD`、`AURIGA_CODEX_ACP_CMD`、`AURIGA_CODEX_DRIVER`、`AURIGA_PI_ACP_CMD`/`ARGS` 与 `AURIGA_AGY_ACP_CMD`/`ARGS`）。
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
        if let Some(cmd) = lookup("AURIGA_AGY_ACP_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let args = match lookup("AURIGA_AGY_ACP_ARGS") {
                    Some(raw) => parse_env_args(Some(&raw)),
                    None => vec![OsString::from("acp")],
                };
                cfg.register(
                    "agy",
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

/// 可选自定义门面风控与熔断扩展策略。
pub trait HarnessCircuitPolicy: Send + Sync {
    /// 校验目标 `harness_id` 当前是否允许拉起或继续交互。
    ///
    /// # Errors
    ///
    /// 处于熔断冷却期时返回对应公开错误分类。
    fn check_allowed(&self, harness_id: &str) -> Result<(), ContractErrorCategory>;
}

type ListSingleflightGroup =
    SingleflightGroup<(String, String, Option<String>), ExternalSessionPage>;
type PreviewSingleflightGroup = SingleflightGroup<(String, String, String), ExternalPreviewResult>;
type RemoteGatewayProbeFn = Arc<dyn Fn() -> bool + Send + Sync>;

/// 控制面闲置热保活会话驱逐回调：参数为 `(target_harness_id, exclude_session_id)`。
pub type IdleSessionEvictorFn =
    Arc<dyn Fn(Option<String>, Option<String>) -> BoxFuture<'static, bool> + Send + Sync>;

struct ConcurrencyCoordinator {
    request_timeout: Duration,
    acp_backend: RwLock<Arc<AcpBackend>>,
    codex_backend: RwLock<Arc<CodexAppServerBackend>>,
    native_backends: Arc<RwLock<HashMap<String, Arc<dyn HarnessDriverBackend>>>>,
    runtime_store: RwLock<Arc<HarnessRuntimeStore>>,
    concurrency_gate: Arc<HarnessConcurrencyGate>,
    circuit_breaker: Arc<HarnessCircuitBreaker>,
    custom_circuit_policy: RwLock<Option<Arc<dyn HarnessCircuitPolicy>>>,
    idle_session_evictor: RwLock<Option<IdleSessionEvictorFn>>,
    default_shutdown_token: RwLock<CancellationToken>,
    shutdown_override: OnceLock<CancellationToken>,
}

impl ConcurrencyCoordinator {
    fn acp_backend(&self) -> Arc<AcpBackend> {
        Arc::clone(
            &self
                .acp_backend
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    fn codex_backend(&self) -> Arc<CodexAppServerBackend> {
        Arc::clone(
            &self
                .codex_backend
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    fn runtime_store(&self) -> Arc<HarnessRuntimeStore> {
        Arc::clone(
            &self
                .runtime_store
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    fn effective_shutdown_token(&self) -> CancellationToken {
        if let Some(tok) = self.shutdown_override.get() {
            return tok.clone();
        }
        self.default_shutdown_token
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn check_circuit_allowed(&self, harness_id: &str) -> Result<(), ContractErrorCategory> {
        if let Some(err) = self.circuit_breaker.open_error(harness_id) {
            return Err(err);
        }
        let policy = self
            .custom_circuit_policy
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(policy) = policy {
            policy.check_allowed(harness_id)?;
        }
        Ok(())
    }

    fn global_limit(&self) -> u32 {
        self.runtime_store().global_max_concurrent_processes()
    }

    fn update_global_limit(&self, requested: u32) -> Result<u32, ContractErrorCategory> {
        let store = self.runtime_store();
        let updated = store.update_global_max_concurrent_processes(requested)?;
        self.concurrency_gate.set_global_limit(updated);
        self.concurrency_gate.clear_non_agy_overrides();
        Ok(updated)
    }

    async fn evict_one_idle_read_cache(&self, target_harness_id: Option<&str>) -> bool {
        let acp = self.acp_backend();
        if acp.evict_one_idle_read_cache(target_harness_id).await {
            return true;
        }
        let codex = self.codex_backend();
        if codex.evict_one_idle_read_cache(target_harness_id).await {
            return true;
        }
        let extra_natives: Vec<Arc<dyn HarnessDriverBackend>> = self
            .native_backends
            .read()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|(k, _)| k.as_str() != "codex")
                    .map(|(_, b)| Arc::clone(b))
                    .collect()
            })
            .unwrap_or_default();
        for backend in extra_natives {
            if backend.evict_one_idle_read_cache(target_harness_id).await {
                return true;
            }
        }
        false
    }

    async fn evict_one_idle_warm_session(
        &self,
        target_harness_id: Option<&str>,
        exclude_session_id: Option<&str>,
    ) -> bool {
        let evictor = self
            .idle_session_evictor
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(evictor) = evictor else {
            return false;
        };
        evictor(
            target_harness_id.map(str::to_owned),
            exclude_session_id.map(str::to_owned),
        )
        .await
    }

    async fn try_evict_for_block_reason(
        &self,
        harness_id: &str,
        reason: PoolBlockReason,
        exclude_root_session_id: Option<&str>,
    ) -> bool {
        match reason {
            PoolBlockReason::HarnessCapReached => {
                if self.evict_one_idle_read_cache(Some(harness_id)).await {
                    return true;
                }
                self.evict_one_idle_warm_session(Some(harness_id), exclude_root_session_id)
                    .await
            }
            PoolBlockReason::GlobalCapReached => {
                // 优先级 0：优先驱逐闲置只读连接（先同驱动、后任意驱动）
                if self.evict_one_idle_read_cache(Some(harness_id)).await {
                    return true;
                }
                if self.evict_one_idle_read_cache(None).await {
                    return true;
                }
                // 优先级 1 & 2：驱逐控制面闲置热会话（先同驱动、后任意驱动；内部按 PrewarmOnly > PromptActive LRU 排序）
                if self
                    .evict_one_idle_warm_session(Some(harness_id), exclude_root_session_id)
                    .await
                {
                    return true;
                }
                self.evict_one_idle_warm_session(None, exclude_root_session_id)
                    .await
            }
        }
    }

    async fn acquire_permit_with_eviction(
        &self,
        harness_id: &str,
        kind: &PermitKind,
        exclude_root_session_id: Option<&str>,
    ) -> Result<ConcurrencyPermit, ContractErrorCategory> {
        self.check_circuit_allowed(harness_id)?;
        let entry = self.runtime_store().get_or_default(harness_id);
        if !entry.enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let shutdown = self.effective_shutdown_token();
        let deadline =
            tokio::time::Instant::now() + self.request_timeout.max(Duration::from_millis(1));
        loop {
            if shutdown.is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let notified = self.concurrency_gate.notified();
            match self.concurrency_gate.try_acquire(harness_id, kind) {
                Ok(permit) => return Ok(permit),
                Err(block_reason) => {
                    if self
                        .try_evict_for_block_reason(
                            harness_id,
                            block_reason,
                            exclude_root_session_id,
                        )
                        .await
                    {
                        continue;
                    }
                }
            }
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return Err(ContractErrorCategory::InternalUnavailable),
                () = tokio::time::sleep_until(deadline) => return Err(ContractErrorCategory::InternalUnavailable),
                () = notified => {}
            }
        }
    }
}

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
    explicit_native_backends: RwLock<HashSet<String>>,
    coordinator: Arc<ConcurrencyCoordinator>,
    list_singleflight: Arc<ListSingleflightGroup>,
    preview_singleflight: Arc<PreviewSingleflightGroup>,
    remote_gateway_probe: RwLock<RemoteGatewayProbeFn>,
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
        let native_backends = Arc::new(RwLock::new(default_natives));
        let coordinator = Arc::new(ConcurrencyCoordinator {
            request_timeout,
            acp_backend: RwLock::new(acp_backend),
            codex_backend: RwLock::new(codex_backend),
            native_backends,
            runtime_store: RwLock::new(Arc::new(HarnessRuntimeStore::in_memory())),
            concurrency_gate: Arc::new(HarnessConcurrencyGate::new()),
            circuit_breaker: Arc::new(HarnessCircuitBreaker::new()),
            custom_circuit_policy: RwLock::new(None),
            idle_session_evictor: RwLock::new(None),
            default_shutdown_token: RwLock::new(CancellationToken::new()),
            shutdown_override: OnceLock::new(),
        });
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
            explicit_native_backends: RwLock::new(HashSet::new()),
            coordinator,
            list_singleflight: Arc::new(SingleflightGroup::new()),
            preview_singleflight: Arc::new(SingleflightGroup::new()),
            remote_gateway_probe: RwLock::new(Arc::new(|| false)),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（仅存非敏感路径与节点并发上限）。
    #[must_use]
    pub fn with_data_dir(self, data_dir: &Path) -> Self {
        let store = Arc::new(HarnessRuntimeStore::load_for_data_dir(data_dir));
        self.coordinator
            .concurrency_gate
            .set_global_limit(store.global_max_concurrent_processes());
        for id in store.ordered_harness_ids() {
            if let Some(explicit) = store.explicit_limit(&id) {
                self.coordinator
                    .concurrency_gate
                    .set_harness_override(&id, Some(explicit));
            }
        }
        *self
            .coordinator
            .runtime_store
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = store;
        self
    }

    /// 注入宿主停机取消令牌，使排队等待许可与只读探测随五步停机同步取消。
    #[must_use]
    pub fn with_shutdown_token(self, token: CancellationToken) -> Self {
        *self
            .coordinator
            .default_shutdown_token
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = token;
        self
    }

    /// 注入控制面闲置热保活会话驱逐回调（用于流式测试及宿主直接装配）。
    #[must_use]
    pub fn with_idle_session_evictor(self, evictor: IdleSessionEvictorFn) -> Self {
        self.bind_idle_session_evictor(evictor);
        self
    }

    /// 在控制面装配完成后绑定控制面闲置热保活会话驱逐回调（弱引用解耦，零循环引用）。
    pub fn bind_idle_session_evictor(&self, evictor: IdleSessionEvictorFn) {
        *self
            .coordinator
            .idle_session_evictor
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(evictor);
    }

    /// 注入宿主远程网关实时开启状态探针，供部署合规建议动态计算使用。
    #[must_use]
    pub fn with_remote_gateway_probe(self, probe: RemoteGatewayProbeFn) -> Self {
        let mut guard = self
            .remote_gateway_probe
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = probe;
        drop(guard);
        self
    }

    /// 在控制面装配完成后补充绑定共享停机令牌与远程网关状态探针（幂等覆盖默认未绑定状态）。
    pub fn bind_runtime_controls(
        &self,
        shutdown_token: CancellationToken,
        remote_gateway_probe: RemoteGatewayProbeFn,
    ) {
        let _ = self.coordinator.shutdown_override.set(shutdown_token);
        let mut guard = self
            .remote_gateway_probe
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = remote_gateway_probe;
    }

    fn effective_shutdown_token(&self) -> CancellationToken {
        self.coordinator.effective_shutdown_token()
    }

    fn is_remote_gateway_enabled(&self) -> bool {
        let probe = {
            let guard = self
                .remote_gateway_probe
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(&*guard)
        };
        probe()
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
    pub fn with_external_read_warmer_ttl(self, ttl: Duration) -> Self {
        let new_acp = Arc::new(
            AcpBackend::new(Arc::clone(&self.commands)).with_external_read_warmer_ttl(ttl),
        );
        let new_codex = Arc::new(
            CodexAppServerBackend::new(Arc::clone(&self.commands))
                .with_external_read_warmer_ttl(ttl),
        );
        *self
            .coordinator
            .acp_backend
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = new_acp;
        *self
            .coordinator
            .codex_backend
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::clone(&new_codex);
        let has_explicit_codex = self
            .explicit_native_backends
            .read()
            .is_ok_and(|g| g.contains("codex"));
        if !has_explicit_codex && let Ok(mut guard) = self.coordinator.native_backends.write() {
            guard.insert(
                "codex".to_owned(),
                new_codex as Arc<dyn HarnessDriverBackend>,
            );
        }
        self
    }

    /// 返回当前外部只读连接池配置的 TTL。
    #[must_use]
    pub fn external_read_warmer_ttl(&self) -> Duration {
        self.coordinator.acp_backend().external_read_warmer_ttl()
    }

    /// 同步取消外部只读连接池后台回收任务（供宿主未显式 `shutdown` 直接 `Drop` 时兜底调用）。
    pub fn cancel_read_warmer_now(&self) {
        self.coordinator.acp_backend().cancel_read_warmer_now();
        self.coordinator.codex_backend().cancel_read_warmer_now();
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
        if let Ok(mut guard) = self.coordinator.native_backends.write() {
            guard.insert(harness_id, backend);
        }
    }

    /// 为指定 `harness_id` 配置并发连接信号量上限（`agy` 自动钳制在 `1..=3`）。
    pub fn set_concurrency_limit(&self, harness_id: impl Into<String>, max_concurrent: usize) {
        let hid = harness_id.into();
        let clamped = u32::try_from(max_concurrent).unwrap_or(u32::MAX);
        let store = self.coordinator.runtime_store();
        let entry = HarnessConfigUpdateParams {
            harness_id: hid.clone(),
            enabled: store.get_or_default(&hid).enabled,
            custom_program: store.get_or_default(&hid).custom_program,
            max_concurrent_processes: Some(clamped.max(1)),
        };
        if let Ok(updated) = store.update(&entry) {
            self.coordinator
                .concurrency_gate
                .set_harness_override(&hid, Some(updated.max_concurrent_processes));
        } else {
            self.coordinator
                .concurrency_gate
                .set_harness_override(&hid, Some(clamped.max(1)));
        }
    }

    /// 注入可选自定义门面熔断扩展策略。
    #[must_use]
    pub fn with_circuit_policy(self, policy: Arc<dyn HarnessCircuitPolicy>) -> Self {
        *self
            .coordinator
            .custom_circuit_policy
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(policy);
        self
    }

    /// 返回关联的受管进程树注册表。
    #[must_use]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 返回指定 `harness_id` 当前在途占用的并发许可数。
    #[must_use]
    pub fn active_process_count(&self, harness_id: &str) -> u32 {
        self.coordinator.concurrency_gate.active_count(harness_id)
    }

    /// 返回全节点当前占用的总并发许可数（含活跃根会话、短期及缓存进程）。
    #[must_use]
    pub fn total_active_process_count(&self) -> u32 {
        self.coordinator.concurrency_gate.total_active_count()
    }

    /// 返回全节点当前活跃根主会话树计数（`activeRootProcesses`）。
    #[must_use]
    pub fn active_root_process_count(&self) -> u32 {
        self.coordinator.concurrency_gate.active_root_count()
    }

    /// 返回全节点当前驻留只读连接池的 `WarmCache` 进程计数。
    #[must_use]
    pub fn warm_cache_process_count(&self) -> u32 {
        self.coordinator.concurrency_gate.warm_cache_count()
    }

    /// 返回风控熔断器只读共享引用。
    #[must_use]
    pub fn circuit_breaker(&self) -> &Arc<HarnessCircuitBreaker> {
        &self.coordinator.circuit_breaker
    }

    /// 动态更新指定 Harness 标准 ACP 命令配置（仅用于测试或运行时热更新配置），并立即失效对应只读池旧连接。
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id.clone(), spec);
        }
        self.coordinator
            .acp_backend()
            .bump_harness_generation(&harness_id);
        self.coordinator
            .codex_backend()
            .bump_harness_generation(&harness_id);
    }

    /// 动态更新指定 Harness 原生控制面命令配置，并立即失效对应只读池旧连接。
    pub fn set_native_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register_native(harness_id.clone(), spec);
        }
        self.coordinator
            .codex_backend()
            .bump_harness_generation(&harness_id);
    }

    /// 宿主停机 Step 3 钩子：排空所有已注册后端缓存与资源。
    pub async fn shutdown(&self) {
        self.coordinator.acp_backend().shutdown().await;
        self.coordinator.codex_backend().shutdown().await;
        let native_list: Vec<Arc<dyn HarnessDriverBackend>> = self
            .coordinator
            .native_backends
            .read()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        for backend in native_list {
            backend.shutdown().await;
        }
    }

    fn runtime_config(&self) -> DriverRuntimeConfig {
        let coord = Arc::clone(&self.coordinator);
        let acquirer: ShortLivedPermitAcquirer = Arc::new(move |harness_id| {
            let coord = Arc::clone(&coord);
            Box::pin(async move {
                coord
                    .acquire_permit_with_eviction(&harness_id, &PermitKind::ShortLived, None)
                    .await
            })
        });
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
            runtime_store: self.coordinator.runtime_store(),
            circuit_breaker: Arc::clone(&self.coordinator.circuit_breaker),
            shutdown_token: self.effective_shutdown_token(),
            active_permit: None,
            short_lived_permit_acquirer: Some(acquirer),
        }
    }

    fn check_circuit_allowed(&self, harness_id: &str) -> Result<(), ContractErrorCategory> {
        self.coordinator.check_circuit_allowed(harness_id)
    }

    async fn acquire_launch_permit(
        &self,
        harness_id: &str,
        kind: &PermitKind,
        exclude_root_session_id: Option<&str>,
    ) -> Result<ConcurrencyPermit, ContractErrorCategory> {
        self.coordinator
            .acquire_permit_with_eviction(harness_id, kind, exclude_root_session_id)
            .await
    }

    /// 采集所有已知 Harness 的运行配置、自动探测路径与熔断状态列表（零子进程拉起）。
    pub async fn snapshot_runtime_configs(&self) -> Vec<HarnessRuntimeConfigItem> {
        let env_snap = self.login_env.get_or_capture().await;
        let remote_enabled = self.is_remote_gateway_enabled();
        let store = self.coordinator.runtime_store();
        let global_limit = store.global_max_concurrent_processes();
        let ids = store.ordered_harness_ids();
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            let entry = store.get_or_default(&id);
            let explicit_limit = store.explicit_limit(&id);
            let detected = self.detect_program_for_inspect(&id, &env_snap).await;
            let circuit = self.coordinator.circuit_breaker.snapshot(&id);
            let advisory = evaluate_deployment_advisory(&id, remote_enabled, env_snap.as_env_map());
            let capabilities = self.inspect_capabilities(&id).await;
            items.push(build_runtime_config_item(
                &id,
                &entry,
                HarnessConcurrencyView {
                    explicit_limit,
                    global_limit,
                    active_processes: self.coordinator.concurrency_gate.active_count(&id),
                },
                detected,
                circuit,
                advisory,
                capabilities,
            ));
        }
        items
    }

    /// 采集用于 `HostDoctor` / `auri doctor` 的脱敏 Harness 诊断条目（可选执行有界 `--probe-acp` 握手）。
    pub async fn inspect_harness_doctor_entries(&self, probe_acp: bool) -> Vec<HarnessDoctorEntry> {
        let env_snap = self.login_env.get_or_capture().await;
        let remote_enabled = self.is_remote_gateway_enabled();
        let store = self.coordinator.runtime_store();
        let global_limit = clamp_global_concurrency_limit(store.global_max_concurrent_processes());
        let ids = BUILTIN_HARNESS_IDS;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let entry = store.get_or_default(id);
            let explicit = store.explicit_limit(id);
            let (binary_found, binary_path) = self.resolve_binary_for_doctor(id, &env_snap).await;
            let mut circuit = self.coordinator.circuit_breaker.snapshot(id);
            let mut acp_probe_ok = None;
            let mut version_summary = None;

            if probe_acp {
                if circuit.state == HarnessCircuitStateWire::Open {
                    acp_probe_ok = Some(false);
                } else if entry.enabled && binary_found {
                    if let Ok(ver) = self.probe_single_acp_handshake(id).await {
                        acp_probe_ok = Some(true);
                        version_summary = ver;
                    } else {
                        acp_probe_ok = Some(false);
                        circuit = self.coordinator.circuit_breaker.snapshot(id);
                    }
                }
            }

            let advisory = evaluate_deployment_advisory(id, remote_enabled, env_snap.as_env_map());
            let guardrail_notice =
                guardrail_notice_for(id, advisory, circuit.state, circuit.reason);
            let capabilities = self.inspect_capabilities(id).await;
            let effective_max = if id == "agy" {
                explicit
                    .unwrap_or(entry.max_concurrent_processes)
                    .clamp(AGY_MIN_CONCURRENT, AGY_MAX_CONCURRENT)
                    .min(effective_agy_concurrency_cap(global_limit))
            } else {
                explicit.unwrap_or(global_limit)
            };
            out.push(HarnessDoctorEntry {
                harness_id: id.to_owned(),
                enabled: entry.enabled,
                binary_found,
                binary_path,
                acp_probe_ok,
                version_summary,
                max_concurrent_processes: effective_max,
                active_processes: self.coordinator.concurrency_gate.active_count(id),
                circuit_state: circuit.state,
                circuit_reason: circuit.reason,
                circuit_opened_at_ms: circuit.opened_at_ms,
                deployment_advisory: advisory,
                guardrail_notice,
                capabilities,
            });
        }
        out
    }

    /// 对指定 Harness 执行单次受控 ACP `initialize` 握手探针并返回脱敏版本摘要（供 `auri doctor --probe-acp` 使用）。
    ///
    /// # Errors
    ///
    /// 并发门控超时、二进制配置无效或对端返回协议/风控错误时返回 [`ContractErrorCategory`]。
    pub async fn probe_single_acp_handshake_for_doctor(
        &self,
        harness_id: &str,
    ) -> Result<Option<String>, ContractErrorCategory> {
        self.probe_single_acp_handshake(harness_id).await
    }

    async fn probe_single_acp_handshake(
        &self,
        harness_id: &str,
    ) -> Result<Option<String>, ContractErrorCategory> {
        let track = self.resolve_selected_track(harness_id).await;
        let permit = self
            .acquire_launch_permit(harness_id, &PermitKind::ShortLived, None)
            .await?;
        let runtime = self.runtime_config();
        let outcome = match track {
            DriverTrack::Native => {
                self.coordinator
                    .codex_backend()
                    .probe_single_initialize_handshake(harness_id, &runtime)
                    .await
            }
            DriverTrack::StandardAcp | DriverTrack::Auto => {
                self.coordinator
                    .acp_backend()
                    .probe_single_acp_handshake(harness_id, &runtime)
                    .await
            }
        };
        drop(permit);
        outcome
    }

    async fn resolve_selected_track(&self, harness_id: &str) -> DriverTrack {
        if let Ok(backend) = self.select_backend(harness_id).await {
            backend.track()
        } else {
            self.resolve_track(harness_id)
        }
    }

    async fn detect_program_for_inspect(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> Option<String> {
        let spec = match self.resolve_selected_track(harness_id).await {
            DriverTrack::Native => self
                .coordinator
                .codex_backend()
                .detect_native_spec(harness_id, env_snap)
                .ok()
                .flatten(),
            DriverTrack::StandardAcp | DriverTrack::Auto => self
                .coordinator
                .acp_backend()
                .detect_registered_or_path_spec(harness_id, env_snap)
                .ok()
                .flatten(),
        };
        spec.map(|cmd| cmd.program.to_string_lossy().into_owned())
    }

    async fn resolve_binary_for_doctor(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> (bool, Option<String>) {
        let store = self.coordinator.runtime_store();
        let resolved = match self.resolve_selected_track(harness_id).await {
            DriverTrack::Native => self
                .coordinator
                .codex_backend()
                .resolve_native_command_spec(harness_id, env_snap, &store),
            DriverTrack::StandardAcp | DriverTrack::Auto => self
                .coordinator
                .acp_backend()
                .resolve_command_spec(harness_id, env_snap, &store),
        };
        match resolved {
            Ok(cmd) => (true, Some(cmd.program.to_string_lossy().into_owned())),
            Err(_) => (false, None),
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

    async fn inspect_capabilities(&self, harness_id: &str) -> HarnessCapabilities {
        if let Ok(backend) = self.select_backend(harness_id).await {
            backend.capabilities_for(harness_id)
        } else {
            let driver_track = match self.resolve_track(harness_id) {
                DriverTrack::Native => DriverTrackWire::Native,
                DriverTrack::StandardAcp | DriverTrack::Auto => DriverTrackWire::StandardAcp,
            };
            HarnessCapabilities {
                driver_track,
                ..HarnessCapabilities::default()
            }
        }
    }

    /// 第二阶段：静态选路——严禁在运行期出错后静默切换轨道重试。
    async fn select_backend(
        &self,
        harness_id: &str,
    ) -> Result<Arc<dyn HarnessDriverBackend>, ContractErrorCategory> {
        let track = self.resolve_track(harness_id);
        let native = self
            .coordinator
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
                Ok(self.coordinator.acp_backend() as Arc<dyn HarnessDriverBackend>)
            }
            DriverTrack::Native => native.ok_or(ContractErrorCategory::CapabilityUnsupported),
            DriverTrack::Auto => {
                if has_explicit_native && let Some(backend) = native {
                    return Ok(backend);
                }
                let Some(native_backend) = native else {
                    return Ok(self.coordinator.acp_backend() as Arc<dyn HarnessDriverBackend>);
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
                    return Ok(self.coordinator.acp_backend() as Arc<dyn HarnessDriverBackend>);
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
                    Ok(self.coordinator.acp_backend() as Arc<dyn HarnessDriverBackend>)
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
        self.coordinator
            .acp_backend()
            .connection_health(connection_id)
    }

    fn circuit_open_error(&self, harness_id: &str) -> Option<ContractErrorCategory> {
        self.coordinator.circuit_breaker.open_error(harness_id)
    }

    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        Box::pin(async move { Ok(self.snapshot_runtime_configs().await) })
    }

    fn update_harness_config(
        &self,
        params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async move {
            let store = self.coordinator.runtime_store();
            let entry = store.update(&params)?;
            let hid = params.harness_id.trim().to_owned();
            if params.max_concurrent_processes.is_some() {
                self.coordinator
                    .concurrency_gate
                    .set_harness_override(&hid, Some(entry.max_concurrent_processes));
            }
            self.coordinator.acp_backend().bump_harness_generation(&hid);
            self.coordinator
                .codex_backend()
                .bump_harness_generation(&hid);
            let env_snap = self.login_env.get_or_capture().await;
            let detected = self.detect_program_for_inspect(&hid, &env_snap).await;
            let circuit = self.coordinator.circuit_breaker.snapshot(&hid);
            let advisory = evaluate_deployment_advisory(
                &hid,
                self.is_remote_gateway_enabled(),
                env_snap.as_env_map(),
            );
            let capabilities = self.inspect_capabilities(&hid).await;
            Ok(build_runtime_config_item(
                &hid,
                &entry,
                HarnessConcurrencyView {
                    explicit_limit: store.explicit_limit(&hid),
                    global_limit: store.global_max_concurrent_processes(),
                    active_processes: self.coordinator.concurrency_gate.active_count(&hid),
                },
                detected,
                circuit,
                advisory,
                capabilities,
            ))
        })
    }

    fn host_concurrency_status(&self) -> BoxFuture<'_, (u32, u32)> {
        Box::pin(async move {
            (
                self.coordinator.global_limit(),
                self.coordinator.concurrency_gate.active_root_count(),
            )
        })
    }

    fn update_host_concurrency(
        &self,
        params: HostConcurrencyUpdateParams,
    ) -> BoxFuture<'_, Result<HostConcurrencyUpdatedResult, ContractErrorCategory>> {
        Box::pin(async move {
            let updated = self
                .coordinator
                .update_global_limit(params.global_max_concurrent_processes)?;
            Ok(HostConcurrencyUpdatedResult {
                global_max_concurrent_processes: updated,
                active_root_processes: self.coordinator.concurrency_gate.active_root_count(),
            })
        })
    }

    fn reset_harness_circuit(
        &self,
        harness_id: String,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async move {
            let hid = harness_id.trim();
            if hid.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let circuit = self.coordinator.circuit_breaker.reset(hid);
            let store = self.coordinator.runtime_store();
            let entry = store.get_or_default(hid);
            let env_snap = self.login_env.get_or_capture().await;
            let detected = self.detect_program_for_inspect(hid, &env_snap).await;
            let advisory = evaluate_deployment_advisory(
                hid,
                self.is_remote_gateway_enabled(),
                env_snap.as_env_map(),
            );
            let capabilities = self.inspect_capabilities(hid).await;
            Ok(build_runtime_config_item(
                hid,
                &entry,
                HarnessConcurrencyView {
                    explicit_limit: store.explicit_limit(hid),
                    global_limit: store.global_max_concurrent_processes(),
                    active_processes: self.coordinator.concurrency_gate.active_count(hid),
                },
                detected,
                circuit,
                advisory,
                capabilities,
            ))
        })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            let backend = self.select_backend(&spec.harness_id).await?;
            let kind = PermitKind::RootSession {
                root_session_id: spec.root_session_id.clone(),
            };
            let permit = self
                .acquire_launch_permit(&spec.harness_id, &kind, spec.root_session_id.as_deref())
                .await?;
            let permit_slot = Arc::new(Mutex::new(Some(permit)));
            let mut runtime = self.runtime_config();
            runtime.active_permit = Some(Arc::clone(&permit_slot));
            let opened = backend.start_session(spec, runtime).await?;
            Ok(bind_session_permit(opened, permit_slot))
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let kind = PermitKind::RootSession {
                root_session_id: spec.root_session_id.clone(),
            };
            let permit = self
                .acquire_launch_permit(&spec.harness_id, &kind, spec.root_session_id.as_deref())
                .await?;
            let permit_slot = Arc::new(Mutex::new(Some(permit)));
            let mut runtime = self.runtime_config();
            runtime.active_permit = Some(Arc::clone(&permit_slot));
            let opened = backend
                .resume_session(spec, native_session_id, runtime)
                .await?;
            Ok(bind_session_permit(opened, permit_slot))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async move {
            self.check_circuit_allowed(&spec.harness_id)?;
            if !self
                .coordinator
                .runtime_store()
                .get_or_default(&spec.harness_id)
                .enabled
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
            let key = (
                spec.harness_id.clone(),
                spec.workspace_path.clone(),
                cursor.clone(),
            );
            let leader = match self.list_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let backend = self.select_backend(&spec.harness_id).await?;
                let outer_permit = if backend.manages_read_warmer_permit() {
                    None
                } else {
                    Some(
                        self.acquire_launch_permit(&spec.harness_id, &PermitKind::ShortLived, None)
                            .await?,
                    )
                };
                let runtime = self.runtime_config();
                let res = backend.list_external_sessions(spec, cursor, runtime).await;
                drop(outer_permit);
                res
            }
            .await;
            leader.finish(outcome)
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        Box::pin(async move {
            self.check_circuit_allowed(&spec.harness_id)?;
            if !self
                .coordinator
                .runtime_store()
                .get_or_default(&spec.harness_id)
                .enabled
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let key = (
                spec.harness_id.clone(),
                spec.workspace_path.clone(),
                native_session_id.clone(),
            );
            let leader = match self.preview_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let outer_permit = if backend.manages_read_warmer_permit() {
                    None
                } else {
                    Some(
                        self.acquire_launch_permit(&spec.harness_id, &PermitKind::ShortLived, None)
                            .await?,
                    )
                };
                let runtime = self.runtime_config();
                let res = backend
                    .preview_external_session(spec, native_session_id, runtime)
                    .await;
                drop(outer_permit);
                res
            }
            .await;
            leader.finish(outcome)
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async move {
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let permit = self
                .acquire_launch_permit(&spec.harness_id, &PermitKind::ShortLived, None)
                .await?;
            let runtime = self.runtime_config();
            let res = backend
                .delete_native_session(spec, native_session_id, runtime)
                .await;
            drop(permit);
            res
        })
    }

    fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        let harness_id = harness_id.to_owned();
        Box::pin(async move { self.inspect_capabilities(&harness_id).await })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async move {
            if source_native_session_id.trim().is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.check_circuit_allowed(&spec.harness_id)?;
            if !self
                .coordinator
                .runtime_store()
                .get_or_default(&spec.harness_id)
                .enabled
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &source_native_session_id)?;
            let permit = self
                .acquire_launch_permit(&spec.harness_id, &PermitKind::ShortLived, None)
                .await?;
            let runtime = self.runtime_config();
            let res = backend
                .fork_thread(spec, source_native_session_id, runtime)
                .await;
            drop(permit);
            res
        })
    }

    fn revert_thread(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        before_native_turn_id: String,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            if native_session_id.trim().is_empty() || before_native_turn_id.trim().is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.check_circuit_allowed(&spec.harness_id)?;
            if !self
                .coordinator
                .runtime_store()
                .get_or_default(&spec.harness_id)
                .enabled
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let permit = self
                .acquire_launch_permit(&spec.harness_id, &PermitKind::ShortLived, None)
                .await?;
            let runtime = self.runtime_config();
            let res = backend
                .revert_thread(spec, native_session_id, before_native_turn_id, runtime)
                .await;
            drop(permit);
            res
        })
    }

    fn notify_idle_session_reclaimable(&self) {
        self.coordinator.concurrency_gate.notify_waiters();
    }

    fn evict_read_warmers_for_workspace<'a>(
        &'a self,
        workspace_path: &'a str,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let acp = self.coordinator.acp_backend();
            acp.evict_read_cache_for_workspace(workspace_path).await;
            let codex = self.coordinator.codex_backend();
            codex.evict_read_cache_for_workspace(workspace_path).await;
            let native_list: Vec<Arc<dyn HarnessDriverBackend>> = self
                .coordinator
                .native_backends
                .read()
                .map(|guard| guard.values().cloned().collect())
                .unwrap_or_default();
            for backend in native_list {
                backend.evict_read_cache_for_workspace(workspace_path).await;
            }
        })
    }
}

struct PermittedSessionHandle {
    inner: Arc<dyn HarnessSessionHandle>,
    permit_slot: Arc<Mutex<Option<ConcurrencyPermit>>>,
}

impl Drop for PermittedSessionHandle {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.permit_slot.lock() {
            let _ = guard.take();
        }
    }
}

impl HarnessSessionHandle for PermittedSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.inner.prompt(text, attachment_blob_ids)
    }

    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.inner
            .prompt_with_effort(text, attachment_blob_ids, effort)
    }

    fn steer<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        self.inner
            .steer(text, attachment_blob_ids, expected_native_turn_id)
    }

    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.inner.revert_thread(before_native_turn_id)
    }

    fn set_session_config<'a>(
        &'a self,
        model: Option<&'a str>,
        permission_mode: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.inner.set_session_config(model, permission_mode)
    }

    fn start_review(
        &self,
        target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        self.inner.start_review(target)
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.inner.cancel()
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let inner = Arc::clone(&self.inner);
        let permit_slot = Arc::clone(&self.permit_slot);
        Box::pin(async move {
            let res = inner.shutdown().await;
            if let Ok(mut guard) = permit_slot.lock() {
                let _ = guard.take();
            }
            res
        })
    }
}

fn bind_session_permit(
    mut opened: OpenedHarnessSession,
    permit_slot: Arc<Mutex<Option<ConcurrencyPermit>>>,
) -> OpenedHarnessSession {
    opened.handle = Arc::new(PermittedSessionHandle {
        inner: opened.handle,
        permit_slot,
    });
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
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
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
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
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
        ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(ExternalPreviewResult::default()) })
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
    async fn acp_038_dual_track_routing_priority_and_env_lookup() {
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
