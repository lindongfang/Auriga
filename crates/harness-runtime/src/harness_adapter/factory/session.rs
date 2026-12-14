//! 直接调用注册表和经宿主打开的会话共用同一份绑定观测。
use crate::harness_adapter::kernel::config::checked_error;
use auriga_harness_api::{
    BoxFuture, Capability, CapabilityDeclaration, CapabilityObservation, ContentBlock,
    ContentDelta, DriverCapabilityDeclarations, DriverError, HarnessCapabilities,
    HarnessConnectionHealth, HarnessSessionHandle, ReviewTarget, SessionConfigApplyError,
    SessionOptionPatch, SessionOptionScope, StructuredSession, TurnPromptOptions, mpsc,
};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct BoundSession {
    inner: Arc<dyn HarnessSessionHandle>,
    // None 沿用旧驱动自己的能力与入口，不能等同于显式声明空集。
    declared: Option<Declared>,
}

struct Declared {
    binding: super::Lease,
    capabilities: HarnessCapabilities,
    delivered: Option<SessionOptionPatch>,
    models: CapabilityObservation,
    structured: bool,
}

impl BoundSession {
    pub(super) fn legacy(inner: Arc<dyn HarnessSessionHandle>) -> Self {
        Self {
            inner,
            declared: None,
        }
    }

    pub(super) fn new(
        inner: Arc<dyn HarnessSessionHandle>,
        binding: super::Lease,
        capabilities: HarnessCapabilities,
        decl: &DriverCapabilityDeclarations,
        delivered: Option<SessionOptionPatch>,
        available: impl Fn(Capability) -> bool,
    ) -> Self {
        let effective = |op| {
            if !available(op) {
                return CapabilityObservation::Unsupported;
            }
            match decl.get(op) {
                CapabilityDeclaration::Unsupported => CapabilityObservation::Unsupported,
                CapabilityDeclaration::Fixed => CapabilityObservation::Supported,
                CapabilityDeclaration::Negotiated => inner.observed_capability(op),
            }
        };
        let models = effective(Capability::Models);
        let structured = effective(Capability::StructuredContent)
            == CapabilityObservation::Supported
            && inner.structured().is_some();
        Self {
            inner,
            declared: Some(Declared {
                binding,
                capabilities,
                delivered,
                models,
                structured,
            }),
        }
    }
}

impl Declared {
    fn validate_config(&self, patch: &SessionOptionPatch) -> Result<(), DriverError> {
        if patch.model.is_some() && self.models != CapabilityObservation::Supported {
            return Err(DriverError::CapabilityUnsupported);
        }
        if patch.permission_mode.as_ref().is_some_and(|mode| {
            !self
                .capabilities
                .permission_modes
                .iter()
                .any(|m| &m.id == mode)
        }) {
            return Err(DriverError::InvalidRequest);
        }
        validate_options(
            &self.capabilities,
            &patch.session_options,
            SessionOptionScope::Session,
        )
    }

