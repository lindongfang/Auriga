use crate::{
    DeltaMergeMode, DiagnosticNoticePayload, DriverTrackWire, ElicitationCardPayload,
    ElicitationOpenUrlParams, ElicitationRespondParams, ExtensionCommand, FileDiffPayload,
    HostCreateDirectoryParams, HostListDirectoriesParams, PlanChecklistPayload, RemotePeerRole,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind, TurnUsagePayload, UserPromptStatus,
    WorkspaceFilesListParams, WorkspaceReadFileParams,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// 无参指令统一使用的空载荷结构体（线上固定序列化为 `{}`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EmptyCommandParams {}

/// `session_create` 指令参数（自定义 `Debug` 强制脱敏隐匿工作区路径与标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionCreateParams {
    /// 目标工作区物理路径。
    pub workspace_path: String,
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 可选会话标题。
    pub title: Option<String>,
    /// 可选初始运行模型标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 可选初始会话执行权限模式标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 是否为该会话创建隔离的 Git Worktree 工作树。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// 启用 Worktree 时的基准分支名称（省略时取当前分支）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// 启用 Worktree 时要新建的隔离分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_branch: Option<String>,
    /// 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionCreateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionCreateParams")
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("use_worktree", &self.use_worktree)
            .field("base_branch", &self.base_branch)
            .field("new_branch", &self.new_branch)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `session_rename` 指令参数（自定义 `Debug` 强制脱敏隐匿标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRenameParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 新展示标题（传入 `None` 或空白经控制面归一化后恢复默认展示名）。
    #[serde(default)]
    pub title: Option<String>,
}

impl fmt::Debug for SessionRenameParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionRenameParams")
            .field("session_id", &self.session_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// `session_config_update` 更新会话运行期模型、权限模式或扩展会话选项参数（自定义 `Debug` 隐匿扩展选项值原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionConfigUpdateParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 可选目标模型标识（省略表示保持当前模型不变）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 可选目标执行权限模式标识（省略表示保持当前模式不变）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionConfigUpdateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionConfigUpdateParams")
            .field("session_id", &self.session_id)
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `session_prompt` 指令参数（自定义 `Debug` 强制脱敏隐匿提示正文与扩展选项值原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionPromptParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 提示词正文。
    pub text: String,
    /// 经大载荷旁路预先上传的临时 Blob 标识列表。
    pub attachment_blob_ids: Vec<String>,
    /// 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub turn_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionPromptParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionPromptParams")
            .field("session_id", &self.session_id)
            .field("text", &"[REDACTED]")
            .field("attachment_blob_ids", &self.attachment_blob_ids)
            .field("effort", &self.effort)
            .field(
                "turn_options",
                &format!("[REDACTED; {} entries]", self.turn_options.len()),
            )
            .finish()
    }
}

/// `session_steer` 活跃回合实时插话纠偏参数。
///
/// 自定义 `Debug` 隐匿 `text` 正文，严禁写入日志或错误文本。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSteerParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 插话提示词正文。
    pub text: String,
    /// 经大载荷旁路预先上传的临时 Blob 标识列表。
    #[serde(default)]
    pub attachment_blob_ids: Vec<String>,
}

impl fmt::Debug for SessionSteerParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSteerParams")
            .field("session_id", &self.session_id)
            .field("text", &"[REDACTED]")
            .field("attachment_blob_ids_len", &self.attachment_blob_ids.len())
            .finish()
    }
}

/// `session_fork` 从现有原生线程派生独立新会话参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionForkParams {
    /// 源逻辑会话标识。
    pub session_id: String,
    /// 是否为派生会话创建独立 Git Worktree 隔离目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// 启用 Worktree 时的基准分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// 启用 Worktree 时要新建的隔离分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_branch: Option<String>,
}

/// `session_revert` 回退会话对话历史参数（仅回退对话历史，不修改本地工作区磁盘文件）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRevertParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 目标回退保留边界轮次索引（保留 `< before_turn_index` 全部历史）。
    pub before_turn_index: u32,
}

/// `session_review` 内联原生代码审查目标定义。
///
/// 自定义 `Debug` 隐匿自定义提示 `instructions`，防止敏感内容写入日志。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ReviewTargetWire {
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// 按自定义提示指令执行审查。
    Custom {
        /// 审查提示指令。
        instructions: String,
    },
}

