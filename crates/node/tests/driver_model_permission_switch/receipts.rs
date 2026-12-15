//! 经真实注册入口、桥接、会话执行体和两条本机连接验证配置消费。
use super::*;
use api::{
    BoxFuture, DriverError, SessionConfigApplyError as Failure, SessionOptionPatch as Patch,
};
use auriga_harness_api as api;
use auriga_node::test_support::control_port::ControlStore;
use std::sync::Mutex;

#[path = "bindings.rs"]
mod bindings;

const ID: &str = "receipt-sample";
const MODEL: &str = "synthetic-model-marker";
const MODE: &str = "synthetic-mode-marker";
const KEY: &str = "synthetic-key-marker";
const VALUE: &str = "synthetic-value-marker";
const OTHER_KEY: &str = "second-key-marker";
const OTHER_VALUE: &str = "second-value-marker";

fn patch(model: &str, mode: &str, pairs: &[(&str, &str)]) -> Patch {
    Patch {
        model: (!model.is_empty()).then(|| model.into()),
        permission_mode: (!mode.is_empty()).then(|| mode.into()),
        session_options: pairs.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
    }
}

fn initial() -> Patch {
    patch(MODEL, MODE, &[(KEY, VALUE), ("other", "second")])
}

#[derive(Default)]
struct Calls {
    constructs: usize,
    declaration_reads: usize,
    negotiations: usize,
    starts: Vec<Patch>,
    resumes: Vec<String>,
    sent: Vec<Patch>,
    prompts: Vec<api::TurnPromptOptions>,
    closed: usize,
    cancelled: usize,
    reject: Option<Failure>,
    defer: bool,
    initial_volatile: bool,
    runtime_volatile: bool,
    opened_capabilities: Option<api::HarnessCapabilities>,
    review_turn: Option<&'static str>,
    retained_model: Option<api::CapabilityObservation>,
    on_close: Option<Box<dyn FnOnce() + Send>>,
    binding: bindings::Dispatch,
}

#[derive(Clone)]
struct Sample {
    state: Arc<Mutex<Calls>>,
    catalog_reads: Arc<std::sync::atomic::AtomicUsize>,
    catalog: Arc<std::sync::OnceLock<api::HarnessCapabilities>>,
    declared: bool,
    pending_mode: bool,
    binding_scope: Option<api::SessionOptionScope>,
    negotiated: Option<api::Capability>,
}

impl Sample {
    fn calls(&self) -> std::sync::MutexGuard<'_, Calls> {
        self.state.lock().unwrap()
    }

    fn open(&self, native: String) -> api::OpenedHarnessSession {
        let (tx, events) = api::mpsc::channel(8);
        let mut calls = self.calls();
        let tx = Arc::new(Mutex::new(Some(tx)));
        calls.binding.events = Arc::downgrade(&tx);
        let handle = Session {
            sample: self.clone(),
            tx,
            initial_volatile: calls.initial_volatile,
            runtime_volatile: calls.runtime_volatile,
        };
        let opened_capabilities = calls.opened_capabilities.clone();
        drop(calls);
        api::OpenedHarnessSession {
            native_session_id: Some(native),
            handle: Arc::new(handle),
            events,
            session_capabilities: Some(
                opened_capabilities.unwrap_or_else(|| api::Driver::capabilities(self)),
            ),
            initial_model: Some("observed".into()),
            initial_permission_mode: Some("ask".into()),
            initial_session_options: [(KEY.into(), "observed".into())].into(),
        }
    }
}

impl api::DriverFactory for Sample {
    fn descriptor(&self) -> api::DriverDescriptor {
        api::DriverDescriptor {
            id: ID.into(),
            display_name: "Receipts".into(),
            track: api::DriverTrack::Native,
            lifecycle: api::NativeLifecycle::SessionProcess,
            native_session_prefix: Some("receipt:"),
        }
    }
    fn create(&self) -> Result<Arc<dyn api::Driver>, DriverError> {
        self.calls().constructs += 1;
        Ok(Arc::new(self.clone()))
    }
    fn capability_declarations(&self) -> Option<api::DriverCapabilityDeclarations> {
        use api::{Capability as C, CapabilityDeclaration as D};
        self.calls().declaration_reads += 1;
        self.declared.then(|| {
            let declarations = api::DriverCapabilityDeclarations::default()
                .with(
                    C::PermissionModes,
                    if self.pending_mode {
                        D::Negotiated
                    } else {
                        D::Fixed
                    },
                )
                .with(C::Options, D::Fixed)
                .with(C::Effort, D::Fixed)
                .with(C::Resume, D::Fixed);
            let declarations = match self.negotiated {
                Some(op) => declarations.with(op, D::Negotiated),
                None => declarations,
            };
            if self.binding_scope.is_some() {
                let declarations = declarations
                    .with(C::Models, D::Negotiated)
                    .with(C::Steer, D::Negotiated);
                if self.negotiated == Some(C::Images) {
                    declarations
                } else {
                    declarations.with(C::Images, D::Fixed)
                }
            } else {
                declarations.with(C::Models, D::Fixed)
            }
        })
    }
}