    fn validate_turn(&self, attachments: bool, effort: Option<&str>) -> Result<(), DriverError> {
        let c = &self.capabilities;
        if attachments && !c.supports_image_attachments || effort.is_some() && !c.supports_effort {
            return Err(DriverError::CapabilityUnsupported);
        }
        if effort.is_some_and(|s| {
            s.trim().is_empty()
                || (!c.supported_efforts.is_empty() && !c.supported_efforts.iter().any(|e| e == s))
        }) {
            return Err(DriverError::InvalidRequest);
        }
        Ok(())
    }
}
pub(super) fn validate_options(
    caps: &HarnessCapabilities,
    options: &BTreeMap<String, String>,
    scope: SessionOptionScope,
) -> Result<(), DriverError> {
    if options.len() > 32 {
        return Err(DriverError::InvalidRequest);
    }
    for (key, value) in options {
        let desc = caps
            .option_descriptors
            .iter()
            .find(|d| &d.key == key)
            .ok_or(DriverError::CapabilityUnsupported)?;
        if !super::effective::safe_key(key)
            || desc.scope != scope
            || value.trim().is_empty()
            || value.len() > 512
            || value.chars().any(char::is_control)
            || (!desc.choices.is_empty() && !desc.choices.iter().any(|c| &c.value == value))
        {
            return Err(DriverError::InvalidRequest);
        }
    }
    Ok(())
}
impl StructuredSession for BoundSession {
    fn prompt_content<'a>(
        &'a self,
        blocks: &'a [ContentBlock],
        options: &'a TurnPromptOptions,
        output: mpsc::Sender<ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async move {
            let declared = self
                .declared
                .as_ref()
                .ok_or(DriverError::CapabilityUnsupported)?;
            declared.validate_turn(
                blocks
                    .iter()
                    .any(|b| matches!(b, ContentBlock::Attachment { .. })),
                options.effort.as_deref(),
            )?;
            validate_options(
                &declared.capabilities,
                &options.turn_options,
                SessionOptionScope::Turn,
            )?;
            self.inner
                .structured()
                .ok_or(DriverError::CapabilityUnsupported)?
                .prompt_content(blocks, options, output)
                .await
        })
    }
}
impl HarnessSessionHandle for BoundSession {
    fn effective_capabilities(&self) -> Option<HarnessCapabilities> {
        let Some(declared) = &self.declared else {
            return self.inner.effective_capabilities();
        };
        let mut c = declared.capabilities.clone();
        declared.binding.restrict(&mut c);
        Some(c)
    }
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        if !ids.is_empty()
            && self
                .declared
                .as_ref()
                .is_some_and(|d| !d.capabilities.supports_image_attachments)
        {
            return Box::pin(async { Err(DriverError::CapabilityUnsupported) });
        }
        self.inner.prompt(text, ids)
    }
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        let Some(declared) = &self.declared else {
            return self.inner.prompt_with_effort(text, ids, effort);
        };
        Box::pin(async move {
            declared.validate_turn(!ids.is_empty(), effort)?;
            self.inner.prompt_with_effort(text, ids, effort).await
        })
    }
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        let Some(declared) = &self.declared else {
            return self.inner.prompt_with_options(text, ids, options);
        };
        Box::pin(async move {
            declared.validate_turn(!ids.is_empty(), options.effort.as_deref())?;
            validate_options(
                &declared.capabilities,
                &options.turn_options,
                SessionOptionScope::Turn,
            )?;
            self.inner.prompt_with_options(text, ids, options).await
        })
    }
    fn structured(&self) -> Option<&dyn StructuredSession> {
        match &self.declared {
            Some(d) => d.structured.then_some(self),
            None => self.inner.structured(),
        }
    }
    fn connection_health(&self) -> HarnessConnectionHealth {
        self.inner.connection_health()
    }
    fn accepts_retained_model(&self) -> Option<bool> {
        let Some(declared) = &self.declared else {
            return self.inner.accepts_retained_model();
        };
        match declared.models {
            CapabilityObservation::Unsupported => Some(false),
            CapabilityObservation::Supported => Some(true),
            CapabilityObservation::Unknown => None,
        }
    }
    fn delivered_initial_config(&self) -> Option<SessionOptionPatch> {
        match &self.declared {
            Some(d) => d.delivered.clone(),
            None => self.inner.delivered_initial_config(),
        }
    }
    fn observed_capability(&self, op: Capability) -> auriga_harness_api::CapabilityObservation {
        let Some(declared) = &self.declared else {
            return self.inner.observed_capability(op);
        };
        if declared.binding.denied(op) {
            return CapabilityObservation::Unsupported;
        }
        if op == Capability::Models {
            return declared.models;
        }
        self.inner.observed_capability(op)
    }
    fn reported_health(&self) -> Option<HarnessConnectionHealth> {
        self.inner.reported_health()
    }
    fn steer<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        turn: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        let Some(declared) = &self.declared else {
            return self.inner.steer(text, ids, turn);
        };
        Box::pin(async move {
            if !declared.capabilities.supports_steer || declared.binding.denied(Capability::Steer) {
                return Err(DriverError::CapabilityUnsupported);
            }
            declared.validate_turn(!ids.is_empty(), None)?;
            declared
                .binding
                .record(Capability::Steer, self.inner.steer(text, ids, turn))
                .await
        })
    }
    fn revert_thread<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DriverError>> {
        let Some(declared) = &self.declared else {
            return self.inner.revert_thread(id);
        };
        if !declared.capabilities.supports_revert || declared.binding.denied(Capability::Revert) {
            return Box::pin(async { Err(DriverError::CapabilityUnsupported) });
        }
        Box::pin(
            declared
                .binding
                .record(Capability::Revert, self.inner.revert_thread(id)),
        )
    }
    fn start_review(&self, target: ReviewTarget) -> BoxFuture<'_, Result<String, DriverError>> {
        let Some(declared) = &self.declared else {
            return self.inner.start_review(target);
        };
        if !declared.capabilities.supports_review || declared.binding.denied(Capability::Review) {
            return Box::pin(async { Err(DriverError::CapabilityUnsupported) });
        }
        Box::pin(
            declared
                .binding
                .record(Capability::Review, self.inner.start_review(target)),
        )
    }
    fn set_session_config<'a>(
        &'a self,
        patch: &'a SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), SessionConfigApplyError>> {
        Box::pin(async move {
            if let Some(declared) = &self.declared {
                declared.validate_config(patch)?;
            }
            self.inner
                .set_session_config(patch)
                .await
                .map_err(|error| checked_error(patch, error))
        })
    }
    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        self.inner.requires_runtime_config_reapply_on_resume()
    }
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        self.inner.requires_initial_config_reapply_on_resume()
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.inner.cancel()
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.inner.shutdown()
    }
}
