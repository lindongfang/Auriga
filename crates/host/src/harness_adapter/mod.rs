//! 宿主下行多驱动门面与 `HarnessPort` 统一装配入口（L3）。
//!
//! 基于「内置通用 ACP 默认引擎 + [`DriverPluginRegistry`] 逻辑插件注册中心（路线 1）」、
//! 声明式 [`descriptor::HarnessDescriptor`] 与静态绝对二分选路实现纯直通异步调度：
//! - 命中已注册原生插件 100% 走原生，未命中恒走通用 [`AcpBackend`]，绝不在运行期暗中滑轨；
//! - 仅在修改可执行路径或 `custom_args`、停用/移除启用项或显式触发 `reload_env` 时平滑换代；
//! - 外部只读列表与预览通过规范路径同键 `Singleflight` 去重合并，标准 ACP 查询结束后立即关闭回收子进程。

pub mod descriptor;
pub mod drivers;
pub mod kernel;
pub mod registry;
pub mod spi;
pub mod topology;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    ContractErrorCategory, DriverTrackWire, HarnessCapabilities, HarnessCatalogEntry,
    HarnessConfigRemoveParams, HarnessConfigRemoveResult, HarnessConfigUpdateParams,
    HarnessDoctorEntry, HarnessIntegrationSource, HarnessReloadEnvParams, HarnessReloadEnvResult,
    HarnessRuntimeConfigItem,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessAvailabilityError,
    HarnessInitialSessionConfig, HarnessLaunchSpec, HarnessNativeLifecycle, HarnessPort,
    OpenedHarnessSession, PermissionModeSource, SessionCapabilities, StartedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_transcript::TranscriptStore;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::descriptor::{
    HarnessDescriptor, NativeLifecycle, declarative_descriptor_for,
};
use crate::harness_adapter::drivers::{builtin_catalog_descriptors, builtin_plugin_registry};
use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
    TranscriptAttachmentGuard, sweep_orphan_staged_attachments,
};
pub use crate::harness_adapter::registry::{DriverPluginRegistry, RegistrationError};
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, HarnessDriverBackend, HarnessDriverPlugin, StaticDriverPlugin,
    validate_native_session_track_isolation_with_prefixes,
};
pub use crate::harness_adapter::spi::{
    DriverTrack, HostStartContext, PluginHostOptions, SharedDaemonIdleSleepOverride,
};
use crate::harness_guardrails::{
    HarnessRuntimeStore, SingleflightGroup, SingleflightRole, await_singleflight_follower,
    build_runtime_config_item_with_meta, validate_harness_id,
};
use crate::login_env::LoginEnvProvider;

/// 宿主 ACP/驱动回合流式空闲看门狗默认静默软提示阈值（10 分钟，D8）。
pub const DEFAULT_TURN_IDLE_TIMEOUT: Duration = Duration::from_secs(600);
/// 本地软取消后默认等待受管进程优雅收口的宽限期。
const DEFAULT_SOFT_CANCEL_GRACE_TIMEOUT: Duration = Duration::from_secs(10);
/// 能力探测与诊断握手有界并发上限（避免多慢 CLI 线性串行卡顿及冷启动拉起风暴）。
const MAX_CONCURRENT_HARNESS_PROBES: usize = 4;

/// 单个已知 Harness 的可执行路径、固定入口前缀、驱动参数及可选覆写环境变量配置。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HarnessCommandSpec {
    /// Harness 可执行文件路径（直接以 `Command::new` / `CreateProcessW` 拉起，禁止 Shell 字符串拼接）。
    pub program: PathBuf,
    /// 不可被 `customArgs` 覆盖的固定入口前缀（如经 `.cmd` shim 静态解析出的 Node 标志与入口 JS 脚本）。
    pub fixed_prefix_args: Vec<OsString>,
    /// 启动附带驱动参数列表（可被 `customArgs` 覆写）。
    pub args: Vec<OsString>,
    /// 面向展示与 `doctor` 诊断的原始命令路径（命中 `.cmd` shim 时保留 `.cmd` 路径；原生直连为 `None`）。
    pub display_program: Option<PathBuf>,
    /// 测试或诊断覆写环境变量（严禁打印至日志）。
    pub env_overrides: BTreeMap<String, String>,
}

impl HarnessCommandSpec {
    /// 按序拼接固定入口前缀与有效驱动参数，供进程拉起原语直接透传。
    #[must_use]
    pub fn effective_args(&self) -> Vec<OsString> {
        let mut out = Vec::with_capacity(self.fixed_prefix_args.len() + self.args.len());
        out.extend(self.fixed_prefix_args.iter().cloned());
        out.extend(self.args.iter().cloned());
        out
    }

    /// 返回面向配置展示与诊断的原始程序路径（优先保留 `.cmd` shim 原始路径）。
    #[must_use]
    pub fn display_program_path(&self) -> &Path {
        self.display_program.as_deref().unwrap_or(&self.program)
    }
}

/// 宿主可配置 Harness 统一命令注册表（按 `harness_id` 单表索引，清退双轨命令表）。
#[derive(Clone, Debug, Default)]
pub struct HarnessRegistryConfig {
    entries: BTreeMap<String, HarnessCommandSpec>,
}

impl HarnessRegistryConfig {
    /// 创建空的注册表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 从标准环境变量构建默认注册表（由全部内置 [`HarnessDescriptor`] 统一装配）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn from_env() -> Result<Self, RegistrationError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// 基于给定键值读取回调构建注册表（内部及无竞态测试共用）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn from_lookup<F>(lookup: F) -> Result<Self, RegistrationError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::new();
        for desc in builtin_catalog_descriptors()? {
            desc.register_from_lookup(&mut cfg, &lookup);
        }
        Ok(cfg)
    }

    /// 登记或覆盖指定 `harness_id` 的可执行启动配置。
    pub fn register(&mut self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let id = harness_id.into();
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            self.entries.insert(trimmed.to_owned(), spec);
        }
    }

    /// 查询指定 `harness_id` 的启动配置。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&HarnessCommandSpec> {
        self.entries.get(harness_id.trim())
    }

    /// 返回当前已显式登记的所有 `harness_id`。
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }
}

pub(crate) fn parse_env_args(raw: Option<&str>) -> Vec<OsString> {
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

type ListSingleflightGroup =
    SingleflightGroup<(String, String, Option<String>), ExternalSessionPage>;
type PreviewSingleflightGroup = SingleflightGroup<(String, String, String), ExternalPreviewResult>;

fn canonicalize_workspace_key(workspace_path: &str) -> String {
    let trimmed = workspace_path.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        canonicalize_workspace_path(Path::new(trimmed))
            .map_or_else(|_| trimmed.to_owned(), |p| p.to_string_lossy().into_owned())
    }
}

fn current_unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// 保序有界并发执行辅助函数：限制同时在途任务数不超过 `max_concurrency`，
/// 保留原始条目索引顺序，并在 `shutdown_token` 取消时立即中止未完成任务且不再派发剩余项。
async fn run_bounded_ordered<T, R, F, Fut>(
    items: Vec<T>,
    max_concurrency: usize,
    shutdown_token: &CancellationToken,
    mut make_future: F,
) -> Vec<Option<R>>
where
    R: Send + 'static,
    F: FnMut(T) -> Fut,
    Fut: std::future::Future<Output = R> + Send + 'static,
{
    let total = items.len();
    let mut results: Vec<Option<R>> = std::iter::repeat_with(|| None).take(total).collect();
    if total == 0 || shutdown_token.is_cancelled() {
        return results;
    }

    let limit = max_concurrency.max(1);
    let mut iter = items.into_iter().enumerate();
    let mut join_set: tokio::task::JoinSet<(usize, R)> = tokio::task::JoinSet::new();

    loop {
        while join_set.len() < limit && !shutdown_token.is_cancelled() {
            let Some((idx, item)) = iter.next() else {
                break;
            };
            let fut = make_future(item);
            join_set.spawn(async move { (idx, fut.await) });
        }

        if join_set.is_empty() {
            break;
        }

        tokio::select! {
            biased;
            () = shutdown_token.cancelled() => {
                join_set.abort_all();
                while join_set.join_next().await.is_some() {}
                break;
            }
            joined = join_set.join_next() => {
                match joined {
                    Some(Ok((idx, value))) => {
                        if let Some(slot) = results.get_mut(idx) {
                            *slot = Some(value);
                        }
                    }
                    Some(Err(_)) => {}
                    None => break,
                }
            }
        }
    }

    results
}

/// 将共享插件描述符按实际生效的 `harness_id` 别名动态绑定，
/// 使 `cmd_env_var`/`args_env_var`/`detect_command`/`resolve_command` 按别名独立查表与探测。
pub(crate) struct AliasedDescriptor<'a> {
    inner: &'a dyn HarnessDescriptor,
    effective_id: &'a str,
}

