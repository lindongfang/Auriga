//! DCR-001 至 003。通过实际注册表取得句柄，回执与调用记录各自独立。
use super::*;
use auriga_harness_api::{
    Capability as C, ContentBlock, ContentDelta, HarnessConnectionHealth, HarnessPermissionMode,
    ReviewTarget, SessionConfigApplyError as Failure, SessionOptionChoice, SessionOptionDescriptor,
    SessionOptionPatch as Patch, SessionOptionScope, StructuredSession, TurnPromptOptions,
};

pub(super) fn config(model: &str, mode: &str, options: &[(&str, &str)]) -> Patch {
    Patch {
        model: (!model.is_empty()).then(|| model.into()),
        permission_mode: (!mode.is_empty()).then(|| mode.into()),
        session_options: options.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
    }
}

fn declared() -> Declarations {
    [C::Models, C::PermissionModes, C::Options, C::Resume]
        .into_iter()
        .fold(Declarations::default(), |d, op| d.with(op, D::Fixed))
}

pub(super) fn caps() -> HarnessCapabilities {
    HarnessCapabilities {
        driver_track: DriverTrack::Native,
        default_model: Some("base".into()),
        default_permission_mode: Some("ask".into()),
        permission_modes: ["ask", "plan"]
            .map(|id| HarnessPermissionMode {
                id: id.into(),
                ..Default::default()
            })
            .to_vec(),
        option_descriptors: ["alpha", "beta", "once"]
            .map(|key| SessionOptionDescriptor {
                key: key.into(),
                label: key.into(),
                description: None,
                scope: if key == "once" {
                    SessionOptionScope::Turn
                } else {
                    SessionOptionScope::Session
                },
                choices: ["one", "two"]
                    .map(|value| SessionOptionChoice {
                        value: value.into(),
                        label: value.into(),
                        description: None,
                    })
                    .to_vec(),
                default_value: Some("one".into()),
            })
            .to_vec(),
        supports_native_resume: true,
        ..Default::default()
    }
}

#[derive(Default)]
struct Probe {
    reply: Mutex<Option<Failure>>,
    sent: Mutex<Vec<Patch>>,
    calls: Mutex<Vec<&'static str>>,
    health: Mutex<Option<HarnessConnectionHealth>>,
}

fn register(
    declarations: Option<Declarations>,
) -> (DriverPluginRegistry, Arc<Fixture>, Arc<Probe>) {
    register_with_caps(declarations, caps())
}

fn register_with_caps(
    declarations: Option<Declarations>,
    capabilities: HarnessCapabilities,
) -> (DriverPluginRegistry, Arc<Fixture>, Arc<Probe>) {
    let handle = Arc::new(Probe::default());
    let fixture = Arc::new(Fixture {
        declarations,
        session_caps: Some(capabilities),
        session_handle: Mutex::new(Some(handle.clone())),
        ..Default::default()
    });
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry
        .register_factory(Arc::new(Factory(fixture.clone())))
        .unwrap();
    (registry, fixture, handle)
}

