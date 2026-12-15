//! 独立驱动工厂与内置后端共用注册校验、别名和生命周期。
use super::{
    descriptor::HarnessDescriptor,
    kernel::attachments::{AttachmentAccessGuard, read_bounded_inline_bytes},
    registry::{DriverPluginRegistry, RegistrationError},
    spi::{DriverRuntimeConfig, ForkDenialCheck, HarnessDriverBackend, StaticDriverPlugin},
};
use auriga_harness_api::{
    Attachment, AttachmentReader, BoxFuture, Driver, DriverDescriptor, DriverError, DriverFactory,
    DriverTrack, HarnessCapabilities, HarnessInitialSessionConfig, HarnessLaunchSpec,
    NativeLifecycle, OpenedHarnessSession, StartedHarnessSession,
};
use std::sync::{Arc, Mutex};

struct Decl(DriverDescriptor);
impl HarnessDescriptor for Decl {
    fn harness_id(&self) -> &str {
        &self.0.id
    }
    fn display_name(&self) -> &str {
        &self.0.display_name
    }
    fn driver_track(&self) -> DriverTrack {
        self.0.track
    }
    fn native_lifecycle(&self) -> NativeLifecycle {
        self.0.lifecycle
    }
}

struct ScopedReader {
    guard: Arc<dyn AttachmentAccessGuard>,
    root: String,
    limit: u64,
}
impl AttachmentReader for ScopedReader {
    fn read(&self, id: &str, max: usize) -> Result<Attachment, DriverError> {
        let (_, mut file, size, mime) = self.guard.open(&self.root, id)?;
        let limit = self.limit.min(max as u64);
        if size > limit {
            return Err(DriverError::InvalidRequest);
        }
        let bytes =
            read_bounded_inline_bytes(&mut file, limit)?.ok_or(DriverError::InvalidRequest)?;
        Ok(Attachment {
            bytes,
            media_type: mime.into(),
        })
    }
}
fn reader(
    spec: &HarnessLaunchSpec,
    runtime: &DriverRuntimeConfig,
) -> Option<Arc<dyn AttachmentReader>> {
    Some(Arc::new(ScopedReader {
        guard: runtime.attachment_guard.clone()?,
        root: spec.root_session_id.clone()?,
        limit: runtime.attachment_budget.max_single_inline_bytes,
    }))
}