impl fmt::Debug for ReviewTargetWire {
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

/// `session_review` 启动原生内联代码审查回合参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionReviewParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 代码审查目标。
    pub target: ReviewTargetWire,
}

/// `session_cancel` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionCancelParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// 严格权限审批候选项的线格式描述（保留 ACP 原始 `optionId` 词法与完整原始 JSON）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PermissionOptionWire {
    /// 用于展示与匹配用的规范选项标识（若原始 `optionId` 为 JSON 字符串则取解析后原串，否则取 `option_id_raw_json` 原始字面量）。
    pub option_id: String,
    /// ACP 原始 `optionId` 字段的精确 JSON 字面量文本（如 `"\"allow_once\""` 或 `"42"`）。
    pub option_id_raw_json: String,
    /// 可选展示标签。
    pub label: Option<String>,
    /// 可选选项类型（如 `"allow_once"`、`"reject_once"` 等）。
    pub kind: Option<String>,
    /// 原始 ACP `PermissionOption` 对象的完整 JSON 文本。
    pub raw_json: String,
}

/// 客户端提交的权限审批裁决输入。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PermissionDecisionInput {
    /// 选择某个候选 [`PermissionOptionWire::option_id`]。
    Selected {
        /// 选定的规范选项标识。
        option_id: String,
    },
    /// 取消或拒绝该权限审批请求。
    Cancelled,
}

/// `approval_decide` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecideParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决权限审批标识。
    pub approval_id: String,
    /// 提交的审批裁决。
    pub decision: PermissionDecisionInput,
}

/// `blob_lease_release` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlobLeaseReleaseParams {
    /// 待释放的临时 `Blob` 标识。
    pub blob_id: String,
}

/// 权限审批卡片时间线条目的生命周期状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalCardStatus {
    /// 等待授权客户端裁决。
    Pending,
    /// 已选定选项批准放行。
    Approved,
    /// 已取消或失败关闭。
    Cancelled,
    /// 未知未来审批状态（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 随 [`crate::TimelineDelta`] 承载的结构化严格权限审批卡片载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalCardPayload {
    /// 权限审批唯一标识。
    pub approval_id: String,
    /// 关联工具调用标识。
    pub tool_call_id: String,
    /// 脱敏工具名称或操作摘要（严禁含未脱敏敏感正文）。
    pub tool_name: String,
    /// 当前审批状态。
    pub status: ApprovalCardStatus,
    /// 若已批准，记录所选定的规范 `optionId`。
    pub selected_option_id: Option<String>,
    /// 完整保留词法的候选选项列表。
    pub options: Vec<PermissionOptionWire>,
    /// 可选归属子 Agent 会话标识（根主会话发起时为 `None`，兼容旧版省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// 派生子 Agent 委派执行状态枚举（前向兼容兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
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
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 展示快照轮次分页方向枚举（前向兼容兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TurnPageDirectionWire {
    /// 主会话默认方向：从最新轮次往早倒序翻页，页内条目保持正序。
    BackwardFromLatest,
    /// 子 Agent 默认方向：从第 1 轮正序向后翻页，页内条目保持正序。
    ForwardFromFirst,
    /// 未知未来分页方向（控制面查询收到时按非法请求拒绝）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 随父步骤时间线增量及快照侧表承载的派生子 Agent 委派元数据载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SubagentDelegationPayload {
    /// 本次委派唯一标识（同一可靠子身份的多次委派各自持有独立 `delegation_id`）。
    pub delegation_id: String,
    /// 可靠非空的子 Agent 原生或宿主子会话标识。
    pub subagent_session_id: String,
    /// 直接父节点标识（根直属委派归一化为根逻辑 `session_id`）。
    pub parent_session_id: String,
    /// 可选关联父工具调用标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// 委派展示标题或脱敏摘要。
    pub title: String,
    /// 当前委派执行状态。
    pub status: SubagentStatus,
}

/// 子 Agent 侧表（`session_subagents`）只读索引条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SubagentIndexEntry {
    /// 本次委派唯一标识。
    pub delegation_id: String,
    /// 关联的可靠子会话标识。
    pub subagent_session_id: String,
    /// 直接父节点标识。
    pub parent_session_id: String,
    /// 父步骤时间线锚点序号（用于父步骤内展开定位）。
    pub parent_anchor_seq: u64,
    /// 所属父会话轮次索引。
    pub parent_turn_index: u32,
    /// 可选关联父工具调用标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// 委派展示标题或脱敏摘要。
    pub title: String,
    /// 当前委派状态。
    pub status: SubagentStatus,
    /// 本地展示快照库中是否已存在该子会话的正文历史记录。
    pub has_history: bool,
}

