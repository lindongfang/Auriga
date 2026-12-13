use serde::{Deserialize, Serialize};
use std::fmt;

/// 单向只读任务规划清单条目执行状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PlanChecklistItemStatus {
    /// 尚未开始。
    #[default]
    Pending,
    /// 当前正在执行。
    InProgress,
    /// 已完成。
    Completed,
    /// 未知未来条目状态（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 单向只读任务规划清单单条目（自定义 `Debug` 隐匿条目正文 `text`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PlanChecklistItem {
    /// 稳定条目唯一标识。
    pub id: String,
    /// 条目展示文案。
    pub text: String,
    /// 当前执行状态。
    #[serde(default)]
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

/// 随时间线承载的单向只读任务规划清单载荷（自定义 `Debug` 隐匿 `title`，元素自身已脱敏）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PlanChecklistPayload {
    /// 可选清单标题（如“本轮执行任务清单”）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 按执行顺序排列的清单条目列表。
    #[serde(default)]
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

/// 结构化提问模式（非安全敏感开放枚举，保留 `Unknown` 兜底；缺省兼容旧版为 `Form`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ElicitationMode {
    /// 传统多子题表单提问。
    #[default]
    Form,
    /// 外部受控网页 OAuth 授权确认（`mode: "url"`）。
    Url,
    /// 未知未来提问模式（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 外部受控网页授权确认卡脱敏展示元数据（物理不含完整 URL、查询参数与片段）。
///
/// 自定义 `Debug` 隐匿 `message` 文案。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationUrlAuthWire {
    /// 已校验协议（仅 `"https"` 或 `"http"`）。
    pub scheme: String,
    /// 脱敏源站（如 `"https://auth.example.com"`）。
    pub display_origin: String,
    /// 高区分度目标主机（含非默认端口，供防钓鱼核对）。
    pub display_host: String,
    /// 截断脱敏路径（不含 `?query` 与 `#fragment`）。
    pub display_path: String,
    /// 原链接是否携带敏感查询参数（提示仅本机打开时传递）。
    #[serde(default)]
    pub has_query_params: bool,
    /// 对端附带的可选提示说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 本机是否已至少一次触发打开系统浏览器。
    #[serde(default)]
    pub browser_opened: bool,
}

impl fmt::Debug for ElicitationUrlAuthWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationUrlAuthWire")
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

/// 多子题结构化提问卡生命周期状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ElicitationCardStatus {
    /// 等待授权客户端提交回答或跳过。
    #[default]
    Pending,
    /// 已提交并冻结回显回答。
    Submitted,
    /// 用户主动跳过或会话取消。
    Cancelled,
    /// 未知未来提问卡状态（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 结构化提问单个候选选项（自定义 `Debug` 隐匿 `label` 与 `description`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOptionWire {
    /// 选项稳定标识。
    pub id: String,
    /// 选项主标题文案。
    pub label: String,
    /// 可选补充说明文案。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 是否为推荐默认选项。
    #[serde(default)]
    pub recommended: bool,
}

impl fmt::Debug for ElicitationOptionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationOptionWire")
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

/// 结构化提问卡片内的单个子问题定义（自定义 `Debug` 隐匿 `short_stem` 与 `prompt`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationQuestionWire {
    /// 子题稳定标识。
    pub id: String,
    /// 可选短题干摘要（供横向分页条或折叠回显使用）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_stem: Option<String>,
    /// 完整问题描述文本。
    pub prompt: String,
    /// 是否允许多选。
    #[serde(default)]
    pub multi_select: bool,
    /// 候选选项列表。
    pub options: Vec<ElicitationOptionWire>,
}

impl fmt::Debug for ElicitationQuestionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationQuestionWire")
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

/// 针对单个子问题提交的选中项标识集合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationQuestionAnswerWire {
    /// 目标子问题标识。
    pub question_id: String,
    /// 所选选项标识列表（单选时最多 1 项）。
    #[serde(default)]
    pub selected_option_ids: Vec<String>,
}

/// 提问卡提交后冻结回显的回答快照（自定义 `Debug` 隐匿用户补充说明 `custom_note`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationAnswerSnapshot {
    /// 按子题组织的选中项列表。
    #[serde(default)]
    pub answers: Vec<ElicitationQuestionAnswerWire>,
    /// 可选卡片级用户自由文本补充说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_note: Option<String>,
}

