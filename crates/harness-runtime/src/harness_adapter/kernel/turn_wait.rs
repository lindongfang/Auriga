//! Shared timing and control signals for a single active wait phase.

use std::future::pending;
use std::pin::Pin;
use std::time::Duration;

use crate::model::HarnessStreamEvent;
use auriga_harness_protocol::DriverError;
use tokio::sync::watch;
use tokio::time::{Instant, Sleep, sleep_until};

use super::watchdog::{TurnIdleWatchdog, WatchdogDeadlineOutcome, WatchdogWarningTransition};

pub(crate) struct ActiveTurnWatchdog {
    watchdog: TurnIdleWatchdog,
    idle_sleep: Pin<Box<Sleep>>,
}

impl ActiveTurnWatchdog {
    pub(crate) fn new(
        idle_timeout: Duration,
        approval_timeout: Option<Duration>,
        pending_interactions: &mut watch::Receiver<usize>,
    ) -> Self {
        let watchdog = TurnIdleWatchdog::new(
            idle_timeout,
            approval_timeout,
            *pending_interactions.borrow_and_update(),
        );
        let idle_sleep = Box::pin(sleep_until(watchdog.sleep_deadline()));
        Self {
            watchdog,
            idle_sleep,
        }
    }

    pub(crate) async fn wait(&mut self) {
        if self.watchdog.is_timer_armed() {
            self.idle_sleep.as_mut().await;
        } else {
            pending::<()>().await;
        }
    }

    pub(crate) async fn activity(
        &mut self,
        emit: impl AsyncFnOnce(HarnessStreamEvent) -> bool,
    ) -> bool {
        let transition = self.watchdog.reset_on_activity();
        self.apply_transition(transition, emit).await
    }

    pub(crate) async fn pending_interactions(
        &mut self,
        count: usize,
        emit: impl AsyncFnOnce(HarnessStreamEvent) -> bool,
    ) -> bool {
        let transition = self.watchdog.sync_pending_approvals(count);
        self.apply_transition(transition, emit).await
    }

    async fn apply_transition(
        &mut self,
        transition: WatchdogWarningTransition,
        emit: impl AsyncFnOnce(HarnessStreamEvent) -> bool,
    ) -> bool {
        self.idle_sleep
            .as_mut()
            .reset(self.watchdog.sleep_deadline());
        if transition == WatchdogWarningTransition::Cleared {
            emit(HarnessStreamEvent::TurnIdleWarningCleared).await
        } else {
            true
        }
    }

    pub(crate) async fn emit_deadline(
        &mut self,
        log_message: &str,
        emit: impl AsyncFnOnce(HarnessStreamEvent) -> bool,
    ) -> Result<bool, DriverError> {
        match self.watchdog.on_deadline_elapsed() {
            WatchdogDeadlineOutcome::SoftIdleWarning(warning) => {
                tracing::debug!(idle_secs = warning.idle_secs, "{log_message}");
                Ok(emit(HarnessStreamEvent::TurnIdleWarning { warning }).await)
            }
            WatchdogDeadlineOutcome::FatalApprovalTimeout(error) => Err(error),
            WatchdogDeadlineOutcome::Noop => Ok(true),
        }
    }
}

pub(crate) enum TurnWaitSignal<E> {
    PendingInteractions(usize),
    WatchChanged,
    CancelExpired(E),
}

pub(crate) struct TurnWaitSignals {
    pending_open: bool,
    cancel_open: bool,
    cancel_baseline: u64,
    grace_timeout: Duration,
    grace_deadline: Option<Instant>,
}

impl TurnWaitSignals {
    pub(crate) fn new(
        cancel_baseline: u64,
        grace_timeout: Duration,
        cancel: &mut watch::Receiver<u64>,
    ) -> Self {
        let mut signals = Self {
            pending_open: true,
            cancel_open: true,
            cancel_baseline,
            grace_timeout,
            grace_deadline: None,
        };
        signals.observe_cancel(*cancel.borrow_and_update(), Instant::now());
        signals
    }

