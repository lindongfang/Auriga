//! 经注册表派发，逐次核对底层调用，确保本地拒绝没有触达驱动。
use super::{receipts::config, *};
use auriga_harness_api::{
    Capability as C, ContentBlock, ContentDelta, DeltaMergeMode,
    SessionConfigApplyError as Failure, SessionOptionPatch as Patch, SessionOptionScope as Scope,
    StructuredSession, TurnPromptOptions,
};
use std::sync::atomic::AtomicBool;

const NO: DriverError = DriverError::CapabilityUnsupported;
const BAD: DriverError = DriverError::InvalidRequest;

#[derive(Default)]
struct Meter {
    model: Mutex<O>,
    reads: AtomicUsize,
    no_content: AtomicBool,
    calls: Mutex<Vec<&'static str>>,
    next: Mutex<Option<Failure>>,
    pause: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

impl Meter {
    fn fail(&self, error: DriverError) {
        *self.next.lock().unwrap() = Some(Failure::new(error));
    }
    fn take(&self, name: &'static str) -> Result<(), Failure> {
        self.calls.lock().unwrap().push(name);
        self.next.lock().unwrap().take().map_or(Ok(()), Err)
    }
    fn expect(&self, names: &[&str]) {
        assert_eq!(std::mem::take(&mut *self.calls.lock().unwrap()), names);
    }
    fn send(&self, name: &'static str) -> BoxFuture<'_, Result<(), DriverError>> {
        let result = self.take(name).map_err(|e| e.category);
        let release = self.pause.lock().unwrap().take();
        Box::pin(async move {
            if let Some(release) = release {
                release.await.unwrap();
            }
            result
        })
    }
}

impl HarnessSessionHandle for Meter {
    fn observed_capability(&self, op: C) -> O {
        if op == C::Models {
            self.reads.fetch_add(1, Ordering::Relaxed);
            *self.model.lock().unwrap()
        } else {
            O::Supported
        }
    }
    fn structured(&self) -> Option<&dyn StructuredSession> {
        (!self.no_content.load(Ordering::Relaxed)).then_some(self)
    }
    fn prompt(&self, _: &str, _: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        self.send("plain")
    }
    fn prompt_with_effort<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        self.send("effort")
    }
    fn prompt_with_options<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        _: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        self.send("turn")
    }
    fn set_session_config<'a>(&'a self, _: &'a Patch) -> BoxFuture<'a, Result<(), Failure>> {
        let result = self.take("config");
        Box::pin(async move { result })
    }
    fn steer<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        turn: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        Box::pin(async move { self.send("steer").await.map(|()| turn.to_owned()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.send("shutdown")
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.send("cancel")
    }
}

impl StructuredSession for Meter {
    fn prompt_content<'a>(
        &'a self,
        blocks: &'a [ContentBlock],
        _: &'a TurnPromptOptions,
        tx: mpsc::Sender<ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async move {
            self.send("content").await?;
            tx.send(ContentDelta {
                item_key: "out".into(),
                blocks: blocks.to_vec(),
                merge_mode: DeltaMergeMode::Replace,
            })
            .await
            .unwrap();
            Ok(())
        })
    }
}

fn sample() -> HarnessCapabilities {
    let mut caps = receipts::caps();
    caps.supports_steer = true;
    caps.supports_effort = true;
    caps.supported_efforts = vec!["low".into(), "high".into()];
    caps.supports_image_attachments = true;
    caps.models = vec!["base".into()];
    let mut other = caps.option_descriptors[2].clone();
    other.key = "other".into();
    caps.option_descriptors.push(other);
    caps
}

fn rig(caps: HarnessCapabilities, model: D) -> (DriverPluginRegistry, Arc<Fixture>, Arc<Meter>) {
    let meter = Arc::new(Meter::default());
    let decl = [
        C::PermissionModes,
        C::Effort,
        C::Images,
        C::StructuredContent,
        C::Options,
        C::Steer,
        C::Resume,
    ]
    .into_iter()
    .fold(Declarations::default().with(C::Models, model), |d, c| {
        d.with(c, D::Fixed)
    });
    let fixture = Arc::new(Fixture {
        declarations: Some(decl),
        session_caps: Some(caps),
        initial_model: Some("observed".into()),
        session_handle: Mutex::new(Some(meter.clone())),
        ..Default::default()
    });
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry
        .register_factory(Arc::new(Factory(fixture.clone())))
        .unwrap();
    (registry, fixture, meter)
}