mod binding;
mod effective;
mod session;
use auriga_harness_api::{Capability, ExternalPreviewResult, ExternalSessionPage, NativeDeletion};
use binding::{Lease, Observations};
struct FactoryBackend {
    observations: Observations,
    declarations: Option<auriga_harness_api::DriverCapabilityDeclarations>,
    factory: Arc<dyn DriverFactory>,
    lifecycle: NativeLifecycle,
    instance: Mutex<Option<Arc<dyn Driver>>>,
}
impl FactoryBackend {
    fn baseline(&self) -> HarnessCapabilities {
        let snapshot = self
            .instance
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|d| d.capabilities()))
            .unwrap_or_else(|| HarnessCapabilities {
                driver_track: DriverTrack::Native,
                ..Default::default()
            });
        self.project(snapshot, false)
    }
    fn catalog(&self, harness: Option<&str>, workspace: Option<&str>) -> HarnessCapabilities {
        let mut caps = self.baseline();
        if self.declarations.is_some() {
            self.observations
                .restrict_catalog(harness, workspace, &mut caps);
        }
        caps
    }
    fn instance(&self) -> Result<Arc<dyn Driver>, DriverError> {
        let mut slot = self
            .instance
            .lock()
            .map_err(|_| DriverError::InternalUnavailable)?;
        if let Some(d) = slot.as_ref() {
            return Ok(d.clone());
        }
        let d = self.factory.create()?;
        if d.capabilities().driver_track != DriverTrack::Native {
            return Err(DriverError::CapabilityUnsupported);
        }
        *slot = Some(d.clone());
        Ok(d)
    }
}
impl HarnessDriverBackend for FactoryBackend {
    fn checks_session_inputs(&self) -> bool {
        self.declarations.is_some()
    }

    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }
    fn native_lifecycle(&self) -> Option<NativeLifecycle> {
        Some(self.lifecycle)
    }
    fn capabilities(&self) -> HarnessCapabilities {
        self.catalog(None, None)
    }
    fn capabilities_for_binding(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        self.declarations.as_ref()?;
        let binding = self.observations.lookup(spec, id);
        let mut caps = binding
            .as_ref()
            .and_then(|b| b.snapshot.clone())
            .map_or_else(|| self.baseline(), |c| self.project(c, true));
        if let Some(binding) = binding {
            use auriga_harness_api::CapabilityObservation::Supported;
            if binding.snapshot.is_none() {
                caps.supports_fork |= binding.observed(Capability::ForkLatest) == Supported;
                caps.supports_review |= binding.observed(Capability::Review) == Supported;
                caps.supports_effort |= binding.observed(Capability::Effort) == Supported;
                caps = self.project(caps, true);
            }
            binding.restrict(&mut caps);
        }
        Some(caps)
    }
    fn session_capabilities_for(
        &self,
        harness: &str,
        workspace: Option<&str>,
    ) -> Option<crate::external::SessionCapabilities> {
        Some(crate::external::SessionCapabilities {
            capabilities: self.catalog(Some(harness), workspace),
            permission_source: if self.declarations.as_ref().is_some_and(|d| {
                d.get(Capability::PermissionModes)
                    == auriga_harness_api::CapabilityDeclaration::Negotiated
            }) {
                crate::external::PermissionModeSource::Pending
            } else {
                crate::external::PermissionModeSource::Static
            },
        })
    }
    fn open_reported(
        &self,
        spec: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        Box::pin(async move {
            let binding = self.observations.begin_open(&spec);
            let mut config = config;
            self.validate_initial(&spec, &mut config).await?;
            let mut started = self
                .instance()?
                .start_reported(spec.clone(), config.clone(), attachments)
                .await?;
            self.accept_open(&binding, &spec, None, &mut started.session, Some(config))
                .await?;
            Ok(started)
        })
    }
    fn confirm_operation<'a>(
        &'a self,
        spec: &'a HarnessLaunchSpec,
        id: Option<&'a str>,
        op: Capability,
    ) -> BoxFuture<'a, Result<Option<bool>, DriverError>> {
        Box::pin(self.confirm(spec, id, op))
    }
    fn bump_harness_generation(&self, _: &str) {
        self.observations.invalidate();
    }
    fn independent_driver(&self) -> Result<Arc<dyn Driver>, DriverError> {
        self.instance()
    }
    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async move {
            let attachments = reader(&spec, &runtime);
            Ok(self
                .open_reported(spec, HarnessInitialSessionConfig::default(), attachments)
                .await?
                .session)
        })
    }
    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        Box::pin(async move {
            let attachments = reader(&spec, &runtime);
            self.open_reported(spec, config, attachments).await
        })
    }
    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async move {
            let attachments = reader(&spec, &runtime);
            let binding = self.observations.acquire(&spec, Some(&id));
            if self
                .confirm_on(&binding, &spec, Some(&id), Capability::Resume)
                .await?
                == Some(false)
            {
                return Err(DriverError::CapabilityUnsupported);
            }
            let driver = self.instance()?;
            if self.declarations.is_some() && !Self::implements(driver.as_ref(), Capability::Resume)
            {
                binding.deny(Capability::Resume);
                return Err(DriverError::CapabilityUnsupported);
            }
            let mut opened = binding
                .record(
                    Capability::Resume,
                    driver.resume(spec.clone(), id.clone(), attachments),
                )
                .await?;
            self.accept_open(&binding, &spec, Some(&id), &mut opened, None)
                .await?;
            Ok(opened)
        })
    }
    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverError>> {
        Box::pin(bounded(runtime, self.list(spec, cursor)))
    }
    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverError>> {
        Box::pin(bounded(runtime, self.preview(spec, id)))
    }
    fn fork_from_workspace(
        &self,
        source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        Box::pin(bounded(
            runtime,
            self.fork_from(source_workspace, target, id, None),
        ))
    }
    fn fork_with_denial_check<'a>(
        &'a self,
        source_workspace: String,
        target: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
        check: &'a mut Option<ForkDenialCheck>,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        *check = None;
        Box::pin(bounded(
            runtime,
            self.fork_from(source_workspace, target, id, Some(check)),
        ))
    }
    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        Box::pin(bounded(runtime, self.fork(spec, id)))
    }
    fn delete_native_detailed(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<NativeDeletion, DriverError>> {
        Box::pin(bounded(runtime, self.delete(spec, id)))
    }
    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, DriverError>> {
        Box::pin(async move {
            Ok(self.delete_native_detailed(spec, id, runtime).await? == NativeDeletion::Deleted)
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.observations.invalidate();
            let instance = self
                .instance
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(instance) = instance {
                instance.shutdown().await;
            }
        })
    }
}
impl DriverPluginRegistry {
    /// 只登记静态描述，在第一次实际打开时实例化。
    /// # Errors
    /// 非原生轨道或名称、前缀冲突时保持原目录。
    pub fn register_factory(
        &mut self,
        factory: Arc<dyn DriverFactory>,
    ) -> Result<(), RegistrationError> {
        let desc = factory.descriptor();
        let prefix = desc.native_session_prefix;
        let backend = FactoryBackend {
            observations: Observations::default(),
            declarations: factory.capability_declarations(),
            factory,
            lifecycle: desc.lifecycle,
            instance: Mutex::new(None),
        };
        self.register(Arc::new(
            StaticDriverPlugin::new(Arc::new(Decl(desc)), Arc::new(backend))
                .with_native_session_prefix(prefix),
        ))
    }
    /// # Errors
    /// 旧签名仅允许空配置。非空配置须改用 [`Self::open_reported`]。
    pub async fn open(
        &self,
        spec: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> Result<OpenedHarnessSession, DriverError> {
        if !config.is_empty() {
            return Err(DriverError::CapabilityUnsupported);
        }
        Ok(self.open_reported(spec, config, attachments).await?.session)
    }

    /// 返回本次补丁的真实消费情况，调用方只对未消费的显式项更新一次。
    /// # Errors
    /// 未注册、旧驱动无法报告非空配置或驱动拒绝创建。
    pub async fn open_reported(
        &self,
        spec: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> Result<StartedHarnessSession, DriverError> {
        let driver = self
            .backend_for(&spec.harness_id)
            .ok_or(DriverError::InvalidRequest)?;
        driver.open_reported(spec, config, attachments).await
    }
}

#[cfg(test)]
mod tests;

async fn bounded<T>(
    runtime: DriverRuntimeConfig,
    operation: impl std::future::Future<Output = Result<T, DriverError>>,
) -> Result<T, DriverError> {
    tokio::select! {
        biased;
        ()=runtime.shutdown_token.cancelled()=>Err(DriverError::InternalUnavailable),
        result=tokio::time::timeout(runtime.request_timeout,operation)=>result.map_err(|_|DriverError::InternalUnavailable)?,
    }
}

impl FactoryBackend {
    async fn operation(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        op: Capability,
    ) -> Result<(Arc<dyn Driver>, Lease), DriverError> {
        if id.is_some_and(|s| s.trim().is_empty()) {
            return Err(DriverError::InvalidRequest);
        }
        let binding = self.observations.acquire(spec, id);
        let driver = self.operation_on(&binding, spec, id, op).await?;
        Ok((driver, binding))
    }
    async fn operation_on(
        &self,
        binding: &Lease,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        op: Capability,
    ) -> Result<Arc<dyn Driver>, DriverError> {
        if self.confirm_on(binding, spec, id, op).await? != Some(true) {
            return Err(DriverError::CapabilityUnsupported);
        }
        let driver = self.instance()?;
        if !Self::implements(driver.as_ref(), op) {
            binding.deny(op);
            return Err(DriverError::CapabilityUnsupported);
        }
        Ok(driver)
    }
    async fn fork(&self, spec: HarnessLaunchSpec, id: String) -> Result<String, DriverError> {
        self.fork_from(spec.workspace_path.clone(), spec, id, None)
            .await
    }
    async fn fork_from(
        &self,
        workspace_path: String,
        spec: HarnessLaunchSpec,
        id: String,
        check: Option<&mut Option<ForkDenialCheck>>,
    ) -> Result<String, DriverError> {
        if id.trim().is_empty() {
            return Err(DriverError::InvalidRequest);
        }
        let source = HarnessLaunchSpec {
            workspace_path,
            ..spec.clone()
        };
        let op = Capability::ForkLatest;
        let binding = self.observations.acquire(&source, Some(&id));
        // 协商拒绝和实际分叉拒绝都要回到发起确认时的源记录核验。
        let result = match self.operation_on(&binding, &source, Some(&id), op).await {
            Ok(driver) => {
                binding
                    .record(op, async {
                        driver
                            .fork_api()
                            .ok_or(DriverError::CapabilityUnsupported)?
                            .fork_latest(spec, id)
                            .await
                    })
                    .await
            }
            Err(error) => Err(error),
        };
        if matches!(result, Err(DriverError::CapabilityUnsupported))
            && binding.denied(op)
            && let Some(check) = check
        {
            *check = binding.fork_denial_check();
        }
        result
    }
    async fn list(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> Result<ExternalSessionPage, DriverError> {
        let (driver, binding) = self.operation(&spec, None, Capability::List).await?;
        binding
            .record(
                Capability::List,
                driver
                    .list_api()
                    .ok_or(DriverError::CapabilityUnsupported)?
                    .list(spec.clone(), cursor),
            )
            .await
    }
    async fn preview(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
    ) -> Result<ExternalPreviewResult, DriverError> {
        let (driver, binding) = self
            .operation(&spec, Some(&id), Capability::Preview)
            .await?;
        let raw = binding
            .record(
                Capability::Preview,
                driver
                    .preview_api()
                    .ok_or(DriverError::CapabilityUnsupported)?
                    .preview(spec.clone(), id.clone()),
            )
            .await?;
        Ok(crate::external::ExternalPreviewBudget::enforce_for_session_preview(raw, &id))
    }
    async fn delete(
        &self,
        spec: HarnessLaunchSpec,
        id: String,
    ) -> Result<NativeDeletion, DriverError> {
        let (driver, binding) = self.operation(&spec, Some(&id), Capability::Delete).await?;
        binding
            .record(
                Capability::Delete,
                driver
                    .delete_api()
                    .ok_or(DriverError::CapabilityUnsupported)?
                    .delete(spec.clone(), id.clone()),
            )
            .await
    }
}
