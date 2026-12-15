//! L3 宿主多驱动静态二分选路、跨轨原生会话隔离与逻辑插件注册 SPI。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::model::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessInitialSessionConfig,
    HarnessLaunchSpec, OpenedHarnessSession, RecoveryError, SessionCapabilities,
    StartedHarnessSession,
};
use crate::model::{DriverError, HarnessCapabilities};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::descriptor::{HarnessDescriptor, NativeLifecycle};
use crate::harness_adapter::drivers::UNCLAIMED_NATIVE_PREFIXES;
use crate::harness_adapter::kernel::attachments::{AttachmentAccessGuard, BlobPromptBudget};
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::login_env::LoginEnvProvider;

pub use auriga_harness_api::DriverTrack;

const STANDARD_ACP_PREFIX: &str = "acp:";
const HOST_RESERVED_PREFIX: &str = "auriga-native:";

/// 装配仅检查完整值相等，合法嵌套前缀仍由请求时的最长匹配裁决。
pub(super) fn is_reserved_session_prefix(prefix: &str) -> bool {
    matches!(prefix, STANDARD_ACP_PREFIX | HOST_RESERVED_PREFIX)
        || UNCLAIMED_NATIVE_PREFIXES.contains(&prefix)
}

/// 按最长匹配判定会话归属。保留或待认领的前缀没有可接收的目标，
/// 已认领前缀只允许所属插件和别名，裸 ID 交给目标驱动校验。
///
/// # Errors
///
/// 当检测到跨轨或跨原生插件保留前缀时返回 [`DriverError::CapabilityUnsupported`]。
pub fn validate_native_session_track_isolation_with_prefixes(
    track: DriverTrack,
    native_session_id: &str,
    target_native_prefix: Option<&str>,
    registered_native_prefixes: &[&str],
) -> Result<(), DriverError> {
    validate_session_prefixes(
        track,
        native_session_id,
        target_native_prefix,
        registered_native_prefixes,
        UNCLAIMED_NATIVE_PREFIXES,
    )
}

fn validate_session_prefixes(
    track: DriverTrack,
    session_id: &str,
    target: Option<&str>,
    registered: &[&str],
    unclaimed: &[&str],
) -> Result<(), DriverError> {
    let session_id = session_id.trim();
    let target = target
        .filter(|_| track == DriverTrack::Native)
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty());
    let mut registered = registered.iter().copied().map(str::trim);
    let matched = [STANDARD_ACP_PREFIX, HOST_RESERVED_PREFIX]
        .into_iter()
        .chain(unclaimed.iter().copied())
        .chain(registered.clone())
        .chain(target)
        .filter(|prefix| !prefix.is_empty() && session_id.starts_with(prefix))
        .max_by_key(|prefix| prefix.len());

    let allowed = match matched {
        None => true,
        Some(STANDARD_ACP_PREFIX) => {
            track == DriverTrack::StandardAcp && !registered.any(|p| p == STANDARD_ACP_PREFIX)
        }
        Some(HOST_RESERVED_PREFIX) => false,
        Some(prefix) => !unclaimed.contains(&prefix) && target == Some(prefix),
    };
    if allowed {
        Ok(())
    } else {
        Err(DriverError::CapabilityUnsupported)
    }
}

/// 宿主持有 `host.lock` 后触发插件一次性启动准备的只读上下文。
#[derive(Clone, Copy, Debug)]
pub struct HostStartContext<'a> {
    pub lock: &'a auriga_platform::lock::DirectoryLock,
    /// 宿主实例独占的数据根目录（例如用于清扫崩溃残留的运行时临时副本）。
    pub data_dir: &'a Path,
}

/// 共享守护全路由空置自动休眠覆盖策略（用于替代含糊的嵌套 `Option`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SharedDaemonIdleSleepOverride {
    /// 未提供外部覆盖，由插件自行读取其环境变量及默认策略。
    #[default]
    Inherit,
    /// 外部显式覆盖为空置指定时长后休眠（零时长在归一化阶段等价关闭）。
    After(Duration),
    /// 外部显式关闭自动休眠。
    Disabled,
}

/// 宿主运行时向插件下发的通用可选选项（零厂商专属字段）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PluginHostOptions {
    /// 共享守护全路由空置自动休眠阈值覆盖策略。
    pub shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride,
}

