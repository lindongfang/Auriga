//! 进程级常驻受管子进程拉起监督线程。
//!
//! 在 Linux 上，`prctl(PR_SET_PDEATHSIG, SIGTERM)` 监视的是调用 `fork` 的创建线程，
//! 若直接使用可回收线程池（如 `tokio::task::spawn_blocking`）拉起长生命周期 Harness，
//! 线程池空闲回收该线程后会误杀受管子进程。因此所有长生命周期受管进程统一投递至本模块
//! 唯一常驻监督线程 `auriga-proc-spawner` 执行拉起。

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use auriga_platform::PlatformError;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, SpawnedManagedProcess};
use tokio::sync::{Semaphore, oneshot};

use crate::error::DriverError;

const SPAWNER_POOL_SIZE: usize = 4;
const SPAWNER_QUEUE_CAPACITY: usize = 64;

struct SpawnCommand {
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
    reply: oneshot::Sender<Result<SpawnedManagedProcess, PlatformError>>,
    worker_name_reply: Option<oneshot::Sender<String>>,
}

struct SpawnerPool {
    slots: Arc<Semaphore>,
    queue: Arc<(Mutex<VecDeque<SpawnCommand>>, Condvar)>,
    _workers: Vec<std::thread::JoinHandle<()>>,
}

fn spawner_pool() -> Result<&'static SpawnerPool, DriverError> {
    static SPAWNER: OnceLock<Result<SpawnerPool, String>> = OnceLock::new();
    let res = SPAWNER.get_or_init(|| {
        let queue = Arc::new((Mutex::new(VecDeque::<SpawnCommand>::new()), Condvar::new()));
        let mut workers = Vec::with_capacity(SPAWNER_POOL_SIZE);
        for idx in 0..SPAWNER_POOL_SIZE {
            let thread_name = format!("auriga-proc-spawner-{idx}");
            let queue_ref = Arc::clone(&queue);
            let name_for_worker = thread_name.clone();
            let handle = std::thread::Builder::new()
                .name(thread_name)
                .spawn(move || {
                    let (lock, cv) = &*queue_ref;
                    loop {
                        let cmd = {
                            let Ok(mut guard) = lock.lock() else {
                                break;
                            };
                            while guard.is_empty() {
                                let Ok(next) = cv.wait(guard) else {
                                    return;
                                };
                                guard = next;
                            }
                            guard.pop_front()
                        };
                        let Some(cmd) = cmd else {
                            continue;
                        };
                        if let Some(worker_tx) = cmd.worker_name_reply {
                            let _ = worker_tx.send(name_for_worker.clone());
                        }
                        let outcome = cmd.registry.spawn_captured(&cmd.spec);
                        let _ = cmd.reply.send(outcome);
                    }
                })
                .map_err(|err| format!("无法启动常驻进程监督线程 {idx}：{err}"))?;
            workers.push(handle);
        }
        Ok(SpawnerPool {
            slots: Arc::new(Semaphore::new(SPAWNER_QUEUE_CAPACITY)),
            queue,
            _workers: workers,
        })
    });
    match res {
        Ok(pool) => Ok(pool),
        Err(reason) => Err(DriverError::ProcessSpawnFailed {
            reason: reason.clone(),
        }),
    }
}

/// 通过极小规模（`4` 条）永不回收常驻监督线程池异步拉起受管进程并返回其控制句柄与标准流管道，
/// 消除并发 `fork + exec` 队头阻塞且保持池线程常驻不触发 Linux `PR_SET_PDEATHSIG` 误杀。
///
/// # Errors
///
/// 当监督池不可用、队列状态异常或底层平台进程创建失败时返回 [`DriverError::ProcessSpawnFailed`]。
pub async fn spawn_managed_process_async(
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
) -> Result<SpawnedManagedProcess, DriverError> {
    spawn_managed_process_with_worker_name(registry, spec, None).await
}

async fn spawn_managed_process_with_worker_name(
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
    worker_name_reply: Option<oneshot::Sender<String>>,
) -> Result<SpawnedManagedProcess, DriverError> {
    let pool = spawner_pool()?;
    let _permit = pool
        .slots
        .acquire()
        .await
        .map_err(|_| DriverError::ProcessSpawnFailed {
            reason: "常驻进程监督背压信号量已关闭".to_owned(),
        })?;

    let (reply_tx, reply_rx) = oneshot::channel();
    {
        let (lock, cv) = &*pool.queue;
        let Ok(mut guard) = lock.lock() else {
            return Err(DriverError::ProcessSpawnFailed {
                reason: "常驻进程监督队列互斥锁异常".to_owned(),
            });
        };
        guard.push_back(SpawnCommand {
            registry,
            spec,
            reply: reply_tx,
            worker_name_reply,
        });
        cv.notify_one();
    }

    let platform_res = reply_rx
        .await
        .map_err(|_| DriverError::ProcessSpawnFailed {
            reason: "常驻进程监督线程未返回结果".to_owned(),
        })?;
    platform_res.map_err(|err| DriverError::ProcessSpawnFailed {
        reason: err.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    use super::*;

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

        let handles: Vec<_> = (0..8)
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
        for h in handles {
            let (mut spawned, worker_name) = h
                .await
                .expect("join spawn task")
                .expect("concurrent spawn should succeed");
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
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(!worker_names.is_empty(), "应观测到常驻工作线程名");

        // 校验从短命 OS 线程提交启动后，调用线程退出不影响常驻池子进程生命周期（Linux PR_SET_PDEATHSIG 安全）。
        let reg_ephemeral = Arc::clone(&registry);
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

        tokio::time::sleep(Duration::from_millis(50)).await;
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