impl api::Driver for Sample {
    fn fork_api(&self) -> Option<&dyn api::ForkApi> {
        (self.negotiated == Some(api::Capability::ForkLatest)
            && !self.calls().binding.fork_entry_missing)
            .then_some(self)
    }
    fn capabilities(&self) -> api::HarnessCapabilities {
        self.catalog_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(caps) = self.catalog.get() {
            return caps.clone();
        }
        let mut caps = api::HarnessCapabilities {
            driver_track: api::DriverTrack::Native,
            supports_native_resume: true,
            supports_effort: true,
            supported_efforts: vec!["high".into()],
            models: vec!["base".into(), MODEL.into()],
            default_model: Some("base".into()),
            default_permission_mode: Some("ask".into()),
            permission_modes: ["ask", MODE, "plan", "edit"]
                .map(|id| api::HarnessPermissionMode {
                    id: id.into(),
                    label: id.into(),
                    ..Default::default()
                })
                .to_vec(),
            option_descriptors: [KEY, "other", "once", OTHER_KEY]
                .map(|k| api::SessionOptionDescriptor {
                    key: k.into(),
                    label: k.into(),
                    description: None,
                    choices: vec![],
                    scope: if k == "once" {
                        api::SessionOptionScope::Turn
                    } else {
                        api::SessionOptionScope::Session
                    },
                    default_value: Some("base".into()),
                })
                .to_vec(),
            ..Default::default()
        };
        if let Some(scope) = self.binding_scope {
            bindings::configure(&mut caps, scope);
        }
        caps.supports_fork = self.negotiated == Some(api::Capability::ForkLatest);
        caps
    }
    fn negotiate<'a>(
        &'a self,
        op: api::Capability,
        _: &'a api::HarnessLaunchSpec,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<api::CapabilityObservation, DriverError>> {
        self.calls().negotiations += 1;
        if self.negotiated == Some(api::Capability::ForkLatest) && op == api::Capability::ForkLatest
        {
            let (barrier, answer) = {
                let mut calls = self.calls();
                (
                    calls.binding.fork_negotiation_barrier.take(),
                    calls
                        .binding
                        .fork_answer
                        .take()
                        .unwrap_or(Ok(api::CapabilityObservation::Supported)),
                )
            };
            return Box::pin(async move {
                if let Some((entered, release)) = barrier {
                    entered.send(()).unwrap();
                    release.await.unwrap();
                }
                answer
            });
        }
        if self.negotiated == Some(api::Capability::Effort) && op == api::Capability::Effort {
            let answer = self
                .calls()
                .binding
                .effort_answer
                .take()
                .unwrap_or(Ok(api::CapabilityObservation::Unsupported));
            return Box::pin(async move { answer });
        }
        Box::pin(async { Ok(api::CapabilityObservation::Supported) })
    }
    fn start(
        &self,
        _: api::HarnessLaunchSpec,
        _: Patch,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> BoxFuture<'_, Result<api::OpenedHarnessSession, DriverError>> {
        panic!("unreported creation")
    }
    fn start_reported(
        &self,
        _: api::HarnessLaunchSpec,
        config: Patch,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> BoxFuture<'_, Result<api::StartedHarnessSession, DriverError>> {
        let (n, applied) = {
            let mut calls = self.calls();
            calls.starts.push(config);
            (calls.starts.len(), !calls.defer)
        };
        Box::pin(async move {
            Ok(api::StartedHarnessSession {
                session: self.open(format!("receipt:{n}")),
                initial_config_applied: applied,
            })
        })
    }
    fn resume(
        &self,
        _: api::HarnessLaunchSpec,
        native: String,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> BoxFuture<'_, Result<api::OpenedHarnessSession, DriverError>> {
        let mut calls = self.calls();
        calls.resumes.push(native.clone());
        if std::mem::take(&mut calls.binding.reject_resume) {
            calls.binding.failed_resumes += 1;
            return Box::pin(async { Err(DriverError::InternalUnavailable) });
        }
        drop(calls);
        Box::pin(async move { Ok(self.open(native)) })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

struct Session {
    sample: Sample,
    tx: Arc<Mutex<Option<api::mpsc::Sender<api::HarnessStreamEvent>>>>,
    initial_volatile: bool,
    runtime_volatile: bool,
}

impl api::HarnessSessionHandle for Session {
    fn effective_capabilities(&self) -> Option<api::HarnessCapabilities> {
        let mut calls = self.sample.calls();
        calls.binding.projection_reads += 1;
        calls.binding.raw_projection.clone()
    }

    fn observed_capability(&self, capability: api::Capability) -> api::CapabilityObservation {
        if capability == api::Capability::Models {
            return self
                .sample
                .calls()
                .retained_model
                .unwrap_or(api::CapabilityObservation::Supported);
        }
        api::CapabilityObservation::Unknown
    }
    fn accepts_retained_model(&self) -> Option<bool> {
        match self.sample.calls().retained_model {
            Some(api::CapabilityObservation::Unknown) => None,
            Some(api::CapabilityObservation::Unsupported) => Some(false),
            _ => Some(true),
        }
    }
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        self.turn(text, ids, api::TurnPromptOptions::default())
    }
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        options: &'a api::TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        self.turn(text, ids, options.clone())
    }
    fn steer<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        turn: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        let mut calls = self.sample.calls();
        let dispatch = &mut calls.binding;
        dispatch
            .steers
            .push((text.to_owned(), ids.to_vec(), turn.to_owned()));
        let block = dispatch.steer_barrier.take();
        let reject = std::mem::take(&mut dispatch.reject_steer);
        Box::pin(async move {
            if let Some((started, release)) = block {
                started.send(()).unwrap();
                tokio::time::timeout(WAIT, release).await.unwrap().unwrap();
            }
            if reject {
                Err(DriverError::CapabilityUnsupported)
            } else {
                Ok(turn.to_owned())
            }
        })
    }
    fn set_session_config<'a>(&'a self, patch: &'a Patch) -> BoxFuture<'a, Result<(), Failure>> {
        let mut calls = self.sample.calls();
        calls.sent.push(patch.clone());
        let rejected = calls.reject.take();
        Box::pin(async move { rejected.map_or(Ok(()), Err) })
    }
    fn start_review(
        &self,
        target: api::ReviewTarget,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        assert!(matches!(target, api::ReviewTarget::UncommittedChanges));
        let reply = {
            let mut calls = self.sample.calls();
            calls.binding.reviews += 1;
            calls.review_turn
        };
        if let Some(turn) = reply {
            let tx = self.tx.lock().unwrap().clone().unwrap();
            return Box::pin(async move {
                for event in [
                    api::HarnessStreamEvent::TurnStarted {
                        native_turn_id: turn.into(),
                    },
                    api::HarnessStreamEvent::TurnFinished {
                        stop_reason: "end_turn".into(),
                    },
                ] {
                    tx.send(event).await.unwrap();
                }
                Ok(turn.into())
            });
        }
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        self.initial_volatile
    }
    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        self.runtime_volatile
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        self.sample.calls().cancelled += 1;
        Box::pin(async { Ok(()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        let check = {
            let mut calls = self.sample.calls();
            calls.closed += 1;
            calls.on_close.take()
        };
        if let Some(check) = check {
            check();
        }
        Box::pin(async { Ok(()) })
    }
}

impl Session {
    fn turn(
        &self,
        text: &str,
        ids: &[String],
        options: api::TurnPromptOptions,
    ) -> BoxFuture<'_, Result<(), DriverError>> {
        let tx = self.tx.lock().unwrap().clone().expect("connection open");
        let (n, action) = {
            let mut calls = self.sample.calls();
            calls.prompts.push(options);
            let n = calls.prompts.len();
            let dispatch = &mut calls.binding;
            dispatch.inputs.push((text.to_owned(), ids.to_vec()));
            let action = std::mem::take(&mut dispatch.next_turn);
            if matches!(
                action,
                bindings::NextTurn::Hold | bindings::NextTurn::Waiting
            ) {
                dispatch.held = Some(tx.clone());
            }
            (n, action)
        };
        Box::pin(async move {
            if action == bindings::NextTurn::Waiting {
                return Ok(());
            }
            if action == bindings::NextTurn::Reject {
                return Err(DriverError::CapabilityUnsupported);
            }
            for event in [
                api::HarnessStreamEvent::TurnStarted {
                    native_turn_id: format!("turn-{n}"),
                },
                api::HarnessStreamEvent::TurnFinished {
                    stop_reason: "end_turn".into(),
                },
            ] {
                tx.send(event)
                    .await
                    .map_err(|_| DriverError::InternalUnavailable)?;
                if action == bindings::NextTurn::Hold {
                    tx.send(api::HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: format!("held-{n}"),
                        subagent_session_id: None,
                        kind: api::TimelineItemKind::AssistantMessage,
                        is_complete: true,
                        merge_mode: api::DeltaMergeMode::Replace,
                        text_delta: Some("ready".into()),
                    })
                    .await
                    .map_err(|_| DriverError::InternalUnavailable)?;
                    break;
                }
            }
            Ok(())
        })
    }
}

