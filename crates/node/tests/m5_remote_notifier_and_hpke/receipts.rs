//! DREG-010 仅经测试节点本机回环通道验证当前身份和旧回执的归属。
use super::*;
use ContractErrorCategory as Error;
type Peer = WebSocketStream<TlsStream<TcpStream>>;
const DEVICE: &str = "continuity";
const KEY: &str = "same-create";
const WAIT: Duration = Duration::from_secs(6);

pub(super) fn create(ws: &Path, title: &str) -> CommandPayload {
    CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: ws.display().to_string(),
        harness_id: "mock".into(),
        title: Some(title.into()),
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: BTreeMap::new(),
    })
}

async fn open(
    manager: &mut InProcessProtocolClient,
    endpoint: &WsEndpoint<'_>,
    seed: u8,
    role: RemotePeerRole,
    round: u8,
) -> Peer {
    let (key, public, _) = generate_p256_device_material(seed);
    approve_device_via_owner(manager, DEVICE, role, &public).await;
    let (kind, scope, features) = match role {
        RemotePeerRole::Client => (
            ClientKind::RemoteSessionClient,
            AccessScope::RemoteClient,
            vec![],
        ),
        RemotePeerRole::Notifier => (
            ClientKind::RemoteNotifierRelay,
            AccessScope::RemoteNotifier,
            vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.into()],
        ),
        RemotePeerRole::Unknown => unreachable!(),
    };
    let (peer, _, _) = connect_authenticated_ws(
        endpoint,
        WsPeerCreds {
            signing_key: &key,
            device_id: DEVICE,
            kind,
            features,
            expected_scope: scope,
            jti: &format!("dreg-continuity-{round:04}"),
        },
    )
    .await;
    peer
}

async fn revoke(manager: &mut InProcessProtocolClient, mut peer: Peer) -> u64 {
    let result = manager
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: DEVICE.into(),
        }))
        .await
        .unwrap();
    let CommandResponse::DeviceRevoke(record) = result else {
        panic!("revoke")
    };
    assert!(record.revoked && record.device_id == DEVICE);
    assert!(matches!(
        ws_recv_server_frame(&mut peer, WAIT).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked
        })
    ));
    record.auth_generation.unwrap()
}

async fn issue(peer: &mut Peer, command: CommandPayload) -> CommandOutcome {
    ws_send_frame(
        peer,
        &ClientFrame::Command {
            request_id: KEY.into(),
            command,
        },
    )
    .await;
    let Some(ServerFrame::CommandResult {
        request_id,
        outcome,
    }) = ws_recv_server_frame(peer, WAIT).await
    else {
        panic!("command result")
    };
    assert_eq!(request_id, KEY);
    outcome
}

fn rejects(outcome: &CommandOutcome, expected: Error) {
    assert!(matches!(outcome,CommandOutcome::Err{category,..} if *category==expected));
}

async fn rounds(host: &HeadlessHost, ws: &Path) {
    use RemotePeerRole::{Client, Notifier};
    let mut manager = InProcessProtocolClient::connect_local_owner(host).await;
    let (addr, spki) = enable_gateway_via_owner(&mut manager).await;
    assert!(addr.ip().is_loopback());
    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: host.node_id(),
    };
    let mut peer = open(&mut manager, &endpoint, 41, Client, 0).await;
    let command = create(ws, "first");
    let original = issue(&mut peer, command.clone()).await;
    let CommandOutcome::Ok {
        response: CommandResponse::SessionCreate(remote),
    } = &original
    else {
        panic!("remote create")
    };
    let CommandResponse::SessionCreate(local) = manager
        .send_command_with_id(KEY, command.clone())
        .await
        .unwrap()
    else {
        panic!("local create")
    };
    assert_ne!(local.session_id, remote.session_id);
    let mut generation = revoke(&mut manager, peer).await;
    for (round, seed, role) in [
        (1, 41, Client),
        (2, 42, Client),
        (3, 41, Notifier),
        (4, 41, Client),
    ] {
        let mut peer = open(&mut manager, &endpoint, seed, role, round).await;
        let same = issue(&mut peer, command.clone()).await;
        let changed = issue(&mut peer, create(ws, "other")).await;
        if role == Notifier {
            rejects(&same, Error::Unauthorized);
            rejects(&changed, Error::Unauthorized);
        } else {
            if seed == 41 {
                assert_eq!(same, original);
            } else {
                rejects(&same, Error::ReceiptUnavailable);
            }
            rejects(&changed, Error::InvalidRequest);
        }
        let next = revoke(&mut manager, peer).await;
        assert!(next > generation);
        generation = next;
        assert_eq!(host.control_store().list_sessions(false).unwrap().len(), 2);
    }
    assert_eq!(
        manager.send_command_with_id(KEY, command).await.unwrap(),
        CommandResponse::SessionCreate(local)
    );
    eprintln!(
        "DREG-010 loopback welcomes=5 revoked_goodbyes=5 original_replays=2 different_subject=1 notifier_denials=2 created=2"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_010_repair_on_loopback_rechecks_role_and_subject() {
    let tmp = TempTestDir::new("dreg-repair");
    let ws = tmp.sub("workspace");
    fs::create_dir(&ws).unwrap();
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "dreg-repair")).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(50), rounds(&host, &ws)).await;
    host.shutdown().await;
    result.expect("loopback repair");
    let db = rusqlite::Connection::open_with_flags(
        tmp.sub("data").join("control.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let (_, public, _) = generate_p256_device_material(41);
    let subject = Sha256::digest(STANDARD.decode(public).unwrap());
    let digest = Sha256::digest(serde_json::to_vec(&create(&ws, "first")).unwrap());
    for (client, hash) in [
        ("device:continuity", format!("{digest:x}:{subject:x}")),
        ("local:owner", format!("{digest:x}")),
    ] {
        let saved:String=db.query_row("SELECT fingerprint FROM command_idempotency WHERE client_id=?1 AND request_id=?2 AND kind='SessionCreate'",(client,KEY),|r|r.get(0)).unwrap();
        assert!(saved.eq(&hash), "wrong receipt subject");
    }
}
