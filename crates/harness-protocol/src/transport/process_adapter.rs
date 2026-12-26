//! 异步桥只转发版本变化；创建和回收线程不持有运行时句柄。
use crate::error::DriverError;
use auriga_platform::process::{
    LaunchFault, ManagedProcessRegistry, ManagedProcessSpec, SpawnedManagedProcess,
    spawner::{Admission, wait_for_change},
};
#[cfg(test)]
use std::sync::Condvar;
use std::sync::{Arc, Mutex, OnceLock};

struct RuntimeOwner(Arc<Mutex<Option<auriga_platform::process::spawner::Ticket>>>);
impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
    }
}
use tokio::sync::oneshot;
use tokio::sync::watch;

fn subscribe() -> Result<watch::Receiver<u64>, DriverError> {
    static CHANGES: OnceLock<Result<watch::Receiver<u64>, DriverError>> = OnceLock::new();
    CHANGES
        .get_or_init(|| {
            let (tx, rx) = watch::channel(0);
            std::thread::Builder::new()
                .name("auriga-spawn-notify".into())
                .spawn(move || {
                    let mut version = 0;
                    while let Ok(next) = wait_for_change(version) {
                        version = next;
                        tx.send_replace(version);
                    }
                })
                .map_err(|_| unavailable())?;
            Ok(rx)
        })
        .clone()
}
fn unavailable() -> DriverError {
    DriverError::Launch(LaunchFault::SupervisorUnavailable)
}

/// 取消异步等待只撤销本票据，已接收的工作不会重新提交。
/// # Errors
/// 返回监督不可用、创建失败或范围收束错误。
pub(super) async fn spawn_managed_process_async(
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
) -> Result<SpawnedManagedProcess, DriverError> {
    spawn_managed_process_with_options(
        registry,
        spec,
        #[cfg(test)]
        None,
        #[cfg(test)]
        None,
    )
    .await
}
#[cfg(test)]
async fn spawn_managed_process_with_worker_name(
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
    name: Option<oneshot::Sender<String>>,
) -> Result<SpawnedManagedProcess, DriverError> {
    spawn_managed_process_with_options(registry, spec, name, None).await
}
async fn spawn_managed_process_with_options(
    registry: Arc<ManagedProcessRegistry>,
    mut spec: ManagedProcessSpec,
    #[cfg(test)] name: Option<oneshot::Sender<String>>,
    #[cfg(test)] hook: Option<Box<dyn FnOnce() + Send>>,
) -> Result<SpawnedManagedProcess, DriverError> {
    let mut changes = subscribe()?;
    #[cfg(test)]
    let probe = Arc::new(Mutex::new((name, hook)));
    let ticket = loop {
        changes.borrow_and_update();
        #[cfg(test)]
        let result = {
            let probe = Arc::clone(&probe);
            registry.submit_instrumented(
                spec,
                Box::new(move || {
                    let (name, hook) = std::mem::take(&mut *probe.lock().expect("test probe"));
                    if let Some(name) = name {
                        let _ =
                            name.send(std::thread::current().name().unwrap_or_default().to_owned());
                    }
                    if let Some(hook) = hook {
                        hook();
                    }
                }),
            )
        };
        #[cfg(not(test))]
        let result = registry.submit(spec);
        match result {
            Ok(ticket) => break ticket,
            Err((Admission::Busy, request)) => {
                spec = *request;
                changes.changed().await.map_err(|_| unavailable())?;
            }
            Err((Admission::Unavailable, _)) => return Err(unavailable()),
            Err((Admission::Closed, _)) => {
                return Err(DriverError::Launch(LaunchFault::ScopeClosed));
            }
            Err((Admission::RecoveryFault, _)) => {
                return Err(DriverError::Launch(LaunchFault::RecoveryPending));
            }
        }
    };
    let ticket = Arc::new(Mutex::new(Some(ticket)));
    let owner = RuntimeOwner(Arc::clone(&ticket));
    let (finish, done) = oneshot::channel::<()>();
    let _finish = finish;
    tokio::spawn(async move {
        let _ = done.await;
        drop(owner);
    });
    let _cancel = RuntimeOwner(Arc::clone(&ticket));
    loop {
        changes.borrow_and_update();
        let ready = ticket
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
            .ok_or_else(unavailable)?
            .take_ready();
        if let Some(result) = ready {
            return result.map_err(DriverError::Launch);
        }
        changes.changed().await.map_err(|_| unavailable())?;
    }
}

