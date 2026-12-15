//! 分别验证入口协商、主体授权和已执行请求号，拒绝结果必须来自生产控制面。
use super::*;
use auriga_protocol::{
    ExtensionKind as K, ExtensionOp as Op, FEATURE_READ_ONLY_EXTENSIONS_V1 as FEATURE,
};
use extension_owner::{Owner, owner};

use crate::registration::{Baseline, ID, ORDERS, Pair};
const COMPLETED: Option<K> = Some(K::TurnCompleted);

fn extension_commands(o: &Owner, target: &str) -> [(&'static str, CommandPayload); 4] {
    [
        ("status-ok", o.op(target, Op::Status, None)),
        ("grant-ok", o.op(target, Op::Grant, COMPLETED)),
        ("fresh-query", o.op(target, Op::Status, None)),
        ("fresh-disable", o.op(target, Op::Disable, None)),
    ]
}

fn assert_unauthorized(frame: ServerFrame, key: &str) {
    assert!(matches!(frame,ServerFrame::CommandResult{request_id,
        outcome:CommandOutcome::Err{category:ContractErrorCategory::Unauthorized,..}} if request_id==key));
}

async fn reject_without_hello(host: &HeadlessHost, o: &Owner, target: &str) {
    let (tx, mut rx) = host.open_in_process_channel();
    tx.send(ClientFrame::Command {
        request_id: "grant-ok".into(),
        command: o.op(target, Op::Grant, COMPLETED),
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

async fn admin(host: &HeadlessHost, o: &mut Owner, granted: &Baseline) {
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
    for (id, command) in extension_commands(o, &granted.status.extension_id) {
        send(
            &mut stream,
            &ClientFrame::Command {
                request_id: id.into(),
                command,
            },
        );
        assert_unauthorized(receive(&mut stream), id);
        granted.unchanged(host, o).await;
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

async fn remote_roles(
    host: &HeadlessHost,
    o: &mut Owner,
    manager: &mut InProcessProtocolClient,
    granted: &Baseline,
) {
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
        let mut commands = Vec::from(extension_commands(o, &granted.status.extension_id));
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
            granted.unchanged(host, o).await;
        }
        ws.close(None).await.unwrap();
    }
}

async fn exercise_roles(host: &HeadlessHost, target: &str) {
    let mut o = owner(host, true).await;
    let mut manager = InProcessProtocolClient::connect_local_owner(host).await;
    o.change("enable", target, Op::Enable, None).await;
    let given = o.change("grant-ok", target, Op::Grant, COMPLETED).await;
    assert_eq!(given.grants, [K::TurnCompleted]);
    assert_eq!(o.change("status-ok", target, Op::Status, None).await, given);
    let granted = Baseline::read(host, &mut o, target).await;
    assert_eq!(granted.status, given);
    assert_eq!(granted.policy, Some((true, 2)));
    assert_eq!(granted.grants, [(1, 2)]);
    reject_without_hello(host, &o, target).await;
    granted.unchanged(host, &mut o).await;
    let mut plain = owner(host, false).await;
    for (key, cmd) in extension_commands(&o, target) {
        assert!(matches!(
            plain.send(key, cmd).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        granted.unchanged(host, &mut o).await;
    }
    admin(host, &mut o, &granted).await;
    remote_roles(host, &mut o, &mut manager, &granted).await;
    o.wait(target, 0).await;
    assert_eq!(
        o.change("grant-ok", target, Op::Grant, COMPLETED).await,
        given
    );
    granted.unchanged(host, &mut o).await;
    assert!(
        o.change("final", target, Op::Revoke, COMPLETED)
            .await
            .grants
            .is_empty()
    );
    let revoked = Baseline::read(host, &mut o, target).await;
    assert_eq!(revoked.policy, Some((true, 3)));
    assert!(revoked.grants.is_empty() && revoked.status.grants.is_empty());
}

async fn check_roles(pair: Option<&Arc<Pair>>) {
    let tmp = TempTestDir::new("dreg-roles");
    let cfg = new_host_config(build_test_paths(&tmp), "dreg-roles");
    let (host, target) = if let Some(pair) = pair {
        (pair.start_with(cfg).await, ID)
    } else {
        (HeadlessHost::start(cfg).unwrap(), "counter")
    };
    let result = tokio::time::timeout(Duration::from_secs(40), exercise_roles(&host, target)).await;
    host.shutdown().await;
    result.expect("role checks");
    if let Some(pair) = pair {
        assert!(pair.sink.events().is_empty() && pair.peer.events().is_empty());
        assert_eq!(pair.driver.calls().creates, 0);
        pair.assert_rejected();
        eprintln!(
            "DREG-002 {:?} roles=4 first_frame=denied owner_revoke=true",
            pair.first
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_002_003_real_roles_cannot_manage_subscriptions_or_reuse_owner_keys() {
    check_roles(None).await;
    for order in ORDERS {
        check_roles(Some(&Pair::new(order))).await;
    }
}