    fn observe_cancel(&mut self, sequence: u64, now: Instant) {
        if self.grace_deadline.is_none() && sequence != self.cancel_baseline {
            self.grace_deadline = Some(now + self.grace_timeout);
        }
    }

    /// Only this group of control signals has identical priority in both drivers.
    /// The caller decides where to poll the group relative to protocol events and stop.
    pub(crate) async fn next<E>(
        &mut self,
        pending_interactions: &mut watch::Receiver<usize>,
        cancel: &mut watch::Receiver<u64>,
        on_cancel_expired: impl FnOnce() -> E,
    ) -> TurnWaitSignal<E> {
        let grace_deadline = self.grace_deadline;
        tokio::select! {
            biased;
            changed = pending_interactions.changed(), if self.pending_open => {
                if changed.is_ok() {
                    TurnWaitSignal::PendingInteractions(*pending_interactions.borrow_and_update())
                } else {
                    self.pending_open = false;
                    TurnWaitSignal::WatchChanged
                }
            }
            changed = cancel.changed(), if grace_deadline.is_none() && self.cancel_open => {
                if changed.is_ok() {
                    self.observe_cancel(*cancel.borrow_and_update(), Instant::now());
                } else {
                    self.cancel_open = false;
                }
                TurnWaitSignal::WatchChanged
            }
            () = wait_for_grace(grace_deadline) => TurnWaitSignal::CancelExpired(on_cancel_expired()),
        }
    }
}

