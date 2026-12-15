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
    structured: CapabilityObservation,
}

impl BoundSession {
    pub(super) fn legacy(inner: Arc<dyn HarnessSessionHandle>) -> Self {
        Self {
            inner,
            declared: None,
        }
    }

    pub(super) fn bind(
        inner: Arc<dyn HarnessSessionHandle>,
        capabilities: &mut HarnessCapabilities,
        decl: &DriverCapabilityDeclarations,
        delivered: Option<SessionOptionPatch>,
        available: impl Fn(Capability) -> bool,
        install: impl FnOnce(super::binding::Binding) -> Option<super::Lease>,
    ) -> Option<Self> {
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
        if models == CapabilityObservation::Unsupported {
            capabilities.models.clear();
            capabilities.default_model = None;
        }
        let mut structured = effective(Capability::StructuredContent);
        if structured == CapabilityObservation::Supported && inner.structured().is_none() {
            structured = CapabilityObservation::Unsupported;
        }
        // 读取握手观测后再替换索引，打开结果、句柄和绑定共用同一结论。
        let binding = install(super::binding::Binding::opened(
            capabilities.clone(),
            models,
            structured,
        ))?;
        Some(Self {
            inner,
            declared: Some(Declared {
                binding,
                capabilities: capabilities.clone(),
                delivered,
                models,
                structured,
            }),
        })
    }
}

// 原生错误没有失败字段。只在整个请求恰好涉及一项时记录，不拆分或补发。
#[derive(Clone, Copy)]
enum Feature<'a> {
    Standard(Capability),
    Option(SessionOptionScope, &'a str),
}

impl<'a> Feature<'a> {
    fn single(
        fields: &[(bool, Capability)],
        scope: SessionOptionScope,
        options: &'a BTreeMap<String, String>,
    ) -> Option<Self> {
        let mut requested = fields
            .iter()
            .filter_map(|&(used, op)| used.then_some(Self::Standard(op)))
            .chain(options.keys().map(|key| Self::Option(scope, key)));
        let first = requested.next()?;
        requested.next().is_none().then_some(first)
    }
}

impl Declared {
    fn record_denial(&self, feature: Option<Feature<'_>>) {
        match feature {
            Some(Feature::Standard(op)) => self.binding.deny(op),
            Some(Feature::Option(scope, key)) => self.binding.deny_option(scope, key),
            None => {}
        }
    }

    fn check_options(
        &self,
        options: &BTreeMap<String, String>,
        scope: SessionOptionScope,
    ) -> Result<(), DriverError> {
        validate_options(&self.capabilities, options, scope)?;
        if options
            .keys()
            .any(|key| self.binding.option_denied(scope, key))
        {
            return Err(DriverError::CapabilityUnsupported);
        }
        Ok(())
    }

    fn validate_config(&self, patch: &SessionOptionPatch) -> Result<(), DriverError> {
        if patch
            .model
            .as_deref()
            .is_some_and(super::effective::invalid_model)
        {
            return Err(DriverError::InvalidRequest);
        }
        if patch.model.is_some()
            && (self.models != CapabilityObservation::Supported
                || self.binding.denied(Capability::Models))
        {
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
        self.check_options(&patch.session_options, SessionOptionScope::Session)?;
        if patch.permission_mode.is_some() && self.binding.denied(Capability::PermissionModes) {
            return Err(DriverError::CapabilityUnsupported);
        }
        Ok(())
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
        if attachments && self.binding.denied(Capability::Images)
            || effort.is_some() && self.binding.denied(Capability::Effort)
        {
            return Err(DriverError::CapabilityUnsupported);
        }
        Ok(())
    }

    fn content<'a>(
        &self,
        inner: &'a dyn HarnessSessionHandle,
    ) -> Option<&'a dyn StructuredSession> {
        if self.structured != CapabilityObservation::Supported
            || self.binding.denied(Capability::StructuredContent)
        {
            return None;
        }
        let view = inner.structured();
        if view.is_none() {
            self.binding.deny(Capability::StructuredContent);
        }
        view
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
            let attachments = blocks
                .iter()
                .any(|b| matches!(b, ContentBlock::Attachment { .. }));
            declared.validate_turn(attachments, options.effort.as_deref())?;
            declared.check_options(&options.turn_options, SessionOptionScope::Turn)?;
            let request = declared
                .content(self.inner.as_ref())
                .ok_or(DriverError::CapabilityUnsupported)?
                .prompt_content(blocks, options, output);
            if attachments || options.effort.is_some() || !options.turn_options.is_empty() {
                request.await
            } else {
                declared
                    .binding
                    .record(Capability::StructuredContent, request)
                    .await
            }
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
    fn current_binding_capabilities(
        &self,
        spec: &auriga_harness_api::HarnessLaunchSpec,
        native: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        self.declared
            .as_ref()?
            .binding
            .current_snapshot(spec, native)
    }
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        if let Some(d) = &self.declared
            && !ids.is_empty()
        {
            if let Err(error) = d.validate_turn(true, None) {
                return Box::pin(async move { Err(error) });
            }
            return Box::pin(
                d.binding
                    .record(Capability::Images, self.inner.prompt(text, ids)),
            );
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
            let request = self.inner.prompt_with_effort(text, ids, effort);
            match (!ids.is_empty(), effort.is_some()) {
                (true, false) => declared.binding.record(Capability::Images, request).await,
                (false, true) => declared.binding.record(Capability::Effort, request).await,
                _ => request.await,
            }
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
            declared.check_options(&options.turn_options, SessionOptionScope::Turn)?;
            let result = self.inner.prompt_with_options(text, ids, options).await;
            if matches!(result, Err(DriverError::CapabilityUnsupported)) {
                declared.record_denial(Feature::single(
                    &[
                        (!ids.is_empty(), Capability::Images),
                        (options.effort.is_some(), Capability::Effort),
                    ],
                    SessionOptionScope::Turn,
                    &options.turn_options,
                ));
            }
            result
        })
    }
    fn structured(&self) -> Option<&dyn StructuredSession> {
        match &self.declared {
            Some(d) => d
                .content(self.inner.as_ref())
                .map(|_| self as &dyn StructuredSession),
            None => self.inner.structured(),
        }
    }
    fn connection_health(&self) -> HarnessConnectionHealth {
        self.inner.connection_health()
    }
    fn accepts_retained_model(&self) -> Option<bool> {
        if self.declared.is_none() {
            return self.inner.accepts_retained_model();
        }
        match self.observed_capability(Capability::Models) {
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
        if op == Capability::StructuredContent {
            if declared.structured == CapabilityObservation::Supported
                && declared.content(self.inner.as_ref()).is_none()
            {
                return CapabilityObservation::Unsupported;
            }
            return declared.structured;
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
            let request = self.inner.steer(text, ids, turn);
            if ids.is_empty() {
                declared.binding.record(Capability::Steer, request).await
            } else {
                request.await
            }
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
            let result = self
                .inner
                .set_session_config(patch)
                .await
                .map_err(|error| checked_error(patch, error));
            if let (Some(declared), Err(error)) = (&self.declared, &result)
                && error.category == DriverError::CapabilityUnsupported
                && error.applied_patch.is_empty()
            {
                declared.record_denial(Feature::single(
                    &[
                        (patch.model.is_some(), Capability::Models),
                        (patch.permission_mode.is_some(), Capability::PermissionModes),
                    ],
                    SessionOptionScope::Session,
                    &patch.session_options,
                ));
            }
            result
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
