//! NPKG-003/004。只经单独构建的受控程序及真实回环端口验证，不代签真人审批。
#[cfg(windows)]
#[path = "external_client/shared.rs"]
mod shared;

use super::*;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, Command, Stdio};
use tokio::sync::mpsc;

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

struct Observer {
    process: Child,
    lines: mpsc::Receiver<String>,
}

impl Drop for Observer {
    fn drop(&mut self) {
        if matches!(self.process.try_wait(), Ok(None)) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}
impl Observer {
    fn spawn(bin: &Path) -> Self {
        let mut process = Command::new(bin)
            .arg("--controlled")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("external observer");
        let stdout = process.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel(8);
        std::thread::spawn(move || {
            for row in BufReader::new(stdout).lines() {
                let Ok(line) = row else { return };
                if line.len() > 1024 || tx.blocking_send(line).is_err() {
                    return;
                }
            }
        });
        Self { process, lines }
    }
    async fn next(&mut self) -> String {
        tokio::time::timeout(Duration::from_secs(40), self.lines.recv())
            .await
            .expect("observer deadline")
            .expect("observer closed")
    }
    fn send(&mut self, message: &str) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{message}").expect("private test channel");
    }
    async fn finish(mut self) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.process.try_wait().unwrap().is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("external exit");
        assert!(self.process.wait().unwrap().success());
        assert!(self.lines.recv().await.is_none());
    }
}

async fn exercise(exe: &Path, action: &str) {
    let tmp = TempTestDir::new("npkg-loopback");
    let ws = tmp.sub("workspace");
    fs::create_dir(&ws).expect("fixture workspace");
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "npkg-external"))
        .expect("test owner");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (address, pin) = enable_gateway_via_owner(&mut owner).await;
    assert!(address.ip().is_loopback());
    let mut remote = Observer::spawn(exe);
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
            host.shutdown().await;
            "HostShutdown"
        }
        _ => unreachable!(),
    };
    assert_eq!(remote.next().await, format!("closed {expected}"));
    remote.finish().await;
    if action != "stop" {
        host.shutdown().await;
    }
    assert!(TcpStream::connect(address).await.is_err());
    eprintln!(
        "external pid={pid} pending=denied approved=true action={action} received={expected} exit=0"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a separate remote-only Cargo root built by testing/ci/node-clients.mjs"]
async fn npkg_003_004_standalone_remote_receives_authorized_frames() {
    let bin = checked_external();
    for action in ["revoke", "notifier", "replace", "disable", "stop"] {
        exercise(&bin, action).await;
    }
    assert_eq!(checked_external(), bin);
}

// 不经过安装器。另证同一外部设备在宿主有序重启后能实签，并读到原会话、展示与附件。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the external remote-only observer and isolated test host"]
async fn npkg_013_original_device_reads_persisted_session_after_restart() {
    let exe = checked_external();
    let tmp = TempTestDir::new("npkg-retention");
    let ws = tmp.sub("workspace");
    fs::create_dir(&ws).expect("fixture workspace");
    let launch = || {
        HeadlessHost::start(new_host_config(build_test_paths(&tmp), "npkg-retention"))
            .expect("test owner")
    };
    let host = launch();
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (address, pin) = enable_gateway_via_owner(&mut owner).await;
    let node = host.node_id().to_owned();
    let mut remote = Observer::spawn(&exe);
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
    host.shutdown().await;
    assert_eq!(remote.next().await, "stopped waiting-for-port");
    assert!(TcpStream::connect(address).await.is_err());
    drop(host);

    let restored = launch();
    assert_eq!(restored.node_id(), node);
    let mut owner = InProcessProtocolClient::connect_local_owner(&restored).await;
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
    restored.shutdown().await;
    assert!(TcpStream::connect(next).await.is_err());
    assert_eq!(checked_external(), exe);
    eprintln!("external pid={pid} same-device=true same-history=true range=206 revoked=true");
}
