//! 宿主登录环境快照后台异步单次预热、有界按需等待与显式手动重载模块。
//!
//! - 启动阶段立即将预热任务挂入后台任务组并由 `HeadlessHost` 先绑定本机监听；
//! - 常规读取通过读锁零阻塞命中内存快照，并通过 `tokio::sync::Mutex` 串行化首次采集与显式重载；
//! - 单次采集超时或失败仅取消当次采集进程组，不污染后续显式 `reload` 能力；
//! - 当宿主停机取消时置位宿主级取消标志并同步中止在途采集进程组，回退过滤后的当前进程环境。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use auriga_platform::PlatformError;
use auriga_platform::env::{LoginEnvSnapshot, capture_login_shell_env_managed};
use auriga_platform::process::ManagedProcessRegistry;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// 默认登录环境采集有界超时上限。
pub const DEFAULT_LOGIN_ENV_CAPTURE_TIMEOUT: Duration = Duration::from_secs(3);

/// 脱敏登录环境采集回调类型（支持测试注入可控延迟或挂起采集器）。
pub type LoginEnvCaptureFn = Arc<
    dyn Fn(&Arc<ManagedProcessRegistry>, &AtomicBool) -> Result<LoginEnvSnapshot, PlatformError>
        + Send
        + Sync,
>;

struct CachedEnvState {
    snapshot: Option<Arc<LoginEnvSnapshot>>,
    revision: u64,
}

/// 宿主级共享登录环境异步预热、按需收敛与显式重载提供器。
pub struct LoginEnvProvider {
    state: RwLock<CachedEnvState>,
    capture_gate: AsyncMutex<()>,
    active_attempt_cancel: Mutex<Option<Arc<AtomicBool>>>,
    registry: Arc<ManagedProcessRegistry>,
    cancel_flag: Arc<AtomicBool>,
    timeout: Duration,
    capture_fn: LoginEnvCaptureFn,
}

impl std::fmt::Debug for LoginEnvProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (initialized, revision) = self.state.read().map_or((false, 0), |guard| {
            (guard.snapshot.is_some(), guard.revision)
        });
        f.debug_struct("LoginEnvProvider")
            .field("initialized", &initialized)
            .field("revision", &revision)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl LoginEnvProvider {
    /// 构造托管真实采集流程的异步预热提供器。
    #[must_use]
    pub fn managed(
        registry: Arc<ManagedProcessRegistry>,
        cancel_flag: Arc<AtomicBool>,
        timeout: Duration,
    ) -> Self {
        let capture_timeout = timeout;
        Self::with_custom_capture(
            registry,
            cancel_flag,
            timeout,
            Arc::new(move |reg, cancel| {
                capture_login_shell_env_managed(capture_timeout, reg, cancel)
            }),
        )
    }

    /// 以已有登录环境快照直接构造就绪提供器（供同步测试入口零阻塞复用）。
    #[must_use]
    pub fn ready(snapshot: LoginEnvSnapshot) -> Self {
        let snap = Arc::new(snapshot);
        Self {
            state: RwLock::new(CachedEnvState {
                snapshot: Some(Arc::clone(&snap)),
                revision: 1,
            }),
            capture_gate: AsyncMutex::new(()),
            active_attempt_cancel: Mutex::new(None),
            registry: ManagedProcessRegistry::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            timeout: DEFAULT_LOGIN_ENV_CAPTURE_TIMEOUT,
            capture_fn: Arc::new(move |_, _| Ok((*snap).clone())),
        }
    }

    /// 使用自定义采集回调构造提供器（用于延迟、超时与单次调用计数验证）。
    #[must_use]
    pub fn with_custom_capture(
        registry: Arc<ManagedProcessRegistry>,
        cancel_flag: Arc<AtomicBool>,
        timeout: Duration,
        capture_fn: LoginEnvCaptureFn,
    ) -> Self {
        Self {
            state: RwLock::new(CachedEnvState {
                snapshot: None,
                revision: 0,
            }),
            capture_gate: AsyncMutex::new(()),
            active_attempt_cancel: Mutex::new(None),
            registry,
            cancel_flag,
            timeout,
            capture_fn,
        }
    }

    /// 在后台启动一次异步预热任务；当 `shutdown` 触发时置位取消标志加速回收采样进程组。
    #[must_use]
    pub fn spawn_prewarm(self: &Arc<Self>, shutdown: CancellationToken) -> JoinHandle<()> {
        let provider = Arc::clone(self);
        tokio::spawn(async move {
            let provider_for_cancel = Arc::clone(&provider);
            let shutdown_link = shutdown.clone();
            let watcher = tokio::spawn(async move {
                shutdown_link.cancelled().await;
                provider_for_cancel.cancel_active_capture();
            });

            let _ = provider.get_or_capture().await;
            watcher.abort();
        })
    }

    /// 置位宿主级取消标志并同步中止当前在途采集尝试（供停机或外部取消路径调用）。
    pub fn cancel_active_capture(&self) {
        self.cancel_flag.store(true, Ordering::Release);
        if let Ok(guard) = self.active_attempt_cancel.lock()
            && let Some(ref attempt_cancel) = *guard
        {
            attempt_cancel.store(true, Ordering::Release);
        }
    }

    /// 查询当前生效环境快照单调修订号（未初始化时为 `0`）。
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.read().map_or(0, |guard| guard.revision)
    }

    /// 非阻塞只读获取已就绪缓存的登录环境快照（未就绪时返回 `None`，绝不阻塞或触发采集）。
    #[must_use]
    pub fn cached_snapshot(&self) -> Option<Arc<LoginEnvSnapshot>> {
        self.state
            .read()
            .ok()
            .and_then(|guard| guard.snapshot.clone())
    }

    /// 按需等待单次预热或就地触发一次有界采集并缓存结果（超时/失败/取消时回退当前过滤环境）。
    pub async fn get_or_capture(&self) -> LoginEnvSnapshot {
        if let Some(cached) = self.cached_snapshot() {
            return (*cached).clone();
        }
        let _gate = self.capture_gate.lock().await;
        if let Some(cached) = self.cached_snapshot() {
            return (*cached).clone();
        }
        let snapshot = if self.cancel_flag.load(Ordering::Acquire) {
            fallback_filtered_env()
        } else {
            self.capture_once().await
        };
        if let Ok(mut guard) = self.state.write() {
            guard.snapshot = Some(Arc::new(snapshot.clone()));
            guard.revision = guard.revision.max(1);
        }
        snapshot
    }

    /// 显式重新采集宿主机登录环境快照，刷新缓存并单调递增修订号（D9）。
    ///
    /// 若宿主已进入停机取消状态（`cancel_flag` 已置位），不拉起新采集子进程，
    /// 直接返回现有缓存快照（或过滤回退快照）与当前修订号。
    pub async fn reload(&self) -> (LoginEnvSnapshot, u64) {
        let _gate = self.capture_gate.lock().await;
        if self.cancel_flag.load(Ordering::Acquire) {
            let (snap, rev) = self.state.read().ok().map_or_else(
                || (fallback_filtered_env(), 0),
                |guard| {
                    (
                        guard
                            .snapshot
                            .as_ref()
                            .map_or_else(fallback_filtered_env, |s| (**s).clone()),
                        guard.revision,
                    )
                },
            );
            return (snap, rev);
        }

        let fresh = self.capture_once().await;
        let new_revision = if let Ok(mut guard) = self.state.write() {
            guard.snapshot = Some(Arc::new(fresh.clone()));
            guard.revision = guard.revision.saturating_add(1);
            guard.revision
        } else {
            1
        };
        (fresh, new_revision)
    }

    async fn capture_once(&self) -> LoginEnvSnapshot {
        // 每次采集使用独立的尝试取消标志，避免单次超时毒化后续手动 reload。
        let attempt_cancel = Arc::new(AtomicBool::new(self.cancel_flag.load(Ordering::Acquire)));
        if let Ok(mut guard) = self.active_attempt_cancel.lock() {
            *guard = Some(Arc::clone(&attempt_cancel));
        }

        let registry = Arc::clone(&self.registry);
        let cancel = Arc::clone(&attempt_cancel);
        let capture_fn = Arc::clone(&self.capture_fn);

        let blocking = tokio::task::spawn_blocking(move || (capture_fn)(&registry, &cancel));
        let outcome = match tokio::time::timeout(self.timeout, blocking).await {
            Ok(Ok(Ok(snapshot))) => snapshot,
            Ok(Ok(Err(err))) => {
                warn!("登录环境采集失败，回退当前过滤环境: {err}");
                attempt_cancel.store(true, Ordering::Release);
                fallback_filtered_env()
            }
            Ok(Err(join_err)) => {
                warn!("登录环境采集任务异常退出，回退当前过滤环境: {join_err}");
                attempt_cancel.store(true, Ordering::Release);
                fallback_filtered_env()
            }
            Err(_) => {
                warn!(
                    timeout_ms = %self.timeout.as_millis(),
                    "登录环境采集达到有界超时，回退当前过滤环境"
                );
                attempt_cancel.store(true, Ordering::Release);
                fallback_filtered_env()
            }
        };

        if let Ok(mut guard) = self.active_attempt_cancel.lock() {
            *guard = None;
        }
        outcome
    }
}