struct Rig {
    host: HeadlessHost,
    client: InProcessProtocolClient,
    sample: Sample,
    workspace: String,
    tmp: TempTestDir,
}

impl Rig {
    async fn new(declared: bool, pending_mode: bool) -> Self {
        Self::with_scope(declared, pending_mode, None).await
    }

    async fn with_scope(
        declared: bool,
        pending_mode: bool,
        binding_scope: Option<api::SessionOptionScope>,
    ) -> Self {
        Self::configured(declared, pending_mode, binding_scope, None).await
    }

    async fn configured(
        declared: bool,
        pending_mode: bool,
        binding_scope: Option<api::SessionOptionScope>,
        negotiated: Option<api::Capability>,
    ) -> Self {
        Self::start_configured(declared, pending_mode, binding_scope, negotiated, |_| {}).await
    }

    async fn start_configured(
        declared: bool,
        pending_mode: bool,
        binding_scope: Option<api::SessionOptionScope>,
        negotiated: Option<api::Capability>,
        adjust: impl FnOnce(&mut HeadlessHostConfig),
    ) -> Self {
        let tmp = TempTestDir::new("dcr");
        let workspace = tmp.sub("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let mut config = build_host_config(&tmp, HarnessRegistryConfig::new());
        adjust(&mut config);
        let host =
            HeadlessHost::start_with_device_verifier(config, Box::new(AcceptMatchingTestJws))
                .expect("host");
        let sample = Sample {
            state: Arc::default(),
            catalog_reads: Arc::default(),
            catalog: Arc::default(),
            declared,
            pending_mode,
            binding_scope,
            negotiated,
        };
        host.harness_adapter()
            .register_factory(Arc::new(sample.clone()))
            .expect("register");
        let client = InProcessProtocolClient::connect_local_owner(&host).await;
        Self {
            host,
            client,
            sample,
            workspace: workspace.to_string_lossy().into_owned(),
            tmp,
        }
    }

    async fn create(&mut self, config: Patch) -> String {
        self.try_create(config).await.expect("create")
    }

    async fn try_create(&mut self, config: Patch) -> Result<String, ContractErrorCategory> {
        let result = self
            .client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: self.workspace.clone(),
                harness_id: ID.into(),
                title: None,
                model: config.model,
                permission_mode: config.permission_mode,
                session_options: config.session_options,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }))
            .await
            .map_err(|e| e.0)?;
        let CommandResponse::SessionCreate(created) = result else {
            panic!("create result")
        };
        Ok(created.session_id)
    }

    async fn open(&self, sid: &str) -> Result<(), ContractErrorCategory> {
        self.host
            .app()
            .session_hub()
            .resume_session_only(sid)
            .await
            .map(|_| ())
    }

    async fn update(&mut self, sid: &str, p: Patch) -> Result<(), ContractErrorCategory> {
        self.client
            .send_command(CommandPayload::SessionConfigUpdate(
                SessionConfigUpdateParams {
                    session_id: sid.into(),
                    model: p.model,
                    permission_mode: p.permission_mode,
                    session_options: p.session_options,
                },
            ))
            .await
            .map(|_| ())
            .map_err(|(category, message)| {
                assert!(clean(&message), "configuration error message");
                category
            })
    }

    async fn observer(&self) -> InProcessProtocolClient {
        let mut watch = InProcessProtocolClient::connect_local_owner(&self.host).await;
        assert!(matches!(
            watch
                .subscribe_watch("summary", WatchTopic::SessionsSummary)
                .await,
            Some(ServerFrame::WatchUpdate {
                state: WatchState::SessionsSummary(_),
                ..
            })
        ));
        watch
    }

    async fn listed(&mut self, sid: &str) -> Patch {
        let Ok(CommandResponse::SessionList(result)) = self
            .client
            .send_command(CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }))
            .await
        else {
            panic!("list")
        };
        let row = result
            .sessions
            .into_iter()
            .find(|s| s.session_id == sid)
            .expect("row");
        Patch {
            model: row.model,
            permission_mode: row.permission_mode,
            session_options: row.session_options,
        }
    }

    async fn first(&mut self) -> String {
        let sid = self.create(Patch::default()).await;
        self.open(&sid).await.expect("open");
        sid
    }

    // 目录首次查询不构造实例。通过一次正常的空配置会话取得后续创建所需的能力。
    async fn discover(&mut self) {
        let sid = self.first().await;
        self.host.app().unload_session(&sid).await;
        assert_eq!(self.sample.calls().closed, 1);
    }

    async fn two_turns(&mut self, sid: &str, single_turn_options: bool) {
        let _ = self
            .client
            .subscribe_cursor(&format!("sub-{sid}"), sid, None)
            .await;
        let count = self.sample.calls().prompts.len();
        for first in [true, false] {
            let selected = if first && single_turn_options {
                api::TurnPromptOptions {
                    effort: Some("high".into()),
                    turn_options: [("once".into(), "selected".into())].into(),
                }
            } else {
                api::TurnPromptOptions::default()
            };
            let result = self
                .client
                .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.into(),
                    text: "  text 原文\n".into(),
                    attachment_blob_ids: vec![],
                    effort: selected.effort.clone(),
                    turn_options: selected.turn_options.clone(),
                }))
                .await;
            assert!(result.is_ok(), "accepted prompt");
            let terminal = wait_turn_end(&mut self.client, sid).await;
            assert!(terminal.item_key.ends_with(":turn_end"), "turn completion");
            assert!(
                self.sample.calls().prompts.last() == Some(&selected),
                "turn options"
            );
        }
        assert_eq!(self.sample.calls().prompts.len(), count + 2);
    }

    fn live(&self, sid: &str) -> Patch {
        let live = self.host.app().session_hub().live_summaries();
        let row = &live[sid];
        Patch {
            model: row.model.clone(),
            permission_mode: row.permission_mode.clone(),
            session_options: row.session_options.clone(),
        }
    }

    fn retained(&self, sid: &str) -> Patch {
        let configs = self.host.app().session_hub().session_configs();
        let snap = &configs[sid];
        Patch {
            model: snap.retained_override_model.clone(),
            permission_mode: snap.retained_override_permission_mode.clone(),
            session_options: snap.retained_override_session_options.clone(),
        }
    }

    async fn finish(self) {
        self.finish_with_probes(0).await;
    }
    async fn finish_with_probes(self, probes: usize) {
        drop(self.client);
        self.host.shutdown().await;
        let c = self.sample.calls();
        assert_eq!(c.constructs, 1);
        assert_eq!(c.negotiations, probes);
        assert_eq!(c.cancelled, 0);
        assert_eq!(
            c.closed + c.binding.failed_resumes,
            c.starts.len() + c.resumes.len()
        );
    }
}

