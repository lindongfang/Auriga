//! 宿主登录环境快照后台异步单次预热与有界按需等待模块。
//!
//! - 启动阶段立即将预热任务挂入后台任务组并由 `HeadlessHost` 先绑定本机监听；
//! - 全程通过 [`tokio::sync::OnceCell`] 保证登录 Shell 采集最多仅执行一次；
//! - 当宿主停机取消或采集超时（默认 3s）时，平滑回退至过滤后的当前进程环境并立即回收采集进程组。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use auriga_platform::PlatformError;
use auriga_platform::env::{LoginEnvSnapshot, capture_login_shell_env_managed};
use auriga_platform::process::ManagedProcessRegistry;
use tokio::sync::OnceCell;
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

/// 宿主级共享登录环境异步预热与按需收敛提供器。
pub struct LoginEnvProvider {
    cell: OnceCell<LoginEnvSnapshot>,
    registry: Arc<ManagedProcessRegistry>,
    cancel_flag: Arc<AtomicBool>,
    timeout: Duration,
    capture_fn: LoginEnvCaptureFn,
}

impl std::fmt::Debug for LoginEnvProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginEnvProvider")
            .field("initialized", &self.cell.initialized())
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
        let cell = OnceCell::new_with(Some(snapshot));
        Self {
            cell,
            registry: ManagedProcessRegistry::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            timeout: DEFAULT_LOGIN_ENV_CAPTURE_TIMEOUT,
            capture_fn: Arc::new(|_, _| Ok(fallback_filtered_env())),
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
            cell: OnceCell::new(),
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
            let cancel_watcher = Arc::clone(&provider.cancel_flag);
            let shutdown_link = shutdown.clone();
            let watcher = tokio::spawn(async move {
                shutdown_link.cancelled().await;
                cancel_watcher.store(true, Ordering::Release);
            });

            let _ = provider.get_or_capture().await;
            watcher.abort();
        })
    }

    /// 非阻塞只读获取已就绪缓存的登录环境快照（未就绪时返回 `None`，绝不阻塞或触发采集）。
    #[must_use]
    pub fn cached_snapshot(&self) -> Option<&LoginEnvSnapshot> {
        self.cell.get()
    }

    /// 按需等待单次预热或就地触发一次有界采集并缓存结果（超时/失败/取消时回退当前过滤环境）。
    pub async fn get_or_capture(&self) -> LoginEnvSnapshot {
        self.cell
            .get_or_init(|| async move {
                if self.cancel_flag.load(Ordering::Acquire) {
                    return fallback_filtered_env();
                }

                let registry = Arc::clone(&self.registry);
                let cancel = Arc::clone(&self.cancel_flag);
                let capture_fn = Arc::clone(&self.capture_fn);

                let blocking =
                    tokio::task::spawn_blocking(move || (capture_fn)(&registry, &cancel));

                match tokio::time::timeout(self.timeout, blocking).await {
                    Ok(Ok(Ok(snapshot))) => snapshot,
                    Ok(Ok(Err(err))) => {
                        warn!("登录环境后台采集失败，回退当前过滤环境: {err}");
                        self.cancel_flag.store(true, Ordering::Release);
                        fallback_filtered_env()
                    }
                    Ok(Err(join_err)) => {
                        warn!("登录环境采集任务异常退出，回退当前过滤环境: {join_err}");
                        self.cancel_flag.store(true, Ordering::Release);
                        fallback_filtered_env()
                    }
                    Err(_) => {
                        warn!(
                            timeout_ms = %self.timeout.as_millis(),
                            "登录环境后台采集达到有界超时，回退当前过滤环境"
                        );
                        self.cancel_flag.store(true, Ordering::Release);
                        fallback_filtered_env()
                    }
                }
            })
            .await
            .clone()
    }
}

fn fallback_filtered_env() -> LoginEnvSnapshot {
    LoginEnvSnapshot::from_filtered_map(std::env::vars().collect())
}
