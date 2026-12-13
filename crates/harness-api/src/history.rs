//! 原生历史的独立操作。获取接口不做 I/O，操作复用所属实例。
use crate::{BoxFuture, DriverError, HarnessLaunchSpec, TimelineItemKind};

/// 领域中性的外部原生会话摘要条目（来自标准 ACP `session/list`）。
#[derive(Clone, Eq, PartialEq)]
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
#[derive(Clone, Eq, PartialEq)]
pub struct ExternalSessionPage {
    /// 会话摘要列表。
    pub sessions: Vec<ExternalSessionEntry>,
    /// 下一页游标。
    pub next_cursor: Option<String>,
}

/// 领域中性的外部原生会话只读预览条目（来自 `session/load`）。
#[derive(Clone, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPreviewEntry {
    /// 条目原子类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本。
    pub text: String,
    /// 是否已完成。
    pub is_complete: bool,
    /// 可选子会话标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// 领域中性的外部原生会话只读预览结果（含体积预算截断标记）。
#[derive(Clone, Default, Eq, PartialEq)]
pub struct ExternalPreviewResult {
    /// 经单条截断与单帧总量预算裁剪后的预览条目列表。
    pub items: Vec<ExternalPreviewEntry>,
    /// 是否因单条文本截断、最大条数上限或单帧总字节预算上限发生了内容截断。
    pub truncated: bool,
}

crate::redacted_debug!(
    ExternalSessionEntry,
    ExternalSessionPage,
    ExternalPreviewEntry,
    ExternalPreviewResult
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeDeletion {
    Deleted,
    Archived,
    NotDeleted,
}

pub trait ForkApi: Send + Sync {
    fn fork_latest(
        &self,
        launch: HarnessLaunchSpec,
        source: String,
    ) -> BoxFuture<'_, Result<String, DriverError>>;
}
pub trait ListApi: Send + Sync {
    fn list(
        &self,
        launch: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverError>>;
}
pub trait PreviewApi: Send + Sync {
    /// 只返回目标及本次委派子会话的内容。
    fn preview(
        &self,
        launch: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverError>>;
}
pub trait DeleteApi: Send + Sync {
    fn delete(
        &self,
        launch: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<NativeDeletion, DriverError>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReasoningSource {
    Text,
    Summary,
    Unknown,
}

/// 只包含可公开展示的事实。禁止放入原始帧、授权参数或上下文。
#[derive(Clone, Default, Eq, PartialEq)]
pub struct DisplayFacts {
    pub reasoning_source: Option<ReasoningSource>,
    pub block_index: Option<u32>,
    pub format: Option<String>,
    pub call_id: Option<String>,
    pub category: Option<String>,
    pub target: Option<String>,
    pub status: Option<String>,
    pub exit_code: Option<i32>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub started_at_ms: Option<i64>,
    pub ended_at_ms: Option<i64>,
    pub first_output_at_ms: Option<i64>,
    pub size_decimal: Option<String>,
    pub fingerprint: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub failure_names: Option<Vec<String>>,
    pub test_count: Option<u32>,
    pub files: Option<Vec<String>>,
}

impl std::fmt::Debug for DisplayFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DisplayFacts([REDACTED])")
    }
}
