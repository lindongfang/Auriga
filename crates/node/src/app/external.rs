use super::{
    Arc, ClientReadToken, ContractErrorCategory, ControlPlaneApp, ExternalNativeSessionSummary,
    ExternalPreviewBudget, ExternalPreviewItem, ExternalSessionPreviewParams,
    ExternalSessionPreviewResult, ExternalSessionPromptParams, ExternalSessionPromptResult,
    ExternalSessionsListParams, ExternalSessionsListResult, HarnessLaunchSpec, PromptError,
    SessionHub, SessionWriteToken, TimelineGeneration, TurnPromptOptions, spawn_blocking,
    validate_turn_options,
};

impl ControlPlaneApp {
    /// 零副作用只读列举指定工作区与 Harness 的外部原生会话（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 工作区路径或 `harness_id` 非法返回 [`ContractErrorCategory::InvalidRequest`]；底层不支持返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn external_sessions_list(
        &self,
        _read: &ClientReadToken,
        params: ExternalSessionsListParams,
    ) -> Result<ExternalSessionsListResult, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let canonical_ws = self
            .session_hub
            .canonicalize_workspace(&params.workspace_path)?;
        if self.session_hub.is_cleaning_workspace(&canonical_ws)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let workspace_id = SessionHub::workspace_id_for_canonical(&canonical_ws);
        let spec = HarnessLaunchSpec {
            harness_id: params.harness_id.clone(),
            workspace_path: canonical_ws,
            root_session_id: None,
        };
        let page = self
            .harness_port
            .list_external_sessions(spec, params.cursor)
            .await?;

        let store = Arc::clone(&self.control_store);
        let all_sessions = spawn_blocking(move || store.list_sessions(true))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        let sessions = page
            .sessions
            .into_iter()
            .map(|entry| {
                let registered_session_id = all_sessions
                    .iter()
                    .find(|s| {
                        s.workspace_id == workspace_id
                            && s.harness_id == params.harness_id
                            && s.native_session_id.as_deref()
                                == Some(entry.native_session_id.as_str())
                    })
                    .map(|s| s.session_id.clone());
                ExternalNativeSessionSummary {
                    native_session_id: entry.native_session_id,
                    workspace_path: entry.workspace_path,
                    harness_id: params.harness_id.clone(),
                    title: entry.title,
                    updated_at: entry.updated_at,
                    registered_session_id,
                }
            })
            .collect();

        Ok(ExternalSessionsListResult {
            sessions,
            next_cursor: page.next_cursor,
        })
    }

    /// 零副作用只读预览指定外部原生会话内容（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ContractErrorCategory::InvalidRequest`]；底层不支持返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn external_session_preview(
        &self,
        _read: &ClientReadToken,
        params: ExternalSessionPreviewParams,
    ) -> Result<ExternalSessionPreviewResult, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() || params.native_session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let canonical_ws = self
            .session_hub
            .canonicalize_workspace(&params.workspace_path)?;
        if self.session_hub.is_cleaning_workspace(&canonical_ws)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let spec = HarnessLaunchSpec {
            harness_id: params.harness_id,
            workspace_path: canonical_ws,
            root_session_id: None,
        };
        let raw_preview = self
            .harness_port
            .preview_external_session(spec, params.native_session_id.clone())
            .await?;
        let guarded = ExternalPreviewBudget::enforce_for_session_preview(
            raw_preview,
            &params.native_session_id,
        );

        let items = guarded
            .items
            .into_iter()
            .map(|item| ExternalPreviewItem {
                kind: item.kind,
                text: item.text,
                is_complete: item.is_complete,
                subagent_session_id: item.subagent_session_id,
            })
            .collect();

        Ok(ExternalSessionPreviewResult {
            native_session_id: params.native_session_id,
            items,
            truncated: guarded.truncated,
        })
    }

    /// 自动登记或复用既有逻辑会话并执行 `session/resume` 唤醒及可选提示词派发（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 空白提示词、`text: None` 时非空附件、越权附件或驱动不支持时返回对应错误（若首次登记后失败自动回滚孤儿会话记录）。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn external_session_prompt(
        &self,
        grant: &super::ConnectionGrant,
        write: &SessionWriteToken,
        params: ExternalSessionPromptParams,
    ) -> Result<ExternalSessionPromptResult, ContractErrorCategory> {
        self.external_session_prompt_detailed(self.lease_owner(grant), write, params)
            .await
            .map_err(Into::into)
    }

    pub(super) async fn external_session_prompt_detailed(
        &self,
        owner: super::LeaseOwner,
        _write: &SessionWriteToken,
        params: ExternalSessionPromptParams,
    ) -> Result<ExternalSessionPromptResult, PromptError> {
        if params.harness_id.trim().is_empty() || params.native_session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        if let Some(ref text) = params.text {
            if text.trim().is_empty() {
                return Err(ContractErrorCategory::InvalidRequest.into());
            }
        } else if !params.attachment_blob_ids.is_empty()
            || params.effort.is_some()
            || !params.turn_options.is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }

        if !params.turn_options.is_empty() {
            let caps = self.harness_port.capabilities(&params.harness_id).await;
            // 登记前先校验目录。默认值也交给目标执行体核验，避免复用会话时漏过已拒键。
            validate_turn_options(&params.turn_options, &caps)?;
        }

        let reg = self
            .session_hub
            .find_or_register_external_session(
                &params.workspace_path,
                &params.harness_id,
                &params.native_session_id,
                params.title,
            )
            .await?;
        let sid = reg.session.session_id.clone();

        let outcome: Result<(Option<String>, TimelineGeneration), PromptError> = match params.text {
            None => match self.session_hub.resume_session_only_detailed(&sid).await {
                Ok(generation) => Ok((None, generation)),
                Err(err) => Err(err),
            },
            Some(text) => {
                async {
                    // 临时 Blob 认领统一交由 SessionActor 在唤醒就绪与队列校验后串行执行。
                    let accepted = self
                        .session_hub
                        .prompt_session_with_options_detailed(
                            &sid,
                            text,
                            params.attachment_blob_ids,
                            TurnPromptOptions {
                                effort: params.effort,
                                turn_options: params.turn_options,
                            },
                            owner,
                            #[cfg(feature = "test-support")]
                            None,
                        )
                        .await?;
                    let generation = match self.session_hub.session_generation(&sid) {
                        Some(generation) => generation,
                        None => {
                            self.session_hub
                                .subscribe_session(&sid, None)
                                .await?
                                .generation
                        }
                    };
                    Ok((Some(accepted.run_id), generation))
                }
                .await
            }
        };

        match outcome {
            Ok((run_id, generation)) => Ok(ExternalSessionPromptResult {
                session_id: sid,
                generation,
                run_id,
                newly_registered: reg.newly_registered,
            }),
            Err(err) => {
                if reg.newly_registered {
                    self.session_hub.rollback_new_session(&sid).await;
                }
                Err(err)
            }
        }
    }
}