impl HarnessSessionHandle for Probe {
    fn set_session_config<'a>(&'a self, patch: &'a Patch) -> BoxFuture<'a, Result<(), Failure>> {
        self.sent.lock().unwrap().push(patch.clone());
        let next = self.reply.lock().unwrap().take();
        Box::pin(async move { next.map_or(Ok(()), Err) })
    }
    fn effective_capabilities(&self) -> Option<HarnessCapabilities> {
        Some(caps())
    }
    fn observed_capability(&self, _: C) -> O {
        O::Supported
    }
    fn accepts_retained_model(&self) -> Option<bool> {
        None
    }
    fn delivered_initial_config(&self) -> Option<Patch> {
        Some(config("probe", "", &[]))
    }
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        false
    }
    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        true
    }
    fn connection_health(&self) -> HarnessConnectionHealth {
        HarnessConnectionHealth::Disconnected
    }
    fn reported_health(&self) -> Option<HarnessConnectionHealth> {
        *self.health.lock().unwrap()
    }
    fn structured(&self) -> Option<&dyn StructuredSession> {
        Some(self)
    }
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        assert!(text == TEXT && ids == ["file"], "plain prompt");
        self.calls.lock().unwrap().push("plain");
        Box::pin(async { Ok(()) })
    }
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        assert!(
            text == TEXT && ids == ["file"] && effort == Some("level"),
            "effort prompt"
        );
        self.calls.lock().unwrap().push("effort");
        Box::pin(async { Ok(()) })
    }
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        assert!(
            text == TEXT && ids == ["file"] && options == &turn_options(),
            "options prompt"
        );
        self.calls.lock().unwrap().push("options");
        Box::pin(async { Ok(()) })
    }
    fn steer<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        turn: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        assert!(
            text == TEXT && ids == ["file"] && turn == "t",
            "steer arguments"
        );
        self.calls.lock().unwrap().push("steer");
        Box::pin(async { Ok("t".into()) })
    }
    fn revert_thread<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), DriverError>> {
        assert!(id == "t", "revert target");
        self.calls.lock().unwrap().push("revert");
        Box::pin(async { Ok(()) })
    }
    fn start_review(&self, target: ReviewTarget) -> BoxFuture<'_, Result<String, DriverError>> {
        assert!(target == ReviewTarget::UncommittedChanges, "review target");
        self.calls.lock().unwrap().push("review");
        Box::pin(async { Ok("reviewed".into()) })
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.calls.lock().unwrap().push("cancel");
        Box::pin(async { Ok(()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.calls.lock().unwrap().push("shutdown");
        Box::pin(async { Ok(()) })
    }
}

const TEXT: &str = "  多字节\n";
fn turn_options() -> TurnPromptOptions {
    TurnPromptOptions {
        effort: Some("level".into()),
        turn_options: [("once".into(), "one".into())].into(),
    }
}

fn blocks() -> [ContentBlock; 4] {
    [
        ContentBlock::Text(TEXT.into()),
        ContentBlock::Attachment {
            blob_id: "file".into(),
        },
        ContentBlock::Tool {
            call_id: "tool".into(),
            raw_json: r#"{ "n":9007199254740993 }"#.into(),
        },
        ContentBlock::Extension {
            name: "future".into(),
            raw_json: r#"{ "v":"\u0061" }"#.into(),
        },
    ]
}

impl StructuredSession for Probe {
    fn prompt_content<'a>(
        &'a self,
        input: &'a [ContentBlock],
        options: &'a TurnPromptOptions,
        _: mpsc::Sender<ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        assert!(
            input == blocks() && options == &turn_options(),
            "content arguments"
        );
        self.calls.lock().unwrap().push("content");
        Box::pin(async { Ok(()) })
    }
}

async fn opened(
    registry: &DriverPluginRegistry,
    fixture: &Arc<Fixture>,
    resume: bool,
) -> Arc<dyn HarnessSessionHandle> {
    if resume {
        registry
            .backend_for("fixture")
            .unwrap()
            .resume_session(spec(), "yes".into(), runtime(fixture))
            .await
            .unwrap()
            .handle
    } else {
        registry
            .open_reported(spec(), Patch::default(), None)
            .await
            .unwrap()
            .session
            .handle
    }
}

