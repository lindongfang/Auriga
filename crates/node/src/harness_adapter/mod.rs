//! 宿主下行多驱动门面与 `HarnessPort` 统一装配入口（L3）。
//!
//! 基于「内置通用 ACP 默认引擎 + [`DriverPluginRegistry`] 逻辑插件注册中心（路线 1）」、
//! 声明式 [`descriptor::HarnessDescriptor`] 与静态绝对二分选路实现纯直通异步调度：
//! - 命中已注册原生插件 100% 走原生，未命中恒走通用 [`AcpBackend`]，绝不在运行期暗中滑轨；
//! - 仅在修改可执行路径或 `custom_args`、停用/移除启用项或显式触发 `reload_env` 时平滑换代；
//! - 外部只读列表与预览通过规范路径同键 `Singleflight` 去重合并，标准 ACP 查询结束后立即关闭回收子进程。

mod attachments;
mod bridge;
pub use attachments::TranscriptAttachmentGuard;
use auriga_harness_runtime::harness_adapter::AliasedDescriptor;
#[cfg(feature = "test-support")]
use auriga_harness_runtime::harness_adapter::{CustomPluginDescriptor, spi::StaticDriverPlugin};
#[cfg(feature = "test-support")]
pub use auriga_harness_runtime::harness_adapter::{HarnessCommandSpec, topology};
pub use auriga_harness_runtime::harness_adapter::{
    HarnessRegistryConfig, descriptor, drivers, kernel, registry, spi,
};
use bridge::{IntoDriver, IntoHost};

use std::collections::BTreeMap;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessAvailabilityError,
    HarnessInitialSessionConfig, HarnessLaunchSpec, HarnessNativeLifecycle, HarnessPort,
    OpenedHarnessSession, PermissionModeSource, RecoveryError, SessionCapabilities,
    StartedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{
    ContractErrorCategory, DriverTrackWire, HarnessCapabilities, HarnessCatalogEntry,
    HarnessConfigRemoveParams, HarnessConfigRemoveResult, HarnessConfigUpdateParams,
    HarnessDoctorEntry, HarnessIntegrationSource, HarnessReloadEnvParams, HarnessReloadEnvResult,
    HarnessRuntimeConfigItem,
};
use auriga_transcript_store::TranscriptStore;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::descriptor::{HarnessDescriptor, NativeLifecycle};
use crate::harness_adapter::drivers::{builtin_catalog_descriptors, builtin_plugin_registry};
use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
};
pub use crate::harness_adapter::registry::{DriverPluginRegistry, RegistrationError};
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, HarnessDriverBackend, HarnessDriverPlugin,
    validate_native_session_track_isolation_with_prefixes,
};
pub use crate::harness_adapter::spi::{
    DriverTrack, HostStartContext, PluginHostOptions, SharedDaemonIdleSleepOverride,
};
use crate::harness_guardrails::{
    HarnessPersistedEntry, HarnessRuntimeStore, SingleflightGroup, SingleflightRole,
    await_singleflight_follower, build_runtime_config_item_with_meta, validate_harness_id,
};
use crate::login_env::LoginEnvProvider;

/// 宿主 ACP/驱动回合流式空闲看门狗默认静默软提示阈值（10 分钟，D8）。
pub const DEFAULT_TURN_IDLE_TIMEOUT: Duration = Duration::from_secs(600);
/// 本地软取消后默认等待受管进程优雅收口的宽限期。
const DEFAULT_SOFT_CANCEL_GRACE_TIMEOUT: Duration = Duration::from_secs(10);
/// 能力探测与诊断握手有界并发上限（避免多慢 CLI 线性串行卡顿及冷启动拉起风暴）。
const MAX_CONCURRENT_HARNESS_PROBES: usize = 4;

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

struct ResolvedHarness {
    id: String,
    descriptor: Arc<dyn HarnessDescriptor>,
    backend: Arc<dyn HarnessDriverBackend>,
    track: DriverTrack,
    source: HarnessIntegrationSource,
    native_prefix: Option<&'static str>,
}

impl ResolvedHarness {
    fn with_descriptor<R>(&self, f: impl FnOnce(&dyn HarnessDescriptor) -> R) -> R {
        if self.descriptor.harness_id() == self.id {
            f(self.descriptor.as_ref())
        } else {
            f(&AliasedDescriptor::new(self.descriptor.as_ref(), &self.id))
        }
    }

    fn wire_track(&self) -> DriverTrackWire {
        match self.track {
            DriverTrack::Native => DriverTrackWire::Native,
            DriverTrack::StandardAcp => DriverTrackWire::StandardAcp,
        }
    }

    fn removable(&self) -> bool {
        self.source == HarnessIntegrationSource::DeclarativeAcp
    }

    fn is_legacy_catalog_add(&self, params: &HarnessConfigUpdateParams) -> bool {
        self.source == HarnessIntegrationSource::BuiltinPlugin
            && self.track == DriverTrack::StandardAcp
            && params.source == Some(HarnessIntegrationSource::DeclarativeAcp)
            && params.enabled
            && params.custom_program.is_none()
            && params.default_permission_mode.is_none()
            && self.with_descriptor(|desc| {
                params.display_name.as_deref() == Some(desc.display_name())
                    && params.custom_args.as_deref().is_some_and(|args| {
                        args.iter()
                            .map(std::ffi::OsStr::new)
                            .eq(desc.default_args())
                    })
            })
    }
}