/// 只读展示快照轮次分页返回的结构化历史条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineHistoryItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<Box<crate::DisplayFacts>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<crate::HistoryFieldRef>>,
    /// 统一事件定序戳。
    pub stamp: TimelineEventStamp,
    /// 所属轮次索引（主会话与各子会话各自独立计轮次）。
    pub turn_index: u32,
    /// 当前代际内稳定条目键。
    pub item_key: String,
    /// 原子条目类型。
    pub kind: TimelineItemKind,
    /// 合并模式语义。
    pub merge_mode: DeltaMergeMode,
    /// 是否已完成输出定稿。
    pub is_complete: bool,
    /// 合并后的文本内容。
    pub text: String,
    /// 可选归属子 Agent 会话标识（根主会话条目为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选委派卡片载荷（仅 `SubagentDelegation` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<SubagentDelegationPayload>,
    /// 可选严格权限审批卡片载荷（仅 `ApprovalCard` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_card: Option<ApprovalCardPayload>,
    /// L1 冷态过程条目折叠时间戳（Unix 毫秒；未折叠或旧版样本为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted_at_ms: Option<i64>,
    /// 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；旧库历史记录无时间戳时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at_ms: Option<i64>,
    /// 外置或冷态折叠前的原始未压缩正文逻辑字节数（未触发或旧版样本为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_raw_bytes: Option<u64>,
    /// 可选结构化文件变更 Diff 载荷（仅 `FileDiff` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_diff: Option<FileDiffPayload>,
    /// 可选 Token 与 Prompt Cache 遥测载荷（仅 `TurnUsage` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_usage: Option<TurnUsagePayload>,
    /// 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略；未派发取消排队项为 `CancelledQueued`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_status: Option<UserPromptStatus>,
    /// 可选单向只读任务规划清单载荷（仅 `PlanChecklist` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_checklist: Option<PlanChecklistPayload>,
    /// 可选多子题结构化提问卡载荷（仅 `ElicitationCard` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_card: Option<ElicitationCardPayload>,
    /// 可选只读诊断提示卡载荷（仅 `DiagnosticNotice` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic_notice: Option<DiagnosticNoticePayload>,
}

/// `session_history_page` 只读历史分页查询参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionHistoryPageParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_after_seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_scopes: Option<Vec<String>>,
    /// 目标根主会话标识。
    pub session_id: String,
    /// 可选目标时间线代际（省略时取当前快照水位最新代际）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 可选子会话作用域标识（省略查询根主会话；传 `Some("")` 或空白返回非法请求）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选分页方向（主会话默认 `backward_from_latest`，子会话默认 `forward_from_first`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<TurnPageDirectionWire>,
    /// 可选轮次游标起点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_turn: Option<u32>,
    /// 可选单页轮次上限（服务端钳制 `1..=50`，默认 `10`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns_per_page: Option<u16>,
}

/// `session_subagents_list` 只读子 Agent 侧表查询参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSubagentsListParams {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 可选目标时间线代际（省略时取当前快照水位最新代际）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 可选直接父节点标识（省略查根直属子级，传入 `subagentSessionId` 查下级嵌套子委派）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
}

/// `session_list` 会话列表查询参数（零进程拉起）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionListParams {
    /// 是否包含已归档会话。
    #[serde(default)]
    pub include_archived: bool,
}

/// `session_archive` 会话归档状态切换参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionArchiveParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 目标归档状态（`true` 归档隐藏，`false` 取消归档）。
    pub archived: bool,
    /// 是否按用户意愿在归档时清理关联受管 Git Worktree（默认为 `false` 防误删）。
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub cleanup_worktree: bool,
}

/// `session_delete_hard` 彻底硬删除会话参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionDeleteHardParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 是否按用户意愿在硬删除时清理关联受管 Git Worktree（默认为 `false` 防误删）。
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub cleanup_worktree: bool,
}

/// `external_sessions_list` 外部原生会话列举参数（零落库只读浏览）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionsListParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 可选分页游标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// `external_session_preview` 外部原生会话只读预览参数（零落库）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPreviewParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 原生会话标识。
    pub native_session_id: String,
}

