//! 只并行执行相互独立的本机附着和桌面设备准备。
use std::thread;

pub(super) fn prepare<T, K: Send>(
    attach: impl FnOnce() -> T,
    load: impl Fn() -> K + Sync,
) -> (T, K) {
    thread::scope(|scope| {
        let worker = thread::Builder::new()
            .name("auriga-desktop-device".into())
            .spawn_scoped(scope, &load);
        let result = attach();
        (result, finish(worker, &load))
    })
}

fn finish<K>(
    worker: std::io::Result<thread::ScopedJoinHandle<'_, K>>,
    fallback: impl FnOnce() -> K,
) -> K {
    match worker {
        Ok(task) => task
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(_) => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::{finish, prepare};
    use crate::desktop::remote_pool::DesktopDeviceKeyPolicy;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    use std::time::Duration;

    #[test]
    fn startup_device_can_finish_before_attachment() {
        let (tx, rx) = mpsc::channel();
        let pair = prepare(
            || {
                rx.recv_timeout(Duration::from_secs(5))
                    .expect("device started")
            },
            || {
                tx.send(42).unwrap();
                "prepared"
            },
        );
        assert_eq!(pair, (42, "prepared"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn startup_failed_attachment_still_joins_device() {
        let (tx, rx) = mpsc::channel();
        let rx = std::sync::Mutex::new(rx);
        let finished = AtomicBool::new(false);
        let pair = prepare(
            || {
                tx.send(()).unwrap();
                Err::<(), _>("offline")
            },
            || {
                rx.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
                assert!(!finished.swap(true, Ordering::SeqCst));
            },
        );
        assert_eq!(pair.0, Err("offline"));
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn startup_device_error_preserves_local_result() {
        let policy = DesktopDeviceKeyPolicy::for_data_dir("", false);
        let (local, device) = policy.prepare_during(|| "attached");
        assert_eq!(local, "attached");
        assert!(device.key.is_err());
    }

    #[test]
    fn startup_spawn_failure_uses_sync_result_once() {
        let mut calls = 0;
        let key = finish(Err(std::io::Error::other("thread unavailable")), || {
            calls += 1;
            Err::<(), _>("device unavailable")
        });
        assert_eq!(calls, 1);
        assert_eq!(key, Err("device unavailable"));
    }
}