impl HostHarnessAdapter {
    /// 构造默认宿主下行适配器（托管异步登录环境变量提供器，默认请求超时 30 秒、回合空闲看门狗 600 秒）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    #[cfg(feature = "test-support")]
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
    #[cfg_attr(
        not(feature = "test-support"),
        allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
    )]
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
    /// # Errors
    /// 已有配置不可读或损坏时拒绝装配。
    #[cfg_attr(
        not(feature = "test-support"),
        allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
    )]
    pub fn with_data_dir(
        self,
        data_dir: &Path,
    ) -> Result<Self, crate::harness_guardrails::ConfigLoadError> {
        Ok(self.with_runtime_store(Arc::new(HarnessRuntimeStore::load_for_data_dir(data_dir)?)))
    }

    pub(crate) fn with_runtime_store(self, store: Arc<HarnessRuntimeStore>) -> Self {
        *self
            .runtime_store
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = store;
        self
    }

    /// 注入宿主停机取消令牌，使排队等待与只读探测随五步停机同步取消。
    #[must_use]
    #[cfg(feature = "test-support")]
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

    // 停机和本机装配钩子保留已接管对象以便排空。
    fn plugins(&self) -> std::sync::RwLockReadGuard<'_, DriverPluginRegistry> {
        self.plugin_registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(test)]
    fn registered_plugin(&self, harness_id: &str) -> Option<Arc<dyn HarnessDriverPlugin>> {
        self.plugins().get(harness_id).cloned()
    }

    fn snapshot_plugin_backends(&self) -> Vec<Arc<dyn HarnessDriverBackend>> {
        self.plugins().unique_backends()
    }

    fn snapshot_unique_plugins(&self) -> Vec<Arc<dyn HarnessDriverPlugin>> {
        self.plugins().unique_plugins()
    }

    fn read_plugins(
        &self,
    ) -> Result<std::sync::RwLockReadGuard<'_, DriverPluginRegistry>, ContractErrorCategory> {
        self.plugin_registry.read().map_err(|_| {
            tracing::error!("harness_plugin_registry_unavailable");
            ContractErrorCategory::InternalUnavailable
        })
    }

    fn read_commands(
        &self,
    ) -> Result<std::sync::RwLockReadGuard<'_, HarnessRegistryConfig>, ContractErrorCategory> {
        self.commands.read().map_err(|_| {
            tracing::error!("harness_command_registry_unavailable");
            ContractErrorCategory::InternalUnavailable
        })
    }

    fn resolve_harness(&self, id: &str) -> Result<ResolvedHarness, ContractErrorCategory> {
        drop(self.read_commands()?);
        let plugins = self.read_plugins()?;
        self.resolve_harness_in(&plugins, id)
    }

    fn resolve_harness_in(
        &self,
        plugins: &DriverPluginRegistry,
        id: &str,
    ) -> Result<ResolvedHarness, ContractErrorCategory> {
        let route = plugins
            .route(id, &self.acp_backend, &self.builtin_ids)
            .map_err(IntoHost::into_host)?;
        Ok(ResolvedHarness {
            id: route.id,
            descriptor: route.descriptor,
            backend: route.backend,
            track: route.track,
            native_prefix: route.native_prefix,
            source: if route.builtin {
                HarnessIntegrationSource::BuiltinPlugin
            } else {
                HarnessIntegrationSource::DeclarativeAcp
            },
        })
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
    #[cfg(feature = "test-support")]
    pub const fn turn_idle_timeout(&self) -> Duration {
        self.turn_idle_timeout
    }

    /// 查询当前在途待决权限审批超时配置（`None` 表示审批期间挂起）。
    #[must_use]
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
    pub fn shared_daemon_idle_sleep_timeout(&self, harness_id: &str) -> Option<Duration> {
        self.resolve_harness(harness_id)
            .ok()?
            .backend
            .shared_daemon_idle_sleep_timeout()
    }

    /// 配置下行驱动按回合延迟清理暂存只读附件副本的等待时长（默认 30 秒，供端到端测试缩时）。
    #[cfg(feature = "test-support")]
    pub fn set_staged_attachment_cleanup_delay(&self, delay: Duration) {
        *self
            .staged_attachment_cleanup_delay
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = delay;
    }

    /// 配置标准 ACP 前置能力探测失败后的世代冷却窗口时长（默认 30 秒，供端到端测试缩时）。
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
    pub fn with_attachment_guard(mut self, guard: Arc<dyn AttachmentAccessGuard>) -> Self {
        self.attachment_guard = Some(guard);
        self
    }

    /// 配置提示词内联附件与出站帧字节预算。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn with_attachment_budget(mut self, budget: BlobPromptBudget) -> Self {
        self.attachment_budget = budget;
        self
    }

    /// 登记新的原生主插件，已登记的名称不能被替换。
    ///
    /// # Errors
    /// 注册表不可写或插件声明冲突时返回注册错误。
    #[cfg(feature = "test-support")]
    pub fn register_plugin(
        &self,
        plugin: Arc<dyn HarnessDriverPlugin>,
    ) -> Result<(), RegistrationError> {
        self.plugin_registry
            .write()
            .map_err(|_| RegistrationError::RegistryUnavailable)?
            .register(plugin)
    }

    /// 注册仅依赖驱动接口的工厂。
    /// # Errors
    /// 注册表不可用或标识冲突时拒绝注册。
    #[cfg(feature = "test-support")]
    pub fn register_factory(
        &self,
        factory: Arc<dyn auriga_harness_api::DriverFactory>,
    ) -> Result<(), RegistrationError> {
        self.plugin_registry
            .write()
            .map_err(|_| RegistrationError::RegistryUnavailable)?
            .register_factory(factory)
    }

    /// 将新别名绑定到已有主插件，共享前缀、后端和生命周期。
    ///
    /// # Errors
    /// 注册表不可写、名称被占用或目标不是主插件时拒绝绑定。
    #[cfg(feature = "test-support")]
    pub fn register_alias(&self, alias: &str, primary_id: &str) -> Result<(), RegistrationError> {
        self.plugin_registry
            .write()
            .map_err(|_| RegistrationError::RegistryUnavailable)?
            .register_alias(alias, primary_id)
    }

    /// 仅供集成测试单独关闭指定后端。等待驱动时不持有注册表锁。
    ///
    /// # Errors
    /// 注册表不可读或指定后端未注册时失败。
    #[cfg(feature = "test-support")]
    pub async fn shutdown_registered_backend(&self, id: &str) -> Result<(), ContractErrorCategory> {
        let backend = self
            .read_plugins()?
            .backend_for(id)
            .ok_or(ContractErrorCategory::InvalidRequest)?;
        backend.shutdown().await;
        Ok(())
    }

    /// 为无专属会话前缀的新主项登记后端。
    ///
    /// # Errors
    /// 注册表不可写、名称为空或已占用时拒绝登记。
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 返回宿主共享的命令注册表句柄（供构造自定义逻辑驱动插件共享；动态修改命令请统一经 [`Self::set_command`] 触发换代）。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn shared_commands(&self) -> Arc<RwLock<HarnessRegistryConfig>> {
        Arc::clone(&self.commands)
    }

    /// 动态更新指定 Harness 可执行命令配置（仅用于测试或运行时热更新配置）。
    #[cfg(feature = "test-support")]
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        let Ok(route) = self.resolve_harness(&harness_id) else {
            return;
        };
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id, spec);
            drop(guard);
            route.backend.bump_harness_generation(&route.id);
        }
    }

    /// 宿主停机 Step 3 钩子：排空所有已注册后端缓存与资源。
    pub async fn shutdown(&self) {
        self.acp_backend.shutdown().await;
        for backend in self.snapshot_plugin_backends() {
            backend.shutdown().await;
        }
    }

    fn runtime_config(&self, descriptor: Arc<dyn HarnessDescriptor>) -> DriverRuntimeConfig {
        DriverRuntimeConfig {
            descriptor,
            registry: Arc::clone(&self.registry),
            login_env: Arc::clone(&self.login_env),
            request_timeout: self.request_timeout,
            turn_idle_timeout: self.turn_idle_timeout,
            approval_timeout: self.approval_timeout,
            soft_cancel_grace_timeout: self.soft_cancel_grace_timeout,
            staging_base: self
                .blobs_dir
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf),
            attachment_guard: self.attachment_guard.clone(),
            attachment_budget: self.attachment_budget,
            runtime_store: Arc::new(self.runtime_store().launch_reader()),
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
    ///
    /// # Errors
    /// 驱动目录不可读时返回 `InternalUnavailable`。
    #[cfg(feature = "test-support")]
    pub fn catalog_harness_ids(&self) -> Result<Vec<String>, ContractErrorCategory> {
        let plugins = self.read_plugins()?;
        Ok(self.catalog_ids_in(&plugins))
    }

    fn catalog_ids_in(&self, plugins: &DriverPluginRegistry) -> Vec<String> {
        let mut ids = self.builtin_ids.clone();
        for plugin_id in plugins.plugin_ids() {
            if !ids.contains(&plugin_id) {
                ids.push(plugin_id);
            }
        }
        ids
    }

    fn catalog_routes(&self) -> Result<Vec<ResolvedHarness>, ContractErrorCategory> {
        let plugins = self.read_plugins()?;
        self.catalog_ids_in(&plugins)
            .iter()
            .map(|id| self.resolve_harness_in(&plugins, id))
            .collect()
    }

    fn doctor_harness_ids(
        &self,
        plugins: &DriverPluginRegistry,
        commands: &HarnessRegistryConfig,
        store: &HarnessRuntimeStore,
    ) -> Vec<String> {
        let mut ids = self.catalog_ids_in(plugins);
        for id in store.ordered_harness_ids_in_order(&ids) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for id in commands.keys() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    fn ensure_cold_start_discovered(
        &self,
        env: &LoginEnvSnapshot,
    ) -> Result<(), ContractErrorCategory> {
        let store = self.runtime_store();
        if store.is_initialized() {
            return Ok(());
        }
        let candidates = self.catalog_routes()?;
        let commands = self.read_commands()?;
        let mut installed = BTreeMap::new();
        let mut ids = Vec::new();
        for route in candidates {
            if Self::detect_program(&route, &commands, env).is_some() {
                let name = route.with_descriptor(|desc| desc.display_name().to_owned());
                ids.push(route.id.clone());
                installed.insert(route.id, (Some(name), route.source));
            }
        }
        store.ensure_cold_start_discovered(&ids, |id| installed.remove(id));
        Ok(())
    }

    /// Read integrated Harness settings and refresh capabilities for available drivers.
    ///
    /// # Errors
    /// Returns an error if driver resolution or registry access fails.
    pub async fn snapshot_runtime_configs(
        &self,
    ) -> Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory> {
        let env = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env)?;
        let store = self.runtime_store();
        let shutdown_token = self.effective_shutdown_token();
        let (prepared, probe_targets) = {
            let plugins = self.read_plugins()?;
            let commands = self.read_commands()?;
            let ids = store.ordered_harness_ids_in_order(&self.catalog_ids_in(&plugins));
            let mut prepared = Vec::with_capacity(ids.len());
            let mut probe_targets = Vec::new();
            for id in ids {
                let route = self.resolve_harness_in(&plugins, &id)?;
                let entry = store.get_or_default(&id);
                let detected = Self::detect_program(&route, &commands, &env);
                if entry.enabled
                    && !shutdown_token.is_cancelled()
                    && (detected.is_some()
                        || Self::resolve_binary_for_doctor(&route, &commands, &env, &store)
                            .is_some())
                {
                    let mut runtime = self.runtime_config(route.descriptor.clone());
                    runtime.shutdown_token = shutdown_token.clone();
                    probe_targets.push((id, route.backend.clone(), runtime));
                }
                prepared.push((route, entry, detected));
            }
            (prepared, probe_targets)
        };

        let _ = run_bounded_ordered(
            probe_targets,
            MAX_CONCURRENT_HARNESS_PROBES,
            &shutdown_token,
            |(id, backend, runtime)| async move {
                backend.refresh_capabilities(&id, &runtime).await;
            },
        )
        .await;

        Ok(prepared
            .into_iter()
            .map(|(route, entry, detected)| {
                let capabilities = Self::capabilities_with_env(&route, &env);
                Self::runtime_config_item(&route, &entry, detected, capabilities)
            })
            .collect())
    }

    /// Read the available built-in catalog and installation state without launching drivers.
    ///
    /// # Errors
    /// Returns an error if driver resolution or registry access fails.
    pub async fn snapshot_harness_catalog(
        &self,
    ) -> Result<Vec<HarnessCatalogEntry>, ContractErrorCategory> {
        let env = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env)?;
        let store = self.runtime_store();
        let routes = self.catalog_routes()?;
        let commands = self.read_commands()?;
        Ok(routes
            .into_iter()
            .map(|route| {
                let detected_program = Self::detect_program(&route, &commands, &env);
                let (display_name, default_args) = route.with_descriptor(|desc| {
                    let args = desc
                        .default_args()
                        .iter()
                        .map(|arg| arg.to_string_lossy().into_owned())
                        .collect();
                    (desc.display_name().to_owned(), args)
                });
                HarnessCatalogEntry {
                    driver_track: route.wire_track(),
                    integrated: store.contains(&route.id),
                    harness_id: route.id,
                    display_name,
                    default_args,
                    installed: detected_program.is_some(),
                    detected_program,
                }
            })
            .collect())
    }

    /// Inspect configured drivers and optionally probe their existing handshakes.
    ///
    /// # Errors
    /// Returns an error if driver resolution or registry access fails.
    pub async fn inspect_harness_doctor_entries(
        &self,
        probe_acp: bool,
    ) -> Result<Vec<HarnessDoctorEntry>, ContractErrorCategory> {
        self.inspect_doctor_entries_with(probe_acp, |error| {
            let _ = error.into_host();
        })
        .await
    }

    /// 本地诊断在折叠探测结果之前接收结构化失败，保留原有的对外报告格式。
    ///
    /// # Errors
    /// 驱动解析或注册表访问失败时返回对应的契约错误类别。
    pub async fn inspect_doctor_entries_with(
        &self,
        probe_acp: bool,
        mut on_probe_error: impl FnMut(auriga_harness_api::DriverError),
    ) -> Result<Vec<HarnessDoctorEntry>, ContractErrorCategory> {
        let env = self.login_env.get_or_capture().await;
        self.ensure_cold_start_discovered(&env)?;
        let store = self.runtime_store();
        let shutdown_token = self.effective_shutdown_token();

        let (prepared, probe_targets) = {
            let plugins = self.read_plugins()?;
            let commands = self.read_commands()?;
            let ids = self.doctor_harness_ids(&plugins, &commands, &store);
            let mut prepared = Vec::with_capacity(ids.len());
            let mut probe_targets = Vec::new();
            for id in ids {
                let route = self.resolve_harness_in(&plugins, &id)?;
                let entry = store.get_or_default(&id);
                let binary_path = Self::resolve_binary_for_doctor(&route, &commands, &env, &store);
                let probe_slot = if probe_acp && entry.enabled && binary_path.is_some() {
                    let slot = probe_targets.len();
                    let mut runtime = self.runtime_config(route.descriptor.clone());
                    runtime.shutdown_token = shutdown_token.clone();
                    probe_targets.push((id, route.backend.clone(), runtime));
                    Some(slot)
                } else {
                    None
                };
                prepared.push((route, entry.enabled, binary_path, probe_slot));
            }
            (prepared, probe_targets)
        };

        let mut probe_results = if probe_targets.is_empty() {
            Vec::new()
        } else {
            run_bounded_ordered(
                probe_targets,
                MAX_CONCURRENT_HARNESS_PROBES,
                &shutdown_token,
                |(id, backend, runtime)| async move {
                    if runtime.shutdown_token.is_cancelled() {
                        return Err(auriga_harness_api::DriverError::InternalUnavailable);
                    }
                    backend.probe_handshake(&id, &runtime).await
                },
            )
            .await
        };

        let mut out = Vec::with_capacity(prepared.len());
        for (route, enabled, binary_path, probe_slot) in prepared {
            let (acp_probe_ok, version_summary) = match probe_slot {
                None => (None, None),
                Some(slot_idx) => match probe_results.get_mut(slot_idx).and_then(Option::take) {
                    Some(Ok(ver)) => (Some(true), ver),
                    Some(Err(error)) => {
                        on_probe_error(error);
                        (Some(false), None)
                    }
                    None => (Some(false), None),
                },
            };

            let capabilities = Self::capabilities_with_env(&route, &env);
            out.push(HarnessDoctorEntry {
                harness_id: route.id,
                enabled,
                binary_found: binary_path.is_some(),
                binary_path,
                acp_probe_ok,
                version_summary,
                capabilities,
            });
        }
        Ok(out)
    }

    /// 对指定 Harness 执行单次受控 `initialize` 握手探针并返回脱敏版本摘要（供 `auri doctor --probe-acp` 使用）。
    ///
    /// # Errors
    ///
    /// 停机取消、二进制配置无效或对端返回协议/风控错误时返回 [`ContractErrorCategory`]。
    #[cfg(feature = "test-support")]
    pub async fn probe_single_acp_handshake_for_doctor(
        &self,
        harness_id: &str,
    ) -> Result<Option<String>, ContractErrorCategory> {
        self.probe_single_acp_handshake(harness_id).await
    }

    /// 仅对指定驱动执行目录刷新所用的同一探测，避免启动其他已安装驱动。
    /// # Errors
    /// 驱动未启用或路由不可用时返回配置错误。
    #[cfg(feature = "test-support")]
    pub async fn refresh_one_for_acceptance(&self, id: &str) -> Result<(), ContractErrorCategory> {
        self.ensure_enabled(id)?;
        let route = self.resolve_harness(id)?;
        let mut runtime = self.runtime_config(route.descriptor);
        runtime.shutdown_token = self.effective_shutdown_token();
        route
            .backend
            .refresh_capabilities(&route.id, &runtime)
            .await;
        Ok(())
    }

    #[cfg(feature = "test-support")]
    async fn probe_single_acp_handshake(
        &self,
        harness_id: &str,
    ) -> Result<Option<String>, ContractErrorCategory> {
        if self.effective_shutdown_token().is_cancelled() {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        self.ensure_enabled(harness_id)?;
        let route = self.resolve_harness(harness_id)?;
        let runtime = self.runtime_config(route.descriptor);
        route
            .backend
            .probe_handshake(&route.id, &runtime)
            .await
            .map_err(IntoHost::into_host)
    }

    /// Return the active driver's process lifecycle without launching a driver.
    pub fn inspect_native_lifecycle(&self, harness_id: &str) -> NativeLifecycle {
        let Ok(route) = self.resolve_harness(harness_id) else {
            return NativeLifecycle::SessionProcess;
        };
        route
            .backend
            .native_lifecycle()
            .unwrap_or_else(|| route.with_descriptor(|desc| desc.native_lifecycle()))
    }

    /// Return the resolved track without launching or probing the driver.
    ///
    /// # Errors
    /// Returns an error if driver resolution or registry access fails.
    #[cfg_attr(
        not(feature = "test-support"),
        allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
    )]
    pub fn inspect_driver_track(
        &self,
        harness_id: &str,
    ) -> Result<DriverTrackWire, ContractErrorCategory> {
        self.resolve_harness(harness_id)
            .map(|route| route.wire_track())
    }

    fn detect_program(
        route: &ResolvedHarness,
        commands: &HarnessRegistryConfig,
        env: &LoginEnvSnapshot,
    ) -> Option<String> {
        let command = route
            .with_descriptor(|desc| desc.detect_command(commands, env))
            .ok()??;
        Some(
            command
                .display_program_path()
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn resolve_binary_for_doctor(
        route: &ResolvedHarness,
        commands: &HarnessRegistryConfig,
        env: &LoginEnvSnapshot,
        store: &Arc<HarnessRuntimeStore>,
    ) -> Option<String> {
        let cmd = route
            .with_descriptor(|desc| desc.resolve_command(commands, env, &store.launch_reader()))
            .ok()?;
        Some(cmd.display_program_path().to_string_lossy().into_owned())
    }

    fn runtime_config_item(
        route: &ResolvedHarness,
        entry: &HarnessPersistedEntry,
        detected: Option<String>,
        capabilities: HarnessCapabilities,
    ) -> HarnessRuntimeConfigItem {
        route.with_descriptor(|desc| {
            build_runtime_config_item_with_meta(
                &route.id,
                entry,
                detected,
                capabilities,
                Some(desc.display_name()),
                Some(route.source),
                route.removable(),
            )
        })
    }

    fn capabilities_with_env(
        route: &ResolvedHarness,
        env: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        let mut caps = route
            .backend
            .capabilities_with_env(&route.id, env)
            .into_host();
        caps.driver_track = route.wire_track();
        caps
    }

    async fn inspect_backend_capabilities(&self, route: &ResolvedHarness) -> HarnessCapabilities {
        if route.track == DriverTrack::Native
            && let Some(snapshot) = route.backend.session_capabilities_for(&route.id, None)
        {
            let mut caps: HarnessCapabilities = snapshot.capabilities.into_host();
            caps.driver_track = route.wire_track();
            return caps;
        }
        if let Some(env) = self.login_env.cached_snapshot() {
            return Self::capabilities_with_env(route, &env);
        }
        if route.track == DriverTrack::Native {
            let env = self.login_env.get_or_capture().await;
            return Self::capabilities_with_env(route, &env);
        }
        let mut caps = route.backend.capabilities_for(&route.id).into_host();
        caps.driver_track = route.wire_track();
        caps
    }

    fn resolve_and_validate_native_session(
        &self,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<ResolvedHarness, ContractErrorCategory> {
        drop(self.read_commands()?);
        let plugins = self.read_plugins()?;
        let route = self.resolve_harness_in(&plugins, harness_id)?;
        validate_native_session_track_isolation_with_prefixes(
            route.track,
            native_session_id,
            route.native_prefix,
            &plugins.registered_native_prefixes(),
        )
        .map_err(IntoHost::into_host)?;
        Ok(route)
    }
}

impl HarnessPort for HostHarnessAdapter {
    fn active_fork_capabilities(
        &self,
        spec: HarnessLaunchSpec,
        id: Option<&str>,
        handle: &dyn crate::ports::harness::HarnessSessionHandle,
    ) -> Option<HarnessCapabilities> {
        handle.current_binding_capabilities(spec, id)
    }

    fn capabilities_for_binding(
        &self,
        spec: HarnessLaunchSpec,
        id: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        let route = self.resolve_harness(&spec.harness_id).ok()?;
        route
            .backend
            .capabilities_for_binding(&spec.into_driver(), id)
            .map(IntoHost::into_host)
    }
    fn confirm_operation(
        &self,
        spec: HarnessLaunchSpec,
        id: Option<String>,
        operation: crate::ports::harness::ColdOperation,
    ) -> BoxFuture<'_, Result<Option<bool>, ContractErrorCategory>> {
        use crate::ports::harness::ColdOperation;
        use auriga_harness_api::Capability;
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let route = if let Some(native) = id.as_deref() {
                self.resolve_and_validate_native_session(&spec.harness_id, native)?
            } else {
                self.resolve_harness(&spec.harness_id)?
            };
            let op = match operation {
                ColdOperation::Fork => Capability::ForkLatest,
                ColdOperation::Review => Capability::Review,
                ColdOperation::Effort => Capability::Effort,
            };
            let runtime = self.runtime_config(route.descriptor);
            let spec = spec.into_driver();
            tokio::select! {
                biased;
                ()=runtime.shutdown_token.cancelled()=>Err(ContractErrorCategory::InternalUnavailable),
                result=tokio::time::timeout(runtime.request_timeout,route.backend.confirm_operation(&spec,id.as_deref(),op))=>result.map_err(|_|ContractErrorCategory::InternalUnavailable)?.map_err(IntoHost::into_host),
            }
        })
    }
    fn check_session_create_availability<'a>(
        &'a self,
        harness_id: &'a str,
    ) -> BoxFuture<'a, Result<(), HarnessAvailabilityError>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(HarnessAvailabilityError::Unavailable);
            }
            self.resolve_harness(harness_id)
                .map_err(|_| HarnessAvailabilityError::Unavailable)?;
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
        Box::pin(async move { self.snapshot_runtime_configs().await })
    }

    fn list_harness_catalog(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessCatalogEntry>, ContractErrorCategory>> {
        Box::pin(async move { self.snapshot_harness_catalog().await })
    }

    fn update_harness_config(
        &self,
        params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async move {
            let hid = validate_harness_id(&params.harness_id)?;
            let route = self.resolve_harness(&hid)?;
            let legacy_add = route.is_legacy_catalog_add(&params);
            if !legacy_add && params.source.is_some_and(|source| source != route.source) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let env = self.login_env.get_or_capture().await;
            self.ensure_cold_start_discovered(&env)?;

            let store = self.runtime_store();
            let current_capabilities = Self::capabilities_with_env(&route, &env);
            let detected = {
                let commands = self.read_commands()?;
                Self::detect_program(&route, &commands, &env)
            };
            let (entry, should_bump_generation) = if legacy_add {
                (store.integrate_builtin_default(&hid)?, false)
            } else {
                let normalized = HarnessConfigUpdateParams {
                    harness_id: hid.clone(),
                    source: Some(route.source),
                    ..params
                };
                store.update_with_generation_in_env(&normalized, &current_capabilities, &env)?
            };

            let capabilities = if should_bump_generation {
                route.backend.bump_harness_generation(&hid);
                Self::capabilities_with_env(&route, &env)
            } else {
                current_capabilities
            };
            Ok(Self::runtime_config_item(
                &route,
                &entry,
                detected,
                capabilities,
            ))
        })
    }

    fn remove_harness_config(
        &self,
        params: HarnessConfigRemoveParams,
    ) -> BoxFuture<'_, Result<HarnessConfigRemoveResult, ContractErrorCategory>> {
        Box::pin(async move {
            let hid = validate_harness_id(&params.harness_id)?;
            let route = self.resolve_harness(&hid)?;
            if !route.removable() {
                return Ok(HarnessConfigRemoveResult {
                    harness_id: hid,
                    removed: false,
                });
            }
            if !self.runtime_store().is_initialized() {
                let env = self.login_env.get_or_capture().await;
                self.ensure_cold_start_discovered(&env)?;
            }
            let store = self.runtime_store();
            let removed = store.remove_entry(&hid)?;
            if removed.as_ref().is_some_and(|entry| entry.enabled) {
                route.backend.bump_harness_generation(&hid);
            }
            let removed = removed.is_some();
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

            drop(self.read_plugins()?);
            drop(self.read_commands()?);
            let (env_snap, env_revision) = self.login_env.reload().await;
            self.ensure_cold_start_discovered(&env_snap)?;
            let store = self.runtime_store();
            let routes = {
                let plugins = self.read_plugins()?;
                let ids = if let Some(hid) = target_id {
                    if store.contains(&hid) || plugins.contains(&hid) {
                        vec![hid]
                    } else {
                        Vec::new()
                    }
                } else {
                    let mut ids =
                        store.ordered_harness_ids_in_order(&self.catalog_ids_in(&plugins));
                    for id in plugins.plugin_ids() {
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                    ids
                };
                ids.iter()
                    .filter(|id| store.get_or_default(id).enabled)
                    .map(|id| self.resolve_harness_in(&plugins, id))
                    .collect::<Result<Vec<_>, _>>()?
            };
            let reloaded_harness_ids = routes
                .into_iter()
                .map(|route| {
                    route.backend.bump_harness_generation(&route.id);
                    route.id
                })
                .collect();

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
            let route = self.resolve_harness(&spec.harness_id)?;
            let runtime = self.runtime_config(route.descriptor);
            route
                .backend
                .start_session(spec.into_driver(), runtime)
                .await
                .map(|session| {
                    bridge::opened_session(session, route.backend.checks_session_inputs())
                })
                .map_err(IntoHost::into_host)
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
            let route = self.resolve_harness(&spec.harness_id)?;
            let runtime = self.runtime_config(route.descriptor);
            route
                .backend
                .start_session_with_config(
                    spec.into_driver(),
                    initial_config.into_driver(),
                    runtime,
                )
                .await
                .map(|session| {
                    bridge::started_session(session, route.backend.checks_session_inputs())
                })
                .map_err(IntoHost::into_host)
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            self.resume_session_detailed(spec, native_session_id)
                .await
                .map_err(RecoveryError::category)
        })
    }

    fn resume_session_detailed(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, RecoveryError>> {
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable.into());
            }
            self.ensure_enabled(&spec.harness_id)?;
            let route =
                self.resolve_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config(route.descriptor);
            route
                .backend
                .resume_session_detailed(spec.into_driver(), native_session_id, runtime)
                .await
                .map(|session| {
                    bridge::opened_session(session, route.backend.checks_session_inputs())
                })
                .map_err(IntoHost::into_host)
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
            let route = self.resolve_harness(&spec.harness_id)?;
            let ws_key = canonicalize_workspace_key(&spec.workspace_path);
            let key = (spec.harness_id.clone(), ws_key, cursor.clone());
            let leader = match self.list_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let runtime = self.runtime_config(route.descriptor);
                route
                    .backend
                    .list_external_sessions(spec.into_driver(), cursor, runtime)
                    .await
                    .map(IntoHost::into_host)
                    .map_err(IntoHost::into_host)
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
            let route =
                self.resolve_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let ws_key = canonicalize_workspace_key(&spec.workspace_path);
            let key = (spec.harness_id.clone(), ws_key, native_session_id.clone());
            let leader = match self.preview_singleflight.enter(key) {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    return await_singleflight_follower(rx, &self.effective_shutdown_token()).await;
                }
            };
            let outcome = async {
                let runtime = self.runtime_config(route.descriptor);
                route
                    .backend
                    .preview_external_session(spec.into_driver(), native_session_id, runtime)
                    .await
                    .map(IntoHost::into_host)
                    .map_err(IntoHost::into_host)
            }
            .await;
            leader.finish(outcome)
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async move {
            Ok(self.delete_native_detailed(spec, id).await?
                == crate::ports::harness::NativeDeletion::Deleted)
        })
    }
    fn delete_native_detailed(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<crate::ports::harness::NativeDeletion, ContractErrorCategory>> {
        use crate::ports::harness::NativeDeletion as Host;
        use auriga_harness_api::NativeDeletion as Driver;
        Box::pin(async move {
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let route =
                self.resolve_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config(route.descriptor);
            route
                .backend
                .delete_native_detailed(spec.into_driver(), native_session_id, runtime)
                .await
                .map(|v| match v {
                    Driver::Deleted => Host::Deleted,
                    Driver::Archived => Host::Archived,
                    Driver::NotDeleted => Host::NotDeleted,
                })
                .map_err(IntoHost::into_host)
        })
    }

    fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        let harness_id = harness_id.to_owned();
        Box::pin(async move {
            match self.resolve_harness(&harness_id) {
                Ok(route) => self.inspect_backend_capabilities(&route).await,
                Err(_) => HarnessCapabilities::default(),
            }
        })
    }

    fn session_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        workspace: Option<&'a str>,
    ) -> BoxFuture<'a, SessionCapabilities> {
        Box::pin(async move {
            let Ok(route) = self.resolve_harness(harness_id) else {
                return SessionCapabilities {
                    capabilities: HarnessCapabilities::default(),
                    permission_source: PermissionModeSource::Static,
                };
            };
            if let Some(mut snapshot) = route
                .backend
                .session_capabilities_for(&route.id, workspace)
                .map(IntoHost::into_host)
            {
                snapshot.capabilities.driver_track = route.wire_track();
                return snapshot;
            }
            SessionCapabilities {
                capabilities: self.inspect_backend_capabilities(&route).await,
                permission_source: PermissionModeSource::Static,
            }
        })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        self.fork_from_workspace(spec.workspace_path.clone(), spec, id)
    }
    fn fork_from_workspace(
        &self,
        source_workspace: String,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async move {
            self.fork_with_denial_check(source_workspace, spec, source_native_session_id, &mut None)
                .await
        })
    }
    fn fork_with_denial_check<'a>(
        &'a self,
        source_workspace: String,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
        check: &'a mut Option<crate::ports::harness::ForkDenialCheck>,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        *check = None;
        Box::pin(async move {
            if source_native_session_id.trim().is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            if self.effective_shutdown_token().is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            self.ensure_enabled(&spec.harness_id)?;
            let route = self
                .resolve_and_validate_native_session(&spec.harness_id, &source_native_session_id)?;
            let runtime = self.runtime_config(route.descriptor);
            let mut dispatched = None;
            let result = route
                .backend
                .fork_with_denial_check(
                    source_workspace,
                    spec.into_driver(),
                    source_native_session_id,
                    runtime,
                    &mut dispatched,
                )
                .await;
            if let Some(verify) = dispatched {
                *check = Some(Box::new(move |spec, native| {
                    verify(&spec.into_driver(), native)
                }));
            }
            result.map_err(IntoHost::into_host)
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
            let route =
                self.resolve_and_validate_native_session(&spec.harness_id, &native_session_id)?;
            let runtime = self.runtime_config(route.descriptor);
            route
                .backend
                .revert_thread(
                    spec.into_driver(),
                    native_session_id,
                    before_native_turn_id,
                    runtime,
                )
                .await
                .map_err(IntoHost::into_host)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use auriga_harness_api::HarnessStreamEvent;
    use tokio::sync::mpsc;

    use super::*;

    struct DummyHandle;

    impl auriga_harness_api::HarnessSessionHandle for DummyHandle {
        fn prompt(
            &self,
            _: &str,
            _: &[String],
        ) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
            Box::pin(async { Ok(()) })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct StubBackend {
        track: DriverTrack,
        calls: AtomicUsize,
        start_with_config_calls: AtomicUsize,
        last_initial_config:
            std::sync::Mutex<Option<auriga_harness_api::HarnessInitialSessionConfig>>,
        generation_bumps: AtomicUsize,
        probe_calls: AtomicUsize,
        cancel_calls: AtomicUsize,
        shutdown_calls: AtomicUsize,
        probe_summary: Option<&'static str>,
        lifecycle: Option<NativeLifecycle>,
        fail_with: Option<auriga_harness_api::DriverError>,
        initial_config_applied: bool,
        shut_down: AtomicBool,
    }

    impl StubBackend {
        fn new(track: DriverTrack, fail_with: Option<auriga_harness_api::DriverError>) -> Self {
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
        ) -> BoxFuture<'a, Result<Option<String>, auriga_harness_api::DriverError>> {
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
            _spec: auriga_harness_api::HarnessLaunchSpec,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
        > {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let fail = self.fail_with;
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                let (_tx, rx) = mpsc::channel::<HarnessStreamEvent>(1);
                Ok(auriga_harness_api::OpenedHarnessSession {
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
            spec: auriga_harness_api::HarnessLaunchSpec,
            initial_config: auriga_harness_api::HarnessInitialSessionConfig,
            runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<auriga_harness_api::StartedHarnessSession, auriga_harness_api::DriverError>,
        > {
            self.start_with_config_calls.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut guard) = self.last_initial_config.lock() {
                *guard = Some(initial_config);
            }
            let applied = self.initial_config_applied;
            Box::pin(async move {
                let session = self.start_session(spec, runtime).await?;
                Ok(auriga_harness_api::StartedHarnessSession {
                    session,
                    initial_config_applied: applied,
                })
            })
        }

        fn resume_session(
            &self,
            _spec: auriga_harness_api::HarnessLaunchSpec,
            native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
        > {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let fail = self.fail_with;
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                let (_tx, rx) = mpsc::channel::<HarnessStreamEvent>(1);
                Ok(auriga_harness_api::OpenedHarnessSession {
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
            _spec: auriga_harness_api::HarnessLaunchSpec,
            _cursor: Option<String>,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<
                auriga_harness_runtime::external::ExternalSessionPage,
                auriga_harness_api::DriverError,
            >,
        > {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async {
                Ok(auriga_harness_runtime::external::ExternalSessionPage {
                    sessions: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn preview_external_session(
            &self,
            _spec: auriga_harness_api::HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<
                auriga_harness_runtime::external::ExternalPreviewResult,
                auriga_harness_api::DriverError,
            >,
        > {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async {
                Ok(auriga_harness_runtime::external::ExternalPreviewResult::default())
            })
        }

        fn delete_native_session(
            &self,
            _spec: auriga_harness_api::HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<bool, auriga_harness_api::DriverError>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(true) })
        }

        fn shutdown(&self) -> BoxFuture<'_, ()> {
            self.shutdown_calls.fetch_add(1, Ordering::Relaxed);
            self.shut_down.store(true, Ordering::Release);
            Box::pin(async {})
        }
    }

    #[test]
    fn adapter_turn_idle_timeout_clamps_zero_and_sets_defaults() {
        use crate::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
        use auriga_platform::process::ManagedProcessRegistry;
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::new(Arc::clone(&reg), HarnessRegistryConfig::new())
            .expect("driver catalog");
        assert_eq!(adapter.turn_idle_timeout(), Duration::from_secs(600));
        assert!(adapter.approval_timeout().is_none());

        let clamped = adapter
            .with_turn_idle_timeout(Duration::ZERO)
            .with_suspend_timeout_during_approval(false);
        assert_eq!(clamped.turn_idle_timeout(), Duration::from_millis(1));
        assert_eq!(clamped.approval_timeout(), Some(Duration::from_millis(1)));
    }

    #[tokio::test]
    async fn queued_probe_and_shared_retry_resolve_current_launch_settings() {
        let adapter = test_adapter();
        let env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
        for id in ["agy", "codex"] {
            let route = adapter.resolve_harness(id).unwrap();
            adapter.set_command(
                id,
                HarnessCommandSpec {
                    program: std::env::current_exe().unwrap(),
                    ..Default::default()
                },
            );
            let update = |enabled: bool, arg: &str| HarnessConfigUpdateParams {
                harness_id: id.to_owned(),
                enabled,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: Some(vec![arg.to_owned()]),
                source: None,
            };
            adapter
                .update_harness_config(update(true, "A"))
                .await
                .unwrap();
            let pending = adapter.runtime_config(route.descriptor.clone());
            let resolve = || {
                route.descriptor.resolve_command(
                    &adapter.read_commands().unwrap(),
                    &env,
                    &pending.runtime_store,
                )
            };
            let first = resolve().unwrap();
            adapter
                .update_harness_config(update(false, "A"))
                .await
                .unwrap();
            assert!(matches!(
                resolve(),
                Err(auriga_harness_api::DriverError::CapabilityUnsupported)
            ));
            adapter
                .update_harness_config(update(true, "B"))
                .await
                .unwrap();
            assert_eq!(resolve().unwrap().args, [std::ffi::OsString::from("B")]);
            assert_eq!(first.args, [std::ffi::OsString::from("A")]);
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

    #[cfg(windows)]
    #[tokio::test]
    async fn failed_acp_probe_warns_once_during_cooldown() {
        use crate::logging::{RotatingLogConfig, RotatingLogWriter};
        use auriga_platform::fs::controlled::Directory;

        let adapter = test_adapter();
        let route = adapter.resolve_harness("agy").unwrap();
        let mut runtime = adapter.runtime_config(route.descriptor);
        // 已存在的文件不能充当目录，在派发子进程前触发无系统码的目录校验失败。
        runtime.staging_base = Some(std::env::current_exe().unwrap());
        let logs = Directory::temporary("acp-probe-log").unwrap();
        let config = RotatingLogConfig::for_dir(logs.directory().path());
        let path = config.dir.join(&config.file_name);
        let writer = RotatingLogWriter::new(config, false);
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(writer.clone())
            .finish();
        {
            let _guard = tracing::subscriber::set_default(subscriber);
            for _ in 0..2 {
                route.backend.refresh_capabilities("agy", &runtime).await;
            }
        }
        writer.close_and_disable();
        let log = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        logs.remove_empty().unwrap();
        assert_eq!(log.matches("acp_capability_probe_failed").count(), 1);
        assert!(log.contains("stage=Validate"));
        assert!(!log.contains("os_error="));
        assert!(!log.contains(".exe"));
    }

    #[tokio::test]
    async fn poisoned_registry_rejects_dispatch_but_preserves_shutdown() {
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
        let unavailable = Some(ContractErrorCategory::InternalUnavailable);
        assert_eq!(adapter.start_session(spec()).await.err(), unavailable);
        assert_eq!(adapter.list_harness_configs().await.err(), unavailable);
        assert_eq!(adapter.list_harness_catalog().await.err(), unavailable);
        assert_eq!(
            adapter.inspect_harness_doctor_entries(true).await.err(),
            unavailable
        );
        assert_eq!(
            adapter.probe_single_acp_handshake("original").await.err(),
            unavailable
        );
        assert_eq!(
            adapter.list_external_sessions(spec(), None).await.err(),
            unavailable
        );
        assert_eq!(
            adapter
                .preview_external_session(spec(), "native-1".to_owned())
                .await
                .err(),
            unavailable
        );
        assert_eq!(
            adapter.capabilities("original").await.driver_track,
            DriverTrackWire::Unknown
        );
        assert_eq!(backend.calls.load(Ordering::Relaxed), 1);
        assert_eq!(backend.probe_calls.load(Ordering::Relaxed), 0);
        assert_eq!(adapter.acp_backend.start_calls.load(Ordering::Relaxed), 0);
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;
        assert_eq!(backend.cancel_calls.load(Ordering::Relaxed), 1);
        assert_eq!(backend.shutdown_calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn unavailable_or_mismatched_driver_never_dispatches_to_acp() {
        let spec = || HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ".".to_owned(),
            root_session_id: None,
        };
        let unavailable = Some(ContractErrorCategory::InternalUnavailable);
        let adapter = test_adapter();
        let mismatched = Arc::new(StubBackend::new(DriverTrack::StandardAcp, None));
        adapter.replace_backend_for_test("codex", mismatched.clone());
        assert_eq!(adapter.start_session(spec()).await.err(), unavailable);
        assert_eq!(adapter.list_harness_catalog().await.err(), unavailable);
        assert_eq!(
            adapter.probe_single_acp_handshake("codex").await.err(),
            unavailable
        );
        assert_eq!(mismatched.calls.load(Ordering::Relaxed), 0);
        assert_eq!(mismatched.probe_calls.load(Ordering::Relaxed), 0);

        *adapter.plugin_registry.write().unwrap() = DriverPluginRegistry::new().unwrap();
        assert_eq!(adapter.start_session(spec()).await.err(), unavailable);
        assert_eq!(
            adapter.list_external_sessions(spec(), None).await.err(),
            unavailable
        );
        assert_eq!(adapter.acp_backend.start_calls.load(Ordering::Relaxed), 0);

        let adapter = test_adapter();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _commands = adapter.commands.write().unwrap();
            panic!("simulate interrupted command registration");
        }));
        assert!(poisoned.is_err());
        assert_eq!(adapter.list_harness_configs().await.err(), unavailable);
        assert_eq!(
            adapter.inspect_harness_doctor_entries(false).await.err(),
            unavailable
        );
        assert_eq!(adapter.start_session(spec()).await.err(), unavailable);
        assert_eq!(
            adapter.probe_single_acp_handshake("agy").await.err(),
            unavailable
        );
        assert_eq!(adapter.acp_backend.start_calls.load(Ordering::Relaxed), 0);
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
        let lock = auriga_platform::lock::DirectoryLock::try_acquire_scoped(
            &root.join("host.lock"),
            None,
            auriga_harness_runtime::harness_adapter::drivers::startup_scopes().unwrap(),
        )
        .unwrap();
        adapter.notify_host_started(&HostStartContext {
            data_dir: &root,
            lock: &lock,
        });
        drop(lock);
        std::fs::remove_file(root.join("host.lock")).unwrap();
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
            _spec: auriga_harness_api::HarnessLaunchSpec,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<
            '_,
            Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
        > {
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
        let runtime = adapter.runtime_config(Arc::new(CustomPluginDescriptor {
            harness_id: "minimal-native".to_owned(),
            lifecycle: NativeLifecycle::SessionProcess,
        }));
        let registry_before = format!("{:?}", runtime.registry);
        let backend: &dyn HarnessDriverBackend = &MinimalNativeBackend;
        let spec = auriga_harness_api::HarnessLaunchSpec {
            harness_id: "minimal-native".to_owned(),
            workspace_path: std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            root_session_id: Some("root-session".to_owned()),
        };
        let native_id = "native-session".to_owned();
        let unsupported = auriga_harness_api::DriverError::CapabilityUnsupported;

        assert_eq!(
            backend.capabilities(),
            auriga_harness_api::HarnessCapabilities::default()
        );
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
            Some(auriga_harness_api::DriverError::InternalUnavailable),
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
        assert_eq!(
            adapter.resolve_harness("codex").unwrap().backend.track(),
            DriverTrack::Native
        );
        assert_eq!(
            adapter.resolve_harness("agy").unwrap().backend.track(),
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
        .with_data_dir(&data_dir)
        .expect("valid config");

        let codex_stub = Arc::new(StubBackend::new(DriverTrack::Native, None));
        adapter.replace_backend_for_test(
            "codex",
            Arc::clone(&codex_stub) as Arc<dyn HarnessDriverBackend>,
        );

        // 1) 冷启动仅接入本机已装的 agy，未装的 codex / pi 不塞入 list_harness_configs，但在 catalog 中可见。
        let configs = adapter.list_harness_configs().await.expect("list configs");
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].harness_id, "agy");
        assert!(!configs[0].removable);
        assert_eq!(
            configs[0].capabilities.driver_track,
            DriverTrackWire::StandardAcp
        );
        assert_eq!(
            configs[0].source,
            Some(HarnessIntegrationSource::BuiltinPlugin)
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
        assert_eq!(
            added.capabilities.driver_track,
            configs[0].capabilities.driver_track
        );
        assert_ne!(added.source, configs[0].source);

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
            Some(auriga_harness_api::DriverError::InvalidRequest),
        ));
        let custom_plugin = Arc::new(
            StaticDriverPlugin::new(
                Arc::new(CustomPluginDescriptor {
                    harness_id: "aaa-custom".to_owned(),
                    lifecycle: NativeLifecycle::SessionProcess,
                }),
                Arc::clone(&custom_backend) as Arc<dyn HarnessDriverBackend>,
            )
            .with_native_session_prefix(Some("aaa-native:")),
        );
        adapter.register_plugin(custom_plugin).unwrap();

        assert_eq!(
            adapter.catalog_harness_ids().unwrap(),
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
            Some(auriga_harness_api::DriverError::InternalUnavailable),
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

#[cfg(test)]
mod independent_tests;
