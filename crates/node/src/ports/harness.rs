//! 下行 ACP Harness 运行时端口（依赖反转边界）。
//!
//! `Node 控制面` 仅依赖本模块定义的窄端口与生命周期事件，不依赖 `auriga-harness-protocol` 具体实现（见 ADR-0013）：
//! - 生产环境由顶层 `auriga-node` 将 `auriga-harness-protocol` 适配注入；
//! - 控制面单元与并发测试注入确定性的假 Harness，可复现验证时序不变量。

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use auriga_protocol::{
    ContractErrorCategory, DeltaMergeMode, ElicitationQuestionAnswerWire, ElicitationQuestionWire,
    ElicitationUrlAuthWire, FileDiffChangeKind, HarnessCapabilities, HarnessCatalogEntry,
    HarnessConfigRemoveParams, HarnessConfigRemoveResult, HarnessConfigUpdateParams,
    HarnessReloadEnvParams, HarnessReloadEnvResult, HarnessRuntimeConfigItem, PlanChecklistPayload,
    ReviewTargetWire, TimelineItemKind, TurnIdleWarningPayload, TurnUsagePayload,
};
use tokio::sync::{mpsc, oneshot};

/// 对象安全的装箱异步返回类型（避免额外引入第三方宏依赖）。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 下行 Harness 进程生命周期形态（用于控制面分流空闲保活策略，D4 / D7）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HarnessNativeLifecycle {
    /// 保守默认语义：1 个活跃会话对应 1 个独立受管子进程组（默认空闲 30 分钟卸载）。
    #[default]
    SessionProcess,
    /// 节点级长驻共享服务进程模型（维持最近活跃 8 条热线程 LRU + 单会话 2 小时静默温和卸载）。
    SharedServer,
}

/// 会话初始与运行期选项补丁（涵盖模型、权限模式及作用域受控的扩展会话选项，遵循 Observed/Override 物理隔离）。
#[derive(Clone, Default, Eq, PartialEq)]
pub struct SessionOptionPatch {
    /// 显式选择的初始或目标模型标识（缺省或等于默认项时为 `None`）。
    pub model: Option<String>,
    /// 显式选择的初始或目标受控权限模式（缺省或等于默认项时为 `None`）。
    pub permission_mode: Option<String>,
    /// 经控制面能力与语法白名单放行的会话级扩展选项集合（`scope == "session"`）。
    pub session_options: BTreeMap<String, String>,
}

// 配置值及扩展键均可能包含私有内容。嵌套的部分成功错误也沿用这份摘要。
impl std::fmt::Debug for SessionOptionPatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionOptionPatch")
            .field("has_model", &self.model.is_some())
            .field("has_permission_mode", &self.permission_mode.is_some())
            .field("option_count", &self.session_options.len())
            .finish()
    }
}

impl SessionOptionPatch {
    /// 判断补丁是否全空（零覆写不变量）。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.model.is_none() && self.permission_mode.is_none() && self.session_options.is_empty()
    }
}

/// 建连阶段一次性透传给底层 Harness 的显式初始配置（D2）。
pub type HarnessInitialSessionConfig = SessionOptionPatch;

/// 单轮次提问选项载荷（`effort` 与作用域限为 `turn` 的受控扩展选项）。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TurnPromptOptions {
    /// 可选推理强度档位覆写（不支持该能力的轨道须显式拒绝）。
    pub effort: Option<String>,
    /// 仅当轮有效的受控扩展选项（`scope == "turn"`，不支持或未声明键须显式拒绝）。
    pub turn_options: BTreeMap<String, String>,
}

/// 下发 [`SessionOptionPatch`] 失败时的结构化错误（携带局部步成功已生效切片，防前后端状态漂移）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionConfigApplyError {
    /// 顶层协议错误分类。
    pub category: ContractErrorCategory,
    /// 在多步配置过程中失败前已被底层会话实际接受的切片（例如 ACP `set_mode` 成功而 `set_model` 失败）。
    pub applied_patch: SessionOptionPatch,
}

impl SessionConfigApplyError {
    /// 构造无局部成功切片的配置错误。
    #[must_use]
    pub fn new(category: ContractErrorCategory) -> Self {
        Self {
            category,
            applied_patch: SessionOptionPatch::default(),
        }
    }

    /// 构造携带局部已生效配置切片的错误（供 `SessionActor` 同步状态并广播）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn with_applied_patch(
        category: ContractErrorCategory,
        applied_patch: SessionOptionPatch,
    ) -> Self {
        Self {
            category,
            applied_patch,
        }
    }

    /// 构造 `CapabilityUnsupported` 快捷错误。
    #[must_use]
    pub fn unsupported() -> Self {
        Self::new(ContractErrorCategory::CapabilityUnsupported)
    }
}

impl From<ContractErrorCategory> for SessionConfigApplyError {
    fn from(category: ContractErrorCategory) -> Self {
        Self::new(category)
    }
}