/// `external_session_prompt` 外部原生会话自动登记与恢复/提示参数。
/// `external_session_prompt` 在外部原生会话中直接继续发送提示词或唤醒同步（首次操作自动登记，自定义 `Debug` 脱敏路径/正文与扩展选项）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPromptParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 原生会话标识。
    pub native_session_id: String,
    /// 可选首次自动登记标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 可选提示词正文（省略时仅自动登记并 `session/resume` 唤醒确认，存在时须非空白）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// 可选上行临时附件 `Blob` 标识列表（`text` 为 `None` 时必须为空）。
    #[serde(default)]
    pub attachment_blob_ids: Vec<String>,
    /// 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub turn_options: BTreeMap<String, String>,
}

impl fmt::Debug for ExternalSessionPromptParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExternalSessionPromptParams")
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("native_session_id", &self.native_session_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("text", &self.text.as_ref().map(|_| "[REDACTED]"))
            .field("attachment_blob_ids", &self.attachment_blob_ids)
            .field("effort", &self.effort)
            .field(
                "turn_options",
                &format!("[REDACTED; {} entries]", self.turn_options.len()),
            )
            .finish()
    }
}

/// `host_backup_create` 宿主在线一致性备份创建参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostBackupCreateParams {
    /// 目标一致性备份封包输出路径。
    pub output_path: String,
}

/// `device_approve` 配对或重配对设备审批参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceApproveParams {
    /// 目标设备标识。
    pub device_id: String,
    /// 授予的远程对端角色（`client` / `notifier`）。
    pub role: RemotePeerRole,
    /// 标准 Base64 编码的 P-256 SPKI DER 公钥。
    pub public_key_b64: String,
}

/// `device_revoke` 撤销已配对设备参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevokeParams {
    /// 待撤销的设备标识。
    pub device_id: String,
}

/// `remote_enable` 热开启免配证书 Direct TLS 1.3 远程网关参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemoteEnableParams {
    /// 可选监听地址（`HOST:PORT`，省略时默认使用 `127.0.0.1:0`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    /// 可选自定义 PEM 证书链文件路径（须与 `tlsKeyPemPath` 成对提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_pem_path: Option<String>,
    /// 可选自定义 PEM 私钥文件路径（须与 `tlsCertPemPath` 成对提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_key_pem_path: Option<String>,
}

/// `remote_pairing_code` 生成短期 2A 在线配对窗口参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingCodeParams {
    /// 可选对外通告访问地址（如 `https://192.168.1.10:8443`；省略时按当前活跃网关地址派生）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advertise_url: Option<String>,
    /// 可选窗口有效时长秒数（默认 `300` 秒，区间受控制面最小阈值至 `600` 秒约束）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u32>,
}

/// `pairing_request_decide` 裁决在线提交待审配对请求参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestDecideParams {
    /// 目标待审配对请求标识。
    pub request_id: String,
    /// `true` 批准写入持久化信任账本；`false` 拒绝。
    pub approve: bool,
    /// 可选最小权限授予角色（省略时沿用待审请求原始申请角色，仅允许单向降级不得越权提级）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_role: Option<RemotePeerRole>,
}

/// `push_target_register` 移动客户端自助登记/覆盖 HPKE 推送公钥与委托中继参数（强制绑定连接自身 `deviceId`）。
///
/// 自定义 `Debug` 强制脱敏 `hpke_public_key_b64`，严禁写入日志或错误文本。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetRegisterParams {
    /// 委托接收该客户端加密提醒的中继设备标识（须为已配对且未撤销的 `notifier`）。
    pub notifier_device_id: String,
    /// 标准 Base64 编码的 65 字节未压缩 P-256 HPKE 通知公钥（`0x04 || X || Y`）。
    pub hpke_public_key_b64: String,
}

impl fmt::Debug for PushTargetRegisterParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushTargetRegisterParams")
            .field("notifier_device_id", &self.notifier_device_id)
            .field("hpke_public_key_b64", &"[REDACTED]")
            .finish()
    }
}

/// 活跃回合长时间静默无新输出时的软提示载荷（D8）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TurnIdleWarningPayload {
    /// 当前已持续静默的无新输出秒数。
    pub idle_secs: u64,
    /// 宿主首次进入静默提示状态的 Unix 毫秒时间戳。
    pub triggered_at_ms: i64,
}

