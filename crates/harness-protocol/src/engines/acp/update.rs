//! ACP 增量的语义视图。原始更新由调用方的 `AcpUpdateEvent` 原样持有。
mod delegation;
mod plan;
use crate::error::DriverError;
pub use delegation::Delegation;
pub use plan::{Plan, Step, StepStatus};
use serde_json::{Value, value::RawValue};

/// `sessionUpdate` 的原生语义。未知更新仍允许提取标准文本。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UpdateKind {
    Assistant,
    Thought,
    Plan,
    Tool,
    User,
    State,
    StandardChild,
    LegacyDelegation,
    LegacyFinished,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Running,
    Completed,
    Failed,
    Cancelled,
    Unknown,
}

pub enum Activity {
    Active,
    Idle(&'static str),
    Other,
}

/// 提供可展示的原生标量，私有工具对象不离开解码器。
pub struct Tool<'a> {
    pub id: Option<&'a str>,
    pub category: Option<&'a str>,
    pub status: Option<&'a str>,
    pub title: Option<&'a str>,
    pub exit_code: Option<i32>,
    pub input: Option<&'a str>,
    pub output: Option<&'a str>,
}

pub struct Update(Value);

impl Update {
    /// 解读完整更新，保留同层最后一个键的取值。
    ///
    /// # Errors
    /// 无法解析的更新返回固定的协议错误。
    pub fn parse(raw: &RawValue) -> Result<Self, DriverError> {
        serde_json::from_str(raw.get())
            .map(Self)
            .map_err(|_| DriverError::InvalidPayload {
                context: "ACP 会话更新格式无效",
            })
    }

    fn string(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }

    #[must_use]
    pub fn kind(&self) -> UpdateKind {
        match self.string("sessionUpdate") {
            Some("agent_thought" | "agent_thought_chunk") => UpdateKind::Thought,
            Some("plan" | "plan_update") => UpdateKind::Plan,
            Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => UpdateKind::Tool,
            Some("user_message" | "user_message_chunk") => UpdateKind::User,
            Some("state_update") => UpdateKind::State,
            Some("subagent_update") => UpdateKind::StandardChild,
            Some("subagent_delegated") => UpdateKind::LegacyDelegation,
            Some("subagent_turn_finished") => UpdateKind::LegacyFinished,
            Some("agent_message" | "agent_message_chunk") | None => UpdateKind::Assistant,
            Some(_) => UpdateKind::Unknown,
        }
    }

    #[must_use]
    pub fn text(&self) -> Option<String> {
        extract_acp_text_from_value(&self.0, self.kind() == UpdateKind::Tool)
    }

    #[must_use]
    pub fn message_id(&self) -> Option<&str> {
        self.string("messageId")
    }

    #[must_use]
    pub fn item_key(&self) -> Option<&str> {
        self.string("itemKey")
    }

    #[must_use]
    pub fn complete(&self) -> Option<bool> {
        self.0.get("isComplete")?.as_bool()
    }

    #[must_use]
    pub fn replaces(&self) -> bool {
        matches!(
            self.string("sessionUpdate"),
            Some("agent_message" | "agent_thought")
        ) || self.string("mergeMode") == Some("replace")
    }

    #[must_use]
    pub fn plan(&self) -> Option<Plan> {
        if self.kind() == UpdateKind::Plan {
            plan::parse(&self.0)
        } else {
            None
        }
    }

