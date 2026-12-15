//! 单库下一笔受控认领的时序证据。仅在测试构建启用，只记录阶段和测试时钟。
use super::{Arc, Duration, Mutex, TranscriptStore, TrySendError, WriteCmd, mpsc};
use std::sync::Condvar;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Submitted,
    Full,
    Queued,
    Received,
    Checked,
    Prepared,
    Won,
    Committed,
    CommitFailed,
    Rejected,
}

#[derive(Default)]
struct State {
    steps: Vec<Step>,
    hold: Option<Step>,
    expired: bool,
    at_deadline: bool,
    clock: Option<i64>,
    check_time: Option<i64>,
    decided_at: Option<i64>,
}

/// 每次只挂接一笔认领，不读取实际输入或主体。
pub struct Probe {
    state: Mutex<State>,
    resumed: Condvar,
}

impl Probe {
    pub(super) fn mark(&self, step: Step) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if step == Step::Full && state.steps.contains(&step) {
            return;
        }
        state.steps.push(step);
        if state.hold == Some(step)
            && let Ok((mut state, timeout)) =
                self.resumed
                    .wait_timeout_while(state, Duration::from_secs(8), |s| s.hold == Some(step))
            && timeout.timed_out()
        {
            state.expired = true;
        }
    }

    pub fn resume(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.hold = None;
            self.resumed.notify_all();
        }
    }

    /// 只控制本笔认领的绝对时间，不改变宿主、其他请求或单调时钟。
    pub fn set_time(&self, now_ms: i64) {
        if let Ok(mut state) = self.state.lock() {
            state.clock = Some(now_ms);
        }
    }

    /// 仅在本批争取提交资格时，把写方读数固定为原单调期限。
    pub fn at_deadline(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.at_deadline = true;
        }
    }

    pub(super) fn commit_time(&self, deadline: std::time::Instant) -> std::time::Instant {
        if self.state.lock().is_ok_and(|s| s.at_deadline) {
            deadline
        } else {
            std::time::Instant::now()
        }
    }

    pub(super) fn sample(&self, now: i64, deciding: bool) -> i64 {
        let Ok(mut state) = self.state.lock() else {
            return now;
        };
        let at = state.clock.unwrap_or(now);
        if deciding {
            state.decided_at = Some(at);
        } else {
            state.check_time = Some(at);
        }
        at
    }

    #[must_use]
    pub fn times(&self) -> (Option<i64>, Option<i64>) {
        self.state
            .lock()
            .map(|s| (s.check_time, s.decided_at))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn steps(&self) -> Vec<Step> {
        self.state
            .lock()
            .map(|s| s.steps.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn timed_out(&self) -> bool {
        self.state.lock().map_or(true, |s| s.expired)
    }
}

impl TranscriptStore {
    /// 仅本库下一笔受控认领使用此观察器，旧的显式时间调用不受影响。
    #[must_use]
    pub fn observe_claim(&self, hold: Option<Step>) -> Arc<Probe> {
        let probe = Arc::new(Probe {
            state: Mutex::new(State {
                hold,
                ..State::default()
            }),
            resumed: Condvar::new(),
        });
        if let Ok(mut slot) = self.next_claim.lock() {
            *slot = Some(Arc::clone(&probe));
        }
        probe
    }

    /// 测试先暂停写线程，再用无内容的刷新命令占满真实队列。
    #[must_use]
    pub fn fill_paused_queue(&self) -> usize {
        let Some(sender) = self.tx.lock().ok().and_then(|tx| tx.clone()) else {
            return 0;
        };
        for sent in 0..=4096 {
            let (reply, _) = mpsc::sync_channel(1);
            match sender.try_send(WriteCmd::FlushPendingKeepDirty { reply }) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => return sent,
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
        0
    }
}