async fn wait_for_grace(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        sleep_until(deadline).await;
    } else {
        pending::<()>().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;

    #[tokio::test]
    async fn turn_control_watchdog_emits_and_clears_without_expiring_the_turn() {
        let idle = Duration::from_secs(10);
        let (_pending_tx, mut pending_rx) = watch::channel(0);
        let mut watchdog = ActiveTurnWatchdog::new(idle, None, &mut pending_rx);
        let mut events = Vec::new();

        tokio::select! {
            biased;
            () = watchdog.wait() => panic!("idle timer fired before its deadline"),
            () = ready(()) => {}
        }
        let past = Instant::now() - Duration::from_secs(1);
        watchdog.idle_sleep.as_mut().reset(past);
        watchdog.wait().await;
        for _ in 0..2 {
            assert!(
                watchdog
                    .emit_deadline("test", async |event| {
                        events.push(event);
                        true
                    })
                    .await
                    .expect("warning is soft")
            );
        }
        assert!(matches!(
            events.as_slice(),
            [HarnessStreamEvent::TurnIdleWarning { .. }]
        ));

        assert!(
            watchdog
                .activity(async |event| {
                    events.push(event);
                    true
                })
                .await
        );
        assert!(matches!(
            events.as_slice(),
            [
                HarnessStreamEvent::TurnIdleWarning { .. },
                HarnessStreamEvent::TurnIdleWarningCleared
            ]
        ));
        let no_event = async |_| -> bool { panic!("pending count must not emit another clear") };
        assert!(watchdog.pending_interactions(2, no_event).await);
        assert!(watchdog.pending_interactions(1, no_event).await);
        watchdog.idle_sleep.as_mut().reset(past);
        tokio::select! {
            biased;
            () = watchdog.wait() => panic!("one pending interaction must still suspend the timer"),
            () = ready(()) => {}
        }
        let before_last_reply = Instant::now();
        assert!(watchdog.pending_interactions(0, no_event).await);
        assert!(watchdog.idle_sleep.deadline() >= before_last_reply + idle);

        // ACP-046：软提示激活态收到待决交互挂起 pending_interactions(1) 必须立即发射
        // TurnIdleWarningCleared，且在待决归零后按完整 turn_idle_timeout 窗口重计时。
        let past_again = Instant::now() - Duration::from_secs(1);
        watchdog.idle_sleep.as_mut().reset(past_again);
        watchdog.wait().await;
        let mut soft_events = Vec::new();
        assert!(
            watchdog
                .emit_deadline("test-acp046", async |ev| {
                    soft_events.push(ev);
                    true
                })
                .await
                .expect("soft warning emitted")
        );
        assert!(matches!(
            soft_events.as_slice(),
            [HarnessStreamEvent::TurnIdleWarning { .. }]
        ));
        assert!(
            watchdog
                .pending_interactions(1, async |ev| {
                    soft_events.push(ev);
                    true
                })
                .await
        );
        assert!(matches!(
            soft_events.as_slice(),
            [
                HarnessStreamEvent::TurnIdleWarning { .. },
                HarnessStreamEvent::TurnIdleWarningCleared
            ]
        ));
        let before_clear_reset = Instant::now();
        assert!(
            watchdog
                .pending_interactions(0, async |_| panic!("归零不得重复发射清除"))
                .await
        );
        assert!(watchdog.idle_sleep.deadline() >= before_clear_reset + idle);
    }

    #[tokio::test]
    async fn turn_control_grace_keeps_first_deadline_and_delivers_final_watch_value() {
        let grace = Duration::from_secs(20);
        let (pending_tx, mut pending_rx) = watch::channel(0);
        let (cancel_tx, mut cancel_rx) = watch::channel(5);
        let mut signals = TurnWaitSignals::new(5, grace, &mut cancel_rx);
        assert_eq!(signals.grace_deadline, None);
        let before_cancel = Instant::now();
        pending_tx.send(1).expect("pending receiver");
        cancel_tx.send(6).expect("cancel receiver");
        drop(pending_tx);
        drop(cancel_tx);

        assert!(matches!(
            signals.next(&mut pending_rx, &mut cancel_rx, || ()).await,
            TurnWaitSignal::PendingInteractions(1)
        ));
        // The unread value and subsequent closure are separate watch observations.
        assert!(matches!(
            signals.next(&mut pending_rx, &mut cancel_rx, || ()).await,
            TurnWaitSignal::WatchChanged
        ));
        assert!(!signals.pending_open);
        assert!(matches!(
            signals.next(&mut pending_rx, &mut cancel_rx, || ()).await,
            TurnWaitSignal::WatchChanged
        ));
        let deadline = signals
            .grace_deadline
            .expect("last unseen cancel arms grace");
        assert!(deadline >= before_cancel + grace);
        assert!(deadline <= Instant::now() + grace);
        signals.observe_cancel(7, deadline - Duration::from_secs(1));
        assert_eq!(signals.grace_deadline, Some(deadline));
        tokio::select! {
            biased;
            _ = signals.next(&mut pending_rx, &mut cancel_rx, || ()) => {
                panic!("armed grace must ignore a closed watch until expiry");
            }
            () = ready(()) => {}
        }
        signals.grace_deadline = Some(Instant::now() - Duration::from_secs(1));
        assert!(matches!(
            signals
                .next(&mut pending_rx, &mut cancel_rx, || "local cleanup")
                .await,
            TurnWaitSignal::CancelExpired("local cleanup")
        ));

        let already_cancelled = TurnWaitSignals::new(5, grace, &mut cancel_rx);
        assert!(already_cancelled.grace_deadline.is_some());
        let mut unchanged = TurnWaitSignals::new(6, grace, &mut cancel_rx);
        assert!(matches!(
            unchanged.next(&mut pending_rx, &mut cancel_rx, || ()).await,
            TurnWaitSignal::WatchChanged
        ));
        assert!(matches!(
            unchanged.next(&mut pending_rx, &mut cancel_rx, || ()).await,
            TurnWaitSignal::WatchChanged
        ));
        assert!(!unchanged.pending_open && !unchanged.cancel_open);
        assert_eq!(unchanged.grace_deadline, None);
        tokio::select! {
            biased;
            _ = unchanged.next(&mut pending_rx, &mut cancel_rx, || ()) => {
                panic!("closed watches must not spin");
            }
            () = ready(()) => {}
        }
    }
}