    #[must_use]
    pub fn tool(&self) -> Tool<'_> {
        let text = |key: &str, field: &str| {
            let source = self.0.get(key)?;
            source.as_str().or_else(|| source.get(field)?.as_str())
        };
        Tool {
            id: self.string("toolCallId"),
            category: self.string("kind"),
            status: self.string("status"),
            title: self.string("title"),
            exit_code: self
                .0
                .get("exitCode")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok()),
            input: text("rawInput", "input"),
            output: text("rawOutput", "output"),
        }
    }

    /// 恢复重放只更新已知的前台忙闲标记，不消费停止原因或生成终态。
    #[must_use]
    pub fn replay_active(&self) -> Option<bool> {
        if self.kind() != UpdateKind::State {
            return None;
        }
        self.active_flag()
    }

    fn active_flag(&self) -> Option<bool> {
        match self.string("state")? {
            "running" | "requires_action" => Some(true),
            "idle" => Some(false),
            _ => None,
        }
    }

    /// 只在上层已确认 v2 前台活动时验证状态。子会话与历史预览不消费该字段。
    ///
    /// # Errors
    /// 缺失或非字符串状态、空闲时错误类型的停止原因均为无效载荷。
    pub fn activity(&self) -> Result<Activity, DriverError> {
        match self.active_flag() {
            Some(true) => Ok(Activity::Active),
            Some(false) => match self.0.get("stopReason") {
                None | Some(Value::Null) => Ok(Activity::Idle("unknown")),
                Some(Value::String(reason)) => Ok(Activity::Idle(v2_stop_reason(reason))),
                _ => Err(DriverError::InvalidPayload {
                    context: "ACP v2 停止原因格式无效",
                }),
            },
            None if self.string("state").is_some() => Ok(Activity::Other),
            None => Err(DriverError::InvalidPayload {
                context: "ACP v2 状态更新缺少状态",
            }),
        }
    }

    #[must_use]
    pub fn standard_child(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("sessionId"))
    }

    #[must_use]
    pub fn child_title(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("title"))
    }

    #[must_use]
    pub fn child_state(&self) -> (Option<AgentState>, Option<&'static str>) {
        let state = &self.0["state"];
        let name = state["state"].as_str();
        let stop = (name == Some("idle"))
            .then(|| state["stopReason"].as_str().map(v2_stop_reason))
            .flatten();
        let status = match (name, stop) {
            (_, Some("end_turn")) => Some(AgentState::Completed),
            (_, Some("cancelled")) => Some(AgentState::Cancelled),
            (_, Some("unknown")) => Some(AgentState::Unknown),
            (_, Some(_)) => Some(AgentState::Failed),
            (Some("running" | "requires_action"), _) => Some(AgentState::Running),
            _ => None,
        };
        (status, stop)
    }

    #[must_use]
    pub fn legacy_child(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("subagentSessionId"))
            .or_else(|| non_empty_trimmed(self.0.get("childSessionId")))
    }

    #[must_use]
    pub fn legacy_parent<'a>(&'a self, source: &'a str) -> &'a str {
        non_empty_trimmed(self.0.get("parentSessionId")).unwrap_or(source)
    }

    #[must_use]
    pub fn legacy_title(&self) -> Option<&str> {
        non_empty_trimmed(
            self.0
                .get("title")
                .or_else(|| self.0.get("label"))
                .or_else(|| self.0.get("text")),
        )
    }

    #[must_use]
    pub fn delegation_id(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("delegationId").or_else(|| self.0.get("id")))
    }

    #[must_use]
    pub fn parent_tool_call_id(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("parentToolCallId"))
    }

    #[must_use]
    pub fn legacy_stop(&self) -> Option<&str> {
        non_empty_trimmed(self.0.get("stopReason"))
    }

    #[must_use]
    pub fn legacy_status(&self) -> AgentState {
        match self
            .string("status")
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("completed" | "done") => AgentState::Completed,
            Some("failed" | "error") => AgentState::Failed,
            Some("cancelled" | "canceled") => AgentState::Cancelled,
            Some("running" | "in_progress" | "started") | None => AgentState::Running,
            Some(_) => AgentState::Unknown,
        }
    }
}

fn v2_stop_reason(reason: &str) -> &'static str {
    match reason {
        "end_turn" => "end_turn",
        "max_tokens" => "max_tokens",
        "max_turn_requests" => "max_turn_requests",
        "refusal" => "refusal",
        "cancelled" => "cancelled",
        "error" => "error",
        _ => "unknown",
    }
}

