use super::*;
use auriga_harness_api::{
    CapabilityDeclaration as D, CapabilityObservation as O,
    DriverCapabilityDeclarations as Declarations, HarnessSessionHandle, mpsc,
};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct Fixture {
    missing: bool,
    anonymous: std::sync::atomic::AtomicBool,
    contradiction: std::sync::atomic::AtomicBool,
    resumes: AtomicUsize,
    reject_fork: std::sync::atomic::AtomicBool,
    hide_fork: std::sync::atomic::AtomicBool,
    temporary_fork: std::sync::atomic::AtomicBool,
    fork_targets: Mutex<Vec<String>>,
    calls: AtomicUsize,
    declarations: Option<Declarations>,
    probes: AtomicUsize,
    answered: std::sync::atomic::AtomicBool,
    after_negotiation: Mutex<Option<Box<dyn FnOnce() -> bool + Send>>>,
    effort_check: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pending_probe: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    negotiated: Mutex<Option<Result<O, DriverError>>>,
    reader: Arc<Mutex<Option<Arc<dyn AttachmentReader>>>>,
    reports: Mutex<Vec<HarnessInitialSessionConfig>>,
    session_handle: Mutex<Option<Arc<dyn HarnessSessionHandle>>>,
    session_caps: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    closes: AtomicUsize,
    created: AtomicUsize,
    starts: AtomicUsize,
}