async fn verify_receipts(declarations: Option<Declarations>, resume: bool) {
    let (registry, fixture, probe) = register(declarations);
    let handle = opened(&registry, &fixture, resume).await;
    let before = handle.effective_capabilities();
    let all = config("model", "plan", &[("alpha", "one"), ("beta", "two")]);
    let mut cases = Vec::new();
    for mask in 0..16 {
        let mut subset = all.clone();
        if mask & 1 == 0 {
            subset.model = None;
        }
        if mask & 2 == 0 {
            subset.permission_mode = None;
        }
        if mask & 4 == 0 {
            subset.session_options.remove("alpha");
        }
        if mask & 8 == 0 {
            subset.session_options.remove("beta");
        }
        cases.push((all.clone(), subset, true));
    }
    let model = config("model", "", &[]);
    let mode = config("", "plan", &[]);
    cases.extend([
        (Patch::default(), Patch::default(), true),
        (Patch::default(), model.clone(), false),
        (model.clone(), mode.clone(), false),
        (mode, config("base", "", &[]), false),
        (model, config("model", "", &[("alpha", "one")]), false),
    ]);
    for invalid in [
        config("Model", "", &[]),
        config("model ", "", &[]),
        config("", "ask", &[]),
        config("", "plan ", &[]),
        config("", "", &[("extra", "one")]),
        config("", "", &[("alpha", "two"), ("beta", "one")]),
        config("", "", &[("alpha", "one ")]),
        config("", "", &[("Beta", "two")]),
        config("model", "plan", &[("alpha", "one"), ("beta", "TWO")]),
    ] {
        cases.push((all.clone(), invalid, false));
    }
    let mut failures = 0;
    for (sent, reported, valid) in &cases {
        for category in [
            DriverError::InvalidRequest,
            DriverError::CapabilityUnsupported,
        ] {
            let error = Failure::with_applied_patch(category, reported.clone());
            *probe.reply.lock().unwrap() = Some(error.clone());
            let result = handle.set_session_config(sent).await;
            let expected = if *valid {
                error
            } else {
                Failure::new(DriverError::InternalUnavailable)
            };
            if result != Err(expected) {
                failures += 1;
            }
            assert!(
                probe.sent.lock().unwrap().last() == Some(sent),
                "actual patch changed"
            );
            assert!(
                handle.effective_capabilities() == before,
                "capability changed"
            );
        }
    }
    handle.set_session_config(&all).await.unwrap();
    let calls = probe.sent.lock().unwrap().len();
    assert_eq!(calls, cases.len() * 2 + 1);
    assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.reports.lock().unwrap().len(), 1);
    assert_eq!(fixture.resumes.load(Ordering::Relaxed), usize::from(resume));
    handle.shutdown().await.unwrap();
    eprintln!("DCR-001 calls={calls} mismatches={failures}");
    assert_eq!(failures, 0, "untrusted configuration receipt");
}

#[tokio::test]
async fn dcr_001_declared_start() {
    verify_receipts(Some(declared()), false).await;
}
#[tokio::test]
async fn dcr_001_declared_resume() {
    verify_receipts(Some(declared()), true).await;
}
#[tokio::test]
async fn dcr_001_legacy_start() {
    verify_receipts(None, false).await;
}
#[tokio::test]
async fn dcr_001_legacy_resume() {
    verify_receipts(None, true).await;
}

