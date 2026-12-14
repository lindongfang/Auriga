//! 标准 ACP 协议方言解析、`session/update` 事件映射、委派预筛探针与提示词附件块构造。

use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, build_text_prompt_block, path_to_file_uri,
    read_bounded_inline_bytes, to_raw_value_block, validate_and_open_claimed_attachment,
};
use crate::logging::redact_sensitive_text;
use crate::model::HarnessStreamEvent;
use crate::model::{
    DeltaMergeMode, DriverError, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
    SubagentStatus, TimelineItemKind,
};
use auriga_harness_protocol::AcpPromptCapabilities;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::fmt;
use std::path::Path;

pub(crate) fn v2_stop_reason(reason: &str) -> &'static str {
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

pub(crate) fn decode_raw_str<'a>(raw: Option<&'a RawValue>) -> Option<Cow<'a, str>> {
    serde_json::from_str::<Cow<'a, str>>(raw?.get()).ok()
}

pub(crate) fn decode_non_empty_trimmed_str(raw: Option<&RawValue>) -> Option<Cow<'_, str>> {
    let decoded = decode_raw_str(raw)?;
    match decoded {
        Cow::Borrowed(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then_some(Cow::Borrowed(trimmed))
        }
        Cow::Owned(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() == s.len() {
                Some(Cow::Owned(s))
            } else {
                Some(Cow::Owned(trimmed.to_owned()))
            }
        }
    }
}

pub(crate) fn non_empty_trimmed(val: Option<&Value>) -> Option<&str> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn subagent_id(val: &Value) -> Option<&str> {
    non_empty_trimmed(val.get("subagentSessionId"))
        .or_else(|| non_empty_trimmed(val.get("childSessionId")))
}

pub(crate) fn delegation_parent<'a>(val: &'a Value, source: &'a str) -> &'a str {
    non_empty_trimmed(val.get("parentSessionId")).unwrap_or(source)
}

pub(crate) fn translate_subagent_delegated(
    val: &Value,
    child: Option<&str>,
    parent: &str,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> HarnessStreamEvent {
    let title = non_empty_trimmed(
        val.get("title")
            .or_else(|| val.get("label"))
            .or_else(|| val.get("text")),
    )
    .map_or_else(|| "Subagent".to_owned(), redact_sensitive_text);

    // 安全不变量：缺失明确非空 subagentSessionId 时严禁伪造委派实体，强制降级为普通 ToolCall。
    let Some(sub_id) = child else {
        *seq_counter = seq_counter.wrapping_add(1);
        let item_key = non_empty_trimmed(val.get("itemKey")).map_or_else(
            || format!("malformed_delegation_{seq_counter}"),
            str::to_owned,
        );
        return HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key,
            subagent_session_id: scope_sub.map(str::to_owned),
            kind: TimelineItemKind::ToolCall,
            is_complete: val
                .get("isComplete")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            merge_mode: DeltaMergeMode::Replace,
            text_delta: Some(title),
        };
    };

    let delegation_id = non_empty_trimmed(val.get("delegationId").or_else(|| val.get("id")))
        .map_or_else(
            || {
                *seq_counter = seq_counter.wrapping_add(1);
                format!("del_{seq_counter}")
            },
            str::to_owned,
        );
    let parent_tool_call_id =
        non_empty_trimmed(val.get("parentToolCallId")).map(redact_sensitive_text);
    let status = match val
        .get("status")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("completed" | "done") => SubagentStatus::Completed,
        Some("failed" | "error") => SubagentStatus::Failed,
        Some("cancelled" | "canceled") => SubagentStatus::Cancelled,
        Some("running" | "in_progress" | "started") | None => SubagentStatus::Running,
        Some(_) => SubagentStatus::Unknown,
    };

    HarnessStreamEvent::SubagentDelegated {
        delegation_id,
        subagent_session_id: sub_id.to_owned(),
        parent_session_id: parent.to_owned(),
        parent_tool_call_id,
        title,
        status,
    }
}