fn non_empty_trimmed(val: Option<&Value>) -> Option<&str> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_acp_text_from_value(val: &Value, tool: bool) -> Option<String> {
    let content = val.get("content");
    content
        .filter(|block| {
            block
                .get("type")
                .is_none_or(|kind| kind.as_str() == Some("text"))
        })
        .and_then(|block| block.get("text"))
        .and_then(Value::as_str)
        .or_else(|| content.and_then(Value::as_str))
        .or_else(|| val.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| {
            content.and_then(Value::as_array).map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|block| {
                        // ToolCallContent::Content 嵌套一个内容块，只取明确标为 text 的公开部分。
                        let inner = if tool && block.get("type")?.as_str()? == "content" {
                            block.get("content")?
                        } else {
                            block
                        };
                        if inner.get("type")?.as_str()? != "text" {
                            return None;
                        }
                        inner.get("text")?.as_str()
                    })
                    .collect::<String>()
            })
        })
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(text: &str) -> Update {
        Update::parse(&RawValue::from_string(text.into()).unwrap()).unwrap()
    }

    #[test]
    fn public_text_rejects_other_block_types() {
        for input in [
            r#"{"sessionUpdate":"future_message","content":{"type":"image","text":"other"}}"#,
            r#"{"sessionUpdate":"future_message","content":{"type":"extension","text":"other"}}"#,
            r#"{"sessionUpdate":"future_message","content":[{"type":"image","text":"other"}]}"#,
            r#"{"sessionUpdate":"future_message","content":[{"type":"content","content":{"type":"text","text":"other"}}]}"#,
            r#"{"sessionUpdate":"tool_call","content":[{"type":"content","content":{"type":"image","text":"other"}}]}"#,
        ] {
            assert!(parse(input).text().is_none());
        }
        for input in [
            r#"{"sessionUpdate":"future_message","content":{"text":"ok"}}"#,
            r#"{"sessionUpdate":"future_message","content":{"type":"text","text":"ok"}}"#,
        ] {
            assert_eq!(parse(input).text().as_deref(), Some("ok"));
        }
    }

    #[test]
    fn tool_content_blocks_retain_public_text_in_order() {
        let update = parse(
            r#"{"sessionUpdate":"tool_call","content":[{"type":"content","content":{"type":"text","text":"开始\r\n"}},{"type":"diff","text":"other"},{"type":"content","content":{"type":"text","text":"🚀\t  "}}]}"#,
        );
        assert_eq!(update.text().as_deref(), Some("开始\r\n🚀\t  "));
    }

    #[test]
    fn unknown_update_does_not_claim_to_be_assistant_text() {
        let update = parse(r#"{"sessionUpdate":"future_message","text":"x"}"#);
        assert!(matches!(update.kind(), UpdateKind::Unknown));
        assert_eq!(update.text().as_deref(), Some("x"));
    }

    #[test]
    fn ndc_005_restore_replay_does_not_consume_live_stop_reasons() {
        let idle = parse(r#"{"sessionUpdate":"state_update","state":"idle","stopReason":[]}"#);
        assert_eq!(idle.replay_active(), Some(false));
        assert!(idle.activity().is_err());
        for (state, expected) in [
            ("running", Some(true)),
            ("requires_action", Some(true)),
            ("future", None),
        ] {
            let raw = format!(r#"{{"sessionUpdate":"state_update","state":"{state}"}}"#);
            assert_eq!(parse(&raw).replay_active(), expected);
        }
        assert_eq!(parse(r#"{"state":"running"}"#).replay_active(), None);
        assert_eq!(
            parse(r#"{"sessionUpdate":"state_update","state":5}"#).replay_active(),
            None
        );
    }

    #[test]
    fn ndc_005_states_keep_front_and_child_rules_separate() {
        for input in [
            r#"{"state":"idle","stopReason":"future"}"#,
            r#"{"state":"idle","stopReason":null}"#,
            r#"{"state":"idle"}"#,
        ] {
            assert!(matches!(
                parse(input).activity(),
                Ok(Activity::Idle("unknown"))
            ));
        }
        for input in [
            r#"{"state":"idle","stopReason":4}"#,
            r#"{"state":true}"#,
            "{}",
        ] {
            assert!(matches!(
                parse(input).activity(),
                Err(DriverError::InvalidPayload { .. })
            ));
        }
        let child = parse(r#"{"state":{"state":"idle","stopReason":"cancelled"}}"#);
        assert!(matches!(
            child.child_state(),
            (Some(AgentState::Cancelled), Some("cancelled"))
        ));
        let child = parse(r#"{"state":{"state":"idle","stopReason":3}}"#);
        assert!(matches!(child.child_state(), (None, None)));
    }

    #[test]
    fn ndc_005_plan_fields_content_arrays_and_markdown() {
        let message = parse(
            r#"{"content":[{"type":"text","text":"a"},{"type":"image","text":"ignored"},{"type":"text","text":"b"}]}"#,
        );
        assert_eq!(message.text().as_deref(), Some("ab"));
        let structured=parse(r#"{"sessionUpdate":"plan_update","summary":"top","plan":{"explanation":"inner","steps":[{"step":"s","status":"future"},{"id":"i","content":{"text":" c "},"status":"active"}]}}"#).plan().unwrap();
        assert!(!structured.markdown && structured.title.as_deref() == Some("inner"));
        assert!(structured.items.len() == 2 && structured.items[0].status == StepStatus::Unknown);
        assert!(
            structured.items[1].status == StepStatus::InProgress && structured.items[1].text == "c"
        );
        let md = parse(r#"{"sessionUpdate":"plan","text":"- [ ] a\n* [X] b"}"#)
            .plan()
            .unwrap();
        assert!(md.markdown && md.items.len() == 2 && md.items[1].status == StepStatus::Completed);
        assert!(
            parse(r#"{"sessionUpdate":"plan","text":"no list"}"#)
                .plan()
                .is_none()
        );
    }
}