// 首项既决定合法性，也决定是否为初始默认值。保留 beta 防止误删整个补丁。
#[tokio::test]
async fn dbnd_004_initial_defaults_follow_the_first_validated_descriptor() {
    for second_scope in [SessionOptionScope::Session, SessionOptionScope::Turn] {
        for (first, second) in [(Some("one"), "two"), (None, "two"), (Some("one"), "one")] {
            let mut capabilities = caps();
            let mut later = capabilities.option_descriptors[0].clone();
            later.scope = second_scope;
            later.default_value = Some(second.into());
            capabilities.option_descriptors[0].default_value = first.map(str::to_owned);
            capabilities.option_descriptors.push(later);
            for declared_driver in [true, false] {
                for value in ["two", "one"] {
                    for model in ["custom", "defer"] {
                        let (registry, fixture, probe) = register_with_caps(
                            declared_driver.then(declared),
                            capabilities.clone(),
                        );
                        let supplied = config(model, "", &[("alpha", value), ("beta", "two")]);
                        let mut expected = supplied.clone();
                        if declared_driver && first == Some(value) {
                            expected.session_options.remove("alpha");
                        }
                        let result = registry
                            .open_reported(spec(), supplied, None)
                            .await
                            .unwrap();
                        let handle = result.session.handle;
                        assert_eq!(result.initial_config_applied, model != "defer");
                        assert!(
                            fixture.reports.lock().unwrap().as_slice()
                                == std::slice::from_ref(&expected),
                            "initial options, first={first:?}, second={second}, value={value}"
                        );
                        if declared_driver {
                            assert!(
                                handle.delivered_initial_config() == Some(expected.clone()),
                                "reported creation scope"
                            );
                        }
                        if !result.initial_config_applied {
                            handle.set_session_config(&expected).await.unwrap();
                        }
                        let update = (!result.initial_config_applied).then_some(expected);
                        assert!(
                            probe.sent.lock().unwrap().as_slice() == update.as_slice(),
                            "deferred options"
                        );
                        // 用户主动重置不走创建时的剥离。
                        let reset = config("", "", &[("alpha", "one")]);
                        handle.set_session_config(&reset).await.unwrap();
                        assert!(
                            probe.sent.lock().unwrap().last() == Some(&reset),
                            "explicit reset"
                        );
                        handle.shutdown().await.unwrap();
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_004_later_valid_option_cannot_override_first_rejection() {
    for wrong_scope in [true, false] {
        let mut capabilities = caps();
        let duplicate = capabilities.option_descriptors[0].clone();
        capabilities.option_descriptors.push(duplicate);
        let first = &mut capabilities.option_descriptors[0];
        if wrong_scope {
            first.scope = SessionOptionScope::Turn;
        } else {
            first.choices.truncate(1);
        }
        let (registry, fixture, probe) = register_with_caps(Some(declared()), capabilities);
        let supplied = config("", "", &[("alpha", "two"), ("beta", "two")]);
        assert_eq!(
            registry.open_reported(spec(), supplied, None).await.err(),
            Some(DriverError::InvalidRequest)
        );
        assert!(fixture.reports.lock().unwrap().is_empty());
        assert!(probe.sent.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn dcr_002_declarations_and_initial_consumption() {
    let defaults = config("base", "ask", &[("alpha", "one")]);
    let explicit = config("custom", "plan", &[("alpha", "two")]);
    for decl in [None, Some(declared())] {
        let (registry, fixture, probe) = register(decl.clone());
        for nonempty in [&defaults, &explicit] {
            assert_eq!(
                registry.open(spec(), nonempty.clone(), None).await.err(),
                Some(DriverError::CapabilityUnsupported)
            );
        }
        assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
        let empty = registry.open(spec(), Patch::default(), None).await.unwrap();
        empty.handle.shutdown().await.unwrap();
        for cfg in [
            defaults.clone(),
            explicit.clone(),
            config("defer", "plan", &[]),
        ] {
            let result = registry
                .open_reported(spec(), cfg.clone(), None)
                .await
                .unwrap();
            let delivered = if decl.is_some() && cfg == defaults {
                Patch::default()
            } else {
                cfg.clone()
            };
            assert!(
                fixture.reports.lock().unwrap().last() == Some(&delivered),
                "creation arguments"
            );
            assert_eq!(
                result.initial_config_applied,
                cfg.model.as_deref() != Some("defer")
            );
            if decl.is_some() {
                assert!(
                    result.session.handle.delivered_initial_config() == Some(delivered.clone()),
                    "delivered range"
                );
            }
            if !result.initial_config_applied {
                result
                    .session
                    .handle
                    .set_session_config(&delivered)
                    .await
                    .unwrap();
            }
            result.session.handle.shutdown().await.unwrap();
        }
        assert_eq!(
            registry
                .open_reported(spec(), config("fail", "", &[]), None)
                .await
                .err(),
            Some(DriverError::InvalidRequest)
        );
        assert_eq!(fixture.reports.lock().unwrap().len(), 5);
        assert!(
            probe.sent.lock().unwrap().as_slice() == [config("defer", "plan", &[])],
            "only deferred fields"
        );
    }
}

#[tokio::test]
async fn dcr_002_empty_declarations_and_invalid_options_never_reach_driver() {
    let (registry, fixture, probe) = register(Some(Declarations::default()));
    let backend = registry.backend_for("fixture").unwrap();
    for cfg in [
        config("x", "", &[]),
        config("", "plan", &[]),
        config("", "", &[("alpha", "two")]),
    ] {
        assert_eq!(
            registry.open_reported(spec(), cfg, None).await.err(),
            Some(DriverError::CapabilityUnsupported)
        );
    }
    assert_eq!(
        backend
            .resume_session(spec(), "yes".into(), runtime(&fixture))
            .await
            .err(),
        Some(DriverError::CapabilityUnsupported)
    );
    assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
    let handle = opened(&registry, &fixture, false).await;
    for cfg in [
        config("x", "", &[]),
        config("", "plan", &[]),
        config("", "", &[("alpha", "two")]),
    ] {
        assert!(handle.set_session_config(&cfg).await.is_err());
    }
    assert!(probe.sent.lock().unwrap().is_empty());
    handle.shutdown().await.unwrap();

    let (registry, fixture, probe) = register(Some(declared()));
    let handle = opened(&registry, &fixture, false).await;
    for (key, value, category) in [
        ("once", "two", DriverError::InvalidRequest),
        ("missing", "two", DriverError::CapabilityUnsupported),
        ("alpha", "three", DriverError::InvalidRequest),
    ] {
        let p = config("", "", &[(key, value)]);
        assert_eq!(
            registry.open_reported(spec(), p.clone(), None).await.err(),
            Some(category)
        );
        assert_eq!(
            handle.set_session_config(&p).await,
            Err(Failure::new(category))
        );
    }
    assert_eq!(fixture.reports.lock().unwrap().len(), 1);
    assert!(probe.sent.lock().unwrap().is_empty());
    handle.shutdown().await.unwrap();
}

#[derive(Clone, Default)]
struct StartOnly(Arc<AtomicUsize>);

impl DriverFactory for StartOnly {
    fn descriptor(&self) -> DriverDescriptor {
        Factory(Arc::default()).descriptor()
    }
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError> {
        Ok(Arc::new(self.clone()))
    }
}
impl Driver for StartOnly {
    fn capabilities(&self) -> HarnessCapabilities {
        caps()
    }
    fn start(
        &self,
        _: HarnessLaunchSpec,
        cfg: Patch,
        _: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        assert!(cfg.is_empty());
        Box::pin(async {
            Ok(OpenedHarnessSession {
                native_session_id: None,
                handle: Arc::new(Handle),
                events: mpsc::channel(1).1,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::default(),
            })
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[tokio::test]
async fn dcr_002_start_only_driver_never_guesses_consumption() {
    let driver = StartOnly::default();
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry.register_factory(Arc::new(driver.clone())).unwrap();
    let result = registry
        .open_reported(spec(), config("x", "", &[]), None)
        .await;
    assert_eq!(result.err(), Some(DriverError::CapabilityUnsupported));
    assert_eq!(driver.0.load(Ordering::Relaxed), 0);
    let opened = registry
        .open_reported(spec(), Patch::default(), None)
        .await
        .unwrap();
    assert!(opened.initial_config_applied);
    assert_eq!(driver.0.load(Ordering::Relaxed), 1);
    opened.session.handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn dcr_003_legacy_methods_are_transparent_and_isolated() {
    for resume in [false, true] {
        let (registry, fixture, first) = register(None);
        let h = opened(&registry, &fixture, resume).await;
        let second = Arc::new(Probe::default());
        *fixture.session_handle.lock().unwrap() = Some(second.clone());
        let mut other = spec();
        other.root_session_id = Some("other".into());
        let sibling = registry
            .open(other, Patch::default(), None)
            .await
            .unwrap()
            .handle;
        assert!(
            h.effective_capabilities() == Some(caps()),
            "effective capabilities"
        );
        assert_eq!(h.observed_capability(C::Models), O::Supported);
        assert_eq!(h.accepts_retained_model(), None);
        assert!(
            h.delivered_initial_config() == Some(config("probe", "", &[])),
            "initial delivery"
        );
        assert!(!h.requires_initial_config_reapply_on_resume());
        assert!(h.requires_runtime_config_reapply_on_resume());
        assert_eq!(h.connection_health(), HarnessConnectionHealth::Disconnected);
        assert_eq!(h.reported_health(), None);
        let disconnected = Some(HarnessConnectionHealth::Disconnected);
        *first.health.lock().unwrap() = disconnected;
        assert_eq!(h.reported_health(), disconnected);
        assert_eq!(sibling.reported_health(), None);
        *first.health.lock().unwrap() = None;
        assert_eq!(h.reported_health(), None);
        let ids = ["file".into()];
        h.prompt(TEXT, &ids).await.unwrap();
        h.prompt_with_effort(TEXT, &ids, Some("level"))
            .await
            .unwrap();
        h.prompt_with_options(TEXT, &ids, &turn_options())
            .await
            .unwrap();
        h.structured()
            .unwrap()
            .prompt_content(&blocks(), &turn_options(), mpsc::channel(1).0)
            .await
            .unwrap();
        assert!(
            h.steer(TEXT, &ids, "t").await.unwrap() == "t",
            "steer result"
        );
        h.revert_thread("t").await.unwrap();
        assert!(
            h.start_review(ReviewTarget::UncommittedChanges)
                .await
                .unwrap()
                == "reviewed",
            "review result"
        );
        *first.reply.lock().unwrap() = Some(Failure::with_applied_patch(
            DriverError::InvalidRequest,
            config("x", "plan", &[]),
        ));
        assert_eq!(
            h.set_session_config(&config("x", "", &[])).await,
            Err(Failure::new(DriverError::InternalUnavailable))
        );
        h.cancel().await.unwrap();
        h.shutdown().await.unwrap();
        sibling.prompt(TEXT, &ids).await.unwrap();
        sibling.shutdown().await.unwrap();
        assert_eq!(
            *first.calls.lock().unwrap(),
            [
                "plain", "effort", "options", "content", "steer", "revert", "review", "cancel",
                "shutdown"
            ]
        );
        assert_eq!(*second.calls.lock().unwrap(), ["plain", "shutdown"]);
        assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn dcr_003_invalidation_closes_stale_opens_once() {
    for decl in [None, Some(declared())] {
        for resume in [false, true] {
            let (registry, fixture, old) = register(decl.clone());
            fixture.anonymous.store(true, Ordering::Relaxed);
            let backend = registry.backend_for("fixture").unwrap();
            let late = async {
                if resume {
                    backend
                        .resume_session(spec(), "yes".into(), runtime(&fixture))
                        .await
                } else {
                    registry.open(spec(), Patch::default(), None).await
                }
            };
            let (result, ()) = tokio::join!(biased; late, async {
                assert_eq!(fixture.reports.lock().unwrap().len(), 1);
                backend.bump_harness_generation("fixture");
            });
            assert_eq!(result.err(), Some(DriverError::InternalUnavailable));
            assert_eq!(*old.calls.lock().unwrap(), ["shutdown"]);
            let next = Arc::new(Probe::default());
            *fixture.session_handle.lock().unwrap() = Some(next.clone());
            fixture.anonymous.store(false, Ordering::Relaxed);
            let current = opened(&registry, &fixture, resume).await;
            assert!(
                current
                    .effective_capabilities()
                    .unwrap()
                    .supports_native_resume
            );
            current.shutdown().await.unwrap();
            assert_eq!(*next.calls.lock().unwrap(), ["shutdown"]);
        }
    }
}
