//! NPKG-002。测量普通发行节点与有合成历史的已有根。不覆盖 DAEM-006 的正式判据。
use super::*;
use sha2::{Digest, Sha256};
use std::process::{Child, Stdio};

#[path = "../../../../../../crates/node/tests/support/npkg_child.rs"]
mod direct;
use direct::Root;

enum State {
    Running,
    KillRequested,
    Released,
}

struct Foreground<'a> {
    process: Child,
    root: &'a Root,
    endpoint: LocalOwnerEndpoint,
    state: State,
}

fn verified_lock(root: &Root, endpoint: &LocalOwnerEndpoint) -> Option<PathBuf> {
    let data = root.sub("data");
    let lock = data.join("host.lock");
    let canonical = fs::canonicalize(&root.path).ok()?.join("data");
    (root.unchanged()
        && fs::canonicalize(&data).ok()? == canonical
        && fs::canonicalize(&lock).ok()? == canonical.join("host.lock")
        && lock.is_file()
        && LocalOwnerEndpoint::for_data_dir(&data).ok().as_ref() == Some(endpoint))
    .then_some(lock)
}

fn released(root: &Root, endpoint: &LocalOwnerEndpoint) -> bool {
    verified_lock(root, endpoint).is_some_and(|lock| {
        super::guard::endpoint_absent(endpoint) && DirectoryLock::try_acquire(&lock, None).is_ok()
    })
}

fn check_available(root: &Root, endpoint: &LocalOwnerEndpoint, existing: bool) {
    let available = if existing {
        released(root, endpoint)
    } else {
        root.unchanged()
            && matches!(root.sub("data").try_exists(), Ok(false))
            && super::guard::endpoint_absent(endpoint)
    };
    if !available {
        root.retain("foreground root busy before launch");
        panic!("unverified initial foreground state");
    }
}

impl<'a> Foreground<'a> {
    fn launch(
        node: &Path,
        root: &'a Root,
        endpoint: LocalOwnerEndpoint,
        data: &Path,
        logs: &Path,
    ) -> Self {
        Self {
            root,
            endpoint,
            state: State::Running,
            process: Command::new(node)
                .env_remove("AURIGA_TEST_NPKG_NODE")
                .env_remove("AURIGA_TEST_NPKG_NODE_SHA256")
                .args(["daemon", "start", "--foreground", "--data-dir"])
                .arg(data)
                .arg("--log-dir")
                .arg(logs)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("standalone node"),
        }
    }

    fn verify(&mut self, stream: &LocalOwnerStream, node: &Path, expected: Launch) {
        let lock = verified_lock(self.root, &self.endpoint).expect("original root and lock");
        assert!(matches!(
            DirectoryLock::try_acquire(&lock, None),
            Err(auriga_platform::PlatformError::LockContention { .. })
        ));
        assert_eq!(checked_peer(stream, node), Some(expected));
        assert_eq!(self.process.id(), expected.pid);
        assert!(
            self.process
                .try_wait()
                .expect("foreground status")
                .is_none()
        );
    }

    fn stop(&mut self, node: &Path, current: &Daemon, end: Instant) {
        let stream = LocalOwnerStream::try_connect(&self.endpoint).expect("shutdown endpoint");
        self.verify(&stream, node, current.launch);
        let (mut stream, _) = handshake(
            stream,
            ClientKind::LocalAdminCli,
            Some(&current.status.node_id),
            end.saturating_duration_since(Instant::now()),
        )
        .expect("shutdown handshake")
        .into_parts();
        self.verify(&stream, node, current.launch);
        super::guard::send_shutdown(&mut stream, end).expect("single foreground shutdown");
        let exit = direct::wait_until(&mut self.process, end).expect("foreground exit");
        drop(stream);
        assert!(exit.success(), "foreground shutdown failed");
        assert!(
            released(self.root, &self.endpoint),
            "node endpoint or lock still active"
        );
        self.state = State::Released;
    }
}

impl Drop for Foreground<'_> {
    fn drop(&mut self) {
        // 失败路径不能重发停机，也不再依赖可能已失败的连接和业务断言。
        let end = Instant::now() + Duration::from_secs(1);
        let outcome = match self.state {
            State::Released => return,
            State::Running => direct::reap(&mut self.process, end),
            State::KillRequested => direct::wait_until(&mut self.process, end).map(|_| ()),
        };
        match outcome {
            Err(reason) => self.root.retain(reason),
            Ok(()) if !released(self.root, &self.endpoint) => {
                self.root.retain("foreground endpoint or lock unconfirmed");
            }
            Ok(()) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "NPKG foreground cleanup: exited, endpoint and lock released"
                );
            }
        }
    }
}

#[test]
fn npkg_002_foreground_unwind_preserves_original_error_and_busy_root() {
    let outer = TempTestDir::new_private("npkg-foreground-proof");
    let path = outer.sub("isolated");
    let data = path.join("data");
    fs::create_dir_all(&data).unwrap();
    let root = Root::from(TempTestDir { path: path.clone() });
    let lock = data.join("host.lock");
    let held = DirectoryLock::try_acquire(&lock, None).unwrap();
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).unwrap();
    let guard = Foreground {
        process: direct::delayed_child().spawn().unwrap(),
        root: &root,
        endpoint,
        state: State::Running,
    };
    let launch = kernel_identity(guard.process.id()).expect("child identity");
    let start = Instant::now();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _child = guard;
        std::panic::resume_unwind(Box::new("initial observation failure"));
    }));
    assert_eq!(
        result.unwrap_err().downcast_ref::<&str>(),
        Some(&"initial observation failure")
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(
        Snapshot::read(&[launch])
            .unwrap()
            .remaining(&[launch])
            .is_empty()
    );
    drop(root);
    assert!(path.exists() && lock.exists());
    assert!(matches!(
        DirectoryLock::try_acquire(&lock, None),
        Err(auriga_platform::PlatformError::LockContention { .. })
    ));
    drop(held);
    drop(DirectoryLock::try_acquire(&lock, None).unwrap());
}

