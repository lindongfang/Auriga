//! 工作区外只构建 remote。新密钥仅驻进程内存，配对码只从管道读取。
mod access;
mod session;
mod witness;

use access::{Device, Target};
use auriga_client::{
    Client, Error,
    protocol::{AccessScope, ClientKind, CommandPayload, DisconnectReason, SessionListParams},
    remote::{self, ConnectFailure},
};
use std::{io::Write as _, time::Duration};
use tokio::time::timeout;

fn signal(message: &str) {
    println!("{message}");
    std::io::stdout().flush().expect("signal");
}

async fn run() {
    let mode = std::env::args().nth(1).expect("mode");
    let device = Device::fresh();
    let manual = matches!(mode.as_str(), "--pair" | "--retain" | "--observe-shared");
    let mut target = match mode.as_str() {
        "--pair" | "--retain" | "--observe-shared" => device.pair().await,
        "--controlled" => device.test_target(),
        _ => panic!("choose --controlled, --pair, --observe-shared or --retain"),
    };

    let kind = ClientKind::RemoteSessionClient;
    let role = if target.next == "notifier" {
        ClientKind::RemoteNotifierRelay
    } else {
        kind
    };
    let mismatch = remote::connect(
        &target.authority,
        &target.host,
        &"0".repeat(64),
        &target.node,
        role,
        || panic!("must not sign a mismatched peer"),
    )
    .await;
    assert!(matches!(mismatch, Err(ConnectFailure::SpkiMismatch(_))));
    if !manual {
        assert!(matches!(
            device.connect(&target, role).await,
            Err(ConnectFailure::AuthRejected(_))
        ));
        signal("pending-denied");
        let mut response = String::new();
        std::io::stdin().read_line(&mut response).unwrap();
        assert_eq!(response.trim(), "registered");
    }
    let mut client = device
        .connect(&target, role)
        .await
        .expect("authorized peer");
    let welcome = client.welcome().unwrap();
    assert!(welcome.node_id == target.node);
    if role == ClientKind::RemoteNotifierRelay {
        assert_eq!(welcome.granted_scope, AccessScope::RemoteNotifier);
        assert!(matches!(
            device.connect(&target, kind).await,
            Err(ConnectFailure::AuthRejected(_))
        ));
        assert_eq!(
            client
                .command(
                    "no".into(),
                    CommandPayload::SessionList(SessionListParams::default())
                )
                .await,
            Err(Error::Denied)
        );
        assert_eq!(client.sent_frames(), 0);
        session::notifier_denied(&device, &target).await;
        signal("notifier-denied");
    } else {
        assert_eq!(welcome.granted_scope, AccessScope::RemoteClient);
        if mode == "--observe-shared" || target.next == "shared" {
            witness::observe(&mut client, &target).await;
        } else if matches!(target.next.as_str(), "revoke" | "manual" | "retention") {
            let (restored, sample) = session::exercise(client, &device, &target).await;
            let (applied, received) = (sample.applied, sample.received);
            signal(&format!(
                "resumed applied={applied} received={received} limit=16777216 range=206 prompt=1"
            ));
            client = if mode == "--retain" || target.next == "retention" {
                retained_client(restored, &device, &mut target, &sample).await
            } else {
                restored
            };
        } else {
            session::read_status(&mut client, &target).await;
            signal("active");
        }
    }
    if manual {
        eprintln!("请在受信终端核对并撤销本次测试设备。");
    }
    let expected = match target.next.as_str() {
        "revoke" | "notifier" | "manual" | "retention" | "shared" => {
            DisconnectReason::DeviceRevoked
        }
        "replace" => DisconnectReason::RepairingInvalidated,
        "disable" | "stop" => DisconnectReason::HostShutdown,
        _ => panic!("unexpected action"),
    };
    wait_for_end(&mut client, &target, expected).await;
    if expected != DisconnectReason::HostShutdown {
        assert!(matches!(
            device.connect(&target, role).await,
            Err(ConnectFailure::AuthRejected(_))
        ));
        session::withdrawn(&device, &target).await;
    }
    signal(&format!("closed {expected:?}"));
}

// 手动分支只接受本轮独立测试人员交付的回环端口。身份、证书固定值和密钥均不重建。
async fn retained_client(
    mut original: Client,
    device: &Device,
    target: &mut Target,
    sample: &session::Sample,
) -> Client {
    let signal_path = if target.next == "manual" {
        let path =
            std::path::PathBuf::from(std::env::args_os().nth(3).expect("private port signal"));
        assert!(path.is_absolute());
        path
    } else {
        std::path::Path::new(&target.workspace).join("restart-port")
    };
    assert!(!signal_path.try_exists().unwrap());
    let before = sample.read_back(device, target).await;
    signal("ready-for-stop original-history=true range=206");
    wait_for_end(&mut original, target, DisconnectReason::HostShutdown).await;
    drop(original);
    signal("stopped waiting-for-port");
    let port = timeout(
        Duration::from_secs(if target.next == "manual" { 1800 } else { 30 }),
        async {
            while !signal_path.try_exists().unwrap() {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            let info = std::fs::symlink_metadata(&signal_path).unwrap();
            assert!(info.is_file() && info.len() <= 8);
            let value = std::fs::read_to_string(&signal_path).unwrap();
            value
                .trim()
                .parse::<std::num::NonZeroU16>()
                .expect("numeric port")
        },
    )
    .await
    .expect("port not supplied");
    let mut address: std::net::SocketAddr = target.authority.parse().unwrap();
    assert!(address.ip().is_loopback());
    address.set_port(port.get());
    target.authority = address.to_string();
    let after = sample.read_back(device, target).await;
    assert!(before == after, "different retained history");
    let client = device
        .connect(target, ClientKind::RemoteSessionClient)
        .await
        .unwrap();
    assert!(client.welcome().unwrap().granted_scope == AccessScope::RemoteClient);
    signal("retained identity=true signed=true history=true range=206 denied-admin=true");
    client
}

async fn wait_for_end(client: &mut Client, target: &Target, expected: DisconnectReason) {
    let limit = if target.next == "manual" { 300 } else { 15 };
    timeout(Duration::from_secs(limit), async {
        loop {
            match client.next().await {
                Ok(auriga_client::protocol::ServerFrame::WatchUpdate { .. }) => continue,
                Err(Error::Goodbye(reason)) if reason == expected => break,
                _ => panic!("expected final reason"),
            }
        }
        assert!(matches!(client.next().await, Err(Error::Closed)));
    })
    .await
    .expect("end deadline");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    std::panic::set_hook(Box::new(|p| {
        if let Some(at) = p.location() {
            let file = std::path::Path::new(at.file())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("check");
            eprintln!("external check failed in {file} at line {}", at.line());
        }
    }));
    let total = if std::env::args().nth(1).as_deref() == Some("--retain") {
        2700
    } else {
        650
    };
    timeout(Duration::from_secs(total), run())
        .await
        .expect("external deadline");
}
