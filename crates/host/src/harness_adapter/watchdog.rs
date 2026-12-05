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
        let now = Instant::now();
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
        if self.pending_approvals == 0 {
            self.deadline = Instant::now() + self.turn_idle_timeout;
        }
    }

    /// 同步最新的在途待决权限审批总数并按状态迁移调整截止窗口。
    pub fn sync_pending_approvals(&mut self, count: usize) {
        let prev = self.pending_approvals;
        self.pending_approvals = count;
        let now = Instant::now();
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
}