/// 通过 `start_session_with_config` 建立下行会话的结果封装。
pub struct StartedHarnessSession {
    /// 打开的下行受管会话资源集合。
    pub session: OpenedHarnessSession,
    /// 底层驱动是否已在建连阶段消费并落定 `HarnessInitialSessionConfig`（为 `true` 时控制面不再重复调用 `set_session_config`）。
    pub initial_config_applied: bool,
}

/// 受管 Harness 实例连接健康状态摘要。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarnessConnectionHealth {
    /// ACP 握手已完成，可承载会话请求。
    Ready,
    /// 连接已断开或受管子进程组已退出。
    Disconnected,
}

/// 启动或恢复单会话下行 Harness 实例的规格参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessLaunchSpec {
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 规范化后的工作区物理路径。
    pub workspace_path: String,
    /// 可选关联的控制面根会话标识（由 `SessionActor` 填入用于附件归属强校验；外部只读操作填 `None`）。
    pub root_session_id: Option<String>,
}

/// 领域中性的下行权限审批候选项（完整保留 ACP 原始 `optionId` 词法与原始 JSON）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessPermissionOption {
    /// 规范选项标识（供界面展示与匹配；字符串取解引用原串，非字符串取原始 JSON 字面量）。
    pub option_id: String,
    /// ACP 原始 `optionId` 字段的精确 JSON 字面量文本。
    pub option_id_raw_json: String,
    /// 可选展示标签。
    pub label: Option<String>,
    /// 可选选项类型提示。
    pub kind: Option<String>,
    /// 完整原始 `PermissionOption` JSON 文本。
    pub raw_json: String,
}

/// 控制面向下行 Harness 回送的权限审批最终裁决。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HarnessPermissionDecision {
    /// 选中特定候选项，原样回传精确 `option_id_raw_json`。
    Selected {
        /// 原始 `optionId` JSON 字面量文本。
        option_id_raw_json: String,
    },
    /// 会话取消、断开或停机导致的失败关闭取消裁决。
    Cancelled,
}

/// 下行 Harness 发起的反向权限审批请求（附带一次性回复通道）。
#[derive(Debug)]
pub struct HarnessPermissionRequest {
    /// 宿主生成的唯一权限审批标识。
    pub approval_id: String,
    /// 可选来源子 Agent 会话标识（根主会话请求为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 关联工具调用标识。
    pub tool_call_id: String,
    /// 脱敏工具名称或操作摘要（不含未脱敏参数正文）。
    pub tool_name: String,
    /// 原始候选权限选项列表。
    pub options: Vec<HarnessPermissionOption>,
    /// 一次性审批结果回传通道。
    pub responder: oneshot::Sender<HarnessPermissionDecision>,
    /// 驱动将本地裁决提交到下行响应队列时回传 `true`。
    pub response_committed: oneshot::Receiver<bool>,
}

/// 控制面向下行 Harness 回送的结构化提问最终裁决（自定义 `Debug` 隐匿 `custom_note`）。
#[derive(Clone, Eq, PartialEq)]
pub enum HarnessElicitationDecision {
    /// 提交各子题选中项及可选卡片级自由补充说明。
    Submit {
        /// 各子题选中项集合。
        answers: Vec<ElicitationQuestionAnswerWire>,
        /// 可选卡片级自由文本补充说明。
        custom_note: Option<String>,
    },
    /// 用户已在系统浏览器中完成外部 URL 授权流程。
    UrlAuthCompleted,
    /// 用户主动跳过、对端取消、断连或停机触发的失败关闭取消裁决。
    Cancelled,
}

impl std::fmt::Debug for HarnessElicitationDecision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Submit {
                answers,
                custom_note,
            } => f
                .debug_struct("Submit")
                .field("answers", answers)
                .field("custom_note", &custom_note.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::UrlAuthCompleted => f.write_str("UrlAuthCompleted"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// 下行 Harness 发起的 `url` 模式外部认证请求载荷（自定义 `Debug` 隐匿完整原始 URL）。
#[derive(Clone, Eq, PartialEq)]
pub struct HarnessElicitationUrlAuth {
    /// 仅包含脱敏展示字段与状态的线缆载体。
    pub wire: ElicitationUrlAuthWire,
    /// 仅在控制面宿主内存中流转、供本地默认浏览器安全打开的已验证完整外部 URL。
    pub raw_url: String,
}

impl std::fmt::Debug for HarnessElicitationUrlAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessElicitationUrlAuth")
            .field("wire", &self.wire)
            .field("raw_url_bytes", &self.raw_url.len())
            .finish()
    }
}

/// 下行 Harness 发起的结构化提问反向请求（自定义 `Debug` 隐匿题干、选项文本与原始 URL）。
pub struct HarnessElicitationRequest {
    /// 宿主生成的唯一结构化提问标识。
    pub elicitation_id: String,
    /// 可选来源子 Agent 会话标识（根主会话请求为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 归一化后的 `1..N` 子问题列表（`url` 模式下为空向量）。
    pub questions: Vec<ElicitationQuestionWire>,
    /// 是否允许卡片级自定义补充说明。
    pub allow_custom_input: bool,
    /// 可选外部 `url` 模式网页授权载荷（仅驻留宿主内存并携带脱敏展示信息）。
    pub url_auth: Option<HarnessElicitationUrlAuth>,
    /// 一次性提问结果回传通道。
    pub responder: oneshot::Sender<HarnessElicitationDecision>,
    /// 驱动将本地裁决提交到下行响应队列时回传 `true`。
    pub response_committed: oneshot::Receiver<bool>,
}

