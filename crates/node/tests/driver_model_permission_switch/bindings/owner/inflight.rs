//! IVL-004。旧连接不再接收回执，用新连接观察同号请求的合并与唯一派发。
use super::*;
use auriga_protocol::{ClientFrame, CommandOutcome};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Release,
    Input(Input),
}

impl Operation {
    async fn open(self) -> (Rig, String) {
        match self {
            Self::Release => Route::Idle.open().await,
            Self::Input(Input::Session(route)) => route.open().await,
            Self::Input(Input::External) => {
                let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
                rig.discover().await;
                let bind = external(&rig, None, None, None);
                let CommandResponse::ExternalSessionPrompt(target) =
                    rig.client.send_command(bind).await.unwrap()
                else {
                    panic!("external registration")
                };
                assert!(target.newly_registered && target.run_id.is_none());
                (rig, target.session_id)
            }
        }
    }

    fn command(self, rig: &Rig, sid: &str, id: &str) -> CommandPayload {
        match self {
            Self::Release => {
                CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams { blob_id: id.into() })
            }
            Self::Input(input) => input.command(rig, Some(sid), id),
        }
    }
}

async fn start(client: &InProcessProtocolClient, command: &CommandPayload) {
    client
        .send_raw(ClientFrame::Command {
            request_id: REQUEST.into(),
            command: command.clone(),
        })
        .await;
}