async fn open(
    registry: &DriverPluginRegistry,
    fixture: &Arc<Fixture>,
    resume: bool,
) -> OpenedHarnessSession {
    if resume {
        registry
            .backend_for("fixture")
            .unwrap()
            .resume_session(spec(), "yes".into(), runtime(fixture))
            .await
            .unwrap()
    } else {
        registry
            .open_reported(spec(), Patch::default(), None)
            .await
            .unwrap()
            .session
    }
}

fn turn(key: &str, value: &str) -> TurnPromptOptions {
    TurnPromptOptions {
        effort: None,
        turn_options: [(key.into(), value.into())].into(),
    }
}

#[tokio::test]
async fn dbnd_002_effort_and_images_across_text_and_structured_calls() {
    for resume in [false, true] {
        for op in [C::Effort, C::Images] {
            let (registry, fixture, meter) = rig(sample(), D::Fixed);
            let handle = open(&registry, &fixture, resume).await.handle;
            let ids = ["file".into()];
            let mut options = TurnPromptOptions::default();
            let mut blocks = vec![ContentBlock::Text("text".into())];
            let mut files = &ids[..];
            let name = if op == C::Images {
                blocks.push(ContentBlock::Attachment {
                    blob_id: "file".into(),
                });
                "plain"
            } else {
                options.effort = Some("high".into());
                files = &[];
                "effort"
            };
            let effort = options.effort.as_deref();
            assert_eq!(
                handle.prompt_with_effort("t", &[], Some("  ")).await,
                Err(BAD)
            );
            assert_eq!(
                handle.prompt_with_effort("t", &[], Some("bad")).await,
                Err(BAD)
            );
            meter.fail(NO);
            let result = if resume {
                handle.prompt_with_options("t", files, &options).await
            } else if op == C::Images {
                handle.prompt("t", files).await
            } else {
                handle.prompt_with_effort("t", files, Some("low")).await
            };
            assert_eq!(result, Err(NO));
            meter.expect(&[if resume { "turn" } else { name }]);
            assert_eq!(handle.prompt_with_effort("t", files, effort).await, Err(NO));
            assert_eq!(
                handle.prompt_with_options("t", files, &options).await,
                Err(NO)
            );
            assert_eq!(
                handle
                    .structured()
                    .unwrap()
                    .prompt_content(&blocks, &options, mpsc::channel(1).0)
                    .await,
                Err(NO)
            );
            if op == C::Images {
                assert_eq!(handle.prompt("t", &["second".into()]).await, Err(NO));
                assert_eq!(handle.steer("t", files, "id").await, Err(NO));
                handle
                    .prompt_with_effort("t", &[], Some("high"))
                    .await
                    .unwrap();
                meter.expect(&["effort"]);
            } else {
                handle.prompt("t", &ids).await.unwrap();
                meter.expect(&["plain"]);
            }
            let c = handle.effective_capabilities().unwrap();
            assert_eq!(c.supports_effort, op != C::Effort);
            assert_eq!(c.supported_efforts.is_empty(), op == C::Effort);
            assert_eq!(c.supports_image_attachments, op != C::Images);
            assert!(c.supports_steer);
            let b = registry.backend_for("fixture").unwrap();
            assert_eq!(b.capabilities_for_binding(&spec(), Some("yes")), Some(c));
            assert_eq!(
                b.capabilities().supported_efforts,
                sample().supported_efforts
            );
            handle.prompt("plain", &[]).await.unwrap();
            meter.expect(&["plain"]);
            assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
        }
    }
}

