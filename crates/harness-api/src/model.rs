//! 驱动声明与运行数据，不涉及客户端序列化或网络帧。
use crate::DriverTrack;
use std::fmt;
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Range,
    Redirect,
    Type,
    NotEmpty,
    Identity,
    Permission,
    Restore,
    Query,
    Unsupported,
    Occupied,
    Missing,
    Exists,
    Budget,
    Io,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Validate,
    Create,
    Write,
    Flush,
    Verify,
    Enumerate,
    Remove,
    Restore,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    Created,
    Possible,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationFailure {
    pub kind: Kind,
    pub stage: Stage,
    pub code: Option<i32>,
    pub effect: Effect,
    pub rollback: Option<Kind>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchFault {
    ScopeClosed,
    RecoveryPending,
    SupervisorUnavailable,
    SpawnFailed { code: Option<i32> },
    Directory(OperationFailure),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaMergeMode {
    /// 文本增量（消息正文、思考片段）按顺序拼接，绝不覆盖丢字。
    Append,
    /// 工具调用进度或运行状态快照以最新状态原位覆盖旧载荷。
    Replace,
    /// 未知未来合并语义（前向兼容兜底）。
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriverError {
    Launch(LaunchFault),
    Staging(OperationFailure),
    /// 原生协议版本不兼容。
    ProtocolIncompatible,
    /// 调用方未获授权。
    Unauthorized,
    /// 请求参数违反闭合结构契约（含同幂等键不同参数冲突）。
    InvalidRequest,
    /// 对端 Harness 按标准 ACP 表达不支持该能力。
    CapabilityUnsupported,
    /// 驱动或底层资源不可用。
    InternalUnavailable,
    /// 官方 Harness 凭证未登录或返回 401 未认证。
    HarnessAuthRequired,
    /// 官方 Harness 触发 403 / 服务条款（ToS）或账号限制。
    HarnessTosRestricted,
    /// 官方 Harness 触发 429 / 配额或速率耗尽。
    HarnessQuotaExhausted,
    /// 未知错误分类（前向兼容兜底）。
    Unknown,
}

#[derive(Clone, Default, Eq, PartialEq)]
pub struct HarnessPermissionMode {
    /// 权限模式稳定标识（如 `read-only`、`workspace-write`、`danger-full-access`）。
    pub id: String,
    /// 面向界面展示的简明模式名称。
    pub label: String,
    /// 可选模式说明文本。
    pub description: Option<String>,
    /// 是否属于免确认/高危放行权限模式（界面据此高亮警示）。
    pub dangerous: bool,
}

#[derive(Clone, Default, Eq, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "各项协议能力独立协商，互不蕴含"
)]
pub struct HarnessCapabilities {
    /// 当前或目标会话实际使用的驱动协议轨道。
    pub driver_track: DriverTrack,
    /// 是否支持在提问时显式传递推理强度档位 `effort`。
    pub supports_effort: bool,
    /// 声明支持的 `effort` 取值清单。
    pub supported_efforts: Vec<String>,
    /// 是否支持在活跃回合执行中注入 `session_steer` 插话纠偏。
    pub supports_steer: bool,
    /// 是否支持从既有原生线程派生独立子分支会话 `session_fork`。
    pub supports_fork: bool,
    /// 是否支持回退到指定历史轮次 `session_revert`。
    pub supports_revert: bool,
    /// 是否支持内联原生代码审查 `session_review`。
    pub supports_review: bool,
    /// 是否支持原生结构化文件变更 `FileDiff` 增量。
    pub supports_structured_diff: bool,
    /// 是否支持 Token 与 Prompt Cache 遥测 `TurnUsage` 增量。
    pub supports_usage_telemetry: bool,
    /// 当前驱动声明支持的候选模型名称清单（向后兼容旧版样本默认空列表）。
    pub models: Vec<String>,
    /// 当前驱动建议的默认模型标识（向后兼容旧版样本默认为 `None`）。
    pub default_model: Option<String>,
    /// 当前驱动权威上报的候选权限模式列表（空列表表示该驱动不支持运行时切换权限模式）。
    pub permission_modes: Vec<HarnessPermissionMode>,
    /// 当前驱动建议的默认权限模式标识（向后兼容旧版样本默认为 `None`）。
    pub default_permission_mode: Option<String>,
    /// 是否支持运行时结构化交互审批（如工具执行放行或拒绝）。
    pub supports_interactive_approval: bool,
    /// 是否支持下行发起反向结构化表单或网页授权询问（`elicitation` / 提问卡）。
    pub supports_elicitation: bool,
    /// 是否支持跨卸载或重启后复用原生会话恢复执行（`resume` / `load`）。
    pub supports_native_resume: bool,
    /// 是否支持同工作区外部原生会话目录只读列举。
    pub supports_external_sessions: bool,
    /// 是否支持外部原生会话时间线只读预览。
    pub supports_external_preview: bool,
    /// 是否支持向驱动下发视觉图像附件载荷。
    pub supports_image_attachments: bool,
    /// 当前驱动声明的可扩展会话或轮次选项描述列表（不含一等核心维度，向后兼容默认空列表）。
    pub option_descriptors: Vec<SessionOptionDescriptor>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionOptionScope {
    /// 会话级持久选项（随 `session_create` / `session_config_update` 设置并跨轮保持）。
    Session,
    /// 单轮次临时选项（仅随 `session_prompt` / `external_session_prompt` 当轮下发）。
    Turn,
    /// 未知未来作用域（前向兼容安全兜底，控制面拒收写入）。
    Unknown,
}

#[derive(Clone, Eq, PartialEq)]
pub struct SessionOptionChoice {
    /// 选项取值标识。
    pub value: String,
    /// 面向界面的显示名称。
    pub label: String,
    /// 可选详细说明。
    pub description: Option<String>,
}

#[derive(Clone, Eq, PartialEq)]
pub struct SessionOptionDescriptor {
    /// 选项稳定键名（禁止与核心一等保留键冲突）。
    pub key: String,
    /// 面向界面的可读名称。
    pub label: String,
    /// 该选项生效作用域（`session` 或 `turn`）。
    pub scope: SessionOptionScope,
    /// 可选补充说明文本。
    pub description: Option<String>,
    /// 允许的候选项列表；空列表表示接受受控非空自由文本。
    pub choices: Vec<SessionOptionChoice>,
    /// 驱动声明的默认值（创建入参相等时控制面归一省略，保持零隐式覆写）。
    pub default_value: Option<String>,
}

#[derive(Clone, Eq, PartialEq)]
pub enum ReviewTarget {
    /// 审查当前工作树未提交改动（暂存、未暂存与未跟踪文件）。
    UncommittedChanges,
    /// 审查当前分支相对基准分支的改动。
    BaseBranch {
        /// 基准分支名称。
        branch: String,
    },
    /// 审查指定提交引入的改动。
    Commit {
        /// 提交哈希。
        sha: String,
        /// 可选展示标题。
        title: Option<String>,
    },
    /// 按自定义提示指令执行审查。
    Custom {
        /// 审查提示指令。
        instructions: String,
    },
}
impl fmt::Debug for ReviewTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UncommittedChanges => write!(f, "UncommittedChanges"),
            Self::BaseBranch { branch } => f
                .debug_struct("BaseBranch")
                .field("branch", branch)
                .finish(),
            Self::Commit { sha, title } => f
                .debug_struct("Commit")
                .field("sha", sha)
                .field("title", title)
                .finish(),
            Self::Custom { .. } => f
                .debug_struct("Custom")
                .field("instructions", &"[REDACTED]")
                .finish(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PlanChecklistItemStatus {
    /// 尚未开始。
    #[default]
    Pending,
    /// 当前正在执行。
    InProgress,
    /// 已完成。
    Completed,
    /// 未知未来条目状态（前向兼容兜底）。
    Unknown,
}

#[derive(Clone, Eq, PartialEq)]
pub struct PlanChecklistItem {
    /// 稳定条目唯一标识。
    pub id: String,
    /// 条目展示文案。
    pub text: String,
    /// 当前执行状态。
    pub status: PlanChecklistItemStatus,
}
impl fmt::Debug for PlanChecklistItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanChecklistItem")
            .field("id", &self.id)
            .field("text", &"[REDACTED]")
            .field("status", &self.status)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct PlanChecklistPayload {
    /// 可选清单标题（如“本轮执行任务清单”）。
    pub title: Option<String>,
    /// 按执行顺序排列的清单条目列表。
    pub items: Vec<PlanChecklistItem>,
}
impl fmt::Debug for PlanChecklistPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanChecklistPayload")
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("items", &self.items)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct ElicitationUrlAuth {
    /// 已校验协议（仅 `"https"` 或 `"http"`）。
    pub scheme: String,
    /// 脱敏源站（如 `"https://auth.example.com"`）。
    pub display_origin: String,
    /// 高区分度目标主机（含非默认端口，供防钓鱼核对）。
    pub display_host: String,
    /// 截断脱敏路径（不含 `?query` 与 `#fragment`）。
    pub display_path: String,
    /// 原链接是否携带敏感查询参数（提示仅本机打开时传递）。
    pub has_query_params: bool,
    /// 对端附带的可选提示说明。
    pub message: Option<String>,
    /// 本机是否已至少一次触发打开系统浏览器。
    pub browser_opened: bool,
}
impl fmt::Debug for ElicitationUrlAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationUrlAuth")
            .field("scheme", &self.scheme)
            .field("display_origin", &self.display_origin)
            .field("display_host", &self.display_host)
            .field("display_path", &self.display_path)
            .field("has_query_params", &self.has_query_params)
            .field("message", &self.message.as_ref().map(|_| "[REDACTED]"))
            .field("browser_opened", &self.browser_opened)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct ElicitationOption {
    /// 选项稳定标识。
    pub id: String,
    /// 选项主标题文案。
    pub label: String,
    /// 可选补充说明文案。
    pub description: Option<String>,
    /// 是否为推荐默认选项。
    pub recommended: bool,
}
impl fmt::Debug for ElicitationOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationOption")
            .field("id", &self.id)
            .field("label", &"[REDACTED]")
            .field(
                "description",
                &self.description.as_ref().map(|_| "[REDACTED]"),
            )
            .field("recommended", &self.recommended)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct ElicitationQuestion {
    /// 子题稳定标识。
    pub id: String,
    /// 可选短题干摘要（供横向分页条或折叠回显使用）。
    pub short_stem: Option<String>,
    /// 完整问题描述文本。
    pub prompt: String,
    /// 是否允许多选。
    pub multi_select: bool,
    /// 候选选项列表。
    pub options: Vec<ElicitationOption>,
}
impl fmt::Debug for ElicitationQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationQuestion")
            .field("id", &self.id)
            .field(
                "short_stem",
                &self.short_stem.as_ref().map(|_| "[REDACTED]"),
            )
            .field("prompt", &"[REDACTED]")
            .field("multi_select", &self.multi_select)
            .field("options", &self.options)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct ElicitationQuestionAnswer {
    /// 目标子问题标识。
    pub question_id: String,
    /// 所选选项标识列表（单选时最多 1 项）。
    pub selected_option_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubagentStatus {
    /// 子 Agent 正在运行中。
    Running,
    /// 子 Agent 已正常完成。
    Completed,
    /// 子 Agent 执行异常失败。
    Failed,
    /// 子 Agent 被取消或因父会话终止而取消。
    Cancelled,
    /// 未知未来子 Agent 状态（前向兼容兜底）。
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TurnIdleWarningPayload {
    /// 当前已持续静默的无新输出秒数。
    pub idle_secs: u64,
    /// 宿主首次进入静默提示状态的 Unix 毫秒时间戳。
    pub triggered_at_ms: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineItemKind {
    /// 用户提交的提示词条目。
    UserPrompt,
    /// 模型助手生成的消息正文条目。
    AssistantMessage,
    /// 模型推理/思考折叠块条目。
    ReasoningBlock,
    /// 工具调用条目（按稳定条目键原位更新状态）。
    ToolCall,
    /// 派生子 Agent 委派卡片条目。
    SubagentDelegation,
    /// 严格权限审批卡片条目。
    ApprovalCard,
    /// 结构化文件变更 Unified Diff 摘要条目。
    FileDiff,
    /// 单轮与会话累计 Token / Prompt Cache 遥测条目。
    TurnUsage,
    /// 单向只读任务规划清单条目。
    PlanChecklist,
    /// 多子题结构化提问卡条目。
    ElicitationCard,
    /// 只读诊断提示卡条目（如未知反向请求透明提示或危险授权链接拦截提示）。
    DiagnosticNotice,
    /// 未知未来时间线条目类型（前向兼容兜底）。
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FileDiffChangeKind {
    /// 新增文件。
    Add,
    /// 删除文件。
    Delete,
    /// 修改或重命名文件。
    Update,
    /// 未知未来变更类型。
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TokenUsageBreakdown {
    /// 总输入 Token 数。
    pub input_tokens: u64,
    /// 命中 Prompt Cache 的输入 Token 数。
    pub cached_input_tokens: u64,
    /// 写入 Prompt Cache 的输入 Token 数（协议省略时默认 `0`）。
    pub cache_write_input_tokens: u64,
    /// 输出 Token 数。
    pub output_tokens: u64,
    /// 推理输出 Token 数。
    pub reasoning_output_tokens: u64,
    /// 合计总 Token 数。
    pub total_tokens: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TurnUsagePayload {
    /// 最近一轮采样用量。
    pub last: TokenUsageBreakdown,
    /// 当前原生线程累计用量。
    pub total: TokenUsageBreakdown,
    /// 模型上下文窗口总容量（可选）。
    pub model_context_window: Option<u64>,
}

crate::redacted_debug!(
    HarnessPermissionMode,
    HarnessCapabilities,
    SessionOptionChoice,
    SessionOptionDescriptor,
    ElicitationQuestionAnswer
);
