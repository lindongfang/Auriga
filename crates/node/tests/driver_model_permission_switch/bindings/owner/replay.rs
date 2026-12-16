//! IVL-004。只有受控协议客户端在同一节点、同一主体下手动重用请求号。
use super::*;
use auriga_protocol::BlobLeaseReleaseParams;

#[path = "inflight.rs"]
mod inflight;

const REQUEST: &str = "ivl-004-original";
const NEW_REQUEST: &str = "ivl-004-independent";

async fn reconnect(mut rig: Rig) -> Rig {
    let node = rig.client.welcome_node_id.clone();
    disconnect(rig.client).await;
    assert_eq!(
        rig.host
            .connection_registry()
            .active_client_connection_count(OWNER)
            .await,
        0
    );
    rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    assert_eq!(rig.client.welcome_node_id, node);
    rig
}

fn has_receipt(rig: &Rig, request: &str) -> bool {
    rig.host
        .control_store()
        .has_persistent_key(OWNER, request, clock_ms(), 86_400_000)
        .unwrap()
}

async fn check_replay(
    rig: &mut Rig,
    command: CommandPayload,
    receipt: &CommandResponse,
    changed: &CommandPayload,
) {
    let result = rig
        .client
        .send_command_with_id(REQUEST, command)
        .await
        .unwrap();
    assert!(&result == receipt, "新连接必须获得旧请求的原回执");
    let conflict = rig
        .client
        .send_command_with_id(REQUEST, changed.clone())
        .await;
    assert_eq!(conflict.err().map(|e| e.0), Some(INVALID));
}

#[tokio::test]
async fn ivl_004_cached_release_cannot_remove_reused_or_different_image() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    let sid = rig.first().await;
    let store = store_of(&rig, &sid);
    let grant = local(&rig.host);
    let id = upload(&rig.host, &grant, "blob-replay-release", 1).await;
    let release =
        |id: &str| CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams { blob_id: id.into() });
    let cmd = release(&id);
    let receipt = rig
        .client
        .send_command_with_id(REQUEST, cmd.clone())
        .await
        .unwrap();
    assert!(matches!(&receipt, CommandResponse::BlobLeaseRelease(r) if r.accepted));
    assert!(!has_receipt(&rig, REQUEST));
    removed(&store, &id);
    let mut rig = reconnect(rig).await;
    upload(&rig.host, &grant, &id, 2).await;
    let other = upload(&rig.host, &grant, "blob-replay-different", 3).await;
    let changed = release(&other);
    check_replay(&mut rig, cmd, &receipt, &changed).await;
    assert!(!has_receipt(&rig, REQUEST));
    for (file, marker) in [(&id, 2), (&other, 3)] {
        temporary(&store, file, OWNER);
        check_bytes(&store, file, marker);
    }
    let result = rig
        .client
        .send_command_with_id(NEW_REQUEST, changed)
        .await
        .unwrap();
    assert!(matches!(result, CommandResponse::BlobLeaseRelease(r) if r.accepted));
    assert!(!has_receipt(&rig, NEW_REQUEST));
    removed(&store, &other);
    rig.subscribe(&sid).await;
    let ids = std::slice::from_ref(&id);
    rig.client
        .send_command(Route::Idle.input(&sid, ids))
        .await
        .unwrap();
    delivered(&mut rig, &sid, Route::Idle, ids).await;
    persistent(&store, &id, &sid, 2);
    rig.finish().await;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Input {
    Session(Route),
    External,
}

impl Input {
    fn command(self, rig: &Rig, sid: Option<&str>, blob: &str) -> CommandPayload {
        match self {
            Self::Session(route) => route.input(sid.unwrap(), &[blob.to_owned()]),
            Self::External => external(rig, Some(TEXT), None, Some(blob.to_owned())),
        }
    }
}

