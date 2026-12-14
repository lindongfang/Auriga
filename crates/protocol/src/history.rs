//! 只读历史分片和详情。所有偏移按原始字节计。
use crate::{
    MAX_SAFE_TIMELINE_SEQ, SessionHistoryPageParams, TimelineGeneration, TurnPageDirectionWire,
};
use serde::{Deserialize, Serialize};

pub const HISTORY_PAGE_ITEMS: usize = 1000;
pub const HISTORY_PAGE_DECOMPRESSED_BYTES: usize = 1024 * 1024;
pub const HISTORY_DETAIL_BYTES: usize = 64 * 1024;
pub const HISTORY_DETAIL_DECOMPRESSED_BYTES: usize = 128 * 1024;

pub const HISTORY_POSITION_INVALID: &str = "history_position_invalid";
pub const HISTORY_LIMIT: &str = "history_limit";
pub const HISTORY_RESTART_REQUIRED: &str = "history_restart_required";

/// 只接受允许展示的文本。对象路径和附件没有对应的选择器。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HistoryField {
    Message,
    Reasoning,
    ToolInput,
    ToolOutput,
    DiffText,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    Complete,
    Available,
    SourceMissing,
    WriteGap,
    Truncated,
    Compacted,
    ReadFailed,
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 固定边界内必须完整覆盖的轮次，两端均含。空作用域的两个端点均为 null。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryScopeRange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    pub required_from_turn: Option<u32>,
    pub required_through_turn: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryFieldRef {
    pub field: HistoryField,
    pub revision: String,
    pub status: HistoryStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded_from: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded_through: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryDetailParams {
    pub session_id: String,
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    pub item_key: String,
    pub field: HistoryField,
    pub revision: String,
    pub offset: u64,
}

impl HistoryDetailParams {
    #[must_use]
    pub fn valid_position(&self) -> bool {
        self.offset <= MAX_SAFE_TIMELINE_SEQ
            && !self.session_id.trim().is_empty()
            && !self.item_key.trim().is_empty()
            && !self.revision.trim().is_empty()
            && self
                .subagent_session_id
                .as_ref()
                .is_none_or(|s| !s.trim().is_empty())
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryDetailResult {
    pub data_base64: String,
    pub status: HistoryStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u64>,
}

impl std::fmt::Debug for HistoryDetailResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryDetailResult")
            .field("status", &self.status)
            .field("next_offset", &self.next_offset)
            .finish_non_exhaustive()
    }
}

impl SessionHistoryPageParams {
    /// 位置形状仅用于初筛。会话身份和边界绑定由控制面按连接复核。
    #[must_use]
    pub fn valid_position(&self) -> bool {
        if self.session_id.trim().is_empty()
            || matches!(self.direction, Some(TurnPageDirectionWire::Unknown))
            || [
                &self.subagent_session_id,
                &self.continuation,
                &self.recovery_id,
            ]
            .into_iter()
            .flatten()
            .any(|s| s.trim().is_empty())
            || (self.continuation.is_some() && self.cursor_turn.is_some())
        {
            return false;
        }
        match (
            self.recovery_after_seq,
            self.target_seq,
            &self.expanded_scopes,
        ) {
            (None, None, None) => {
                self.recovery_id.is_none()
                    || (self.cursor_turn.is_none()
                        && (self.subagent_session_id.is_some() || self.continuation.is_some()))
            }
            (Some(after), Some(target), Some(scopes)) => {
                after <= target
                    && target <= MAX_SAFE_TIMELINE_SEQ
                    && self.subagent_session_id.is_none()
                    && self.cursor_turn.is_none()
                    && self.continuation.is_none()
                    && self.recovery_id.is_none()
                    && scopes.iter().all(|s| !s.trim().is_empty())
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn turn_limit(&self) -> u16 {
        self.turns_per_page.unwrap_or(10).clamp(1, 50)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ReasoningSource {
    Text,
    Summary,
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 只包含可公开展示的事实。禁止放入原始帧、授权参数或上下文。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DisplayFacts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_source: Option<ReasoningSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_loss: Option<HistoryFieldRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_loss: Option<HistoryFieldRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_output_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_decimal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
}

impl std::fmt::Debug for DisplayFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DisplayFacts([REDACTED])")
    }
}
