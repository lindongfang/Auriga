//! L3 宿主多驱动静态二分选路、跨轨原生会话隔离与逻辑插件注册 SPI。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{ContractErrorCategory, HarnessCapabilities};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessInitialSessionConfig,
    HarnessLaunchSpec, OpenedHarnessSession, SessionCapabilities, StartedHarnessSession,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::descriptor::{HarnessDescriptor, NativeLifecycle};
use crate::harness_adapter::kernel::attachments::{AttachmentAccessGuard, BlobPromptBudget};
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::login_env::LoginEnvProvider;

/// 下行受管 Harness 静态协议轨道（物理清退 `Auto` 模糊轨道）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DriverTrack {
    /// 通用标准 ACP（v1/v2）默认引擎轨道。
    #[default]
    StandardAcp,
    /// 通过 [`DriverPluginRegistry`] 注册的厂商原生协议方言插件轨道。
    Native,
}

/// 跨轨未插件化保留前缀清单（若传入明显属于未插件化或保留轨道的原生会话 ID，必须前置拦截返回 `CapabilityUnsupported`）。
const RESERVED_FOREIGN_NATIVE_PREFIXES: &[&str] = &["auriga-native:", "pi-rpc:", "claude-stream:"];
const STANDARD_ACP_TRACK_PREFIXES: &[&str] = &["acp:"];

/// 装配仅检查完整值相等，合法嵌套前缀仍由请求时的最长匹配裁决。
pub(super) fn is_reserved_session_prefix(prefix: &str) -> bool {
    STANDARD_ACP_TRACK_PREFIXES.contains(&prefix)
        || RESERVED_FOREIGN_NATIVE_PREFIXES.contains(&prefix)
}

/// 校验给定原生会话标识是否与目标驱动轨道、目标插件自身前缀及全部已注册原生插件声明前缀隔离兼容。
///
/// 采用**最长前缀匹配优先（Longest-Prefix Match）**判定会话 ID 归属：
/// - 若目标轨道为 [`DriverTrack::StandardAcp`]，命中任意已注册原生前缀或保留未插件化原生前缀一律拒绝；
/// - 若目标轨道为 [`DriverTrack::Native`]，只要命中已知前缀（`acp:`、保留前缀或已注册原生前缀）且不等于
///   `target_native_prefix`，一律拒绝；无任何已知前缀的裸原生 ID 放行交由目标驱动自行校验。
///
/// # Errors
///
/// 当检测到跨轨或跨原生插件保留前缀时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
pub fn validate_native_session_track_isolation_with_prefixes(
    track: DriverTrack,
    native_session_id: &str,
    target_native_prefix: Option<&str>,
    registered_native_prefixes: &[&str],
) -> Result<(), ContractErrorCategory> {
    let trimmed = native_session_id.trim();
    let normalized_target = target_native_prefix
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty());
    let extra_target = match track {
        DriverTrack::Native => normalized_target,
        DriverTrack::StandardAcp => None,
    };

    let matched = STANDARD_ACP_TRACK_PREFIXES
        .iter()
        .copied()
        .chain(RESERVED_FOREIGN_NATIVE_PREFIXES.iter().copied())
        .chain(registered_native_prefixes.iter().copied())
        .chain(extra_target)
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty() && trimmed.starts_with(prefix))
        .max_by_key(|prefix| prefix.len());

    let Some(matched_prefix) = matched else {
        return Ok(());
    };

    match track {
        DriverTrack::StandardAcp => {
            if registered_native_prefixes
                .iter()
                .copied()
                .chain(RESERVED_FOREIGN_NATIVE_PREFIXES.iter().copied())
                .map(str::trim)
                .filter(|prefix| !prefix.is_empty())
                .any(|prefix| prefix == matched_prefix)
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
        }
        DriverTrack::Native => {
            if Some(matched_prefix) != normalized_target {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
        }
    }
    Ok(())
}

/// 宿主持有 `host.lock` 后触发插件一次性启动准备的只读上下文。
#[derive(Clone, Copy, Debug)]
pub struct HostStartContext<'a> {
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
    /// 本地 `Blob` 物理根目录。
    pub blobs_dir: Option<PathBuf>,
    /// 已转正附件会话归属校验守卫。
    pub attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    /// 单请求内联附件与出站帧字节预算。
    pub attachment_budget: BlobPromptBudget,
    /// 节点级 Harness 运行配置与自定义路径持久化存储。
    pub runtime_store: Arc<HarnessRuntimeStore>,
    /// 宿主停机取消令牌。
    pub shutdown_token: CancellationToken,
    /// 按回合延迟清理暂存只读附件副本的等待时长（默认 30 秒）。
    pub staged_attachment_cleanup_delay: Duration,
}

/// 多协议下行驱动统一异步后端 SPI（由 `HostHarnessAdapter` 门面静态选路调度）。
pub trait HarnessDriverBackend: Send + Sync {
    /// 返回该后端实例所属的协议轨道标识。
    fn track(&self) -> DriverTrack;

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

    /// 按需刷新驱动的可发现能力（原生共享守护如 `model/list`，标准 ACP 后端通过受控中立空目录零落盘 `initialize` 按需单飞前置探测并缓存；其他未覆写后端默认空操作）。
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
    /// 默认返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    fn probe_handshake<'a>(
        &'a self,
        _harness_id: &'a str,
        _runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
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
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 拉起并新建下行会话，并在建连阶段按需一次性消费显式初始配置（D2）。
    ///
    /// 默认退回 `start_session` 并返回 `initial_config_applied: false`，供原生插件按需覆写。
    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        _initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            let session = self.start_session(spec, runtime).await?;
            Ok(StartedHarnessSession {
                session,
                initial_config_applied: false,
            })
        })
    }

    /// 拉起并恢复既有原生下行会话。
    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 只读列举指定工作区下的外部原生会话分页。
    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>>;

    /// 只读加载并预览外部原生会话内容。
    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>>;

    /// 请求删除指定原生会话。
    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>>;

    /// 从既有原生会话派生独立子分支线程，并返回新建子线程的原生标识（默认不支持）。
    fn fork_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _source_native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 请求将指定原生会话回退到目标原生回合之前（默认不支持）。
    fn revert_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 停机阶段异步排空该后端持有的连接池与后台资源（默认空操作）。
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

    #[test]
    #[allow(clippy::too_many_lines)]
    fn validate_native_session_track_isolation_longest_prefix_matrix() {
        let prefixes = ["foo:", "foo-ext:", "foo:ext:", "pi:", " ", ""];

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
                Err(ContractErrorCategory::CapabilityUnsupported),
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
            Err(ContractErrorCategory::CapabilityUnsupported)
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
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:ext:thread-1",
                Some("foo:"),
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "foo:thread-1",
                Some("foo:ext:"),
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "pi-rpc:thread-1",
                Some("pi:"),
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "acp:sess-1",
                Some("foo:"),
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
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
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "claude-stream:1",
                None,
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_native_session_track_isolation_with_prefixes(
                DriverTrack::Native,
                "auriga-native:1",
                Some("   "),
                &prefixes,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
    }
}
