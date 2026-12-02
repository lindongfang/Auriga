//! 进程级常驻受管子进程拉起监督线程。
//!
//! 在 Linux 上，`prctl(PR_SET_PDEATHSIG, SIGTERM)` 监视的是调用 `fork` 的创建线程，
//! 若直接使用可回收线程池（如 `tokio::task::spawn_blocking`）拉起长生命周期 Harness，
//! 线程池空闲回收该线程后会误杀受管子进程。因此所有长生命周期受管进程统一投递至本模块
//! 唯一常驻监督线程 `auriga-proc-spawner` 执行拉起。

use std::sync::{Arc, OnceLock, mpsc};

use auriga_platform::PlatformError;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, SpawnedManagedProcess};
use tokio::sync::oneshot;

use crate::error::AcpDriverError;

struct SpawnCommand {
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
    reply: oneshot::Sender<Result<SpawnedManagedProcess, PlatformError>>,
}

/// 返回进程内唯一的常驻子进程拉起通道。
fn spawner_tx() -> Result<&'static mpsc::SyncSender<SpawnCommand>, AcpDriverError> {
    static SPAWNER: OnceLock<Result<mpsc::SyncSender<SpawnCommand>, String>> = OnceLock::new();
    let res = SPAWNER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<SpawnCommand>(64);
        std::thread::Builder::new()
            .name("auriga-proc-spawner".to_owned())
            .spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    let outcome = cmd.registry.spawn_captured(&cmd.spec);
                    let _ = cmd.reply.send(outcome);
                }
            })
            .map(|_| tx)
            .map_err(|err| format!("无法启动常驻进程监督线程：{err}"))
    });
    match res {
        Ok(tx) => Ok(tx),
        Err(reason) => Err(AcpDriverError::ProcessSpawnFailed {
            reason: reason.clone(),
        }),
    }
}

/// 通过常驻监督线程异步拉起受管进程并返回其控制句柄与标准流管道。
///
/// # Errors
///
/// 当监督通道不可用或底层平台进程创建失败时返回 [`AcpDriverError::ProcessSpawnFailed`]。
pub(crate) async fn spawn_managed_process_async(
    registry: Arc<ManagedProcessRegistry>,
    spec: ManagedProcessSpec,
) -> Result<SpawnedManagedProcess, AcpDriverError> {
    let tx = spawner_tx()?;
    let (reply_tx, reply_rx) = oneshot::channel();
    tx.send(SpawnCommand {
        registry,
        spec,
        reply: reply_tx,
    })
    .map_err(|_| AcpDriverError::ProcessSpawnFailed {
        reason: "常驻进程监督通道已断开".to_owned(),
    })?;

    let platform_res = reply_rx
        .await
        .map_err(|_| AcpDriverError::ProcessSpawnFailed {
            reason: "常驻进程监督线程未返回结果".to_owned(),
        })?;
    platform_res.map_err(|err| AcpDriverError::ProcessSpawnFailed {
        reason: err.to_string(),
    })
}
