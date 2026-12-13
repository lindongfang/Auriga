//! 独立驱动工厂与内置后端共用注册校验、别名和生命周期。
use super::{
    descriptor::HarnessDescriptor,
    kernel::attachments::{AttachmentAccessGuard, read_bounded_inline_bytes},
    registry::{DriverPluginRegistry, RegistrationError},
    spi::{DriverRuntimeConfig, HarnessDriverBackend, StaticDriverPlugin},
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

struct FactoryBackend {
    factory: Arc<dyn DriverFactory>,
    lifecycle: NativeLifecycle,
    instance: Mutex<Option<Arc<dyn Driver>>>,
}
impl FactoryBackend {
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
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }
    fn native_lifecycle(&self) -> Option<NativeLifecycle> {
        Some(self.lifecycle)
    }
    fn capabilities(&self) -> HarnessCapabilities {
        self.instance
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|d| d.capabilities()))
            .unwrap_or_else(|| HarnessCapabilities {
                driver_track: DriverTrack::Native,
                ..Default::default()
            })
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
            self.instance()?
                .start(spec, HarnessInitialSessionConfig::default(), attachments)
                .await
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
            let session = self.instance()?.start(spec, config, attachments).await?;
            Ok(StartedHarnessSession {
                session,
                initial_config_applied: true,
            })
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
            self.instance()?.resume(spec, id, attachments).await
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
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
    /// 未登记、非独立驱动或驱动创建失败。
    pub async fn open(
        &self,
        spec: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> Result<OpenedHarnessSession, DriverError> {
        let driver = self
            .backend_for(&spec.harness_id)
            .ok_or(DriverError::InvalidRequest)?
            .independent_driver()?;
        driver.start(spec, config, attachments).await
    }
}