impl std::fmt::Debug for HarnessElicitationRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessElicitationRequest")
            .field("elicitation_id", &self.elicitation_id)
            .field("subagent_session_id", &self.subagent_session_id)
            .field("questions_len", &self.questions.len())
            .field("allow_custom_input", &self.allow_custom_input)
            .field("has_url_auth", &self.url_auth.is_some())
            .finish_non_exhaustive()
    }
}

/// 下行 Harness 推送的未裁剪单文件 Diff 条目（由控制面统一执行字节预算裁剪与 `df-` 旁路落盘）。
#[derive(Clone, Eq, PartialEq)]
pub struct HarnessFileDiffItem {
    /// 文件相对路径。
    pub path: String,
    /// 文件变更类别。
    pub kind: FileDiffChangeKind,
    /// 若为重命名/搬移时的目标路径。
    pub move_path: Option<String>,
    /// 完整原始 Diff 文本。
    pub diff: String,
}

impl std::fmt::Debug for HarnessFileDiffItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessFileDiffItem")
            .field("path", &"[REDACTED]")
            .field("kind", &self.kind)
            .field("move_path", &self.move_path.as_ref().map(|_| "[REDACTED]"))
            .field("diff_bytes", &self.diff.len())
            .finish()
    }
}

/// 下行 Harness 向控制面 `SessionActor` 回传的领域中性会话事件。
#[derive(Debug)]
pub enum HarnessStreamEvent {
    /// 原生回合已启动，通知控制面记录 `(turn_index, native_turn_id)` 精确边界锚点。
    TurnStarted {
        /// 下行引擎分配的原生回合 ID。
        native_turn_id: String,
    },
    /// 结构化时间线条目增量（按稳定条目键原位合并或新增）。
    Delta {
        /// 非本地执行产生的会话活动，仅供实时观察。
        background: bool,
        display: Option<Box<auriga_protocol::DisplayFacts>>,
        /// 当前代际内用于原位更新定位的稳定条目键。
        item_key: String,
        /// 可选归属子 Agent 会话标识（根主会话增量填 `None`）。
        subagent_session_id: Option<String>,
        /// 原子条目类型。
        kind: TimelineItemKind,
        /// 是否已完成本条目输出。
        is_complete: bool,
        /// 积压窗口内的合并模式（`Append` / `Replace`）。
        merge_mode: DeltaMergeMode,
        /// 可选文本增量片段。
        text_delta: Option<String>,
    },
    /// 可信子 Agent 委派通知或状态更新（仅在携带明确非空 `subagent_session_id` 时产生）。
    SubagentDelegated {
        /// 委派事件唯一标识（同一子会话可被多次独立委派）。
        delegation_id: String,
        /// 派生子 Agent 的逻辑会话标识。
        subagent_session_id: String,
        /// 直接父节点标识（根或上层子会话；由控制面进一步归一化）。
        parent_session_id: String,
        /// 可选父工具调用标识。
        parent_tool_call_id: Option<String>,
        /// 脱敏展示标题或任务摘要。
        title: String,
        /// 子 Agent 当前运行状态。
        status: auriga_protocol::SubagentStatus,
    },
    /// 指定子 Agent 单轮执行结束（仅 fail-close 该子会话下的待决审批，不影响其他树节点）。
    SubagentTurnFinished {
        /// 目标子 Agent 会话标识。
        subagent_session_id: String,
        /// 结束原因描述。
        stop_reason: String,
    },
    /// 下行 Harness 发起的反向权限审批请求。
    PermissionRequested(HarnessPermissionRequest),
    /// 下行 Harness 撤销了一笔仍待决的反向权限请求。
    PermissionCancelled {
        /// 宿主生成的审批标识。
        approval_id: String,
    },
    /// 下行 Harness 发起的多子题结构化提问反向请求。
    ElicitationRequested(HarnessElicitationRequest),
    /// 下行 Harness 撤销了一笔仍待决的结构化提问请求。
    ElicitationCancelled {
        /// 宿主生成的提问标识。
        elicitation_id: String,
    },
    /// 下行 Harness 发起了控制面尚未支持的未知反向请求（驱动已直接回送 JSON-RPC `-32601`）。
    UnsupportedReverseRequest {
        /// 可选来源子 Agent 会话标识。
        subagent_session_id: Option<String>,
        /// 经驱动脱敏与截断后的只读请求方法名。
        method: String,
    },
    /// 下行 Harness 发起了被 Fail-Close 拦截的无效或高风险外部认证 URL 请求。
    BlockedExternalUrlAuth {
        /// 可选来源子 Agent 会话标识。
        subagent_session_id: Option<String>,
        /// 不含原始 URL 的安全拦截原因摘要。
        summary: String,
    },
    /// 结构化文件变更补丁更新（原始条目由控制面统一裁剪预览与 `df-` 只读旁路）。
    FileDiff {
        /// 当前代际内稳定条目键（如 `"t1:turn-diff"` 或 `"t1:diff:item-9"`）。
        item_key: String,
        /// 原生条目 ID（回合聚合固定为 `"turn-diff"`）。
        item_id: String,
        /// 本次推送的原始单文件变更明细。
        files: Vec<HarnessFileDiffItem>,
        /// 该结构化 Diff 是否已定稿完整。
        is_complete: bool,
    },
    /// Token 与 Prompt Cache 遥测用量更新。
    TurnUsage {
        /// 结构化 Token 用量与上下文窗口快照。
        usage: TurnUsagePayload,
    },
    /// 单向只读任务规划清单更新（同一回合内按稳定 `item_key` 原位覆盖）。
    PlanChecklist {
        /// 可选归属子 Agent 会话标识（根主会话更新填 `None`）。
        subagent_session_id: Option<String>,
        /// 任务规划清单结构化快照。
        payload: PlanChecklistPayload,
    },
    /// 活跃回合长时间静默无新输出时的内存态软提示（D8，不写入持久化快照）。
    TurnIdleWarning {
        /// 静默提醒载荷。
        warning: TurnIdleWarningPayload,
    },
    /// 活跃回合静默软提示已消退（收到新输出或挂起等待用户裁决）。
    TurnIdleWarningCleared,
    /// 当前轮次运行正常或取消结束。
    TurnFinished {
        /// 结束原因描述（如 `"end_turn"` / `"cancelled"`）。
        stop_reason: String,
    },
    /// 下行传输、协议或执行发生脱敏错误。
    Failed {
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含提示词正文、路径或秘文的公开错误描述。
        message: String,
    },
}

