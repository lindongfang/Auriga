//! L3 会话泵纯计时状态机 `TurnIdleWatchdog`（覆盖 `await_turn` 与 `drain_foreground`）。

use std::time::Duration;

use auriga_harness_driver::DriverError;
use tokio::time::Instant;

/// 会话级回合流式空闲与审批超时状态机。
///
/// 职责边界：仅负责计时窗口转换（空闲计时 / 审批挂起 / 审批有限超时）；
/// 会话归属校验由调用方在进入 [`Self::reset_on_activity`] 前完成，以隔离外部噪声。
#[derive(Clone, Debug)]
pub struct TurnIdleWatchdog {
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    pending_approvals: usize,
    deadline: Instant,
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
            deadline,
        }
    }

    /// 当且仅当存在合法在途审批且未配置有限审批超时（`approval_timeout == None`）时挂起计时。
    #[must_use]
    pub const fn is_suspended(&self) -> bool {
        self.approval_timeout.is_none() && self.pending_approvals > 0
    }

    /// 返回当前生效的定时器截止时间；处于审批挂起态时返回 `None`。
    #[must_use]
    pub const fn active_deadline(&self) -> Option<Instant> {
        if self.is_suspended() {
            None
        } else {
            Some(self.deadline)
        }
    }

    /// 返回绑定 `tokio::time::Sleep` 使用的截止时间（挂起态由上层通过 `!is_suspended()` 禁用分支）。
    #[must_use]
    pub const fn sleep_deadline(&self) -> Instant {
        self.deadline
    }

    /// 在确认收到归属当前会话树（根或已登记子会话）的流式进展后重置空闲计时。
    ///
    /// 若当前处于审批有限超时期间（`pending_approvals > 0`），不延长审批超时上限。
    pub fn reset_on_activity(&mut self) {
        self.reset_on_activity_at(Instant::now());
    }

    fn reset_on_activity_at(&mut self, now: Instant) {
        if self.pending_approvals == 0 {
            self.deadline = now + self.turn_idle_timeout;
        }
    }

    /// 同步最新的在途待决权限审批总数并按状态迁移调整截止窗口。
    pub fn sync_pending_approvals(&mut self, count: usize) {
        self.sync_pending_approvals_at(count, Instant::now());
    }

    fn sync_pending_approvals_at(&mut self, count: usize, now: Instant) {
        let prev = self.pending_approvals;
        self.pending_approvals = count;
        match (prev, count) {
            (0, 1..) => {
                if let Some(app_timeout) = self.approval_timeout {
                    self.deadline = now + app_timeout;
                }
            }
            (1.., 0) => {
                // 在途审批归零后始终按完整 turn_idle_timeout 重新起算。
                self.deadline = now + self.turn_idle_timeout;
            }
            _ => {}
        }
    }

    /// 生成对应的超时错误。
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn watchdog_handles_none_suspension_finite_approval_timeout_and_reset() {
        let idle = Duration::from_secs(5);
        let mut wd_suspend = TurnIdleWatchdog::new(idle, None, 0);
        assert!(!wd_suspend.is_suspended());
        assert!(wd_suspend.active_deadline().is_some());

        // 0 -> 1 挂起；1 -> 0 按完整 idle 重起算。
        wd_suspend.sync_pending_approvals(1);
        assert!(wd_suspend.is_suspended());
        assert!(wd_suspend.active_deadline().is_none());

        let before_clear = Instant::now();
        wd_suspend.sync_pending_approvals(0);
        assert!(!wd_suspend.is_suspended());
        let after_deadline = wd_suspend.active_deadline().expect("active deadline");
        assert!(after_deadline >= before_clear + Duration::from_secs(4));

        // 初始已有在途审批（如 ACP-INT-03 紧邻审批）立即进入对应状态。
        let wd_init_susp = TurnIdleWatchdog::new(idle, None, 2);
        assert!(wd_init_susp.is_suspended());

        // 配置 Some(dur) 有限审批超时：0 -> 1 切换为短审批超时，归零恢复 idle。
        let short_app = Duration::from_millis(80);
        let mut wd_finite = TurnIdleWatchdog::new(idle, Some(short_app), 0);
        wd_finite.sync_pending_approvals(1);
        assert!(!wd_finite.is_suspended());
        let app_deadline = wd_finite
            .active_deadline()
            .expect("finite approval deadline");
        assert!(app_deadline <= Instant::now() + Duration::from_millis(120));
        assert!(matches!(
            wd_finite.timeout_error(false),
            DriverError::Timeout {
                operation: "ACP 权限审批超时"
            }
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

        wd.reset_on_activity_at(t1);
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
            wd_finite.timeout_error(false),
            DriverError::Timeout {
                operation: "ACP 权限审批超时"
            }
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
}
