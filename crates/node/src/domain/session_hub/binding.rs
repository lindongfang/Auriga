use super::{
    ActorContext, Arc, ContractErrorCategory, HarnessLaunchSpec, HarnessOpenConfig,
    HarnessSessionHandle, OpenedHarnessSession, PromptError, STORE_BRIDGE_TIMEOUT,
    SessionCapabilities, SessionOptionPatch, StartedHarnessSession, ValidatedHarnessConfig,
    current_unix_ms, refresh_observed_config_value,
};

impl ActorContext {
    pub(super) async fn ensure_harness_ready(
        &mut self,
    ) -> Result<Arc<dyn HarnessSessionHandle>, PromptError> {
        if let Some(existing) = &self.harness {
            return Ok(Arc::clone(existing));
        }

        let snapshot = self.cold_session_capabilities().await;
        let handle = self
            .open_harness(SessionOptionPatch::default(), snapshot)
            .await?;
        self.persist_session_config_snapshot();
        self.sync_live_state_and_bump_watch();
        Ok(handle)
    }

    pub(super) async fn open_harness(
        &mut self,
        target_patch: SessionOptionPatch,
        snapshot: SessionCapabilities,
    ) -> Result<Arc<dyn HarnessSessionHandle>, PromptError> {
        let native_id = self.native_session_id.clone();
        let is_resume = native_id.is_some();
        let mut plan = HarnessOpenConfig::new(
            target_patch,
            SessionOptionPatch {
                model: self.pending_override_model.clone(),
                permission_mode: self.pending_override_permission_mode.clone(),
                session_options: self.pending_override_session_options.clone(),
            },
            is_resume.then(|| SessionOptionPatch {
                model: self.retained_override_model.clone(),
                permission_mode: self.retained_override_permission_mode.clone(),
                session_options: self.retained_override_session_options.clone(),
            }),
            snapshot.permission_source,
        );
        let spec = HarnessLaunchSpec {
            harness_id: self.harness_id.clone(),
            workspace_path: self.workspace_path.clone(),
            root_session_id: Some(self.session_id.clone()),
        };
        let (mut opened, initial_config_applied) = if let Some(native_id) = native_id {
            (
                self.harness_port
                    .resume_session_detailed(spec, native_id)
                    .await
                    .inspect_err(|e| {
                        if e.category() == ContractErrorCategory::CapabilityUnsupported {
                            self.refresh_denial(|c| &mut c.supports_native_resume);
                        }
                    })
                    .map_err(PromptError::Recovery)?,
                false,
            )
        } else {
            let StartedHarnessSession {
                session,
                initial_config_applied,
            } = self
                .harness_port
                .start_session_with_config(spec, plan.initial_patch())
                .await?;
            if let Some(delivered) = session.handle.delivered_initial_config() {
                plan.keep_delivered(&delivered);
            }
            (session, initial_config_applied)
        };

        let unconfirmed_model = if is_resume {
            plan.filter_inherited_model(opened.handle.accepts_retained_model())
        } else {
            None
        };
        let config = plan.validate_opened(
            snapshot.capabilities,
            opened.session_capabilities.take(),
            initial_config_applied,
        );
        let config = match config {
            Ok(config) => self
                .apply_and_bind_opened_harness(&opened, &config, is_resume)
                .await
                .map(|()| config),
            Err(category) => Err(category),
        };
        match config {
            Ok(config) => {
                let handle = self.install_harness(opened, config, is_resume);
                if unconfirmed_model.is_some() {
                    self.retained_override_model = unconfirmed_model;
                }
                Ok(handle)
            }
            Err(category) => {
                let _ = opened.handle.shutdown().await;
                Err(category.into())
            }
        }
    }

    async fn apply_and_bind_opened_harness(
        &mut self,
        opened: &OpenedHarnessSession,
        config: &ValidatedHarnessConfig,
        is_resume: bool,
    ) -> Result<(), ContractErrorCategory> {
        if config.apply_after_open
            && let Err(error) = opened.handle.set_session_config(&config.patch).await
        {
            if is_resume
                && !error.applied_patch.is_empty()
                && !opened.handle.requires_runtime_config_reapply_on_resume()
            {
                self.record_applied_config_patch(error.applied_patch, false);
                self.persist_session_config_snapshot();
                self.sync_live_state_and_bump_watch();
            }
            return Err(error.category);
        }

        if let Some(native_id) = &opened.native_session_id {
            self.bind_opened_harness(native_id.clone()).await?;
        }
        Ok(())
    }

    async fn bind_opened_harness(&self, native_id: String) -> Result<(), ContractErrorCategory> {
        let store = Arc::clone(&self.control_store);
        let sid = self.session_id.clone();
        let now_ms = current_unix_ms();
        let mut binding = tokio::task::spawn_blocking(move || {
            store.bind_native_session_id(&sid, &native_id, now_ms)
        });
        match tokio::time::timeout(STORE_BRIDGE_TIMEOUT, &mut binding).await {
            Ok(Ok(result)) => result
                .map(|_| ())
                .map_err(|err| ContractErrorCategory::from(&err)),
            Ok(Err(_)) => Err(ContractErrorCategory::InternalUnavailable),
            Err(_) => {
                // 只取消仍在阻塞池排队的任务。已进入存储时，超时表示未收到回执。
                binding.abort();
                Err(ContractErrorCategory::InternalUnavailable)
            }
        }
    }

    fn install_harness(
        &mut self,
        opened: OpenedHarnessSession,
        config: ValidatedHarnessConfig,
        is_resume: bool,
    ) -> Arc<dyn HarnessSessionHandle> {
        if let Some(native_id) = opened.native_session_id {
            self.native_session_id = Some(native_id);
        }
        self.capabilities = config.capabilities;
        self.original_options = None;

        if config.patch.model.is_none() {
            refresh_observed_config_value(
                &mut self.observed_model,
                opened.initial_model,
                self.capabilities.default_model.as_deref(),
                is_resume,
            );
        }
        if config.patch.permission_mode.is_none() {
            refresh_observed_config_value(
                &mut self.observed_permission_mode,
                opened.initial_permission_mode,
                self.capabilities.default_permission_mode.as_deref(),
                is_resume,
            );
        }
        if is_resume
            || (self.observed_session_options.is_empty()
                && !opened.initial_session_options.is_empty())
        {
            self.observed_session_options = opened.initial_session_options;
        }

        let retain_on_resume = if config.apply_after_open {
            opened.handle.requires_runtime_config_reapply_on_resume()
        } else {
            opened.handle.requires_initial_config_reapply_on_resume()
        };
        self.retained_override_model = None;
        self.retained_override_permission_mode = None;
        self.retained_override_session_options.clear();
        self.record_applied_config_patch(config.patch, retain_on_resume);
        self.pending_override_model = None;
        self.pending_override_permission_mode = None;
        self.pending_override_session_options.clear();

        let handle = Arc::clone(&opened.handle);
        self.harness = Some(opened.handle);
        self.harness_events = Some(opened.events);
        self.register_hot();
        handle
    }
}