async fn persistent_replay(input: Input) {
    let (mut rig, original) = match input {
        Input::Session(route) => {
            let (rig, sid) = route.open().await;
            (rig, Some(sid))
        }
        Input::External => {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            rig.discover().await;
            (rig, None)
        }
    };
    let grant = local(&rig.host);
    let mut claims = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let old = upload(&rig.host, &grant, "blob-input-before-reconnect", 1).await;
    let command = input.command(&rig, original.as_deref(), &old);
    let receipt = rig
        .client
        .send_command_with_id(REQUEST, command.clone())
        .await
        .unwrap();
    let sid = match input {
        Input::Session(route) => {
            let sid = original.unwrap();
            match (&receipt, route) {
                (CommandResponse::SessionSteer(reply), Route::Steer) => {
                    assert_eq!(reply.session_id, sid);
                    assert_eq!(reply.turn_id, "turn-1");
                }
                (CommandResponse::SessionPrompt(reply), Route::Idle | Route::Queued) => {
                    assert_eq!(reply.session_id, sid);
                    assert!(!reply.run_id.is_empty());
                }
                _ => panic!("unexpected input response"),
            }
            delivered(&mut rig, &sid, route, std::slice::from_ref(&old)).await;
            sid
        }
        Input::External => {
            let sid = registration(&mut rig, receipt.clone()).await;
            assert!(
                rig.sample.calls().binding.inputs == [(TEXT.into(), vec![old.clone()])],
                "原始附件输入不符"
            );
            assert!(
                rig.history(&sid).await == [TEXT],
                "首次提交的历史条数或原文不符"
            );
            sid
        }
    };
    let store = store_of(&rig, &sid);
    let formal = persistent(&store, &old, &sid, 1);
    assert!(has_receipt(&rig, REQUEST));
    assert_eq!(claims.try_recv().unwrap().decision(), Some(true));
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    let history = rig.history(&sid).await;
    let before = attempts(&rig);
    let steers = rig.sample.calls().binding.steers.len();

    let mut rig = reconnect(rig).await;
    let fresh = upload(&rig.host, &grant, "blob-input-after-reconnect", 2).await;
    let changed = input.command(&rig, Some(&sid), &fresh);
    check_replay(&mut rig, command, &receipt, &changed).await;
    assert!(has_receipt(&rig, REQUEST));
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(attempts(&rig), before);
    assert_eq!(rig.sample.calls().binding.steers.len(), steers);
    assert!(rig.history(&sid).await == history, "重放改变了历史");
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    assert_eq!(persistent(&store, &old, &sid, 1), formal);
    temporary(&store, &fresh, OWNER);
    check_bytes(&store, &fresh, 2);

    let steer = input == Input::Session(Route::Steer);
    if steer {
        assert!(rig.client.read_summary(&sid).await.is_running);
        rig.subscribe(&sid).await;
    }
    let accepted = rig
        .client
        .send_command_with_id(NEW_REQUEST, changed)
        .await
        .unwrap();
    assert!(has_receipt(&rig, NEW_REQUEST));
    assert_eq!(claims.try_recv().unwrap().decision(), Some(true));
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    if steer {
        assert!(
            matches!(accepted, CommandResponse::SessionSteer(r) if r.session_id == sid && r.turn_id == "turn-1")
        );
        rig.end_turn(&sid).await;
        let calls = rig.sample.calls();
        assert_eq!(calls.binding.steers.len(), steers + 1);
        assert!(
            calls.binding.steers.last()
                == Some(&(TEXT.into(), vec![fresh.clone()], "turn-1".into())),
            "重连后追加的目标或原文不符"
        );
    } else {
        if input == Input::External {
            assert!(
                matches!(accepted, CommandResponse::ExternalSessionPrompt(r) if !r.newly_registered && r.session_id == sid && r.run_id.is_some())
            );
        } else {
            assert!(matches!(accepted, CommandResponse::SessionPrompt(r) if r.session_id == sid));
        }
        tokio::time::timeout(WAIT, async {
            while rig.client.read_summary(&sid).await.is_running {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let calls = rig.sample.calls();
        assert_eq!(calls.binding.inputs.len(), before.3 + 1);
        assert!(
            calls.binding.inputs.last() == Some(&(TEXT.into(), vec![fresh.clone()])),
            "独立请求的附件或原文不符"
        );
    }
    let mut expected = history;
    expected.push(TEXT.into());
    assert!(
        rig.history(&sid).await == expected,
        "重连后历史条数或正文不符"
    );
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    assert_eq!(persistent(&store, &old, &sid, 1), formal);
    persistent(&store, &fresh, &sid, 2);
    assert_eq!(
        attempts(&rig),
        (before.0, before.1, before.2, before.3 + usize::from(!steer))
    );
    assert!(
        rig.sample
            .calls()
            .prompts
            .iter()
            .all(|p| *p == api::TurnPromptOptions::default())
    );
    rig.finish().await;
    eprintln!(
        "IVL-004 {input:?} replay_claims=0 replay_delivery=0 conflict_rejected=true independent_claims=1"
    );
}

#[tokio::test]
async fn ivl_004_persistent_replays_do_not_claim_enqueue_or_deliver_twice() {
    for input in [
        Input::Session(Route::Idle),
        Input::Session(Route::Queued),
        Input::Session(Route::Steer),
        Input::External,
    ] {
        persistent_replay(input).await;
    }
}