/// 单个已建立的下行受管会话句柄。
pub trait HarnessSessionHandle: Send + Sync {
    /// 本次接收输入的句柄自身限制。只用于派发，不能据此更新已发布的会话能力。
    fn dispatch_capabilities(&self) -> Option<HarnessCapabilities> {
        None
    }

    /// 只在完整目标仍属于本次活跃绑定时返回证据。缺失时保留既有摘要。
    fn current_binding_capabilities(
        &self,
        _spec: HarnessLaunchSpec,
        _native: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        None
    }

    /// 向当前下行会话投递用户输入提示词及已转正附件 `Blob` 标识列表并启动一轮执行。
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 带可选推理强度 `effort` 投递用户输入提示词（不支持 `effort` 的句柄在收到 `Some(_)` 时必须显式返回 `CapabilityUnsupported` 而不静默丢弃）。
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if effort.is_some() {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.prompt(text, attachment_blob_ids)
    }

    /// 向已绑定原生会话提交新一轮提示词及完整单轮选项（`effort` 与 `turn_options`）。
    ///
    /// 若 `turn_options` 非空且具体句柄未显式消费处理，默认明确返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 严禁静默丢弃扩展选项。
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if !options.turn_options.is_empty() {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.prompt_with_effort(text, attachment_blob_ids, options.effort.as_deref())
    }

    /// 实时查询当前活跃会话句柄底层通信通道与受管主进程树是否健康可用。
    ///
    /// 由真实 `AcpHarnessSessionHandle` / `CodexHarnessSessionHandle` 覆写直查传输存活态；
    /// 测试占位桩保守默认返回 [`HarnessConnectionHealth::Ready`]。
    /// 只在当前绑定不再接受模型配置时丢弃历史维持项，旧端保留原规则。
    fn accepts_retained_model(&self) -> Option<bool> {
        Some(true)
    }
    fn delivered_initial_config(&self) -> Option<SessionOptionPatch> {
        None
    }
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    fn reported_health(&self) -> Option<HarnessConnectionHealth> {
        None
    }
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    fn connection_health(&self) -> HarnessConnectionHealth {
        HarnessConnectionHealth::Ready
    }

    /// 向当前正在运行的活跃原生回合注入实时插话纠偏（`turn/steer`），返回被接受的原生回合 ID。
    fn steer<'a>(
        &'a self,
        _text: &'a str,
        _attachment_blob_ids: &'a [String],
        _expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 在活跃连接上执行会话历史回退（`thread/revert`，绝不修改本地工作区文件）。
    fn revert_thread<'a>(
        &'a self,
        _before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 在活跃连接上启动原生内联代码审查回合（`review/start`）。
    fn start_review(
        &self,
        _target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 运行期动态更新当前活跃会话的模型或受控执行权限模式。
    /// 更新已绑定原生会话的模型、权限模式或可扩展会话选项（默认返回不支持；支持多步降级同步返回已生效切片）。
    fn set_session_config<'a>(
        &'a self,
        _patch: &'a SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), SessionConfigApplyError>> {
        Box::pin(async { Err(SessionConfigApplyError::unsupported()) })
    }

