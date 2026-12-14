//! 无执行器的独立示例。这个内存驱动的操作均立即完成。
use auriga_harness_api::{
    Attachment, AttachmentReader, BoxFuture, DeltaMergeMode, Driver, DriverDescriptor, DriverError,
    DriverFactory, DriverTrack, HarnessCapabilities, HarnessInitialSessionConfig,
    HarnessLaunchSpec, HarnessPermissionDecision, HarnessPermissionRequest, HarnessSessionHandle,
    HarnessStreamEvent, NativeLifecycle, OpenedHarnessSession, TimelineItemKind, TurnPromptOptions,
    mpsc, oneshot,
};
use auriga_harness_runtime::harness_adapter::{DriverPluginRegistry, RegistrationError};
use std::future::Future;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::task::{Context, Poll, Waker};

fn ready<F: Future>(future: F) -> F::Output {
    let Poll::Ready(value) = std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("fixture must complete immediately")
    };
    value
}

#[derive(Default)]
struct State {
    cancelled: AtomicBool,
    closed: AtomicBool,
    stopped: AtomicBool,
}
struct Example(Arc<State>);
impl DriverFactory for Example {
    fn descriptor(&self) -> DriverDescriptor {
        DriverDescriptor {
            id: "example".into(),
            display_name: "Example".into(),
            track: DriverTrack::Native,
            lifecycle: NativeLifecycle::default(),
            native_session_prefix: Some("example:"),
        }
    }
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError> {
        Ok(Arc::new(Self(Arc::clone(&self.0))))
    }
}
impl Driver for Example {
    fn capabilities(&self) -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrack::Native,
            ..Default::default()
        }
    }
    fn start(
        &self,
        spec: HarnessLaunchSpec,
        overrides: HarnessInitialSessionConfig,
        attachments: Option<Arc<dyn AttachmentReader>>,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async move {
            assert_eq!(spec.harness_id, "example");
            assert!(overrides.is_empty());
            let source = attachments.ok_or(DriverError::InvalidRequest)?;
            assert_eq!(source.read("allowed", PNG.len())?.bytes, PNG);
            assert!(source.read("allowed", 2).is_err());
            assert!(source.read("other", 3).is_err());
            let (tx, events) = mpsc::channel(4);
            Ok(OpenedHarnessSession {
                native_session_id: Some("example:1".into()),
                events,
                session_capabilities: Some(self.capabilities()),
                initial_model: Some("observed".into()),
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::default(),
                handle: Arc::new(Handle(
                    Arc::clone(&self.0),
                    tx,
                    source,
                    std::sync::Mutex::new(None),
                )),
            })
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.0.stopped.store(true, Ordering::Release);
        })
    }
}

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0,
    0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5, 1, 1,
    39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
struct Source(std::path::PathBuf);
impl AttachmentReader for Source {
    fn read(&self, id: &str, max_bytes: usize) -> Result<Attachment, DriverError> {
        if id != "allowed" || max_bytes < PNG.len() {
            return Err(DriverError::InvalidRequest);
        }
        Ok(Attachment {
            media_type: "image/png".into(),
            bytes: {
                use std::io::Read;
                let mut bytes = Vec::new();
                std::fs::File::open(&self.0)
                    .and_then(|file| file.take(PNG.len() as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|_| DriverError::InvalidRequest)?;
                if bytes.len() != PNG.len() {
                    return Err(DriverError::InvalidRequest);
                }
                bytes
            },
        })
    }
}

type Reply = (
    oneshot::Receiver<HarnessPermissionDecision>,
    oneshot::Sender<bool>,
);
struct Handle(
    Arc<State>,
    mpsc::Sender<HarnessStreamEvent>,
    Arc<dyn AttachmentReader>,
    std::sync::Mutex<Option<Reply>>,
);
impl HarnessSessionHandle for Handle {
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        assert_eq!(ids, ["allowed"]);
        assert_eq!(
            self.2.read(&ids[0], PNG.len()).expect("image").media_type,
            "image/png"
        );
        let (responder, decision) = oneshot::channel();
        let (commit, response_committed) = oneshot::channel();
        *self.3.lock().expect("lock") = Some((decision, commit));
        self.1
            .try_send(HarnessStreamEvent::PermissionRequested(
                HarnessPermissionRequest {
                    approval_id: "approval".into(),
                    subagent_session_id: None,
                    tool_call_id: "tool".into(),
                    tool_name: "example".into(),
                    options: vec![],
                    responder,
                    response_committed,
                },
            ))
            .expect("request");
        let event = HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: "message".into(),
            subagent_session_id: None,
            kind: TimelineItemKind::AssistantMessage,
            is_complete: true,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some(text.to_owned()),
        };
        Box::pin(async move {
            self.1
                .try_send(event)
                .map_err(|_| DriverError::InternalUnavailable)
        })
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async {
            let (mut rx, tx) = self.3.lock().expect("lock").take().expect("one response");
            assert!(matches!(
                rx.try_recv(),
                Ok(HarnessPermissionDecision::Cancelled)
            ));
            tx.send(true).expect("commit");
            self.0.cancelled.store(true, Ordering::Release);
            Ok(())
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async {
            self.0.closed.store(true, Ordering::Release);
            Ok(())
        })
    }
}