async fn observed(watch: &mut InProcessProtocolClient, sid: &str) -> Patch {
    let Some(ServerFrame::WatchUpdate {
        state: WatchState::SessionsSummary(rows),
        ..
    }) = watch.next_frame(WAIT).await
    else {
        panic!("summary update")
    };
    let row = rows
        .into_iter()
        .find(|s| s.session_id == sid)
        .expect("observed session");
    Patch {
        model: row.model,
        permission_mode: row.permission_mode,
        session_options: row.session_options,
    }
}

fn reject(category: DriverError, p: Patch) -> Failure {
    Failure::with_applied_patch(category, p)
}

// 两个主题有独立的修订通道。可见值相同的摘要会在入口去重，仍要核对发布时点。
#[derive(Clone)]
struct Revisions {
    host: tokio::sync::watch::Receiver<u64>,
    summary: tokio::sync::watch::Receiver<u64>,
}

impl Revisions {
    fn new(hub: &auriga_node::test_support::session_hub::SessionHub) -> Self {
        Self {
            host: hub.subscribe_watch_revisions(),
            summary: hub.summary_revisions_for_test(),
        }
    }

    fn current(&self) -> [u64; 2] {
        [*self.host.borrow(), *self.summary.borrow()]
    }
}

async fn active(declared: bool) {
    let mut rig = Rig::new(declared, false).await;
    let sid = rig.first().await;
    let hub = rig.host.app().session_hub().clone();
    let revisions = Revisions::new(&hub);
    let mut watch = rig.observer().await;
    let before = hub.session_configs()[&sid].clone();
    let baseline = rig.listed(&sid).await;
    assert!(baseline == rig.live(&sid), "initial state");
    let mut failures = 0;
    let mut calls = 0;
    for (sent, reported) in [
        (initial(), Patch::default()),
        (patch("x", "", &[]), patch("", "ask", &[])),
        (patch("", MODE, &[]), patch("observed", "", &[])),
        (
            patch("x", "", &[]),
            patch("x", "", &[("extra-marker", VALUE)]),
        ),
        (initial(), patch("wrong", MODE, &[])),
        (initial(), patch(MODEL, "ask", &[])),
        (
            initial(),
            patch("", "", &[(KEY, "second"), ("other", VALUE)]),
        ),
        (initial(), patch("", "", &[(KEY, "changed ")])),
        (
            initial(),
            patch(MODEL, MODE, &[(KEY, VALUE), ("extra-marker", "x")]),
        ),
    ] {
        let rev = revisions.current();
        let expected = if reported.is_empty() {
            ContractErrorCategory::CapabilityUnsupported
        } else {
            ContractErrorCategory::InternalUnavailable
        };
        rig.sample.calls().reject = Some(reject(DriverError::CapabilityUnsupported, reported));
        let outcome = rig.update(&sid, sent.clone()).await;
        calls += 1;
        let same = hub.session_configs()[&sid] == before && rig.live(&sid) == baseline;
        let unchanged = revisions.current() == rev;
        assert!(
            rig.sample.calls().sent.last() == Some(&sent),
            "actual active patch"
        );
        if outcome != Err(expected) || !same || !unchanged || rig.listed(&sid).await != baseline {
            failures += 1;
        }
    }
    let quiet = watch.next_frame(Duration::from_millis(100)).await.is_none();
    assert_eq!(rig.sample.calls().sent.len(), calls);
    assert_eq!(rig.sample.calls().starts.len(), 1);
    assert!(rig.sample.calls().resumes.is_empty());
    eprintln!("DCR-004 calls={calls} incorrect={failures} quiet={quiet}");
    if failures != 0 || !quiet {
        drop(watch);
        rig.finish().await;
        panic!("untrusted report changed active state or outcome");
    }
    drop(watch);
    rig.host.app().unload_session(&sid).await;
    rig.open(&sid).await.expect("reopen");
    assert_eq!(rig.sample.calls().sent.len(), calls);
    let mut watch = rig.observer().await;
    for (sent, applied, ok) in [
        (initial(), patch("", MODE, &[(KEY, VALUE)]), false),
        (initial(), initial(), false),
        (
            patch("changed", "plan", &[("other", "third")]),
            patch("changed", "plan", &[("other", "third")]),
            true,
        ),
    ] {
        let rev = revisions.current();
        let mut snap = hub.session_configs()[&sid].clone();
        if !ok {
            rig.sample.calls().reject = Some(reject(DriverError::InvalidRequest, applied.clone()));
        }
        let result = rig.update(&sid, sent.clone()).await;
        calls += 1;
        assert_eq!(
            result,
            if ok {
                Ok(())
            } else {
                Err(ContractErrorCategory::InvalidRequest)
            }
        );
        if applied.model.is_some() {
            snap.observed_model = applied.model;
        }
        if applied.permission_mode.is_some() {
            snap.observed_permission_mode = applied.permission_mode;
        }
        snap.observed_session_options
            .extend(applied.session_options);
        assert!(hub.session_configs()[&sid] == snap, "confirmed snapshot");
        assert_eq!(revisions.current(), rev.map(|n| n + 1));
        let live = rig.live(&sid);
        assert!(
            live.model == snap.observed_model
                && live.permission_mode == snap.observed_permission_mode
                && live.session_options == snap.observed_session_options,
            "confirmed live summary"
        );
        assert!(
            observed(&mut watch, &sid).await == live && rig.listed(&sid).await == live,
            "confirmed summaries"
        );
        assert!(
            rig.sample.calls().sent.last() == Some(&sent),
            "actual partial patch"
        );
    }
    assert_eq!(rig.sample.calls().sent.len(), calls);
    assert_eq!(rig.sample.calls().resumes.len(), 1);
    drop(watch);
    rig.finish().await;
}

