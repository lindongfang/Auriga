//! 标准 ACP 历史加载（`session/load`）非阻塞排水与时间线预览条目映射。

use super::dialect::{
    delegation_parent, subagent_id, translate_acp_update, translate_subagent_delegated,
};
use crate::logging::redact_sensitive_text;
use crate::model::{ExternalPreviewBudget, ExternalPreviewEntry, HarnessStreamEvent};
use crate::model::{PlanChecklistItemStatus, SubagentStatus, TimelineItemKind};
use auriga_harness_protocol::{
    AcpConnection, AcpDriverError, AcpUpdateEvent, DriverErrorHint, SessionLoadParams,
};
use serde_json::Value;
use std::collections::HashSet;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_preview_load_loop(
    conn: &AcpConnection,
    update_rx: &mut mpsc::Receiver<AcpUpdateEvent>,
    load_params: &SessionLoadParams,
    shutdown_token: &CancellationToken,
    tracker: &mut PreviewScopeTracker,
    seq_counter: &mut u64,
    collector: &mut ExternalPreviewBudget,
) -> (Result<(), AcpDriverError>, bool) {
    let mut rx_open = true;
    let mut shutdown_cancelled = false;
    let load_res = {
        let mut load_fut = std::pin::pin!(conn.session_load(load_params));
        // 防死锁关键：connect_acp 内部 update_tx 为有界 256 槽同步通道，
        // 必须在 session_load 执行期间并发读取 update_rx 并于返回后排空尾部通知；
        // 即使预览预算已触顶也必须继续排空通道，确保只读连接可安全归还连接池。
        loop {
            tokio::select! {
                biased;
                () = shutdown_token.cancelled() => {
                    shutdown_cancelled = true;
                    break Err(AcpDriverError::TransportClosed {
                        hint: DriverErrorHint::None,
                        stderr_summary: None,
                    });
                }
                res = &mut load_fut => break res,
                maybe_u = update_rx.recv(), if rx_open => {
                    if let Some(u) = maybe_u {
                        if !collector.should_drop_remaining()
                            && let Some(entry) = translate_update_to_preview(&u, tracker, seq_counter)
                        {
                            let _ = collector.push(entry);
                        }
                    } else {
                        rx_open = false;
                    }
                }
            }
        }
    };
    if rx_open && !shutdown_cancelled {
        rx_open = drain_update_rx_nonblocking(update_rx, |u| {
            if !collector.should_drop_remaining()
                && let Some(entry) = translate_update_to_preview(&u, tracker, seq_counter)
            {
                let _ = collector.push(entry);
            }
        });
    }
    (load_res.map(|_| ()), rx_open)
}

pub(crate) fn drain_update_rx_nonblocking<F>(
    update_rx: &mut mpsc::Receiver<AcpUpdateEvent>,
    mut on_event: F,
) -> bool
where
    F: FnMut(AcpUpdateEvent),
{
    loop {
        match update_rx.try_recv() {
            Ok(event) => on_event(event),
            Err(mpsc::error::TryRecvError::Empty) => return true,
            Err(mpsc::error::TryRecvError::Disconnected) => return false,
        }
    }
}

pub(crate) struct PreviewScopeTracker {
    root_native_id: String,
    known_subagents: HashSet<String>,
}

impl PreviewScopeTracker {
    pub(crate) fn new(root_native_id: String) -> Self {
        Self {
            root_native_id,
            known_subagents: HashSet::new(),
        }
    }

    fn register_delegation(&mut self, child: &str, parent: &str) -> bool {
        if child.trim().is_empty() || parent.trim().is_empty() {
            return false;
        }
        if child == self.root_native_id || child == parent {
            return false;
        }
        if parent != self.root_native_id && !self.known_subagents.contains(parent) {
            return false;
        }
        self.known_subagents.insert(child.to_owned());
        true
    }
}

