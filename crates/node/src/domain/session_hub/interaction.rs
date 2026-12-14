use super::{
    APPROVAL_AUDIT_RETRY_DELAY, ActorContext, ApprovalAuditDecision, ApprovalAuditRecord,
    ApprovalCardPayload, ApprovalCardStatus, ApprovalDecidedResult, ApprovalSourceChannel, Arc,
    ContractErrorCategory, ControlStoreError, DeltaMergeMode, DiagnosticNoticeKind,
    DiagnosticNoticePayload, Duration, ElicitationCardStatus, ElicitationDecisionInput,
    ElicitationMode, ElicitationOpenUrlResult, ElicitationRespondedResult,
    HarnessElicitationDecision, HarnessElicitationRequest, HarnessPermissionDecision,
    HarnessPermissionRequest, PendingApproval, PendingElicitation, PermissionDecisionInput,
    STORE_BRIDGE_TIMEOUT, TimelineDelta, TimelineItemKind, build_elicitation_timeline_delta,
    current_unix_ms, oneshot, to_wire_options,
};

impl ActorContext {
    #[allow(clippy::too_many_lines)]
    pub(super) async fn handle_approval_decide(
        &mut self,
        approval_id: String,
        decision: PermissionDecisionInput,
        source_channel: ApprovalSourceChannel,
        source_actor: String,
    ) -> Result<ApprovalDecidedResult, ContractErrorCategory> {
        let Some(pending_ref) = (!approval_id.trim().is_empty())
            .then(|| self.pending_approvals.get(&approval_id))
            .flatten()
            .filter(|pending| !pending.responder.is_closed())
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        let (selected_option_id, harness_decision, card_status) = match decision {
            PermissionDecisionInput::Selected { option_id } => {
                let Some(matched) = pending_ref
                    .options
                    .iter()
                    .find(|opt| opt.option_id == option_id)
                else {
                    // 伪造或不存在的 optionId 绝不消费待决审批。
                    return Err(ContractErrorCategory::InvalidRequest);
                };
                (
                    Some(matched.option_id.clone()),
                    HarnessPermissionDecision::Selected {
                        option_id_raw_json: matched.option_id_raw_json.clone(),
                    },
                    ApprovalCardStatus::Approved,
                )
            }
            PermissionDecisionInput::Cancelled => (
                None,
                HarnessPermissionDecision::Cancelled,
                ApprovalCardStatus::Cancelled,
            ),
        };

        if self
            .approval_audit_finalizer
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return Err(ContractErrorCategory::InternalUnavailable);
        }

        // 回送之前持久化来源和拟议裁决。只有驱动回执才能确定最终审计结果。
        let audit_record = ApprovalAuditRecord {
            session_id: self.session_id.clone(),
            subagent_session_id: pending_ref.subagent_session_id.clone(),
            approval_id: approval_id.clone(),
            decision: ApprovalAuditDecision::Prepared,
            selected_option_id: selected_option_id.clone(),
            source_channel,
            source_actor,
            decided_at_ms: current_unix_ms(),
        };
        self.prepare_approval_audit(audit_record).await?;

        let Some(pending) = self.pending_approvals.remove(&approval_id) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        self.attention
            .resolve_pending_approval(&self.session_id, &approval_id);
        let delivered = pending.responder.send(harness_decision).is_ok()
            && pending.response_committed.await.unwrap_or(false);
        let (status, selected_option_id) = if delivered {
            (card_status, selected_option_id)
        } else {
            (ApprovalCardStatus::Cancelled, None)
        };
        self.finalize_approval_audit(approval_id.clone(), delivered)
            .await;

        let item_key = format!("approval:{}", pending.approval_id);
        let card = ApprovalCardPayload {
            approval_id: pending.approval_id.clone(),
            tool_call_id: pending.tool_call_id,
            tool_name: pending.tool_name,
            status,
            selected_option_id,
            options: to_wire_options(&pending.options),
            subagent_session_id: pending.subagent_session_id.clone(),
        };
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                display: None,
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index: pending.turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: pending.subagent_session_id,
                delegation: None,
                approval_card: Some(card),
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
        self.sync_live_state_and_bump_watch();
        self.touch_activity();
        if !delivered {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        Ok(ApprovalDecidedResult {
            session_id: self.session_id.clone(),
            approval_id,
            applied: true,
        })
    }

