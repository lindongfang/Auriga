//! L3 会话泵纯计时状态机 `TurnIdleWatchdog`（覆盖 `await_turn` 与 `drain_foreground`）。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::TurnIdleWarningPayload;
use auriga_harness_driver::DriverError;
use tokio::time::Instant;

/// 活跃回合静默软提示默认阈值（10 分钟 / 600 秒，D8）。
pub const DEFAULT_TURN_IDLE_WARNING_THRESHOLD: Duration = Duration::from_secs(600);

/// 看门狗定时器到期时的裁决结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WatchdogDeadlineOutcome {
    /// 静默满阈值：发射一次内存态软提示，不终止活跃回合、不强杀进程。
    SoftIdleWarning(TurnIdleWarningPayload),
    /// 显式配置的有限审批超时（`approval_timeout = Some(...)`）到期：返回致命超时错误。
    FatalApprovalTimeout(DriverError),
    /// 当前未处于武装状态（如已审批挂起或已发射软提示等待新输出），调用方忽略即可。
    Noop,
}

/// 看门狗状态变更是否触发软提示消退。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchdogWarningTransition {
    /// 此前无活跃软提示，无需发射消退事件。
    Unchanged,
    /// 此前已发射软提示，现因新输出或待决审批/提问挂起而消退。
    Cleared,
}

/// 会话级回合流式空闲软提示与审批超时状态机。
///
/// 职责边界：仅负责计时窗口转换（静默软提示 / 审批挂起 / 审批有限超时）；
/// 会话归属校验由调用方在进入 [`Self::reset_on_activity`] 前完成，以隔离外部噪声。
#[derive(Clone, Debug)]
pub struct TurnIdleWatchdog {
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    pending_approvals: usize,
    idle_started_at: Instant,
    deadline: Instant,
    warning_active: bool,
}

impl TurnIdleWatchdog {
    /// 构建看门狗并同步初始在途待决权限审批数量。
    #[must_use]
    pub fn new(
        turn_idle_timeout: Duration,
        approval_timeout: Option<Duration>,
        initial_pending_approvals: usize,
    ) -> Self {
        Self::new_at(
            turn_idle_timeout,
            approval_timeout,
            initial_pending_approvals,
            Instant::now(),
        )
    }

    /// 使用默认 10 分钟（`600s`）静默软提示阈值构建看门狗。
    #[must_use]
    pub fn with_default_threshold(
        approval_timeout: Option<Duration>,
        initial_pending_approvals: usize,
    ) -> Self {
        Self::new(
            DEFAULT_TURN_IDLE_WARNING_THRESHOLD,
            approval_timeout,
            initial_pending_approvals,
        )
    }

    fn new_at(
        turn_idle_timeout: Duration,
        approval_timeout: Option<Duration>,
        initial_pending_approvals: usize,
        now: Instant,
    ) -> Self {
        let deadline = if initial_pending_approvals > 0
            && let Some(app_timeout) = approval_timeout
        {
            now + app_timeout
        } else {
            now + turn_idle_timeout
        };
        Self {
            turn_idle_timeout,
            approval_timeout,
            pending_approvals: initial_pending_approvals,
            idle_started_at: now,
            deadline,
            warning_active: false,
        }
    }

    /// 当且仅当存在合法在途审批且未配置有限审批超时（`approval_timeout == None`）时挂起计时。
    #[must_use]
    pub const fn is_suspended(&self) -> bool {
        self.approval_timeout.is_none() && self.pending_approvals > 0
    }

    /// 当前是否已发射静默软提示且尚未因新输出或挂起而消退。
    #[must_use]
    pub const fn is_warning_active(&self) -> bool {
        self.warning_active
    }

    /// 返回当前定时器是否处于武装等待状态。
    ///
    /// 处于 `approval_timeout == None` 审批挂起态或已发射软提示等待新输出期间均返回 `false`，
    /// 以避免调用方在 `tokio::select!` 中对已过期的 `Sleep` 分支反复忙等空转。
    #[must_use]
    pub const fn is_timer_armed(&self) -> bool {
        if self.pending_approvals > 0 {
            self.approval_timeout.is_some()
        } else {
            !self.warning_active
        }
    }

    /// 返回当前生效的定时器截止时间；处于未武装态时返回 `None`。
    #[must_use]
    pub const fn active_deadline(&self) -> Option<Instant> {
        if self.is_timer_armed() {
            Some(self.deadline)
        } else {
            None
        }
    }

