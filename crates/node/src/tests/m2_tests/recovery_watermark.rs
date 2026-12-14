//! SESS-049：同根并发唤醒后，主子事件共用定序器和审批邮箱。
use super::recovery_tests::Fixture;
use super::*;
use crate::domain::session_hub::{CursorSubscription, SessionHub, SessionStreamEvent};
use crate::ports::snapshot::{SessionDirtyState, SnapshotWatermark};

const ROOT: &str = "root";
const CHILD: &str = "child";
const GENERATION: TimelineGeneration = TimelineGeneration::new(11, 7);
const LAST_SEQ: u64 = 53;
const NEXT_TURN: u32 = 8;

async fn next_delta(
    stream: &mut CursorSubscription,
    kind: TimelineItemKind,
    turn: u32,
    child: Option<&str>,
) -> TimelineDelta {
    let Some(SessionStreamEvent::Delta(frame)) = stream.events.recv().await else {
        panic!("expected uninterrupted stream for {kind:?}");
    };
    assert_eq!(frame.stream_id, ROOT);
    assert_eq!(frame.stamp.generation(), GENERATION);
    assert_eq!(frame.delta.kind, kind);
    assert_eq!(frame.delta.turn_index, turn);
    assert_eq!(frame.delta.subagent_session_id.as_deref(), child);
    frame.delta
}