impl fmt::Debug for ElicitationAnswerSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationAnswerSnapshot")
            .field("answers", &self.answers)
            .field(
                "custom_note",
                &self.custom_note.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 随时间线承载的多子题结构化提问卡载荷（自定义 `Debug` 隐匿题干、选项文本与自由文本回答）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationCardPayload {
    /// 提问卡唯一标识。
    pub elicitation_id: String,
    /// 提问模式（省略时向后兼容为 `Form`）。
    #[serde(default)]
    pub mode: ElicitationMode,
    /// 当前提问卡状态。
    pub status: ElicitationCardStatus,
    /// 1..N 个子问题列表（`Url` 模式下为空）。
    pub questions: Vec<ElicitationQuestionWire>,
    /// 卡片级受控自定义补充文本开关。
    #[serde(default)]
    pub allow_custom_input: bool,
    /// 可选归属子 Agent 会话标识（根主会话发起时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 提交后冻结回显的回答快照（未提交或跳过时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_answer: Option<ElicitationAnswerSnapshot>,
    /// 可选外部受控网页授权展示元数据（仅 `mode == Url` 时携带，不含完整 URL 查询参数）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_auth: Option<ElicitationUrlAuthWire>,
}

impl fmt::Debug for ElicitationCardPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationCardPayload")
            .field("elicitation_id", &self.elicitation_id)
            .field("mode", &self.mode)
            .field("status", &self.status)
            .field("questions", &self.questions)
            .field("allow_custom_input", &self.allow_custom_input)
            .field("subagent_session_id", &self.subagent_session_id)
            .field("submitted_answer", &self.submitted_answer)
            .field("url_auth", &self.url_auth)
            .finish()
    }
}

/// `elicitation_respond` 安全裁决输入（闭合安全枚举：无 `#[serde(other)]`，未知变体失败关闭；自定义 `Debug` 隐匿 `custom_note`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ElicitationDecisionInput {
    /// 按子题提交选中项与可选卡片级补充说明。
    Submit {
        /// 各子题的选中选项集合。
        #[serde(default)]
        answers: Vec<ElicitationQuestionAnswerWire>,
        /// 可选卡片级自由文本补充说明。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_note: Option<String>,
    },
    /// 确认已完成本机浏览器外部网页授权（仅本机 `LocalOwner` 对 `Url` 模式卡片有效）。
    UrlAuthCompleted,
    /// 显式跳过该结构化提问卡或取消外部授权。
    Cancelled,
}

impl fmt::Debug for ElicitationDecisionInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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

/// `elicitation_respond` 指令参数（自定义 `Debug` 委托脱敏 `decision`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRespondParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决结构化提问卡标识。
    pub elicitation_id: String,
    /// 提交的回答或跳过裁决。
    pub decision: ElicitationDecisionInput,
}

impl fmt::Debug for ElicitationRespondParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationRespondParams")
            .field("session_id", &self.session_id)
            .field("elicitation_id", &self.elicitation_id)
            .field("decision", &self.decision)
            .finish()
    }
}

/// `elicitation_respond` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRespondedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 已裁决的结构化提问卡标识。
    pub elicitation_id: String,
    /// 裁决生效后的卡片状态（`Submitted` 或 `Cancelled`）。
    pub status: ElicitationCardStatus,
}

/// `elicitation_open_url` 指令参数（仅限本机 `LocalOwner` 触发拉起系统默认浏览器）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOpenUrlParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决 `Url` 模式授权卡标识。
    pub elicitation_id: String,
}

/// `elicitation_open_url` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOpenUrlResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 授权卡标识。
    pub elicitation_id: String,
    /// 本次是否成功拉起系统默认浏览器。
    pub opened: bool,
}

/// 只读诊断提示卡语义分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticNoticeKind {
    /// 底层发起了暂不支持的反向 `ServerRequest`（已回复 `-32601` 保持连接不断流）。
    UnsupportedReverseRequest,
    /// 已拦截存在安全风险的外部网页授权链接（已 fail-close 取消，零原 URL 透传）。
    BlockedExternalUrlAuth,
    /// 未知未来诊断提示类别（前向兼容兜底）。
    #[default]
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 时间线只读诊断提示卡载荷（自定义 `Debug` 隐匿 `summary` 文本）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticNoticePayload {
    /// 诊断提示稳定标识。
    pub notice_id: String,
    /// 诊断分类。
    pub kind: DiagnosticNoticeKind,
    /// 净化后的底层方法名（仅 `UnsupportedReverseRequest` 携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// 脱敏后的面向用户只读说明。
    pub summary: String,
    /// 可选归属子 Agent 会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

impl fmt::Debug for DiagnosticNoticePayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiagnosticNoticePayload")
            .field("notice_id", &self.notice_id)
            .field("kind", &self.kind)
            .field("method", &self.method)
            .field("summary", &"[REDACTED]")
            .field("subagent_session_id", &self.subagent_session_id)
            .finish()
    }
}
