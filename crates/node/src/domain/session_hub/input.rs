use super::{
    ActorContext, Arc, BTreeMap, ContractErrorCategory, DeltaMergeMode, DispatchPromptError,
    HarnessCapabilities, PromptError, QueuedPrompt, STORE_BRIDGE_TIMEOUT,
    SessionConfigValidationError, SessionOptionScopeWire, SessionPromptAcceptedResult,
    SessionSteeredResult, TimelineDelta, TimelineItemKind, TurnPromptOptions, UserPromptStatus,
    validate_options_for_scope_detailed, validate_options_syntax_detailed, validate_turn_options,
};
use crate::ports::blob::{InputClaim, LeaseOwner};
use crate::ports::harness::{ColdOperation, HarnessLaunchSpec};
use std::borrow::Cow;

fn validate_effort(caps: &HarnessCapabilities, effort: &str) -> Result<(), ContractErrorCategory> {
    if !caps.supports_effort {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    if !caps.supported_efforts.is_empty()
        && !caps
            .supported_efforts
            .iter()
            .any(|allowed| allowed == effort)
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(())
}

// 执行体拥有等待和撤销。客户端断开不会丢弃正在执行的命令。
struct ClaimWait {
    permit: InputClaim,
    bridge: tokio::task::JoinHandle<Result<(), ContractErrorCategory>>,
}

impl ClaimWait {
    async fn finish(mut self) -> Result<(), ContractErrorCategory> {
        let outcome =
            match tokio::time::timeout_at(self.permit.deadline.into(), &mut self.bridge).await {
                Ok(result) => result,
                Err(_) if self.permit.withdraw() => {
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
                // 写方已经取得提交资格，必须等待原事务的最终结果，不另发一次。
                Err(_) => (&mut self.bridge).await,
            };
        outcome.map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }
}

impl Drop for ClaimWait {
    fn drop(&mut self) {
        // abort 只能取消尚未开始的阻塞任务。已送入队列的批次由写线程核对同一决定。
        if self.permit.withdraw() {
            self.bridge.abort();
        }
    }
}

impl ActorContext {
    pub(super) async fn admit_execution(&mut self, run: &str) -> Result<(), ContractErrorCategory> {
        let sink = Arc::clone(&self.snapshot_sink);
        let root = self.session_id.clone();
        let run = run.to_owned();
        let generation = self.sequencer.generation();
        let start = self.sequencer.current_watermark().last_event_seq();
        let bridge = tokio::task::spawn_blocking(move || {
            sink.admit_execution(&root, generation, start, &run)
        });
        tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        self.is_dirty = true;
        Ok(())
    }
    async fn claim_input_attachments(
        &self,
        blob_ids: &[String],
        submitted_by: &LeaseOwner,
    ) -> Result<(), ContractErrorCategory> {
        if blob_ids.is_empty() {
            return Ok(());
        }
        let blob_lease = submitted_by.bind(&self.blob_lease)?;
        let ids = blob_ids.to_vec();
        let sid = self.session_id.clone();
        let owner = submitted_by.client_id.clone();
        let permit = InputClaim::until(std::time::Instant::now() + STORE_BRIDGE_TIMEOUT);
        let writer = permit.clone();
        let bridge = tokio::task::spawn_blocking(move || {
            if !writer.pending() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            blob_lease
                .claim_for_input(&ids, &sid, &owner, writer)
                .map(|_| ())
        });
        #[cfg(feature = "test-support")]
        self.blob_lease.input_submitted_for_test(&permit);
        ClaimWait { permit, bridge }.finish().await
    }

    pub(super) const fn advance_turn_past_active(&mut self) {
        self.turn_index = self
            .turn_index
            .saturating_add(1)
            .saturating_add(self.reserved_turns_after_active);
        self.reserved_turns_after_active = 0;
    }

    pub(super) fn drain_queued_prompts_as_cancelled(&mut self) {
        if self.queued_prompts.is_empty() {
            return;
        }
        if !self.is_dirty {
            self.snapshot_sink.mark_session_active(&self.session_id);
            self.is_dirty = true;
        }
        while let Some(queued) = self.queued_prompts.pop_front() {
            let turn_index = if self.active_run_id.is_some() {
                let reserved = self
                    .turn_index
                    .saturating_add(1)
                    .saturating_add(self.reserved_turns_after_active);
                self.reserved_turns_after_active =
                    self.reserved_turns_after_active.saturating_add(1);
                reserved
            } else {
                let current = self.turn_index;
                self.turn_index = self.turn_index.saturating_add(1);
                current
            };
            self.prompt_seq = self.prompt_seq.wrapping_add(1);
            let user_item_key = format!("user_{}", self.prompt_seq);
            self.emit_delta(
                Some(&user_item_key),
                TimelineDelta {
                    display: None,
                    item_key: user_item_key.clone(),
                    kind: TimelineItemKind::UserPrompt,
                    turn_index,
                    is_complete: true,
                    text_delta: Some(queued.text),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: Some(UserPromptStatus::CancelledQueued),
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
                DeltaMergeMode::Replace,
            );
        }
    }

    // 旧端口缺少显式确认时，目录只为本次操作提供候选。接纳握手才可替换会话能力。
    pub(super) async fn operation_capabilities(
        &mut self,
        operation: ColdOperation,
    ) -> Result<Cow<'_, HarnessCapabilities>, PromptError> {
        let supported = |caps: &HarnessCapabilities| match operation {
            ColdOperation::Fork => caps.supports_fork,
            ColdOperation::Review => caps.supports_review,
            ColdOperation::Effort => caps.supports_effort,
        };
        if self.harness.is_none() {
            let spec = HarnessLaunchSpec {
                harness_id: self.harness_id.clone(),
                workspace_path: self.workspace_path.clone(),
                root_session_id: Some(self.session_id.clone()),
            };
            match self
                .harness_port
                .confirm_operation(spec, self.native_session_id.clone(), operation)
                .await?
            {
                Some(false) => {
                    match operation {
                        ColdOperation::Fork => self.refresh_denial(|c| &mut c.supports_fork),
                        ColdOperation::Review => self.refresh_denial(|c| &mut c.supports_review),
                        ColdOperation::Effort => self.refresh_effort_denial(),
                    }
                    return Err(ContractErrorCategory::CapabilityUnsupported.into());
                }
                Some(true) if matches!(operation, ColdOperation::Fork) => {
                    self.capabilities.supports_fork = true;
                }
                Some(true) => {
                    self.ensure_harness_ready().await?;
                }
                None if !supported(&self.capabilities) => {
                    let catalog = self.cold_session_capabilities().await.capabilities;
                    if supported(&catalog) {
                        return Ok(Cow::Owned(catalog));
                    }
                    self.ensure_harness_ready().await?;
                }
                None => {}
            }
        }
        if !supported(&self.capabilities) {
            return Err(ContractErrorCategory::CapabilityUnsupported.into());
        }
        Ok(Cow::Borrowed(&self.capabilities))
    }

    // 强度确认也可能恢复会话。先核对原始作用域和值，默认项保留到新握手核验后。
    async fn precheck_turn_options(
        &self,
        options: &BTreeMap<String, String>,
    ) -> Result<(), ContractErrorCategory> {
        if options.is_empty() {
            return Ok(());
        }
        if self.original_options.is_some()
            || (self.harness.is_none() && !self.capabilities.option_descriptors.is_empty())
        {
            return self.check_original_options(options, SessionOptionScopeWire::Turn);
        }
        if self.harness.is_some() {
            // 活跃会话无需唤醒，后续归一化仍以当前绑定为准。
            return validate_options_syntax_detailed(options)
                .map(|_| ())
                .map_err(SessionConfigValidationError::category);
        }
        validate_options_syntax_detailed(options)
            .map_err(SessionConfigValidationError::category)?;
        let catalog = self.cold_session_capabilities().await;
        validate_options_for_scope_detailed(
            options,
            SessionOptionScopeWire::Turn,
            &catalog.capabilities,
            false,
        )
        .map(|_| ())
        .map_err(SessionConfigValidationError::category)
    }

    fn normalize_turn_keys(
        &self,
        keys: &BTreeMap<String, String>,
        receiver: Option<&HarnessCapabilities>,
    ) -> Result<BTreeMap<String, String>, ContractErrorCategory> {
        if keys.is_empty() {
            return Ok(BTreeMap::new());
        }
        let turn = SessionOptionScopeWire::Turn;
        // 被拒的回合键可能仍有同名会话项。原来的首项决定参数是否合法，
        // 当前句柄的限制决定是否可发，最后才可省略默认值。
        if let Some(caps) = receiver
            && keys.keys().any(|key| {
                !caps
                    .option_descriptors
                    .iter()
                    .any(|d| d.scope == turn && &d.key == key)
            })
        {
            validate_options_for_scope_detailed(keys, turn, &self.capabilities, false)
                .map_err(SessionConfigValidationError::category)?;
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        validate_turn_options(keys, &self.capabilities)
    }

    pub(super) async fn handle_prompt(
        &mut self,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: LeaseOwner,
    ) -> Result<SessionPromptAcceptedResult, PromptError> {
        self.reset_idle_timer();
        if text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        self.precheck_turn_options(&options.turn_options).await?;
        let norm_effort = match options.effort {
            Some(raw_effort) => {
                let trimmed = raw_effort.trim();
                if trimmed.is_empty() {
                    return Err(ContractErrorCategory::InvalidRequest.into());
                }
                let caps = self.operation_capabilities(ColdOperation::Effort).await?;
                validate_effort(&caps, trimmed)?;
                Some(trimmed.to_owned())
            }
            None => None,
        };
        // 换代会清空当前索引，实际接收输入的原句柄仍保有自己的限制。
        let receiver = if norm_effort.is_some()
            || !options.turn_options.is_empty()
            || !attachment_blob_ids.is_empty()
        {
            let handle = self.ensure_harness_ready().await?;
            let receiver = handle.dispatch_capabilities();
            if let Some(effort) = norm_effort.as_deref() {
                validate_effort(&self.capabilities, effort)?;
                if let Some(caps) = &receiver {
                    validate_effort(caps, effort)?;
                }
            }
            receiver
        } else {
            None
        };
        let norm_turn_options =
            self.normalize_turn_keys(&options.turn_options, receiver.as_ref())?;
        if !attachment_blob_ids.is_empty() && self.images_denied(receiver.as_ref()) {
            return Err(ContractErrorCategory::CapabilityUnsupported.into());
        }
        let norm_options = TurnPromptOptions {
            effort: norm_effort,
            turn_options: norm_turn_options,
        };
        if self.active_run_id.is_some() {
            if self.queued_prompts.len() >= self.max_queued_inputs {
                return Err(ContractErrorCategory::InvalidRequest.into());
            }
            // 先校验队列空位再原子认领，避免队满拒绝产生持久孤儿附件。
            self.claim_input_attachments(&attachment_blob_ids, &submitted_by)
                .await?;
            self.touch_activity();
            self.next_run_seq = self.next_run_seq.wrapping_add(1);
            let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
            self.queued_prompts.push_back(QueuedPrompt {
                run_id: run_id.clone(),
                text,
                attachment_blob_ids,
                options: norm_options,
                _submitted_by: submitted_by.client_id,
            });
            self.sync_live_state_and_bump_watch();
            return Ok(SessionPromptAcceptedResult {
                session_id: self.session_id.clone(),
                run_id,
            });
        }

        self.reset_idle_timer();
        self.next_run_seq = self.next_run_seq.wrapping_add(1);
        let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
        self.dispatch_prompt_now(
            &run_id,
            text,
            attachment_blob_ids,
            norm_options,
            Some(&submitted_by),
        )
        .await
        .map_err(DispatchPromptError::into_prompt_error)?;

        Ok(SessionPromptAcceptedResult {
            session_id: self.session_id.clone(),
            run_id,
        })
    }

    pub(super) async fn dispatch_prompt_now(
        &mut self,
        run_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        claim_owner: Option<&LeaseOwner>,
    ) -> Result<(), DispatchPromptError> {
        // 先确保驱动与原生会话就绪，再认领附件，防止唤醒失败产生孤儿脏标或孤儿持久 Blob。
        let handle = self
            .ensure_harness_ready()
            .await
            .map_err(DispatchPromptError::BeforeUserPrompt)?;
        if let Some(owner) = claim_owner {
            self.claim_input_attachments(&attachment_blob_ids, owner)
                .await
                .map_err(|category| DispatchPromptError::BeforeUserPrompt(category.into()))?;
        }
        self.admit_execution(run_id)
            .await
            .map_err(|category| DispatchPromptError::BeforeUserPrompt(category.into()))?;

        self.prompt_seq = self.prompt_seq.wrapping_add(1);
        let user_item_key = format!("user_{}", self.prompt_seq);
        self.active_run_id = Some(run_id.to_owned());
        let turn_index = self.turn_index;

        self.emit_delta(
            Some(&user_item_key),
            TimelineDelta {
                display: None,
                item_key: user_item_key.clone(),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(text.clone()),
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
        );

        self.touch_activity();
        self.clear_idle_warning();
        self.sync_live_state_and_bump_watch();
        if let Err(err) = handle
            .prompt_with_options(&text, &attachment_blob_ids, &options)
            .await
        {
            self.active_run_id = None;
            if err == ContractErrorCategory::CapabilityUnsupported {
                self.refresh_input_denial(!attachment_blob_ids.is_empty(), &options);
            }
            self.sync_live_state_and_bump_watch();
            return Err(DispatchPromptError::AfterUserPrompt(err));
        }
        self.attention.clear_session_failed(&self.session_id);
        Ok(())
    }

    pub(super) async fn handle_steer(
        &mut self,
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: &LeaseOwner,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        self.reset_idle_timer();
        if text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !self.capabilities.supports_steer {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let Some(run_id) = self.active_run_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Some(expected_native_turn_id) = self.current_turn_native_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Some(handle) = self.harness.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        let receiver = handle.dispatch_capabilities();
        if receiver.as_ref().is_some_and(|c| !c.supports_steer)
            || (!attachment_blob_ids.is_empty() && self.images_denied(receiver.as_ref()))
        {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        self.claim_input_attachments(&attachment_blob_ids, submitted_by)
            .await?;

        // 只向已经确认的活跃回合追加。实际交付后的拒绝不撤销引用，也不中止原流。
        self.touch_activity();
        let accepted_turn_id = handle
            .steer(&text, &attachment_blob_ids, &expected_native_turn_id)
            .await
            .inspect_err(|e| {
                if *e == ContractErrorCategory::CapabilityUnsupported
                    && attachment_blob_ids.is_empty()
                {
                    self.refresh_denial(|c| &mut c.supports_steer);
                }
            })?;

        self.prompt_seq = self.prompt_seq.wrapping_add(1);
        let user_item_key = format!("steer_{}", self.prompt_seq);
        let turn_index = self.turn_index;
        self.emit_delta(
            Some(&user_item_key),
            TimelineDelta {
                display: None,
                item_key: user_item_key.clone(),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(text),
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
        );
        self.clear_idle_warning();
        self.sync_live_state_and_bump_watch();
        Ok(SessionSteeredResult {
            session_id: self.session_id.clone(),
            run_id,
            turn_id: accepted_turn_id,
        })
    }

    pub(super) async fn handle_cancel(&mut self) -> Result<(), ContractErrorCategory> {
        self.touch_activity();
        self.clear_idle_warning();
        self.fail_close_pending_approvals();
        self.fail_close_pending_elicitations();
        self.drain_queued_prompts_as_cancelled();
        self.sync_live_state_and_bump_watch();
        let Some(handle) = &self.harness else {
            return Ok(());
        };
        handle.cancel().await
    }
}

// 用真正丢弃的执行体等待核实撤销，区别于仅断开协议应答接收者。
#[cfg(test)]
mod claim_wait_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn dbnd_007_claim_dropped_actor_wait_withdraws_before_commit() {
        let permit = InputClaim::until(Instant::now() + STORE_BRIDGE_TIMEOUT);
        let writer = permit.clone();
        let (ready, started) = tokio::sync::oneshot::channel();
        let (go, blocked) = mpsc::sync_channel(1);
        let (tried, outcome) = tokio::sync::oneshot::channel();
        let bridge = tokio::task::spawn_blocking(move || {
            ready.send(()).unwrap();
            blocked.recv_timeout(STORE_BRIDGE_TIMEOUT).unwrap();
            tried.send(writer.try_commit()).unwrap();
            Ok(())
        });
        let wait = tokio::spawn(
            ClaimWait {
                permit: permit.clone(),
                bridge,
            }
            .finish(),
        );
        tokio::time::timeout(STORE_BRIDGE_TIMEOUT, started)
            .await
            .unwrap()
            .unwrap();
        wait.abort();
        assert!(wait.await.unwrap_err().is_cancelled());
        assert_eq!(permit.decision.get(), Some(&false));
        go.send(()).unwrap();
        assert!(
            !tokio::time::timeout(Duration::from_secs(3), outcome)
                .await
                .unwrap()
                .unwrap()
        );
    }
}