struct Factory(Arc<Fixture>);
impl DriverFactory for Factory {
    fn capability_declarations(&self) -> Option<Declarations> {
        self.0.declarations.clone()
    }
    fn descriptor(&self) -> DriverDescriptor {
        DriverDescriptor {
            id: "fixture".into(),
            display_name: "Example".into(),
            track: DriverTrack::Native,
            lifecycle: NativeLifecycle::SharedServer,
            native_session_prefix: Some("fixture:"),
        }
    }
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError> {
        self.0.created.fetch_add(1, Ordering::Relaxed);
        Ok(self.0.clone())
    }
}
impl Driver for Fixture {
    fn contradicts(&self, c: Capability) -> bool {
        if c == Capability::Effort {
            let hook = self.effort_check.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
        }
        if self.answered.load(Ordering::Acquire)
            && matches!(c, Capability::Models | Capability::StructuredContent)
        {
            let hook = self.after_negotiation.lock().unwrap().take();
            if let Some(hook) = hook {
                return hook();
            }
        }
        c == Capability::Resume && self.contradiction.load(Ordering::Relaxed)
    }
    fn resume(
        &self,
        spec: HarnessLaunchSpec,
        _: String,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        self.resumes.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            Ok(self
                .start_reported(spec, HarnessInitialSessionConfig::default(), attachments)
                .await?
                .session)
        })
    }
    fn fork_api(&self) -> Option<&dyn auriga_harness_api::ForkApi> {
        (!self.missing && !self.hide_fork.load(Ordering::Relaxed)).then_some(self)
    }
    fn list_api(&self) -> Option<&dyn auriga_harness_api::ListApi> {
        (!self.missing).then_some(self)
    }
    fn preview_api(&self) -> Option<&dyn auriga_harness_api::PreviewApi> {
        (!self.missing).then_some(self)
    }
    fn delete_api(&self) -> Option<&dyn auriga_harness_api::DeleteApi> {
        (!self.missing).then_some(self)
    }
    fn capabilities(&self) -> HarnessCapabilities {
        if let Some(caps) = &self.session_caps {
            return caps.clone();
        }
        HarnessCapabilities {
            driver_track: DriverTrack::Native,
            supports_fork: true,
            default_model: Some("driver-default".into()),
            ..Default::default()
        }
    }
    fn start(
        &self,
        _: HarnessLaunchSpec,
        _: HarnessInitialSessionConfig,
        _: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        self.starts.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Err(DriverError::InvalidRequest) })
    }
    fn negotiate<'a>(
        &'a self,
        _: Capability,
        _: &'a HarnessLaunchSpec,
        id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<O, DriverError>> {
        self.probes.fetch_add(1, Ordering::Relaxed);
        let pending = self.pending_probe.lock().unwrap().take();
        Box::pin(async move {
            if let Some(release) = pending {
                release.await.unwrap();
            }
            tokio::task::yield_now().await;
            self.answered.store(true, Ordering::Release);
            if let Some(reply) = *self.negotiated.lock().unwrap() {
                return reply;
            }
            Ok(if id == Some("unknown") {
                O::Unknown
            } else if id == Some("yes") {
                O::Supported
            } else {
                O::Unsupported
            })
        })
    }
    fn start_reported(
        &self,
        _: HarnessLaunchSpec,
        config: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, DriverError>> {
        *self.reader.lock().unwrap() = attachments;
        self.reports.lock().unwrap().push(config.clone());
        Box::pin(async move {
            if config.model.as_deref() == Some("fail") {
                return Err(DriverError::InvalidRequest);
            }
            let anonymous = self.anonymous.load(Ordering::Relaxed);
            if anonymous {
                tokio::task::yield_now().await;
            }
            Ok(StartedHarnessSession {
                initial_config_applied: config.model.as_deref() != Some("defer"),
                session: OpenedHarnessSession {
                    native_session_id: (!anonymous).then(|| "yes".into()),
                    handle: self
                        .session_handle
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or_else(|| Arc::new(Handle)),
                    events: mpsc::channel(1).1,
                    session_capabilities: Some(self.capabilities()),
                    initial_model: self.initial_model.clone(),
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::default(),
                },
            })
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        self.closes.fetch_add(1, Ordering::Relaxed);
        Box::pin(async {})
    }
}
fn spec() -> HarnessLaunchSpec {
    HarnessLaunchSpec {
        harness_id: "fixture".into(),
        workspace_path: "work".into(),
        root_session_id: Some("root".into()),
    }
}

#[tokio::test]
async fn snapshots_are_lazy_and_legacy_open_rejects_unreportable_config() {
    let fixture = Arc::new(Fixture::default());
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry
        .register_factory(Arc::new(Factory(fixture.clone())))
        .unwrap();
    let backend = registry.backend_for("fixture").unwrap();
    for _ in 0..2 {
        assert!(!backend.capabilities().supports_fork);
    }
    assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
    let patch = HarnessInitialSessionConfig {
        model: Some("custom".into()),
        ..Default::default()
    };
    assert!(matches!(
        registry.open(spec(), patch, None).await,
        Err(DriverError::CapabilityUnsupported)
    ));
    assert_eq!(fixture.starts.load(Ordering::Relaxed), 0);
}

struct Handle;
struct UnknownHandle;
impl HarnessSessionHandle for Handle {
    fn observed_capability(&self, op: Capability) -> O {
        if op == Capability::StructuredContent {
            O::Unsupported
        } else {
            O::Unknown
        }
    }
    fn structured(&self) -> Option<&dyn auriga_harness_api::StructuredSession> {
        Some(self)
    }
    fn prompt(&self, _: &str, _: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
}
fn setup(declarations: Option<Declarations>) -> (DriverPluginRegistry, Arc<Fixture>) {
    let fixture = Arc::new(Fixture {
        declarations,
        ..Default::default()
    });
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry
        .register_factory(Arc::new(Factory(fixture.clone())))
        .unwrap();
    (registry, fixture)
}
#[tokio::test]
async fn both_open_paths_preserve_actual_report_and_values() {
    let (registry, fixture) = setup(None);
    let backend = registry.backend_for("fixture").unwrap();
    for model in [None, Some("apply"), Some("defer"), Some("fail")] {
        let patch = HarnessInitialSessionConfig {
            model: model.map(str::to_owned),
            ..Default::default()
        };
        for result in [
            registry.open_reported(spec(), patch.clone(), None).await,
            backend
                .start_session_with_config(spec(), patch.clone(), runtime(&fixture))
                .await,
        ] {
            if model == Some("fail") {
                assert!(matches!(result, Err(DriverError::InvalidRequest)));
            } else {
                assert_eq!(
                    result.unwrap().initial_config_applied,
                    model != Some("defer")
                );
            }
        }
        assert_eq!(
            std::mem::take(&mut *fixture.reports.lock().unwrap()),
            [patch.clone(), patch]
        );
    }
}
#[tokio::test]
async fn declaration_switch_singleflight_and_generation() {
    let spec = spec();
    let op = Capability::ForkLatest;
    for (decl, want) in [
        (None, None),
        (Some(Declarations::default()), Some(false)),
        (Some(Declarations::default().with(op, D::Fixed)), Some(true)),
    ] {
        let (registry, fixture) = setup(decl);
        let backend = registry.backend_for("fixture").unwrap();
        assert_eq!(
            backend
                .confirm_operation(&spec, Some("yes"), op)
                .await
                .unwrap(),
            want
        );
        assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
        let session = registry
            .open(spec.clone(), HarnessInitialSessionConfig::default(), None)
            .await
            .unwrap();
        assert_eq!(
            session.session_capabilities.unwrap().supports_fork,
            want.unwrap_or(true)
        );
    }
    let (registry, fixture) = setup(Some(Declarations::default().with(op, D::Negotiated)));
    let backend = registry.backend_for("fixture").unwrap();
    let ask = |id| backend.confirm_operation(&spec, Some(id), op);
    let (a, b) = tokio::join!(ask("no"), ask("no"));
    assert_eq!(a.unwrap(), Some(false));
    assert_eq!(b.unwrap(), Some(false));
    assert_eq!(ask("no").await.unwrap(), Some(false));
    assert_eq!(ask("yes").await.unwrap(), Some(true));
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 2);
    let (late, ()) =
        tokio::join!(biased;ask("late"),async{backend.bump_harness_generation("fixture")});
    assert_eq!(late, Err(DriverError::InternalUnavailable));
    assert_eq!(ask("yes").await.unwrap(), Some(true));
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 4);
}

impl auriga_harness_api::ForkApi for Fixture {
    fn fork_latest(
        &self,
        launch: HarnessLaunchSpec,
        source: String,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        assert!(matches!(launch.workspace_path.as_str(), "work" | "other"));
        self.fork_targets
            .lock()
            .unwrap()
            .push(launch.workspace_path);
        assert_eq!(source, "yes");
        let reject = self.reject_fork.load(Ordering::Relaxed);
        let temporary = self.temporary_fork.load(Ordering::Relaxed);
        Box::pin(async move {
            tokio::task::yield_now().await;
            if temporary {
                Err(DriverError::InternalUnavailable)
            } else if reject {
                Err(DriverError::CapabilityUnsupported)
            } else {
                Ok("forked".into())
            }
        })
    }
}
impl auriga_harness_api::ListApi for Fixture {
    fn list(
        &self,
        _: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverError>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            Ok(ExternalSessionPage {
                sessions: vec![],
                next_cursor: cursor,
            })
        })
    }
}
impl auriga_harness_api::PreviewApi for Fixture {
    fn preview(
        &self,
        _: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverError>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        assert_eq!(id, "yes");
        Box::pin(async {
            Ok(ExternalPreviewResult {
                items: vec![auriga_harness_api::ExternalPreviewEntry {
                    kind: auriga_harness_api::TimelineItemKind::AssistantMessage,
                    text: "a".repeat(5000),
                    is_complete: true,
                    subagent_session_id: None,
                }],
                truncated: false,
            })
        })
    }
}
impl auriga_harness_api::DeleteApi for Fixture {
    fn delete(
        &self,
        _: HarnessLaunchSpec,
        id: String,
    ) -> BoxFuture<'_, Result<NativeDeletion, DriverError>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            Ok(match id.as_str() {
                "reject" => return Err(DriverError::CapabilityUnsupported),
                "archive" => NativeDeletion::Archived,
                "delete" => NativeDeletion::Deleted,
                _ => NativeDeletion::NotDeleted,
            })
        })
    }
}