fn observed_disconnect(
    stream: &mut LocalOwnerStream,
    wait: Duration,
) -> Result<bool, &'static str> {
    use std::io::ErrorKind;
    match stream.read_with_timeout(&mut [0], wait) {
        Ok(Some(0)) => Ok(true),
        Ok(None) => Ok(false),
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::BrokenPipe
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::UnexpectedEof
                    | ErrorKind::NotConnected
            ) =>
        {
            Ok(true)
        }
        _ => Err("unexpected control data or read failure"),
    }
}

// DESK-002 第 3.3 步。先在同一条已握手连接上验证空闲超时，再核对强杀后的真实断开。
pub(crate) async fn check_foreground_disconnect(node: &Path) {
    let root = Root::from(TempTestDir::new_private("desk002-daemon-kill"));
    let data = root.sub("data");
    let logs = root.sub("logs");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("kill endpoint");
    check_available(&root, &endpoint, false);
    let mut child = Foreground::launch(node, &root, endpoint, &data, &logs);
    let ready = Instant::now() + LIMIT;
    let stream = loop {
        assert!(Instant::now() < ready, "foreground readiness deadline");
        if let Ok(stream) = LocalOwnerStream::try_connect(&child.endpoint) {
            break stream;
        }
        assert!(
            child.process.try_wait().expect("child startup").is_none(),
            "early exit"
        );
        let left = ready.saturating_duration_since(Instant::now());
        tokio::time::sleep(Duration::from_millis(20).min(left)).await;
    };
    let launch = kernel_identity(child.process.id()).expect("foreground identity");
    child.verify(&stream, node, launch);
    let (mut stream, _) = handshake(stream, ClientKind::LocalAdminCli, None, LIMIT)
        .expect("foreground welcome")
        .into_parts();
    assert!(!observed_disconnect(&mut stream, Duration::from_millis(20)).expect("idle check"));
    child.verify(&stream, node, launch);
    let end = Instant::now() + LIMIT;
    child.state = State::KillRequested;
    child.process.kill().expect("kill owned foreground process");
    let exit = direct::wait_until(&mut child.process, end).expect("forced foreground exit");
    assert!(!exit.success());
    assert!(
        observed_disconnect(&mut stream, end.saturating_duration_since(Instant::now()))
            .expect("disconnect check"),
        "no EOF after forced exit"
    );
    assert!(Instant::now() <= end, "foreground disconnect deadline");
    drop(stream);
    assert!(
        data.join("host.lock").is_file() && released(&root, &child.endpoint),
        "host.lock missing, still held or endpoint not closed"
    );
    child.state = State::Released;
}

#[tokio::test]
#[ignore = "targeted DESK-002 step 3.3 with only the verified debug node"]
async fn desk_002_foreground_disconnect_without_window() {
    let node = checked_node();
    check_foreground_disconnect(&node).await;
    assert!(checked_node() == node, "foreground binary changed");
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

fn sample(node: &Path, root: &Root, prior: Option<&Daemon>, round: u32) -> Daemon {
    let data = root.sub("data");
    let logs = root.sub("logs");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("endpoint");
    check_available(root, &endpoint, prior.is_some());
    for db in ["control.db", "transcript.db"] {
        assert_eq!(data.join(db).is_file(), prior.is_some());
    }
    let start = Instant::now();
    let mut child = Foreground::launch(node, root, endpoint, &data, &logs);
    let mut attempts = 0;
    let first = loop {
        attempts += 1;
        if let Some(reply) = query(&child.endpoint) {
            break reply;
        }
        assert!(child.process.try_wait().unwrap().is_none(), "early exit");
        assert!(start.elapsed() < Duration::from_secs(3), "not ready");
        std::thread::sleep(Duration::from_millis(5));
    };
    let elapsed = start.elapsed();
    let current = Daemon::inspect(&data, node);
    assert_eq!(current.launch.pid, child.process.id());
    check_status(&first, &current.status);
    if let Some(previous) = prior {
        current.compare(previous, false);
        let attach = Instant::now();
        let live = query(&child.endpoint).expect("independent connection");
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
    child.stop(node, &current, stop + LIMIT);
    let stopped = stop.elapsed();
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

fn checked_node() -> PathBuf {
    let node = PathBuf::from(std::env::var_os("AURIGA_TEST_NPKG_NODE").expect("node"));
    assert!(node.is_absolute() && node.is_file());
    let sha = std::env::var("AURIGA_TEST_NPKG_NODE_SHA256").expect("trusted digest");
    let bytes = fs::read(&node).expect("node image");
    assert!(format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&sha));
    node
}

#[test]
#[ignore = "NPKG-002 standalone release with independent build hash and a controlled history"]
fn npkg_002_standalone_node_startup() {
    let node = checked_node();
    for round in 1..5 {
        sample(
            &node,
            &Root::from(TempTestDir::new_private("npkg-initial")),
            None,
            round,
        );
    }
    let root = Root::from(TempTestDir::new_private("npkg-history"));
    let mut prior = sample(&node, &root, None, 5);
    let seeded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("fixture runtime")
            .block_on(seed_history(&root, &prior.status));
    }));
    if let Err(original) = seeded {
        root.retain("history preparation interrupted");
        std::panic::resume_unwind(original);
    }
    for round in 1..=5 {
        prior = sample(&node, &root, Some(&prior), round);
    }
    assert!(checked_node() == node, "foreground binary changed");
}