#[cfg(test)]
pub(crate) fn spawner_pool_test_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[cfg(test)]
pub(crate) async fn acquire_test_spawner_pool_guard() -> tokio::sync::MutexGuard<'static, ()> {
    spawner_pool_test_lock().lock().await
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    use super::*;

    /// 测试阻塞门闩：在正常显式放行之外，于栈展开析构时自动解除阻塞，避免异常时永久占用全局池线程。
    struct TestBlockingGate {
        inner: Arc<(Mutex<bool>, Condvar)>,
    }

    impl TestBlockingGate {
        fn new() -> Self {
            Self {
                inner: Arc::new((Mutex::new(false), Condvar::new())),
            }
        }

        fn waiter(&self) -> Arc<(Mutex<bool>, Condvar)> {
            Arc::clone(&self.inner)
        }

        fn wait(inner: &(Mutex<bool>, Condvar)) {
            let (lock, cv) = inner;
            let mut open = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            while !*open {
                open = cv
                    .wait(open)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }

        fn open(&self) {
            let (lock, cv) = &*self.inner;
            let mut open = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *open = true;
            cv.notify_all();
        }
    }

    impl Drop for TestBlockingGate {
        fn drop(&mut self) {
            self.open();
        }
    }

    #[test]
    fn runtime_exit_cancels_even_when_future_survives() {
        let _pool_guard = spawner_pool_test_lock().blocking_lock();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let scope = ManagedProcessRegistry::new();
        let (release, gate) = std::sync::mpsc::channel();
        let (entered, seen) = oneshot::channel();
        let mut work = Box::pin(spawn_managed_process_with_options(
            scope.clone(),
            short_lived_spec(),
            None,
            Some(Box::new(move || {
                let _ = entered.send(());
                gate.recv_timeout(Duration::from_secs(20)).unwrap();
            })),
        ));
        runtime.block_on(async {
            tokio::select! {_=&mut work=>panic!("unexpected claim"), _=seen=>{}}
        });
        drop(runtime);
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !scope.snapshot().drained() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(work);
    }

    fn short_lived_spec() -> ManagedProcessSpec {
        let mut spec = if cfg!(windows) {
            let comspec = std::env::var_os("ComSpec")
                .unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows\System32\cmd.exe"));
            let mut s = ManagedProcessSpec::new(comspec);
            s.args = vec![
                "/C".into(),
                "ping".into(),
                "-n".into(),
                "3".into(),
                "127.0.0.1".into(),
            ];
            s
        } else {
            let mut s = ManagedProcessSpec::new("/bin/sh");
            s.args = vec!["-c".into(), "sleep 2".into()];
            s
        };
        spec.cwd = Some(PathBuf::from("."));
        spec.stdin = ProcessStdio::Null;
        spec.stdout = ProcessStdio::Null;
        spec.stderr = ProcessStdio::Null;
        spec
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acp_060_spawner_pool_concurrent_dispatch_and_transient_caller_safety() {
        let _pool_guard = acquire_test_spawner_pool_guard().await;
        let registry = ManagedProcessRegistry::new();
        let start = Instant::now();

        // 1. 先派发 2 个占满池一半（2/4）并发槽位的慢阻塞任务，再验证后续 2 个独立请求在阻塞解除前即可绕过队头立即完成。
        let gate = TestBlockingGate::new();
        let (entered_tx, mut entered_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let blocked_handles: Vec<_> = (0..2)
            .map(|_| {
                let reg = Arc::clone(&registry);
                let g = gate.waiter();
                let tx = entered_tx.clone();
                let (w_tx, w_rx) = oneshot::channel();
                tokio::spawn(async move {
                    let spawned = spawn_managed_process_with_options(
                        reg,
                        short_lived_spec(),
                        Some(w_tx),
                        Some(Box::new(move || {
                            let _ = tx.send("entered".to_owned());
                            TestBlockingGate::wait(&g);
                        })),
                    )
                    .await?;
                    let worker_name = w_rx.await.unwrap_or_default();
                    Ok::<_, DriverError>((spawned, worker_name))
                })
            })
            .collect();

        // 等待 2 条常驻工作线程确认卡在门闩中。
        for _ in 0..2 {
            let sig = tokio::time::timeout(Duration::from_secs(3), entered_rx.recv())
                .await
                .expect("slow blocker entered pool worker in time");
            assert_eq!(sig.as_deref(), Some("entered"));
        }

        // 在阻塞尚未释放时派发后续独立启动请求，必须利用其余空余槽位立即并发完成。
        let bypass_start = Instant::now();
        let fast_handles: Vec<_> = (0..2)
            .map(|_| {
                let reg = Arc::clone(&registry);
                tokio::spawn(async move {
                    let (w_tx, w_rx) = oneshot::channel();
                    let spawned =
                        spawn_managed_process_with_worker_name(reg, short_lived_spec(), Some(w_tx))
                            .await?;
                    let worker_name = w_rx.await.unwrap_or_default();
                    Ok::<_, DriverError>((spawned, worker_name))
                })
            })
            .collect();

        let mut worker_names = BTreeSet::new();
        for h in fast_handles {
            let (mut spawned, worker_name) = h
                .await
                .expect("join fast spawn task")
                .expect("fast spawn should bypass blocked workers");
            assert!(
                worker_name.starts_with("auriga-proc-spawner-"),
                "unexpected worker name: {worker_name}"
            );
            worker_names.insert(worker_name);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
            })
            .await;
        }
        assert!(
            bypass_start.elapsed() < Duration::from_secs(3),
            "后续独立请求被队头慢任务阻塞"
        );

        // 释放阻塞门闩并回收前 2 个任务，校验共观察到至少 2 个（实际可至 4 个）不同常驻线程名。
        gate.open();
        for h in blocked_handles {
            let (mut spawned, worker_name) = h
                .await
                .expect("join blocked spawn task")
                .expect("blocked spawn should finish cleanly");
            assert!(worker_name.starts_with("auriga-proc-spawner-"));
            worker_names.insert(worker_name);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
            })
            .await;
        }
        assert!(start.elapsed() < Duration::from_secs(6));
        assert!(
            worker_names.len() >= 2,
            "常驻并发池至少应分派至 2 条独立工作线程：{worker_names:?}"
        );
        verify_ephemeral_caller_thread_safety(&registry).await;
        tokio::time::timeout(Duration::from_secs(5), async {
            while !registry.snapshot().drained() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("acp_060 registry drained");
    }

    async fn verify_ephemeral_caller_thread_safety(registry: &Arc<ManagedProcessRegistry>) {
        // 2. 校验从短命 OS 线程提交启动后，调用线程彻底退出并等待窗口期后不影响常驻池子进程生命周期（Linux PR_SET_PDEATHSIG 安全）。
        let reg_ephemeral = Arc::clone(registry);
        let mut spawned = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build mini runtime");
            rt.block_on(spawn_managed_process_async(
                reg_ephemeral,
                short_lived_spec(),
            ))
            .expect("spawn from ephemeral caller thread")
        })
        .join()
        .expect("ephemeral caller exited cleanly");

        tokio::time::sleep(Duration::from_millis(120)).await;
        let _ = tokio::task::spawn_blocking(move || {
            let exited_early = spawned.group.try_wait().expect("try_wait should succeed");
            assert!(
                exited_early.is_none(),
                "调用线程退出不得经 PR_SET_PDEATHSIG 误杀由常驻池托管的子进程"
            );
            let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[allow(clippy::too_many_lines)]
    async fn hintg_004_async_busy_wait_cancel_close_and_wakeup_without_duplicate_launch() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let _pool_guard = acquire_test_spawner_pool_guard().await;

        // HINTG-004：经协议异步入口验证 64 许可饱和竞争（4 creating + 60 queued）：
        // 1) Busy 等待中取消未受理等待者，实际启动增量为 0；
        // 2) 对等待中独立 scope 调用 close_scope() 立即返 ScopeClosed，实际启动为 0；
        // 3) 释放容量唤醒有效等待者，恰受理启动 1 次无重复创建，最终全部 scope 均 drained()。
        let holder_scope = ManagedProcessRegistry::new();
        let closed_scope = ManagedProcessRegistry::new();
        let waiter_scope = ManagedProcessRegistry::new();

        let gate = TestBlockingGate::new();
        let (entered_tx, mut entered_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

        let mut parked_handles = Vec::with_capacity(4);
        for _ in 0..4 {
            let reg = Arc::clone(&holder_scope);
            let g = gate.waiter();
            let tx = entered_tx.clone();
            parked_handles.push(tokio::spawn(async move {
                spawn_managed_process_with_options(
                    reg,
                    short_lived_spec(),
                    None,
                    Some(Box::new(move || {
                        let _ = tx.send(());
                        TestBlockingGate::wait(&g);
                    })),
                )
                .await
            }));
        }
        for _ in 0..4 {
            tokio::time::timeout(Duration::from_secs(5), entered_rx.recv())
                .await
                .expect("parked worker entered")
                .expect("entered signal");
        }

        let mut queued_handles = Vec::with_capacity(60);
        for _ in 0..60 {
            let reg = Arc::clone(&holder_scope);
            queued_handles.push(tokio::spawn(async move {
                spawn_managed_process_with_options(reg, short_lived_spec(), None, None).await
            }));
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while holder_scope.snapshot().queued < 60 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("pool saturated at 4 creating + 60 queued");

        let cancelled_launches = Arc::new(AtomicUsize::new(0));
        let cancelled_ref = Arc::clone(&cancelled_launches);
        let cancelled_waiter = tokio::spawn({
            let reg = Arc::clone(&waiter_scope);
            async move {
                spawn_managed_process_with_options(
                    reg,
                    short_lived_spec(),
                    None,
                    Some(Box::new(move || {
                        cancelled_ref.fetch_add(1, Ordering::SeqCst);
                    })),
                )
                .await
            }
        });

        let closed_launches = Arc::new(AtomicUsize::new(0));
        let closed_ref = Arc::clone(&closed_launches);
        let closed_waiter = tokio::spawn({
            let reg = Arc::clone(&closed_scope);
            async move {
                spawn_managed_process_with_options(
                    reg,
                    short_lived_spec(),
                    None,
                    Some(Box::new(move || {
                        closed_ref.fetch_add(1, Ordering::SeqCst);
                    })),
                )
                .await
            }
        });

        let valid_launches = Arc::new(AtomicUsize::new(0));
        let valid_ref = Arc::clone(&valid_launches);
        let valid_waiter = tokio::spawn({
            let reg = Arc::clone(&waiter_scope);
            async move {
                spawn_managed_process_with_options(
                    reg,
                    short_lived_spec(),
                    None,
                    Some(Box::new(move || {
                        valid_ref.fetch_add(1, Ordering::SeqCst);
                    })),
                )
                .await
            }
        });

        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(cancelled_launches.load(Ordering::Acquire), 0);
        assert_eq!(closed_launches.load(Ordering::Acquire), 0);
        assert_eq!(valid_launches.load(Ordering::Acquire), 0);

        cancelled_waiter.abort();
        assert!(cancelled_waiter.await.expect_err("aborted").is_cancelled());

        closed_scope.close_scope();
        let closed_outcome = tokio::time::timeout(Duration::from_secs(3), closed_waiter)
            .await
            .expect("closed waiter must wake immediately")
            .expect("join closed waiter");
        assert!(matches!(
            closed_outcome,
            Err(DriverError::Launch(LaunchFault::ScopeClosed))
        ));
        assert_eq!(closed_launches.load(Ordering::Acquire), 0);

        for h in queued_handles {
            h.abort();
        }
        gate.open();

        let mut valid_spawned = tokio::time::timeout(Duration::from_secs(10), valid_waiter)
            .await
            .expect("valid waiter must wake and launch")
            .expect("join valid waiter")
            .expect("valid waiter launch ok");
        assert_eq!(valid_launches.load(Ordering::Acquire), 1);
        assert_eq!(cancelled_launches.load(Ordering::Acquire), 0);

        let _ = tokio::task::spawn_blocking(move || {
            let _ = valid_spawned
                .group
                .terminate_and_wait(Duration::from_millis(500));
        })
        .await;
        for h in parked_handles {
            if let Ok(Ok(mut spawned)) = h.await {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
                })
                .await;
            }
        }
        assert!(waiter_scope.snapshot().drained());
        assert!(closed_scope.snapshot().drained());
        tokio::time::timeout(Duration::from_secs(5), async {
            while !holder_scope.snapshot().drained() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("holder_scope drained");
    }
}