#[tokio::test]
async fn dbnd_003_observation_alone_detects_a_missing_structured_entry() {
    let (registry, fixture, meter) = rig(sample(), D::Fixed);
    let handle = open(&registry, &fixture, false).await.handle;
    assert_eq!(
        handle.observed_capability(C::StructuredContent),
        O::Supported
    );
    meter.no_content.store(true, Ordering::Relaxed);
    assert_eq!(
        handle.observed_capability(C::StructuredContent),
        O::Unsupported
    );
    meter.no_content.store(false, Ordering::Relaxed);
    assert!(handle.structured().is_none());
    meter.expect(&[]);
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn dbnd_003_borrowed_content_cannot_bypass_denial_or_disappearance() {
    let blocks = [
        ContentBlock::Text("  原文\n".into()),
        ContentBlock::Extension {
            name: "ext".into(),
            raw_json: r#"{"n":9007199254740993}"#.into(),
        },
    ];
    for missing in [false, true] {
        let (registry, fixture, meter) = rig(sample(), D::Fixed);
        let handle = open(&registry, &fixture, false).await.handle;
        let view = handle.structured().unwrap();
        let options = TurnPromptOptions::default();
        let (tx, mut rx) = mpsc::channel(2);
        view.prompt_content(&blocks, &options, tx.clone())
            .await
            .unwrap();
        assert_eq!(rx.recv().await.unwrap().blocks, blocks);
        meter.expect(&["content"]);
        if missing {
            meter.no_content.store(true, Ordering::Relaxed);
        } else {
            meter.fail(NO);
        }
        assert_eq!(
            view.prompt_content(&blocks, &options, tx.clone()).await,
            Err(NO)
        );
        meter.no_content.store(false, Ordering::Relaxed);
        assert_eq!(view.prompt_content(&blocks, &options, tx).await, Err(NO));
        assert!(handle.structured().is_none());
        assert_eq!(
            handle.observed_capability(C::StructuredContent),
            O::Unsupported
        );
        handle.prompt("t", &[]).await.unwrap();
        if missing {
            meter.expect(&["plain"]);
        } else {
            meter.expect(&["content", "plain"]);
        }
    }
}

#[tokio::test]
async fn dbnd_004_open_and_resume_use_one_model_observation() {
    for resume in [false, true] {
        for state in [O::Unsupported, O::Unknown, O::Supported] {
            let mut caps = sample();
            if state == O::Supported {
                caps.models.clear();
                caps.default_model = None;
            }
            let (registry, fixture, meter) = rig(caps, D::Negotiated);
            *meter.model.lock().unwrap() = state;
            let o = open(&registry, &fixture, resume).await;
            let b = registry.backend_for("fixture").unwrap();
            let catalog = b.capabilities();
            assert_eq!(o.initial_model.as_deref(), Some("observed"));
            let handle = o.handle;
            assert_eq!(handle.observed_capability(C::Models), state);
            if state != O::Unknown {
                assert_eq!(
                    b.confirm_operation(&spec(), Some("yes"), C::Models)
                        .await
                        .unwrap(),
                    Some(state == O::Supported)
                );
            }
            assert_eq!(
                handle.accepts_retained_model(),
                (state != O::Unknown).then_some(state == O::Supported)
            );
            for c in [
                o.session_capabilities,
                handle.effective_capabilities(),
                b.capabilities_for_binding(&spec(), Some("yes")),
            ] {
                let c = c.unwrap();
                if state == O::Unsupported {
                    assert!(c.models.is_empty() && c.default_model.is_none());
                }
            }
            let result = handle.set_session_config(&config("custom", "", &[])).await;
            if state == O::Supported {
                result.unwrap();
                meter.expect(&["config"]);
            } else {
                assert_eq!(result, Err(Failure::new(NO)));
                meter.expect(&[]);
            }
            assert_eq!(meter.reads.load(Ordering::Relaxed), 1);
            *meter.model.lock().unwrap() = O::Supported;
            let mut other = spec();
            other.root_session_id = Some("sibling".into());
            let next = registry.open(other, Patch::default(), None).await.unwrap();
            next.handle
                .set_session_config(&config("custom", "", &[]))
                .await
                .unwrap();
            assert_eq!(handle.observed_capability(C::Models), state);
            assert_eq!(meter.reads.load(Ordering::Relaxed), 2);
            assert_eq!(b.capabilities(), catalog);
            assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
        }
    }
}

#[tokio::test]
async fn dbnd_004_scoped_options_keep_original_first_match() {
    for scope in [Scope::Session, Scope::Turn] {
        let mut caps = sample();
        let mut first = caps.option_descriptors[0].clone();
        first.key = "shared".into();
        first.scope = scope;
        let mut second = first.clone();
        second.scope = if scope == Scope::Turn {
            Scope::Session
        } else {
            Scope::Turn
        };
        caps.option_descriptors.extend([first, second.clone()]);
        let (registry, fixture, meter) = rig(caps.clone(), D::Fixed);
        let handle = open(&registry, &fixture, false).await.handle;
        meter.fail(NO);
        for val in ["two", "one", "two"] {
            let (session, prompt) = if scope == Scope::Session {
                (NO, BAD)
            } else {
                (BAD, NO)
            };
            assert_eq!(
                handle
                    .set_session_config(&config("", "", &[("shared", val)]))
                    .await,
                Err(Failure::new(session))
            );
            assert_eq!(
                handle
                    .prompt_with_options("t", &[], &turn("shared", val))
                    .await,
                Err(prompt)
            );
        }
        meter.expect(&[if scope == Scope::Session {
            "config"
        } else {
            "turn"
        }]);
        let b = registry.backend_for("fixture").unwrap();
        assert_eq!(b.capabilities(), caps);
        let mut expected = caps;
        expected
            .option_descriptors
            .retain(|d| d.key != "shared" || d.scope != scope);
        assert_eq!(handle.effective_capabilities(), Some(expected.clone()));
        assert_eq!(
            b.capabilities_for_binding(&spec(), Some("yes")),
            Some(expected)
        );
        assert_ne!(handle.observed_capability(C::Options), O::Unsupported);
        handle
            .set_session_config(&config("", "", &[("beta", "two")]))
            .await
            .unwrap();
        handle
            .prompt_with_options("t", &[], &turn("other", "two"))
            .await
            .unwrap();
        meter.expect(&["config", "turn"]);
    }
}

#[tokio::test]
async fn dbnd_004_option_limits_and_unsafe_keys_do_not_narrow_the_binding() {
    for scope in [Scope::Session, Scope::Turn] {
        let mut caps = sample();
        let mut option = caps.option_descriptors[0].clone();
        option.scope = scope;
        option.choices.clear();
        option.default_value = None;
        for index in 0..33 {
            option.key = format!("key{index}");
            caps.option_descriptors.push(option.clone());
        }
        let (registry, fixture, meter) = rig(caps.clone(), D::Fixed);
        let handle = open(&registry, &fixture, false).await.handle;
        let send = async |options| {
            if scope == Scope::Session {
                handle
                    .set_session_config(&Patch {
                        session_options: options,
                        ..Default::default()
                    })
                    .await
                    .map_err(|e| e.category)
            } else {
                handle
                    .prompt_with_options(
                        "sample",
                        &[],
                        &TurnPromptOptions {
                            turn_options: options,
                            ..Default::default()
                        },
                    )
                    .await
            }
        };
        let mut many = (0..33)
            .map(|n| (format!("key{n}"), "x".into()))
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(send(many.clone()).await, Err(BAD));
        for key in [
            "model",
            "permissionMode",
            "launch.args",
            "bad key",
            "unknown",
        ] {
            assert_eq!(send([(key.into(), "x".into())].into()).await, Err(NO));
        }
        for value in [" ".into(), "a\nb".into(), "x".repeat(513), "模".repeat(171)] {
            assert_eq!(send([("key0".into(), value)].into()).await, Err(BAD));
        }
        meter.expect(&[]);
        assert_eq!(handle.effective_capabilities(), Some(caps));
        many.remove("key32");
        many.insert("key0".into(), "x".repeat(512));
        send(many).await.unwrap();
        meter.expect(&[if scope == Scope::Session {
            "config"
        } else {
            "turn"
        }]);
    }
}

#[tokio::test]
async fn dbnd_004_invalid_model_never_becomes_a_native_refusal() {
    let (registry, fixture, meter) = rig(sample(), D::Fixed);
    let handle = open(&registry, &fixture, false).await.handle;
    meter.fail(NO);
    for value in [
        String::new(),
        "  ".into(),
        "a\nb".into(),
        "x".repeat(257),
        "模".repeat(171),
    ] {
        let patch = Patch {
            model: Some(value),
            ..Default::default()
        };
        assert_eq!(
            handle.set_session_config(&patch).await,
            Err(Failure::new(BAD))
        );
        assert_eq!(handle.effective_capabilities(), Some(sample()));
    }
    meter.expect(&[]);
    let valid = config(&"x".repeat(256), "", &[]);
    assert_eq!(
        handle.set_session_config(&valid).await,
        Err(Failure::new(NO))
    );
    meter.expect(&["config"]);
    assert_eq!(handle.accepts_retained_model(), Some(false));
}

#[tokio::test]
async fn dbnd_004_only_empty_valid_single_field_refusal_narrows_target() {
    for op in [C::Models, C::PermissionModes] {
        let (registry, fixture, meter) = rig(sample(), D::Fixed);
        let handle = open(&registry, &fixture, false).await.handle;
        let b = registry.backend_for("fixture").unwrap();
        let (one, two) = if op == C::Models {
            (config("x", "", &[]), config("y", "", &[]))
        } else {
            (config("", "plan", &[]), config("", "ask", &[]))
        };
        for error in [BAD, DriverError::InternalUnavailable] {
            meter.fail(error);
            assert_eq!(
                handle.set_session_config(&one).await,
                Err(Failure::new(error))
            );
        }
        *meter.next.lock().unwrap() = Some(Failure::with_applied_patch(NO, two.clone()));
        assert_eq!(
            handle.set_session_config(&one).await,
            Err(Failure::new(DriverError::InternalUnavailable))
        );
        let partial = Failure::with_applied_patch(NO, one.clone());
        *meter.next.lock().unwrap() = Some(partial.clone());
        assert_eq!(handle.set_session_config(&one).await, Err(partial));
        meter.fail(NO);
        assert_eq!(
            handle.set_session_config(&config("x", "ask", &[])).await,
            Err(Failure::new(NO))
        );
        assert_eq!(handle.effective_capabilities(), Some(sample()));
        meter.fail(NO);
        for patch in [&one, &two] {
            assert_eq!(
                handle.set_session_config(patch).await,
                Err(Failure::new(NO))
            );
        }
        meter.expect(&["config"; 6]);
        let mut expected = sample();
        if op == C::Models {
            expected.models.clear();
            expected.default_model = None;
            assert_eq!(handle.accepts_retained_model(), Some(false));
        } else {
            expected.permission_modes.clear();
            expected.default_permission_mode = None;
        }
        assert_eq!(handle.observed_capability(op), O::Unsupported);
        assert_eq!(handle.effective_capabilities(), Some(expected.clone()));
        assert_eq!(
            b.capabilities_for_binding(&spec(), Some("yes")),
            Some(expected)
        );
        assert_eq!(b.capabilities(), sample());
    }
}

#[tokio::test]
async fn dbnd_005_combined_refusal_does_not_poison_steer_or_inputs() {
    let (registry, fixture, meter) = rig(sample(), D::Fixed);
    let handle = open(&registry, &fixture, false).await.handle;
    let ids = ["blob".into()];
    meter.fail(NO);
    assert_eq!(handle.steer("text", &ids, "t").await, Err(NO));
    assert_eq!(handle.steer("text", &[], "t").await.unwrap(), "t");
    let opts = TurnPromptOptions {
        effort: Some("low".into()),
        ..Default::default()
    };
    meter.fail(NO);
    assert_eq!(handle.prompt_with_options("t", &ids, &opts).await, Err(NO));
    let mut pair = turn("once", "one");
    pair.turn_options.insert("other".into(), "two".into());
    meter.fail(NO);
    assert_eq!(handle.prompt_with_options("t", &[], &pair).await, Err(NO));
    meter.fail(NO);
    assert_eq!(handle.prompt("text", &[]).await, Err(NO));
    let view = handle.structured().unwrap();
    for (blocks, options) in [
        (vec![ContentBlock::Text("t".into())], opts),
        (vec![ContentBlock::Text("t".into())], turn("once", "one")),
        (
            vec![ContentBlock::Attachment {
                blob_id: "id".into(),
            }],
            TurnPromptOptions::default(),
        ),
    ] {
        meter.fail(NO);
        assert_eq!(
            view.prompt_content(&blocks, &options, mpsc::channel(1).0)
                .await,
            Err(NO)
        );
    }
    assert_eq!(handle.effective_capabilities(), Some(sample()));
    handle
        .prompt_with_effort("t", &[], Some("low"))
        .await
        .unwrap();
    handle.prompt("t", &ids).await.unwrap();
    handle
        .prompt_with_options("t", &[], &turn("once", "one"))
        .await
        .unwrap();
    let (tx, _rx) = mpsc::channel(1);
    view.prompt_content(&[], &TurnPromptOptions::default(), tx)
        .await
        .unwrap();
    meter.expect(&[
        "steer", "steer", "turn", "turn", "plain", "content", "content", "content", "effort",
        "plain", "turn", "content",
    ]);
}

#[tokio::test]
async fn dbnd_006_in_flight_confirmation_cannot_replace_a_definitive_denial() {
    let fixture = Arc::new(Fixture {
        declarations: Some(Declarations::default().with(C::Effort, D::Negotiated)),
        session_caps: Some(sample()),
        ..Default::default()
    });
    let mut registry = DriverPluginRegistry::new().unwrap();
    registry
        .register_factory(Arc::new(Factory(fixture.clone())))
        .unwrap();
    let backend = registry.backend_for("fixture").unwrap();
    let opened = open(&registry, &fixture, false).await;
    let target = spec();
    let confirm = || backend.confirm_operation(&target, Some("yes"), C::Effort);
    let (late, ()) = tokio::join!(biased; confirm(), async {
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
        // 握手公布强度，但基础句柄明确拒绝。协商肯定在该拒绝后才到达。
        assert_eq!(opened.handle.prompt_with_effort("t", &[], Some("low")).await, Err(NO));
    });
    assert_eq!(late.unwrap(), Some(false));
    assert_eq!(confirm().await.unwrap(), Some(false));
    assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn dbnd_006_pending_input_denial_cannot_cross_a_replaced_binding() {
    for bump in [false, true] {
        let (registry, fixture, meter) = rig(sample(), D::Fixed);
        let old = open(&registry, &fixture, false).await.handle;
        let b = registry.backend_for("fixture").unwrap();
        let options = turn("once", "two");
        let (release, wait) = tokio::sync::oneshot::channel();
        *meter.pause.lock().unwrap() = Some(wait);
        meter.fail(NO);
        let (result, fresh) = tokio::join!(biased;
            old.prompt_with_options("old", &[], &options),
            async {
                meter.expect(&["turn"]);
                if bump { b.bump_harness_generation("fixture"); }
                let fresh = open(&registry, &fixture, true).await.handle;
                fresh.prompt_with_options("new", &[], &options).await.unwrap();
                release.send(()).unwrap();
                fresh
            }
        );
        assert_eq!(result, Err(NO));
        assert_eq!(old.prompt_with_options("old", &[], &options).await, Err(NO));
        assert!(
            old.current_binding_capabilities(&spec(), Some("yes"))
                .is_none()
        );
        assert_eq!(
            old.effective_capabilities()
                .unwrap()
                .option_descriptors
                .len(),
            3
        );
        drop(old);
        assert_eq!(
            fresh.current_binding_capabilities(&spec(), Some("yes")),
            Some(sample())
        );
        assert_eq!(
            b.capabilities_for_binding(&spec(), Some("yes")),
            Some(sample())
        );
        fresh
            .prompt_with_options("new", &[], &options)
            .await
            .unwrap();
        meter.expect(&["turn", "turn"]);
        assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
        assert_eq!(fixture.probes.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn dbnd_007_current_snapshot_requires_target_and_active_lease() {
    let (registry, fixture, meter) = rig(sample(), D::Fixed);
    let handle = open(&registry, &fixture, false).await.handle;
    let current = |s: &HarnessLaunchSpec, id| handle.current_binding_capabilities(s, id);
    for s in [
        HarnessLaunchSpec {
            harness_id: "other".into(),
            ..spec()
        },
        HarnessLaunchSpec {
            workspace_path: "other".into(),
            ..spec()
        },
        HarnessLaunchSpec {
            root_session_id: None,
            ..spec()
        },
    ] {
        assert!(current(&s, Some("yes")).is_none());
    }
    assert!(current(&spec(), Some("other")).is_none());
    assert!(current(&spec(), None).is_none());
    assert_eq!(current(&spec(), Some("yes")), Some(sample()));
    meter.fail(NO);
    assert_eq!(
        handle.prompt_with_effort("t", &[], Some("low")).await,
        Err(NO)
    );
    let now = current(&spec(), Some("yes")).unwrap();
    assert!(!now.supports_effort && now.supported_efforts.is_empty());
    let b = registry.backend_for("fixture").unwrap();
    let catalog = |w| {
        b.session_capabilities_for("fixture", w)
            .unwrap()
            .capabilities
    };
    assert!(!catalog(None).supports_effort && !catalog(Some("work")).supports_effort);
    assert_eq!(catalog(Some("other")), sample());
    assert_eq!(catalog(None).supported_efforts, sample().supported_efforts);
    b.bump_harness_generation("fixture");
    assert!(current(&spec(), Some("yes")).is_none());
    assert_eq!(handle.effective_capabilities(), Some(now));
    fixture.anonymous.store(true, Ordering::Relaxed);
    let anonymous = HarnessLaunchSpec {
        root_session_id: None,
        ..spec()
    };
    let opened = registry
        .open(anonymous.clone(), Patch::default(), None)
        .await
        .unwrap();
    assert!(
        opened
            .handle
            .current_binding_capabilities(&anonymous, None)
            .is_none()
    );
    let (legacy, fixture) = setup(None);
    let handle = open(&legacy, &fixture, false).await.handle;
    assert!(
        handle
            .current_binding_capabilities(&spec(), Some("yes"))
            .is_none()
    );
}

#[tokio::test]
async fn dbnd_009_alias_shares_construction_and_shutdown_not_refusals() {
    let (mut registry, fixture, meter) = rig(sample(), D::Fixed);
    registry.register_alias("alias", "fixture").unwrap();
    assert!(registry.register_alias("alias", "fixture").is_err());
    let a = registry.backend_for("alias").unwrap();
    let b = registry.backend_for("fixture").unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(registry.unique_backends().len(), 1);
    let _ = a.capabilities();
    assert_eq!(fixture.created.load(Ordering::Relaxed), 0);
    let alias = HarnessLaunchSpec {
        harness_id: "alias".into(),
        ..spec()
    };
    let (x, y) = tokio::join!(
        registry.open(alias.clone(), Patch::default(), None),
        open(&registry, &fixture, false)
    );
    let (x, y) = (x.unwrap().handle, y.handle);
    assert_eq!(fixture.created.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.reports.lock().unwrap().len(), 2);
    meter.fail(NO);
    for _ in 0..2 {
        assert_eq!(x.prompt("t", &["file".into()]).await, Err(NO));
    }
    assert!(
        !x.current_binding_capabilities(&alias, Some("yes"))
            .unwrap()
            .supports_image_attachments
    );
    assert_eq!(
        y.current_binding_capabilities(&spec(), Some("yes")),
        Some(sample())
    );
    x.cancel().await.unwrap();
    y.prompt("t", &["file".into()]).await.unwrap();
    meter.expect(&["plain", "cancel", "plain"]);
    let (separate, other, _) = rig(sample(), D::Fixed);
    assert_eq!(
        open(&separate, &other, false)
            .await
            .handle
            .effective_capabilities(),
        Some(sample())
    );
    for backend in registry.unique_backends() {
        backend.shutdown().await;
    }
    assert_eq!(fixture.closes.load(Ordering::Relaxed), 1);
    assert_eq!(other.closes.load(Ordering::Relaxed), 0);
    assert_eq!(other.created.load(Ordering::Relaxed), 1);
}