/// Harness 声明式按需集成来源分类（未知未来值安全收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HarnessIntegrationSource {
    /// 宿主内置插件注册表提供的原生或专用驱动插件。
    BuiltinPlugin,
    /// 用户按需声明式接入的通用 ACP CLI 驱动。
    DeclarativeAcp,
    /// 未知未来来源分类（前向兼容兜底）。
    #[default]
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 可按需集成的内置或目录 Harness 条目（自定义 `Debug` 强制脱敏显示名、默认参数与本地探测路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessCatalogEntry {
    /// 目录条目 Harness 稳定标识。
    pub harness_id: String,
    /// 面向界面展示的简明名称。
    pub display_name: String,
    /// 该目录项声明的协议轨道分类。
    #[serde(default)]
    pub driver_track: DriverTrackWire,
    /// 推荐或默认的子命令启动参数列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_args: Vec<String>,
    /// 自动探测到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_program: Option<String>,
    /// 本机是否探测到该可执行程序已安装。
    #[serde(default)]
    pub installed: bool,
    /// 当前是否已集成到本机受管清单。
    #[serde(default)]
    pub integrated: bool,
}

impl fmt::Debug for HarnessCatalogEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessCatalogEntry")
            .field("harness_id", &self.harness_id)
            .field("display_name", &"[REDACTED]")
            .field("driver_track", &self.driver_track)
            .field("default_args_len", &self.default_args.len())
            .field(
                "detected_program",
                &self.detected_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("installed", &self.installed)
            .field("integrated", &self.integrated)
            .finish()
    }
}

/// `harness_reload_env` 重载本机登录环境并平滑换代受影响驱动参数（自定义 `Debug` 强制脱敏）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessReloadEnvParams {
    /// 可选目标 Harness 标识（省略时全量重载所有受影响活跃驱动）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_id: Option<String>,
}

impl fmt::Debug for HarnessReloadEnvParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessReloadEnvParams")
            .field(
                "harness_id",
                &self.harness_id.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// `harness_reload_env` 重载本机登录环境响应载荷（自定义 `Debug` 强制脱敏驱动列表与环境变量）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessReloadEnvResult {
    /// 重载后的登录环境快照单调修订号。
    pub env_revision: u64,
    /// 本次生效检索 `PATH` 条目数量（不含任何环境变量原文）。
    pub path_entries_count: u32,
    /// 本次受影响并触发平滑换代的 Harness 标识列表。
    #[serde(default)]
    pub reloaded_harness_ids: Vec<String>,
    /// 环境重载完成时的 Unix 毫秒时间戳。
    pub reloaded_at_ms: i64,
}

impl fmt::Debug for HarnessReloadEnvResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessReloadEnvResult")
            .field("env_revision", &self.env_revision)
            .field("path_entries_count", &self.path_entries_count)
            .field("reloaded_harness_count", &self.reloaded_harness_ids.len())
            .field("reloaded_at_ms", &self.reloaded_at_ms)
            .finish()
    }
}

/// `harness_config_remove` 按需移除声明式 Harness 集成参数（自定义 `Debug` 强制脱敏目标标识）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigRemoveParams {
    /// 待移除的目标 Harness 标识。
    pub harness_id: String,
}

impl fmt::Debug for HarnessConfigRemoveParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigRemoveParams")
            .field("harness_id", &"[REDACTED]")
            .finish()
    }
}

/// `harness_config_remove` 按需移除结果载荷（自定义 `Debug` 强制脱敏目标标识）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigRemoveResult {
    /// 请求移除的目标 Harness 标识。
    pub harness_id: String,
    /// 本次是否实际从受管集成清单移除该条目。
    pub removed: bool,
}

impl fmt::Debug for HarnessConfigRemoveResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigRemoveResult")
            .field("harness_id", &"[REDACTED]")
            .field("removed", &self.removed)
            .finish()
    }
}

/// `harness_config_update` 更新或按需新增本地 Harness 运行配置参数（仅本机管理/所有者授权可用；自定义 `Debug` 强制脱敏路径、显示名与启动参数）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigUpdateParams {
    /// 目标 Harness 标识（如 `codex`、`pi`、`agy` 或自定义声明式 ACP 标识）。
    pub harness_id: String,
    /// 是否允许在该节点启用该 Harness。
    pub enabled: bool,
    /// 可选自定义原生可执行文件路径（空字符串将被宿主归一化为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 可选默认权限模式标识（空字符串将被宿主归一化为 `None`；非空时须属于目标驱动真实声明的 `permissionModes`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 可选声明式显示名称（省略时保留既有名称或回退标识）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 可选声明式自定义启动参数列表（`Some(vec![])` 显式清空，`None` 保持既有值）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_args: Option<Vec<String>>,
    /// 可选集成来源分类声明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HarnessIntegrationSource>,
}

