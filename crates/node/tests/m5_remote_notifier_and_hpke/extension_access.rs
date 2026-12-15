//! 分别验证入口协商、主体授权和已执行请求号，拒绝结果必须来自生产控制面。
use super::*;
use auriga_protocol::{
    ExtensionKind as K, ExtensionOp as Op, FEATURE_READ_ONLY_EXTENSIONS_V1 as FEATURE,
};
use extension_owner::{Owner, owner};

const ID: &str = "counter";
const COMPLETED: Option<K> = Some(K::TurnCompleted);

fn extension_commands(o: &Owner) -> [(&'static str, CommandPayload); 4] {
    [
        ("status-ok", o.op(ID, Op::Status, None)),
        ("grant-ok", o.op(ID, Op::Grant, COMPLETED)),
        ("fresh-query", o.op(ID, Op::Status, None)),
        ("fresh-disable", o.op(ID, Op::Disable, None)),
    ]
}

fn assert_unauthorized(frame: ServerFrame, key: &str) {
    assert!(matches!(frame,ServerFrame::CommandResult{request_id,
        outcome:CommandOutcome::Err{category:ContractErrorCategory::Unauthorized,..}} if request_id==key));
}

async fn reject_without_hello(host: &HeadlessHost, o: &Owner) {
    let (tx, mut rx) = host.open_in_process_channel();
    tx.send(ClientFrame::Command {
        request_id: "grant-ok".into(),
        command: o.op(ID, Op::Grant, COMPLETED),
    })
    .await
    .unwrap();
    assert!(matches!(
        rx.recv().await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        })
    ));
    assert!(rx.recv().await.is_none());
}

fn admin(host: &HeadlessHost, o: &Owner) {
    use local_pump::{receive, send};
    let mut stream = auriga_platform::ipc::LocalOwnerStream::connect(host.endpoint()).unwrap();
    let mut hello = HelloFrame::current(ClientKind::LocalAdminCli);
    hello.features = vec![FEATURE.into()];
    send(
        &mut stream,
        &ClientFrame::Hello {
            hello,
            device_assertion: None,
        },
    );
    let ServerFrame::Welcome { welcome } = receive(&mut stream) else {
        panic!("no admin handshake")
    };
    assert_eq!(welcome.granted_scope, AccessScope::LocalAdmin);
    assert_eq!(welcome.accepted_features, [FEATURE]);
    for (id, command) in extension_commands(o) {
        send(
            &mut stream,
            &ClientFrame::Command {
                request_id: id.into(),
                command,
            },
        );
        assert_unauthorized(receive(&mut stream), id);
    }
}

pub(super) fn relay_commands() -> [(&'static str, CommandPayload); 2] {
    [
        (
            "denied-prompt",
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: "synthetic-session".into(),
                text: "synthetic".into(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: BTreeMap::new(),
            }),
        ),
        (
            "denied-decision",
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: "synthetic-session".into(),
                approval_id: "synthetic-request".into(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".into(),
                },
            }),
        ),
    ]
}

async fn remote_roles(host: &HeadlessHost, o: &Owner, manager: &mut InProcessProtocolClient) {
    let (addr, spki) = enable_gateway_via_owner(manager).await;
    let ep = WsEndpoint {
        addr,
        spki: &spki,
        node_id: host.node_id(),
    };
    for (seed, id, role, kind, scope) in [
        (
            93,
            "dreg-client",
            RemotePeerRole::Client,
            ClientKind::RemoteSessionClient,
            AccessScope::RemoteClient,
        ),
        (
            94,
            "dreg-notifier",
            RemotePeerRole::Notifier,
            ClientKind::RemoteNotifierRelay,
            AccessScope::RemoteNotifier,
        ),
    ] {
        let (key, public, _) = generate_p256_device_material(seed);
        approve_device_via_owner(manager, id, role, &public).await;
        let features = if role == RemotePeerRole::Notifier {
            vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.into(), FEATURE.into()]
        } else {
            vec![FEATURE.into()]
        };
        let (mut ws, accepted, _) = connect_authenticated_ws(
            &ep,
            WsPeerCreds {
                signing_key: &key,
                device_id: id,
                kind,
                features: features.clone(),
                expected_scope: scope,
                jti: &format!("jti-{id}-extension-01"),
            },
        )
        .await;
        assert_eq!(accepted, features);
        let mut commands = Vec::from(extension_commands(o));
        if role == RemotePeerRole::Notifier {
            commands.extend(relay_commands());
        }
        for (request_id, command) in commands {
            ws_send_frame(
                &mut ws,
                &ClientFrame::Command {
                    request_id: request_id.into(),
                    command,
                },
            )
            .await;
            let frame = ws_recv_server_frame(&mut ws, Duration::from_secs(4))
                .await
                .unwrap();
            assert_unauthorized(frame, request_id);
        }
        ws.close(None).await.unwrap();
    }
}

async fn exercise_roles(host: &HeadlessHost) {
    let mut o = owner(host, true).await;
    let mut manager = InProcessProtocolClient::connect_local_owner(host).await;
    o.change("enable", ID, Op::Enable, None).await;
    let given = o.change("grant-ok", ID, Op::Grant, COMPLETED).await;
    assert_eq!(given.grants, [K::TurnCompleted]);
    assert_eq!(o.change("status-ok", ID, Op::Status, None).await, given);
    reject_without_hello(host, &o).await;
    for (key, cmd) in extension_commands(&o) {
        assert!(matches!(
            manager.send_command_with_id(key, cmd).await,
            Err((ContractErrorCategory::InvalidRequest, _))
        ));
    }
    admin(host, &o);
    remote_roles(host, &o, &mut manager).await;
    assert_eq!(o.status(ID).await, given);
    o.wait(ID, 0).await;
    assert_eq!(o.change("grant-ok", ID, Op::Grant, COMPLETED).await, given);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_002_003_real_roles_cannot_manage_subscriptions_or_reuse_owner_keys() {
    let tmp = TempTestDir::new("dreg-roles");
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "dreg-roles")).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(40), exercise_roles(&host)).await;
    host.shutdown().await;
    result.expect("role checks");
}
