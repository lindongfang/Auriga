//! 观测只在当前工厂、配置世代和目标绑定内有效。
use super::{
    Arc, Driver, DriverError, DriverTrack, FactoryBackend, HarnessCapabilities,
    HarnessInitialSessionConfig, HarnessLaunchSpec, Lease, OpenedHarnessSession,
};
use auriga_harness_api::{Capability as C, CapabilityDeclaration as D, CapabilityObservation as O};
impl FactoryBackend {
    pub(super) fn implements(driver: &dyn Driver, op: C) -> bool {
        !driver.contradicts(op)
            && match op {
                C::ForkLatest => driver.fork_api().is_some(),
                C::List => driver.list_api().is_some(),
                C::Preview => driver.preview_api().is_some(),
                C::Delete => driver.delete_api().is_some(),
                _ => true,
            }
    }
    fn available(&self, op: C) -> bool {
        let driver = self
            .instance
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        driver.is_none_or(|d| Self::implements(d.as_ref(), op))
    }
    pub(super) fn project(&self, mut c: HarnessCapabilities, session: bool) -> HarnessCapabilities {
        let Some(decl) = &self.declarations else {
            return c;
        };
        let enabled = |op, observed| {
            self.available(op)
                && match decl.get(op) {
                    D::Unsupported => false,
                    D::Fixed => true,
                    D::Negotiated => session && observed,
                }
        };
        c.supports_fork = enabled(C::ForkLatest, c.supports_fork);
        c.supports_native_resume = enabled(C::Resume, c.supports_native_resume);
        c.supports_external_sessions = enabled(C::List, c.supports_external_sessions);
        c.supports_external_preview = enabled(C::Preview, c.supports_external_preview);
        c.supports_review = enabled(C::Review, c.supports_review);
        c.supports_effort = enabled(C::Effort, c.supports_effort);
        c.supports_steer = enabled(C::Steer, c.supports_steer);
        c.supports_revert = enabled(C::Revert, c.supports_revert);
        c.supports_interactive_approval = enabled(C::Approval, c.supports_interactive_approval);
        c.supports_elicitation = enabled(C::Elicitation, c.supports_elicitation);
        c.supports_image_attachments = enabled(C::Images, c.supports_image_attachments);
        c.supports_structured_diff = enabled(C::FileDiff, c.supports_structured_diff);
        c.supports_usage_telemetry = enabled(C::Usage, c.supports_usage_telemetry);
        if !c.supports_effort {
            c.supported_efforts.clear();
        }
        if !enabled(C::Models, true) {
            c.models.clear();
            c.default_model = None;
        }
        if !enabled(C::PermissionModes, true) {
            c.permission_modes.clear();
            c.default_permission_mode = None;
        }
        if !enabled(C::Options, true) {
            c.option_descriptors.clear();
        }
        c.option_descriptors.retain(|d| safe_key(&d.key));
        c
    }

    pub(super) async fn accept_open(
        &self,
        previous: &Lease,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        opened: &mut OpenedHarnessSession,
        delivered: Option<HarnessInitialSessionConfig>,
    ) -> Result<(), DriverError> {
        let Some(declarations) = &self.declarations else {
            if self.observations.current_open(spec, id, previous) {
                opened.handle = Arc::new(super::session::BoundSession::legacy(Arc::clone(
                    &opened.handle,
                )));
                return Ok(());
            }
            let _ = opened.handle.shutdown().await;
            return Err(DriverError::InternalUnavailable);
        };
        let raw = opened
            .session_capabilities
            .take()
            .unwrap_or_else(|| HarnessCapabilities {
                driver_track: DriverTrack::Native,
                ..Default::default()
            });
        let mut capabilities = self.project(raw, true);
        let Some(handle) = super::session::BoundSession::bind(
            opened.handle.clone(),
            &mut capabilities,
            declarations,
            delivered,
            |op| self.available(op),
            |binding| {
                self.observations.replace(
                    spec,
                    id,
                    previous,
                    opened.native_session_id.as_deref(),
                    binding,
                )
            },
        ) else {
            let _ = opened.handle.shutdown().await;
            return Err(DriverError::InternalUnavailable);
        };
        opened.handle = Arc::new(handle);
        opened.session_capabilities = Some(capabilities);
        Ok(())
    }