#[tokio::test]
async fn dcr_004_legacy_active() {
    active(false).await;
}
#[tokio::test]
async fn dcr_004_declared_active() {
    active(true).await;
}

#[tokio::test]
async fn dcr_002_node_defers_only_undelivered_configuration() {
    for (declared, pending) in [(false, false), (true, false), (true, true)] {
        let mut rig = Rig::new(declared, pending).await;
        rig.discover().await;
        for defer in [false, true] {
            rig.sample.calls().defer = defer;
            for given in [
                Patch::default(),
                patch("base", "ask", &[(KEY, "base")]),
                initial(),
            ] {
                let sent = rig.sample.calls().sent.len();
                let sid = rig.create(given.clone()).await;
                rig.open(&sid).await.unwrap();
                let expected = if given == initial() {
                    initial()
                } else {
                    Patch::default()
                };
                let delivered = if pending {
                    Patch::default()
                } else {
                    expected.clone()
                };
                assert!(
                    rig.sample.calls().starts.last() == Some(&delivered),
                    "initial delivery"
                );
                rig.two_turns(&sid, false).await;
                let update = ((defer || pending) && !expected.is_empty()).then_some(expected);
                assert!(
                    &rig.sample.calls().sent[sent..] == update.as_slice(),
                    "deferred coverage"
                );
                rig.host.app().unload_session(&sid).await;
            }
        }
        assert_eq!(rig.sample.calls().starts.len(), 7);
        assert!(rig.sample.calls().resumes.is_empty());
        rig.finish().await;
    }
}

#[tokio::test]
async fn dcr_005_pending_reset_and_current_override_win_without_replaying_turn_options() {
    for pending_mode in [false, true] {
        let mut rig = Rig::new(true, pending_mode).await;
        rig.discover().await;
        rig.sample.calls().initial_volatile = true;
        rig.sample.calls().runtime_volatile = true;
        let sid = rig.create(initial()).await;
        rig.open(&sid).await.unwrap();
        assert!(rig.retained(&sid) == initial(), "old intent");
        rig.host.app().unload_session(&sid).await;
        let offset = rig.sample.calls().sent.len();
        let history = serde_json::from_value(serde_json::json!({"sessionId":sid})).unwrap();
        assert!(
            rig.client
                .send_command(CommandPayload::SessionHistoryPage(history))
                .await
                .is_ok(),
            "read history"
        );
        assert!(rig.sample.calls().resumes.is_empty());
        rig.update(&sid, patch("staged", "", &[(KEY, "staged")]))
            .await
            .unwrap();
        assert!(rig.sample.calls().resumes.is_empty());
        // 待协商模式会触发建连，此时本次请求、冷态暂存与旧值在同一计划中竞争。
        let latest = patch("base", "ask", &[(KEY, "base")]);
        rig.update(&sid, latest).await.unwrap();
        assert_eq!(rig.sample.calls().resumes.len(), usize::from(pending_mode));
        rig.open(&sid).await.unwrap();
        let expected = patch("base", "ask", &[(KEY, "base"), ("other", "second")]);
        assert!(
            rig.retained(&sid) == expected && rig.live(&sid) == expected,
            "reset precedence"
        );
        rig.two_turns(&sid, true).await;
        rig.host.app().unload_session(&sid).await;
        rig.update(&sid, patch("current", "", &[(KEY, "current")]))
            .await
            .unwrap();
        rig.open(&sid).await.unwrap();
        let current = patch("current", "ask", &[(KEY, "current"), ("other", "second")]);
        assert!(rig.retained(&sid) == current, "latest intent");
        assert!(
            rig.sample.calls().sent[offset..] == [expected, current],
            "remaining session-only settings"
        );
        assert_eq!(rig.sample.calls().resumes.len(), 2);
        rig.finish().await;
    }
}