/// 门面向下行驱动后端透传的运行期配置快照。
#[derive(Clone)]
pub struct DriverRuntimeConfig {
    /// 本次派发选定并校验过轨道的 Harness 描述符。
    pub descriptor: Arc<dyn HarnessDescriptor>,
    /// 宿主受管进程树注册表。
    pub registry: Arc<ManagedProcessRegistry>,
    /// 异步登录环境变量提供器。
    pub login_env: Arc<LoginEnvProvider>,
    /// 控制面短请求超时（握手、建/续会话、v2 插入确认）。
    pub request_timeout: Duration,
    /// 回合流式空闲看门狗超时。
    pub turn_idle_timeout: Duration,
    /// 在途待决权限审批超时（`None` 表示审批期间挂起）。
    pub approval_timeout: Option<Duration>,
    /// 本地软取消后等待子进程收敛的异步强杀宽限期。
    pub soft_cancel_grace_timeout: Duration,
    /// 调用方指定的暂存基目录，运行文件仅写入其 runtime 子目录。
    pub staging_base: Option<PathBuf>,
    /// 已转正附件会话归属校验守卫。
    pub attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    /// 单请求内联附件与出站帧字节预算。
    pub attachment_budget: BlobPromptBudget,
    /// 调用时的启动配置快照。
    pub runtime_store: Arc<HarnessRuntimeStore>,
    /// 宿主停机取消令牌。
    pub shutdown_token: CancellationToken,
    /// 按回合延迟清理暂存只读附件副本的等待时长（默认 30 秒）。
    pub staged_attachment_cleanup_delay: Duration,
}

/// 分叉拒绝回到源执行体时，核验发起调用的绑定是否仍是该目标的当前记录。
pub type ForkDenialCheck = Box<dyn FnOnce(&HarnessLaunchSpec, Option<&str>) -> bool + Send>;

/// 多协议下行驱动统一异步后端 SPI（由 `HostHarnessAdapter` 门面静态选路调度）。
pub trait HarnessDriverBackend: Send + Sync {
    /// 该后端是否为每次打开的会话提供受检输入能力。只读登记结果，不触发协商。
    fn checks_session_inputs(&self) -> bool {
        false
    }

    /// 只读取当前绑定的有效能力，不触发构造或探测。
    fn capabilities_for_binding(
        &self,
        _spec: &HarnessLaunchSpec,
        _id: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        None
    }

