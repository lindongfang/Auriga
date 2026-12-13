//! 异步桥只转发版本变化；创建和回收线程不持有运行时句柄。
use crate::error::DriverError;
use auriga_platform::process::{
    ManagedProcessRegistry, ManagedProcessSpec, SpawnedManagedProcess,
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
    DriverError::ProcessSpawnFailed {
        reason: "启动监督不可用".into(),
    }
}

/// 取消异步等待只撤销本票据，已接收的工作不会重新提交。
/// # Errors
/// 返回监督不可用、创建失败或范围收束错误。
pub async fn spawn_managed_process_async(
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
            Err((reason, _)) => {
                return Err(DriverError::ShutdownFailed {
                    reason: format!("启动范围不可用 {reason:?}"),
                });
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
            return result.map_err(|e| match e {
                auriga_platform::PlatformError::Controlled(fault) => DriverError::Controlled(fault),
                other => DriverError::ProcessSpawnFailed {
                    reason: other.to_string(),
                },
            });
        }
        changes.changed().await.map_err(|_| unavailable())?;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    use super::*;

    #[test]
    fn runtime_exit_cancels_even_when_future_survives() {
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
        let registry = ManagedProcessRegistry::new();
        let start = Instant::now();

        // 1. 先派发 2 个占满池一半（2/4）并发槽位的慢阻塞任务，再验证后续 2 个独立请求在阻塞解除前即可绕过队头立即完成。
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let (entered_tx, mut entered_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let blocked_handles: Vec<_> = (0..2)
            .map(|_| {
                let reg = Arc::clone(&registry);
                let g = Arc::clone(&gate);
                let tx = entered_tx.clone();
                let (w_tx, w_rx) = oneshot::channel();
                tokio::spawn(async move {
                    let spawned = spawn_managed_process_with_options(
                        reg,
                        short_lived_spec(),
                        Some(w_tx),
                        Some(Box::new(move || {
                            let _ = tx.send("entered".to_owned());
                            let (lock, cv) = &*g;
                            let mut open = lock.lock().expect("gate lock");
                            while !*open {
                                open = cv.wait(open).expect("gate wait");
                            }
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
        {
            let (lock, cv) = &*gate;
            let mut open = lock.lock().expect("unlock gate");
            *open = true;
            cv.notify_all();
        }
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
}
