//! NPKG-003/004。只经单独构建的受控程序及真实回环端口验证，不代签真人审批。
#[path = "external_client/cleanup.rs"]
mod cleanup;
#[path = "../support/npkg_child.rs"]
mod direct;
#[cfg(windows)]
#[path = "external_client/shared.rs"]
mod shared;

use super::*;
use auriga_platform::process::SpawnedManagedProcess;
use direct::Root;
use futures_util::FutureExt as _;
use std::io::Write as _;
#[cfg(unix)]
use std::os::fd::OwnedFd as OwnedPipe;
#[cfg(windows)]
use std::os::windows::io::OwnedHandle as OwnedPipe;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

fn checked_external() -> PathBuf {
    let out = fs::canonicalize(
        std::env::var_os("AURIGA_TEST_EXTERNAL_CLIENTS")
            .expect("build testing/ci/node-clients.mjs first"),
    )
    .expect("private output");
    let root = fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    assert!(!out.starts_with(&root), "client must be outside workspace");
    let info: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("clients.json")).expect("manifest")).unwrap();
    let program = &info["programs"]["remote"];
    assert_eq!(program["enabled"], json!(["remote"]));
    assert_eq!(
        program["localDeps"],
        json!(["auriga-client", "auriga-protocol"])
    );
    let check = |path: &Path, expected: &serde_json::Value| {
        assert!(
            sha256_hex(&fs::read(path).expect("build input")) == expected.as_str().unwrap(),
            "stale input"
        );
    };
    check(&root.join("Cargo.lock"), &info["lock"]);
    check(
        &root.join("crates/client/Cargo.toml"),
        &info["clientManifest"],
    );
    for (source, dest) in [
        ("remote.rs", "main.rs"),
        ("session.rs", "session.rs"),
        ("witness.rs", "witness.rs"),
        ("access.rs", "access.rs"),
    ] {
        check(
            &root.join("testing/ci/node-clients").join(source),
            &program["source"][dest],
        );
    }
    let exe = out.join(format!("npkg-remote{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(
        fs::canonicalize(&exe).unwrap().parent(),
        Some(out.as_path())
    );
    check(&exe, &program["sha256"]);
    exe
}

const POLL: Duration = Duration::from_millis(5);
const EXIT_LIMIT: Duration = Duration::from_secs(5);

struct Observer<'a> {
    root: &'a Root,
    process: Child,
    stdout: Option<fs::File>,
    bytes: Vec<u8>,
    finished: bool,
}

impl<'a> Observer<'a> {
    fn spawn(bin: &Path, root: &'a Root) -> Self {
        let process = Command::new(bin)
            .arg("--controlled")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("external observer");
        let mut observer = Self {
            root,
            process,
            stdout: None,
            bytes: Vec::new(),
            finished: false,
        };
        let stdout = observer.process.stdout.take().expect("observer output");
        observer.stdout = Some(fs::File::from(OwnedPipe::from(stdout)));
        observer
    }

    fn read(&mut self) -> Result<(), &'static str> {
        SpawnedManagedProcess::test_drain_pipe(&mut self.stdout, &mut self.bytes, 8192)
            .map_err(|_| "observer output read or size limit")
    }

    async fn next(&mut self) -> String {
        let end = Instant::now() + Duration::from_secs(40);
        loop {
            if let Some(pos) = self.bytes.iter().position(|b| *b == b'\n') {
                assert!(pos <= 1024, "observer line limit");
                let mut line: Vec<_> = self.bytes.drain(..=pos).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return String::from_utf8(line).unwrap_or_else(|_| panic!("observer encoding"));
            }
            assert!(self.bytes.len() <= 1024, "observer line limit");
            assert!(self.stdout.is_some(), "observer closed");
            assert!(Instant::now() < end, "observer deadline");
            let before = self.bytes.len();
            self.read().expect("observer output");
            if before == self.bytes.len() {
                tokio::time::sleep(POLL).await;
            }
        }
    }

    fn send(&mut self, message: &str) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{message}").expect("private test channel");
    }

    async fn finish_until(&mut self, end: Instant) -> Result<(), &'static str> {
        drop(self.process.stdin.take());
        loop {
            let status = self
                .process
                .try_wait()
                .map_err(|_| "observer exit status")?;
            self.read()?;
            if !self.bytes.is_empty() {
                return Err("unexpected trailing observer output");
            }
            if let Some(status) = status {
                if !status.success() {
                    return Err("observer unsuccessful exit");
                }
                if self.stdout.is_none() {
                    self.finished = true;
                    return Ok(());
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(if status.is_some() {
                    "observer pipe still open"
                } else {
                    "observer exit deadline"
                });
            }
            tokio::time::sleep(POLL.min(left)).await;
        }
    }

    async fn finish(mut self) {
        self.finish_until(Instant::now() + EXIT_LIMIT)
            .await
            .expect("external observer finish");
    }

    fn cleanup(&mut self, end: Instant) -> Result<(), &'static str> {
        direct::reap(&mut self.process, end)?;
        while self.stdout.is_some() {
            self.bytes.clear();
            self.read()?;
            if self.stdout.is_none() {
                break;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("observer output not closed");
            }
            std::thread::sleep(POLL.min(left));
        }
        Ok(())
    }
}

