//! 节点级共享守护进程（`SharedServer`）拓扑参数归一化与窄生命周期契约。
//!
//! 严格遵循“三次法则”：单飞建连、代际热切、`Draining` 排空与空置休眠协程在第二个
//! 共享守护原生驱动落地前继续保留在各驱动内部（避免过早过度泛型化）；本模块沉淀
//! 共享守护与宿主之间的最小共性契约（[`SharedServerDaemon`]、空置休眠阈值归一化与
//! 健康状态映射），待出现第二个真实共享守护驱动时再按真实共性提取通用多路守护池。

use std::time::Duration;

use auriga_control_plane::ports::harness::HarnessConnectionHealth;

use crate::harness_adapter::spi::SharedDaemonIdleSleepOverride;

/// 共享守护全路由空置自动休眠默认阈值（30 分钟 / 1800 秒）。
pub(crate) const DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_mins(30);
/// 防止 `tokio::time::sleep` 内部 `Instant::now() + dur` 溢出 panic 的安全上界（30 天）。
pub(crate) const MAX_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_hours(720);

/// 节点级共享守护进程对外暴露的最小控制与健康观测契约。
pub(crate) trait SharedServerDaemon: Send + Sync {
    /// 返回当前生效的全路由空置自动休眠阈值（`None` 表示已关闭）。
    fn idle_sleep_timeout(&self) -> Option<Duration>;

    /// 判断守护进程是否已进入不可逆停机取消状态。
    fn is_shutting_down(&self) -> bool;

    /// 立即触发守护取消（仅中止在途建连与停机广播）。
    fn cancel_now(&self);
}

/// 将 [`SharedServerDaemon`] 的停机状态映射为统一 [`HarnessConnectionHealth`]。
#[must_use]
pub(crate) fn shared_server_connection_health(
    daemon: &dyn SharedServerDaemon,
) -> HarnessConnectionHealth {
    if daemon.is_shutting_down() {
        HarnessConnectionHealth::Disconnected
    } else {
        HarnessConnectionHealth::Ready
    }
}

/// 归一化空置休眠阈值：`None` 与零时长表示关闭自动休眠，正值钳制至安全上界。
#[must_use]
pub(crate) fn normalize_shared_daemon_idle_sleep_timeout(
    timeout: Option<Duration>,
) -> Option<Duration> {
    match timeout {
        None => None,
        Some(d) if d.is_zero() => None,
        Some(d) => Some(d.min(MAX_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT)),
    }
}

/// 从环境变量字符串解析空置休眠阈值（缺失/空白/非法值安全回退默认 1800s，`"0"` 关闭）。
#[must_use]
pub(crate) fn parse_shared_daemon_idle_sleep_timeout_env(raw: Option<&str>) -> Option<Duration> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Some(DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT);
    };
    let Ok(secs) = raw.parse::<u64>() else {
        return Some(DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT);
    };
    normalize_shared_daemon_idle_sleep_timeout(Some(Duration::from_secs(secs)))
}

/// 依据 [`SharedDaemonIdleSleepOverride`] 与当前生效阈值计算覆盖后的新阈值（`Inherit` 保持原值不变）。
#[must_use]
pub(crate) fn resolve_shared_daemon_idle_sleep_override(
    override_policy: SharedDaemonIdleSleepOverride,
    current: Option<Duration>,
) -> Option<Duration> {
    match override_policy {
        SharedDaemonIdleSleepOverride::Inherit => current,
        SharedDaemonIdleSleepOverride::After(duration) => {
            normalize_shared_daemon_idle_sleep_timeout(Some(duration))
        }
        SharedDaemonIdleSleepOverride::Disabled => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_clamps_and_resolves_shared_server_idle_sleep_overrides() {
        assert_eq!(normalize_shared_daemon_idle_sleep_timeout(None), None);
        assert_eq!(
            normalize_shared_daemon_idle_sleep_timeout(Some(Duration::ZERO)),
            None
        );
        assert_eq!(
            normalize_shared_daemon_idle_sleep_timeout(Some(Duration::from_hours(2000))),
            Some(MAX_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_shared_daemon_idle_sleep_timeout_env(None),
            Some(DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_shared_daemon_idle_sleep_timeout_env(Some("bad")),
            Some(DEFAULT_SHARED_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(parse_shared_daemon_idle_sleep_timeout_env(Some("0")), None);
        assert_eq!(
            parse_shared_daemon_idle_sleep_timeout_env(Some("45")),
            Some(Duration::from_secs(45))
        );
        assert_eq!(
            resolve_shared_daemon_idle_sleep_override(
                SharedDaemonIdleSleepOverride::Inherit,
                Some(Duration::from_secs(99))
            ),
            Some(Duration::from_secs(99))
        );
        assert_eq!(
            resolve_shared_daemon_idle_sleep_override(
                SharedDaemonIdleSleepOverride::After(Duration::ZERO),
                Some(Duration::from_secs(99))
            ),
            None
        );
        assert_eq!(
            resolve_shared_daemon_idle_sleep_override(
                SharedDaemonIdleSleepOverride::Disabled,
                Some(Duration::from_secs(99))
            ),
            None
        );
    }
}
