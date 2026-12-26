//! VI-040：用独立写入记录推算续接区间，逐次校验原始事件与接续。
use super::*;
use crate::domain::session_hub::{
    CursorSubscription, DEFAULT_REPLAY_RING_MAX_BYTES, SessionStreamEvent,
};
use auriga_protocol::{StreamResumeCursor, SubscriptionCloseReason};
use tokio::time::timeout;

type Record = (String, TimelineEventStamp, DeltaMergeMode, TimelineDelta);

async fn check_next(sub: &mut CursorSubscription, expected: &Record) {
    let Some(SessionStreamEvent::Delta(frame)) = sub.events.recv().await else {
        panic!("missing original delta")
    };
    assert!(frame.stream_id == expected.0 && !frame.coalesced);
    assert_eq!(frame.stamp, expected.1);
    assert_eq!(frame.merge_mode, expected.2);
    assert!(
        frame.delta == expected.3,
        "增量内容不符，序号 {:?}",
        frame.stamp
    );
}

async fn subscribe(
    env: &ManualTestEnv,
    sid: &str,
    cursor: Option<StreamResumeCursor>,
) -> TestClient {
    let client = connect_manual_owner_with_cap(env, 1).await;
    client
        .send(ClientFrame::Subscribe {
            subscription_id: "cursor".into(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.into(),
                resume_cursor: cursor,
            },
        })
        .await;
    client
}

async fn closed(client: &mut TestClient, expected: SubscriptionCloseReason) {
    assert!(
        matches!(client.rx.recv().await,Some(ServerFrame::SubscriptionClosed{subscription_id,reason})
        if subscription_id=="cursor" && reason==expected)
    );
}

async fn boundaries(env: &ManualTestEnv, count: usize, size: usize) {
    let sid = "root";
    recovery_tests::seed_root(&env.store, sid);
    let hub = env.app.session_hub();
    let mut live = hub.subscribe_session(sid, None).await.unwrap();
    let generation = live.generation;
    let cursor = |last_event_seq| StreamResumeCursor {
        generation,
        last_event_seq,
    };
    let mut empty = hub.subscribe_session(sid, Some(cursor(0))).await.unwrap();
    let mut reset = hub
        .subscribe_session(
            sid,
            Some(StreamResumeCursor {
                generation: TimelineGeneration::new(42, 7),
                last_event_seq: 10,
            }),
        )
        .await
        .unwrap();
    assert_eq!(
        reset.events.recv().await,
        Some(SessionStreamEvent::Reset(generation))
    );
    hub.prompt_session(sid, "test".into(), vec![], "owner".into())
        .await
        .unwrap();
    let first = env.sink.deltas.lock().unwrap()[0].clone();
    for sub in [&mut live, &mut empty, &mut reset] {
        check_next(sub, &first).await;
    }
    drop((empty, reset));
    let tx = env.harness.sender();
    let emit = async |i: usize| {
        tx.send(HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: format!("piece-{i}"),
            subagent_session_id: None,
            kind: TimelineItemKind::AssistantMessage,
            is_complete: true,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some("a".repeat(size)),
        })
        .await
        .unwrap();
    };
    for i in 1..count {
        emit(i).await;
        assert!(
            matches!(live.events.recv().await,Some(SessionStreamEvent::Delta(f)) if f.stamp.event_seq().get()==u64::try_from(i+1).unwrap())
        );
    }
    let sent = env.sink.deltas.lock().unwrap().clone();
    assert_eq!(sent.len(), count);
    // 此组仅有键、纯文本和每帧 64 字节的固定开销。
    let mut bytes = 0;
    let kept = sent
        .iter()
        .rev()
        .take(512)
        .take_while(|(_, _, _, d)| {
            bytes += 64 + d.item_key.len() + d.text_delta.as_ref().map_or(0, String::len);
            bytes <= DEFAULT_REPLAY_RING_MAX_BYTES
        })
        .count();
    if size > 1024 {
        assert!(kept < count && count < 512);
    } else {
        assert_eq!(kept, count.min(512));
    }
    let floor = u64::try_from(count - kept).unwrap();
    let last = u64::try_from(count).unwrap();
    let mut readers = Vec::new();
    for (request, after) in [
        (None, floor),
        (Some(cursor(floor)), floor),
        (Some(cursor(last)), last),
        (
            Some(cursor(floor + (last - floor) / 2)),
            floor + (last - floor) / 2,
        ),
        (
            Some(StreamResumeCursor {
                generation: TimelineGeneration::new(42, 7),
                last_event_seq: last,
            }),
            floor,
        ),
    ] {
        let mut sub = hub.subscribe_session(sid, request).await.unwrap();
        if request.is_some_and(|c| c.generation != generation) {
            assert_eq!(
                sub.events.recv().await,
                Some(SessionStreamEvent::Reset(generation))
            );
        }
        for record in &sent[usize::try_from(after).unwrap()..] {
            check_next(&mut sub, record).await;
        }
        readers.push(sub);
    }
    if floor > 0 {
        let mut old = subscribe(env, sid, Some(cursor(floor - 1))).await;
        assert!(
            matches!(old.rx.recv().await,Some(ServerFrame::StreamLagged{subscription_id,notice})
            if subscription_id=="cursor" && notice.generation==generation && notice.watermark_event_seq==last)
        );
        closed(&mut old, SubscriptionCloseReason::Lagged).await;
    }
    emit(count).await;
    assert!(matches!(
        live.events.recv().await,
        Some(SessionStreamEvent::Delta(_))
    ));
    let next = env.sink.deltas.lock().unwrap()[count].clone();
    for sub in &mut readers {
        check_next(sub, &next).await;
    }
    assert_eq!(env.harness.calls.received.lock().unwrap().len(), 1);
    hub.cancel_session(sid).await.unwrap();
    assert!(
        matches!(live.events.recv().await,Some(SessionStreamEvent::Delta(f)) if f.delta.is_complete && f.delta.item_key.ends_with(":turn_end"))
    );
    assert_eq!(env.harness.calls.cancels.lock().unwrap().len(), 1);
}

