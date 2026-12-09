//! 宿主下行多驱动门面与 `HarnessPort` 统一装配入口（L3）。
//!
//! 基于声明式 [`descriptor::HarnessDescriptor`]、[`DriverTrack`] 静态选路与 [`HarnessDriverBackend`]
//! 实现纯直通异步调度：不设并发进程数上限门控、不设跨会话熔断锁死、不主动抢占驱逐活跃/闲置会话；
//! 外部只读列表与预览通过规范路径同键 `Singleflight` 去重合并，标准 ACP 查询结束后立即关闭回收子进程。

pub mod blob_bridge;
pub mod descriptor;
pub mod drivers;
pub mod spi;
pub mod watchdog;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, DriverTrackWire, HarnessCapabilities, HarnessConfigUpdateParams,
    HarnessDoctorEntry, HarnessRuntimeConfigItem,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessAvailabilityError,
    HarnessConnectionHealth, HarnessLaunchSpec, HarnessPort, OpenedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_transcript::TranscriptStore;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::blob_bridge::{
    AttachmentAccessGuard, BlobPromptBudget, TranscriptAttachmentGuard,
};
use crate::harness_adapter::descriptor::{builtin_descriptors, descriptor_for};
use crate::harness_adapter::drivers::acp_backend::AcpBackend;
use crate::harness_adapter::drivers::codex_app_server_backend::CodexAppServerBackend;
pub use crate::harness_adapter::spi::DriverTrack;
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, HarnessDriverBackend, validate_native_session_track_isolation,
};
use crate::harness_guardrails::{
    BUILTIN_HARNESS_IDS, HarnessRuntimeStore, SingleflightGroup, SingleflightRole,
    await_singleflight_follower, build_runtime_config_item,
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

    /// 从标准环境变量构建默认注册表（由全部内置 [`HarnessDescriptor`] 统一装配）。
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
        for desc in builtin_descriptors() {
            desc.register_from_lookup(&mut cfg, &lookup);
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
    acp_backend: Arc<AcpBackend>,
    native_backends: Arc<RwLock<HashMap<String, Arc<dyn HarnessDriverBackend>>>>,
    runtime_store: RwLock<Arc<HarnessRuntimeStore>>,
    default_shutdown_token: RwLock<CancellationToken>,
    shutdown_override: OnceLock<CancellationToken>,
    list_singleflight: Arc<ListSingleflightGroup>,
    preview_singleflight: Arc<PreviewSingleflightGroup>,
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
        let mut default_natives: HashMap<String, Arc<dyn HarnessDriverBackend>> = HashMap::new();
        default_natives.insert(
            "codex".to_owned(),
            Arc::new(CodexAppServerBackend::new(Arc::clone(&commands))),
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
            explicit_native_backends: RwLock::new(HashSet::new()),
            acp_backend,
            native_backends: Arc::new(RwLock::new(default_natives)),
            runtime_store: RwLock::new(Arc::new(HarnessRuntimeStore::in_memory())),
            default_shutdown_token: RwLock::new(CancellationToken::new()),
            shutdown_override: OnceLock::new(),
            list_singleflight: Arc::new(SingleflightGroup::new()),
            preview_singleflight: Arc::new(SingleflightGroup::new()),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（仅存 `{ enabled, customProgram, defaultPermissionMode }`）。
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

    fn native_backend_for(&self, harness_id: &str) -> Option<Arc<dyn HarnessDriverBackend>> {
        let trimmed = harness_id.trim();
        self.native_backends
            .read()
            .ok()
            .and_then(|guard| guard.get(trimmed).cloned())
    }

    fn snapshot_native_backends(&self) -> Vec<Arc<dyn HarnessDriverBackend>> {
        let Ok(guard) = self.native_backends.read() else {
            return Vec::new();
        };
        let mut unique: Vec<Arc<dyn HarnessDriverBackend>> = Vec::with_capacity(guard.len());
        for backend in guard.values() {
            if !unique.iter().any(|existing| Arc::ptr_eq(existing, backend)) {
                unique.push(Arc::clone(backend));
            }
        }
        unique
    }

    fn notify_generation_bumped(&self, harness_id: &str, include_acp: bool) {
        let trimmed = harness_id.trim();
        if include_acp {
            self.acp_backend.bump_harness_generation(trimmed);
        }
        if let Some(backend) = self.native_backend_for(trimmed) {
            backend.bump_harness_generation(trimmed);
        }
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
        for backend in self.snapshot_native_backends() {
            backend.cancel_now();
        }
    }

    /// 配置共享 Codex 守护全路由空置自动休眠阈值（`None` 或零时长表示关闭自动休眠）。
    #[must_use]
    pub fn with_codex_idle_sleep_timeout(self, timeout: Option<Duration>) -> Self {
        if let Some(backend) = self.native_backend_for("codex") {
            backend.set_shared_daemon_idle_sleep_timeout(timeout);
        }
        self
    }

    /// 查询当前共享 Codex 守护全路由空置自动休眠阈值（`None` 表示已关闭）。
    #[must_use]
    pub fn codex_idle_sleep_timeout(&self) -> Option<Duration> {
        self.native_backend_for("codex")
            .and_then(|backend| backend.shared_daemon_idle_sleep_timeout())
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

    /// 返回关联的受管进程树注册表。
    #[must_use]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 动态更新指定 Harness 标准 ACP 命令配置（仅用于测试或运行时热更新配置）。
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id.clone(), spec);
        }
        self.notify_generation_bumped(&harness_id, true);
    }

    /// 动态更新指定 Harness 原生控制面命令配置。
    pub fn set_native_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let harness_id = harness_id.into();
        if let Ok(mut guard) = self.commands.write() {
            guard.register_native(harness_id.clone(), spec);
        }
        self.notify_generation_bumped(&harness_id, false);
    }

    /// 宿主停机 Step 3 钩子：排空所有已注册后端缓存与资源。
    pub async fn shutdown(&self) {
        self.acp_backend.shutdown().await;
        for backend in self.snapshot_native_backends() {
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
        }
    }

    fn ensure_enabled(&self, harness_id: &str) -> Result<(), ContractErrorCategory> {
        if !self.runtime_store().get_or_default(harness_id).enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        Ok(())
    }

    /// 采集所有已知 Harness 的运行配置、自动探测路径与能力视图。
    ///
    /// 对标准 ACP 驱动严格零子进程；对支持节点级共享服务的驱动（如 Codex）在已启用且可执行程序就绪时
    /// 按需复用共享守护执行有界能力发现，并结合本地非敏感配置对齐默认模型。
    pub async fn snapshot_runtime_configs(&self) -> Vec<HarnessRuntimeConfigItem> {
        let env_snap = self.login_env.get_or_capture().await;
        let store = self.runtime_store();
        let ids = store.ordered_harness_ids();
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            let entry = store.get_or_default(&id);
            let detected = self.detect_program_for_inspect(&id, &env_snap).await;
            if entry.enabled
                && !self.effective_shutdown_token().is_cancelled()
                && (detected.is_some() || self.resolve_binary_for_doctor(&id, &env_snap).await.0)
                && let Ok(backend) = self.select_backend(&id).await
            {
                let runtime = self.runtime_config();
                backend.refresh_capabilities(&id, &runtime).await;
            }
            let capabilities = self.inspect_capabilities_with_env(&id, &env_snap).await;
            items.push(build_runtime_config_item(
                &id,
                &entry,
                detected,
                capabilities,
            ));
        }
        items
    }

    /// 采集用于 `HostDoctor` / `auri doctor` 的脱敏 Harness 诊断条目（可选执行有界 `--probe-acp` 握手）。
    pub async fn inspect_harness_doctor_entries(&self, probe_acp: bool) -> Vec<HarnessDoctorEntry> {
        let env_snap = self.login_env.get_or_capture().await;
        let store = self.runtime_store();
        let ids = BUILTIN_HARNESS_IDS;
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let entry = store.get_or_default(id);
            let (binary_found, binary_path) = self.resolve_binary_for_doctor(id, &env_snap).await;
            let mut acp_probe_ok = None;
            let mut version_summary = None;

            if probe_acp && entry.enabled && binary_found {
                if let Ok(ver) = self.probe_single_acp_handshake(id).await {
                    acp_probe_ok = Some(true);
                    version_summary = ver;
                } else {
                    acp_probe_ok = Some(false);
                }
            }

            let capabilities = self.inspect_capabilities_with_env(id, &env_snap).await;
            out.push(HarnessDoctorEntry {
                harness_id: id.to_owned(),
                enabled: entry.enabled,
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
        let backend = self.select_backend(harness_id).await?;
        let runtime = self.runtime_config();
        backend.probe_handshake(harness_id, &runtime).await
    }

    /// 查询指定 Harness 当前生效轨道下的原生进程生命周期模型（零子进程拉起）。
    pub async fn inspect_native_lifecycle(&self, harness_id: &str) -> descriptor::NativeLifecycle {
        let desc_lifecycle = descriptor_for(harness_id).native_lifecycle();
        match self.select_backend(harness_id).await {
            Ok(backend) if backend.track() == DriverTrack::Native => {
                backend.native_lifecycle().unwrap_or(desc_lifecycle)
            }
            Ok(_) => descriptor::NativeLifecycle::SessionProcess,
            Err(_) => match self.resolve_track(harness_id) {
                DriverTrack::Native => desc_lifecycle,
                DriverTrack::StandardAcp | DriverTrack::Auto => {
                    descriptor::NativeLifecycle::SessionProcess
                }
            },
        }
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
        let track = self.resolve_selected_track(harness_id).await;
        let desc = descriptor_for(harness_id);
        let guard = self.commands.read().ok()?;
        let spec = match track {
            DriverTrack::Native => desc.detect_native_command(&guard, env_snap).ok().flatten(),
            DriverTrack::StandardAcp | DriverTrack::Auto => {
                desc.detect_acp_command(&guard, env_snap).ok().flatten()
            }
        };
        spec.map(|cmd| cmd.program.to_string_lossy().into_owned())
    }

    async fn resolve_binary_for_doctor(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> (bool, Option<String>) {
        let store = self.runtime_store();
        let track = self.resolve_selected_track(harness_id).await;
        let desc = descriptor_for(harness_id);
        let Ok(guard) = self.commands.read() else {
            return (false, None);
        };
        let resolved = match track {
            DriverTrack::Native => desc.resolve_native_command(&guard, env_snap, &store),
            DriverTrack::StandardAcp | DriverTrack::Auto => {
                desc.resolve_acp_command(&guard, env_snap, &store)
            }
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

    async fn inspect_capabilities_with_env(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        if let Ok(backend) = self.select_backend(harness_id).await {
            backend.capabilities_with_env(harness_id, env_snap)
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

    async fn inspect_capabilities(&self, harness_id: &str) -> HarnessCapabilities {
        if let Ok(backend) = self.select_backend(harness_id).await {
            if let Some(env_snap) = self.login_env.cached_snapshot() {
                return backend.capabilities_with_env(harness_id, env_snap);
            }
            if backend.track() == DriverTrack::Native {
                let env_snap = self.login_env.get_or_capture().await;
                return backend.capabilities_with_env(harness_id, &env_snap);
            }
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
                    descriptor_for(harness_id)
                        .detect_native_command(&guard, &env_snap)
                        .ok()
                        .flatten()
                        .is_some()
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
            match self.select_backend(harness_id).await {
                Ok(_) => Ok(()),
                Err(ContractErrorCategory::CapabilityUnsupported) => {
                    Err(HarnessAvailabilityError::Unsupported)
                }
                Err(_) => Err(HarnessAvailabilityError::Unavailable),
            }
        })
    }

    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        if self.effective_shutdown_token().is_cancelled() {
            return Ok(HarnessConnectionHealth::Disconnected);
        }
        let trimmed = connection_id.trim();
        if self.resolve_track(trimmed) != DriverTrack::StandardAcp
            && let Some(backend) = self.native_backend_for(trimmed)
        {
            return backend.connection_health(connection_id);
        }
        self.acp_backend.connection_health(connection_id)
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
            let hid = params.harness_id.trim().to_owned();
            if hid.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let store = self.runtime_store();
            let prev = store.get_or_default(&hid);
            let current_capabilities = self.inspect_capabilities(&hid).await;
            let entry = store.update_with_capabilities(&params, &current_capabilities)?;
            let only_default_permission_changed = prev.enabled == entry.enabled
                && prev.custom_program == entry.custom_program
                && prev.default_permission_mode != entry.default_permission_mode;
            let capabilities = if only_default_permission_changed {
                current_capabilities
            } else {
                self.notify_generation_bumped(&hid, true);
                self.inspect_capabilities(&hid).await
            };
            let env_snap = self.login_env.get_or_capture().await;
            let detected = self.detect_program_for_inspect(&hid, &env_snap).await;
            Ok(build_runtime_config_item(
                &hid,
                &entry,
                detected,
                capabilities,
            ))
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
            let backend = self.select_backend(&spec.harness_id).await?;
            let runtime = self.runtime_config();
            backend.start_session(spec, runtime).await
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
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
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
                let backend = self.select_backend(&spec.harness_id).await?;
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
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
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
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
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
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &source_native_session_id)?;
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
            let backend = self.select_backend(&spec.harness_id).await?;
            validate_native_session_track_isolation(backend.track(), &native_session_id)?;
            let runtime = self.runtime_config();
            backend
                .revert_thread(spec, native_session_id, before_native_turn_id, runtime)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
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
        generation_bumps: AtomicUsize,
        probe_calls: AtomicUsize,
        health_calls: AtomicUsize,
        cancel_calls: AtomicUsize,
        shutdown_calls: AtomicUsize,
        probe_summary: Option<&'static str>,
        lifecycle: Option<descriptor::NativeLifecycle>,
        health: HarnessConnectionHealth,
        fail_with: Option<ContractErrorCategory>,
        shut_down: AtomicBool,
    }

    impl StubBackend {
        fn new(track: DriverTrack, fail_with: Option<ContractErrorCategory>) -> Self {
            Self {
                track,
                calls: AtomicUsize::new(0),
                generation_bumps: AtomicUsize::new(0),
                probe_calls: AtomicUsize::new(0),
                health_calls: AtomicUsize::new(0),
                cancel_calls: AtomicUsize::new(0),
                shutdown_calls: AtomicUsize::new(0),
                probe_summary: Some("stub-native 1.0"),
                lifecycle: None,
                health: HarnessConnectionHealth::Ready,
                fail_with,
                shut_down: AtomicBool::new(false),
            }
        }
    }

    impl HarnessDriverBackend for StubBackend {
        fn track(&self) -> DriverTrack {
            self.track
        }

        fn native_lifecycle(&self) -> Option<descriptor::NativeLifecycle> {
            self.lifecycle
        }

        fn connection_health(
            &self,
            _connection_id: &str,
        ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
            self.health_calls.fetch_add(1, Ordering::Relaxed);
            Ok(self.health)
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
            self.shutdown_calls.fetch_add(1, Ordering::Relaxed);
            self.shut_down.store(true, Ordering::Release);
            Box::pin(async {})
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
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn list_external_sessions(
            &self,
            _spec: HarnessLaunchSpec,
            _cursor: Option<String>,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn preview_external_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn delete_native_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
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

    #[test]
    fn host_harness_adapter_codex_idle_sleep_timeout_shares_backend_instance() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        );
        assert_eq!(
            adapter.codex_idle_sleep_timeout(),
            Some(Duration::from_mins(30))
        );

        let before = adapter
            .native_backend_for("codex")
            .expect("codex entry in native_backends");
        let adapter = adapter.with_codex_idle_sleep_timeout(Some(Duration::from_secs(45)));
        assert_eq!(
            adapter.codex_idle_sleep_timeout(),
            Some(Duration::from_secs(45))
        );

        let after = adapter
            .native_backend_for("codex")
            .expect("codex entry in native_backends");
        assert!(
            Arc::ptr_eq(&before, &after),
            "with_codex_idle_sleep_timeout 必须原地修改共享后端实例"
        );
        assert_eq!(
            after.shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(45))
        );

        let adapter = adapter.with_codex_idle_sleep_timeout(Some(Duration::ZERO));
        assert_eq!(adapter.codex_idle_sleep_timeout(), None);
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
        );

        let mut custom_stub = StubBackend::new(DriverTrack::Native, None);
        custom_stub.lifecycle = Some(descriptor::NativeLifecycle::SharedServer);
        custom_stub.health = HarnessConnectionHealth::Disconnected;
        custom_stub.probe_summary = Some("custom-native 2.4.0");
        let custom = Arc::new(custom_stub);
        let shared_backend: Arc<dyn HarnessDriverBackend> = custom.clone();
        adapter.register_native_backend("custom-native", Arc::clone(&shared_backend));
        adapter.register_native_backend("custom-native-alias", shared_backend);
        adapter.register_native_backend("minimal-native", Arc::new(MinimalNativeBackend));

        // 1) update_harness_config / set_command / set_native_command 仅通知目标后端，不串台。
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
                display_name: None,
                custom_args: None,
                source: None,
            })
            .await
            .expect("update custom-native config");
        adapter.set_command(
            "custom-native",
            HarnessCommandSpec {
                program: PathBuf::from("/mock/custom-acp"),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
            },
        );
        adapter.set_native_command(
            "custom-native",
            HarnessCommandSpec {
                program: PathBuf::from("/mock/custom-native"),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
            },
        );
        assert_eq!(custom.generation_bumps.load(Ordering::Relaxed), 3);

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

        // 3) connection_health 与 inspect_native_lifecycle 正确消费后端 SPI 与描述符元数据。
        assert_eq!(
            adapter
                .connection_health("custom-native")
                .expect("native health"),
            HarnessConnectionHealth::Disconnected
        );
        assert_eq!(custom.health_calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            adapter.inspect_native_lifecycle("custom-native").await,
            descriptor::NativeLifecycle::SharedServer
        );
        assert_eq!(
            adapter.inspect_native_lifecycle("minimal-native").await,
            descriptor::NativeLifecycle::SessionProcess
        );
        assert_eq!(
            adapter.inspect_native_lifecycle("agy").await,
            descriptor::NativeLifecycle::SessionProcess
        );

        adapter.set_track("custom-native", DriverTrack::StandardAcp);
        assert_eq!(
            adapter
                .connection_health("custom-native")
                .expect("acp fallback health"),
            HarnessConnectionHealth::Ready
        );
        assert_eq!(custom.health_calls.load(Ordering::Relaxed), 1);

        // 4) cancel_shared_daemon_now 与 shutdown 经去重后的注册表统一触发。
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;
        assert_eq!(custom.cancel_calls.load(Ordering::Relaxed), 1);
        assert_eq!(custom.shutdown_calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn overriding_codex_native_backend_bypasses_default_implementation() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            reg,
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(2),
        );
        let codex_stub = Arc::new(StubBackend::new(DriverTrack::Native, None));
        adapter.register_native_backend(
            "codex",
            Arc::clone(&codex_stub) as Arc<dyn HarnessDriverBackend>,
        );

        let _ = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .await
            .expect("update codex config");
        let summary = adapter
            .probe_single_acp_handshake_for_doctor("codex")
            .await
            .expect("probe overridden codex");
        assert_eq!(summary.as_deref(), Some("stub-native 1.0"));
        adapter.cancel_shared_daemon_now();
        adapter.shutdown().await;

        assert_eq!(codex_stub.generation_bumps.load(Ordering::Relaxed), 1);
        assert_eq!(codex_stub.probe_calls.load(Ordering::Relaxed), 1);
        assert_eq!(codex_stub.cancel_calls.load(Ordering::Relaxed), 1);
        assert_eq!(codex_stub.shutdown_calls.load(Ordering::Relaxed), 1);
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
            },
        );
        let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
            reg,
            cfg,
            Arc::clone(&slow_env),
            Duration::from_secs(2),
        );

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
}