async fn joined(client: &mut InProcessProtocolClient) -> CommandOutcome {
    let Some(ServerFrame::CommandResult {
        request_id,
        outcome,
    }) = client.next_frame(WAIT).await
    else {
        panic!("missing joined response")
    };
    assert_eq!(request_id, REQUEST);
    assert!(matches!(
        outcome,
        CommandOutcome::Err {
            category: INVALID,
            ..
        }
    ));
    outcome
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Pause {
    Leader,
    Claim,
    ClaimAfterResume,
}

async fn exercise(op: Operation, pause: Pause) {
    let (mut rig, sid) = op.open().await;
    let grant = local(&rig.host);
    let store = store_of(&rig, &sid);
    let history = rig.history(&sid).await;
    let mut expected = attempts(&rig);
    if pause == Pause::ClaimAfterResume {
        assert_eq!(op, Operation::Input(Input::External));
        assert_eq!(rig.sample.calls().resumes, [NATIVE]);
        rig.host.app().unload_session(&sid).await;
        assert_eq!(rig.sample.calls().closed, 2);
        expected.1 += 1;
    }
    let mut trace = Trace::new(&rig.host);
    let old = upload(&rig.host, &grant, "blob-ivl-reused-old", 1).await;
    let cmd = op.command(&rig, &sid, &old);
    let mut claims = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let (tx, mut stages) = tokio::sync::mpsc::channel(8);
    let (release, gate) = oneshot::channel();
    assert!(
        rig.host
            .app()
            .observe_test_command(OWNER, REQUEST, tx, gate)
    );
    start(&rig.client, &cmd).await;
    assert_eq!(stages.recv().await, Some("leader"));
    // 第二组停在执行体等待认领的时刻。写线程尚未收件，仍可完成旧清理和新暂存。
    let (leader, pending) = if pause == Pause::Leader {
        (Some(release), None)
    } else {
        let probe = Guard::hold(&store, Step::Submitted);
        release.send(()).unwrap();
        assert_eq!(stages.recv().await, Some("dispatch"));
        probe.reached(Step::Submitted).await;
        let ticket = claims.recv().await.unwrap();
        assert_eq!(ticket.decision(), None);
        if pause == Pause::ClaimAfterResume {
            assert_eq!(rig.sample.calls().resumes, [NATIVE, NATIVE]);
        }
        (None, Some((probe, ticket)))
    };
    let mut rig = reconnect(rig).await;
    cleanup_count(&mut trace, 1, 1);
    removed(&store, &old);
    upload(&rig.host, &grant, &old, 2).await;
    let other = upload(&rig.host, &grant, "blob-ivl-other-fresh", 3).await;
    let changed = op.command(&rig, &sid, &other);
    let mut peer = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    start(&rig.client, &cmd).await;
    assert_eq!(stages.recv().await, Some("waiter"));
    let conflict = peer.send_command_with_id(REQUEST, changed).await;
    assert_eq!(conflict.err().map(|e| e.0), Some(INVALID));
    start(&peer, &cmd).await;
    assert_eq!(stages.recv().await, Some("waiter"));
    assert!(matches!(stages.try_recv(), Err(TryRecvError::Empty)));
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    assert!(!has_receipt(&rig, REQUEST));
    tokio::select! {
        biased;
        _ = rig.client.recv_frame() => panic!("first waiter completed before leader"),
        _ = peer.recv_frame() => panic!("second waiter completed before leader"),
        () = std::future::ready(()) => {}
    }
    if let Some(leader) = leader {
        leader.send(()).unwrap();
        assert_eq!(stages.recv().await, Some("dispatch"));
    } else if let Some((probe, ticket)) = &pending {
        assert_eq!(ticket.decision(), None);
        assert_eq!(probe.0.steps(), [Step::Submitted]);
        probe.resume();
    }
    let first = joined(&mut rig.client).await;
    assert!(joined(&mut peer).await == first, "同号等待者的回执不同");
    assert!(matches!(stages.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(has_receipt(&rig, REQUEST), op != Operation::Release);
    if let Some((probe, ticket)) = pending {
        probe.check(&[Step::Submitted, Step::Received, Step::Rejected]);
        assert_eq!(ticket.decision(), Some(false));
    } else if op != Operation::Release {
        assert_eq!(claims.try_recv().unwrap().decision(), Some(false));
    }
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    disconnect(peer).await;
    cleanup_count(&mut trace, 1, 1);
    store.flush_pending_keep_dirty(&sid).unwrap();
    for (file, marker) in [(&old, 2), (&other, 3)] {
        temporary(&store, file, OWNER);
        check_bytes(&store, file, marker);
    }
    assert_eq!(attempts(&rig), expected);
    assert!(rig.sample.calls().binding.steers.is_empty());
    assert!(rig.history(&sid).await == history, "迟到请求改写了历史");
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);

    // 同号操作都已结束。新组用独立的请求号操作刚才受保护的同名项。
    rig.subscribe(&sid).await;
    let result = rig
        .client
        .send_command_with_id(NEW_REQUEST, cmd)
        .await
        .unwrap();
    match op {
        Operation::Release => {
            assert!(matches!(result, CommandResponse::BlobLeaseRelease(r) if r.accepted));
            removed(&store, &old);
            assert!(!has_receipt(&rig, NEW_REQUEST));
        }
        Operation::Input(input) => {
            assert!(has_receipt(&rig, NEW_REQUEST));
            let route = match input {
                Input::Session(route) => route,
                Input::External => {
                    assert!(
                        matches!(result, CommandResponse::ExternalSessionPrompt(r) if r.session_id == sid && !r.newly_registered && r.run_id.is_some())
                    );
                    Route::Idle
                }
            };
            delivered(&mut rig, &sid, route, std::slice::from_ref(&old)).await;
            assert_eq!(claims.try_recv().unwrap().decision(), Some(true));
            persistent(&store, &old, &sid, 2);
            if route == Route::Steer {
                rig.end_turn(&sid).await;
            } else {
                expected.3 += 1;
            }
        }
    }
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    rig.release_unclaimed(&other).await;
    removed(&store, &other);
    assert_eq!(attempts(&rig), expected);
    {
        let calls = rig.sample.calls();
        assert!(calls.starts == [Patch::default()], "出现额外启动或覆写");
        assert!(
            calls
                .prompts
                .iter()
                .all(|p| *p == api::TurnPromptOptions::default())
        );
    }
    rig.finish().await;
    eprintln!(
        "IVL-004 {op:?} pause={pause:?} leader=1 waiters=2 dispatch=1 conflict_rejected=true stale_delivery=0 independent_success=true"
    );
}

const INPUTS: [Input; 4] = [
    Input::Session(Route::Idle),
    Input::Session(Route::Queued),
    Input::Session(Route::Steer),
    Input::External,
];

#[tokio::test]
async fn ivl_004_inflight_commands_join_original_group_across_reconnect() {
    for op in std::iter::once(Operation::Release).chain(INPUTS.map(Operation::Input)) {
        tokio::time::timeout(WAIT, exercise(op, Pause::Leader))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn ivl_004_actor_waiting_for_claim_cannot_take_reused_image() {
    for input in INPUTS {
        tokio::time::timeout(WAIT, exercise(Operation::Input(input), Pause::Claim))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn ivl_004_actor_waiting_after_native_resume_keeps_original_group() {
    tokio::time::timeout(
        WAIT,
        exercise(Operation::Input(Input::External), Pause::ClaimAfterResume),
    )
    .await
    .unwrap();
}
