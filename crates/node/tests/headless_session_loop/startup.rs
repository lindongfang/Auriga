//! 分开测量新根、已有根重新拉起、在运行中的节点上新建管理连接。
//! 保持 DAEM-006 的正式五轮、原始时限和断言不变。
use super::*;
use auriga_protocol::{HostStatusSnapshot, KeyProtectionLevel};

fn status(endpoint: &LocalOwnerEndpoint) -> Option<HostStatusSnapshot> {
    match execute_local_admin_rpc(
        endpoint,
        CommandPayload::HostStatus(EmptyCommandParams {}),
        Duration::from_millis(100),
    ) {
        Ok(CommandResponse::HostStatus(reply)) => Some(reply),
        _ => None,
    }
}

// 断言失败时只报告比较结果，不打印节点标识或公钥指纹。
pub(super) fn same_identity(a: &HostStatusSnapshot, b: &HostStatusSnapshot) -> bool {
    a.node_id == b.node_id
        && a.identity_fingerprint == b.identity_fingerprint
        && a.key_protection == b.key_protection
}

fn finish(child: &mut BaselineDaemon, stop: Instant) {
    loop {
        if let Some(exit) = child.0.try_wait().expect("wait for child") {
            assert!(exit.success());
            return;
        }
        assert!(stop.elapsed() < Duration::from_secs(5), "stop timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "HINTG-015 Release 分段诊断，不能替代 DAEM-006 或真实桌面附着"]
fn hintg_015_initial_restart_and_live_attach() {
    let root = TempTestDir::new("hintg-startup");
    let data = root.sub("data");
    let logs = root.sub("logs");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).unwrap();
    let auri = auri_bin_path();
    let mut initial = None;
    for round in 0..=5 {
        let stage = if round == 0 { "initial" } else { "cold" };
        for db in ["control.db", "transcript.db"] {
            assert_eq!(data.join(db).is_file(), round != 0);
        }
        let start = Instant::now();
        let mut daemon = BaselineDaemon(
            Command::new(&auri)
                .args(["daemon", "start", "--foreground", "--data-dir"])
                .arg(&data)
                .arg("--log-dir")
                .arg(&logs)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("start daemon"),
        );
        let mut attempts = 0;
        let first = loop {
            attempts += 1;
            if let Some(reply) = status(&endpoint) {
                break reply;
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "startup timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        let startup = start.elapsed();
        assert_ne!(first.key_protection, KeyProtectionLevel::Unknown);
        assert!(!first.node_id.is_empty() && first.identity_fingerprint.is_some());
        let original = initial.get_or_insert_with(|| first.clone());
        assert!(same_identity(&first, original));
        assert!(daemon.0.try_wait().unwrap().is_none());

        // 每次 status 都新建本机管理连接并重新握手。这里不拉起另一个进程。
        let attach = Instant::now();
        let attached = status(&endpoint).expect("attach to running host");
        let attached_in = attach.elapsed();
        assert!(same_identity(&first, &attached));
        assert!(daemon.0.try_wait().unwrap().is_none());
        let stop = Instant::now();
        let mut client = BaselineDaemon(
            Command::new(&auri)
                .args(["stop", "--data-dir"])
                .arg(&data)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("stop daemon"),
        );
        finish(&mut client, stop);
        finish(&mut daemon, stop);
        let _lock = DirectoryLock::try_acquire(&data.join("host.lock"), None).unwrap();
        let stopped = stop.elapsed();
        println!(
            "HINTG-015 round={round} stage={stage} startup_us={} attempts={attempts} live_attach_us={} stop_us={} protection={:?} identity_same=true lock=true",
            startup.as_micros(),
            attached_in.as_micros(),
            stopped.as_micros(),
            first.key_protection
        );
        assert!(stopped <= Duration::from_secs(5));
    }
}
