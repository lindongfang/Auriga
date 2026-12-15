//! 运行库判定是否支持。执行体只同步本次拒绝所涉及的已发布字段。
use super::{
    ActorContext, BTreeMap, ContractErrorCategory, HarnessCapabilities, HarnessLaunchSpec,
    SessionConfigValidationError, SessionOptionPatch, SessionOptionScopeWire, TurnPromptOptions,
};
use crate::domain::session_config::validate_option_descriptors;

impl ActorContext {
    fn binding_spec(&self) -> HarnessLaunchSpec {
        HarnessLaunchSpec {
            harness_id: self.harness_id.clone(),
            workspace_path: self.workspace_path.clone(),
            root_session_id: Some(self.session_id.clone()),
        }
    }

    pub(super) fn refresh_fork_denial(&mut self) {
        let Some(handle) = &self.harness else {
            self.refresh_denial(|caps| &mut caps.supports_fork);
            return;
        };
        if self.capabilities.supports_fork
            && self
                .harness_port
                .active_fork_capabilities(
                    self.binding_spec(),
                    self.native_session_id.as_deref(),
                    handle.as_ref(),
                )
                .is_some_and(|caps| !caps.supports_fork)
        {
            self.capabilities.supports_fork = false;
            self.persist_session_config_snapshot();
            self.sync_live_state_and_bump_watch();
        }
    }

    fn target_capabilities(&self) -> Option<HarnessCapabilities> {
        let spec = self.binding_spec();
        let id = self.native_session_id.as_deref();
        match &self.harness {
            // 活跃句柄的租约失效后，即使目标查询返回相同的冷态值也不能采信。
            Some(handle) => handle.current_binding_capabilities(spec, id),
            None => self.harness_port.capabilities_for_binding(spec, id),
        }
    }

    pub(super) fn images_denied(&self) -> bool {
        self.harness.is_some()
            && !self.capabilities.supports_image_attachments
            && self
                .target_capabilities()
                .is_some_and(|c| !c.supports_image_attachments)
    }

    pub(super) fn check_original_options(
        &self,
        options: &BTreeMap<String, String>,
        scope: SessionOptionScopeWire,
    ) -> Result<(), ContractErrorCategory> {
        if let Some(original) = &self.original_options
            && self.harness.is_some()
            && !options.is_empty()
        {
            validate_option_descriptors(options, scope, original, false)
                .map_err(SessionConfigValidationError::category)?;
            if options.keys().any(|key| {
                !self
                    .capabilities
                    .option_descriptors
                    .iter()
                    .any(|d| d.scope == scope && &d.key == key)
            }) {
                return Err(ContractErrorCategory::CapabilityUnsupported);
            }
        }
        Ok(())
    }

    fn update_denial(
        &mut self,
        narrow: impl FnOnce(&mut HarnessCapabilities, &mut HarnessCapabilities),
    ) -> bool {
        let Some(mut current) = self.target_capabilities() else {
            return false;
        };
        let mut next = self.capabilities.clone();
        narrow(&mut next, &mut current);
        if next == self.capabilities {
            return false;
        }
        if self.original_options.is_none()
            && next.option_descriptors != self.capabilities.option_descriptors
        {
            self.original_options = Some(std::mem::take(&mut self.capabilities.option_descriptors));
        }
        self.capabilities = next;
        self.persist_session_config_snapshot();
        true
    }

    pub(super) fn refresh_denial(&mut self, field: fn(&mut HarnessCapabilities) -> &mut bool) {
        if self.update_denial(|published, current| {
            *field(published) &= *field(current);
        }) {
            self.sync_live_state_and_bump_watch();
        }
    }

    pub(super) fn refresh_input_denial(&mut self, images: bool, options: &TurnPromptOptions) {
        let effort = options.effort.is_some();
        if usize::from(images) + usize::from(effort) + options.turn_options.len() != 1 {
            return;
        }
        // 失败终态由派发方统一发布，避免额外的忙闲变化。
        self.update_denial(|published, current| {
            if effort && !current.supports_effort {
                published.supports_effort = false;
                published.supported_efforts.clear();
            } else if images {
                published.supports_image_attachments &= current.supports_image_attachments;
            } else if let Some(key) = options.turn_options.keys().next() {
                narrow_option(published, current, SessionOptionScopeWire::Turn, key);
            }
        });
    }

    pub(super) fn refresh_config_denial(&mut self, patch: &SessionOptionPatch) {
        if usize::from(patch.model.is_some())
            + usize::from(patch.permission_mode.is_some())
            + patch.session_options.len()
            != 1
        {
            return;
        }
        if self.update_denial(|published, current| {
            if patch.model.is_some() && current.models.is_empty() && current.default_model.is_none()
            {
                published.models.clear();
                published.default_model = None;
            } else if patch.permission_mode.is_some()
                && current.permission_modes.is_empty()
                && current.default_permission_mode.is_none()
            {
                published.permission_modes.clear();
                published.default_permission_mode = None;
            } else if let Some(key) = patch.session_options.keys().next() {
                narrow_option(published, current, SessionOptionScopeWire::Session, key);
            }
        }) {
            self.sync_live_state_and_bump_watch();
        }
    }
}

fn narrow_option(
    published: &mut HarnessCapabilities,
    current: &HarnessCapabilities,
    scope: SessionOptionScopeWire,
    key: &str,
) {
    if !current
        .option_descriptors
        .iter()
        .any(|d| d.key == key && d.scope == scope)
    {
        published
            .option_descriptors
            .retain(|d| d.key != key || d.scope != scope);
    }
}
