//! 同一有效原生来源、两个名称及相反的能力声明。名称和业务入口各自独立。
use super::*;
use api::{Capability, CapabilityDeclaration as Decl};
use auriga_protocol::ContractErrorCategory;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Supported,
    Unsupported,
    Missing,
    NegotiatedNo,
}

#[derive(Clone)]
struct Named {
    name: &'static str,
    mode: Mode,
    created: Arc<AtomicUsize>,
    probes: Arc<AtomicUsize>,
    forks: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
}
impl Named {
    fn count(&self) -> (usize, usize, usize, usize) {
        (
            self.created.load(Ordering::Relaxed),
            self.probes.load(Ordering::Relaxed),
            self.forks.load(Ordering::Relaxed),
            self.closed.load(Ordering::Relaxed),
        )
    }
}
impl api::DriverFactory for Named {
    fn descriptor(&self) -> api::DriverDescriptor {
        let mut d = api::DriverFactory::descriptor(&Independent(Arc::default()));
        d.id = self.name.into();
        d
    }
    fn capability_declarations(&self) -> Option<api::DriverCapabilityDeclarations> {
        let how = match self.mode {
            Mode::Supported | Mode::Missing => Decl::Fixed,
            Mode::Unsupported => Decl::Unsupported,
            Mode::NegotiatedNo => Decl::Negotiated,
        };
        Some(api::DriverCapabilityDeclarations::default().with(Capability::ForkLatest, how))
    }
    fn create(&self) -> Result<Arc<dyn api::Driver>, api::DriverError> {
        self.created.fetch_add(1, Ordering::Relaxed);
        Ok(Arc::new(self.clone()))
    }
}
impl api::Driver for Named {
    fn capabilities(&self) -> api::HarnessCapabilities {
        api::HarnessCapabilities {
            driver_track: api::DriverTrack::Native,
            supports_fork: true,
            ..Default::default()
        }
    }
    fn start(
        &self,
        _: api::HarnessLaunchSpec,
        _: api::HarnessInitialSessionConfig,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> api::BoxFuture<'_, Result<api::OpenedHarnessSession, api::DriverError>> {
        panic!("unrelated session start")
    }
    fn shutdown(&self) -> api::BoxFuture<'_, ()> {
        self.closed.fetch_add(1, Ordering::Relaxed);
        Box::pin(async {})
    }
    fn fork_api(&self) -> Option<&dyn api::ForkApi> {
        (self.mode != Mode::Missing).then_some(self)
    }
    fn negotiate<'a>(
        &'a self,
        c: Capability,
        spec: &'a api::HarnessLaunchSpec,
        id: Option<&'a str>,
    ) -> api::BoxFuture<'a, Result<api::CapabilityObservation, api::DriverError>> {
        assert_eq!(self.mode, Mode::NegotiatedNo);
        assert_eq!(spec.workspace_path, "source");
        assert_eq!(id, Some("sample:src"));
        assert_eq!(c, Capability::ForkLatest);
        self.probes.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(api::CapabilityObservation::Unsupported) })
    }
}
impl api::ForkApi for Named {
    fn fork_latest(
        &self,
        spec: api::HarnessLaunchSpec,
        id: String,
    ) -> api::BoxFuture<'_, Result<String, api::DriverError>> {
        assert_eq!(spec.harness_id, self.name);
        self.forks.fetch_add(1, Ordering::Relaxed);
        Box::pin(
            async move { api::ForkApi::fork_latest(&Independent(Arc::default()), spec, id).await },
        )
    }
}

#[tokio::test]
async fn dreg_006_same_source_different_names_follow_only_the_registered_capabilities() {
    for name in ["first", "second"] {
        for mode in [
            Mode::Supported,
            Mode::Unsupported,
            Mode::Missing,
            Mode::NegotiatedNo,
        ] {
            let adapter = HostHarnessAdapter::with_env_and_timeout(
                ManagedProcessRegistry::new(),
                HarnessRegistryConfig::new(),
                LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
                Duration::from_secs(2),
            )
            .unwrap();
            let sample = Named {
                name,
                mode,
                created: Arc::default(),
                probes: Arc::default(),
                forks: Arc::default(),
                closed: Arc::default(),
            };
            adapter.register_factory(Arc::new(sample.clone())).unwrap();
            let source = HarnessLaunchSpec {
                harness_id: name.into(),
                workspace_path: "source".into(),
                root_session_id: Some("root".into()),
            };
            let bound = || {
                adapter
                    .capabilities_for_binding(source.clone(), Some("sample:src"))
                    .unwrap()
                    .supports_fork
            };
            let declared = matches!(mode, Mode::Supported | Mode::Missing);
            assert_eq!(adapter.capabilities(name).await.supports_fork, declared);
            assert_eq!(bound(), declared);
            assert_eq!(sample.count(), (0, 0, 0, 0));
            let target = HarnessLaunchSpec {
                workspace_path: "target".into(),
                ..source.clone()
            };
            let request = || {
                adapter.fork_from_workspace("source".into(), target.clone(), "sample:src".into())
            };
            if mode == Mode::Supported {
                assert_eq!(request().await.unwrap(), "sample:child");
            } else {
                for _ in 0..2 {
                    assert_eq!(
                        request().await,
                        Err(ContractErrorCategory::CapabilityUnsupported)
                    );
                    assert!(!bound());
                }
            }
            assert_eq!(bound(), mode == Mode::Supported);
            adapter.shutdown().await;
            let created = usize::from(mode != Mode::Unsupported);
            assert_eq!(
                sample.count(),
                (
                    created,
                    usize::from(mode == Mode::NegotiatedNo),
                    usize::from(mode == Mode::Supported),
                    created
                )
            );
        }
    }
}
