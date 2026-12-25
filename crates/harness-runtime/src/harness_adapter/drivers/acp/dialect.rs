//! 标准 ACP 会话事件映射及附件授权、分级与预算。

use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, path_to_file_uri, read_bounded_inline_bytes,
    validate_and_open_claimed_attachment,
};
use crate::logging::redact_sensitive_text;
use crate::model::HarnessStreamEvent;
use crate::model::{
    DeltaMergeMode, DriverError, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
    SubagentStatus, TimelineItemKind,
};
use auriga_harness_protocol::engines::acp::update::{
    AgentState, Plan, StepStatus, Tool, Update, UpdateKind,
};
use auriga_harness_protocol::engines::{acp::input as acp_input, input};
use auriga_harness_protocol::{AcpPromptCapabilities, MAX_ACP_LINE_BYTES, SessionPromptParams};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::value::RawValue;
use std::path::Path;

pub(super) fn agent_status(state: AgentState) -> SubagentStatus {
    match state {
        AgentState::Running => SubagentStatus::Running,
        AgentState::Completed => SubagentStatus::Completed,
        AgentState::Failed => SubagentStatus::Failed,
        AgentState::Cancelled => SubagentStatus::Cancelled,
        AgentState::Unknown => SubagentStatus::Unknown,
    }
}

pub(crate) fn translate_subagent_delegated(
    val: &Update,
    child: Option<&str>,
    parent: &str,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> HarnessStreamEvent {
    let title = val
        .legacy_title()
        .map_or_else(|| "Subagent".to_owned(), redact_sensitive_text);

    // 安全不变量：缺失明确非空 subagentSessionId 时严禁伪造委派实体，强制降级为普通 ToolCall。
    let Some(sub_id) = child else {
        *seq_counter = seq_counter.wrapping_add(1);
        let item_key = val
            .item_key()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map_or_else(
                || format!("malformed_delegation_{seq_counter}"),
                str::to_owned,
            );
        return HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key,
            subagent_session_id: scope_sub.map(str::to_owned),
            kind: TimelineItemKind::ToolCall,
            is_complete: val.complete().unwrap_or(true),
            merge_mode: DeltaMergeMode::Replace,
            text_delta: Some(title),
        };
    };

    let delegation_id = val.delegation_id().map_or_else(
        || {
            *seq_counter = seq_counter.wrapping_add(1);
            format!("del_{seq_counter}")
        },
        str::to_owned,
    );
    let parent_tool_call_id = val.parent_tool_call_id().map(redact_sensitive_text);
    let status = agent_status(val.legacy_status());

    HarnessStreamEvent::SubagentDelegated {
        delegation_id,
        subagent_session_id: sub_id.to_owned(),
        parent_session_id: parent.to_owned(),
        parent_tool_call_id,
        title,
        status,
    }
}

fn plan_payload(plan: Plan) -> PlanChecklistPayload {
    let items = plan
        .items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| PlanChecklistItem {
            id: item.id.unwrap_or_else(|| format!("step-{}", idx + 1)),
            text: item.text,
            status: match item.status {
                StepStatus::Pending => PlanChecklistItemStatus::Pending,
                StepStatus::InProgress => PlanChecklistItemStatus::InProgress,
                StepStatus::Completed => PlanChecklistItemStatus::Completed,
                StepStatus::Unknown => PlanChecklistItemStatus::Unknown,
            },
        })
        .collect();
    PlanChecklistPayload {
        title: plan.title,
        items,
    }
}

fn tool_display(tool: &Tool<'_>) -> auriga_harness_api::DisplayFacts {
    auriga_harness_api::DisplayFacts {
        call_id: tool.id.map(str::to_owned),
        category: tool.category.map(redact_sensitive_text),
        status: tool.status.map(redact_sensitive_text),
        target: tool.title.map(redact_sensitive_text),
        exit_code: tool.exit_code,
        input: tool.input.map(redact_sensitive_text),
        output: tool.output.map(redact_sensitive_text),
        ..Default::default()
    }
}