#[tokio::test]
async fn dcr_005_legacy_unknown_model_waits_and_revoked_fields_are_dropped() {
    for observation in [
        api::CapabilityObservation::Unknown,
        api::CapabilityObservation::Unsupported,
    ] {
        let mut rig = Rig::new(false, false).await;
        rig.discover().await;
        rig.sample.calls().initial_volatile = true;
        rig.sample.calls().runtime_volatile = true;
        let sid = rig.create(initial()).await;
        rig.open(&sid).await.unwrap();
        rig.host.app().unload_session(&sid).await;
        let mut reduced = api::Driver::capabilities(&rig.sample);
        reduced.permission_modes.retain(|m| m.id != MODE);
        reduced.option_descriptors.retain(|o| o.key != KEY);
        rig.sample.calls().retained_model = Some(observation);
        rig.sample.calls().opened_capabilities = Some(reduced);
        rig.open(&sid).await.unwrap();
        let valid = patch("", "", &[("other", "second")]);
        assert!(
            rig.sample.calls().sent == [valid.clone()],
            "only valid keys"
        );
        rig.host.app().unload_session(&sid).await;
        rig.sample.calls().retained_model = None;
        rig.sample.calls().opened_capabilities = None;
        rig.open(&sid).await.unwrap();
        let mut expected = valid.clone();
        if observation == api::CapabilityObservation::Unknown {
            expected.model = Some(MODEL.into());
        }
        assert!(
            rig.sample.calls().sent == [valid, expected],
            "only unconfirmed model retained"
        );
        rig.finish().await;
    }
}

#[tokio::test]
async fn dcr_005_retain_only_volatile_confirmed_fields() {
    for (initial_volatile, runtime_volatile) in
        [(true, false), (true, true), (false, false), (false, true)]
    {
        let mut rig = Rig::new(true, false).await;
        rig.discover().await;
        {
            let mut c = rig.sample.calls();
            c.initial_volatile = initial_volatile;
            c.runtime_volatile = runtime_volatile;
        }
        let mut failures = 0;
        for (index, changed) in [
            patch("next", "", &[]),
            patch("", "edit", &[]),
            patch("", "", &[(KEY, "next")]),
            patch("", "", &[("other", "next")]),
            patch("next", "edit", &[(KEY, "next"), ("other", "next")]),
        ]
        .into_iter()
        .enumerate()
        {
            let sid = rig.create(initial()).await;
            let sent = rig.sample.calls().sent.len();
            rig.open(&sid).await.unwrap();
            assert!(
                rig.sample.calls().starts.last() == Some(&initial()),
                "initial fields"
            );
            assert_eq!(rig.sample.calls().sent.len(), sent);
            let mut retained = if initial_volatile {
                initial()
            } else {
                Patch::default()
            };
            assert!(rig.retained(&sid) == retained, "initial retention");
            let partial = index == 4;
            let confirmed = if partial {
                patch("", "", &[(KEY, "next")])
            } else {
                changed.clone()
            };
            if partial {
                rig.sample.calls().reject =
                    Some(reject(DriverError::InvalidRequest, confirmed.clone()));
            }
            let result = rig.update(&sid, changed.clone()).await;
            assert_eq!(
                result,
                if partial {
                    Err(ContractErrorCategory::InvalidRequest)
                } else {
                    Ok(())
                }
            );
            assert!(
                rig.sample.calls().sent.last() == Some(&changed),
                "changed fields"
            );
            let mut displayed = initial();
            if let Some(model) = confirmed.model {
                displayed.model = Some(model.clone());
                retained.model = runtime_volatile.then_some(model);
            }
            if let Some(mode) = confirmed.permission_mode {
                displayed.permission_mode = Some(mode.clone());
                retained.permission_mode = runtime_volatile.then_some(mode);
            }
            for (key, value) in confirmed.session_options {
                displayed.session_options.insert(key.clone(), value.clone());
                retained.session_options.remove(&key);
                if runtime_volatile {
                    retained.session_options.insert(key, value);
                }
            }
            let current = rig.live(&sid) == displayed
                && rig.listed(&sid).await == displayed
                && rig.retained(&sid) == retained;
            rig.host.app().unload_session(&sid).await;
            rig.open(&sid).await.unwrap();
            let expected = (!retained.is_empty()).then_some(retained);
            if !current || &rig.sample.calls().sent[sent + 1..] != expected.as_slice() {
                failures += 1;
            }
            rig.host.app().unload_session(&sid).await;
        }
        eprintln!(
            "DCR-005 groups=5 initial_volatile={initial_volatile} runtime_volatile={runtime_volatile} incorrect={failures}"
        );
        rig.finish().await;
        assert_eq!(failures, 0, "obsolete retained fields");
    }
}