impl Drop for Observer<'_> {
    fn drop(&mut self) {
        if !self.finished {
            match self.cleanup(Instant::now() + Duration::from_secs(1)) {
                Ok(()) => {
                    let _ = writeln!(
                        std::io::stderr(),
                        "NPKG observer cleanup: exited, pipe closed"
                    );
                }
                Err(reason) => self.root.retain(reason),
            }
        }
    }
}

// 同一隔离根的正常停机、重启和断言失败共用这一处收尾，已请求过的停机不重放。
struct TestHost<'a> {
    root: &'a Root,
    current: Option<Arc<HeadlessHost>>,
    stop_deadline: Option<Instant>,
}

impl TestHost<'_> {
    fn start(&mut self, config: HeadlessHostConfig) -> &HeadlessHost {
        assert!(self.current.is_none() && self.root.unchanged());
        let Ok(host) = HeadlessHost::start(config) else {
            self.root.retain("test host startup failed");
            panic!("test owner unavailable");
        };
        self.stop_deadline = None;
        self.current.insert(Arc::new(host))
    }

    async fn stop(&mut self) -> Result<(), &'static str> {
        let Some(host) = self.current.as_ref() else {
            return Ok(());
        };
        let end = self
            .stop_deadline
            .get_or_insert_with(|| Instant::now() + Duration::from_secs(15));
        let drained = host
            .shutdown_with_timeout(end.saturating_duration_since(Instant::now()))
            .await
            .is_ok()
            && host.process_registry().snapshot().drained();
        self.current = None;
        if !drained {
            self.root.retain("test host did not drain");
            return Err("host shutdown incomplete");
        }
        Ok(())
    }
}

impl Drop for TestHost<'_> {
    fn drop(&mut self) {
        if self.current.is_some() {
            self.root.retain("test host shutdown not confirmed");
        }
    }
}