    /// 返回绑定 `tokio::time::Sleep` 使用的截止时间（未武装态由上层通过 `is_timer_armed()` 禁用分支）。
    #[must_use]
    pub const fn sleep_deadline(&self) -> Instant {
        self.deadline
    }

    /// 在确认收到归属当前会话树（根或已登记子会话）的流式进展后重置空闲计时。
    ///
    /// 若当前已处于静默软提示态，返回 [`WatchdogWarningTransition::Cleared`] 供调用方发出消退事件；
    /// 若当前处于审批有限超时期间（`pending_approvals > 0`），不延长审批超时上限。
    pub fn reset_on_activity(&mut self) -> WatchdogWarningTransition {
        self.reset_on_activity_at(Instant::now())
    }

    fn reset_on_activity_at(&mut self, now: Instant) -> WatchdogWarningTransition {
        let transition = if self.warning_active {
            self.warning_active = false;
            WatchdogWarningTransition::Cleared
        } else {
            WatchdogWarningTransition::Unchanged
        };
        if self.pending_approvals == 0 {
            self.idle_started_at = now;
            self.deadline = now + self.turn_idle_timeout;
        }
        transition
    }

    /// 同步最新的在途待决权限审批/提问总数并按状态迁移调整截止窗口。
    pub fn sync_pending_approvals(&mut self, count: usize) -> WatchdogWarningTransition {
        self.sync_pending_approvals_at(count, Instant::now())
    }

    fn sync_pending_approvals_at(
        &mut self,
        count: usize,
        now: Instant,
    ) -> WatchdogWarningTransition {
        let prev = self.pending_approvals;
        self.pending_approvals = count;
        match (prev, count) {
            (0, 1..) => {
                let transition = if self.warning_active {
                    self.warning_active = false;
                    WatchdogWarningTransition::Cleared
                } else {
                    WatchdogWarningTransition::Unchanged
                };
                if let Some(app_timeout) = self.approval_timeout {
                    self.deadline = now + app_timeout;
                }
                transition
            }
            (1.., 0) => {
                let transition = if self.warning_active {
                    self.warning_active = false;
                    WatchdogWarningTransition::Cleared
                } else {
                    WatchdogWarningTransition::Unchanged
                };
                // 在途审批归零后始终按完整 turn_idle_timeout 重新起算。
                self.idle_started_at = now;
                self.deadline = now + self.turn_idle_timeout;
                transition
            }
            _ => WatchdogWarningTransition::Unchanged,
        }
    }

    /// 当定时器分支触发时计算软提示或有限审批超时裁决结果。
    #[must_use]
    pub fn on_deadline_elapsed(&mut self) -> WatchdogDeadlineOutcome {
        self.on_deadline_elapsed_at(Instant::now(), current_unix_ms())
    }

    fn on_deadline_elapsed_at(
        &mut self,
        now: Instant,
        triggered_at_ms: i64,
    ) -> WatchdogDeadlineOutcome {
        if !self.is_timer_armed() {
            return WatchdogDeadlineOutcome::Noop;
        }
        if self.pending_approvals > 0 && self.approval_timeout.is_some() {
            return WatchdogDeadlineOutcome::FatalApprovalTimeout(DriverError::Timeout {
                operation: "ACP 权限审批超时",
            });
        }
        self.warning_active = true;
        let effective = now
            .saturating_duration_since(self.idle_started_at)
            .max(self.turn_idle_timeout);
        let idle_secs = effective.as_secs().max(1);
        WatchdogDeadlineOutcome::SoftIdleWarning(TurnIdleWarningPayload {
            idle_secs,
            triggered_at_ms,
        })
    }

    /// 生成对应的超时错误（供尚未迁移至软提示的 `codex_app_server_backend` 暂用，待 `#426` 迁移后清理）。
    #[must_use]
    pub const fn timeout_error(&self, is_drain_foreground: bool) -> DriverError {
        let operation = if self.pending_approvals > 0 && self.approval_timeout.is_some() {
            "ACP 权限审批超时"
        } else if is_drain_foreground {
            "ACP 上一轮前台空闲超时"
        } else {
            "ACP 回合空闲超时"
        };
        DriverError::Timeout { operation }
    }
}