    /// 声明运行期 `set_session_config` 写入的覆写是否仅驻留于当前会话句柄内存、
    /// 需在会话经历空闲卸载或共享守护重启后 `resume_session` 时仅重放用户显式修改过的维度。
    ///
    /// 默认返回 `false`（如标准 ACP 由底层会话持久落定，下次 `resume` 认原生回传绝不二次覆写回环）；
    /// 无独立持久化配置 RPC、仅靠后续 `turn/start` 透传回合级覆写的驱动（如 Codex App Server）返回 `true`。
    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        false
    }

    /// 建连时已消费的显式配置是否仅驻留句柄。原生已持久化的创建参数不重放。
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        false
    }

    /// 请求取消当前下行会话正在进行的执行。
    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 确定性关闭底层连接并回收受管进程组。
    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;
}

/// 打开或恢复下行会话后返回给 `SessionActor` 的资源集合。
pub struct OpenedHarnessSession {
    /// 下行 Harness 分配或确认的原生会话标识。
    pub native_session_id: Option<String>,
    /// 受管会话控制句柄。
    pub handle: Arc<dyn HarnessSessionHandle>,
    /// 下行流式更新事件接收端。
    pub events: mpsc::Receiver<HarnessStreamEvent>,
    /// 本次连接实际发现的能力。动态权限请求必须由此快照确认，缺失时仅静态声明可兜底。
    pub session_capabilities: Option<HarnessCapabilities>,
    /// 对端在新建或恢复响应中汇报的初始模型（仅供展示，不自动下发 `set_session_config`）。
    pub initial_model: Option<String>,
    /// 对端在新建或恢复响应中汇报的初始权限模式（仅供展示，不自动下发 `set_session_config`）。
    pub initial_permission_mode: Option<String>,
    /// 对端在新建或恢复响应中汇报的初始只读扩展选项快照（仅供展示，不自动下发 `set_session_config`）。
    pub initial_session_options: BTreeMap<String, String>,
}

/// 领域中性的外部原生会话摘要条目（来自标准 ACP `session/list`）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionEntry {
    /// 原生会话标识。
    pub native_session_id: String,
    /// 工作区物理路径。
    pub workspace_path: String,
    /// 可选原生标题。
    pub title: Option<String>,
    /// 可选更新时间字符串。
    pub updated_at: Option<String>,
}

/// 领域中性的外部原生会话分页结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionPage {
    /// 会话摘要列表。
    pub sessions: Vec<ExternalSessionEntry>,
    /// 下一页游标。
    pub next_cursor: Option<String>,
}

/// 领域中性的外部原生会话只读预览条目（来自 `session/load`）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalPreviewEntry {
    /// 条目原子类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本。
    pub text: String,
    /// 是否已完成。
    pub is_complete: bool,
    /// 可选子会话标识。
    pub subagent_session_id: Option<String>,
}

/// 领域中性的外部原生会话只读预览结果（含体积预算截断标记）。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExternalPreviewResult {
    /// 经单条截断与单帧总量预算裁剪后的预览条目列表。
    pub items: Vec<ExternalPreviewEntry>,
    /// 是否因单条文本截断、最大条数上限或单帧总字节预算上限发生了内容截断。
    pub truncated: bool,
}

/// 单条外部原生会话预览文本的最大 UTF-8 字节数（4 KiB）。
pub const MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES: usize = 4 * 1024;

/// 外部原生会话预览条目 JSON 数组的最大总字节预算（160 KiB，远低于 256 KiB 控制帧硬上限）。
pub const MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES: usize = 160 * 1024;

/// 外部原生会话单次预览最多保留的条目数量上限（须高于短消息回归基准 270 条）。
pub const MAX_EXTERNAL_PREVIEW_ITEMS: usize = 512;

/// 预览文本单条超长截断时追加的提示后缀。
const TRUNCATED_PREVIEW_TEXT_SUFFIX: &str = "…[已截断]";

/// 零堆分配的 JSON 线缆字节计数器，避免 ASCII 控制字符等转义膨胀导致估算失真。
struct JsonByteCounter(usize);

impl std::io::Write for JsonByteCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 按 UTF-8 字符边界原地截断单条预览文本并附加截断后缀；发生截断时返回 `true`。
pub fn truncate_preview_text_utf8(text: &mut String, max_bytes: usize) -> bool {
    if text.len() <= max_bytes {
        return false;
    }
    let suffix_len = TRUNCATED_PREVIEW_TEXT_SUFFIX.len();
    if max_bytes <= suffix_len {
        text.clear();
        return true;
    }
    let mut limit = max_bytes - suffix_len;
    while limit > 0 && !text.is_char_boundary(limit) {
        limit -= 1;
    }
    text.truncate(limit);
    text.push_str(TRUNCATED_PREVIEW_TEXT_SUFFIX);
    true
}