fn fallback_filtered_env() -> LoginEnvSnapshot {
    LoginEnvSnapshot::from_filtered_map(std::env::vars().collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[tokio::test]
    async fn capture_once_is_deduplicated_and_timeout_does_not_poison_reload() {
        let reg = ManagedProcessRegistry::new();
        let cancel = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let provider = Arc::new(LoginEnvProvider::with_custom_capture(
            reg,
            cancel,
            Duration::from_millis(80),
            Arc::new(move |_reg, attempt_cancel| {
                let n = calls_ref.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    let deadline = std::time::Instant::now() + Duration::from_secs(2);
                    while !attempt_cancel.load(Ordering::Acquire)
                        && std::time::Instant::now() < deadline
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    return Err(PlatformError::EnvCaptureTimeout);
                }
                Ok(LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
                    "PATH".to_owned(),
                    format!("/reloaded/bin-{n}"),
                )])))
            }),
        ));

        // 1) 首次并发调用仅执行 1 次采集，超时后不毒化宿主 cancel_flag。
        let (a, b) = tokio::join!(provider.get_or_capture(), provider.get_or_capture());
        assert_eq!(a, b);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(provider.revision(), 1);
        assert!(!provider.cancel_flag.load(Ordering::Acquire));

        // 2) 手动 reload() 仍可重新采集并单调递增 revision。
        let (snap2, rev2) = provider.reload().await;
        assert_eq!(rev2, 2);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            snap2.as_env_map().get("PATH").map(String::as_str),
            Some("/reloaded/bin-2")
        );
        assert_eq!(
            provider
                .cached_snapshot()
                .and_then(|s| s.as_env_map().get("PATH").cloned())
                .as_deref(),
            Some("/reloaded/bin-2")
        );

        let (snap3, rev3) = provider.reload().await;
        assert_eq!(rev3, 3);
        assert_eq!(
            snap3.as_env_map().get("PATH").map(String::as_str),
            Some("/reloaded/bin-3")
        );
    }
}