async fn finish(env: &ManualTestEnv) {
    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
    while env.registry.active_count().await != 0 {
        tokio::task::yield_now().await;
    }
    assert_eq!(env.app.session_hub().active_session_count().await, 0);
}

#[tokio::test]
async fn vi040_cursor_floor_frame_and_byte_limits() {
    for (count, size) in [
        (255, 8),
        (256, 8),
        (257, 8),
        (511, 8),
        (512, 8),
        (515, 8),
        (25, 100_000),
    ] {
        let env = build_manual_env();
        let result = timeout(Duration::from_secs(10), boundaries(&env, count, size)).await;
        timeout(Duration::from_secs(5), finish(&env)).await.unwrap();
        result.unwrap();
        assert!(env.sink.flush_clean_calls.load(Ordering::SeqCst) > 0);
    }
}

#[tokio::test]
async fn vi040_unsubscribe_reuse_and_source_termination() {
    for delete in [false, true] {
        let env = build_manual_env();
        let exercise = async {
            let sid = "root";
            recovery_tests::seed_root(&env.store, sid);
            let hub = env.app.session_hub();
            let mut witness = hub.subscribe_session(sid, None).await.unwrap();
            hub.prompt_session(sid, "start".into(), vec![], "owner".into())
                .await
                .unwrap();
            witness.events.recv().await.unwrap();
            for n in 0..3 {
                env.harness
                    .sender()
                    .send(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: format!("old-{n}"),
                        subagent_session_id: None,
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete: true,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some("a".into()),
                    })
                    .await
                    .unwrap();
                witness.events.recv().await.unwrap();
            }
            let mut client = subscribe(&env, sid, None).await;
            while client.rx.is_empty() {
                tokio::task::yield_now().await;
            }
            // 第一帧已交给传输，第二帧等待许可时取消。读完后必须直接收到退订确认。
            let unsubscribe = ClientFrame::Unsubscribe {
                subscription_id: "cursor".into(),
            };
            client.send(unsubscribe.clone()).await;
            drop(client.tx.reserve().await.unwrap());
            assert!(
                matches!(client.rx.recv().await,Some(ServerFrame::StreamDelta{frame,..}) if frame.stamp.event_seq().get()==1)
            );
            closed(&mut client, SubscriptionCloseReason::Unsubscribed).await;

            let again = ClientFrame::Subscribe {
                subscription_id: "cursor".into(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.into(),
                    resume_cursor: None,
                },
            };
            client.send(again.clone()).await;
            for seq in 1..=4 {
                assert!(
                    matches!(client.rx.recv().await,Some(ServerFrame::StreamDelta{frame,..}) if frame.stamp.event_seq().get()==seq)
                );
            }
            hub.cancel_session(sid).await.unwrap();
            assert!(
                matches!(client.rx.recv().await,Some(ServerFrame::StreamDelta{frame,..}) if frame.stamp.event_seq().get()==5 && frame.delta.is_complete)
            );
            client.send(unsubscribe).await;
            closed(&mut client, SubscriptionCloseReason::Unsubscribed).await;
            client.send(again).await;
            while client.rx.is_empty() {
                tokio::task::yield_now().await;
            }
            if delete {
                hub.delete_active_session(sid).await;
            } else {
                hub.unload_session(sid).await;
            }
            for seq in 1..=if delete { 1 } else { 5 } {
                assert!(
                    matches!(client.rx.recv().await,Some(ServerFrame::StreamDelta{frame,..}) if frame.stamp.event_seq().get()==seq)
                );
            }
            closed(
                &mut client,
                if delete {
                    SubscriptionCloseReason::SessionDeleted
                } else {
                    SubscriptionCloseReason::StreamEnded
                },
            )
            .await;
            drop(client.tx);
            assert!(client.rx.recv().await.is_none());
        };
        let result = timeout(Duration::from_secs(10), exercise).await;
        timeout(Duration::from_secs(5), finish(&env)).await.unwrap();
        result.unwrap();
    }
}

