//! 独立 Cargo 根，只启用 auriga-client/local。期望节点由独立 CLI 查询经标准输入传入。
use auriga_client::{
    local::{
        LocalOwnerEndpoint, LocalOwnerStream, handshake, read_server_frame_poll, write_client_frame,
    },
    protocol::{
        AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        ContractErrorCategory, DisconnectReason, EmptyCommandParams, HelloFrame, PROTOCOL_VERSION,
        ServerFrame, SessionListParams, SessionRenameParams, SubscriptionTarget, WatchTopic,
    },
};
use std::{path::PathBuf, sync::atomic::AtomicBool, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(5);

fn exchange(stream: &mut LocalOwnerStream, request: ClientFrame) -> ServerFrame {
    write_client_frame(stream, &request).expect("write frame");
    read_server_frame_poll(stream, TIMEOUT, &AtomicBool::new(false))
        .expect("response")
        .expect("deadline")
}

fn hello(kind: ClientKind) -> ClientFrame {
    ClientFrame::Hello {
        hello: HelloFrame::current(kind),
        device_assertion: None,
    }
}

fn main() {
    std::panic::set_hook(Box::new(|p| {
        eprintln!(
            "local check failed at line {}",
            p.location().map_or(0, |l| l.line())
        );
    }));
    let data = PathBuf::from(std::env::args_os().nth(1).expect("root"));
    let mut expected = String::new();
    std::io::stdin()
        .read_line(&mut expected)
        .expect("node from CLI");
    let expected = expected.trim();
    assert!(!expected.is_empty());
    let ep = LocalOwnerEndpoint::for_data_dir(&data).expect("endpoint");
    let open = || LocalOwnerStream::connect(&ep).expect("owner stream");
    let expected_peer = Some(expected);
    let admin = ClientKind::LocalAdminCli;
    let gui = ClientKind::LocalWorkbench;
    let valid = handshake(open(), admin, expected_peer, TIMEOUT).expect("local admin");
    assert_eq!(valid.welcome().granted_scope, AccessScope::LocalAdmin);
    let (mut stream, _) = valid.into_parts();
    let command = |id: &str, command| ClientFrame::Command {
        request_id: id.into(),
        command,
    };
    let status = command(
        "identity",
        CommandPayload::HostStatus(EmptyCommandParams {}),
    );
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::HostStatus(snapshot),
            },
    } = exchange(&mut stream, status)
    else {
        panic!("status")
    };
    assert_eq!(request_id, "identity");
    assert!(snapshot.node_id == expected && snapshot.protocol_version == PROTOCOL_VERSION);
    assert!(!snapshot.remote_gateway_enabled && snapshot.identity_fingerprint.is_some());
    for (id, op) in [
        (
            "read",
            CommandPayload::SessionList(SessionListParams {
                include_archived: true,
            }),
        ),
        (
            "write",
            CommandPayload::SessionRename(SessionRenameParams {
                session_id: "npkg-local-refusal".into(),
                title: None,
            }),
        ),
    ] {
        assert!(matches!(exchange(&mut stream, command(id, op)),
            ServerFrame::CommandResult { request_id, outcome: CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized, ..
            }} if request_id == id));
    }
    assert!(matches!(
        exchange(&mut stream, hello(admin)),
        ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        }
    ));
    assert!(read_server_frame_poll(&mut stream, TIMEOUT, &AtomicBool::new(false)).is_err());
    // 宿主实际授予的范围与 Client 拒绝降级分别核实。
    let mut raw = open();
    assert!(matches!(exchange(&mut raw, hello(gui)),
        ServerFrame::Welcome { welcome } if welcome.node_id == expected &&
            welcome.granted_scope == AccessScope::LocalAdmin));
    assert!(matches!(exchange(&mut raw, ClientFrame::Subscribe {
        subscription_id: "sessions".into(),
        target: SubscriptionTarget::Watch { topic: WatchTopic::SessionsSummary },
    }), ServerFrame::SubscriptionRejected {
        category: ContractErrorCategory::Unauthorized, subscription_id, ..
    } if subscription_id == "sessions"));
    assert!(
        matches!(handshake(open(), gui, expected_peer, TIMEOUT), Err(reason) if reason.contains("LocalOwner"))
    );
    assert!(
        matches!(handshake(open(), admin, Some("npkg-wrong-node"), TIMEOUT), Err(reason) if reason.contains("节点标识"))
    );
    let mut old = HelloFrame::current(admin);
    old.protocol_version = PROTOCOL_VERSION + 1;
    assert!(matches!(
        exchange(
            &mut open(),
            ClientFrame::Hello {
                hello: old,
                device_assertion: None,
            }
        ),
        ServerFrame::Goodbye {
            reason: DisconnectReason::ProtocolIncompatible
        }
    ));
    println!(
        "local pid={} status=matched scope=LocalAdmin read=denied write=denied duplicate=closed self-report=LocalAdmin client-downgrade=denied wrong-node=denied wrong-version=denied",
        std::process::id()
    );
}