pub(crate) fn parse_acp_plan_status(raw: Option<&str>) -> PlanChecklistItemStatus {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return PlanChecklistItemStatus::Pending;
    };
    match s.to_ascii_lowercase().as_str() {
        "pending" | "todo" | "not_started" => PlanChecklistItemStatus::Pending,
        "in_progress" | "inprogress" | "running" | "active" => PlanChecklistItemStatus::InProgress,
        "completed" | "done" => PlanChecklistItemStatus::Completed,
        _ => PlanChecklistItemStatus::Unknown,
    }
}

pub(crate) fn extract_acp_text_from_value(val: &Value) -> Option<String> {
    let content = val.get("content");
    content
        .and_then(|block| block.get("text"))
        .and_then(Value::as_str)
        .or_else(|| content.and_then(Value::as_str))
        .or_else(|| val.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| {
            content.and_then(Value::as_array).map(|blocks| {
                blocks
                    .iter()
                    .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
        })
        .filter(|text| !text.is_empty())
}

pub(crate) fn parse_markdown_checklist(raw: &str) -> Vec<PlanChecklistItem> {
    let mut items = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let rest_and_status = if let Some(rest) = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
        {
            Some((PlanChecklistItemStatus::Pending, rest))
        } else {
            trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("* [x] "))
                .or_else(|| trimmed.strip_prefix("* [X] "))
                .map(|rest| (PlanChecklistItemStatus::Completed, rest))
        };
        if let Some((status, rest)) = rest_and_status {
            let text = rest.trim();
            if !text.is_empty() {
                let id = format!("step-{}", items.len() + 1);
                items.push(PlanChecklistItem {
                    id,
                    text: text.to_owned(),
                    status,
                });
            }
        }
    }
    items
}

pub(crate) fn translate_acp_plan_update(
    val: &Value,
    scope_sub: Option<&str>,
) -> Option<HarnessStreamEvent> {
    let plan_obj = val.get("plan").and_then(Value::as_object);
    let get_field = |key: &str| -> Option<&Value> {
        plan_obj
            .and_then(|obj| obj.get(key))
            .or_else(|| val.get(key))
    };

    let title = non_empty_trimmed(get_field("title"))
        .or_else(|| non_empty_trimmed(get_field("explanation")))
        .or_else(|| non_empty_trimmed(get_field("summary")))
        .map(str::to_owned);

    let entries_opt = get_field("entries")
        .or_else(|| get_field("items"))
        .or_else(|| get_field("steps"))
        .and_then(Value::as_array);

    if let Some(entries) = entries_opt {
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            let Some(text) = entry
                .get("content")
                .and_then(|c| c.as_str().or_else(|| c.get("text").and_then(Value::as_str)))
                .or_else(|| entry.get("text").and_then(Value::as_str))
                .or_else(|| entry.get("step").and_then(Value::as_str))
                .or_else(|| entry.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let id = non_empty_trimmed(entry.get("id"))
                .map_or_else(|| format!("step-{}", items.len() + 1), str::to_owned);
            let status = parse_acp_plan_status(entry.get("status").and_then(Value::as_str));
            items.push(PlanChecklistItem {
                id,
                text: text.to_owned(),
                status,
            });
        }
        tracing::debug!(
            item_count = items.len(),
            has_title = title.is_some(),
            "acp_plan_checklist_mapped"
        );
        return Some(HarnessStreamEvent::PlanChecklist {
            subagent_session_id: scope_sub.map(str::to_owned),
            payload: PlanChecklistPayload { title, items },
        });
    }

    let raw_text = plan_obj
        .and_then(|obj| obj.get("content").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| extract_acp_text_from_value(val));
    if let Some(ref raw) = raw_text {
        let md_items = parse_markdown_checklist(raw);
        if !md_items.is_empty() {
            tracing::debug!(
                item_count = md_items.len(),
                has_title = title.is_some(),
                "acp_plan_checklist_markdown_mapped"
            );
            return Some(HarnessStreamEvent::PlanChecklist {
                subagent_session_id: scope_sub.map(str::to_owned),
                payload: PlanChecklistPayload {
                    title,
                    items: md_items,
                },
            });
        }
    }

    None
}