fn operations(missing: bool) -> (FactoryBackend, Arc<Fixture>) {
    let fixture = Arc::new(Fixture {
        missing,
        ..Default::default()
    });
    let declarations = [
        Capability::ForkLatest,
        Capability::List,
        Capability::Preview,
        Capability::Delete,
    ]
    .into_iter()
    .fold(Declarations::default(), |d, c| d.with(c, D::Fixed));
    (
        FactoryBackend {
            observations: Observations::default(),
            declarations: Some(declarations),
            factory: Arc::new(Factory(fixture.clone())),
            lifecycle: NativeLifecycle::SharedServer,
            instance: Mutex::default(),
        },
        fixture,
    )
}
#[tokio::test]
async fn fixed_operations_forward_once_and_bound_preview() {
    let (backend, fixture) = operations(false);
    assert_eq!(
        backend.fork(spec(), String::new()).await,
        Err(DriverError::InvalidRequest)
    );
    assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
    assert_eq!(backend.fork(spec(), "yes".into()).await.unwrap(), "forked");
    assert_eq!(
        backend
            .list(spec(), Some("cursor".into()))
            .await
            .unwrap()
            .next_cursor
            .as_deref(),
        Some("cursor")
    );
    let preview = backend.preview(spec(), "yes".into()).await.unwrap();
    assert!(preview.truncated && preview.items[0].text.len() <= 4096);
    for (id, want) in [
        ("archive", NativeDeletion::Archived),
        ("delete", NativeDeletion::Deleted),
        ("none", NativeDeletion::NotDeleted),
    ] {
        assert_eq!(backend.delete(spec(), id.into()).await.unwrap(), want);
    }
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 6);
    assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
}
#[tokio::test]
async fn missing_entry_revokes_fixed_claim_before_target_call() {
    let (backend, fixture) = operations(true);
    for _ in 0..2 {
        assert_eq!(
            backend.fork(spec(), "yes".into()).await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            backend.list(spec(), None).await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            backend.preview(spec(), "yes".into()).await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            backend.delete(spec(), "yes".into()).await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert!(!backend.capabilities().supports_fork);
    }
    assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 0);
}