async fn race_child_approval(
    hub: &SessionHub,
    store: &FaultyControlStore,
    tx: &mpsc::Sender<HarnessStreamEvent>,
    stream: &mut CursorSubscription,
) {
    let (responder, mut response) = oneshot::channel();
    let (committed, response_committed) = oneshot::channel();
    let options = ["once", "always"]
        .into_iter()
        .map(|id| HarnessPermissionOption {
            option_id: id.into(),
            option_id_raw_json: format!(r#""{id}""#),
            label: None,
            kind: None,
            raw_json: format!(r#"{{"optionId":"{id}"}}"#),
        })
        .collect();
    tx.send(HarnessStreamEvent::PermissionRequested(
        HarnessPermissionRequest {
            approval_id: "approval".into(),
            subagent_session_id: Some(CHILD.into()),
            tool_call_id: "tool".into(),
            tool_name: "write_file".into(),
            options,
            responder,
            response_committed,
        },
    ))
    .await
    .unwrap();

    let pending = next_delta(stream, TimelineItemKind::ApprovalCard, 0, Some(CHILD))
        .await
        .approval_card
        .unwrap();
    assert_eq!(pending.status, ApprovalCardStatus::Pending);
    assert_eq!(pending.approval_id, "approval");
    assert_eq!(pending.subagent_session_id.as_deref(), Some(CHILD));
    let decide = |id: &str| {
        hub.decide_approval(
            ROOT,
            pending.approval_id.clone(),
            PermissionDecisionInput::Selected {
                option_id: id.into(),
            },
            ApprovalSourceChannel::InProcess,
            format!("owner-{id}"),
        )
    };
    assert_eq!(
        decide("missing").await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(
        response.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    assert!(store.list_approval_audits(ROOT).unwrap().is_empty());

    let (once, always, reply) = tokio::join!(decide("once"), decide("always"), async {
        let reply = response.await.unwrap();
        committed.send(true).unwrap();
        reply
    });
    let winner = match (once, always) {
        (Ok(r), Err(ContractErrorCategory::InvalidRequest)) if r.applied => "once",
        (Err(ContractErrorCategory::InvalidRequest), Ok(r)) if r.applied => "always",
        other => panic!("expected exactly one successful decision, got {other:?}"),
    };
    assert_eq!(
        reply,
        HarnessPermissionDecision::Selected {
            option_id_raw_json: format!(r#""{winner}""#),
        }
    );
    let done = next_delta(stream, TimelineItemKind::ApprovalCard, 0, Some(CHILD))
        .await
        .approval_card
        .unwrap();
    assert_eq!(done.status, ApprovalCardStatus::Approved);
    assert_eq!(done.approval_id, pending.approval_id);
    assert_eq!(done.subagent_session_id, pending.subagent_session_id);
    assert_eq!(done.selected_option_id.as_deref(), Some(winner));
    let audits = store.list_approval_audits(ROOT).unwrap();
    assert_eq!(audits.len(), 1);
    let audit = &audits[0];
    assert_eq!(audit.decision, ApprovalAuditDecision::Selected);
    assert_eq!(audit.approval_id, done.approval_id);
    assert_eq!(audit.subagent_session_id, done.subagent_session_id);
    assert_eq!(audit.selected_option_id, done.selected_option_id);
    assert_eq!(audit.source_actor, format!("owner-{winner}"));
}

#[tokio::test]
async fn sess_049_concurrent_recovery_continues_watermark_and_serializes_child_approval() {
    use TimelineItemKind::{AssistantMessage, UserPrompt};

    let f = Fixture::new(&[ROOT]);
    let (hub, store, harness) = (&f.hub, &f.store, &f.harness);
    store
        .bind_native_session_id(ROOT, "native-root", 2)
        .unwrap();
    *f.snapshots.state.lock().unwrap() = SnapshotRecoveryState {
        watermark: Some(SnapshotWatermark::continuous_with_next_turn(
            GENERATION, LAST_SEQ, NEXT_TURN,
        )),
        dirty: SessionDirtyState::Clean,
    };
    let reader = Arc::new(StubSnapshotReadSource {
        anchors: vec![(3, "old-turn-three".into()), (7, "old-turn-seven".into())],
        ..StubSnapshotReadSource::new()
    });
    hub.set_snapshot_read(reader.clone());
    let scenario = async {
        let mut barrier = store.session_reads.pause(ROOT);
        let (ready, sub, waiters) = tokio::join!(
            biased;
            hub.ensure_session_ready(ROOT), hub.subscribe_session(ROOT, None), async {
                barrier.wait().await;
                let waiters = hub.recovery_waiters(ROOT);
                barrier.open().await;
                waiters
            }
        );
        assert_eq!(waiters, 2);
        ready.unwrap();
        let mut stream = sub.unwrap();
        assert_eq!(stream.generation, GENERATION);
        assert_eq!(hub.recovery_waiters(ROOT), 0);
        let instance = hub.active_instance(ROOT).unwrap();

        for text in ["first", "second"] {
            hub.prompt_session(ROOT, text.into(), vec![], "owner".into())
                .await
                .unwrap();
        }
        let first = next_delta(&mut stream, UserPrompt, NEXT_TURN, None).await;
        assert_eq!(first.text_delta.as_deref(), Some("first"));
        let tx = harness.sender();
        // 同名条目交错更新。子会话有自己的轮次，事件仍按根的水位递增。
        for (scope, text) in [(None, "a"), (Some(CHILD), "b"), (None, "c")] {
            tx.send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: "reply".into(),
                subagent_session_id: scope.map(str::to_owned),
                kind: AssistantMessage,
                is_complete: false,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(text.into()),
            })
            .await
            .unwrap();
            let turn = if scope.is_some() { 0 } else { NEXT_TURN };
            let delta = next_delta(&mut stream, AssistantMessage, turn, scope).await;
            assert_eq!(delta.text_delta.as_deref(), Some(text));
        }
        race_child_approval(hub, store, &tx, &mut stream).await;
        assert_eq!(*harness.calls.prompts.lock().unwrap(), [ROOT]);
        for turn in [NEXT_TURN, NEXT_TURN + 1] {
            tx.send(HarnessStreamEvent::TurnFinished {
                stop_reason: "end_turn".into(),
            })
            .await
            .unwrap();
            assert!(
                next_delta(&mut stream, AssistantMessage, turn, None)
                    .await
                    .is_complete
            );
            if turn == NEXT_TURN {
                let second = next_delta(&mut stream, UserPrompt, NEXT_TURN + 1, None).await;
                assert_eq!(second.text_delta.as_deref(), Some("second"));
            }
        }
        assert_eq!(*harness.calls.prompts.lock().unwrap(), [ROOT, ROOT]);
        assert_eq!(harness.resume_calls.load(Ordering::SeqCst), 1);
        assert_eq!(hub.active_instance(ROOT), Some(instance));
        assert_eq!(store.session_reads.count(ROOT), 1);
        assert_eq!(store.session_reads.count(CHILD), 0);
        assert_eq!(f.snapshots.reads.count(ROOT), 1);
        assert_eq!(reader.subagents_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            *reader.anchor_reads.lock().unwrap(),
            [(ROOT.to_owned(), GENERATION)]
        );
        {
            let written = f.sink.deltas.lock().unwrap();
            assert_eq!(written.len(), 9);
            for (seq, (sid, stamp, _, _)) in (LAST_SEQ + 1..).zip(written.iter()) {
                assert_eq!(sid, ROOT);
                assert_eq!(stamp.generation(), GENERATION);
                assert_eq!(stamp.event_seq().get(), seq);
            }
            assert_eq!(written[1].1.anchor_seq(), written[3].1.anchor_seq());
            assert_ne!(written[1].1.anchor_seq(), written[2].1.anchor_seq());
            assert_eq!(written[4].1.anchor_seq(), written[5].1.anchor_seq());
        }
        let reverted = hub.revert_session(ROOT, 3).await.unwrap();
        assert_ne!(reverted.generation, GENERATION);
        assert_eq!(*harness.calls.reverts.lock().unwrap(), ["old-turn-three"]);
        assert_eq!(
            stream.events.recv().await,
            Some(SessionStreamEvent::Reset(reverted.generation))
        );
    };
    let result = tokio::time::timeout(Duration::from_secs(5), scenario).await;
    hub.shutdown_all().await;
    result.expect("recovery, two turns, approval and revert finish");
}
