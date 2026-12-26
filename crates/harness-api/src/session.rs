//! 会话与原生交互。答复送达和提交确认是两个独立的结果。
use crate::{
    BoxFuture,
    model::{
        DeltaMergeMode, DriverError, ElicitationQuestion, ElicitationQuestionAnswer,
        ElicitationUrlAuth, FileDiffChangeKind, HarnessCapabilities, PlanChecklistPayload,
        ReviewTarget, SubagentStatus, TimelineItemKind, TurnIdleWarningPayload, TurnUsagePayload,
    },
    mpsc, oneshot,
};
use std::{collections::BTreeMap, sync::Arc};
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
#[derive(Clone, Default, Eq, PartialEq)]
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
    pub category: DriverError,
    /// 在多步配置过程中失败前已被底层会话实际接受的切片（例如 ACP `set_mode` 成功而 `set_model` 失败）。
    /// 每个键值须与本次实发内容完全一致。越界时受检入口整份拒收并返回
    /// `InternalUnavailable` 和空切片。空切片不保证原生操作未执行。
    pub applied_patch: SessionOptionPatch,
}

impl SessionConfigApplyError {
    /// 构造无局部成功切片的配置错误。
    #[must_use]
    pub fn new(category: DriverError) -> Self {
        Self {
            category,
            applied_patch: SessionOptionPatch::default(),
        }
    }

    /// 构造携带局部已生效配置切片的错误（供 `SessionActor` 同步状态并广播）。
    #[must_use]
    pub const fn with_applied_patch(
        category: DriverError,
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
        Self::new(DriverError::CapabilityUnsupported)
    }
}

impl From<DriverError> for SessionConfigApplyError {
    fn from(category: DriverError) -> Self {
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
#[derive(Clone, Eq, PartialEq)]
pub struct HarnessLaunchSpec {
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 规范化后的工作区物理路径。
    pub workspace_path: String,
    /// 可选关联的控制面根会话标识（由 `SessionActor` 填入用于附件归属强校验；外部只读操作填 `None`）。
    pub root_session_id: Option<String>,
}

/// 领域中性的下行权限审批候选项（完整保留 ACP 原始 `optionId` 词法与原始 JSON）。
#[derive(Clone, Eq, PartialEq)]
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
#[derive(Clone, Eq, PartialEq)]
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
        answers: Vec<ElicitationQuestionAnswer>,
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
    pub wire: ElicitationUrlAuth,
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
    pub questions: Vec<ElicitationQuestion>,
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
        display: Option<Box<crate::DisplayFacts>>,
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
        status: SubagentStatus,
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
        category: DriverError,
        /// 不含提示词正文、路径或秘文的公开错误描述。
        message: String,
    },
}

/// 单个已建立的下行受管会话句柄。
pub trait HarnessSessionHandle: Send + Sync {
    /// 返回当前绑定的能力。打开结果中的快照只反映打开当时。
    fn effective_capabilities(&self) -> Option<HarnessCapabilities> {
        None
    }

    /// 仅当本句柄仍持有指定目标的当前绑定时返回该绑定的能力。
    /// 未提供此证据的驱动保持默认值，调用方不得以冷态快照替代。
    fn current_binding_capabilities(
        &self,
        _spec: &crate::HarnessLaunchSpec,
        _native: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        None
    }

    /// 当前绑定完成握手后的只读观测，仅用于未包含在旧快照中的协商项。
    fn observed_capability(&self, _capability: crate::Capability) -> crate::CapabilityObservation {
        crate::CapabilityObservation::Unknown
    }
    /// 旧驱动维持原有恢复约定，协商型驱动可延后确认。
    fn accepts_retained_model(&self) -> Option<bool> {
        Some(true)
    }
    /// 注册表归一化后实际交付的创建补丁。旧调用方沿用原补丁。
    fn delivered_initial_config(&self) -> Option<SessionOptionPatch> {
        None
    }
    /// 仅显式支持时提供结构化轮次入口，缺失时不得拼接为文本。
    fn structured(&self) -> Option<&dyn crate::StructuredSession> {
        None
    }
    /// 缺省未报告。不得据此重启、关闭或推断健康。
    fn reported_health(&self) -> Option<HarnessConnectionHealth> {
        None
    }
    /// 向当前下行会话投递用户输入提示词及已转正附件 `Blob` 标识列表并启动一轮执行。
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), DriverError>>;

    /// 带可选推理强度 `effort` 投递用户输入提示词（不支持 `effort` 的句柄在收到 `Some(_)` 时必须显式返回 `CapabilityUnsupported` 而不静默丢弃）。
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        if effort.is_some() {
            return Box::pin(async { Err(DriverError::CapabilityUnsupported) });
        }
        self.prompt(text, attachment_blob_ids)
    }

    /// 向已绑定原生会话提交新一轮提示词及完整单轮选项（`effort` 与 `turn_options`）。
    ///
    /// 若 `turn_options` 非空且具体句柄未显式消费处理，默认明确返回 [`DriverError::CapabilityUnsupported`]，
    /// 严禁静默丢弃扩展选项。
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        if !options.turn_options.is_empty() {
            return Box::pin(async { Err(DriverError::CapabilityUnsupported) });
        }
        self.prompt_with_effort(text, attachment_blob_ids, options.effort.as_deref())
    }

    /// 实时查询当前活跃会话句柄底层通信通道与受管主进程树是否健康可用。
    ///
    /// 由真实 `AcpHarnessSessionHandle` / `CodexHarnessSessionHandle` 覆写直查传输存活态；
    /// 测试占位桩保守默认返回 [`HarnessConnectionHealth::Ready`]。
    fn connection_health(&self) -> HarnessConnectionHealth {
        HarnessConnectionHealth::Ready
    }

    /// 向当前正在运行的活跃原生回合注入实时插话纠偏（`turn/steer`），返回被接受的原生回合 ID。
    fn steer<'a>(
        &'a self,
        _text: &'a str,
        _attachment_blob_ids: &'a [String],
        _expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 在活跃连接上执行会话历史回退（`thread/revert`，绝不修改本地工作区文件）。
    fn revert_thread<'a>(
        &'a self,
        _before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }

    /// 在活跃连接上启动原生内联代码审查回合（`review/start`）。
    fn start_review(&self, _target: ReviewTarget) -> BoxFuture<'_, Result<String, DriverError>> {
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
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
        self.requires_runtime_config_reapply_on_resume()
    }

    /// 请求取消当前下行会话正在进行的执行。
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>>;

    /// 独占会话关闭连接并回收进程组，共享会话仅解绑自身路由。整体停机归运行库。
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>>;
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

impl std::fmt::Debug for HarnessPermissionOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HarnessPermissionOption([REDACTED])")
    }
}
impl std::fmt::Debug for HarnessPermissionDecision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Selected { .. } => "Selected([REDACTED])",
            Self::Cancelled => "Cancelled",
        })
    }
}
impl std::fmt::Debug for HarnessStreamEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HarnessStreamEvent")
            .field(&std::mem::discriminant(self))
            .finish()
    }
}

crate::redacted_debug!(
    SessionOptionPatch,
    TurnPromptOptions,
    HarnessLaunchSpec,
    HarnessPermissionRequest
);
