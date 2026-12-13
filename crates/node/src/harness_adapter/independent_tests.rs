use super::{HarnessRegistryConfig, HostHarnessAdapter};
use auriga_control_plane::ports::harness::{
    ColdOperation, HarnessLaunchSpec, HarnessPort, NativeDeletion,
};
use auriga_harness_api as api;
use auriga_platform::{env::LoginEnvSnapshot, process::ManagedProcessRegistry};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

struct Independent(Arc<AtomicUsize>);
impl api::DriverFactory for Independent {
    fn descriptor(&self) -> api::DriverDescriptor {
        api::DriverDescriptor {
            id: "sample".into(),
            display_name: "sample".into(),
            track: api::DriverTrack::Native,
            lifecycle: api::NativeLifecycle::SharedServer,
            native_session_prefix: Some("sample:"),
        }
    }
    fn capability_declarations(&self) -> Option<api::DriverCapabilityDeclarations> {
        Some(
            api::DriverCapabilityDeclarations::default()
                .with(api::Capability::Delete, api::CapabilityDeclaration::Fixed)
                .with(
                    api::Capability::ForkLatest,
                    api::CapabilityDeclaration::Negotiated,
                ),
        )
    }
    fn create(&self) -> Result<Arc<dyn api::Driver>, api::DriverError> {
        Ok(Arc::new(Self(self.0.clone())))
    }
}
impl api::Driver for Independent {
    fn capabilities(&self) -> api::HarnessCapabilities {
        api::HarnessCapabilities {
            driver_track: api::DriverTrack::Native,
            ..Default::default()
        }
    }
    fn start(
        &self,
        _: api::HarnessLaunchSpec,
        _: api::HarnessInitialSessionConfig,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> api::BoxFuture<'_, Result<api::OpenedHarnessSession, api::DriverError>> {
        panic!("no session creation")
    }
    fn shutdown(&self) -> api::BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn delete_api(&self) -> Option<&dyn api::DeleteApi> {
        Some(self)
    }
    fn fork_api(&self) -> Option<&dyn api::ForkApi> {
        Some(self)
    }
    fn negotiate<'a>(
        &'a self,
        _: api::Capability,
        spec: &'a api::HarnessLaunchSpec,
        _: Option<&'a str>,
    ) -> api::BoxFuture<'a, Result<api::CapabilityObservation, api::DriverError>> {
        assert_eq!(spec.workspace_path, "source");
        self.0.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(api::CapabilityObservation::Supported) })
    }
}
impl api::ForkApi for Independent {
    fn fork_latest(
        &self,
        spec: api::HarnessLaunchSpec,
        id: String,
    ) -> api::BoxFuture<'_, Result<String, api::DriverError>> {
        assert_eq!(spec.workspace_path, "target");
        if id == "sample:reject" {
            return Box::pin(async { Err(api::DriverError::CapabilityUnsupported) });
        }
        assert_eq!(id, "sample:src");
        Box::pin(async { Ok("sample:child".into()) })
    }
}
impl api::DeleteApi for Independent {
    fn delete(
        &self,
        _: api::HarnessLaunchSpec,
        id: String,
    ) -> api::BoxFuture<'_, Result<api::NativeDeletion, api::DriverError>> {
        Box::pin(async move {
            Ok(match id.as_str() {
                "sample:deleted" => api::NativeDeletion::Deleted,
                "sample:archive" => api::NativeDeletion::Archived,
                _ => api::NativeDeletion::NotDeleted,
            })
        })
    }
}
#[tokio::test]
async fn node_keeps_delete_outcomes_and_source_workspace() {
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(2),
    )
    .unwrap();
    let probes = Arc::new(AtomicUsize::new(0));
    adapter
        .register_factory(Arc::new(Independent(probes.clone())))
        .unwrap();
    let spec = HarnessLaunchSpec {
        harness_id: "sample".into(),
        workspace_path: "source".into(),
        root_session_id: Some("root".into()),
    };
    for (id, expected) in [
        ("sample:deleted", NativeDeletion::Deleted),
        ("sample:archive", NativeDeletion::Archived),
        ("sample:none", NativeDeletion::NotDeleted),
    ] {
        assert_eq!(
            adapter
                .delete_native_detailed(spec.clone(), id.into())
                .await
                .unwrap(),
            expected
        );
    }
    assert_eq!(
        adapter
            .confirm_operation(spec.clone(), Some("sample:src".into()), ColdOperation::Fork)
            .await
            .unwrap(),
        Some(true)
    );
    let target = HarnessLaunchSpec {
        workspace_path: "target".into(),
        ..spec.clone()
    };
    assert_eq!(
        adapter
            .fork_from_workspace("source".into(), target.clone(), "sample:src".into())
            .await
            .unwrap(),
        "sample:child"
    );
    assert_eq!(probes.load(Ordering::Relaxed), 1);
    let supports = |id| {
        adapter
            .capabilities_for_binding(spec.clone(), Some(id))
            .unwrap()
            .supports_fork
    };
    assert!(supports("sample:src"));
    for _ in 0..2 {
        assert!(
            adapter
                .fork_from_workspace("source".into(), target.clone(), "sample:reject".into())
                .await
                .is_err()
        );
        assert!(!supports("sample:reject"));
        assert!(supports("sample:src"));
    }
    assert_eq!(probes.load(Ordering::Relaxed), 2);
    adapter.shutdown().await;
}
