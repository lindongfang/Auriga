use super::{
    ActorContext, Arc, ContractErrorCategory, DeltaMergeMode, DiagnosticNoticeKind, Digest,
    DispatchPromptError, FileDiffEntry, FileDiffPayload, HarnessFileDiffItem, HarnessStreamEvent,
    MAX_FRAME_DIFF_PREVIEW_BYTES, MAX_SINGLE_DIFF_PREVIEW_BYTES, PlanChecklistItemStatus, Sha256,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineItemKind,
    bound_plan_checklist_payload, truncate_diff_utf8_prefix,
};

impl ActorContext {
    #[allow(clippy::too_many_lines)]
    pub(super) async fn handle_harness_event(&mut self, event: HarnessStreamEvent) {
        if self.active_run_id.is_none()
            && matches!(
                &event,
                HarnessStreamEvent::Delta {
                    background: false,
                    ..
                } | HarnessStreamEvent::TurnStarted { .. }
                    | HarnessStreamEvent::TurnFinished { .. }
                    | HarnessStreamEvent::FileDiff { .. }
                    | HarnessStreamEvent::TurnUsage { .. }
                    | HarnessStreamEvent::PlanChecklist { .. }
                    | HarnessStreamEvent::SubagentDelegated { .. }
                    | HarnessStreamEvent::SubagentTurnFinished { .. }
            )
        {
            return;
        }
        match event {
            HarnessStreamEvent::TurnStarted { native_turn_id } => {
                if !native_turn_id.trim().is_empty() {
                    self.current_turn_native_id = Some(native_turn_id.clone());
                    self.turn_anchors
                        .insert(self.turn_index, native_turn_id.clone());
                    self.snapshot_sink.record_turn_anchor(
                        &self.session_id,
                        self.sequencer.generation(),
                        self.turn_index,
                        &native_turn_id,
                    );
                }
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::Delta {
                background,
                display,
                item_key,
                subagent_session_id,
                kind,
                is_complete,
                merge_mode,
                text_delta,
            } => {
                self.handle_stream_delta(
                    !background && self.active_run_id.is_some(),
                    display,
                    &item_key,
                    subagent_session_id,
                    kind,
                    is_complete,
                    merge_mode,
                    text_delta,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::FileDiff {
                item_key,
                item_id,
                files,
                is_complete,
            } => {
                self.handle_harness_file_diff(item_key, item_id, files, is_complete)
                    .await;
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnUsage { usage } => {
                let turn_index = self.turn_index;
                let scoped_key = format!("t{turn_index}:usage");
                self.emit_delta(
                    Some(&scoped_key),
                    TimelineDelta {
                        display: None,
                        item_key: scoped_key.clone(),
                        kind: TimelineItemKind::TurnUsage,
                        turn_index,
                        is_complete: true,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: Some(usage),
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                    DeltaMergeMode::Replace,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::PlanChecklist {
                subagent_session_id,
                payload,
            } => {
                let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
                let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
                    let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
                    (sub_turn, format!("sub:{sub}:t{sub_turn}:plan"))
                } else {
                    let root_turn = self.turn_index;
                    (root_turn, format!("t{root_turn}:plan"))
                };
                let bounded = bound_plan_checklist_payload(payload);
                let is_complete = !bounded.items.is_empty()
                    && bounded
                        .items
                        .iter()
                        .all(|item| item.status == PlanChecklistItemStatus::Completed);
                self.emit_delta(
                    Some(&scoped_key),
                    TimelineDelta {
                        display: None,
                        item_key: scoped_key.clone(),
                        kind: TimelineItemKind::PlanChecklist,
                        turn_index,
                        is_complete,
                        text_delta: None,
                        subagent_session_id: norm_sub,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: Some(bounded),
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                    DeltaMergeMode::Replace,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::SubagentDelegated {
                delegation_id,
                subagent_session_id,
                parent_session_id,
                parent_tool_call_id,
                title,
                status,
            } => {
                self.handle_subagent_delegated(
                    delegation_id,
                    subagent_session_id,
                    parent_session_id,
                    parent_tool_call_id,
                    title,
                    status,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id,
                stop_reason,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.handle_subagent_turn_finished(&subagent_session_id, &stop_reason);
            }
            HarnessStreamEvent::PermissionRequested(req) => {
                self.clear_idle_warning();
                self.handle_permission_requested(req);
            }
            HarnessStreamEvent::PermissionCancelled { approval_id } => {
                if let Some(pending) = self.pending_approvals.remove(&approval_id) {
                    self.fail_close_single_pending(pending);
                    self.attention
                        .resolve_pending_approval(&self.session_id, &approval_id);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::ElicitationRequested(req) => {
                self.clear_idle_warning();
                self.handle_elicitation_requested(req);
            }
            HarnessStreamEvent::ElicitationCancelled { elicitation_id } => {
                if let Some(pending) = self.elicitations.take_pending(&elicitation_id) {
                    self.fail_close_single_elicitation(pending);
                    self.attention
                        .resolve_pending_elicitation(&self.session_id, &elicitation_id);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id,
                method,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.emit_diagnostic_notice(
                    DiagnosticNoticeKind::UnsupportedReverseRequest,
                    Some(method),
                    "底层 Harness 发起了当前尚未支持的反向交互请求，已返回未实现（-32601）且未中断当前会话。"
                        .to_owned(),
                    subagent_session_id,
                );
            }
            HarnessStreamEvent::BlockedExternalUrlAuth {
                subagent_session_id,
                summary,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.emit_diagnostic_notice(
                    DiagnosticNoticeKind::BlockedExternalUrlAuth,
                    Some("elicitation/create".to_owned()),
                    summary,
                    subagent_session_id,
                );
            }
            HarnessStreamEvent::TurnIdleWarning { warning } => {
                if self.active_run_id.is_some()
                    && self.pending_approvals.is_empty()
                    && self.elicitations.is_empty()
                    && self.idle_warning != Some(warning)
                {
                    self.idle_warning = Some(warning);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnIdleWarningCleared => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnFinished { stop_reason } => {
                self.clear_idle_warning();
                self.handle_harness_turn_finished(&stop_reason).await;
            }
            HarnessStreamEvent::Failed { category, message } => {
                self.clear_idle_warning();
                self.current_turn_native_id = None;
                self.fail_close_pending_approvals_for_failure();
                self.fail_close_pending_elicitations_for_failure();
                self.attention.transition_session_failed(&self.session_id);
                self.emit_failed_delta(category, message, self.active_run_id.is_some());
                self.advance_turn_past_active();
                self.drain_queued_prompts_as_cancelled();
                self.release_hot();
                self.harness = None;
                self.harness_events = None;
                self.sync_live_state_and_bump_watch();
            }
        }
        self.touch_activity();
    }

    async fn handle_harness_file_diff(
        &mut self,
        item_key: String,
        item_id: String,
        files: Vec<HarnessFileDiffItem>,
        is_complete: bool,
    ) {
        let turn_index = self.turn_index;
        let scoped_key = format!("t{turn_index}:{item_key}");
        let mut remaining_frame_budget = MAX_FRAME_DIFF_PREVIEW_BYTES;
        let mut total_raw_bytes = 0_u64;
        let mut out_entries = Vec::with_capacity(files.len());

        for item in files {
            let raw_bytes = item.diff.as_bytes();
            let raw_len = u64::try_from(raw_bytes.len()).unwrap_or(u64::MAX);
            total_raw_bytes = total_raw_bytes.saturating_add(raw_len);
            let allowed = MAX_SINGLE_DIFF_PREVIEW_BYTES.min(remaining_frame_budget);
            let (preview, truncated, diff_blob_id) = if raw_bytes.len() > allowed {
                let preview = truncate_diff_utf8_prefix(&item.diff, allowed).to_owned();
                let digest_hex = format!("{:x}", Sha256::digest(raw_bytes));
                let df_id = format!("df-{}", &digest_hex[..32]);
                let blob_lease = Arc::clone(&self.blob_lease);
                let sid = self.session_id.clone();
                let df_clone = df_id.clone();
                let diff_bytes = raw_bytes.to_vec();
                let persisted = tokio::task::spawn_blocking(move || {
                    blob_lease.put_session_readonly_blob(
                        &df_clone,
                        &sid,
                        "text/plain; charset=utf-8",
                        &diff_bytes,
                    )
                })
                .await
                .is_ok_and(|res| res.is_ok());
                (preview, true, persisted.then_some(df_id))
            } else {
                (item.diff, false, None)
            };
            remaining_frame_budget = remaining_frame_budget.saturating_sub(preview.len());
            out_entries.push(FileDiffEntry {
                path: item.path,
                kind: item.kind,
                move_path: item.move_path,
                byte_len: raw_len,
                preview,
                truncated,
                diff_blob_id,
            });
        }

        let payload = FileDiffPayload {
            item_id,
            files: out_entries,
            total_raw_bytes,
        };
        self.emit_delta(
            Some(&scoped_key),
            TimelineDelta {
                display: None,
                item_key: scoped_key.clone(),
                kind: TimelineItemKind::FileDiff,
                turn_index,
                is_complete,
                text_delta: None,
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: Some(payload),
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
    }

    async fn handle_harness_turn_finished(&mut self, stop_reason: &str) {
        self.fail_close_pending_approvals();
        self.fail_close_pending_elicitations();
        self.current_turn_native_id = None;
        let turn_index = self.turn_index;
        let end_key = format!("t{turn_index}:turn_end");
        self.emit_with_notification(
            Some(&end_key),
            TimelineDelta {
                display: None,
                item_key: end_key.clone(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index,
                is_complete: true,
                text_delta: if stop_reason == "cancelled" {
                    Some(String::new())
                } else {
                    None
                },
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Append,
            (stop_reason != "cancelled" && self.active_run_id.is_some())
                .then_some(auriga_protocol::ExtensionKind::TurnCompleted),
        );
        self.active_run_id = None;
        self.advance_turn_past_active();
        if let Some(next) = self.queued_prompts.pop_front() {
            // 排队提示词在入队时已完成原子认领，出队派发传入 claim_owner = None 跳过二次认领。
            let fallback = next.clone();
            if let Err(err) = self
                .dispatch_prompt_now(
                    &next.run_id,
                    next.text,
                    next.attachment_blob_ids,
                    next.options,
                    None,
                )
                .await
            {
                match err {
                    DispatchPromptError::BeforeUserPrompt(cat) => {
                        self.queued_prompts.push_front(fallback);
                        self.drain_queued_prompts_as_cancelled();
                        self.emit_failed_delta(cat.into(), "派发排队提示词失败".to_owned(), true);
                        self.turn_index = self.turn_index.saturating_add(1);
                    }
                    DispatchPromptError::AfterUserPrompt(cat) => {
                        self.emit_failed_delta(cat, "派发排队提示词失败".to_owned(), true);
                        self.turn_index = self.turn_index.saturating_add(1);
                        self.drain_queued_prompts_as_cancelled();
                    }
                }
                self.attention.transition_session_failed(&self.session_id);
            }
        } else if self.is_dirty {
            self.is_dirty = !self.snapshot_sink.try_flush_clean(
                &self.session_id,
                self.sequencer.generation(),
                self.sequencer.current_watermark().last_event_seq(),
            );
        }
        self.sync_live_state_and_bump_watch();
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_stream_delta(
        &mut self,
        attached: bool,
        display: Option<Box<auriga_protocol::DisplayFacts>>,
        item_key: &str,
        subagent_session_id: Option<String>,
        kind: TimelineItemKind,
        is_complete: bool,
        merge_mode: DeltaMergeMode,
        text_delta: Option<String>,
    ) {
        let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
        let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
            let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
            (sub_turn, format!("sub:{sub}:t{sub_turn}:{item_key}"))
        } else {
            let root_turn = self.turn_index;
            (root_turn, format!("t{root_turn}:{item_key}"))
        };
        // 标准 ACP 在本地提示词之外也可能有自主活动。允许实时观察，不能把无运行身份的片段写入下一轮。
        let scoped_key = if attached {
            scoped_key
        } else {
            format!("background:{scoped_key}")
        };
        self.emit_projection(
            Some(&scoped_key),
            TimelineDelta {
                display,
                item_key: scoped_key.clone(),
                kind,
                turn_index,
                is_complete,
                text_delta,
                subagent_session_id: norm_sub,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            merge_mode,
            None,
            attached,
        );
    }

    fn handle_subagent_delegated(
        &mut self,
        delegation_id: String,
        subagent_session_id: String,
        parent_session_id: String,
        parent_tool_call_id: Option<String>,
        title: String,
        status: SubagentStatus,
    ) {
        if delegation_id.trim().is_empty() || subagent_session_id.trim().is_empty() {
            return;
        }
        // 将根原生 ID 与空白 parent_session_id 归一化为根主会话逻辑 ID，确保侧表检索命中。
        let norm_parent = if parent_session_id.trim().is_empty()
            || self.native_session_id.as_deref() == Some(parent_session_id.as_str())
        {
            self.session_id.clone()
        } else {
            parent_session_id
        };
        self.subagent_turns
            .entry(subagent_session_id.clone())
            .or_insert(0);

        let (scope_sub, scope_turn) = if norm_parent == self.session_id {
            (None, self.turn_index)
        } else {
            let p_turn = *self.subagent_turns.get(&norm_parent).unwrap_or(&0);
            (Some(norm_parent.clone()), p_turn)
        };

        let item_key = format!("delegation:{delegation_id}");
        let is_complete = matches!(
            status,
            SubagentStatus::Completed | SubagentStatus::Failed | SubagentStatus::Cancelled
        );
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                display: None,
                item_key: item_key.clone(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: scope_turn,
                is_complete,
                text_delta: Some(title.clone()),
                subagent_session_id: scope_sub,
                delegation: Some(SubagentDelegationPayload {
                    delegation_id,
                    subagent_session_id,
                    parent_session_id: norm_parent,
                    parent_tool_call_id,
                    title,
                    status,
                }),
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
    }

    fn handle_subagent_turn_finished(&mut self, subagent_session_id: &str, stop_reason: &str) {
        if subagent_session_id.trim().is_empty() {
            return;
        }
        self.fail_close_subagent_approvals(subagent_session_id);
        self.fail_close_subagent_elicitations(subagent_session_id);
        let sub_turn = *self.subagent_turns.get(subagent_session_id).unwrap_or(&0);
        let end_key = format!("sub:{subagent_session_id}:t{sub_turn}:turn_end");
        self.emit_delta(
            Some(&end_key),
            TimelineDelta {
                display: None,
                item_key: end_key.clone(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index: sub_turn,
                is_complete: true,
                text_delta: if stop_reason == "cancelled" {
                    Some(String::new())
                } else {
                    None
                },
                subagent_session_id: Some(subagent_session_id.to_owned()),
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Append,
        );
        let counter = self
            .subagent_turns
            .entry(subagent_session_id.to_owned())
            .or_insert(0);
        *counter = counter.saturating_add(1);
        self.sync_live_state_and_bump_watch();
    }

    fn emit_failed_delta(
        &mut self,
        _category: ContractErrorCategory,
        message: String,
        failed_turn: bool,
    ) {
        let turn_index = self.turn_index;
        let err_key = format!("t{turn_index}:error");
        self.emit_with_notification(
            Some(&err_key),
            TimelineDelta {
                display: None,
                item_key: err_key.clone(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index,
                is_complete: true,
                text_delta: Some(message),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
            failed_turn.then_some(auriga_protocol::ExtensionKind::TurnFailed),
        );
        self.active_run_id = None;
    }
}
