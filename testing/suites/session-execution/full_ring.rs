//! SESS-005：完整回放默认容量，区分“已在环内”与“已实际交付”。
use super::*;
use crate::domain::session_hub::{DEFAULT_REPLAY_RING_CAPACITY, SessionHub, SessionStreamEvent};
use auriga_protocol::StreamResumeCursor;
use tokio::time::timeout;

#[tokio::test]
async fn sess_005_full_ring_delivers_every_retained_frame() {
    const SID: &str = "root";
    let control = Arc::new(FaultyControlStore::new());
    recovery_tests::seed_root(&control, SID);
    let driver = Arc::new(ManualHarnessPort::new());
    let recorded = Arc::new(RecordingSnapshotSink::default());
    let hub = Arc::new(SessionHub::new(
        533,
        SessionResourcePolicy::standard(),
        DEFAULT_REPLAY_RING_CAPACITY,
        control,
        Arc::new(UnavailableRecovery),
        recorded.clone(),
        driver.clone(),
    ));
    let current = hub.clone();
    let limit = Duration::from_secs(10);
    let exercise = async move {
        current
            .prompt_session(SID, "input".into(), vec![], "owner".into())
            .await
            .unwrap();
        let mut revisions = current.subscribe_summary_revisions();
        assert!(current.live_summaries()[SID].is_running);
        let tx = driver.sender();
        for i in 0..=DEFAULT_REPLAY_RING_CAPACITY {
            tx.send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("item-{i}"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!("item-{i}")),
            })
            .await
            .unwrap();
        }
        tx.send(HarnessStreamEvent::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await
        .unwrap();
        while current.live_summaries()[SID].is_running {
            revisions.changed().await.unwrap();
        }
        let sent = recorded.deltas.lock().unwrap().clone();
        assert_eq!(DEFAULT_REPLAY_RING_CAPACITY, 512);
        assert_eq!(sent.len(), DEFAULT_REPLAY_RING_CAPACITY + 3);
        let retained = &sent[sent.len() - DEFAULT_REPLAY_RING_CAPACITY..];
        let generation = retained[0].1.generation();
        let wrong = TimelineGeneration::new(0xDEAD, 99);
        assert_ne!(generation, wrong);
        let mut counts = [0_usize; 2];
        for (index, requested) in [generation, wrong].into_iter().enumerate() {
            let mut sub = current
                .subscribe_session(
                    SID,
                    Some(StreamResumeCursor {
                        generation: requested,
                        last_event_seq: retained[0].1.event_seq().get() - 1,
                    }),
                )
                .await
                .unwrap();
            if requested != generation {
                assert!(
                    matches!(sub.events.recv().await, Some(SessionStreamEvent::Reset(g)) if g == generation)
                );
            }
            for (sid, stamp, mode, delta) in retained {
                let Some(event) = sub.events.recv().await else {
                    break;
                };
                let SessionStreamEvent::Delta(actual) = event else {
                    panic!("环内增量不应重置、降级或被删除");
                };
                assert!(actual.stream_id == *sid && !actual.coalesced);
                assert_eq!(actual.stamp, *stamp);
                assert_eq!(actual.merge_mode, *mode);
                assert!(actual.delta == *delta);
                counts[index] += 1;
            }
        }
        counts
    };
    let result = tokio::spawn(timeout(limit, exercise)).await;
    timeout(limit, hub.shutdown_all()).await.unwrap();
    let counts = result.unwrap().unwrap();
    assert_eq!(
        counts, [DEFAULT_REPLAY_RING_CAPACITY; 2],
        "同代环内与跨代重置后的实收条数"
    );
}