    /// 返回该后端实例所属的协议轨道标识。
    fn track(&self) -> DriverTrack;
    /// # Errors
    /// 内置后端需要完整的运行参数，不能按独立驱动实例打开。
    fn open_reported(
        &self,
        _spec: HarnessLaunchSpec,
        _config: HarnessInitialSessionConfig,
        _attachments: Option<Arc<dyn auriga_harness_api::AttachmentReader>>,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
    fn confirm_operation<'a>(
        &'a self,
        _spec: &'a HarnessLaunchSpec,
        _id: Option<&'a str>,
        _operation: auriga_harness_api::Capability,
    ) -> BoxFuture<'a, Result<Option<bool>, DriverError>> {
        Box::pin(async { Ok(None) })
    }
    /// # Errors
    /// 非独立驱动拒绝直接获取实例。
    fn independent_driver(&self) -> Result<Arc<dyn auriga_harness_api::Driver>, DriverError> {
        Err(DriverError::CapabilityUnsupported)
    }

    /// 返回当前后端声明的协议能力集（零子进程静态声明）。
    fn capabilities(&self) -> HarnessCapabilities {
        HarnessCapabilities::default()
    }

    /// 按具体 `harness_id` 返回该后端实例声明或已发现的协议能力集。
    fn capabilities_for(&self, harness_id: &str) -> HarnessCapabilities {
        let _ = harness_id;
        self.capabilities()
    }

    /// 结合登录环境快照返回协议能力集（严格零子进程，允许结合只读非敏感本地配置对齐默认项）。
    fn capabilities_with_env(
        &self,
        harness_id: &str,
        _env_snap: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        self.capabilities_for(harness_id)
    }

    /// 动态驱动从缓存读取工作区的新建能力，不启动探针。
    /// 返回 `None` 的后端由适配器沿用含登录环境的静态能力查询。
    fn session_capabilities_for(
        &self,
        _harness_id: &str,
        _workspace: Option<&str>,
    ) -> Option<SessionCapabilities> {
        None
    }

    /// 按需刷新可发现能力，默认空操作。同代并发探测合并并缓存结果，不创建原生线程或宿主会话。
    ///
    /// 标准 ACP 在中立空目录完成 `initialize` 后回收探针。共享后端可按需启动或复用守护
    /// 执行只读请求（如 Codex 的 `model/list`），成功、失败或取消均须释放操作租约。
    /// 无路由且无在途操作后按空置策略回收，关闭休眠时由宿主停机回收。
    fn refresh_capabilities<'a>(
        &'a self,
        _harness_id: &'a str,
        _runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    /// 返回该后端显式声明的原生进程生命周期模型（默认 `None`，由对应 [`HarnessDescriptor::native_lifecycle`] 决定）。
    fn native_lifecycle(&self) -> Option<NativeLifecycle> {
        None
    }

    /// 当指定 `harness_id` 的命令路径或运行配置发生变更时递增世代并淘汰缓存（默认空操作）。
    fn bump_harness_generation(&self, _harness_id: &str) {}

    /// 对指定 `harness_id` 执行单次受控初始化握手探针并返回脱敏版本摘要（供 `auri doctor --probe-acp` 使用）。
    ///
    /// 默认返回 [`DriverError::CapabilityUnsupported`]。
    fn probe_handshake<'a>(
        &'a self,
        _harness_id: &'a str,
        _runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 同步取消该后端持有的后台共享守护任务（供宿主未显式 `shutdown` 直接 `Drop` 时兜底调用，默认空操作）。
    fn cancel_now(&self) {}

    /// 配置共享守护全路由空置自动休眠阈值（`None` 或零时长关闭自动休眠；非共享守护后端默认空操作）。
    fn set_shared_daemon_idle_sleep_timeout(&self, _timeout: Option<Duration>) {}

    /// 查询共享守护全路由空置自动休眠阈值（非共享守护后端或已关闭时返回 `None`）。
    fn shared_daemon_idle_sleep_timeout(&self) -> Option<Duration> {
        None
    }

    /// 拉起并新建下行会话。
    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>>;

    /// 拉起并新建下行会话，并在建连阶段按需一次性消费显式初始配置（D2）。
    ///
    /// 默认退回 `start_session` 并返回 `initial_config_applied: false`，供原生插件按需覆写。
    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        _initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        Box::pin(async move {
            let session = self.start_session(spec, runtime).await?;
            Ok(StartedHarnessSession {
                session,
                initial_config_applied: false,
            })
        })
    }

    /// 拉起并恢复既有原生下行会话。默认返回 [`DriverError::CapabilityUnsupported`]。
    fn resume_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 保留恢复方法是否已耗尽的证据。旧实现只返回类别，不能据此判定上下文已失效。
    fn resume_session_detailed(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, RecoveryError>> {
        Box::pin(async move {
            self.resume_session(spec, native_session_id, runtime)
                .await
                .map_err(RecoveryError::Failed)
        })
    }

    /// 只读列举指定工作区下的外部原生会话分页。默认返回 [`DriverError::CapabilityUnsupported`]。
    fn list_external_sessions(
        &self,
        _spec: HarnessLaunchSpec,
        _cursor: Option<String>,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 只读加载并预览外部原生会话内容。默认返回 [`DriverError::CapabilityUnsupported`]。
    fn preview_external_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 请求删除指定原生会话。默认返回 [`DriverError::CapabilityUnsupported`]。
    /// `Ok(true)` 表示原生删除成功。仅归档或对端报告未删除时返回 `Ok(false)`。
    fn delete_native_detailed(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<auriga_harness_api::NativeDeletion, DriverError>> {
        Box::pin(async move {
            Ok(if self.delete_native_session(spec, id, runtime).await? {
                auriga_harness_api::NativeDeletion::Deleted
            } else {
                auriga_harness_api::NativeDeletion::NotDeleted
            })
        })
    }

    /// 兼容接口仅在确实删除时返回 true。
    fn delete_native_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 从既有原生会话派生独立子分支线程，并返回新建子线程的原生标识（默认不支持）。
    fn fork_from_workspace(
        &self,
        _source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        self.fork_thread(target, id, runtime)
    }
    /// 确认或派发遭明确拒绝时，由持有源记录的后端提供核验。未跟踪绑定的后端沿用原调用。
    fn fork_with_denial_check<'a>(
        &'a self,
        source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
        check: &'a mut Option<ForkDenialCheck>,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        *check = None;
        self.fork_from_workspace(source_workspace, target, id, runtime)
    }
    fn fork_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _source_native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 请求将指定原生会话回退到目标原生回合之前（默认不支持）。
    fn revert_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 停机阶段异步排空该后端持有的连接池与后台资源。无此类资源的后端可使用空操作默认实现。
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// 逻辑驱动插件抽象：将原生驱动的标识、声明式描述符与后端实例打包挂载至 [`crate::harness_adapter::registry::DriverPluginRegistry`]。
pub trait HarnessDriverPlugin: Send + Sync {
    /// 目标插件稳定的小写标识（例如对应所实现的原生 CLI 标识）。
    fn harness_id(&self) -> &str;

    /// 面向界面展示的简明名称。
    fn display_name(&self) -> &str {
        self.descriptor().display_name()
    }

    /// 返回该插件声明的 [`HarnessDescriptor`]。
    fn descriptor(&self) -> &dyn HarnessDescriptor;

    /// 返回该插件承载的异步后端实例。
    fn backend(&self) -> Arc<dyn HarnessDriverBackend>;

    /// 本原生轨道签发会话 ID 的保留前缀，用于跨轨隔离校验。
    fn native_session_prefix(&self) -> Option<&'static str> {
        None
    }

    /// 宿主成功获取独占 `host.lock` 且尚未装配活跃会话时执行的一次性启动清理钩子。
    fn on_host_start(&self, _ctx: &HostStartContext<'_>) {}

    /// 内置插件申报的当前及兼容暂存目录。只能选用平台清单内的相对范围。
    fn staging_cleanup_scopes(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// 在构建或更新适配器阶段下发通用宿主选项（非共享守护插件直接忽略）。
    fn apply_host_options(&self, _opts: &PluginHostOptions) {}
}

/// 面向静态描述符与任意后端实例的通用逻辑插件封装（便于扩展与测试注册）。
pub struct StaticDriverPlugin {
    descriptor: Arc<dyn HarnessDescriptor>,
    backend: Arc<dyn HarnessDriverBackend>,
    native_session_prefix: Option<&'static str>,
}

impl StaticDriverPlugin {
    /// 使用描述符与后端实例构造逻辑插件。
    #[must_use]
    pub fn new(
        descriptor: Arc<dyn HarnessDescriptor>,
        backend: Arc<dyn HarnessDriverBackend>,
    ) -> Self {
        Self {
            descriptor,
            backend,
            native_session_prefix: None,
        }
    }

    /// 声明该插件独占的原生会话 ID 前缀。
    #[must_use]
    pub const fn with_native_session_prefix(mut self, prefix: Option<&'static str>) -> Self {
        self.native_session_prefix = prefix;
        self
    }
}

impl HarnessDriverPlugin for StaticDriverPlugin {
    fn harness_id(&self) -> &str {
        self.descriptor.harness_id()
    }

    fn descriptor(&self) -> &dyn HarnessDescriptor {
        self.descriptor.as_ref()
    }

    fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
        Arc::clone(&self.backend)
    }

    fn native_session_prefix(&self) -> Option<&'static str> {
        self.native_session_prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_adapter::drivers::builtin_plugin_registry;
    use crate::harness_adapter::{
        CustomPluginDescriptor, DriverPluginRegistry, HarnessRegistryConfig, RegistrationError,
    };
    use std::sync::RwLock;

    fn builtin_registry() -> DriverPluginRegistry {
        builtin_plugin_registry(Arc::new(RwLock::new(HarnessRegistryConfig::new()))).unwrap()
    }

    #[test]
    fn reserved_prefix_ownership_cannot_be_claimed_by_target_alone() {
        for prefix in UNCLAIMED_NATIVE_PREFIXES
            .iter()
            .copied()
            .chain(["auriga-native:", "acp:"])
        {
            assert_eq!(
                validate_native_session_track_isolation_with_prefixes(
                    DriverTrack::Native,
                    &format!("  {prefix}thread  "),
                    Some(prefix),
                    &[],
                ),
                Err(DriverError::CapabilityUnsupported),
                "{prefix}"
            );
        }
    }

    #[test]
    fn prefix_ownership_transfers_from_reservation_to_registered_plugin() {
        // 用真实插件模拟迁出，生产目录不需要为测试登记未实现的驱动。
        let mut registry = builtin_registry();
        let (owner, prefix) = registry.resolve("codex").unwrap();
        let prefix = prefix.unwrap();
        let id = format!("{prefix}session");
        let denied = Err(DriverError::CapabilityUnsupported);
        for (track, target) in [
            (DriverTrack::StandardAcp, None),
            (DriverTrack::Native, None),
            (DriverTrack::Native, Some("other:")),
            (DriverTrack::Native, Some(prefix)),
        ] {
            assert_eq!(
                validate_session_prefixes(track, &id, target, &["other:"], &[prefix]),
                denied
            );
        }

        let backend = owner.backend();
        let plugin = |name: &str, prefix| {
            Arc::new(
                StaticDriverPlugin::new(
                    Arc::new(CustomPluginDescriptor {
                        harness_id: name.to_owned(),
                        lifecycle: NativeLifecycle::default(),
                    }),
                    Arc::clone(&backend),
                )
                .with_native_session_prefix(Some(prefix)),
            )
        };
        registry.register_alias("alias", "codex").unwrap();
        registry.register(plugin("other", "other:")).unwrap();
        assert_eq!(
            registry.register(plugin("duplicate", prefix)),
            Err(RegistrationError::PrefixConflict)
        );
        let registered = registry.registered_native_prefixes();
        assert_eq!(registered.iter().filter(|&&p| p == prefix).count(), 1);
        for (name, expected) in [("codex", Ok(())), ("alias", Ok(())), ("other", denied)] {
            let (plugin, target) = registry.resolve(name).unwrap();
            assert_eq!(
                validate_native_session_track_isolation_with_prefixes(
                    plugin.backend().track(),
                    &id,
                    target,
                    &registered,
                ),
                expected,
                "{name}"
            );
        }
        for track in [DriverTrack::StandardAcp, DriverTrack::Native] {
            assert_eq!(
                validate_native_session_track_isolation_with_prefixes(
                    track,
                    &id,
                    None,
                    &registered
                ),
                denied
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn validate_native_session_track_isolation_longest_prefix_matrix() {
        // 历史前缀即使从待认领清单迁入插件，也必须继续挡住以下错轨请求。
        let mut prefixes = builtin_registry().registered_native_prefixes();
        prefixes.extend(["foo:", "foo-ext:", "foo:ext:", "pi:", " ", ""]);

        // 1) StandardAcp 放行 acp:、裸 ID 与带空白前缀忽略项，拒绝一切原生已注册/保留前缀。
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::StandardAcp,
                "acp:sess-1",
                Some("foo:"),
                &prefixes,
            ),
            Ok(())
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::StandardAcp,
                "raw-session-123",
                None,
                &prefixes,
            ),
            Ok(())
        );
        for foreign in [
            "foo:1",
            "foo-ext:1",
            "foo:ext:1",
            "pi:1",
            "auriga-native:1",
            "pi-rpc:1",
            "claude-stream:1",
            "  pi-rpc:padded  ",
        ] {
            assert_eq!(
                validate_native_session_track_isolation_with_prefixes(
                    DriverTrack::StandardAcp,
                    foreign,
                    None,
                    &prefixes,
                ),
                Err(DriverError::CapabilityUnsupported),
                "StandardAcp 应拒绝 {foreign:?}"
            );
        }

        // 等长冲突：若恶意插件声明了 acp: 前缀，StandardAcp 必须 fail-closed 拦截。
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::StandardAcp,
                "acp:collision",
                None,
                &["acp:"],
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "acp:collision",
                Some("acp:"),
                &[" acp: "],
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::StandardAcp,
                "FOO:case-sensitive",
                None,
                &prefixes,
            ),
            Ok(())
        );

        // 2) Native 仅放行匹配自身最长前缀或无已知前缀的裸 ID，严格拦截跨插件/保留/acp 前缀。
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "  foo:thread-1  ",
                Some("foo:"),
                &prefixes,
            ),
            Ok(())
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo-ext:thread-2",
                Some("foo-ext:"),
                &prefixes,
            ),
            Ok(())
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:ext:thread-3",
                Some("foo:ext:"),
                &prefixes,
            ),
            Ok(())
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "bare-thread-id",
                None,
                &prefixes,
            ),
            Ok(())
        );

        // 即使调用方漏传自身前缀到 registered_native_prefixes，也不得被更短异源前缀误拦。
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:ext:only-target",
                Some("foo:ext:"),
                &["foo:"],
            ),
            Ok(())
        );

        // 严格前缀子串包含场景双向拦截。
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo-ext:thread-1",
                Some("foo:"),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:ext:thread-1",
                Some("foo:"),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:thread-1",
                Some("foo:ext:"),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "pi-rpc:thread-1",
                Some("pi:"),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "acp:sess-1",
                Some("foo:"),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "acp:custom:1",
                Some("acp:custom:"),
                &["acp:custom:"],
            ),
            Ok(())
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "acp:plain-1",
                Some("acp:custom:"),
                &["acp:custom:"],
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "claude-stream:1",
                None,
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "auriga-native:1",
                Some("   "),
                &prefixes,
            ),
            Err(DriverError::CapabilityUnsupported)
        );
    }
}