impl<'a> AliasedDescriptor<'a> {
    #[must_use]
    pub(crate) const fn new(inner: &'a dyn HarnessDescriptor, effective_id: &'a str) -> Self {
        Self {
            inner,
            effective_id,
        }
    }
}

impl HarnessDescriptor for AliasedDescriptor<'_> {
    fn harness_id(&self) -> &str {
        self.effective_id
    }

    fn display_name(&self) -> &str {
        self.inner.display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.inner.driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.inner.native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.inner.default_args()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.inner.allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.inner.native_storage_dir_spec()
    }
}

#[derive(Clone, Debug)]
struct CustomPluginDescriptor {
    harness_id: String,
    lifecycle: NativeLifecycle,
}

impl HarnessDescriptor for CustomPluginDescriptor {
    fn harness_id(&self) -> &str {
        &self.harness_id
    }

    fn driver_track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.lifecycle
    }
}

/// 通过持有 `Arc<dyn HarnessDriverPlugin>` 将其 `&dyn HarnessDescriptor` 完整转发为独立 `Arc<dyn HarnessDescriptor>`。
pub(crate) struct PluginDescriptorProxy(pub(crate) Arc<dyn HarnessDriverPlugin>);

impl HarnessDescriptor for PluginDescriptorProxy {
    fn harness_id(&self) -> &str {
        self.0.descriptor().harness_id()
    }

    fn display_name(&self) -> &str {
        self.0.descriptor().display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.0.descriptor().driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.0.descriptor().native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.0.descriptor().default_args()
    }

    fn cmd_env_var(&self) -> String {
        self.0.descriptor().cmd_env_var()
    }

    fn args_env_var(&self) -> String {
        self.0.descriptor().args_env_var()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.0.descriptor().allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.0.descriptor().native_storage_dir_spec()
    }

    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        self.0.descriptor().register_from_lookup(cfg, lookup);
    }

    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        self.0.descriptor().detect_binary_in_env(login_env)
    }

    fn detect_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        self.0.descriptor().detect_command(commands, login_env)
    }

    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        self.0
            .descriptor()
            .resolve_command(commands, login_env, runtime_store)
    }
}

/// 基于内置通用 ACP 默认引擎与 [`DriverPluginRegistry`] 逻辑插件注册中心的宿主下行统一门面适配器。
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
    staged_attachment_cleanup_delay: RwLock<Duration>,
    acp_backend: Arc<crate::harness_adapter::drivers::acp::AcpBackend>,
    plugin_registry: RwLock<DriverPluginRegistry>,
    builtin_ids: Vec<String>,
    runtime_store: RwLock<Arc<HarnessRuntimeStore>>,
    default_shutdown_token: RwLock<CancellationToken>,
    shutdown_override: OnceLock<CancellationToken>,
    list_singleflight: Arc<ListSingleflightGroup>,
    preview_singleflight: Arc<PreviewSingleflightGroup>,
}