fn runtime(fixture: &Arc<Fixture>) -> DriverRuntimeConfig {
    use crate::{
        harness_adapter::BlobPromptBudget, harness_guardrails::HarnessRuntimeStore,
        login_env::LoginEnvProvider,
    };
    use auriga_platform::{env::LoginEnvSnapshot, process::ManagedProcessRegistry};
    use std::{collections::BTreeMap, time::Duration};
    DriverRuntimeConfig {
        descriptor: Arc::new(Decl(Factory(fixture.clone()).descriptor())),
        registry: ManagedProcessRegistry::new(),
        login_env: Arc::new(LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        )),
        request_timeout: Duration::from_secs(2),
        turn_idle_timeout: Duration::from_secs(600),
        approval_timeout: None,
        soft_cancel_grace_timeout: Duration::from_secs(1),
        staging_base: None,
        attachment_guard: None,
        attachment_budget: BlobPromptBudget::ACP_DEFAULT,
        runtime_store: Arc::new(HarnessRuntimeStore::in_memory()),
        shutdown_token: tokio_util::sync::CancellationToken::new(),
        staged_attachment_cleanup_delay: Duration::ZERO,
    }
}

#[tokio::test]
async fn unsupported_requests_never_create_or_resume_and_fixed_list_is_independent() {
    let (registry, fixture) = setup(Some(
        Declarations::default().with(Capability::List, D::Fixed),
    ));
    let driver = registry.backend_for("fixture").unwrap();
    let rt = runtime(&fixture);
    let denied = DriverError::CapabilityUnsupported;
    for _ in 0..2 {
        assert!(matches!(
            driver
                .resume_session(spec(), "yes".into(), rt.clone())
                .await,
            Err(DriverError::CapabilityUnsupported)
        ));
        assert_eq!(
            driver.fork_thread(spec(), "yes".into(), rt.clone()).await,
            Err(denied)
        );
        assert_eq!(
            driver
                .delete_native_session(spec(), "yes".into(), rt.clone())
                .await,
            Err(denied)
        );
        assert_eq!(
            driver
                .preview_external_session(spec(), "yes".into(), rt.clone())
                .await,
            Err(denied)
        );
        assert!(driver.capabilities().supports_external_sessions);
        assert!(!driver.capabilities().supports_external_preview);
    }
    assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
    driver
        .list_external_sessions(spec(), None, rt)
        .await
        .unwrap();
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn negotiated_fork_calls_only_the_supported_target() {
    let (registry, fixture) = setup(Some(
        Declarations::default().with(Capability::ForkLatest, D::Negotiated),
    ));
    let backend = registry.backend_for("fixture").unwrap();
    let rt = runtime(&fixture);
    for _ in 0..2 {
        assert_eq!(
            backend.fork_thread(spec(), "no".into(), rt.clone()).await,
            Err(DriverError::CapabilityUnsupported)
        );
    }
    assert_eq!(
        backend
            .confirm_operation(&spec(), Some("yes"), Capability::ForkLatest)
            .await
            .unwrap(),
        Some(true)
    );
    assert_eq!(
        backend.fork_thread(spec(), "yes".into(), rt).await.unwrap(),
        "forked"
    );
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 2);
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 1);
    assert_eq!(Handle.reported_health(), None);
    assert!(Handle.structured().is_some());
}