pub(crate) fn translate_acp_update(
    val: &Update,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> Option<HarnessStreamEvent> {
    if let Some(plan) = val.plan() {
        if plan.markdown {
            tracing::debug!(
                item_count = plan.items.len(),
                has_title = plan.title.is_some(),
                "acp_plan_checklist_markdown_mapped"
            );
        } else {
            tracing::debug!(
                item_count = plan.items.len(),
                has_title = plan.title.is_some(),
                "acp_plan_checklist_mapped"
            );
        }
        return Some(HarnessStreamEvent::PlanChecklist {
            subagent_session_id: scope_sub.map(str::to_owned),
            payload: plan_payload(plan),
        });
    }
    let update_kind = val.kind();
    let kind = match update_kind {
        UpdateKind::Thought | UpdateKind::Plan => TimelineItemKind::ReasoningBlock,
        UpdateKind::Tool => TimelineItemKind::ToolCall,
        UpdateKind::User => TimelineItemKind::UserPrompt,
        UpdateKind::Unknown => TimelineItemKind::Unknown,
        _ => TimelineItemKind::AssistantMessage,
    };
    let text = val.text();
    if kind == TimelineItemKind::Unknown && text.is_none() {
        return None;
    }
    let is_complete = val.complete().unwrap_or(false);
    let tool = (kind == TimelineItemKind::ToolCall).then(|| val.tool());
    let tool_id = tool.as_ref().and_then(|t| t.id);
    let item_key = if let Some(id) = tool_id {
        format!("tool_call:{id}")
    } else if let Some(id) = val.message_id() {
        let prefix = match kind {
            TimelineItemKind::ReasoningBlock => "agent_thought",
            TimelineItemKind::Unknown => "unknown_message",
            _ => "agent_message",
        };
        format!("{prefix}:{id}")
    } else if let Some(key) = val.item_key() {
        if kind == TimelineItemKind::Unknown {
            format!("unknown_item:{key}")
        } else {
            key.to_owned()
        }
    } else if kind == TimelineItemKind::AssistantMessage {
        "assistant_stream".to_owned()
    } else {
        *seq_counter = seq_counter.wrapping_add(1);
        format!("item_{seq_counter}")
    };

    let merge_mode = if val.replaces() {
        DeltaMergeMode::Replace
    } else {
        DeltaMergeMode::Append
    };

    let display = match kind {
        TimelineItemKind::ReasoningBlock => Some(Box::new(auriga_harness_api::DisplayFacts {
            reasoning_source: Some(if update_kind == UpdateKind::Thought {
                auriga_harness_api::ReasoningSource::Text
            } else {
                auriga_harness_api::ReasoningSource::Unknown
            }),
            ..Default::default()
        })),
        TimelineItemKind::ToolCall => tool.as_ref().map(tool_display).map(Box::new),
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
    let limit = budget.max_outgoing_frame_bytes.min(MAX_ACP_LINE_BYTES);
    let mut params = SessionPromptParams {
        session_id: native_session_id.to_owned(),
        prompt: vec![input::text(text).map_err(|_| DriverError::InvalidRequest)?],
        extra: std::collections::BTreeMap::new(),
    };
    let base_len = params
        .budgeted_frame_len(limit)
        .map_err(|_| DriverError::InvalidRequest)?;
    if attachment_blob_ids.is_empty() {
        return Ok(params.prompt);
    }

    let Some(access_guard) = access_guard else {
        return Err(DriverError::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(DriverError::InvalidRequest);
    };

    let mut remaining_frame_budget = limit - base_len;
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
        params.prompt.push(block);
    }

    params
        .budgeted_frame_len(limit)
        .map_err(|_| DriverError::InvalidRequest)?;
    Ok(params.prompt)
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
        if est_b64 < remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            let encoded = BASE64_STANDARD.encode(&bytes);
            let block =
                acp_input::image(mime, &encoded).map_err(|_| DriverError::InvalidRequest)?;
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
        if len_usize < remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            match std::str::from_utf8(&bytes) {
                Ok(utf8_text) => {
                    let uri = path_to_file_uri(path)?;
                    let block = acp_input::text_resource(&uri, mime, utf8_text)
                        .map_err(|_| DriverError::InvalidRequest)?;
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
    acp_input::resource_link(&uri, blob_id, mime, len).map_err(|_| DriverError::InvalidRequest)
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
    fn unknown_text_keeps_its_kind_and_does_not_join_assistant_messages() {
        let mut seq = 0;
        let mut project = |json: &str| {
            let event = update_event("root", json);
            let update = Update::parse(&event.update).unwrap();
            translate_acp_update(&update, None, &mut seq)
        };
        let Some(HarnessStreamEvent::Delta {
            kind,
            text_delta,
            item_key,
            ..
        }) = project(
            r#"{"sessionUpdate":"future_message","messageId":"m","content":{"type":"text","text":"字🚀\r\n\t  "}}"#,
        )
        else {
            panic!("missing public text")
        };
        assert_eq!(kind, TimelineItemKind::Unknown);
        assert_eq!(text_delta.as_deref(), Some("字🚀\r\n\t  "));
        for message in [
            r#"{"sessionUpdate":"agent_message","messageId":"m","text":"a"}"#,
            r#"{"sessionUpdate":"agent_message_chunk","messageId":"m","text":"b"}"#,
        ] {
            let Some(HarnessStreamEvent::Delta {
                kind,
                item_key: assistant_key,
                ..
            }) = project(message)
            else {
                panic!("missing assistant text")
            };
            assert_eq!(kind, TimelineItemKind::AssistantMessage);
            assert_eq!(assistant_key, "agent_message:m");
            assert_ne!(assistant_key, item_key);
        }
        let Some(HarnessStreamEvent::Delta { item_key, .. }) = project(
            r#"{"sessionUpdate":"future_message","itemKey":"assistant_stream","text":"x"}"#,
        ) else {
            panic!("missing keyed text")
        };
        assert_ne!(item_key, "assistant_stream");
        assert!(
            project(r#"{"sessionUpdate":"future_message","rawInput":"private","isComplete":true}"#)
                .is_none()
        );
    }

    #[test]
    fn trns_034_raw_tool_fields_do_not_forward_private_objects() {
        let event = update_event(
            "root",
            r#"{"toolCallId":"id","rawInput":{"input":"foo","env":"private"},"rawOutput":{"output":"bar","token":"private"},"exitCode":12}"#,
        );
        let update = Update::parse(&event.update).unwrap();
        let facts = super::tool_display(&update.tool());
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
        assert!(
            auriga_harness_protocol::engines::acp::update::Delegation::probe(
                &update_event("root-1", &big_ansi).update,
                "root-1"
            )
            .is_none()
        );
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
        assert!(
            auriga_harness_protocol::engines::acp::update::Delegation::probe(
                &update_event("root-1", &dup_overwrite).update,
                "root-1"
            )
            .is_some()
        );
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
