//! 单库临时附件写队列屏障。仅传递入队、进入写线程、放行三个信号。
use super::{
    Arc, Duration, LeaseScope, Mutex, SyncSender, TranscriptError, TranscriptStore, WriteCmd, mpsc,
};

#[derive(Default)]
pub(super) struct Pending {
    stage: Option<Arc<Probe>>,
    cleanup: Option<Arc<Probe>>,
}

impl Pending {
    fn slot(&mut self, cleanup: bool) -> &mut Option<Arc<Probe>> {
        if cleanup {
            &mut self.cleanup
        } else {
            &mut self.stage
        }
    }
}

pub(super) struct Probe {
    queued: SyncSender<()>,
    entered: SyncSender<()>,
    resume: Mutex<mpsc::Receiver<()>>,
}

pub struct Gate {
    pub queued: mpsc::Receiver<()>,
    pub entered: mpsc::Receiver<()>,
    pub resume: SyncSender<()>,
}

fn pair() -> (Arc<Probe>, Gate) {
    let (queued, queue_rx) = mpsc::sync_channel(1);
    let (entered, entry_rx) = mpsc::sync_channel(1);
    let (resume_tx, resume) = mpsc::sync_channel(1);
    (
        Arc::new(Probe {
            queued,
            entered,
            resume: Mutex::new(resume),
        }),
        Gate {
            queued: queue_rx,
            entered: entry_rx,
            resume: resume_tx,
        },
    )
}

#[cfg(test)]
pub(super) fn observe(scope: &LeaseScope) -> (LeaseScope, Gate) {
    let (probe, gate) = pair();
    let mut watched = scope.clone();
    watched.probe = Some(probe);
    (watched, gate)
}

impl TranscriptStore {
    /// 暂停本库下一笔有组的写入。清理和暂存各占一个独立的观察位置。
    #[doc(hidden)]
    #[must_use]
    pub fn pause_next_lease_write(&self, cleanup: bool) -> Gate {
        let (probe, gate) = pair();
        if let Ok(mut pending) = self.next_lease.lock() {
            pending.slot(cleanup).get_or_insert(probe);
        }
        gate
    }

    pub(super) fn observe_lease_write(
        &self,
        mut cmd: WriteCmd,
    ) -> (WriteCmd, Option<SyncSender<()>>) {
        let (scope, cleanup) = match &mut cmd {
            WriteCmd::StageEphemeralBlob {
                scope: Some(scope), ..
            } => (scope, false),
            WriteCmd::ReleaseOwnerLeases {
                scope: Some(scope), ..
            } => (scope, true),
            _ => return (cmd, None),
        };
        if scope.probe.is_none()
            && let Ok(mut pending) = self.next_lease.lock()
        {
            scope.probe = pending.slot(cleanup).take();
        }
        let signal = scope.probe.as_ref().map(|probe| probe.queued.clone());
        (cmd, signal)
    }
}

pub(super) fn pause_writer(scope: Option<&LeaseScope>) -> Result<(), TranscriptError> {
    if let Some(probe) = scope.and_then(|s| s.probe.as_ref()) {
        probe
            .entered
            .send(())
            .map_err(|_| TranscriptError::StoreClosed)?;
        probe
            .resume
            .lock()
            .map_err(|_| TranscriptError::StoreClosed)?
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| TranscriptError::StoreClosed)?;
    }
    Ok(())
}