impl fmt::Debug for HarnessConfigUpdateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigUpdateParams")
            .field("harness_id", &self.harness_id)
            .field("enabled", &self.enabled)
            .field(
                "custom_program",
                &self.custom_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("default_permission_mode", &self.default_permission_mode)
            .field(
                "display_name",
                &self.display_name.as_ref().map(|_| "[REDACTED]"),
            )
            .field("custom_args_len", &self.custom_args.as_ref().map(Vec::len))
            .field("source", &self.source)
            .finish()
    }
}

/// `storage_compact_cold` 显式无损 L1 冷态过程条目瘦身指令参数。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageCompactColdParams {
    /// 已归档会话的最小归档留存天数（省略或 `0` 表示立即折叠全部符合条件已归档会话）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_min_age_days: Option<u32>,
    /// 已完结子代理的最小完结留存天数（省略或 `0` 表示立即折叠全部已完结子代理过程条目）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_min_age_days: Option<u32>,
}

/// 存储软水位告警类型（纯提示，绝不触发自动淘汰；未知未来值安全收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StorageSoftWarningKind {
    /// Auriga 托管总占用超过配置的软水位阈值。
    SnapshotExceedsSoftLimit,
    /// 数据目录所在磁盘卷可用余量低于配置阈值。
    DiskLowSpace,
    /// 未知未来软水位告警类型（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 存储软水位纯提示性告警条目。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageSoftWarning {
    /// 告警分类。
    pub kind: StorageSoftWarningKind,
    /// 触发对比的配置阈值（字节）。
    pub threshold_bytes: u64,
    /// 当前实际观测值（字节）。
    pub actual_bytes: u64,
    /// 面向用户展示的脱敏提示文案。
    pub message: String,
}

/// 已知外部 Harness 原生目录只读参考体积统计条目。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NativeHarnessStorageRef {
    /// 外部 Harness 标识（如 `"codex"`、`"pi"`）。
    pub harness_id: String,
    /// 本机可读展示路径（`RemoteClient` 远程视角强制脱敏为 `None`）。
    #[serde(default)]
    pub display_path: Option<String>,
    /// 统计得到的目录字节占用总和。
    pub byte_len: u64,
    /// 统计扫描到的文件总数。
    pub file_count: u64,
    /// 是否因触及深度或条目数安全上限而提前截断。
    pub truncated: bool,
}

/// `storage_stats` 只读存储拆解账单响应载荷。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageStatsResult {
    /// `control.db` 主库文件字节数。
    pub control_db_bytes: u64,
    /// `transcript.db` 主库文件字节数。
    pub transcript_db_bytes: u64,
    /// `transcript.db-wal` 侧车文件字节数。
    pub transcript_wal_bytes: u64,
    /// SQLite 有效数据页字节总和。
    pub transcript_used_bytes: u64,
    /// SQLite Freelist 空闲页字节总和。
    pub transcript_freelist_bytes: u64,
    /// SQLite Freelist 空闲页数量。
    pub transcript_freelist_pages: u64,
    /// SQLite 总页数。
    pub transcript_page_count: u64,
    /// SQLite 单页大小（字节）。
    pub transcript_page_size: u64,
    /// 子代理时间线条目原始逻辑占用字节总和。
    pub subagent_events_bytes: u64,
    /// 子代理时间线条目占全库时间线比例（万分比 `0..=10000`）。
    pub subagent_share_bps: u32,
    /// `blobs/` 四分类记录字节总和。
    pub blobs_total_bytes: u64,
    /// 持久上行附件占用字节数。
    pub blobs_attachments_bytes: u64,
    /// 提取去重后的内联光栅图（`cm-*`）占用字节数。
    pub blobs_inline_media_bytes: u64,
    /// 外置 Zstd 压缩正文（`tz-*`）占用字节数。
    pub blobs_offloaded_text_bytes: u64,
    /// 未认领转正的临时附件占用字节数。
    pub blobs_ephemeral_bytes: u64,
    /// Auriga 托管总占用字节数。
    pub auriga_managed_total_bytes: u64,
    /// 数据目录所在磁盘卷当前可用剩余空间（字节；探测不可用时为 `None`）。
    #[serde(default)]
    pub disk_available_bytes: Option<u64>,
    /// 已知外部 Harness 原生目录只读参考统计列表。
    pub native_harness_dirs: Vec<NativeHarnessStorageRef>,
    /// 当前触发的纯提示性软水位告警列表。
    pub soft_warnings: Vec<StorageSoftWarning>,
    /// 待冷态折叠的候选已归档会话数量。
    pub eligible_archived_sessions: u64,
    /// 待冷态折叠的候选已完结子代理作用域数量。
    pub eligible_settled_subagents: u64,
    /// 全库已完成 L1 冷态折叠的条目总数。
    pub already_compacted_items: u64,
    /// 当前是否开启后台自动冷态折叠。
    pub auto_compact_enabled: bool,
}