    pub(super) async fn handle_elicitation_respond(
        &mut self,
        elicitation_id: String,
        decision: ElicitationDecisionInput,
        is_local_owner: bool,
    ) -> Result<ElicitationRespondedResult, ContractErrorCategory> {
        let validated =
            self.elicitations
                .prepare_decision(&elicitation_id, decision, is_local_owner)?;
        let Some(pending) = self.elicitations.take_for_resolution(&elicitation_id) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        self.attention
            .resolve_pending_elicitation(&self.session_id, &pending.elicitation_id);
        let delivered = pending.responder.send(validated.harness_decision).is_ok()
            && pending.response_committed.await.unwrap_or(false);
        let (status, submitted_answer) = if delivered {
            (validated.target_status, validated.submitted_answer)
        } else {
            (ElicitationCardStatus::Cancelled, None)
        };
        let (item_key, delta) = build_elicitation_timeline_delta(
            &pending.elicitation_id,
            pending.mode,
            pending.subagent_session_id,
            pending.questions,
            pending.allow_custom_input,
            pending.url_auth_wire,
            status,
            submitted_answer,
            pending.turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
        self.sync_live_state_and_bump_watch();
        self.touch_activity();
        if !delivered {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        Ok(ElicitationRespondedResult {
            session_id: self.session_id.clone(),
            elicitation_id: pending.elicitation_id,
            status,
        })
    }

    pub(super) async fn handle_elicitation_open_url(
        &mut self,
        elicitation_id: String,
    ) -> Result<ElicitationOpenUrlResult, ContractErrorCategory> {
        let raw_url = self.elicitations.pending_url_for_open(&elicitation_id)?;
        let browser = Arc::clone(&self.external_browser_port);
        let bridge = tokio::task::spawn_blocking(move || browser.open_external_url(&raw_url));
        match tokio::time::timeout(Duration::from_secs(5), bridge).await {
            Ok(Ok(Ok(()))) => {
                if let Some((item_key, delta)) =
                    self.elicitations.mark_url_browser_opened(&elicitation_id)
                {
                    self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
                }
                self.sync_live_state_and_bump_watch();
                self.touch_activity();
                Ok(ElicitationOpenUrlResult {
                    session_id: self.session_id.clone(),
                    elicitation_id,
                    opened: true,
                })
            }
            Ok(Ok(Err(err))) => Err(err),
            Ok(Err(_)) | Err(_) => Err(ContractErrorCategory::InternalUnavailable),
        }
    }

    pub(super) fn emit_diagnostic_notice(
        &mut self,
        kind: DiagnosticNoticeKind,
        method: Option<String>,
        summary: String,
        subagent_session_id: Option<String>,
    ) {
        let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
        let seq = self.next_diagnostic_notice_seq;
        self.next_diagnostic_notice_seq = self.next_diagnostic_notice_seq.saturating_add(1);
        let notice_id = format!("diag-{seq}");
        let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
            let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
            (sub_turn, format!("sub:{sub}:t{sub_turn}:diag:{seq}"))
        } else {
            let root_turn = self.turn_index;
            (root_turn, format!("t{root_turn}:diag:{seq}"))
        };
        let payload = DiagnosticNoticePayload {
            notice_id,
            kind,
            method,
            summary,
            subagent_session_id: norm_sub.clone(),
        };
        self.emit_delta(
            Some(&scoped_key),
            TimelineDelta {
                display: None,
                item_key: scoped_key.clone(),
                kind: TimelineItemKind::DiagnosticNotice,
                turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: norm_sub,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: Some(payload),
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
    }

    pub(super) fn fail_close_single_pending(&mut self, pending: PendingApproval) {
        let _ = pending.responder.send(HarnessPermissionDecision::Cancelled);
        let item_key = format!("approval:{}", pending.approval_id);
        let card = ApprovalCardPayload {
            approval_id: pending.approval_id,
            tool_call_id: pending.tool_call_id,
            tool_name: pending.tool_name,
            status: ApprovalCardStatus::Cancelled,
            selected_option_id: None,
            options: to_wire_options(&pending.options),
            subagent_session_id: pending.subagent_session_id.clone(),
        };
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                display: None,
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index: pending.turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: pending.subagent_session_id,
                delegation: None,
                approval_card: Some(card),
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

    async fn prepare_approval_audit(
        &self,
        record: ApprovalAuditRecord,
    ) -> Result<(), ContractErrorCategory> {
        let store = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(move || store.record_approval_audit(record));
        tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))
    }

    async fn finalize_approval_audit(&mut self, approval_id: String, committed: bool) {
        if let Some(completed) = self.approval_audit_finalizer.take() {
            let _ = completed.await;
        }
        let store = Arc::clone(&self.control_store);
        let target = Arc::new((self.session_id.clone(), approval_id));
        let stop = self.stop_approval_audit.clone();
        let (first_attempt, attempted) = oneshot::channel();
        self.approval_audit_finalizer = Some(tokio::spawn(async move {
            let mut first_attempt = Some(first_attempt);
            loop {
                let store = Arc::clone(&store);
                let target = Arc::clone(&target);
                let result = tokio::task::spawn_blocking(move || {
                    store.finalize_approval_audit(&target.0, &target.1, committed)
                })
                .await;
                let retry = matches!(result, Ok(Err(ControlStoreError::Unavailable(_))));
                if let Some(attempt) = first_attempt.take() {
                    let _ = attempt.send(retry);
                }
                if !retry {
                    break;
                }
                tokio::select! {
                    biased;
                    () = stop.cancelled() => break,
                    () = tokio::time::sleep(APPROVAL_AUDIT_RETRY_DELAY) => {}
                }
            }
        }));
        // 常规路径在返回前定案。暂时不可写时，重试仅触及审计行。
        if matches!(
            tokio::time::timeout(STORE_BRIDGE_TIMEOUT, attempted).await,
            Ok(Ok(false))
        ) && let Some(completed) = self.approval_audit_finalizer.take()
        {
            let _ = completed.await;
        }
    }

    pub(super) fn fail_close_pending_approvals(&mut self) {
        if self.pending_approvals.is_empty() {
            return;
        }
        let drained = std::mem::take(&mut self.pending_approvals);
        for (approval_id, pending) in drained {
            self.fail_close_single_pending(pending);
            self.attention
                .resolve_pending_approval(&self.session_id, &approval_id);
        }
        self.sync_live_state_and_bump_watch();
    }

    pub(super) fn fail_close_pending_approvals_for_failure(&mut self) {
        if self.pending_approvals.is_empty() {
            return;
        }
        let drained = std::mem::take(&mut self.pending_approvals);
        for (_, pending) in drained {
            self.fail_close_single_pending(pending);
        }
    }

    pub(super) fn fail_close_subagent_approvals(&mut self, subagent_session_id: &str) {
        let matching_ids: Vec<String> = self
            .pending_approvals
            .iter()
            .filter(|(_, p)| p.subagent_session_id.as_deref() == Some(subagent_session_id))
            .map(|(id, _)| id.clone())
            .collect();
        if matching_ids.is_empty() {
            return;
        }
        for id in matching_ids {
            if let Some(pending) = self.pending_approvals.remove(&id) {
                self.fail_close_single_pending(pending);
                self.attention
                    .resolve_pending_approval(&self.session_id, &id);
            }
        }
        self.sync_live_state_and_bump_watch();
    }

    pub(super) fn fail_close_single_elicitation(&mut self, pending: PendingElicitation) {
        let _ = pending
            .responder
            .send(HarnessElicitationDecision::Cancelled);
        let (item_key, delta) = build_elicitation_timeline_delta(
            &pending.elicitation_id,
            pending.mode,
            pending.subagent_session_id,
            pending.questions,
            pending.allow_custom_input,
            pending.url_auth_wire,
            ElicitationCardStatus::Cancelled,
            None,
            pending.turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
    }

    pub(super) fn fail_close_pending_elicitations(&mut self) {
        let drained = self.elicitations.drain_all();
        if drained.is_empty() {
            return;
        }
        for pending in drained {
            let id = pending.elicitation_id.clone();
            self.fail_close_single_elicitation(pending);
            self.attention
                .resolve_pending_elicitation(&self.session_id, &id);
        }
        self.sync_live_state_and_bump_watch();
    }

    pub(super) fn fail_close_pending_elicitations_for_failure(&mut self) {
        for pending in self.elicitations.drain_all() {
            self.fail_close_single_elicitation(pending);
        }
    }

    pub(super) fn fail_close_subagent_elicitations(&mut self, subagent_session_id: &str) {
        let drained = self.elicitations.drain_subagent(subagent_session_id);
        if drained.is_empty() {
            return;
        }
        for pending in drained {
            let id = pending.elicitation_id.clone();
            self.fail_close_single_elicitation(pending);
            self.attention
                .resolve_pending_elicitation(&self.session_id, &id);
        }
        self.sync_live_state_and_bump_watch();
    }

    pub(super) fn handle_permission_requested(&mut self, req: HarnessPermissionRequest) {
        let norm_sub = req.subagent_session_id.filter(|s| !s.trim().is_empty());
        let turn_index = norm_sub.as_ref().map_or(self.turn_index, |sub| {
            *self.subagent_turns.get(sub).unwrap_or(&0)
        });
        let item_key = format!("approval:{}", req.approval_id);
        let card = ApprovalCardPayload {
            approval_id: req.approval_id.clone(),
            tool_call_id: req.tool_call_id.clone(),
            tool_name: req.tool_name.clone(),
            status: ApprovalCardStatus::Pending,
            selected_option_id: None,
            options: to_wire_options(&req.options),
            subagent_session_id: norm_sub.clone(),
        };
        self.emit_with_notification(
            Some(&item_key),
            TimelineDelta {
                display: None,
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index,
                is_complete: false,
                text_delta: Some(req.tool_name.clone()),
                subagent_session_id: norm_sub.clone(),
                delegation: None,
                approval_card: Some(card),
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
            (!self.pending_approvals.contains_key(&req.approval_id))
                .then_some(auriga_protocol::ExtensionKind::ApprovalPending),
        );
        let approval_id = req.approval_id.clone();
        self.pending_approvals.insert(
            approval_id.clone(),
            PendingApproval {
                approval_id: req.approval_id,
                subagent_session_id: norm_sub,
                tool_call_id: req.tool_call_id,
                tool_name: req.tool_name,
                options: req.options,
                responder: req.responder,
                response_committed: req.response_committed,
                turn_index,
            },
        );
        self.attention
            .record_pending_approval(&self.session_id, &approval_id);
        self.sync_live_state_and_bump_watch();
    }

    pub(super) fn handle_elicitation_requested(&mut self, req: HarnessElicitationRequest) {
        let norm_sub = req.subagent_session_id.filter(|s| !s.trim().is_empty());
        let turn_index = norm_sub.as_ref().map_or(self.turn_index, |sub| {
            *self.subagent_turns.get(sub).unwrap_or(&0)
        });
        let (mode, url_auth_wire, raw_auth_url) = match req.url_auth {
            Some(url_auth) => (
                ElicitationMode::Url,
                Some(url_auth.wire),
                Some(url_auth.raw_url),
            ),
            None => (ElicitationMode::Form, None, None),
        };
        let (item_key, delta) = build_elicitation_timeline_delta(
            &req.elicitation_id,
            mode,
            norm_sub.clone(),
            req.questions.clone(),
            req.allow_custom_input,
            url_auth_wire.clone(),
            ElicitationCardStatus::Pending,
            None,
            turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
        let elicitation_id = req.elicitation_id.clone();
        self.elicitations.insert(PendingElicitation {
            elicitation_id: req.elicitation_id,
            mode,
            subagent_session_id: norm_sub,
            questions: req.questions,
            allow_custom_input: req.allow_custom_input,
            url_auth_wire,
            raw_auth_url,
            responder: req.responder,
            response_committed: req.response_committed,
            turn_index,
        });
        self.attention
            .record_pending_elicitation(&self.session_id, &elicitation_id);
        self.sync_live_state_and_bump_watch();
    }
}