/// 外部原生会话只读预览的流式与控制面共享有界收集器。
///
/// 统一约束单条文本长度、最大条目数与精确 JSON 序列化总字节预算，防止击穿
/// `MAX_CONTROL_FRAME_BYTES`（256 KiB）控制帧硬上限。
#[derive(Debug)]
pub struct ExternalPreviewBudget {
    max_item_text_bytes: usize,
    max_json_bytes: usize,
    max_items: usize,
    used_json_bytes: usize,
    items: Vec<ExternalPreviewEntry>,
    truncated: bool,
    budget_exhausted: bool,
}

impl Default for ExternalPreviewBudget {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalPreviewBudget {
    /// 使用默认生产预算（单条 4 KiB、总 JSON 160 KiB、最多 512 条）构造收集器。
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(
            MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES,
            MAX_EXTERNAL_PREVIEW_ITEMS,
        )
    }

    /// 使用自定义预算上限构造收集器（主要用于测试及预留开销扣减场景）。
    #[must_use]
    pub fn with_limits(
        max_item_text_bytes: usize,
        max_json_bytes: usize,
        max_items: usize,
    ) -> Self {
        Self {
            max_item_text_bytes,
            max_json_bytes,
            max_items,
            // 预留 JSON 数组外层 `[]` 的 2 字节。
            used_json_bytes: 2,
            items: Vec::new(),
            truncated: false,
            budget_exhausted: false,
        }
    }

    /// 尝试按预算追加一条预览条目。
    ///
    /// 若单条文本超长会先按 UTF-8 边界截断并置位 `truncated`；若条数或精确 JSON 字节数
    /// 触顶，则拒绝追加并置位 `budget_exhausted` 与 `truncated`（返回 `false`）。
    pub fn push(&mut self, mut entry: ExternalPreviewEntry) -> bool {
        if self.budget_exhausted {
            self.truncated = true;
            return false;
        }
        let text_cut = truncate_preview_text_utf8(&mut entry.text, self.max_item_text_bytes);
        let wire_item = auriga_protocol::ExternalPreviewItem {
            kind: entry.kind,
            text: entry.text,
            is_complete: entry.is_complete,
            subagent_session_id: entry.subagent_session_id,
        };
        let mut counter = JsonByteCounter(0);
        if serde_json::to_writer(&mut counter, &wire_item).is_err() {
            self.budget_exhausted = true;
            self.truncated = true;
            return false;
        }
        let comma_bytes = usize::from(!self.items.is_empty());
        let delta_bytes = counter.0.saturating_add(comma_bytes);
        if self.items.len() >= self.max_items
            || self.used_json_bytes.saturating_add(delta_bytes) > self.max_json_bytes
        {
            self.budget_exhausted = true;
            self.truncated = true;
            return false;
        }
        self.used_json_bytes = self.used_json_bytes.saturating_add(delta_bytes);
        if text_cut {
            self.truncated = true;
        }
        self.items.push(ExternalPreviewEntry {
            kind: wire_item.kind,
            text: wire_item.text,
            is_complete: wire_item.is_complete,
            subagent_session_id: wire_item.subagent_session_id,
        });
        true
    }

    /// 若总体积/条数预算已耗尽且确认截断，调用方可据此跳过后续条目的解析以节省开销。
    #[must_use]
    pub const fn should_drop_remaining(&self) -> bool {
        self.budget_exhausted && self.truncated
    }

    /// 当前是否已发生任何单条或整批截断。
    #[must_use]
    #[cfg(test)]
    pub const fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// 结束收集并返回最终 [`ExternalPreviewResult`]。
    #[must_use]
    pub fn finish(self) -> ExternalPreviewResult {
        ExternalPreviewResult {
            items: self.items,
            truncated: self.truncated,
        }
    }

    /// 在控制面出口按扣减额外响应字段开销后的默认预算执行兜底裁剪，并保留既有 `truncated` 标记。
    #[must_use]
    pub fn enforce(
        raw: ExternalPreviewResult,
        reserved_overhead_bytes: usize,
    ) -> ExternalPreviewResult {
        let mut budget = Self::with_limits(
            MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES.saturating_sub(reserved_overhead_bytes),
            MAX_EXTERNAL_PREVIEW_ITEMS,
        );
        for item in raw.items {
            if !budget.push(item) && budget.should_drop_remaining() {
                break;
            }
        }
        let mut out = budget.finish();
        out.truncated |= raw.truncated;
        out
    }

    /// 为指定 `native_session_id` 计算序列化开销后在控制面出口执行兜底预算裁剪。
    #[must_use]
    pub fn enforce_for_session_preview(
        raw: ExternalPreviewResult,
        native_session_id: &str,
    ) -> ExternalPreviewResult {
        let mut counter = JsonByteCounter(0);
        let overhead = if serde_json::to_writer(&mut counter, native_session_id).is_ok() {
            counter.0
        } else {
            native_session_id.len().saturating_add(2)
        };
        Self::enforce(raw, overhead)
    }
}

