//! 无执行器的独立示例。这个内存驱动的操作均立即完成。
use auriga_harness_api::{
    Attachment, AttachmentReader, BoxFuture, DeltaMergeMode, Driver, DriverDescriptor, DriverError,
    DriverFactory, DriverTrack, HarnessCapabilities, HarnessInitialSessionConfig,
    HarnessLaunchSpec, HarnessSessionHandle, HarnessStreamEvent, NativeLifecycle,
    OpenedHarnessSession, TimelineItemKind, TurnPromptOptions, mpsc,
};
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
            assert_eq!(source.read("allowed", 3)?.bytes, b"abc");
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
                handle: Arc::new(Handle(Arc::clone(&self.0), tx)),
            })
        })
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.0.stopped.store(true, Ordering::Release);
        })
    }
}

struct Source;
impl AttachmentReader for Source {
    fn read(&self, id: &str, max_bytes: usize) -> Result<Attachment, DriverError> {
        if id != "allowed" || max_bytes < 3 {
            return Err(DriverError::InvalidRequest);
        }
        Ok(Attachment {
            media_type: "text/plain".into(),
            bytes: b"abc".to_vec(),
        })
    }
}

struct Handle(Arc<State>, mpsc::Sender<HarnessStreamEvent>);
impl HarnessSessionHandle for Handle {
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        assert!(ids.is_empty());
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
    let driver = factory.create().expect("create");
    assert_eq!(driver.capabilities().driver_track, descriptor.track);
    let spec = HarnessLaunchSpec {
        harness_id: descriptor.id,
        workspace_path: std::env::current_dir().expect("cwd").display().to_string(),
        root_session_id: Some("root".into()),
    };
    let mut session = ready(driver.start(
        spec,
        HarnessInitialSessionConfig::default(),
        Some(Arc::new(Source)),
    ))
    .expect("start");
    assert_eq!(session.initial_model.as_deref(), Some("observed"));
    let handle = session.handle;
    ready(handle.prompt_with_options("hello", &[], &TurnPromptOptions::default())).expect("prompt");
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
    ready(handle.shutdown()).expect("close");
    ready(driver.shutdown());
    assert!(
        state.cancelled.load(Ordering::Acquire)
            && state.closed.load(Ordering::Acquire)
            && state.stopped.load(Ordering::Acquire)
    );
}