fn tool_display(value: &Value, tool_id: Option<&str>) -> auriga_harness_api::DisplayFacts {
    let label = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(redact_sensitive_text)
    };
    // 工具私有结构可能含环境、令牌和临时授权。只接收可展示的文本字段。
    let text = |key: &str, field: &str| {
        let source = value.get(key)?;
        source
            .as_str()
            .or_else(|| source.get(field)?.as_str())
            .map(redact_sensitive_text)
    };
    auriga_harness_api::DisplayFacts {
        call_id: tool_id.map(str::to_owned),
        category: label("kind"),
        status: label("status"),
        target: label("title"),
        exit_code: value
            .get("exitCode")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
        input: text("rawInput", "input"),
        output: text("rawOutput", "output"),
        ..Default::default()
    }
}

pub(crate) fn translate_acp_update(
    val: &Value,
    update_kind: Option<&str>,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> Option<HarnessStreamEvent> {
    if matches!(update_kind, Some("plan" | "plan_update"))
        && let Some(plan_ev) = translate_acp_plan_update(val, scope_sub)
    {
        return Some(plan_ev);
    }

    let kind = match update_kind {
        Some("agent_thought" | "agent_thought_chunk" | "plan" | "plan_update") => {
            TimelineItemKind::ReasoningBlock
        }
        Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => {
            TimelineItemKind::ToolCall
        }
        Some("user_message" | "user_message_chunk") => TimelineItemKind::UserPrompt,
        _ => TimelineItemKind::AssistantMessage,
    };

    let text = extract_acp_text_from_value(val);

    let is_complete = val
        .get("isComplete")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let tool_id = (kind == TimelineItemKind::ToolCall)
        .then(|| val.get("toolCallId").and_then(Value::as_str))
        .flatten();
    let item_key = if let Some(id) = tool_id {
        format!("tool_call:{id}")
    } else if let Some(id) = val.get("messageId").and_then(Value::as_str) {
        let prefix = if kind == TimelineItemKind::ReasoningBlock {
            "agent_thought"
        } else {
            "agent_message"
        };
        format!("{prefix}:{id}")
    } else if let Some(key) = val.get("itemKey").and_then(Value::as_str) {
        key.to_owned()
    } else if kind == TimelineItemKind::AssistantMessage {
        "assistant_stream".to_owned()
    } else {
        *seq_counter = seq_counter.wrapping_add(1);
        format!("item_{seq_counter}")
    };

    let merge_mode = if matches!(update_kind, Some("agent_message" | "agent_thought"))
        || val.get("mergeMode").and_then(Value::as_str) == Some("replace")
    {
        DeltaMergeMode::Replace
    } else {
        DeltaMergeMode::Append
    };

    let display = match kind {
        TimelineItemKind::ReasoningBlock => Some(Box::new(auriga_harness_api::DisplayFacts {
            reasoning_source: Some(
                if matches!(update_kind, Some("agent_thought" | "agent_thought_chunk")) {
                    auriga_harness_api::ReasoningSource::Text
                } else {
                    auriga_harness_api::ReasoningSource::Unknown
                },
            ),
            ..Default::default()
        })),
        TimelineItemKind::ToolCall => Some(Box::new(tool_display(val, tool_id))),
        _ => None,
    };
    if text.is_none() && !is_complete && display.is_none() {
        return None;
    }

    Some(HarnessStreamEvent::Delta {
        background: false,
        display,
        item_key,
        subagent_session_id: scope_sub.map(str::to_owned),
        kind,
        is_complete,
        merge_mode,
        text_delta: text,
    })
}

/// 数学完备的零分配字节预筛：
/// 仅当存在 `"subagent_"` 或存在除 ANSI ESC (`\u001b` / `\u001B`) 之外的 `\u00` 转义时返回 `true`。
#[must_use]
pub(crate) fn may_contain_delegation_escape(raw: &str) -> bool {
    if raw.contains("subagent_") {
        return true;
    }
    let bytes = raw.as_bytes();
    let mut i = 0_usize;
    while i + 3 < bytes.len() {
        if bytes[i] == b'\\' && bytes[i + 1] == b'u' && bytes[i + 2] == b'0' && bytes[i + 3] == b'0'
        {
            if i + 5 < bytes.len() && bytes[i + 4] == b'1' && matches!(bytes[i + 5], b'b' | b'B') {
                i += 6;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

/// 手动实现 JSON last-wins 语义与未知字段零分配跳过的委托探针。
pub(crate) struct DelegationUpdateProbe<'a> {
    pub(crate) session_update: Option<&'a RawValue>,
    pub(crate) session_id: Option<&'a RawValue>,
    pub(crate) subagent_session_id: Option<&'a RawValue>,
    pub(crate) child_session_id: Option<&'a RawValue>,
    pub(crate) parent_session_id: Option<&'a RawValue>,
}

impl<'de> Deserialize<'de> for DelegationUpdateProbe<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProbeVisitor;

        impl<'de> Visitor<'de> for ProbeVisitor {
            type Value = DelegationUpdateProbe<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON object for delegation update probe")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut probe = DelegationUpdateProbe {
                    session_update: None,
                    session_id: None,
                    subagent_session_id: None,
                    child_session_id: None,
                    parent_session_id: None,
                };
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    match key.as_ref() {
                        "sessionUpdate" => probe.session_update = Some(map.next_value()?),
                        "sessionId" => probe.session_id = Some(map.next_value()?),
                        "subagentSessionId" => probe.subagent_session_id = Some(map.next_value()?),
                        "childSessionId" => probe.child_session_id = Some(map.next_value()?),
                        "parentSessionId" => probe.parent_session_id = Some(map.next_value()?),
                        _ => {
                            let _: IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(probe)
            }
        }

        deserializer.deserialize_map(ProbeVisitor)
    }
}

pub(crate) fn validate_outgoing_prompt_frame_len(
    native_session_id: &str,
    blocks: &[Box<RawValue>],
    max_frame_bytes: usize,
) -> Result<usize, DriverError> {
    #[derive(serde::Serialize)]
    struct FrameEnvelope<'a> {
        jsonrpc: &'static str,
        id: u64,
        method: &'static str,
        params: SessionPromptParamsRef<'a>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionPromptParamsRef<'a> {
        session_id: &'a str,
        prompt: &'a [Box<RawValue>],
    }

    let envelope = FrameEnvelope {
        jsonrpc: "2.0",
        id: u64::MAX,
        method: "session/prompt",
        params: SessionPromptParamsRef {
            session_id: native_session_id,
            prompt: blocks,
        },
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|_| DriverError::InvalidRequest)?;
    if bytes.len() > max_frame_bytes {
        return Err(DriverError::InvalidRequest);
    }
    Ok(bytes.len())
}

/// 校检附件归属并按协议预算及对端能力组装标准 ACP 提示词内容块数组。
///
/// fail-closed 错误边界：
/// - 若 `access_guard` 未就绪（`None`），返回 [`DriverError::InternalUnavailable`]；
/// - 若存储守卫已就绪但 `root_session_id` 为 `None`、ID 非法、`cm-*`/`tz-*` 保留前缀或
///   `verify_claimed_attachment` 返回 `false`（跨会话、未转正临时 Blob），在读取磁盘文件前即返回
///   [`DriverError::InvalidRequest`]。
#[allow(clippy::too_many_arguments)]
/// # Errors
/// 附件读取失败或无法构造合法载荷时返回错误。
pub fn build_prompt_blocks_with_attachments(
    native_session_id: &str,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    access_guard: Option<&dyn AttachmentAccessGuard>,
    caps: AcpPromptCapabilities,
    budget: BlobPromptBudget,
) -> Result<Vec<Box<RawValue>>, DriverError> {
    let text_block = build_text_prompt_block(text)?;
    let mut blocks = Vec::with_capacity(1 + attachment_blob_ids.len());
    blocks.push(text_block);
    let base_len = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    if attachment_blob_ids.is_empty() {
        return Ok(blocks);
    }

    let Some(access_guard) = access_guard else {
        return Err(DriverError::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(DriverError::InvalidRequest);
    };

    let mut remaining_frame_budget = budget.max_outgoing_frame_bytes - base_len;
    let mut remaining_inline_bytes = budget.max_total_inline_bytes;

    for blob_id in attachment_blob_ids {
        let (path, mut file, len, mut mime) =
            validate_and_open_claimed_attachment(root_session_id, blob_id, access_guard)?;

        let single_inline_limit = budget.max_single_inline_bytes.min(remaining_inline_bytes);

        let (block, consumed_inline_bytes) = match mime {
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" => {
                build_image_or_fallback_block(
                    &mut file,
                    &path,
                    blob_id,
                    mime,
                    len,
                    caps,
                    single_inline_limit,
                    remaining_frame_budget,
                )?
            }
            "text/plain; charset=utf-8" => build_text_or_fallback_block(
                &mut file,
                &path,
                blob_id,
                &mut mime,
                len,
                caps,
                single_inline_limit,
                remaining_frame_budget,
            )?,
            _ => (
                build_resource_link_if_supported(&path, blob_id, mime, len, caps)?,
                0,
            ),
        };

        let needed = 1 + block.get().len();
        if needed > remaining_frame_budget {
            return Err(DriverError::InvalidRequest);
        }
        remaining_frame_budget -= needed;
        remaining_inline_bytes = remaining_inline_bytes.saturating_sub(consumed_inline_bytes);
        blocks.push(block);
    }

    let _ = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    Ok(blocks)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_image_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), DriverError> {
    if caps.image && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
        if est_b64.saturating_add(64) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            let encoded = BASE64_STANDARD.encode(&bytes);
            let block = to_raw_value_block(&serde_json::json!({
                "type": "image",
                "data": encoded,
                "mimeType": mime,
            }))?;
            if block.get().len() < remaining_frame_budget {
                return Ok((block, len));
            }
        }
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_text_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &mut &'static str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), DriverError> {
    if caps.embedded_context && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        if len_usize.saturating_add(128) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            match std::str::from_utf8(&bytes) {
                Ok(utf8_text) => {
                    let uri = path_to_file_uri(path)?;
                    let block = to_raw_value_block(&serde_json::json!({
                        "type": "resource",
                        "resource": {
                            "uri": uri,
                            "mimeType": *mime,
                            "text": utf8_text,
                        }
                    }))?;
                    if block.get().len() < remaining_frame_budget {
                        return Ok((block, len));
                    }
                }
                Err(_) => {
                    // 前 4 KiB 看似合法 UTF-8 但后续存在非 UTF-8 字节：按二进制降级，避免伪造文本 MIME。
                    *mime = "application/octet-stream";
                }
            }
        }
    } else if len > max_inline_bytes && !caps.resource_link {
        return Err(DriverError::CapabilityUnsupported);
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

pub(crate) fn build_resource_link_if_supported(
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
) -> Result<Box<RawValue>, DriverError> {
    if !caps.resource_link {
        return Err(DriverError::CapabilityUnsupported);
    }
    let uri = path_to_file_uri(path)?;
    to_raw_value_block(&serde_json::json!({
        "type": "resource_link",
        "uri": uri,
        "name": blob_id,
        "mimeType": mime,
        "size": len,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::session::NativeSessionRoute;
    use super::*;
    use auriga_harness_protocol::{AcpProtocolGeneration, AcpUpdateEvent};
    use std::collections::BTreeMap;

    pub(crate) fn update_event(session_id: &str, json: &str) -> AcpUpdateEvent {
        AcpUpdateEvent {
            session_id: session_id.to_owned(),
            update: RawValue::from_string(json.to_owned()).expect("valid json"),
            after_session_established: true,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn trns_034_raw_tool_fields_do_not_forward_private_objects() {
        let facts = super::tool_display(
            &serde_json::json!({
                "rawInput":{"input":"foo","env":"private"},
                "rawOutput":{"output":"bar","token":"private"},
                "exitCode":12
            }),
            Some("id"),
        );
        assert_eq!(facts.input.as_deref(), Some("foo"));
        assert_eq!(facts.output.as_deref(), Some("bar"));
        assert_eq!(facts.exit_code, Some(12));
    }

    #[test]
    fn acp_024_observe_delegation_prefilter_unicode_mixed_and_malformed_parity() {
        let route_v2 =
            NativeSessionRoute::new("root-1".to_owned(), AcpProtocolGeneration::V2, true);

        // 1) 普通流式更新（含大体积 ANSI \u001b 与非 ASCII \u4e2d 转义）短路放行且不误注册。
        let big_ansi = format!(
            r#"{{"sessionUpdate":"tool_call_update","content":{{"text":"\u001b[38;5;196m{}\u4e2d\u001B[0m"}}}}"#,
            "X".repeat(128 * 1024)
        );
        assert!(!may_contain_delegation_escape(&big_ansi));
        for normal in [
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}}"#,
            r#"{"sessionUpdate":"agent_thought_chunk","text":"thinking"}"#,
            r#"{"sessionUpdate":"tool_call","toolCallId":"tc-1"}"#,
            r#"{"sessionUpdate":"state_update","state":"running"}"#,
            r#"{"sessionUpdate":"user_message_chunk","messageId":"u1"}"#,
            big_ansi.as_str(),
        ] {
            route_v2.observe_delegation(&update_event("root-1", normal));
        }
        assert_eq!(route_v2.subagent_count(), 0);

        // 2) Unicode 转义与 JSON 转义 + 首尾空白均被正确解码与归属登记。
        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"\u0073ubagent_delegated","subagentSessionId":"  child-\u0075ni  ","parentSessionId":" root-1 ","title":"ok"}"#,
        ));
        assert!(route_v2.owns_subagent("child-uni"));

        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_\u0075pdate","sessionId":"  child\"std\\1  ","state":{"state":"running"}}"#,
        ));
        assert!(route_v2.owns_subagent("child\"std\\1"));
        assert!(route_v2.owns_standard_child("child\"std\\1", "root-1"));

        // 3) 大体积 ANSI \u001b + 尾部重复键（含 Unicode 转义覆写键名与值）按 JSON last-wins 无损识别。
        let dup_overwrite = format!(
            r#"{{"sessionUpdate":"agent_message_chunk","meta":{{"sessionUpdate":"tool_call"}},"content":{{"text":"\u001b[32m{}\u001b[0m"}},"\u0073essionUpdate":"\u0073ubagent_update","sessionId":"child-dup-uni"}}"#,
            "Y".repeat(64 * 1024)
        );
        assert!(may_contain_delegation_escape(&dup_overwrite));
        route_v2.observe_delegation(&update_event("root-1", &dup_overwrite));
        assert!(route_v2.owns_standard_child("child-dup-uni", "root-1"));

        // 4) 同帧混杂非字符串/null/对象干扰字段时依然不丢失有效委派。
        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_delegated","sessionId":123,"parentSessionId":null,"meta":{"arr":[1,true]},"subagentSessionId":" child-mixed "}"#,
        ));
        assert!(route_v2.owns_subagent("child-mixed"));

        // 5) 畸形边界：缺失/空串/纯空白/数字子ID/同名根/未知父会话均不得注册。
        let before = route_v2.subagent_count();
        for malformed in [
            r#"{"sessionUpdate":"subagent_delegated","title":"missing"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":""}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":42}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"root-1"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"c-bad","parentSessionId":"unknown-parent"}"#,
            r#"{"sessionUpdate":"subagent_update","sessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_update","sessionId":42}"#,
        ] {
            route_v2.observe_delegation(&update_event("root-1", malformed));
        }
        assert_eq!(route_v2.subagent_count(), before);
    }
}