/// `session_create` 阶段零子进程 Harness 可用性前置校验的细粒度错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarnessAvailabilityError {
    /// 目标 Harness 已在本地运行配置中被管理员禁用。
    Disabled,
    /// 目标 Harness 尚未完成安装或配置就绪检查。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    NotReady,
    /// 目标 Harness 不受支持或当前驱动轨道不可用。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    Unsupported,
    /// 目标 Harness 或宿主运行态当前不可用。
    Unavailable,
}

impl HarnessAvailabilityError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::Disabled | Self::Unsupported => ContractErrorCategory::CapabilityUnsupported,
            Self::NotReady | Self::Unavailable => ContractErrorCategory::InternalUnavailable,
        }
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::Disabled => "目标 Harness 未启用，请在设置中启用后重试",
            Self::NotReady => "目标 Harness 未就绪，请检查本地安装与配置状态",
            Self::Unsupported => "目标 Harness 不受支持或当前驱动轨道不可用",
            Self::Unavailable => "目标 Harness 当前不可用，请检查宿主运行状态",
        }
    }
}

/// 权限枚举的权威来源，与线协议上的能力展示字段分离。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionModeSource {
    /// 端口自身的声明已完整，允许打开结果省略快照。
    Static,
    /// 需等本次连接发现，暂不对照枚举或默认项。
    Pending,
    /// 当前范围已可前置校验（含空枚举），下发前仍必须由本次连接复核。
    Confirmed,
}

/// 创建或冷态配置时的只读快照，工作区未知时不得沿用其他工作区的结论。
pub struct SessionCapabilities {
    /// 当前范围内可用的能力声明。
    pub capabilities: HarnessCapabilities,
    /// 权限模式的校验依据。
    pub permission_source: PermissionModeSource,
}

/// 此次原生恢复的失败证据。仅方法已耗尽时允许提示用户新建。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryError {
    /// 当前连接没有可用的原生恢复方法。
    MethodsUnavailable,
    /// 其他故障或只有错误类别，不能推断为永久失效。
    Failed(ContractErrorCategory),
}

impl RecoveryError {
    /// 兼容只消费错误类别的调用方。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::MethodsUnavailable => ContractErrorCategory::CapabilityUnsupported,
            Self::Failed(category) => category,
        }
    }
}

