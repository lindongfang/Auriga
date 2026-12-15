//! NPKG-002。测量普通发行节点与有合成历史的已有根。不覆盖 DAEM-006 的正式判据。
use super::*;
use sha2::{Digest, Sha256};
use std::process::{Child, Stdio};

struct Foreground(Child);
impl Drop for Foreground {
    fn drop(&mut self) {
        // 正常路径已主动关停并回收。异常时仅回收本例持有的前台子进程。
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn query(endpoint: &LocalOwnerEndpoint) -> Option<HostStatusSnapshot> {
    match execute_local_admin_rpc(
        endpoint,
        CommandPayload::HostStatus(EmptyCommandParams {}),
        Duration::from_millis(100),
    ) {
        Ok(CommandResponse::HostStatus(status)) => Some(status),
        _ => None,
    }
}

fn check_status(observed: &HostStatusSnapshot, expected: &HostStatusSnapshot) {
    assert!(
        observed.node_id == expected.node_id
            && observed.identity_fingerprint == expected.identity_fingerprint
            && observed.key_protection == expected.key_protection
            && observed.product_version == PRODUCT_VERSION
            && observed.protocol_version == PROTOCOL_VERSION
            && !observed.remote_gateway_enabled
    );
}

fn sample(node: &Path, root: &TempTestDir, prior: Option<&Daemon>, round: u32) -> Daemon {
    let data = root.sub("data");
    let logs = root.sub("logs");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("endpoint");
    for db in ["control.db", "transcript.db"] {
        assert_eq!(data.join(db).is_file(), prior.is_some());
    }
    let start = Instant::now();
    let mut child = Foreground(
        Command::new(node)
            .env_remove("AURIGA_TEST_NPKG_NODE")
            .env_remove("AURIGA_TEST_NPKG_NODE_SHA256")
            .args(["daemon", "start", "--foreground", "--data-dir"])
            .arg(&data)
            .arg("--log-dir")
            .arg(&logs)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("standalone node"),
    );
    let mut attempts = 0;
    let first = loop {
        attempts += 1;
        if let Some(reply) = query(&endpoint) {
            break reply;
        }
        assert!(child.0.try_wait().unwrap().is_none(), "early exit");
        assert!(start.elapsed() < Duration::from_secs(3), "not ready");
        std::thread::sleep(Duration::from_millis(5));
    };
    let elapsed = start.elapsed();
    let current = Daemon::inspect(&data, node);
    assert_eq!(current.launch.pid, child.0.id());
    check_status(&first, &current.status);
    if let Some(previous) = prior {
        current.compare(previous, false);
        let attach = Instant::now();
        let live = query(&endpoint).expect("independent connection");
        let live_elapsed = attach.elapsed();
        check_status(&live, &current.status);
        Daemon::inspect(&data, node).compare(&current, true);
        println!(
            "NPKG-002 round={round} group=live elapsed_us={}",
            live_elapsed.as_micros()
        );
    }
    let group = if prior.is_none() { "initial" } else { "cold" };
    let stop = Instant::now();
    shutdown_daemon_and_wait(&data, &logs);
    loop {
        if let Some(exit) = child.0.try_wait().unwrap() {
            assert!(exit.success());
            break;
        }
        assert!(stop.elapsed() < LIMIT, "still running");
        std::thread::sleep(Duration::from_millis(5));
    }
    let stopped = stop.elapsed();
    assert!(LocalOwnerStream::try_connect(&endpoint).is_err());
    drop(DirectoryLock::try_acquire(&data.join("host.lock"), None).expect("lock released"));
    println!(
        "NPKG-002 round={round} group={group} elapsed_us={} attempts={attempts} pid={} created={:?} protection={:?} exited=true lock=true stop_us={}",
        elapsed.as_micros(),
        current.launch.pid,
        current.launch.created,
        first.key_protection,
        stopped.as_micros()
    );
    assert!(stopped <= LIMIT);
    current
}

#[test]
#[ignore = "NPKG-002 standalone release with independent build hash and a controlled history"]
fn npkg_002_standalone_node_startup() {
    let node = PathBuf::from(std::env::var_os("AURIGA_TEST_NPKG_NODE").expect("node"));
    assert!(node.is_absolute() && node.is_file());
    let sha = std::env::var("AURIGA_TEST_NPKG_NODE_SHA256").expect("trusted digest");
    let verify = || {
        let bytes = fs::read(&node).expect("node image");
        assert!(format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&sha));
    };
    verify();
    for round in 1..5 {
        sample(&node, &TempTestDir::new("npkg-initial"), None, round);
    }
    let root = TempTestDir::new("npkg-history");
    let mut prior = sample(&node, &root, None, 5);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("fixture runtime")
        .block_on(seed_history(&root, &prior.status));
    for round in 1..=5 {
        prior = sample(&node, &root, Some(&prior), round);
    }
    verify();
}