impl auriga_harness_api::StructuredSession for Handle {
    fn prompt_content<'a>(
        &'a self,
        blocks: &'a [auriga_harness_api::ContentBlock],
        _: &'a auriga_harness_api::TurnPromptOptions,
        output: mpsc::Sender<auriga_harness_api::ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async move {
            output
                .send(auriga_harness_api::ContentDelta {
                    item_key: "item".into(),
                    blocks: blocks.to_vec(),
                    merge_mode: auriga_harness_api::DeltaMergeMode::Append,
                })
                .await
                .map_err(|_| DriverError::InternalUnavailable)
        })
    }
}

#[tokio::test]
async fn same_name_scopes_structured_access_and_preserves_blocks() {
    use auriga_harness_api::{ContentBlock, TurnPromptOptions};
    for enabled in [true, false] {
        let (registry, _) = setup(Some(Declarations::default().with(
            Capability::StructuredContent,
            if enabled { D::Fixed } else { D::Unsupported },
        )));
        let opened = registry
            .open(spec(), HarnessInitialSessionConfig::default(), None)
            .await
            .unwrap();
        assert_eq!(opened.handle.structured().is_some(), enabled);
        assert_eq!(
            opened.handle.prompt("text", &["wrong-root".into()]).await,
            Err(DriverError::CapabilityUnsupported)
        );
        if let Some(api) = opened.handle.structured() {
            let blocks = [
                ContentBlock::Text("  line\n".into()),
                ContentBlock::Tool {
                    call_id: "id".into(),
                    raw_json: r#"{"n":9007199254740993}"#.into(),
                },
            ];
            let (tx, mut rx) = mpsc::channel(1);
            api.prompt_content(&blocks, &TurnPromptOptions::default(), tx)
                .await
                .unwrap();
            assert_eq!(rx.recv().await.unwrap().blocks, blocks);
        }
    }
}
#[test]
fn unsafe_keys_are_not_published() {
    for key in [
        "launch.args",
        "customArgs",
        "ENV",
        "system_prompt",
        "api-key",
        "user.password",
        "credential",
        "instructions",
    ] {
        assert!(!super::effective::safe_key(key));
    }
    assert!(super::effective::safe_key("review.detail"));
}

#[tokio::test]
async fn default_normalization_and_unknown_session_capability() {
    let (registry, fixture) = setup(Some(
        Declarations::default()
            .with(Capability::Models, D::Fixed)
            .with(Capability::StructuredContent, D::Negotiated),
    ));
    let backend = registry.backend_for("fixture").unwrap();
    let config = HarnessInitialSessionConfig {
        model: Some("driver-default".into()),
        ..Default::default()
    };
    for result in [
        registry.open_reported(spec(), config.clone(), None).await,
        backend
            .start_session_with_config(spec(), config, runtime(&fixture))
            .await,
    ] {
        let opened = result.unwrap().session;
        assert!(opened.handle.delivered_initial_config().unwrap().is_empty());
        assert!(opened.handle.structured().is_none());
        for _ in 0..2 {
            opened.handle.prompt("hello", &[]).await.unwrap();
        }
    }
    let reports = fixture.reports.lock().unwrap();
    assert_eq!(reports.len(), 2);
    assert!(reports.iter().all(HarnessInitialSessionConfig::is_empty));
}
#[tokio::test]
async fn denied_negotiated_model_does_not_reach_start() {
    let (registry, fixture) = setup(Some(
        Declarations::default().with(Capability::Models, D::Negotiated),
    ));
    let patch = HarnessInitialSessionConfig {
        model: Some("open/model".into()),
        ..Default::default()
    };
    for _ in 0..2 {
        assert!(matches!(
            registry.open_reported(spec(), patch.clone(), None).await,
            Err(DriverError::CapabilityUnsupported)
        ));
    }
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
    assert!(fixture.reports.lock().unwrap().is_empty());
}
#[tokio::test]
async fn target_denial_is_scoped_and_cross_directory_fork_confirms_once() {
    let (registry, fixture) = setup(Some(
        Declarations::default()
            .with(Capability::ForkLatest, D::Negotiated)
            .with(Capability::Delete, D::Fixed),
    ));
    let driver = registry.backend_for("fixture").unwrap();
    let source = HarnessLaunchSpec {
        workspace_path: "source".into(),
        ..spec()
    };
    assert_eq!(
        driver
            .confirm_operation(&source, Some("yes"), Capability::ForkLatest)
            .await
            .unwrap(),
        Some(true)
    );
    driver
        .fork_from_workspace(
            source.workspace_path,
            spec(),
            "yes".into(),
            runtime(&fixture),
        )
        .await
        .unwrap();
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
    for _ in 0..2 {
        assert_eq!(
            driver
                .delete_native_detailed(spec(), "reject".into(), runtime(&fixture))
                .await,
            Err(DriverError::CapabilityUnsupported)
        );
    }
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 2);
    assert_eq!(
        driver
            .delete_native_detailed(spec(), "archive".into(), runtime(&fixture))
            .await
            .unwrap(),
        NativeDeletion::Archived
    );
    assert_eq!(fixture.calls.load(Ordering::Relaxed), 3);
}