impl From<ContractErrorCategory> for RecoveryError {
    fn from(category: ContractErrorCategory) -> Self {
        Self::Failed(category)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeDeletion {
    Deleted,
    Archived,
    NotDeleted,
}

/// 允许用户显式请求时确认的冷态操作。
#[derive(Clone, Copy)]
pub enum ColdOperation {
    Fork,
    Review,
    Effort,
}

/// 在源会话执行体上核对本次分叉拒绝的归属。只可使用一次。
pub type ForkDenialCheck = Box<dyn FnOnce(HarnessLaunchSpec, Option<&str>) -> bool + Send>;

/// 控制面向下行 ACP 驱动发起调度的依赖反转端口。
pub trait HarnessPort: Send + Sync {
    /// 分叉由后端端口执行。直接管理绑定的端口沿用源目标证据，工厂适配器还须核验活跃租约。
    fn active_fork_capabilities(
        &self,
        spec: HarnessLaunchSpec,
        id: Option<&str>,
        _handle: &dyn HarnessSessionHandle,
    ) -> Option<HarnessCapabilities> {
        self.capabilities_for_binding(spec, id)
    }

    /// 仅查询当前源绑定的有效能力，不能拉起驱动。
    fn capabilities_for_binding(
        &self,
        _spec: HarnessLaunchSpec,
        _id: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        None
    }

    /// None 沿用已有驱动的建连确认流程。
    fn confirm_operation(
        &self,
        _spec: HarnessLaunchSpec,
        _id: Option<String>,
        _operation: ColdOperation,
    ) -> BoxFuture<'_, Result<Option<bool>, ContractErrorCategory>> {
        Box::pin(async { Ok(None) })
    }
    /// 在 `session_create` 阶段执行零子进程的目标 Harness 可用性前置校验。
    fn check_session_create_availability<'a>(
        &'a self,
        _harness_id: &'a str,
    ) -> BoxFuture<'a, Result<(), HarnessAvailabilityError>> {
        Box::pin(async { Ok(()) })
    }

    /// 查询目标 Harness 在当前节点上的进程生命周期形态（保守默认 [`HarnessNativeLifecycle::SessionProcess`]）。
    fn native_lifecycle(&self, _harness_id: &str) -> BoxFuture<'_, HarnessNativeLifecycle> {
        Box::pin(async { HarnessNativeLifecycle::SessionProcess })
    }

    /// 在目标工作区拉起并新建一个下行 ACP 会话。
    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 在目标工作区拉起并新建下行会话，并按需在建连阶段一次性透传显式初始配置（D2）。
    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        _initial_config: HarnessInitialSessionConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            let session = self.start_session(spec).await?;
            Ok(StartedHarnessSession {
                session,
                initial_config_applied: false,
            })
        })
    }

    /// 在目标工作区拉起并按既有 `native_session_id` 恢复一个下行会话。
    /// 默认返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    fn resume_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 保留恢复方法是否已耗尽的证据。旧实现只返回类别，不能据此判定上下文已失效。
    fn resume_session_detailed(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, RecoveryError>> {
        Box::pin(async move {
            self.resume_session(spec, native_session_id)
                .await
                .map_err(RecoveryError::Failed)
        })
    }

    /// 通过短生命周期只读连接枚举指定工作区下的外部原生会话（不落库，返回后立即回收进程）。
    fn list_external_sessions(
        &self,
        _spec: HarnessLaunchSpec,
        _cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 通过短生命周期只读连接加载并预览指定外部原生会话内容（不落库，返回后立即回收进程）。
    fn preview_external_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 尽力请求下行 Harness 删除指定原生会话。默认返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    /// `Ok(true)` 表示原生删除成功。仅归档或对端报告未删除时返回 `Ok(false)`。
    fn delete_native_detailed(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<NativeDeletion, ContractErrorCategory>> {
        Box::pin(async move {
            Ok(if self.delete_native_session(spec, id).await? {
                NativeDeletion::Deleted
            } else {
                NativeDeletion::NotDeleted
            })
        })
    }
    fn delete_native_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 列出本机节点内置 Harness 配置与能力状态。
    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 列出本机可按需添加的 Harness 目录条目。
    fn list_harness_catalog(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessCatalogEntry>, ContractErrorCategory>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// 更新指定 Harness 本地配置（启用开关与自定义原生路径）。
    fn update_harness_config(
        &self,
        _params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 按需移除本地声明式 Harness 集成项。
    fn remove_harness_config(
        &self,
        _params: HarnessConfigRemoveParams,
    ) -> BoxFuture<'_, Result<HarnessConfigRemoveResult, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 显式重载本机登录环境并平滑换代受影响驱动（D9）。
    fn reload_env(
        &self,
        _params: HarnessReloadEnvParams,
    ) -> BoxFuture<'_, Result<HarnessReloadEnvResult, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 异步查询指定 Harness 协议轨道与原生高阶能力声明清单。
    fn capabilities(&self, _harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        Box::pin(async { HarnessCapabilities::default() })
    }

    /// 零探测读取创建期快照。工作区为规范路径，新工作树尚待分配时为 `None`。
    /// 既有静态端口沿用自身的能力声明，建连才能发现权限的驱动应显式覆写。
    fn session_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        _workspace: Option<&'a str>,
    ) -> BoxFuture<'a, SessionCapabilities> {
        Box::pin(async move {
            SessionCapabilities {
                capabilities: self.capabilities(harness_id).await,
                permission_source: PermissionModeSource::Static,
            }
        })
    }

    /// 通过短连接请求从指定原生线程派生独立新原生线程（返回新 `native_session_id`）。
    fn fork_from_workspace(
        &self,
        _source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        self.fork_thread(target, id)
    }
    /// 直接管理单一源目标的端口保留目标核验，工厂适配器核验从确认起持有的源记录。
    fn fork_with_denial_check<'a>(
        &'a self,
        source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
        check: &'a mut Option<ForkDenialCheck>,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        let source = HarnessLaunchSpec {
            workspace_path: source_workspace.clone(),
            ..target.clone()
        };
        let native = id.clone();
        *check = Some(Box::new(move |spec, current| {
            spec == source && current == Some(native.as_str())
        }));
        self.fork_from_workspace(source_workspace, target, id)
    }
    fn fork_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _source_native_session_id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 通过短连接在冷会话状态下执行 `thread/revert`（绝不修改本地工作区文件）。
    fn revert_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ConversationPort;

    impl HarnessPort for ConversationPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            panic!("optional operations must not start a session");
        }
    }

    #[tokio::test]
    async fn optional_session_operations_are_rejected_by_minimal_port() {
        let port: &dyn HarnessPort = &ConversationPort;
        let spec = HarnessLaunchSpec {
            harness_id: "minimal".to_owned(),
            workspace_path: std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            root_session_id: Some("root-session".to_owned()),
        };
        let native_id = "native-session".to_owned();
        let unsupported = ContractErrorCategory::CapabilityUnsupported;

        assert_eq!(
            port.capabilities(&spec.harness_id).await,
            HarnessCapabilities::default()
        );
        assert_eq!(
            port.resume_session(spec.clone(), native_id.clone())
                .await
                .err(),
            Some(unsupported)
        );
        assert_eq!(
            port.list_external_sessions(spec.clone(), Some("next-page".to_owned()))
                .await,
            Err(unsupported)
        );
        assert_eq!(
            port.preview_external_session(spec.clone(), native_id.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            port.delete_native_session(spec.clone(), native_id.clone())
                .await,
            Err(unsupported)
        );
        assert_eq!(
            port.fork_thread(spec.clone(), native_id.clone()).await,
            Err(unsupported)
        );
        assert_eq!(
            port.revert_thread(spec, native_id, "native-turn".to_owned())
                .await,
            Err(unsupported)
        );
    }
}
