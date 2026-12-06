//! L3 宿主多驱动静态选路、跨轨原生会话隔离与异步后端服务接口（SPI）。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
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
use auriga_platform::process::ManagedProcessRegistry;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::blob_bridge::{AttachmentAccessGuard, BlobPromptBudget};
use crate::harness_guardrails::{ConcurrencyPermit, HarnessCircuitBreaker, HarnessRuntimeStore};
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

/// 异步短期并发许可获取器（供无缓存命中只读连接与 `agy` 只读直连按需通过统一门控与驱逐编排申请槽位）。
pub type ShortLivedPermitAcquirer = Arc<
    dyn Fn(String) -> BoxFuture<'static, Result<ConcurrencyPermit, ContractErrorCategory>>
        + Send
        + Sync,
>;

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
    /// 按 `harness_id` 隔离的风控熔断器。
    pub circuit_breaker: Arc<HarnessCircuitBreaker>,
    /// 宿主停机取消令牌。
    pub shutdown_token: CancellationToken,
    /// 当前活跃会话持有的并发许可槽位（由后端在彻底回收进程树后释放）。
    pub active_permit: Option<Arc<Mutex<Option<ConcurrencyPermit>>>>,
    /// 按需申请短期（`ShortLived`）并发许可的门面回调（未注入时为独立无门控测试模式）。
    pub short_lived_permit_acquirer: Option<ShortLivedPermitAcquirer>,
}

impl DriverRuntimeConfig {
    /// 若注入了门面许可申请器，为指定 `harness_id` 申请 `1` 个短期并发许可；否则返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 并发门控超时、停机取消、禁用或熔断开启时返回 [`ContractErrorCategory`]。
    pub async fn acquire_short_lived_permit(
        &self,
        harness_id: &str,
    ) -> Result<Option<ConcurrencyPermit>, ContractErrorCategory> {
        let Some(acquirer) = &self.short_lived_permit_acquirer else {
            return Ok(None);
        };
        acquirer(harness_id.to_owned()).await.map(Some)
    }
}

/// 多协议下行驱动统一异步后端 SPI（由 `HostHarnessAdapter` 门面静态选路调度）。
pub trait HarnessDriverBackend: Send + Sync {
    /// 返回该后端实例所属的协议轨道标识。
    fn track(&self) -> DriverTrack;

    /// 指示该后端的只读操作（`list_external_sessions` / `preview_external_session`）是否通过
    /// `DriverRuntimeConfig.short_lived_permit_acquirer` 自行按需申请并管理只读池许可。
    fn manages_read_warmer_permit(&self) -> bool {
        false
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

    /// 查询指定连接实例的健康状态。
    ///
    /// # Errors
    ///
    /// 无法查询时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory>;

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

    /// 驱逐指定工作区与 Harness 的只读连接缓存（默认空操作）。
    fn evict_read_cache(&self, _harness_id: &str, _workspace_path: &str) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    /// 无阻塞尝试驱逐 `1` 个闲置的只读缓存连接以释放并发池槽位（优先匹配目标驱动；无闲置项返回 `false`）。
    fn evict_one_idle_read_cache(&self, _target_harness_id: Option<&str>) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    /// 驱逐指定工作区在全 Harness 维度下的只读连接缓存并等待在途关闭完成（默认空操作）。
    fn evict_read_cache_for_workspace<'a>(&'a self, _workspace_path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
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
