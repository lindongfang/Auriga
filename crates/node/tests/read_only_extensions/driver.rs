//! 可控原生驱动。对宿主只使用公开的驱动接口。
use auriga_harness_api::{
    self as api, BoxFuture, Driver, DriverError, DriverTrack, HarnessStreamEvent as Frame,
};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) const ID: &str = "observer";
const PREFIX: &str = "observer:";

type Tx = api::mpsc::Sender<Frame>;
type ResultFut<'a> = BoxFuture<'a, Result<(), DriverError>>;

#[derive(Clone, Default)]
pub(super) struct Factory {
    pub spec: Option<api::DriverDescriptor>,
    calls: Arc<Mutex<Calls>>,
}

#[derive(Default)]
pub(super) struct Calls {
    pub descriptions: u32,
    pub creates: u32,
    pub opens: u32,
    pub probes: u32,
    pub inputs: Vec<String>,
    pub completed: u32,
    pub cancelled: u32,
    pub closed: u32,
    pub released: u32,
    pub shutdowns: u32,
    pause: bool,
    pending: Option<Tx>,
}

impl Factory {
    pub fn calls(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap()
    }

    pub fn descriptor(id: &str) -> api::DriverDescriptor {
        api::DriverDescriptor {
            id: id.into(),
            display_name: "Synthetic".into(),
            track: DriverTrack::Native,
            lifecycle: api::NativeLifecycle::SessionProcess,
            native_session_prefix: Some(PREFIX),
        }
    }

    pub fn pause_next(&self) {
        let mut calls = self.calls();
        assert!(!calls.pause && calls.pending.is_none());
        calls.pause = true;
    }

    pub fn paused(&self) -> bool {
        self.calls().pending.is_some()
    }

    pub async fn proceed(&self) {
        let tx = self.calls().pending.take().expect("driver is paused");
        self.finish(&tx).await.unwrap();
    }

    async fn finish(&self, tx: &Tx) -> Result<(), DriverError> {
        self.calls().completed += 1;
        tx.send(Frame::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await
        .map_err(|_| DriverError::InternalUnavailable)
    }
}

impl api::DriverFactory for Factory {
    fn descriptor(&self) -> api::DriverDescriptor {
        self.calls().descriptions += 1;
        self.spec.clone().unwrap_or_else(|| Self::descriptor(ID))
    }
    fn create(&self) -> Result<Arc<dyn Driver>, DriverError> {
        self.calls().creates += 1;
        Ok(Arc::new(self.clone()))
    }
}

impl Driver for Factory {
    fn capabilities(&self) -> api::HarnessCapabilities {
        api::HarnessCapabilities {
            driver_track: DriverTrack::Native,
            ..Default::default()
        }
    }

    fn negotiate<'a>(
        &'a self,
        _: api::Capability,
        _: &'a api::HarnessLaunchSpec,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<api::CapabilityObservation, DriverError>> {
        self.calls().probes += 1;
        Box::pin(async { Ok(api::CapabilityObservation::Unknown) })
    }

    fn start(
        &self,
        spec: api::HarnessLaunchSpec,
        config: api::HarnessInitialSessionConfig,
        _: Option<Arc<dyn api::AttachmentReader>>,
    ) -> BoxFuture<'_, Result<api::OpenedHarnessSession, DriverError>> {
        assert_eq!(spec.harness_id, ID);
        assert!(config.is_empty());
        let id = {
            let mut calls = self.calls();
            calls.opens += 1;
            calls.opens
        };
        Box::pin(async move {
            let (tx, events) = api::mpsc::channel(8);
            Ok(api::OpenedHarnessSession {
                native_session_id: Some(format!("{PREFIX}{id}")),
                handle: Arc::new(Session {
                    driver: self.clone(),
                    tx,
                }),
                events,
                session_capabilities: Some(self.capabilities()),
                initial_model: None,
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::default(),
            })
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        self.calls().shutdowns += 1;
        Box::pin(async {})
    }
}

struct Session {
    driver: Factory,
    tx: Tx,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.driver.calls().released += 1;
    }
}

impl api::HarnessSessionHandle for Session {
    fn prompt(&self, text: &str, ids: &[String]) -> ResultFut<'_> {
        assert!(ids.is_empty());
        let facts = text == "dreg-body-S71";
        let (n, hold) = {
            let mut calls = self.driver.calls();
            calls.inputs.push(text.into());
            (calls.inputs.len(), std::mem::take(&mut calls.pause))
        };
        Box::pin(async move {
            self.tx
                .send(Frame::TurnStarted {
                    native_turn_id: format!("turn-{n}"),
                })
                .await
                .map_err(|_| DriverError::InternalUnavailable)?;
            if facts {
                self.tx
                    .send(Frame::Delta {
                        background: false,
                        display: Some(Box::new(api::DisplayFacts {
                            call_id: Some("dreg-native-S72".into()),
                            category: Some("command".into()),
                            input: Some("dreg-input-S73".into()),
                            output: Some("dreg-output-S74".into()),
                            target: Some("dreg-command-S75".into()),
                            ..Default::default()
                        })),
                        item_key: format!("tool-{n}"),
                        subagent_session_id: None,
                        kind: api::TimelineItemKind::ToolCall,
                        is_complete: true,
                        merge_mode: api::DeltaMergeMode::Replace,
                        text_delta: Some("dreg-summary-S76".into()),
                    })
                    .await
                    .map_err(|_| DriverError::InternalUnavailable)?;
            }
            if hold {
                assert!(
                    self.driver
                        .calls()
                        .pending
                        .replace(self.tx.clone())
                        .is_none()
                );
                Ok(())
            } else {
                self.driver.finish(&self.tx).await
            }
        })
    }

    fn cancel(&self) -> ResultFut<'_> {
        self.driver.calls().cancelled += 1;
        Box::pin(async { Ok(()) })
    }

    fn shutdown(&self) -> ResultFut<'_> {
        self.driver.calls().closed += 1;
        Box::pin(async { Ok(()) })
    }
}