async fn persistent_partial(declared: bool) {
    let mut rig = Rig::new(declared, false).await;
    rig.discover().await;
    rig.sample.calls().initial_volatile = true;
    let sid = rig.create(initial()).await;
    rig.open(&sid).await.unwrap();
    let store = rig.host.control_store().clone();
    let bound = store.get_session(&sid).unwrap().unwrap();
    rig.host.app().unload_session(&sid).await;
    rig.update(&sid, patch("next", "edit", &[(KEY, "next")]))
        .await
        .unwrap();
    let hub = rig.host.app().session_hub().clone();
    let before = hub.session_configs()[&sid].clone();
    let revisions = Revisions::new(&hub);
    let closing_revisions = revisions.clone();
    let published_revision = revisions.current().map(|n| n + 1);
    let staged = rig.listed(&sid).await;
    let mut watch = rig.observer().await;
    let closing = Arc::downgrade(&hub);
    let closing_id = sid.clone();
    let closed_after_publish = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let published = closed_after_publish.clone();
    rig.sample.calls().on_close = Some(Box::new(move || {
        let hub = closing.upgrade().expect("hub");
        let snapshot = hub.session_configs();
        published.store(
            closing_revisions.current() == published_revision
                && snapshot[&closing_id].observed_model.as_deref() == Some("next"),
            std::sync::atomic::Ordering::SeqCst,
        );
    }));
    rig.sample.calls().reject = Some(reject(
        DriverError::InvalidRequest,
        patch("next", "", &[(KEY, "next")]),
    ));
    assert_eq!(
        rig.open(&sid).await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(rig.sample.calls().closed, 3);
    assert!(closed_after_publish.load(std::sync::atomic::Ordering::SeqCst));
    assert!(
        store.get_session(&sid).unwrap().unwrap() == bound,
        "failed binding"
    );
    assert_eq!(revisions.current(), published_revision);
    assert!(
        rig.sample.calls().sent == [patch("next", "edit", &[(KEY, "next"), ("other", "second")])],
        "resumed fields"
    );
    let mut expected = before;
    expected.observed_model = Some("next".into());
    expected
        .observed_session_options
        .insert(KEY.into(), "next".into());
    expected.pending_override_model = None;
    expected.pending_override_session_options.remove(KEY);
    expected.retained_override_model = None;
    expected.retained_override_session_options.remove(KEY);
    let snapshot = hub.session_configs()[&sid] == expected;
    // 暂存已经显示新值。内部修订已在关闭前推进，入口会去重相同的 WatchState。
    assert!(
        rig.live(&sid) == staged && rig.listed(&sid).await == staged,
        "staged display"
    );
    assert!(
        watch.next_frame(Duration::from_millis(100)).await.is_none(),
        "duplicate summary"
    );
    drop(watch);
    rig.open(&sid).await.unwrap();
    let retry = rig.sample.calls().sent.get(1) == Some(&patch("", "edit", &[("other", "second")]));
    assert_eq!(rig.sample.calls().sent.len(), 2);
    assert!(
        rig.sample.calls().resumes == ["receipt:2", "receipt:2"],
        "native identity"
    );
    assert!(rig.sample.calls().prompts.is_empty());
    rig.finish().await;
    eprintln!("DCR-006 resumes=2 sets=2 correct_snapshot={snapshot} remaining_only={retry}");
    assert!(
        snapshot && retry,
        "obsolete fields after persistent partial"
    );
}

#[tokio::test]
async fn dcr_006_legacy_persistent_partial() {
    persistent_partial(false).await;
}
#[tokio::test]
async fn dcr_006_declared_persistent_partial() {
    persistent_partial(true).await;
}

#[tokio::test]
async fn dcr_006_current_change_publishes_visible_partial_before_recovery() {
    let mut rig = Rig::new(true, true).await;
    rig.discover().await;
    rig.sample.calls().runtime_volatile = true;
    let sid = rig.create(initial()).await;
    rig.open(&sid).await.unwrap();
    rig.host.app().unload_session(&sid).await;
    rig.update(&sid, patch("staged", "", &[(KEY, "staged")]))
        .await
        .unwrap();
    let mut watch = rig.observer().await;
    let revisions = Revisions::new(rig.host.app().session_hub());
    let before = revisions.current();
    {
        let mut c = rig.sample.calls();
        c.runtime_volatile = false;
        c.reject = Some(reject(
            DriverError::InvalidRequest,
            patch("next", "edit", &[]),
        ));
    }
    assert_eq!(
        rig.update(&sid, patch("next", "edit", &[])).await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(revisions.current(), before.map(|n| n + 1));
    let update = observed(&mut watch, &sid).await;
    assert!(
        update == patch("next", "edit", &[(KEY, "staged"), ("other", "second")])
            && rig.live(&sid) == update
            && rig.listed(&sid).await == update,
        "visible partial publication"
    );
    drop(watch);
    assert_eq!(rig.sample.calls().closed, 3);
    rig.open(&sid).await.unwrap();
    assert!(
        rig.sample.calls().sent
            == [
                initial(),
                patch("next", "edit", &[(KEY, "staged"), ("other", "second")]),
                patch("", "", &[(KEY, "staged"), ("other", "second")]),
            ],
        "remaining options only"
    );
    rig.finish().await;
}

#[derive(Clone, Copy)]
enum Rejection {
    Validation,
    Empty,
    Mixed,
    Extra,
    Partial,
}

async fn failed_open(declared: bool, resume: bool, volatile: bool, rejection: Rejection) {
    let mut rig = Rig::new(declared, false).await;
    rig.discover().await;
    {
        let mut c = rig.sample.calls();
        c.initial_volatile = true;
        c.runtime_volatile = volatile;
        c.defer = !resume;
    }
    let sid = rig.create(initial()).await;
    if resume {
        rig.open(&sid).await.unwrap();
        rig.host.app().unload_session(&sid).await;
        rig.update(&sid, patch("next", "edit", &[(KEY, "updated")]))
            .await
            .unwrap();
    }
    let hub = rig.host.app().session_hub().clone();
    let store = rig.host.control_store().clone();
    let bound = store.get_session(&sid).unwrap().unwrap();
    let snapshot = hub.session_configs()[&sid].clone();
    let revisions = Revisions::new(&hub);
    let rev = revisions.current();
    let before = rig.sample.calls().closed;
    let sent = if resume {
        patch("next", "edit", &[(KEY, "updated"), ("other", "second")])
    } else {
        initial()
    };
    let mut applied = sent.clone();
    applied.model = None;
    applied.session_options.clear();
    let expected = match rejection {
        Rejection::Validation => {
            rig.sample.calls().opened_capabilities = Some(api::HarnessCapabilities::default());
            ContractErrorCategory::CapabilityUnsupported
        }
        Rejection::Empty => {
            rig.sample.calls().reject = Some(Failure::new(DriverError::InvalidRequest));
            ContractErrorCategory::InvalidRequest
        }
        Rejection::Mixed | Rejection::Extra => {
            if matches!(rejection, Rejection::Mixed) {
                applied.model = Some("different".into());
            } else {
                applied
                    .session_options
                    .insert("extra-marker".into(), VALUE.into());
            }
            rig.sample.calls().reject = Some(reject(DriverError::CapabilityUnsupported, applied));
            ContractErrorCategory::InternalUnavailable
        }
        Rejection::Partial => {
            assert!(!resume || volatile);
            rig.sample.calls().reject = Some(reject(DriverError::InvalidRequest, applied));
            ContractErrorCategory::InvalidRequest
        }
    };
    let mut watch = rig.observer().await;
    let result = rig.open(&sid).await;
    assert_eq!(result, Err(expected));
    assert_eq!(revisions.current(), rev);
    assert!(
        hub.session_configs()[&sid] == snapshot,
        "unconfirmed configuration"
    );
    assert!(
        store.get_session(&sid).unwrap().unwrap() == bound,
        "binding changed"
    );
    assert!(
        watch.next_frame(Duration::from_millis(40)).await.is_none(),
        "unexpected publication"
    );
    drop(watch);
    let delivered = !matches!(rejection, Rejection::Validation);
    {
        let c = rig.sample.calls();
        assert_eq!(c.closed, before + 1);
        assert_eq!(c.starts.len(), 2);
        assert_eq!(c.resumes.len(), usize::from(resume));
        assert!(c.prompts.is_empty());
        assert_eq!(c.sent.len(), usize::from(delivered));
        assert!(
            c.sent.last() == delivered.then_some(&sent),
            "attempted fields"
        );
    }
    if resume {
        rig.sample.calls().opened_capabilities = None;
        rig.open(&sid).await.unwrap();
        let c = rig.sample.calls();
        assert!(c.resumes == ["receipt:2", "receipt:2"], "resume identity");
        assert_eq!(c.sent.len(), usize::from(delivered) + 1);
        assert!(c.sent.last() == Some(&sent), "unchanged prior intent");
    }
    rig.finish().await;
}

#[tokio::test]
async fn dcr_006_reject_before_binding_without_untrusted_publication() {
    for declared in [true, false] {
        for resume in [true, false] {
            for volatile in [true, false] {
                for rejection in [
                    Rejection::Validation,
                    Rejection::Empty,
                    Rejection::Mixed,
                    Rejection::Extra,
                    Rejection::Partial,
                ] {
                    if !resume || volatile || !matches!(rejection, Rejection::Partial) {
                        failed_open(declared, resume, volatile, rejection).await;
                    }
                }
            }
        }
    }
    eprintln!("DCR-006 rejected opens=38");
}

fn clean(text: &str) -> bool {
    [
        MODEL,
        MODE,
        KEY,
        VALUE,
        OTHER_KEY,
        OTHER_VALUE,
        "extra-marker",
    ]
    .iter()
    .all(|item| !text.contains(item))
}

#[tokio::test]
async fn dcr_009_bridged_error_keeps_values_out_of_debug() {
    let rig = Rig::new(true, false).await;
    let log = install_test_logger(&rig.tmp);
    tracing::info!("receipt log control");
    let opened = rig
        .host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: ID.into(),
            workspace_path: rig.workspace.clone(),
            root_session_id: None,
        })
        .await
        .expect("direct");
    let mut leaks = 0;
    let mut invalid = 0;
    let request = patch(MODEL, MODE, &[(KEY, VALUE), (OTHER_KEY, OTHER_VALUE)]);
    for (full, mixed) in [(false, false), (true, false), (true, true)] {
        let mut reported = request.clone();
        if !full {
            reported.session_options.remove(OTHER_KEY);
        }
        if mixed {
            reported
                .session_options
                .insert(OTHER_KEY.into(), "extra-marker".into());
        }
        rig.sample.calls().reject = Some(Failure::with_applied_patch(
            DriverError::InvalidRequest,
            reported.clone(),
        ));
        let result = opened
            .handle
            .set_session_config(&SessionOptionPatch {
                model: request.model.clone(),
                permission_mode: request.permission_mode.clone(),
                session_options: request.session_options.clone(),
            })
            .await;
        let error = result.as_ref().expect_err("partial error");
        let received = &error.applied_patch;
        if mixed {
            if error.category != ContractErrorCategory::InternalUnavailable || !received.is_empty()
            {
                invalid += 1;
            }
        } else {
            assert!(
                error.category == ContractErrorCategory::InvalidRequest
                    && received.model == reported.model
                    && received.permission_mode == reported.permission_mode
                    && received.session_options == reported.session_options,
                "bridged business values"
            );
        }
        for rendering in [
            format!("{received:?}"),
            format!("{received:#?}"),
            format!("{error:?}"),
            format!("{error:#?}"),
            format!("{result:?}"),
            format!("{result:#?}"),
        ] {
            if !clean(&rendering) {
                leaks += 1;
            }
        }
        if !mixed {
            assert!(
                received.model == reported.model
                    && received.permission_mode == reported.permission_mode
                    && received.session_options == reported.session_options,
                "values after rendering"
            );
        }
    }
    opened.handle.shutdown().await.unwrap();
    assert!(
        rig.sample.calls().sent == [request.clone(), request.clone(), request],
        "bridged calls"
    );
    check_receipt_logs(
        &rig.tmp,
        &[
            MODEL,
            MODE,
            KEY,
            VALUE,
            OTHER_KEY,
            OTHER_VALUE,
            "extra-marker",
        ],
    );
    drop(log);
    rig.finish().await;
    eprintln!("DCR-009 calls=3 exposed_formats={leaks} invalid_reports={invalid}");
    assert_eq!(leaks, 0, "configuration debug exposure");
    assert_eq!(invalid, 0, "untrusted report");
}
