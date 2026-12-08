//! L3 宿主多驱动静态选路、跨轨原生会话隔离与异步后端服务接口（SPI）。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, ElicitationOptionWire, ElicitationQuestionWire, HarnessCapabilities,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessConnectionHealth,
    HarnessElicitationDecision, HarnessLaunchSpec, OpenedHarnessSession,
};
use auriga_harness_driver::{
    DriverElicitationAnswer, DriverElicitationDecision, DriverElicitationQuestion,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::blob_bridge::{AttachmentAccessGuard, BlobPromptBudget};
use crate::harness_adapter::descriptor::NativeLifecycle;
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::login_env::LoginEnvProvider;

/// 下行受管 Harness 运行轨道策略。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DriverTrack {
    /// 打开或恢复会话时按注册后端静态定轨（绝不在运行期出错后静默切换轨道）。
    #[default]
    Auto,
    /// 标准 ACP（v1/v2）协议轨道。
    StandardAcp,
    /// 厂商原生协议方言轨道（如 Codex `app-server` / Pi `rpc`）。
    Native,
}

/// 跨轨保留前缀清单（若传入明显属于他轨的原生会话 ID，必须前置拦截返回 `CapabilityUnsupported`）。
const NATIVE_TRACK_PREFIXES: &[&str] = &[
    "auriga-native:",
    "codex-thread:",
    "pi-rpc:",
    "claude-stream:",
];
const STANDARD_ACP_TRACK_PREFIXES: &[&str] = &["acp:"];

/// 校验给定原生会话标识是否与目标驱动轨道隔离兼容。
///
/// 严禁把 A 轨生成的保留前缀原生会话标识盲传给 B 轨恢复、预览或删除。
///
/// # Errors
///
/// 当检测到明显跨轨保留前缀时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
pub fn validate_native_session_track_isolation(
    track: DriverTrack,
    native_session_id: &str,
) -> Result<(), ContractErrorCategory> {
    let trimmed = native_session_id.trim();
    match track {
        DriverTrack::StandardAcp => {
            if NATIVE_TRACK_PREFIXES
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
        }
        DriverTrack::Native => {
            if STANDARD_ACP_TRACK_PREFIXES
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
            {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
        }
        DriverTrack::Auto => {}
    }
    Ok(())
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

    /// 按需刷新节点级共享服务驱动的可发现能力（如 `model/list`），标准会话独占驱动默认空操作。
    fn refresh_capabilities<'a>(
        &'a self,
        _harness_id: &'a str,
        _runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    /// 查询指定连接实例的健康状态（保守默认返回 [`HarnessConnectionHealth::Ready`]）。
    ///
    /// # Errors
    ///
    /// 无法查询时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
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

/// 将驱动层归一化提问子题集合转换为上行契约 [`ElicitationQuestionWire`] 列表。
#[must_use]
pub fn driver_questions_to_wire(
    questions: &[DriverElicitationQuestion],
) -> Vec<ElicitationQuestionWire> {
    questions
        .iter()
        .map(|q| ElicitationQuestionWire {
            id: q.id.clone(),
            short_stem: q.short_stem.clone(),
            prompt: q.prompt.clone(),
            multi_select: q.multi_select,
            options: q
                .options
                .iter()
                .map(|opt| ElicitationOptionWire {
                    id: opt.id.clone(),
                    label: opt.label.clone(),
                    description: opt.description.clone(),
                    recommended: opt.recommended,
                })
                .collect(),
        })
        .collect()
}

/// 将控制面回传的 [`HarnessElicitationDecision`] 转换为驱动层决策模型。
#[must_use]
pub fn harness_decision_to_driver(
    decision: HarnessElicitationDecision,
) -> DriverElicitationDecision {
    match decision {
        HarnessElicitationDecision::Submit {
            answers,
            custom_note,
        } => DriverElicitationDecision::Submit {
            answers: answers
                .into_iter()
                .map(|ans| DriverElicitationAnswer {
                    question_id: ans.question_id,
                    selected_option_ids: ans.selected_option_ids,
                })
                .collect(),
            custom_note,
        },
        HarnessElicitationDecision::Cancelled => DriverElicitationDecision::Cancelled,
    }
}
