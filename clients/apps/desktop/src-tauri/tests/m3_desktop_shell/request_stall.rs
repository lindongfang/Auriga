//! DCN-005。由真实上传客户端写入独立的拒读对端，控制发送期间的中断顺序。
use super::TempTestDir;
use auriga_client::blob_ingress::{
    blob_ingress_endpoint_for_data_dir, upload_ephemeral_blob_via_ingress,
};
use auriga_platform::{ipc::LocalOwnerListener, process::ManagedProcessRegistry};
use auriga_protocol::sideband::{
    DEFAULT_INGRESS_IO_TIMEOUT as WAIT, DEFAULT_MAX_EPHEMERAL_BLOB_BYTES as LIMIT,
};
use std::{
    sync::atomic::AtomicBool,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[test]
fn dcn_005_client_full_request_pipe_timeout_or_disconnect() {
    let tmp = TempTestDir::new("dcn005-backpressure");
    let bytes = vec![0x42; LIMIT];
    for disconnect in [false, true] {
        let endpoint =
            blob_ingress_endpoint_for_data_dir(&tmp.sub(if disconnect { "drop" } else { "stall" }))
                .unwrap();
        let mut listener =
            LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).unwrap();
        let (tx, rx) = mpsc::channel();
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        let budget = if disconnect {
            WAIT
        } else {
            Duration::from_millis(500)
        };
        thread::scope(|scope| {
            scope.spawn(|| {
                let result = upload_ephemeral_blob_via_ingress(
                    &endpoint,
                    "dcn005-request-01",
                    "application/octet-stream",
                    &bytes,
                    600,
                    budget,
                );
                tx.send((result, start.elapsed())).unwrap();
                LocalOwnerListener::wake_for_shutdown(&endpoint, &stop);
            });
            let (mut peer, _) = listener
                .accept_interruptible(&stop)
                .unwrap()
                .expect("upload opened");
            // 在端点保持打开且零读取时不能提前返回。只在确认已写入合成正文后断开。
            assert!(matches!(
                rx.recv_timeout(Duration::from_millis(60)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            let (result, finished) = if disconnect {
                let mut prefix = [0; 2048];
                auriga_platform::ipc::read_exact_with_timeout(&mut peer, &mut prefix, WAIT, &stop)
                    .unwrap();
                assert_eq!(prefix.last(), Some(&0x42));
                assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
                drop(peer);
                rx.recv_timeout(Duration::from_secs(2)).unwrap()
            } else {
                let outcome = rx.recv_timeout(Duration::from_secs(2)).unwrap();
                let mut prefix = [0; 2048];
                let mut received = 0;
                loop {
                    assert!(start.elapsed() < WAIT);
                    match peer
                        .read_with_timeout(&mut prefix, Duration::from_millis(100))
                        .unwrap()
                    {
                        Some(0) => break,
                        Some(n) => received += n,
                        None => {}
                    }
                }
                assert!((2048..LIMIT).contains(&received));
                assert!(outcome.1 >= budget);
                drop(peer);
                outcome
            };
            assert!(result.is_err_and(|e| e.starts_with("发送附件失败")));
            assert!(finished < WAIT);
            eprintln!(
                "DCN-005 disconnect={disconnect} budget_us={} upload_exit_us={} peer_exit_us={}",
                budget.as_micros(),
                finished.as_micros(),
                start.elapsed().as_micros()
            );
        });
    }
}