#[tokio::test]
async fn vi040_cold_empty_ring_resumes_at_nonzero_watermark() {
    use crate::ports::snapshot::{SessionDirtyState, SnapshotWatermark};

    let sid = "cold";
    let f = recovery_tests::Fixture::new(&[sid]);
    let generation = TimelineGeneration::new(99, 8);
    *f.snapshots.state.lock().unwrap() = SnapshotRecoveryState {
        watermark: Some(SnapshotWatermark::continuous(generation, 7)),
        dirty: SessionDirtyState::Clean,
    };
    let scenario = async {
        let mut readers = Vec::new();
        for requested in [None, Some(generation), Some(TimelineGeneration::new(1, 2))] {
            let cursor = requested.map(|generation| StreamResumeCursor {
                generation,
                last_event_seq: 7,
            });
            let mut stream = f.hub.subscribe_session(sid, cursor).await.unwrap();
            assert_eq!(stream.generation, generation);
            if requested.is_some_and(|g| g != generation) {
                assert_eq!(
                    stream.events.recv().await,
                    Some(SessionStreamEvent::Reset(generation))
                );
            }
            readers.push(stream);
        }
        let mut old = f
            .hub
            .subscribe_session(
                sid,
                Some(StreamResumeCursor {
                    generation,
                    last_event_seq: 6,
                }),
            )
            .await
            .unwrap();
        assert!(
            matches!(old.events.recv().await,Some(SessionStreamEvent::Lagged(n))
            if n.generation==generation && n.watermark_event_seq==7)
        );
        assert!(old.events.recv().await.is_none());
        f.hub
            .prompt_session(sid, "next".into(), vec![], "owner".into())
            .await
            .unwrap();
        let first = f.sink.deltas.lock().unwrap()[0].clone();
        assert_eq!(first.1.generation(), generation);
        assert_eq!(first.1.event_seq().get(), 8);
        for reader in &mut readers {
            check_next(reader, &first).await;
        }
    };
    let limit = Duration::from_secs(5);
    let result = timeout(limit, scenario).await;
    timeout(limit, f.hub.shutdown_all()).await.unwrap();
    result.unwrap();
}