async fn supervised<T>(root: &Root, run: impl AsyncFnOnce(&mut TestHost<'_>) -> T) -> T {
    let mut host = TestHost {
        root,
        current: None,
        stop_deadline: None,
    };
    let work = tokio::time::timeout(Duration::from_secs(120), run(&mut host));
    let result = std::panic::AssertUnwindSafe(work).catch_unwind().await;
    let stopped = host.stop().await;
    let value = result
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        .expect("controlled exercise deadline");
    stopped.expect("drain test host");
    value
}

async fn check_listener_closed(root: &Root, address: SocketAddr) {
    let closed = tokio::time::timeout(EXIT_LIMIT, TcpStream::connect(address)).await;
    if !matches!(closed, Ok(Err(error)) if error.kind() == std::io::ErrorKind::ConnectionRefused) {
        root.retain("test listener shutdown unconfirmed");
        panic!("test listener still open or unavailable");
    }
}

async fn exercise(exe: &Path, action: &str, hosts: &mut TestHost<'_>) {
    let tmp = hosts.root;
    let ws = tmp.sub("workspace");
    fs::create_dir(&ws).expect("fixture workspace");
    let host = hosts.start(new_host_config(build_test_paths(tmp), "npkg-external"));
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let (address, pin) = enable_gateway_via_owner(&mut owner).await;
    assert!(address.ip().is_loopback());
    let mut remote = Observer::spawn(exe, tmp);
    let (pid, id, key): (u32, String, String) =
        serde_json::from_str(&remote.next().await).expect("public test identity");
    assert!(id.starts_with("npkg-") && remote.process.id() == pid && pid != std::process::id());
    remote.send(&json!([address.to_string(), pin, host.node_id(), ws, action]).to_string());
    assert_eq!(remote.next().await, "pending-denied");
    let role = if action == "notifier" {
        RemotePeerRole::Notifier
    } else {
        RemotePeerRole::Client
    };
    approve_device_via_owner(&mut owner, &id, role, &key).await;
    remote.send("registered");
    let result = remote.next().await;
    let expected = match action {
        "revoke" | "notifier" => {
            if action == "revoke" {
                let parts = result.split_ascii_whitespace().collect::<Vec<_>>();
                let number = |i: usize, label: &str| {
                    parts[i]
                        .strip_prefix(label)
                        .unwrap()
                        .parse::<u64>()
                        .unwrap()
                };
                assert!(
                    parts.len() == 6
                        && parts[0] == "resumed"
                        && parts[3..] == ["limit=16777216", "range=206", "prompt=1"]
                );
                let applied = number(1, "applied=");
                let received = number(2, "received=");
                assert!(applied > 0 && applied < received);
                eprintln!(
                    "external remote upload=16777216 range=206 applied={applied} received={received} reconnect=true"
                );
            } else {
                assert_eq!(result, "notifier-denied");
            }
            owner
                .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
                    device_id: id,
                }))
                .await
                .expect("test revoke");
            "DeviceRevoked"
        }
        "replace" => {
            assert_eq!(result, "active");
            let (_, new_key, _) = generate_p256_device_material(87);
            approve_device_via_owner(&mut owner, &id, role, &new_key).await;
            "RepairingInvalidated"
        }
        "disable" => {
            assert_eq!(result, "active");
            owner
                .send_command(CommandPayload::RemoteDisable(
                    auriga_protocol::EmptyCommandParams {},
                ))
                .await
                .expect("hot disable");
            "HostShutdown"
        }
        "stop" => {
            assert_eq!(result, "active");
            hosts.stop().await.expect("test owner stopped");
            "HostShutdown"
        }
        _ => unreachable!(),
    };
    assert_eq!(remote.next().await, format!("closed {expected}"));
    remote.finish().await;
    if action != "stop" {
        hosts.stop().await.expect("test owner stopped");
    }
    check_listener_closed(tmp, address).await;
    eprintln!(
        "external pid={pid} pending=denied approved=true action={action} received={expected} exit=0"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a separate remote-only Cargo root built by testing/ci/node-clients.mjs"]
async fn npkg_003_004_standalone_remote_receives_authorized_frames() {
    let bin = checked_external();
    for action in ["revoke", "notifier", "replace", "disable", "stop"] {
        let tmp = Root::from(TempTestDir::new_private("npkg-loopback"));
        supervised(&tmp, async |hosts| exercise(&bin, action, hosts).await).await;
    }
    assert_eq!(checked_external(), bin);
}

// 不经过安装器。另证同一外部设备在宿主有序重启后能实签，并读到原会话、展示与附件。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the external remote-only observer and isolated test host"]
async fn npkg_013_original_device_reads_persisted_session_after_restart() {
    let exe = checked_external();
    let tmp = Root::from(TempTestDir::new_private("npkg-retention"));
    supervised(&tmp, async |hosts| retention(&exe, hosts).await).await;
    assert_eq!(checked_external(), exe);
}

async fn retention(exe: &Path, hosts: &mut TestHost<'_>) {
    let tmp = hosts.root;
    let ws = tmp.sub("workspace");
    fs::create_dir(&ws).expect("fixture workspace");
    let config = || new_host_config(build_test_paths(tmp), "npkg-retention");
    let host = hosts.start(config());
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let (address, pin) = enable_gateway_via_owner(&mut owner).await;
    let node = host.node_id().to_owned();
    let mut remote = Observer::spawn(exe, tmp);
    let (pid, id, key): (u32, String, String) =
        serde_json::from_str(&remote.next().await).expect("public test identity");
    assert!(id.starts_with("npkg-") && remote.process.id() == pid && pid != std::process::id());
    remote.send(&json!([address.to_string(), pin, node, ws, "retention"]).to_string());
    assert_eq!(remote.next().await, "pending-denied");
    approve_device_via_owner(&mut owner, &id, RemotePeerRole::Client, &key).await;
    remote.send("registered");
    assert!(remote.next().await.starts_with("resumed applied="));
    assert_eq!(
        remote.next().await,
        "ready-for-stop original-history=true range=206"
    );
    drop(owner);
    hosts.stop().await.expect("test owner stopped");
    assert_eq!(remote.next().await, "stopped waiting-for-port");
    check_listener_closed(tmp, address).await;

    let restored = hosts.start(config());
    assert_eq!(restored.node_id(), node);
    let mut owner = InProcessProtocolClient::connect_local_owner(restored).await;
    let CommandResponse::RemoteStatus(status) = owner
        .send_command(CommandPayload::RemoteStatus(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .unwrap()
    else {
        panic!("gateway status")
    };
    let (next, spki) = if status.enabled {
        (
            status.listen_addr.unwrap().parse::<SocketAddr>().unwrap(),
            status.tls_spki_fingerprint.unwrap(),
        )
    } else {
        enable_gateway_via_owner(&mut owner).await
    };
    assert!(next.ip().is_loopback() && next.ip() == address.ip() && spki == pin);
    fs::write(ws.join("waiting"), next.port().to_string()).unwrap();
    fs::rename(ws.join("waiting"), ws.join("restart-port")).unwrap();
    assert_eq!(
        remote.next().await,
        "retained identity=true signed=true history=true range=206 denied-admin=true"
    );
    assert_eq!(remote.process.id(), pid);
    owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: id,
        }))
        .await
        .expect("revoke original device");
    assert_eq!(remote.next().await, "closed DeviceRevoked");
    remote.finish().await;
    hosts.stop().await.expect("restored owner stopped");
    check_listener_closed(tmp, next).await;
    eprintln!("external pid={pid} same-device=true same-history=true range=206 revoked=true");
}