/// `storage_compact_cold` L1 冷态无损瘦身响应载荷。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageCompactColdResult {
    /// 本轮被折叠的过程条目总数。
    pub compacted_items: u64,
    /// 本轮发生折叠的根会话总数。
    pub compacted_sessions: u64,
    /// 本轮被折叠的独立子代理作用域数量。
    pub compacted_subagents: u64,
    /// 逻辑文本折叠释放的字节差值累计。
    pub freed_logical_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 物理字节总和。
    pub freed_blob_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 文件个数。
    pub freed_blob_files: u64,
    /// 因仍处于活跃脏状态而被安全跳过的根会话数量。
    pub skipped_active_sessions: u64,
    /// 本轮有界增量真空回收释放的空闲页数。
    pub vacuum_reclaimed_pages: u32,
}

/// 首批强类型宿主管控与单会话指令联合（`action` 为判别字段，见 ADR-0008）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "action", content = "payload", rename_all = "snake_case")]
pub enum CommandPayload {
    ReadOnlyExtension(ExtensionCommand),
    /// 查询宿主实时概要状态。
    HostStatus(EmptyCommandParams),
    /// 请求宿主执行确定性五步停机。
    HostShutdown(EmptyCommandParams),
    /// 执行宿主脱敏环境诊断。
    HostDoctor(EmptyCommandParams),
    /// 在已注册工作区创建新会话。
    SessionCreate(SessionCreateParams),
    /// 重命名指定会话标题（支持 `None` 恢复默认标题）。
    SessionRename(SessionRenameParams),
    /// 动态更新会话运行期模型或权限模式配置。
    SessionConfigUpdate(SessionConfigUpdateParams),
    /// 向指定会话提交用户输入。
    SessionPrompt(SessionPromptParams),
    /// 请求取消指定会话当前运行中任务。
    SessionCancel(SessionCancelParams),
    /// 对待决权限审批提交唯一裁决。
    ApprovalDecide(ApprovalDecideParams),
    /// 对待决多子题结构化提问卡或网页授权确认卡提交回答、完成确认或显式跳过。
    ElicitationRespond(ElicitationRespondParams),
    /// 触发本机默认浏览器打开待决 `Url` 模式外部授权链接（仅本机 `LocalOwner` 可用）。
    ElicitationOpenUrl(ElicitationOpenUrlParams),
    /// 显式释放未转正的临时上传 `Blob` 租约。
    BlobLeaseRelease(BlobLeaseReleaseParams),
    /// 只读查询会话关联工作区的文件树与 Git 变更统计列表（零进程拉起）。
    WorkspaceFilesList(WorkspaceFilesListParams),
    /// 只读读取会话关联工作区文件源码（`<= 128 KiB` 内联，`<= 512 KiB` 转只读 Blob 旁路，零进程拉起）。
    WorkspaceReadFile(WorkspaceReadFileParams),
    /// 受控只读浏览宿主机直接子目录列表与 `.git` 标记（零文件内容读取、零进程拉起，需会话写权限）。
    HostListDirectories(HostListDirectoriesParams),
    /// 在指定已存在宿主机父目录下创建单层子目录（非递归原子创建、需会话写权限）。
    HostCreateDirectory(HostCreateDirectoryParams),
    /// 只读分页查询展示快照库的主/子会话历史时间线（零进程拉起）。
    SessionHistoryPage(SessionHistoryPageParams),
    /// 逐段读取仍获授权的文本详情。
    HistoryDetail(crate::HistoryDetailParams),
    /// 只读查询目标主会话（或嵌套子会话）的子 Agent 委派侧表索引（零进程拉起）。
    SessionSubagentsList(SessionSubagentsListParams),
    /// 只读查询已登记会话摘要列表（支持归档筛选，零进程拉起）。
    SessionList(SessionListParams),
    /// 切换指定会话归档状态（零进程拉起）。
    SessionArchive(SessionArchiveParams),
    /// 彻底硬删除指定会话（停进程、通知订阅关闭、排空清理展示快照及 `Blob`、删除控制面会话并尽力原生删除）。
    SessionDeleteHard(SessionDeleteHardParams),
    /// 零副作用只读列举指定工作区下的外部原生会话。
    ExternalSessionsList(ExternalSessionsListParams),
    /// 零副作用只读预览指定外部原生会话内容。
    ExternalSessionPreview(ExternalSessionPreviewParams),
    /// 自动登记（若未登记）并恢复或提示外部原生会话。
    ExternalSessionPrompt(ExternalSessionPromptParams),
    /// 由宿主在线写线程生成 `control.db` 一致性备份封包。
    HostBackupCreate(HostBackupCreateParams),
    /// 查询可信与已撤销设备列表及离线篡改告警计数。
    DeviceList(EmptyCommandParams),
    /// 批准新设备配对或重配对已有设备（推进代际并触发旧连接断连）。
    DeviceApprove(DeviceApproveParams),
    /// 撤销指定已配对设备并广播断连。
    DeviceRevoke(DeviceRevokeParams),
    /// 查询远程纯协议网关实时运行状态（仅本机管理/所有者授权可用）。
    RemoteStatus(EmptyCommandParams),
    /// 热开启 Direct TLS 1.3 纯协议远程网关（仅本机管理/所有者授权可用）。
    RemoteEnable(RemoteEnableParams),
    /// 热关闭远程网关并排空释放端口（仅本机管理/所有者授权可用）。
    RemoteDisable(EmptyCommandParams),
    /// 签发短期 2A 在线配对窗口码（仅本机管理/所有者授权可用）。
    RemotePairingCode(RemotePairingCodeParams),
    /// 查询当前未过期待审在线配对请求列表（仅本机管理/所有者授权可用）。
    PairingRequestsList(EmptyCommandParams),
    /// 本机管理端核对指纹后批准或拒绝指定在线待审配对请求（仅本机管理/所有者授权可用）。
    PairingRequestDecide(PairingRequestDecideParams),
    /// 移动客户端（`RemoteClient`）为自身自助登记/覆盖 HPKE 推送目标（绑定所属 `notifier` 中继）。
    PushTargetRegister(PushTargetRegisterParams),
    /// 移动客户端（`RemoteClient`）自助注销自身的 HPKE 推送目标绑定。
    PushTargetUnregister(EmptyCommandParams),
    /// 查询节点内置与声明式按需集成 Harness 配置、可添加目录与能力状态（`LocalOwner`/`LocalAdmin` 返回完整路径与参数，`RemoteClient` 脱敏隐匿本地路径与 `customArgs`，`RemoteNotifier` 拒绝）。
    HarnessConfigList(EmptyCommandParams),
    /// 更新或新增本机节点指定 Harness 运行配置（仅本机管理/所有者授权可用）。
    HarnessConfigUpdate(HarnessConfigUpdateParams),
    /// 从本机受管清单按需移除声明式 Harness 集成项（仅本机管理/所有者授权可用）。
    HarnessConfigRemove(HarnessConfigRemoveParams),
    /// 显式重新采集本机登录环境快照并对受影响活跃驱动触发平滑换代（仅本机管理/所有者授权可用）。
    HarnessReloadEnv(HarnessReloadEnvParams),
    /// 只读查询节点存储拆解账单与软水位提示（对 `RemoteClient` 自动脱敏隐匿宿主机本地路径）。
    StorageStats(EmptyCommandParams),
    /// 触发无损 L1 冷态过程条目折叠与独占 `tz-*` 清理（豁免全部主对话与图像附件）。
    StorageCompactCold(StorageCompactColdParams),
    /// 向活跃执行中的原生回合发送实时插话纠偏。
    SessionSteer(SessionSteerParams),
    /// 从现有会话的原生线程派生独立新逻辑与原生会话。
    SessionFork(SessionForkParams),
    /// 回退指定会话持久化对话历史至指定轮次边界（不修改本地工作区磁盘文件）。
    SessionRevert(SessionRevertParams),
    /// 启动原生内联代码审查回合。
    SessionReview(SessionReviewParams),
}