impl HarnessSessionHandle for UnknownHandle {
    fn structured(&self) -> Option<&dyn auriga_harness_api::StructuredSession> {
        Some(&Handle)
    }
    fn prompt(&self, _: &str, _: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
}
#[tokio::test]
async fn unknown_negotiated_entry_and_explicit_contradiction_are_not_callable() {
    for declaration in [D::Negotiated, D::Fixed] {
        let observations = Observations::default();
        let opening = observations.begin_open(&spec());
        let handle = super::session::BoundSession::bind(
            Arc::new(UnknownHandle),
            &mut HarnessCapabilities::default(),
            &Declarations::default()
                .with(Capability::StructuredContent, declaration)
                .with(Capability::Models, declaration),
            None,
            |_| declaration == D::Negotiated,
            |binding| observations.replace(&spec(), None, &opening, Some("yes"), binding),
        )
        .unwrap();
        assert!(handle.structured().is_none());
        assert_eq!(
            handle.observed_capability(Capability::Models),
            if declaration == D::Negotiated {
                O::Unknown
            } else {
                O::Unsupported
            }
        );
        let patch = HarnessInitialSessionConfig {
            model: Some("x".into()),
            ..Default::default()
        };
        assert_eq!(
            handle
                .set_session_config(&patch)
                .await
                .unwrap_err()
                .category,
            DriverError::CapabilityUnsupported
        );
    }
}

#[tokio::test]
async fn dbnd_001_dispatch_marker_distinguishes_empty_declarations_from_legacy() {
    for decl in [
        None,
        Some(Declarations::default()),
        Some(Declarations::default().with(Capability::Resume, D::Fixed)),
        Some(Declarations::default().with(Capability::Resume, D::Negotiated)),
    ] {
        let checked = decl.is_some();
        let empty = decl
            .as_ref()
            .is_some_and(|d| d.get(Capability::Resume) == D::Unsupported);
        let (registry, fixture) = setup(decl);
        let backend = registry.backend_for("fixture").unwrap();
        assert_eq!(backend.checks_session_inputs(), checked);
        assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
        let opened = backend
            .start_session(spec(), runtime(&fixture))
            .await
            .unwrap();
        assert_eq!(opened.handle.effective_capabilities().is_some(), checked);
        if empty {
            let patch = HarnessInitialSessionConfig {
                model: Some("apply".to_owned()),
                ..Default::default()
            };
            assert!(matches!(
                backend
                    .start_session_with_config(spec(), patch, runtime(&fixture))
                    .await,
                Err(DriverError::CapabilityUnsupported)
            ));
            assert!(matches!(
                backend
                    .resume_session(spec(), "yes".into(), runtime(&fixture))
                    .await,
                Err(DriverError::CapabilityUnsupported)
            ));
            assert_eq!(fixture.reports.lock().unwrap().len(), 1);
            assert_eq!(fixture.resumes.load(Ordering::Relaxed), 0);
        }
        assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
    }
}

mod denials;
mod receipts;
mod revision;