    pub(super) async fn confirm(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        op: C,
    ) -> Result<Option<bool>, DriverError> {
        if self.declarations.is_none() {
            return Ok(None);
        }
        let binding = self.observations.acquire(spec, id);
        self.confirm_on(&binding, spec, id, op).await
    }
    pub(super) async fn confirm_on(
        &self,
        binding: &Lease,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        op: C,
    ) -> Result<Option<bool>, DriverError> {
        let Some(decl) = &self.declarations else {
            return Ok(None);
        };
        if binding.denied(op) {
            return Ok(Some(false));
        }
        let mode = decl.get(op);
        // 缓存的肯定仍须有真实入口。检查驱动时不持有索引锁或结果表锁。
        let needs_content = op == C::StructuredContent
            && (mode == D::Fixed || binding.observed(op) == O::Supported);
        let available = self.available(op) && (!needs_content || binding.has_content_entry());
        if !self.observations.current(spec, id, binding) {
            return Err(DriverError::InternalUnavailable);
        }
        if !available {
            binding.deny(op);
            return Ok(Some(false));
        }
        match mode {
            D::Unsupported => return Ok(Some(false)),
            D::Fixed => return Ok(Some(!binding.denied(op))),
            D::Negotiated => {}
        }
        let slot = binding.flight(op);
        let current_denial = || {
            if !self.observations.current(spec, id, binding) {
                return Err(DriverError::InternalUnavailable);
            }
            Ok(binding.denied(op))
        };
        let observed = slot
            .get_or_try_init(|| async {
                // 取消或失败后，等待者仍可能持有已被实发否定替换的旧槽。
                if current_denial()? {
                    return Ok(O::Unsupported);
                }
                let driver = self.instance()?;
                let implemented = Self::implements(driver.as_ref(), op);
                // 自定义入口检查允许回调，期间原记录可能被替换或收窄。
                if current_denial()? || !implemented {
                    return Ok(O::Unsupported);
                }
                let answer = match driver.negotiate(op, spec, id).await {
                    Ok(O::Unknown) if op == C::Resume => Ok(O::Unknown),
                    Ok(O::Unknown) => Err(DriverError::InternalUnavailable),
                    Err(DriverError::CapabilityUnsupported) => Ok(O::Unsupported),
                    other => other,
                }?;
                // 句柄可同步读取此槽。核实反证、入口和原记录之后，才让肯定可见。
                let denied = answer == O::Unsupported
                    || !Self::implements(driver.as_ref(), op)
                    || (op == C::StructuredContent && !binding.has_content_entry());
                Ok(if current_denial()? || denied {
                    O::Unsupported
                } else {
                    answer
                })
            })
            .await?;
        if current_denial()? {
            return Ok(Some(false));
        }
        Ok(match observed {
            O::Unknown => None,
            O::Supported => Some(true),
            O::Unsupported => Some(false),
        })
    }
}

pub(super) fn invalid_model(value: &str) -> bool {
    value.trim().is_empty()
        || value.len() > 512
        || value.chars().count() > 256
        || value.chars().any(char::is_control)
}

pub(super) fn safe_key(key: &str) -> bool {
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/'))
    {
        return false;
    }
    let normalized: String = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    ![
        "model",
        "permissionmode",
        "effort",
        "args",
        "argv",
        "env",
        "environment",
        "credential",
        "credentials",
        "password",
        "apikey",
        "prompt",
        "instructions",
        "token",
        "secret",
    ]
    .iter()
    .any(|s| normalized.ends_with(s))
}

impl FactoryBackend {
    pub(super) async fn validate_initial(
        &self,
        spec: &HarnessLaunchSpec,
        config: &mut HarnessInitialSessionConfig,
    ) -> Result<(), DriverError> {
        let Some(decl) = &self.declarations else {
            return Ok(());
        };
        if config.model.is_some() && decl.get(C::Models) == D::Unsupported
            || config.permission_mode.is_some() && decl.get(C::PermissionModes) == D::Unsupported
            || !config.session_options.is_empty() && decl.get(C::Options) == D::Unsupported
        {
            return Err(DriverError::CapabilityUnsupported);
        }
        if config.model.as_deref().is_some_and(invalid_model) || config.session_options.len() > 32 {
            return Err(DriverError::InvalidRequest);
        }
        if config.is_empty() {
            return Ok(());
        }
        for (requested, op) in [
            (config.model.is_some(), C::Models),
            (config.permission_mode.is_some(), C::PermissionModes),
            (!config.session_options.is_empty(), C::Options),
        ] {
            if requested && self.confirm(spec, None, op).await? != Some(true) {
                return Err(DriverError::CapabilityUnsupported);
            }
        }
        let driver = self.instance()?;
        let caps = driver.capabilities();
        for (requested, op) in [
            (config.model.is_some(), C::Models),
            (config.permission_mode.is_some(), C::PermissionModes),
            (!config.session_options.is_empty(), C::Options),
        ] {
            if requested && driver.contradicts(op) {
                return Err(DriverError::CapabilityUnsupported);
            }
        }
        if config
            .permission_mode
            .as_ref()
            .is_some_and(|mode| !caps.permission_modes.iter().any(|m| &m.id == mode))
        {
            return Err(DriverError::InvalidRequest);
        }
        super::session::validate_options(
            &caps,
            &config.session_options,
            auriga_harness_api::SessionOptionScope::Session,
        )?;
        if config.model == caps.default_model {
            config.model = None;
        }
        if config.permission_mode == caps.default_permission_mode {
            config.permission_mode = None;
        }
        config.session_options.retain(|key, value| {
            caps.option_descriptors
                .iter()
                .find(|d| &d.key == key)
                .is_none_or(|d| d.default_value.as_ref() != Some(value))
        });
        Ok(())
    }
}