impl HostHarnessAdapter {
    /// 构造默认宿主下行适配器（托管异步登录环境变量提供器，默认请求超时 30 秒、回合空闲看门狗 600 秒）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn new(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
    ) -> Result<Self, RegistrationError> {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let login_env = Arc::new(LoginEnvProvider::managed(
            Arc::clone(&registry),
            cancel,
            Duration::from_secs(3),
        ));
        Self::with_env_provider_and_timeout(registry, commands, login_env, Duration::from_secs(30))
    }

    /// 以显式环境快照和请求超时构造适配器（便于加速集成测试）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn with_env_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: LoginEnvSnapshot,
        request_timeout: Duration,
    ) -> Result<Self, RegistrationError> {
        Self::with_env_provider_and_timeout(
            registry,
            commands,
            Arc::new(LoginEnvProvider::ready(login_env)),
            request_timeout,
        )
    }

    /// 以共享异步 [`LoginEnvProvider`] 与请求超时构造适配器（供冷启动后台预热使用）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn with_env_provider_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: Arc<LoginEnvProvider>,
        request_timeout: Duration,
    ) -> Result<Self, RegistrationError> {
        let commands = Arc::new(RwLock::new(commands));
        let acp_backend = Arc::new(crate::harness_adapter::drivers::acp::AcpBackend::new(
            Arc::clone(&commands),
        ));
        let plugin_registry = RwLock::new(builtin_plugin_registry(Arc::clone(&commands))?);
        let builtin_ids = builtin_catalog_descriptors()?
            .iter()
            .map(|d| d.harness_id().trim().to_owned())
            .collect();
        Ok(Self {
            builtin_ids,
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
            staged_attachment_cleanup_delay: RwLock::new(DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY),
            acp_backend,
            plugin_registry,
            runtime_store: RwLock::new(Arc::new(HarnessRuntimeStore::in_memory())),
            default_shutdown_token: RwLock::new(CancellationToken::new()),
            shutdown_override: OnceLock::new(),
            list_singleflight: Arc::new(SingleflightGroup::new()),
            preview_singleflight: Arc::new(SingleflightGroup::new()),
        })
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（保留老用户存量配置；全新冷启动保持待发现状态）。
    #[must_use]
    pub fn with_data_dir(self, data_dir: &Path) -> Self {
        let store = Arc::new(HarnessRuntimeStore::load_for_data_dir(data_dir));
        *self
            .runtime_store
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = store;
        self
    }

    /// 注入宿主停机取消令牌，使排队等待与只读探测随五步停机同步取消。
    #[must_use]
    pub fn with_shutdown_token(self, token: CancellationToken) -> Self {
        *self
            .default_shutdown_token
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = token;
        self
    }

    /// 在控制面装配完成后补充绑定共享停机令牌（幂等覆盖默认未绑定状态）。
    pub fn bind_runtime_controls(&self, shutdown_token: CancellationToken) {
        let _ = self.shutdown_override.set(shutdown_token);
    }

    fn runtime_store(&self) -> Arc<HarnessRuntimeStore> {
        Arc::clone(
            &self
                .runtime_store
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    // 注册在最后一步单次提交。写锁中毒后禁止再写，保留已提交的原生路由和排空对象。
    fn plugins(&self) -> std::sync::RwLockReadGuard<'_, DriverPluginRegistry> {
        self.plugin_registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn is_registered_plugin(&self, harness_id: &str) -> bool {
        self.plugins().contains(harness_id)
    }

    fn registered_plugin(&self, harness_id: &str) -> Option<Arc<dyn HarnessDriverPlugin>> {
        self.plugins().get(harness_id).cloned()
    }

    fn snapshot_plugin_backends(&self) -> Vec<Arc<dyn HarnessDriverBackend>> {
        self.plugins().unique_backends()
    }

    fn snapshot_unique_plugins(&self) -> Vec<Arc<dyn HarnessDriverPlugin>> {
        self.plugins().unique_plugins()
    }

    fn with_descriptor<R>(
        &self,
        harness_id: &str,
        f: impl FnOnce(&dyn HarnessDescriptor) -> R,
    ) -> R {
        let trimmed = harness_id.trim();
        if let Some(plugin) = self.registered_plugin(trimmed) {
            let desc = plugin.descriptor();
            if !trimmed.is_empty() && desc.harness_id().trim() != trimmed {
                let aliased = AliasedDescriptor::new(desc, trimmed);
                f(&aliased)
            } else {
                f(desc)
            }
        } else {
            let desc = declarative_descriptor_for(harness_id);
            f(desc.as_ref())
        }
    }

    fn notify_generation_bumped(&self, harness_id: &str) {
        let trimmed = harness_id.trim();
        if trimmed.is_empty() {
            return;
        }
        self.select_backend(trimmed)
            .bump_harness_generation(trimmed);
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

    /// 同步取消共享守护后台任务（供宿主未显式 `shutdown` 直接 `Drop` 时兜底调用）。
    pub fn cancel_shared_daemon_now(&self) {
        self.acp_backend.cancel_now();
        for backend in self.snapshot_plugin_backends() {
            backend.cancel_now();
        }
    }

    /// 在宿主持有 `host.lock` 且尚未装配活跃控制面会话前，清扫协议中立暂存附件孤儿残渣并触发所有已注册插件启动清理钩子。
    pub fn notify_host_started(&self, ctx: &HostStartContext<'_>) {
        sweep_orphan_staged_attachments(ctx.data_dir);
        for plugin in self.snapshot_unique_plugins() {
            plugin.on_host_start(ctx);
        }
    }

    /// 以显式通用宿主选项配置全部已注册插件（如共享守护空置休眠覆盖策略）。
    #[must_use]
    pub fn with_plugin_host_options(self, opts: PluginHostOptions) -> Self {
        self.apply_plugin_host_options(&opts);
        self
    }

    /// 在运行中下发通用宿主选项给全部已注册插件。
    pub fn apply_plugin_host_options(&self, opts: &PluginHostOptions) {
        for plugin in self.snapshot_unique_plugins() {
            plugin.apply_host_options(opts);
        }
    }

    /// 配置全部已注册共享守护插件的全路由空置自动休眠阈值（`None` 或零时长表示关闭自动休眠）。
    #[must_use]
    pub fn with_shared_daemon_idle_sleep_timeout(self, timeout: Option<Duration>) -> Self {
        let override_val = match timeout {
            Some(d) if !d.is_zero() => SharedDaemonIdleSleepOverride::After(d),
            _ => SharedDaemonIdleSleepOverride::Disabled,
        };
        self.with_plugin_host_options(PluginHostOptions {
            shared_daemon_idle_sleep_timeout: override_val,
        })
    }

    /// 查询指定 `harness_id` 对应共享守护插件的全路由空置自动休眠阈值（`None` 表示已关闭或非共享守护）。
    #[must_use]
    pub fn shared_daemon_idle_sleep_timeout(&self, harness_id: &str) -> Option<Duration> {
        self.registered_plugin(harness_id)
            .and_then(|plugin| plugin.backend().shared_daemon_idle_sleep_timeout())
    }

    /// 配置下行驱动按回合延迟清理暂存只读附件副本的等待时长（默认 30 秒，供端到端测试缩时）。
    pub fn set_staged_attachment_cleanup_delay(&self, delay: Duration) {
        *self
            .staged_attachment_cleanup_delay
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = delay;
    }

    /// 配置标准 ACP 前置能力探测失败后的世代冷却窗口时长（默认 30 秒，供端到端测试缩时）。
    pub fn set_acp_capability_probe_failure_cooldown(&self, cooldown: Duration) {
        self.acp_backend
            .set_capability_probe_failure_cooldown(cooldown);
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

    /// 登记新的原生主插件，已登记的名称不能被替换。
    ///
    /// # Errors
    /// 注册表不可写或插件声明冲突时返回注册错误。
    pub fn register_plugin(
        &self,
        plugin: Arc<dyn HarnessDriverPlugin>,
    ) -> Result<(), RegistrationError> {
        self.plugin_registry
            .write()
            .map_err(|_| RegistrationError::RegistryUnavailable)?
            .register(plugin)
    }

    /// 将新别名绑定到已有主插件，共享前缀、后端和生命周期。
    ///
    /// # Errors
    /// 注册表不可写、名称被占用或目标不是主插件时拒绝绑定。
    pub fn register_alias(&self, alias: &str, primary_id: &str) -> Result<(), RegistrationError> {
        self.plugin_registry
            .write()
            .map_err(|_| RegistrationError::RegistryUnavailable)?
            .register_alias(alias, primary_id)
    }

    /// 为无专属会话前缀的新主项登记后端。
    ///
    /// # Errors
    /// 注册表不可写、名称为空或已占用时拒绝登记。
    pub fn register_native_backend(
        &self,
        harness_id: impl Into<String>,
        backend: Arc<dyn HarnessDriverBackend>,
    ) -> Result<(), RegistrationError> {
        let desc = Arc::new(CustomPluginDescriptor {
            harness_id: harness_id.into().trim().to_owned(),
            lifecycle: backend.native_lifecycle().unwrap_or_default(),
        });
        self.register_plugin(Arc::new(StaticDriverPlugin::new(desc, backend)))
    }

    #[cfg(test)]
    fn replace_backend_for_test(&self, id: &str, backend: Arc<dyn HarnessDriverBackend>) {
        self.plugin_registry
            .write()
            .expect("test registry")
            .replace_backend_for_test(id, backend);
    }

    /// 返回关联的受管进程树注册表。
    #[must_use]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 返回宿主共享的命令注册表句柄（供构造自定义逻辑驱动插件共享；动态修改命令请统一经 [`Self::set_command`] 触发换代）。
    #[must_use]
    pub fn shared_commands(&self) -> Arc<RwLock<HarnessRegistryConfig>> {
        Arc::clone(&self.commands)
    }

    /// 动态更新指定 Harness 可执行命令配置（仅用于测试或运行时热更新配置）。
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id.clone(), spec);
        }
        self.notify_generation_bumped(&harness_id);
    }

    /// 宿主停机 Step 3 钩子：排空所有已注册后端缓存与资源。
    pub async fn shutdown(&self) {
        self.acp_backend.shutdown().await;
        for backend in self.snapshot_plugin_backends() {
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
            runtime_store: self.runtime_store(),
            shutdown_token: self.effective_shutdown_token(),
            staged_attachment_cleanup_delay: *self
                .staged_attachment_cleanup_delay
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        }
    }

    fn ensure_enabled(&self, harness_id: &str) -> Result<(), ContractErrorCategory> {
        if !self.runtime_store().get_or_default(harness_id).enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        Ok(())
    }

    /// 收集目录候选 ID（内置目录 + 已注册逻辑插件，去重并保持内置优先顺序）。
    #[must_use]
    pub fn catalog_harness_ids(&self) -> Vec<String> {
        let mut ids = self.builtin_ids.clone();
        for plugin_id in self.plugins().plugin_ids() {
            if !ids.contains(&plugin_id) {
                ids.push(plugin_id);
            }
        }
        ids
    }

    /// 收集诊断候选 ID（目录候选 + 运行存储已集成项 + 命令注册表已登记项，去重并保持稳定顺序）。
    #[must_use]
    pub fn doctor_harness_ids(&self) -> Vec<String> {
        let mut ids = self.catalog_harness_ids();
        for integrated in self
            .runtime_store()
            .ordered_harness_ids_in_order(&self.catalog_harness_ids())
        {
            if !ids.iter().any(|existing| existing == &integrated) {
                ids.push(integrated);
            }
        }
        if let Ok(guard) = self.commands.read() {
            for registered in guard.keys() {
                if !ids.iter().any(|existing| existing == &registered) {
                    ids.push(registered);
                }
            }
        }
        ids
    }

    fn default_source_for(&self, harness_id: &str) -> HarnessIntegrationSource {
        if self.is_registered_plugin(harness_id) {
            HarnessIntegrationSource::BuiltinPlugin
        } else {
            HarnessIntegrationSource::DeclarativeAcp
        }
    }

    fn ensure_cold_start_discovered(&self, env_snap: &LoginEnvSnapshot) {
        let store = self.runtime_store();
        if store.is_initialized() {
            return;
        }
        let candidates = self.catalog_harness_ids();
        let Ok(commands_guard) = self.commands.read() else {
            return;
        };
        store.ensure_cold_start_discovered(&candidates, |id| {
            let detected =
                self.with_descriptor(id, |desc| desc.detect_command(&commands_guard, env_snap));
            if !matches!(detected, Ok(Some(_))) {
                return None;
            }
            let display_name = self.with_descriptor(id, |desc| desc.display_name().to_owned());
            let source = self.default_source_for(id);
            Some((Some(display_name), source))
        });
    }

    /// 采集当前已集成 Harness 的运行配置、自动探测路径与能力视图（按需发现 + 零强塞未安装项，有界并发能力探测）。
    pub async fn snapshot_runtime_configs(&self) -> Vec<HarnessRuntimeConfigItem> {
        let env_snap = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env_snap);
        let store = self.runtime_store();
        let ids = store.ordered_harness_ids_in_order(&self.catalog_harness_ids());
        let shutdown_token = self.effective_shutdown_token();

        let mut prepared = Vec::with_capacity(ids.len());
        let mut probe_targets = Vec::new();
        for id in ids {
            let entry = store.get_or_default(&id);
            let detected = self.detect_program_for_inspect(&id, &env_snap);
            if entry.enabled
                && !shutdown_token.is_cancelled()
                && (detected.is_some() || self.resolve_binary_for_doctor(&id, &env_snap).0)
            {
                let backend = self.select_backend(&id);
                let mut runtime = self.runtime_config();
                runtime.shutdown_token = shutdown_token.clone();
                probe_targets.push((id.clone(), backend, runtime));
            }
            prepared.push((id, entry, detected));
        }

        let _ = run_bounded_ordered(
            probe_targets,
            MAX_CONCURRENT_HARNESS_PROBES,
            &shutdown_token,
            |(id, backend, runtime)| async move {
                backend.refresh_capabilities(&id, &runtime).await;
            },
        )
        .await;

        let mut items = Vec::with_capacity(prepared.len());
        for (id, entry, detected) in prepared {
            let capabilities = self.inspect_capabilities_with_env(&id, &env_snap);
            let fallback_name = self.with_descriptor(&id, |desc| desc.display_name().to_owned());
            let is_plugin = self.is_registered_plugin(&id);
            let fallback_source = self.default_source_for(&id);
            items.push(build_runtime_config_item_with_meta(
                &id,
                &entry,
                detected,
                capabilities,
                Some(&fallback_name),
                Some(fallback_source),
                !is_plugin,
            ));
        }
        items
    }

    /// 采集本机可按需添加的内置/插件目录条目（含已探测安装态与是否已集成状态）。
    pub async fn snapshot_harness_catalog(&self) -> Vec<HarnessCatalogEntry> {
        let env_snap = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env_snap);
        let store = self.runtime_store();
        let candidate_ids = self.catalog_harness_ids();
        let mut out = Vec::with_capacity(candidate_ids.len());
        for id in candidate_ids {
            let detected_program = self.detect_program_for_inspect(&id, &env_snap);
            let installed = detected_program.is_some();
            let integrated = store.contains(&id);
            let track = self.resolve_track(&id);
            let driver_track = match track {
                DriverTrack::Native => DriverTrackWire::Native,
                DriverTrack::StandardAcp => DriverTrackWire::StandardAcp,
            };
            let (display_name, default_args) = self.with_descriptor(&id, |desc| {
                let name = desc.display_name().to_owned();
                let args = desc
                    .default_args()
                    .into_iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                (name, args)
            });
            out.push(HarnessCatalogEntry {
                harness_id: id,
                display_name,
                driver_track,
                default_args,
                detected_program,
                installed,
                integrated,
            });
        }
        out
    }

    /// 采集用于 `HostDoctor` / `auri doctor` 的脱敏 Harness 诊断条目（可选执行有界并发 `--probe-acp` 握手）。
    pub async fn inspect_harness_doctor_entries(&self, probe_acp: bool) -> Vec<HarnessDoctorEntry> {
        let env_snap = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env_snap);
        let store = self.runtime_store();
        let ids = self.doctor_harness_ids();
        let shutdown_token = self.effective_shutdown_token();

        let mut prepared = Vec::with_capacity(ids.len());
        let mut probe_targets = Vec::new();
        for id in ids {
            let entry = store.get_or_default(&id);
            let (binary_found, binary_path) = self.resolve_binary_for_doctor(&id, &env_snap);
            let probe_slot = if probe_acp && entry.enabled && binary_found {
                let slot = probe_targets.len();
                let backend = self.select_backend(&id);
                let mut runtime = self.runtime_config();
                runtime.shutdown_token = shutdown_token.clone();
                probe_targets.push((id.clone(), backend, runtime));
                Some(slot)
            } else {
                None
            };
            prepared.push((id, entry.enabled, binary_found, binary_path, probe_slot));
        }

        let mut probe_results = if probe_targets.is_empty() {
            Vec::new()
        } else {
            run_bounded_ordered(
                probe_targets,
                MAX_CONCURRENT_HARNESS_PROBES,
                &shutdown_token,
                |(id, backend, runtime)| async move {
                    if runtime.shutdown_token.is_cancelled() {
                        return Err(ContractErrorCategory::InternalUnavailable);
                    }
                    backend.probe_handshake(&id, &runtime).await
                },
            )
            .await
        };

        let mut out = Vec::with_capacity(prepared.len());
        for (id, enabled, binary_found, binary_path, probe_slot) in prepared {
            let (acp_probe_ok, version_summary) = match probe_slot {
                None => (None, None),
                Some(slot_idx) => match probe_results.get_mut(slot_idx).and_then(Option::take) {
                    Some(Ok(ver)) => (Some(true), ver),
                    Some(Err(_)) | None => (Some(false), None),
                },
            };

            let capabilities = self.inspect_capabilities_with_env(&id, &env_snap);
            out.push(HarnessDoctorEntry {
                harness_id: id,
                enabled,
                binary_found,
                binary_path,
                acp_probe_ok,
                version_summary,
                capabilities,
            });
        }
        out
    }

    /// 对指定 Harness 执行单次受控 `initialize` 握手探针并返回脱敏版本摘要（供 `auri doctor --probe-acp` 使用）。
    ///
    /// # Errors
    ///
    /// 停机取消、二进制配置无效或对端返回协议/风控错误时返回 [`ContractErrorCategory`]。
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
        if self.effective_shutdown_token().is_cancelled() {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        self.ensure_enabled(harness_id)?;
        let backend = self.select_backend(harness_id);
        let runtime = self.runtime_config();
        backend.probe_handshake(harness_id, &runtime).await
    }

    /// 查询指定 Harness 当前生效轨道下的原生进程生命周期模型（零子进程拉起）。
    pub fn inspect_native_lifecycle(&self, harness_id: &str) -> NativeLifecycle {
        let backend = self.select_backend(harness_id);
        if backend.track() == DriverTrack::Native {
            let desc_lifecycle = self.with_descriptor(harness_id, |desc| desc.native_lifecycle());
            backend.native_lifecycle().unwrap_or(desc_lifecycle)
        } else {
            NativeLifecycle::SessionProcess
        }
    }

    fn detect_program_for_inspect(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> Option<String> {
        let guard = self.commands.read().ok()?;
        let spec = self
            .with_descriptor(harness_id, |desc| desc.detect_command(&guard, env_snap))
            .ok()
            .flatten()?;
        Some(spec.display_program_path().to_string_lossy().into_owned())
    }

    fn resolve_binary_for_doctor(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> (bool, Option<String>) {
        let store = self.runtime_store();
        let Ok(guard) = self.commands.read() else {
            return (false, None);
        };
        let resolved = self.with_descriptor(harness_id, |desc| {
            desc.resolve_command(&guard, env_snap, &store)
        });
        match resolved {
            Ok(cmd) => (
                true,
                Some(cmd.display_program_path().to_string_lossy().into_owned()),
            ),
            Err(_) => (false, None),
        }
    }

    fn resolve_track(&self, harness_id: &str) -> DriverTrack {
        if self.is_registered_plugin(harness_id) {
            DriverTrack::Native
        } else {
            DriverTrack::StandardAcp
        }
    }

    fn inspect_capabilities_with_env(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        let backend = self.select_backend(harness_id);
        backend.capabilities_with_env(harness_id, env_snap)
    }

    async fn inspect_capabilities(&self, harness_id: &str) -> HarnessCapabilities {
        let backend = self.select_backend(harness_id);
        self.inspect_backend_capabilities(harness_id, backend.as_ref())
            .await
    }

    async fn inspect_backend_capabilities(
        &self,
        harness_id: &str,
        backend: &dyn HarnessDriverBackend,
    ) -> HarnessCapabilities {
        if let Some(env_snap) = self.login_env.cached_snapshot() {
            return backend.capabilities_with_env(harness_id, &env_snap);
        }
        if backend.track() == DriverTrack::Native {
            let env_snap = self.login_env.get_or_capture().await;
            return backend.capabilities_with_env(harness_id, &env_snap);
        }
        backend.capabilities_for(harness_id)
    }

    /// 静态绝对二分选路（纯同步查表）：
    /// 命中 [`DriverPluginRegistry`] 已注册原生插件 100% 走原生，未命中恒走通用 [`AcpBackend`] 兜底；
    /// 严禁在建连或运行期出错后暗中滑轨降级。
    fn select_backend(&self, harness_id: &str) -> Arc<dyn HarnessDriverBackend> {
        let trimmed = harness_id.trim();
        if let Some(backend) = self.plugins().backend_for(trimmed) {
            return backend;
        }
        Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>
    }

    /// 在单次读锁内原子读取目标后端、目标插件原生会话前缀与全量已注册原生前缀并执行最长前缀隔离校验。
    fn select_backend_and_validate_native_session(
        &self,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Arc<dyn HarnessDriverBackend>, ContractErrorCategory> {
        let trimmed = harness_id.trim();
        let (backend, target_prefix, registered_prefixes) = {
            let guard = self
                .plugin_registry
                .read()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let (backend, target_prefix) = if let Some((plugin, prefix)) = guard.resolve(trimmed) {
                (plugin.backend(), prefix)
            } else {
                (
                    Arc::clone(&self.acp_backend) as Arc<dyn HarnessDriverBackend>,
                    None,
                )
            };
            let prefixes = guard.registered_native_prefixes();
            (backend, target_prefix, prefixes)
        };
        validate_native_session_track_isolation_with_prefixes(
            backend.track(),
            native_session_id,
            target_prefix,
            &registered_prefixes,
        )?;
        Ok(backend)
    }
}

impl HarnessPort for HostHarnessAdapter {
    fn check_session_create_availability<'a>(
        &'a self,
        harness_id: &'a str,
    ) -> BoxFuture<'a, Result<(), HarnessAvailabilityError>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(HarnessAvailabilityError::Unavailable);
            }
            if !self.runtime_store().get_or_default(harness_id).enabled {
                return Err(HarnessAvailabilityError::Disabled);
            }
            Ok(())
        })
    }

    fn native_lifecycle(&self, harness_id: &str) -> BoxFuture<'_, HarnessNativeLifecycle> {
        let lifecycle = match self.inspect_native_lifecycle(harness_id) {
            NativeLifecycle::SharedServer => HarnessNativeLifecycle::SharedServer,
            NativeLifecycle::SessionProcess => HarnessNativeLifecycle::SessionProcess,
        };
        Box::pin(async move { lifecycle })
    }

    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        Box::pin(async move { Ok(self.snapshot_runtime_configs().await) })
    }

    fn list_harness_catalog(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessCatalogEntry>, ContractErrorCategory>> {
        Box::pin(async move { Ok(self.snapshot_harness_catalog().await) })
    }

    fn update_harness_config(
        &self,
        params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async move {
            let hid = validate_harness_id(&params.harness_id)?;
            let is_plugin = self.is_registered_plugin(&hid);
            // 严禁声明式 ACP 热添加请求覆盖已注册的内置原生插件 ID。
            if is_plugin
                && matches!(
                    params.source,
                    Some(HarnessIntegrationSource::DeclarativeAcp)
                )
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let initial_env = self.login_env.get_or_capture().await;
            if !self.runtime_store().is_initialized() {
                self.ensure_cold_start_discovered(&initial_env);
            }

            let store = self.runtime_store();
            let prev = store.get_or_default(&hid);
            let current_capabilities = self.inspect_capabilities(&hid).await;
            let normalized_params = HarnessConfigUpdateParams {
                harness_id: hid.clone(),
                source: params
                    .source
                    .or_else(|| Some(self.default_source_for(&hid))),
                ..params
            };
            let entry = store.update_with_capabilities_in_env(
                &normalized_params,
                &current_capabilities,
                &initial_env,
            )?;

            // D9 精准白名单换代：仅当可执行路径变化、custom_args 变化或停用驱动时触发平滑换代。
            let should_bump_generation = prev.custom_program != entry.custom_program
                || prev.custom_args != entry.custom_args
                || (prev.enabled && !entry.enabled);
            let capabilities = if should_bump_generation {
                self.notify_generation_bumped(&hid);
                self.inspect_capabilities(&hid).await
            } else {
                current_capabilities
            };

            let env_snap = self.login_env.get_or_capture().await;
            let detected = self.detect_program_for_inspect(&hid, &env_snap);
            let fallback_name = self.with_descriptor(&hid, |desc| desc.display_name().to_owned());
            let fallback_source = self.default_source_for(&hid);
            Ok(build_runtime_config_item_with_meta(
                &hid,
                &entry,
                detected,
                capabilities,
                Some(&fallback_name),
                Some(fallback_source),
                !is_plugin,
            ))
        })
    }

    fn remove_harness_config(
        &self,
        params: HarnessConfigRemoveParams,
    ) -> BoxFuture<'_, Result<HarnessConfigRemoveResult, ContractErrorCategory>> {
        Box::pin(async move {
            let hid = validate_harness_id(&params.harness_id)?;
            if !self.runtime_store().is_initialized() {
                let env_snap = self.login_env.get_or_capture().await;
                self.ensure_cold_start_discovered(&env_snap);
            }
            // 内置原生逻辑插件受保护，不允许通过声明式移除从插件注册中心摘除。
            if self.is_registered_plugin(&hid) {
                return Ok(HarnessConfigRemoveResult {
                    harness_id: hid,
                    removed: false,
                });
            }
            let store = self.runtime_store();
            let prev = store.get(&hid);
            let removed = store.remove(&hid)?;
            if removed && prev.is_some_and(|entry| entry.enabled) {
                self.notify_generation_bumped(&hid);
            }
            Ok(HarnessConfigRemoveResult {
                harness_id: hid,
                removed,
            })
        })
    }

    fn reload_env(
        &self,
        params: HarnessReloadEnvParams,
    ) -> BoxFuture<'_, Result<HarnessReloadEnvResult, ContractErrorCategory>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let target_id = match params.harness_id.as_deref() {
                Some(raw) => Some(validate_harness_id(raw)?),
                None => None,
            };

            let (env_snap, env_revision) = self.login_env.reload().await;
            self.ensure_cold_start_discovered(&env_snap);
            let store = self.runtime_store();

            let mut reloaded_harness_ids = Vec::new();
            if let Some(ref hid) = target_id {
                let is_known = store.contains(hid) || self.is_registered_plugin(hid);
                if is_known && store.get_or_default(hid).enabled {
                    self.notify_generation_bumped(hid);
                    reloaded_harness_ids.push(hid.clone());
                }
            } else {
                let mut candidates =
                    store.ordered_harness_ids_in_order(&self.catalog_harness_ids());
                for plugin_id in self.plugins().plugin_ids() {
                    if !candidates.contains(&plugin_id) {
                        candidates.push(plugin_id);
                    }
                }
                for hid in candidates {
                    if store.get_or_default(&hid).enabled {
                        self.notify_generation_bumped(&hid);
                        reloaded_harness_ids.push(hid);
                    }
                }
            }

            let path_entries_count =
                u32::try_from(env_snap.path_entries().len()).unwrap_or(u32::MAX);
            Ok(HarnessReloadEnvResult {
                env_revision,
                path_entries_count,
                reloaded_harness_ids,
                reloaded_at_ms: current_unix_millis(),
            })
        })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self.select_backend(&spec.harness_id);
            let runtime = self.runtime_config();
            backend.start_session(spec, runtime).await
        })
    }

    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self.select_backend(&spec.harness_id);
            let runtime = self.runtime_config();
            backend
                .start_session_with_config(spec, initial_config, runtime)
                .await
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self
                .select_backend_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .resume_session(spec, native_session_id, runtime)
                .await
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let ws_key = canonicalize_workspace_key(&spec.workspace_path);
            let key = (spec.harness_id.clone(), ws_key, cursor.clone());
            let leader = match self.list_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let backend = self.select_backend(&spec.harness_id);
                let runtime = self.runtime_config();
                backend.list_external_sessions(spec, cursor, runtime).await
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
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self
                .select_backend_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let ws_key = canonicalize_workspace_key(&spec.workspace_path);
            let key = (spec.harness_id.clone(), ws_key, native_session_id.clone());
            let leader = match self.preview_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let runtime = self.runtime_config();
                backend
                    .preview_external_session(spec, native_session_id, runtime)
                    .await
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
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self
                .select_backend_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .delete_native_session(spec, native_session_id, runtime)
                .await
        })
    }

    fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        let harness_id = harness_id.to_owned();
        Box::pin(async move { self.inspect_capabilities(&harness_id).await })
    }

    fn session_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        workspace: Option<&'a str>,
    ) -> BoxFuture<'a, SessionCapabilities> {
        Box::pin(async move {
            let backend = self.select_backend(harness_id);
            if let Some(snapshot) = backend.session_capabilities_for(harness_id, workspace) {
                return snapshot;
            }
            SessionCapabilities {
                capabilities: self
                    .inspect_backend_capabilities(harness_id, backend.as_ref())
                    .await,
                permission_source: PermissionModeSource::Static,
            }
        })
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
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self.select_backend_and_validate_native_session(
                &spec.harness_id,
                &source_native_session_id,
            )?;
            let runtime = self.runtime_config();
            backend
                .fork_thread(spec, source_native_session_id, runtime)
                .await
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
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let backend = self
                .select_backend_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .revert_thread(spec, native_session_id, before_native_turn_id, runtime)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use auriga_control_plane::ports::harness::{HarnessSessionHandle, HarnessStreamEvent};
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
        start_with_config_calls: AtomicUsize,
        last_initial_config: std::sync::Mutex<Option<HarnessInitialSessionConfig>>,
        generation_bumps: AtomicUsize,
        probe_calls: AtomicUsize,
        cancel_calls: AtomicUsize,
        shutdown_calls: AtomicUsize,
        probe_summary: Option<&'static str>,
        lifecycle: Option<NativeLifecycle>,
        fail_with: Option<ContractErrorCategory>,
        initial_config_applied: bool,
        shut_down: AtomicBool,
    }

    impl StubBackend {
        fn new(track: DriverTrack, fail_with: Option<ContractErrorCategory>) -> Self {
            Self {
                track,
                calls: AtomicUsize::new(0),
                start_with_config_calls: AtomicUsize::new(0),
                last_initial_config: std::sync::Mutex::new(None),
                generation_bumps: AtomicUsize::new(0),
                probe_calls: AtomicUsize::new(0),
                cancel_calls: AtomicUsize::new(0),
                shutdown_calls: AtomicUsize::new(0),
                probe_summary: Some("stub-native 1.0"),
                lifecycle: None,
                fail_with,
                initial_config_applied: false,
                shut_down: AtomicBool::new(false),
            }
        }
    }

    impl HarnessDriverBackend for StubBackend {
        fn track(&self) -> DriverTrack {
            self.track
        }

        fn native_lifecycle(&self) -> Option<NativeLifecycle> {
            self.lifecycle
        }

        fn bump_harness_generation(&self, _harness_id: &str) {
            self.generation_bumps.fetch_add(1, Ordering::Relaxed);
        }

        fn probe_handshake<'a>(
            &'a self,
            _harness_id: &'a str,
            _runtime: &'a DriverRuntimeConfig,
        ) -> BoxFuture<'a, Result<Option<String>, ContractErrorCategory>> {
            self.probe_calls.fetch_add(1, Ordering::Relaxed);
            let fail = self.fail_with;
            let summary = self.probe_summary.map(str::to_owned);
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                Ok(summary)
            })
        }

        fn cancel_now(&self) {
            self.cancel_calls.fetch_add(1, Ordering::Relaxed);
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
                    initial_session_options: BTreeMap::new(),
                })
            })
        }

        fn start_session_with_config(
            &self,
            spec: HarnessLaunchSpec,
            initial_config: HarnessInitialSessionConfig,
            runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
            self.start_with_config_calls.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut guard) = self.last_initial_config.lock() {
                *guard = Some(initial_config);
            }
            let applied = self.initial_config_applied;
            Box::pin(async move {
                let session = self.start_session(spec, runtime).await?;
                Ok(StartedHarnessSession {
                    session,
                    initial_config_applied: applied,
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
                    initial_session_options: BTreeMap::new(),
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
            self.shutdown_calls.fetch_add(1, Ordering::Relaxed);
            self.shut_down.store(true, Ordering::Release);
            Box::pin(async {})
        }
    }

    fn test_adapter() -> HostHarnessAdapter {
        HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog")
    }

    #[tokio::test]
    async fn poisoned_registry_rejects_writes_but_preserves_native_routes_and_shutdown() {
        let adapter = test_adapter();
        let backend = Arc::new(StubBackend::new(DriverTrack::Native, None));
        adapter
            .register_native_backend("original", backend.clone())
            .unwrap();
        let spec = || HarnessLaunchSpec {
            harness_id: "original".to_owned(),
            workspace_path: ".".to_owned(),
            root_session_id: None,
        };
        adapter.start_session(spec()).await.unwrap();
        assert_eq!(backend.calls.load(Ordering::Relaxed), 1);
        let ids = adapter.catalog_harness_ids();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = adapter.plugin_registry.write().unwrap();
            panic!("simulate interrupted registration");
        }));
        assert!(poisoned.is_err());
        assert_eq!(
            adapter.register_native_backend("new", backend.clone()),
            Err(RegistrationError::RegistryUnavailable)
        );
        assert_eq!(
            adapter.register_alias("new", "original"),
            Err(RegistrationError::RegistryUnavailable)
        );
        assert_eq!(adapter.catalog_harness_ids(), ids);
        adapter.start_session(spec()).await.unwrap();
        assert_eq!(backend.calls.load(Ordering::Relaxed), 2);
        assert_eq!(adapter.acp_backend.start_calls.load(Ordering::Relaxed), 0);
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;
        assert_eq!(backend.cancel_calls.load(Ordering::Relaxed), 1);
        assert_eq!(backend.shutdown_calls.load(Ordering::Relaxed), 1);
    }

    struct CountingPlugin {
        descriptor: CustomPluginDescriptor,
        prefix: &'static str,
        backend: Arc<StubBackend>,
        starts: AtomicUsize,
        options: AtomicUsize,
    }

    impl HarnessDriverPlugin for CountingPlugin {
        fn harness_id(&self) -> &str {
            self.descriptor.harness_id()
        }
        fn descriptor(&self) -> &dyn HarnessDescriptor {
            &self.descriptor
        }
        fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
            self.backend.clone()
        }
        fn native_session_prefix(&self) -> Option<&'static str> {
            Some(self.prefix)
        }
        fn on_host_start(&self, _: &HostStartContext<'_>) {
            self.starts.fetch_add(1, Ordering::Relaxed);
        }
        fn apply_host_options(&self, _: &PluginHostOptions) {
            self.options.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[tokio::test]
    async fn aliases_notify_each_plugin_and_drain_each_backend_once() {
        let adapter = test_adapter();
        let backend = || Arc::new(StubBackend::new(DriverTrack::Native, None));
        let plugin = |id: &str, prefix: &'static str, backend: Arc<StubBackend>| {
            Arc::new(CountingPlugin {
                descriptor: CustomPluginDescriptor {
                    harness_id: id.to_owned(),
                    lifecycle: NativeLifecycle::SharedServer,
                },
                prefix,
                backend,
                starts: AtomicUsize::new(0),
                options: AtomicUsize::new(0),
            })
        };
        let first = plugin("one", "one:", backend());
        let shared = plugin("two", "two:", Arc::clone(&first.backend));
        let independent = plugin("three", "three:", backend());
        let rejected = plugin("four", "one:", backend());
        for item in [&first, &shared, &independent] {
            adapter.register_plugin(item.clone()).unwrap();
        }
        adapter.register_alias("alias-a", "one").unwrap();
        adapter.register_alias("alias-b", "one").unwrap();
        assert_eq!(
            adapter.register_plugin(rejected.clone()),
            Err(RegistrationError::PrefixConflict)
        );

        let root = std::env::temp_dir().join(format!(
            "auriga-hooks-{}-{}",
            std::process::id(),
            current_unix_millis()
        ));
        std::fs::create_dir(&root).unwrap();
        adapter.apply_plugin_host_options(&PluginHostOptions::default());
        adapter.notify_host_started(&HostStartContext { data_dir: &root });
        std::fs::remove_dir(&root).unwrap();
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;
        for (item, count) in [(&first, 1), (&shared, 1), (&independent, 1), (&rejected, 0)] {
            assert_eq!(item.starts.load(Ordering::Relaxed), count);
            assert_eq!(item.options.load(Ordering::Relaxed), count);
            assert_eq!(item.backend.cancel_calls.load(Ordering::Relaxed), count);
            assert_eq!(item.backend.shutdown_calls.load(Ordering::Relaxed), count);
            assert_eq!(item.backend.generation_bumps.load(Ordering::Relaxed), 0);
        }
    }

    struct MinimalNativeBackend;

    impl HarnessDriverBackend for MinimalNativeBackend {
        fn track(&self) -> DriverTrack {
            DriverTrack::Native
        }

        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            panic!("optional operations must not start a session");
        }
    }

    #[tokio::test]
    async fn optional_session_operations_are_rejected_by_minimal_backend() {
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");
        let runtime = adapter.runtime_config();
        let registry_before = format!("{:?}", runtime.registry);
        let backend: &dyn HarnessDriverBackend = &MinimalNativeBackend;
        let spec = HarnessLaunchSpec {
            harness_id: "minimal-native".to_owned(),
            workspace_path: std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            root_session_id: Some("root-session".to_owned()),
        };
        let native_id = "native-session".to_owned();
        let unsupported = ContractErrorCategory::CapabilityUnsupported;

        assert_eq!(backend.capabilities(), HarnessCapabilities::default());
        assert_eq!(
            backend
                .resume_session(spec.clone(), native_id.clone(), runtime.clone())
                .await
                .err(),
            Some(unsupported)
        );
        assert_eq!(
            backend
                .list_external_sessions(spec.clone(), Some("next-page".to_owned()), runtime.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            backend
                .preview_external_session(spec.clone(), native_id.clone(), runtime.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            backend
                .delete_native_session(spec.clone(), native_id.clone(), runtime.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            backend
                .fork_thread(spec.clone(), native_id.clone(), runtime.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            backend
                .revert_thread(spec, native_id, "native-turn".to_owned(), runtime.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            format!("{:?}", runtime.registry),
            registry_before,
            "optional operations must not register a managed process"
        );
    }

    #[test]
    fn default_turn_idle_timeout_is_ten_minutes() {
        assert_eq!(DEFAULT_TURN_IDLE_TIMEOUT, Duration::from_secs(600));
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");
        assert_eq!(adapter.turn_idle_timeout(), Duration::from_secs(600));
    }

    #[tokio::test]
    async fn acp_027_static_binary_routing_blocks_cross_track_ids_and_zero_fallback() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");

        let native_failing = Arc::new(StubBackend::new(
            DriverTrack::Native,
            Some(ContractErrorCategory::InternalUnavailable),
        ));
        adapter.replace_backend_for_test(
            "codex",
            Arc::clone(&native_failing) as Arc<dyn HarnessDriverBackend>,
        );

        // 1) 静态二分选路：命中注册插件 100% 走原生，出错绝不暗中滑轨到 StandardAcp。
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

        // 2) 未注册原生插件的工具恒走 StandardAcp，且显式拒绝原生保留前缀；Native 拒绝 StandardAcp 保留前缀。
        assert_eq!(
            adapter
                .resume_session(
                    HarnessLaunchSpec {
                        harness_id: "pi".to_owned(),
                        workspace_path: ".".to_owned(),
                        root_session_id: Some("sess-1".to_owned()),
                    },
                    "codex-thread:t-123".to_owned(),
                )
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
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
        assert_eq!(native_failing.calls.load(Ordering::Relaxed), 1);

        // 3) 停机排空全部后端。
        adapter.shutdown().await;
        assert!(native_failing.shut_down.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn harness_port_forwards_native_lifecycle_and_start_session_with_config() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");

        assert_eq!(
            adapter.native_lifecycle("codex").await,
            HarnessNativeLifecycle::SharedServer
        );
        assert_eq!(
            adapter.native_lifecycle("agy").await,
            HarnessNativeLifecycle::SessionProcess
        );

        let mut custom_stub = StubBackend::new(DriverTrack::Native, None);
        custom_stub.lifecycle = Some(NativeLifecycle::SharedServer);
        custom_stub.initial_config_applied = true;
        let custom_arc = Arc::new(custom_stub);
        adapter.replace_backend_for_test(
            "codex",
            Arc::clone(&custom_arc) as Arc<dyn HarnessDriverBackend>,
        );

        let started = adapter
            .start_session_with_config(
                HarnessLaunchSpec {
                    harness_id: "codex".to_owned(),
                    workspace_path: ".".to_owned(),
                    root_session_id: Some("sess-cfg".to_owned()),
                },
                HarnessInitialSessionConfig {
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: BTreeMap::new(),
                },
            )
            .await
            .expect("start_session_with_config");
        assert!(started.initial_config_applied);
        assert_eq!(
            custom_arc.start_with_config_calls.load(Ordering::Relaxed),
            1
        );
        assert_eq!(
            custom_arc
                .last_initial_config
                .lock()
                .expect("lock")
                .as_ref()
                .and_then(|c| c.model.as_deref()),
            Some("gpt-5.4")
        );
    }

    #[tokio::test]
    async fn legacy_dual_track_env_vars_are_cleared_and_missing_native_binary_fails_directly() {
        let mut map = HashMap::new();
        map.insert("AURIGA_CODEX_ACP_CMD", "/legacy/codex-acp");
        map.insert("AURIGA_CODEX_DRIVER", "acp");
        map.insert("AURIGA_AGY_ACP_CMD", "/mock/agy");
        let cfg = HarnessRegistryConfig::from_lookup(|k| map.get(k).map(|v| (*v).to_owned()))
            .expect("driver catalog");
        assert!(cfg.get("codex").is_none());
        assert_eq!(
            cfg.get("agy").map(|s| s.program.as_path()),
            Some(Path::new("/mock/agy"))
        );

        // 缺失 codex 二进制时静态命中原生插件且直接报错（绝不暗中滑轨到 StandardAcp）。
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            cfg,
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");
        assert_eq!(adapter.select_backend("codex").track(), DriverTrack::Native);
        assert_eq!(
            adapter.select_backend("agy").track(),
            DriverTrack::StandardAcp
        );
        assert_eq!(
            adapter
                .start_session(HarnessLaunchSpec {
                    harness_id: "codex".to_owned(),
                    workspace_path: ".".to_owned(),
                    root_session_id: Some("sess-missing".to_owned()),
                })
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
        adapter.shutdown().await;
    }

    #[test]
    fn host_harness_adapter_shared_daemon_idle_sleep_timeout_shares_backend_instance() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");
        if std::env::var_os("AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS").is_none() {
            assert_eq!(
                adapter.shared_daemon_idle_sleep_timeout("codex"),
                Some(Duration::from_mins(30))
            );
        }

        let before = adapter
            .registered_plugin("codex")
            .expect("codex plugin registered")
            .backend();
        let adapter = adapter.with_shared_daemon_idle_sleep_timeout(Some(Duration::from_secs(45)));
        assert_eq!(
            adapter.shared_daemon_idle_sleep_timeout("codex"),
            Some(Duration::from_secs(45))
        );

        let after = adapter
            .registered_plugin("codex")
            .expect("codex plugin registered")
            .backend();
        assert!(
            Arc::ptr_eq(&before, &after),
            "with_shared_daemon_idle_sleep_timeout 必须原地修改共享后端实例"
        );
        assert_eq!(
            after.shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(45))
        );

        let adapter = adapter.with_shared_daemon_idle_sleep_timeout(Some(Duration::ZERO));
        assert_eq!(adapter.shared_daemon_idle_sleep_timeout("codex"), None);
        assert_eq!(after.shared_daemon_idle_sleep_timeout(), None);
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn custom_native_backend_routes_generation_probe_health_cancel_and_shutdown() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");

        let mut custom_stub = StubBackend::new(DriverTrack::Native, None);
        custom_stub.lifecycle = Some(NativeLifecycle::SharedServer);
        custom_stub.probe_summary = Some("custom-native 2.4.0");
        let custom = Arc::new(custom_stub);
        let shared_backend: Arc<dyn HarnessDriverBackend> = custom.clone();
        adapter
            .register_native_backend("custom-native", Arc::clone(&shared_backend))
            .unwrap();
        adapter
            .register_alias("custom-native-alias", "custom-native")
            .unwrap();
        adapter
            .register_native_backend("minimal-native", Arc::new(MinimalNativeBackend))
            .unwrap();

        // 1) 幂等保存（未改路径与 args）零世代递增；修改 custom_program / custom_args 或停用才精确换代。
        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .await
            .expect("update agy config");
        assert_eq!(custom.generation_bumps.load(Ordering::Relaxed), 0);

        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "custom-native".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: Some("Custom Native".to_owned()),
                custom_args: None,
                source: None,
            })
            .await
            .expect("idempotent update custom-native config");
        assert_eq!(
            custom.generation_bumps.load(Ordering::Relaxed),
            0,
            "未改路径与 custom_args 时绝不得递增世代"
        );

        adapter.set_command(
            "custom-native",
            HarnessCommandSpec {
                program: PathBuf::from("/mock/custom-native"),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
                ..HarnessCommandSpec::default()
            },
        );
        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "custom-native".to_owned(),
                enabled: true,
                custom_program: Some("/opt/custom-native-v2".to_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .await
            .expect("change custom_program bumps generation");
        assert_eq!(custom.generation_bumps.load(Ordering::Relaxed), 2);

        // 2) auri doctor --probe-acp 握手探针经 SPI 分派；未实现者保守返回 CapabilityUnsupported。
        let summary = adapter
            .probe_single_acp_handshake_for_doctor("custom-native")
            .await
            .expect("probe custom-native");
        assert_eq!(summary.as_deref(), Some("custom-native 2.4.0"));
        assert_eq!(custom.probe_calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            adapter
                .probe_single_acp_handshake_for_doctor("minimal-native")
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );

        // 3) inspect_native_lifecycle 正确消费后端 SPI 与描述符元数据。
        assert_eq!(
            adapter.inspect_native_lifecycle("custom-native"),
            NativeLifecycle::SharedServer
        );
        assert_eq!(
            adapter.inspect_native_lifecycle("minimal-native"),
            NativeLifecycle::SessionProcess
        );
        assert_eq!(
            adapter.inspect_native_lifecycle("agy"),
            NativeLifecycle::SessionProcess
        );

        // 4) cancel_shared_daemon_now 与 shutdown 经去重后的注册表统一触发。
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;
        assert_eq!(custom.cancel_calls.load(Ordering::Relaxed), 1);
        assert_eq!(custom.shutdown_calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn cold_start_discovery_catalog_declarative_guards_and_reload_env() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-adapter-p3-ha1-{}-{stamp}",
            std::process::id()
        ));
        let bin_dir = root.join("bin");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&bin_dir).expect("mkdir bin");
        std::fs::create_dir_all(&data_dir).expect("mkdir data");

        // 仅在 PATH 安装 agy，不安装 codex 和 pi。
        #[cfg(windows)]
        let agy_bin = bin_dir.join("agy.exe");
        #[cfg(not(windows))]
        let agy_bin = bin_dir.join("agy");
        std::fs::write(&agy_bin, b"dummy").expect("write agy");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&agy_bin, std::fs::Permissions::from_mode(0o755));
        }

        let capture_count = Arc::new(AtomicUsize::new(0));
        let capture_count_ref = Arc::clone(&capture_count);
        let bin_dir_str = bin_dir.to_string_lossy().into_owned();
        let env_provider = Arc::new(LoginEnvProvider::with_custom_capture(
            ManagedProcessRegistry::new(),
            Arc::new(AtomicBool::new(false)),
            Duration::from_secs(2),
            Arc::new(move |_, _| {
                capture_count_ref.fetch_add(1, Ordering::Relaxed);
                Ok(LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
                    "PATH".to_owned(),
                    bin_dir_str.clone(),
                )])))
            }),
        ));

        let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            env_provider,
            Duration::from_secs(2),
        )
        .expect("driver catalog")
        .with_data_dir(&data_dir);

        let codex_stub = Arc::new(StubBackend::new(DriverTrack::Native, None));
        adapter.replace_backend_for_test(
            "codex",
            Arc::clone(&codex_stub) as Arc<dyn HarnessDriverBackend>,
        );

        // 1) 冷启动仅接入本机已装的 agy，未装的 codex / pi 不塞入 list_harness_configs，但在 catalog 中可见。
        let configs = adapter.list_harness_configs().await.expect("list configs");
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].harness_id, "agy");
        assert!(configs[0].removable);
        assert_eq!(
            configs[0].source,
            Some(HarnessIntegrationSource::DeclarativeAcp)
        );

        let catalog = adapter.list_harness_catalog().await.expect("list catalog");
        let cat_agy = catalog
            .iter()
            .find(|c| c.harness_id == "agy")
            .expect("cat agy");
        assert!(cat_agy.installed && cat_agy.integrated);
        let cat_codex = catalog
            .iter()
            .find(|c| c.harness_id == "codex")
            .expect("cat codex");
        assert!(!cat_codex.installed && !cat_codex.integrated);

        // 2) 自定义声明式 ID 防路径穿越与防覆盖内置插件 ID（codex）。
        assert_eq!(
            adapter
                .update_harness_config(HarnessConfigUpdateParams {
                    harness_id: "../bad".to_owned(),
                    enabled: true,
                    custom_program: None,
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: None,
                    source: Some(HarnessIntegrationSource::DeclarativeAcp),
                })
                .await
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            adapter
                .update_harness_config(HarnessConfigUpdateParams {
                    harness_id: "codex".to_owned(),
                    enabled: true,
                    custom_program: Some("/tmp/fake-codex".to_owned()),
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: None,
                    source: Some(HarnessIntegrationSource::DeclarativeAcp),
                })
                .await
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );

        // 3) 热添加自定义声明式驱动 + 仅改 displayName 不换代 + 改 customArgs 精准换代。
        let added = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "claude-acp".to_owned(),
                enabled: true,
                custom_program: Some("/opt/claude-acp".to_owned()),
                default_permission_mode: None,
                display_name: Some("Claude ACP".to_owned()),
                custom_args: Some(vec!["--acp".to_owned()]),
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
            })
            .await
            .expect("add declarative claude-acp");
        assert_eq!(added.custom_args, vec!["--acp"]);
        assert_eq!(added.display_name.as_deref(), Some("Claude ACP"));
        assert!(added.removable);

        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "claude-acp".to_owned(),
                enabled: true,
                custom_program: Some("/opt/claude-acp".to_owned()),
                default_permission_mode: None,
                display_name: Some("Claude Code ACP".to_owned()),
                custom_args: Some(vec!["--acp".to_owned()]),
                source: None,
            })
            .await
            .expect("rename only does not fail");

        // 4) 停用 codex 才触发换代；reload_env 刷新快照并对启用驱动触发换代。
        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: Some(HarnessIntegrationSource::BuiltinPlugin),
            })
            .await
            .expect("add codex plugin config");
        assert_eq!(codex_stub.generation_bumps.load(Ordering::Relaxed), 0);

        let reload_res = adapter
            .reload_env(HarnessReloadEnvParams { harness_id: None })
            .await
            .expect("reload_env");
        assert!(reload_res.env_revision >= 2);
        assert_eq!(capture_count.load(Ordering::Relaxed), 2);
        assert!(
            reload_res
                .reloaded_harness_ids
                .contains(&"codex".to_owned())
        );
        assert!(reload_res.reloaded_harness_ids.contains(&"agy".to_owned()));
        assert_eq!(codex_stub.generation_bumps.load(Ordering::Relaxed), 1);

        // 5) 内置插件 codex 不允许声明式移除，声明式项 claude-acp 可正常移除。
        let codex_remove = adapter
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: "codex".to_owned(),
            })
            .await
            .expect("remove codex");
        assert!(!codex_remove.removed);

        let claude_remove = adapter
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: "claude-acp".to_owned(),
            })
            .await
            .expect("remove claude-acp");
        assert!(claude_remove.removed);

        adapter.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn inspect_capabilities_standard_acp_does_not_block_on_slow_login_env() {
        let reg = ManagedProcessRegistry::new();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let capture_calls = Arc::new(AtomicUsize::new(0));
        let capture_calls_ref = Arc::clone(&capture_calls);
        let slow_env = Arc::new(LoginEnvProvider::with_custom_capture(
            Arc::clone(&reg),
            cancel_flag,
            Duration::from_secs(2),
            Arc::new(move |_, _| {
                capture_calls_ref.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(400));
                Ok(LoginEnvSnapshot::from_filtered_map(BTreeMap::new()))
            }),
        ));

        let mut cfg = HarnessRegistryConfig::new();
        cfg.register(
            "mock",
            HarnessCommandSpec {
                program: PathBuf::from("mock-acp"),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
                ..HarnessCommandSpec::default()
            },
        );
        let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
            reg,
            cfg,
            Arc::clone(&slow_env),
            Duration::from_secs(2),
        )
        .expect("driver catalog");

        let started = std::time::Instant::now();
        let caps = adapter.capabilities("mock").await;
        let elapsed = started.elapsed();

        assert_eq!(caps.driver_track, DriverTrackWire::StandardAcp);
        assert!(
            elapsed < Duration::from_millis(150),
            "标准 ACP capabilities 查询绝不能阻塞等待慢登录环境采集: elapsed={elapsed:?}"
        );
        assert_eq!(
            capture_calls.load(Ordering::Relaxed),
            0,
            "标准 ACP capabilities 查询不应触发后台登录环境采集"
        );
        adapter.shutdown().await;
    }

    use crate::harness_adapter::descriptor::GenericAcpDescriptor;

    #[tokio::test]
    async fn dynamic_plugin_prefixes_inherit_on_override_and_catalog_keeps_builtin_order() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog");

        // 1) 注册字典序早于 "pi"/"agy" 的自定义插件，目录仍保持内置目录 ["codex", "pi", "agy"] 在前。
        let custom_backend = Arc::new(StubBackend::new(
            DriverTrack::Native,
            Some(ContractErrorCategory::InvalidRequest),
        ));
        let custom_plugin = Arc::new(
            StaticDriverPlugin::new(
                Arc::new(GenericAcpDescriptor::new("aaa-custom")),
                Arc::clone(&custom_backend) as Arc<dyn HarnessDriverBackend>,
            )
            .with_native_session_prefix(Some("aaa-native:")),
        );
        adapter.register_plugin(custom_plugin).unwrap();

        assert_eq!(
            adapter.catalog_harness_ids(),
            vec![
                "codex".to_owned(),
                "pi".to_owned(),
                "agy".to_owned(),
                "aaa-custom".to_owned()
            ]
        );

        // 2) 动态注册插件的原生会话前缀立即被 StandardAcp 跨轨隔离拦截。
        assert_eq!(
            adapter
                .resume_session(
                    HarnessLaunchSpec {
                        harness_id: "pi".to_owned(),
                        workspace_path: ".".to_owned(),
                        root_session_id: None,
                    },
                    "aaa-native:s-1".to_owned(),
                )
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );

        // 3) 仅在单测替换内置原生插件后端后仍继承原 native_session_prefix 并继续拦截跨轨前缀。
        let override_stub = Arc::new(StubBackend::new(
            DriverTrack::Native,
            Some(ContractErrorCategory::InternalUnavailable),
        ));
        adapter
            .register_alias("alias-for-replacement", "codex")
            .unwrap();
        adapter.replace_backend_for_test("codex", override_stub.clone());
        let alias = adapter.registered_plugin("alias-for-replacement").unwrap();
        assert_eq!(alias.descriptor().harness_id(), "codex");
        assert_eq!(alias.native_session_prefix(), Some("codex-thread:"));
        assert!(Arc::ptr_eq(
            &alias.backend(),
            &(override_stub as Arc<dyn HarnessDriverBackend>)
        ));
        assert_eq!(
            adapter
                .resume_session(
                    HarnessLaunchSpec {
                        harness_id: "pi".to_owned(),
                        workspace_path: ".".to_owned(),
                        root_session_id: None,
                    },
                    "codex-thread:inherited-1".to_owned(),
                )
                .await
                .err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );
        adapter.shutdown().await;
    }

    #[test]
    fn with_plugin_host_options_applies_inherit_after_and_disabled() {
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        )
        .expect("driver catalog")
        .with_plugin_host_options(PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::After(
                Duration::from_secs(90),
            ),
        });
        assert_eq!(
            adapter.shared_daemon_idle_sleep_timeout("codex"),
            Some(Duration::from_secs(90))
        );

        let adapter = adapter.with_plugin_host_options(PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::Inherit,
        });
        assert_eq!(
            adapter.shared_daemon_idle_sleep_timeout("codex"),
            Some(Duration::from_secs(90))
        );

        let adapter = adapter.with_plugin_host_options(PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::Disabled,
        });
        assert_eq!(adapter.shared_daemon_idle_sleep_timeout("codex"), None);
    }
}