fn main() {
    let state = Arc::new(State::default());
    let factory = Example(Arc::clone(&state));
    let descriptor = factory.descriptor();
    assert_eq!(descriptor.lifecycle, NativeLifecycle::SessionProcess);
    let mut registry = DriverPluginRegistry::new().expect("registry");
    let factory = Arc::new(factory);
    registry
        .register_factory(factory.clone())
        .expect("register");
    assert_eq!(
        registry.register_factory(factory),
        Err(RegistrationError::DuplicateId)
    );
    registry.register_alias("alias", "example").expect("alias");
    assert!(registry.register_alias("alias", "example").is_err());
    let driver = registry.backend_for("alias").expect("backend");
    assert_eq!(driver.track(), descriptor.track);
    let file = std::env::temp_dir().join(format!(
        "auriga-runtime-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let mut out = std::fs::File::create_new(&file).expect("fixture");
    std::io::Write::write_all(&mut out, PNG).expect("image");
    drop(out);
    let spec = HarnessLaunchSpec {
        harness_id: descriptor.id,
        workspace_path: std::env::current_dir().expect("cwd").display().to_string(),
        root_session_id: Some("root".into()),
    };
    let mut session = ready(registry.open(
        spec,
        HarnessInitialSessionConfig::default(),
        Some(Arc::new(Source(file.clone()))),
    ))
    .expect("start");
    assert_eq!(session.initial_model.as_deref(), Some("observed"));
    let handle = session.handle;
    ready(handle.prompt_with_options("hello", &["allowed".into()], &TurnPromptOptions::default()))
        .expect("prompt");
    let HarnessStreamEvent::PermissionRequested(request) =
        session.events.try_recv().expect("approval")
    else {
        panic!("approval")
    };
    request
        .responder
        .send(HarnessPermissionDecision::Cancelled)
        .expect("cancel");
    let HarnessStreamEvent::Delta {
        background: false,
        display: None,
        item_key,
        subagent_session_id,
        kind,
        is_complete,
        merge_mode,
        text_delta,
    } = session.events.try_recv().expect("event")
    else {
        panic!("expected delta")
    };
    assert_eq!(item_key, "message");
    assert_eq!(kind, TimelineItemKind::AssistantMessage);
    assert!(is_complete && subagent_session_id.is_none());
    assert_eq!(merge_mode, DeltaMergeMode::Append);
    assert_eq!(text_delta.as_deref(), Some("hello"));
    let explicit = TurnPromptOptions {
        effort: Some("explicit".into()),
        ..Default::default()
    };
    assert_eq!(
        ready(handle.prompt_with_options("hello", &[], &explicit)),
        Err(DriverError::CapabilityUnsupported)
    );
    assert!(session.events.try_recv().is_err());
    ready(handle.cancel()).expect("cancel");
    assert!(ready(request.response_committed).expect("commit"));
    std::fs::remove_file(file).expect("cleanup");
    ready(handle.shutdown()).expect("close");
    ready(driver.shutdown());
    assert!(
        state.cancelled.load(Ordering::Acquire)
            && state.closed.load(Ordering::Acquire)
            && state.stopped.load(Ordering::Acquire)
    );
}