pub(crate) fn translate_update_to_preview(
    event: &AcpUpdateEvent,
    tracker: &mut PreviewScopeTracker,
    seq_counter: &mut u64,
) -> Option<ExternalPreviewEntry> {
    let event_sid = event.session_id.trim();
    if event_sid.is_empty() {
        return None;
    }
    let scope_sub = if event_sid == tracker.root_native_id {
        None
    } else if tracker.known_subagents.contains(event_sid) {
        Some(event_sid)
    } else {
        return None;
    };
    let Ok(val) = serde_json::from_str::<Value>(event.update.get()) else {
        return None;
    };
    let update_kind = val.get("sessionUpdate").and_then(Value::as_str);
    if matches!(update_kind, Some("state_update" | "subagent_turn_finished")) {
        return None;
    }
    let mapped = if update_kind == Some("subagent_delegated") {
        let child = subagent_id(&val)?;
        let parent = delegation_parent(&val, event_sid);
        if !tracker.register_delegation(child, parent) {
            return None;
        }
        translate_subagent_delegated(&val, Some(child), parent, scope_sub, seq_counter)
    } else {
        translate_acp_update(&val, update_kind, scope_sub, seq_counter)?
    };
    match mapped {
        HarnessStreamEvent::Delta {
            kind,
            is_complete,
            text_delta,
            subagent_session_id,
            ..
        } => Some(ExternalPreviewEntry {
            kind,
            text: redact_sensitive_text(&text_delta.unwrap_or_default()),
            is_complete,
            subagent_session_id,
        }),
        HarnessStreamEvent::SubagentDelegated {
            subagent_session_id,
            title,
            status,
            ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::SubagentDelegation,
            text: title,
            is_complete: !matches!(status, SubagentStatus::Running),
            subagent_session_id: Some(subagent_session_id),
        }),
        HarnessStreamEvent::PlanChecklist {
            subagent_session_id,
            payload,
        } => {
            let summary = payload
                .items
                .iter()
                .map(|item| {
                    let mark = match item.status {
                        PlanChecklistItemStatus::Completed => "[x]",
                        PlanChecklistItemStatus::InProgress => "[~]",
                        PlanChecklistItemStatus::Pending | PlanChecklistItemStatus::Unknown => {
                            "[ ]"
                        }
                    };
                    format!("{mark} {}", redact_sensitive_text(&item.text))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let is_complete = !payload.items.is_empty()
                && payload
                    .items
                    .iter()
                    .all(|item| item.status == PlanChecklistItemStatus::Completed);
            Some(ExternalPreviewEntry {
                kind: TimelineItemKind::PlanChecklist,
                text: summary,
                is_complete,
                subagent_session_id,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::dialect::{tests::update_event, translate_acp_update};
    use super::*;
    use crate::model::HarnessStreamEvent;
    #[test]
    fn sess_016_preview_scope_tracker_isolates_cross_session_and_rejects_self_loops() {
        let mut tracker = PreviewScopeTracker::new("ext-b".to_owned());
        let mut seq = 0_u64;

        // 1) 空白、前次会话 A、未声明第三方 session_id 均必须丢弃。
        for noise_sid in ["", "   ", "ext-a", "ext-stranger"] {
            let ev = update_event(
                noise_sid,
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"leak"}}"#,
            );
            assert!(
                translate_update_to_preview(&ev, &mut tracker, &mut seq).is_none(),
                "跨会话或空白 session_id 不得泄露：{noise_sid}"
            );
        }

        // 2) 自环、缺少 child 或非法未声明父节点的 subagent_delegated 必须直接丢弃返回 None。
        for bad_deleg in [
            r#"{"sessionUpdate":"subagent_delegated","title":"missing child"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"ext-b","parentSessionId":"ext-b"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-self","parentSessionId":"sub-self"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-bad-parent","parentSessionId":"unknown-parent"}"#,
        ] {
            let ev = update_event("ext-b", bad_deleg);
            assert!(
                translate_update_to_preview(&ev, &mut tracker, &mut seq).is_none(),
                "自环或非法父节点委派必须直接丢弃：{bad_deleg}"
            );
        }
        assert!(tracker.known_subagents.is_empty());

        // 3) 合法委派注册子会话，且后续该子会话输出与嵌套委派被准确放行。
        let deleg = translate_update_to_preview(
            &update_event(
                "ext-b",
                r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-1","parentSessionId":"ext-b","title":"Research","status":"running"}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("合法委派必须保留");
        assert_eq!(deleg.kind, TimelineItemKind::SubagentDelegation);
        assert_eq!(deleg.subagent_session_id.as_deref(), Some("sub-1"));

        let child_msg = translate_update_to_preview(
            &update_event(
                "sub-1",
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"sub-reply"}}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("已委派子会话消息必须放行");
        assert_eq!(child_msg.subagent_session_id.as_deref(), Some("sub-1"));
        assert_eq!(child_msg.text, "sub-reply");

        let root_msg = translate_update_to_preview(
            &update_event(
                "ext-b",
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"root-reply"}}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("根会话消息必须放行");
        assert_eq!(root_msg.subagent_session_id, None);
        assert_eq!(root_msg.text, "root-reply");
    }

    #[test]
    fn sess_016_try_recv_nonblocking_drain() {
        let (tx, mut rx) = mpsc::channel::<AcpUpdateEvent>(8);
        tx.try_send(update_event(
            "ext-b",
            r#"{"sessionUpdate":"agent_message_chunk","text":"stale"}"#,
        ))
        .expect("send stale");
        let mut drained = Vec::new();
        assert!(drain_update_rx_nonblocking(&mut rx, |u| drained.push(u)));
        assert_eq!(drained.len(), 1);
        assert!(drain_update_rx_nonblocking(&mut rx, |_| {}));
        drop(tx);
        assert!(!drain_update_rx_nonblocking(&mut rx, |_| {}));
    }

    #[test]
    fn acp_042_translate_update_to_preview_maps_plan_checklist_and_redacts() {
        let mut tracker = PreviewScopeTracker::new("ext-plan".to_owned());
        let mut seq = 0_u64;
        let ev = update_event(
            "ext-plan",
            r#"{"sessionUpdate":"plan_update","plan":{"title":"Secret","entries":[{"content":"Bearer sk-1234567890abcdef","status":"completed"},{"content":"检查配置","status":"in_progress"}]}}"#,
        );
        let preview =
            translate_update_to_preview(&ev, &mut tracker, &mut seq).expect("preview entry");
        assert_eq!(preview.kind, TimelineItemKind::PlanChecklist);
        assert!(!preview.is_complete);
        assert!(preview.text.contains("[x] "), "预览缺少已完成项");
        assert!(preview.text.contains("[~] 检查配置"), "预览缺少进行中条目");
        assert!(
            !preview.text.contains("sk-1234567890abcdef"),
            "预览含敏感内容"
        );
    }

    #[test]
    fn acp_042_plain_text_plan_update_falls_back_to_reasoning_block() {
        for update_kind in ["plan", "plan_update"] {
            let payload: Value = serde_json::from_str(&format!(
                r#"{{"sessionUpdate":"{update_kind}","text":"plain plan note"}}"#
            ))
            .expect("json");
            let mut seq = 0_u64;
            let event = translate_acp_update(&payload, Some(update_kind), None, &mut seq);
            match event {
                Some(HarnessStreamEvent::Delta {
                    kind, text_delta, ..
                }) => {
                    assert_eq!(kind, TimelineItemKind::ReasoningBlock);
                    assert_eq!(text_delta.as_deref(), Some("plain plan note"));
                }
                other => panic!("预期 {update_kind} 回退为 ReasoningBlock，实际：{other:?}"),
            }
        }
    }
}