fn current_unix_ms() -> i64 {
    let Ok(elapsed) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return 0;
    };
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn watchdog_handles_none_suspension_finite_approval_timeout_and_reset() {
        let idle = Duration::from_secs(5);
        let mut wd_suspend = TurnIdleWatchdog::new(idle, None, 0);
        assert!(!wd_suspend.is_suspended());
        assert!(wd_suspend.is_timer_armed());
        assert!(wd_suspend.active_deadline().is_some());

        // 0 -> 1 挂起；1 -> 0 按完整 idle 重起算。
        assert_eq!(
            wd_suspend.sync_pending_approvals(1),
            WatchdogWarningTransition::Unchanged
        );
        assert!(wd_suspend.is_suspended());
        assert!(!wd_suspend.is_timer_armed());
        assert!(wd_suspend.active_deadline().is_none());

        let before_clear = Instant::now();
        assert_eq!(
            wd_suspend.sync_pending_approvals(0),
            WatchdogWarningTransition::Unchanged
        );
        assert!(!wd_suspend.is_suspended());
        assert!(wd_suspend.is_timer_armed());
        let after_deadline = wd_suspend.active_deadline().expect("active deadline");
        assert!(after_deadline >= before_clear + Duration::from_secs(4));

        // 初始已有在途审批（如 ACP-INT-03 紧邻审批）立即进入对应状态。
        let wd_init_susp = TurnIdleWatchdog::new(idle, None, 2);
        assert!(wd_init_susp.is_suspended());
        assert!(!wd_init_susp.is_timer_armed());

        // 配置 Some(dur) 有限审批超时：0 -> 1 切换为短审批超时，归零恢复 idle。
        let short_app = Duration::from_millis(80);
        let mut wd_finite = TurnIdleWatchdog::new(idle, Some(short_app), 0);
        wd_finite.sync_pending_approvals(1);
        assert!(!wd_finite.is_suspended());
        assert!(wd_finite.is_timer_armed());
        let app_deadline = wd_finite
            .active_deadline()
            .expect("finite approval deadline");
        assert!(app_deadline <= Instant::now() + Duration::from_millis(120));
        assert!(matches!(
            wd_finite.on_deadline_elapsed(),
            WatchdogDeadlineOutcome::FatalApprovalTimeout(DriverError::Timeout {
                operation: "ACP 权限审批超时"
            })
        ));

        // 归零后恢复完整 idle 窗口。
        wd_finite.sync_pending_approvals(0);
        let restored = wd_finite.active_deadline().expect("restored idle deadline");
        assert!(restored > Instant::now() + Duration::from_secs(4));
    }

    #[test]
    fn watchdog_virtual_clock_boundaries_and_suspension_reset() {
        // 1. 活跃进展精确推进空闲看门狗截止时间，静默至边界前未到期、满窗口精确到期。
        let idle = Duration::from_secs(5);
        let t0 = Instant::now();
        let mut wd = TurnIdleWatchdog::new_at(idle, None, 0, t0);
        let t1 = t0 + Duration::from_secs(4);
        assert!(wd.active_deadline().is_some_and(|d| d > t1));

        assert_eq!(
            wd.reset_on_activity_at(t1),
            WatchdogWarningTransition::Unchanged
        );
        let t2 = t1 + Duration::from_secs(4);
        assert!(
            wd.active_deadline().is_some_and(|d| d > t2),
            "活跃重置后第 4 秒不应提前到期"
        );
        let t3 = t1 + idle;
        assert_eq!(wd.active_deadline(), Some(t3));
        assert!(
            wd.active_deadline().is_some_and(|d| d <= t3),
            "持续静默满 5 秒后应精确到期"
        );

        // 2. approval_timeout = None：多审批挂起跨越 10x idle 不触发，归零按完整 idle 重算。
        let mut wd_susp = TurnIdleWatchdog::new_at(idle, None, 0, t0);
        wd_susp.sync_pending_approvals_at(1, t0 + Duration::from_secs(1));
        wd_susp.sync_pending_approvals_at(2, t0 + Duration::from_secs(2));
        assert!(wd_susp.is_suspended());
        assert!(wd_susp.active_deadline().is_none());

        let t_long = t0 + Duration::from_secs(50);
        wd_susp.sync_pending_approvals_at(1, t_long);
        assert!(wd_susp.is_suspended(), "多审批仅解除 1 条时仍应维持挂起");
        assert!(wd_susp.active_deadline().is_none());

        wd_susp.sync_pending_approvals_at(0, t_long);
        assert!(!wd_susp.is_suspended());
        assert_eq!(wd_susp.active_deadline(), Some(t_long + idle));
        assert!(
            wd_susp
                .active_deadline()
                .is_some_and(|d| d > t_long + Duration::from_secs(4)),
            "审批归零后必须按完整 5s idle 重算"
        );

        // 3. approval_timeout = Some(2s)：reset_on_activity 不延长审批上限，归零恢复 idle。
        let app_dur = Duration::from_secs(2);
        let mut wd_finite = TurnIdleWatchdog::new_at(idle, Some(app_dur), 0, t0);
        let t_req = t0 + Duration::from_secs(1);
        wd_finite.sync_pending_approvals_at(1, t_req);
        assert_eq!(wd_finite.active_deadline(), Some(t_req + app_dur));

        wd_finite.reset_on_activity_at(t_req + Duration::from_secs(1));
        assert!(matches!(
            wd_finite.on_deadline_elapsed_at(t_req + app_dur, 1_796_401_000_000),
            WatchdogDeadlineOutcome::FatalApprovalTimeout(DriverError::Timeout {
                operation: "ACP 权限审批超时"
            })
        ));
        assert_eq!(
            wd_finite.active_deadline(),
            Some(t_req + app_dur),
            "在途审批期间活跃消息不得延长有限审批超时上限"
        );

        let t_clear = t_req + Duration::from_secs(1);
        wd_finite.sync_pending_approvals_at(0, t_clear);
        assert_eq!(wd_finite.active_deadline(), Some(t_clear + idle));
        assert!(
            wd_finite
                .active_deadline()
                .is_some_and(|d| d > t_clear + Duration::from_secs(4)),
            "有限审批归零后应恢复完整 idle 窗口"
        );
    }

    #[test]
    fn watchdog_default_threshold_and_soft_warning_lifecycle() {
        assert_eq!(
            DEFAULT_TURN_IDLE_WARNING_THRESHOLD,
            Duration::from_secs(600)
        );

        let wd_default = TurnIdleWatchdog::with_default_threshold(None, 0);
        assert!(wd_default.is_timer_armed());
        assert!(!wd_default.is_warning_active());
        let default_deadline = wd_default.active_deadline().expect("default deadline");
        assert!(default_deadline >= wd_default.idle_started_at + Duration::from_secs(600));

        let idle = Duration::from_secs(600);
        let t0 = Instant::now();
        let mut wd = TurnIdleWatchdog::new_at(idle, None, 0, t0);

        // 1. 静默满 600s 发射一次软提示，并撤防定时器避免 select 忙等。
        let t_warn = t0 + Duration::from_secs(600);
        assert_eq!(
            wd.on_deadline_elapsed_at(t_warn, 1_796_401_000_000),
            WatchdogDeadlineOutcome::SoftIdleWarning(TurnIdleWarningPayload {
                idle_secs: 600,
                triggered_at_ms: 1_796_401_000_000,
            })
        );
        assert!(wd.is_warning_active());
        assert!(!wd.is_timer_armed());
        assert!(wd.active_deadline().is_none());
        assert_eq!(
            wd.on_deadline_elapsed_at(t_warn + Duration::from_secs(10), 1_796_401_010_000),
            WatchdogDeadlineOutcome::Noop,
            "已发射软提示后重复触发不得重复发射或返回致命错误"
        );

        // 2. 收到新输出后立即消退软提示并重新武装。
        let t_activity = t_warn + Duration::from_secs(15);
        assert_eq!(
            wd.reset_on_activity_at(t_activity),
            WatchdogWarningTransition::Cleared
        );
        assert!(!wd.is_warning_active());
        assert!(wd.is_timer_armed());
        assert_eq!(wd.active_deadline(), Some(t_activity + idle));

        // 3. 再次静默满阈值可再次触发软提示，进入待决审批时自动消退并挂起。
        let t_warn_2 = t_activity + idle;
        assert_eq!(
            wd.on_deadline_elapsed_at(t_warn_2, 1_796_401_615_000),
            WatchdogDeadlineOutcome::SoftIdleWarning(TurnIdleWarningPayload {
                idle_secs: 600,
                triggered_at_ms: 1_796_401_615_000,
            })
        );
        assert_eq!(
            wd.sync_pending_approvals_at(1, t_warn_2 + Duration::from_secs(2)),
            WatchdogWarningTransition::Cleared
        );
        assert!(!wd.is_warning_active());
        assert!(wd.is_suspended());
        assert!(!wd.is_timer_armed());
        assert_eq!(
            wd.on_deadline_elapsed_at(t_warn_2 + Duration::from_secs(30), 1_796_401_645_000),
            WatchdogDeadlineOutcome::Noop
        );

        // 4. 审批归零后重新按完整阈值起算。
        let t_resume = t_warn_2 + Duration::from_secs(35);
        assert_eq!(
            wd.sync_pending_approvals_at(0, t_resume),
            WatchdogWarningTransition::Unchanged
        );
        assert!(wd.is_timer_armed());
        assert_eq!(wd.active_deadline(), Some(t_resume + idle));
    }
}
