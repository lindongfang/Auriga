//! Codex 线程历史快照向控制面时间线预览条目的转换。

use auriga_control_plane::ports::harness::{
    ExternalPreviewBudget, ExternalPreviewEntry, ExternalPreviewResult,
};
use auriga_harness_protocol::{CodexThreadItem, CodexTurn};
use auriga_protocol::TimelineItemKind;
use serde_json::value::RawValue;

pub(crate) fn collect_codex_thread_preview(turns: Vec<CodexTurn>) -> ExternalPreviewResult {
    let mut collector = ExternalPreviewBudget::new();
    'turns: for turn in turns {
        for item in turn.items.unwrap_or_default() {
            if let Some(entry) = map_thread_item_to_preview(&item) {
                let _ = collector.push(entry);
                if collector.should_drop_remaining() {
                    break 'turns;
                }
            }
        }
    }
    collector.finish()
}

pub(crate) fn map_thread_item_to_preview(item: &CodexThreadItem) -> Option<ExternalPreviewEntry> {
    match item {
        CodexThreadItem::UserMessage { content, .. } => {
            let text = extract_user_message_preview_text(content);
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::UserPrompt,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::AgentMessage { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::AssistantMessage,
            text: text.clone(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::Reasoning {
            summary, content, ..
        } => {
            let text = if summary.is_empty() {
                content.join("\n")
            } else {
                summary.join("\n")
            };
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::ReasoningBlock,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::Plan { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: if text.is_empty() {
                "计划更新".to_owned()
            } else {
                text.clone()
            },
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CommandExecution { status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!("终端命令 ({})", status.as_deref().unwrap_or("completed")),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::FileChange {
            status, changes, ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "文件变更（{} 项，{}）",
                changes.len(),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::McpToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "MCP 工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::DynamicToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "动态工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::WebSearch { .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: "网络检索".to_owned(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CollabAgentToolCall {
            receiver_thread_ids,
            ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::SubagentDelegation,
            text: format!("协同子智能体（{} 个）", receiver_thread_ids.len()),
            is_complete: true,
            subagent_session_id: receiver_thread_ids.first().cloned(),
        }),
        CodexThreadItem::Unknown { .. } => None,
    }
}

pub(crate) fn extract_user_message_preview_text(content: &[Box<RawValue>]) -> String {
    #[derive(serde::Deserialize)]
    struct TextOnly<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        #[serde(default)]
        text: Option<String>,
    }
    let mut parts = Vec::new();
    for raw in content {
        if let Ok(item) = serde_json::from_str::<TextOnly<'_>>(raw.get()) {
            if item.kind == "text"
                && let Some(t) = item.text
                && !t.is_empty()
            {
                parts.push(t);
            } else if item.kind == "image" || item.kind == "localImage" {
                parts.push("[图片附件]".to_owned());
            }
        }
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_harness_protocol::CodexTurnStatus;
    use std::collections::BTreeMap;

    #[test]
    fn collect_codex_thread_preview_truncates_oversized_turns_within_frame_budget() {
        use auriga_control_plane::ports::harness::MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES;
        use auriga_protocol::{
            CommandOutcome, CommandResponse, ExternalPreviewItem, ExternalSessionPreviewResult,
            MAX_CONTROL_FRAME_BYTES, ServerFrame, codec::encode_frame_bytes,
        };

        let turns: Vec<CodexTurn> = (0..100)
            .map(|turn_idx| CodexTurn {
                id: format!("turn-{turn_idx}"),
                items: Some(vec![CodexThreadItem::AgentMessage {
                    id: format!("msg-{turn_idx}"),
                    text: format!("codex-{turn_idx}-{}", "汉".repeat(3000)),
                }]),
                status: CodexTurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                extra: BTreeMap::new(),
            })
            .collect();

        let preview = collect_codex_thread_preview(turns);
        assert!(preview.truncated);
        assert!(!preview.items.is_empty());
        assert!(preview.items.len() < 100);
        for item in &preview.items {
            assert!(item.text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        }

        let wire = ServerFrame::CommandResult {
            request_id: "req-codex-trunc".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                    native_session_id: "codex-thread:t-oversized".to_owned(),
                    items: preview
                        .items
                        .into_iter()
                        .map(|i| ExternalPreviewItem {
                            kind: i.kind,
                            text: i.text,
                            is_complete: i.is_complete,
                            subagent_session_id: i.subagent_session_id,
                        })
                        .collect(),
                    truncated: preview.truncated,
                }),
            },
        };
        let encoded = encode_frame_bytes(&wire).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded.len() < MAX_CONTROL_FRAME_BYTES);
    }
}
