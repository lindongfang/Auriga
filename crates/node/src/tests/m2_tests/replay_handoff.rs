//! VIREP-003 至 005：按真实连接收件核对回放、换代和首次积压缺口。
use super::*;
use crate::domain::session_hub::SessionStreamEvent;
use auriga_protocol::{
    CursorStreamFrame, SessionRevertParams, StreamResumeCursor, SubscriptionCloseReason,
};
use tokio::time::timeout;

type Delta = CursorStreamFrame<TimelineDelta>;
const HEALTHY: &str = "healthy";
const LIMIT: Duration = Duration::from_secs(10);

async fn exercise<F>(env: ManualTestEnv, scenario: impl FnOnce(ManualTestEnv) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let app = env.app.clone();
    let registry = env.registry.clone();
    let shutdown = env.shutdown.clone();
    let result = tokio::spawn(timeout(LIMIT, scenario(env))).await;
    shutdown.cancel();
    registry
        .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, LIMIT)
        .await;
    timeout(LIMIT, app.shutdown_sessions()).await.unwrap();
    assert_eq!(registry.active_count().await, 0);
    assert_eq!(app.active_session_count().await, 0);
    result.unwrap().expect("回放交接超时");
}

async fn next(client: &mut TestClient) -> ServerFrame {
    if let Some(frame) = client.buffered.pop_front() {
        return frame;
    }
    client.rx.recv().await.expect("连接提前断开")
}

async fn delta(client: &mut TestClient, id: &str) -> Delta {
    let ServerFrame::StreamDelta {
        subscription_id,
        frame,
    } = next(client).await
    else {
        panic!("{id} 未收到预期的增量");
    };
    assert_eq!(subscription_id, id);
    assert!(!frame.coalesced);
    frame
}

async fn expect_deltas(client: &mut TestClient, id: &str, expected: &[Delta]) {
    for original in expected {
        let frame = delta(client, id).await;
        assert_eq!(frame.stamp, original.stamp);
        assert!(frame == *original, "{id} 在 {:?} 改写了增量", frame.stamp);
    }
}

async fn expect_reset(client: &mut TestClient, id: &str, expected: TimelineGeneration) {
    assert!(matches!(
        next(client).await,
        ServerFrame::StreamReset { subscription_id, generation }
            if subscription_id == id && generation == expected
    ));
}

async fn expect_lagged(client: &mut TestClient, id: &str, missing: TimelineEventStamp) {
    assert!(matches!(
        next(client).await,
        ServerFrame::StreamLagged { subscription_id, notice }
            if subscription_id == id
                && notice.generation == missing.generation()
                && notice.watermark_event_seq == missing.event_seq().get()
    ));
    assert!(matches!(
        next(client).await,
        ServerFrame::SubscriptionClosed {
            subscription_id,
            reason: SubscriptionCloseReason::Lagged
        } if subscription_id == id
    ));
}

// 等实际入队，不能只观察发送许可已被预留。整个场景由 exercise 限时。
async fn wait_full(client: &TestClient) {
    assert_eq!(client.rx.max_capacity(), 1);
    while client.rx.is_empty() {
        assert!(!client.rx.is_closed());
        tokio::task::yield_now().await;
    }
}

struct Feed {
    env: ManualTestEnv,
    root: String,
    healthy: TestClient,
}

impl Feed {
    async fn new(env: ManualTestEnv) -> Self {
        let mut healthy = connect_manual_owner_with_cap(&env, 32).await;
        let root = create_and_subscribe_manual(&mut healthy, HEALTHY).await;
        Self { env, root, healthy }
    }

    async fn subscribe(&self, id: &str, cursor: Option<StreamResumeCursor>) -> TestClient {
        let client = connect_manual_owner_with_cap(&self.env, 1).await;
        client
            .send(ClientFrame::Subscribe {
                subscription_id: id.into(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: self.root.clone(),
                    resume_cursor: cursor,
                },
            })
            .await;
        wait_full(&client).await;
        client
    }

    async fn command(&mut self, id: &str, command: CommandPayload) -> CommandResponse {
        self.healthy
            .send(ClientFrame::Command {
                request_id: id.into(),
                command,
            })
            .await;
        let CommandOutcome::Ok { response } = self.healthy.recv_cmd_outcome(id).await else {
            panic!("{id} 未成功执行");
        };
        response
    }

    async fn prompt(&mut self, id: &str) -> Delta {
        let command = CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: self.root.clone(),
            text: id.into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        });
        assert!(matches!(
            self.command(id, command).await,
            CommandResponse::SessionPrompt(_)
        ));
        self.recorded().await
    }

    async fn start_turn(&self) {
        let tx = self.env.harness.sender();
        tx.send(HarnessStreamEvent::TurnStarted {
            native_turn_id: "turn-0".into(),
        })
        .await
        .unwrap();
    }

    async fn finish_and_revert(&mut self, previous: TimelineGeneration) -> TimelineGeneration {
        let tx = self.env.harness.sender();
        tx.send(HarnessStreamEvent::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await
        .unwrap();
        assert!(delta(&mut self.healthy, HEALTHY).await.delta.is_complete);

        let revert = CommandPayload::SessionRevert(SessionRevertParams {
            session_id: self.root.clone(),
            before_turn_index: 0,
        });
        let CommandResponse::SessionRevert(result) = self.command("revert", revert).await else {
            panic!("未取得实际回退结果");
        };
        assert_eq!(*self.env.harness.calls.reverts.lock().unwrap(), ["turn-0"]);
        let generation = result.generation;
        assert_ne!(generation, previous);
        expect_reset(&mut self.healthy, HEALTHY, generation).await;
        generation
    }

    // 每次只发布一条，健康端确认后才继续，且用独立写入端核对原始内容和定序。
    async fn recorded(&mut self) -> Delta {
        let frame = delta(&mut self.healthy, HEALTHY).await;
        let log = self.env.sink.deltas.lock().unwrap();
        let (root, stamp, mode, original) = log.last().unwrap();
        assert!(frame.stream_id == self.root && *root == self.root);
        assert_eq!(frame.stamp, *stamp);
        assert_eq!(frame.merge_mode, *mode);
        assert!(
            frame.delta == *original,
            "写入与在线增量不符，序号 {:?}",
            frame.stamp
        );
        frame
    }

    async fn emit(&mut self, key: String, index: usize) -> Delta {
        let child = (!index.is_multiple_of(2)).then(|| "child".to_owned());
        let mode = if index % 4 < 2 {
            DeltaMergeMode::Append
        } else {
            DeltaMergeMode::Replace
        };
        self.env
            .harness
            .sender()
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: key,
                subagent_session_id: child.clone(),
                kind: TimelineItemKind::AssistantMessage,
                is_complete: false,
                merge_mode: mode,
                text_delta: Some(format!("piece-{index}")),
            })
            .await
            .unwrap();
        let frame = self.recorded().await;
        assert_eq!(frame.delta.subagent_session_id, child);
        assert_eq!(frame.merge_mode, mode);
        frame
    }
}

#[tokio::test]
async fn vi040_full_ring_interleaved_replay_then_live_on_three_subscriptions() {
    exercise(build_manual_env(), |env| async move {
        let mut feed = Feed::new(env).await;
        let start = feed.prompt("input").await.stamp;
        feed.env
            .harness
            .sender()
            .send(HarnessStreamEvent::SubagentDelegated {
                delegation_id: "delegation".into(),
                subagent_session_id: "child".into(),
                parent_session_id: feed.root.clone(),
                parent_tool_call_id: None,
                title: "child".into(),
                status: SubagentStatus::Running,
            })
            .await
            .unwrap();
        let mut retained = vec![feed.recorded().await];
        assert!(retained[0].delta.delegation.is_some());
        for i in 0..511 {
            retained.push(feed.emit("shared".into(), i).await);
        }
        assert_eq!(retained.len(), 512);
        for (seq, original) in (start.event_seq().get() + 1..).zip(&retained) {
            assert_eq!(original.stamp.generation(), start.generation());
            assert_eq!(original.stamp.event_seq().get(), seq);
        }
        let anchor = |i: usize| retained[i].stamp.anchor_seq();
        assert_ne!(anchor(1), anchor(2));
        assert_eq!(anchor(1), anchor(3));
        assert_eq!(anchor(2), anchor(4));

        let generation = retained[0].stamp.generation();
        let old = TimelineGeneration::new(0xFEED, 7);
        assert_ne!(old, generation);
        let cursor = |generation| {
            Some(StreamResumeCursor {
                generation,
                last_event_seq: retained[0].stamp.event_seq().get() - 1,
            })
        };
        let mut readers = Vec::new();
        for (id, start) in [
            ("all", None),
            ("floor", cursor(generation)),
            ("old", cursor(old)),
        ] {
            let mut client = feed.subscribe(id, start).await;
            if id == "old" {
                expect_reset(&mut client, id, generation).await;
            }
            expect_deltas(&mut client, id, &retained[..217]).await;
            wait_full(&client).await;
            readers.push((id, client));
        }

        let mut live = Vec::new();
        let cut = retained[511].stamp.event_seq().get();
        for i in 0..4 {
            let frame = feed.emit(format!("live-{i}"), i).await;
            assert_eq!(frame.stamp.generation(), generation);
            assert_eq!(
                frame.stamp.event_seq().get(),
                cut + 1 + u64::try_from(i).unwrap()
            );
            live.push(frame);
        }
        for (id, client) in &mut readers {
            expect_deltas(client, id, &retained[217..]).await;
            expect_deltas(client, id, &live).await;
        }
        let tail = feed.emit("after-drain".into(), 4).await;
        for (id, mut client) in readers {
            expect_deltas(&mut client, id, std::slice::from_ref(&tail)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn vi040_revert_discards_pending_replay_and_live_before_new_generation() {
    exercise(manual_env(true), |env| async move {
        let mut feed = Feed::new(env).await;
        let first = feed.prompt("old-input").await;
        // 实时端仅有首帧已交给传输，之后发布的分片均在订阅侧积压。
        let mut live = feed.subscribe("live", None).await;
        feed.start_turn().await;
        let old = feed.emit("same".into(), 0).await;
        feed.emit("same".into(), 2).await;
        // 回放端也只有首帧已交给传输，但上述两个分片还在回放中。
        let mut replay = feed.subscribe("replay", None).await;
        let generation = feed.finish_and_revert(first.stamp.generation()).await;
        let prompt = feed.prompt("new-input").await;
        let new = feed.emit("same".into(), 4).await;
        assert_eq!(prompt.stamp.generation(), generation);
        assert_eq!(new.stamp.generation(), generation);
        assert_eq!(new.stamp.event_seq(), old.stamp.event_seq());
        assert_eq!(new.stamp.anchor_seq(), old.stamp.anchor_seq());

        for (id, client) in [("live", &mut live), ("replay", &mut replay)] {
            expect_deltas(client, id, std::slice::from_ref(&first)).await;
            expect_reset(client, id, generation).await;
            expect_deltas(client, id, std::slice::from_ref(&prompt)).await;
            expect_deltas(client, id, std::slice::from_ref(&new)).await;
        }
        let tail = feed.emit("after-reset".into(), 5).await;
        for (id, client) in [("live", &mut live), ("replay", &mut replay)] {
            expect_deltas(client, id, std::slice::from_ref(&tail)).await;
        }
    })
    .await;
}

// VI040-TECH-01：新代积压触顶不能覆盖尚未送达的换代通知。
#[tokio::test]
async fn vi040_pending_reset_precedes_lagged_on_257th_new_generation_frame() {
    exercise(manual_env(true), |env| async move {
        let mut feed = Feed::new(env).await;
        let first = feed.prompt("old-input").await;
        feed.start_turn().await;
        feed.emit("old-pending".into(), 0).await;
        let mut full = feed.subscribe("full", None).await;
        let mut slow = feed.subscribe("slow", None).await;
        let generation = feed.finish_and_revert(first.stamp.generation()).await;

        // 两条连接各有一条旧帧占满出站队列，新代提示词计入 256 格。
        let mut fresh = vec![feed.prompt("new-input").await];
        for i in 2..=256 {
            fresh.push(feed.emit(format!("fresh-{i}"), i).await);
        }
        for (seq, frame) in (1_u64..).zip(&fresh) {
            assert_eq!(frame.stamp.generation(), generation);
            assert_eq!(frame.stamp.event_seq().get(), seq);
            assert_eq!(frame.stamp.anchor_seq().get(), seq);
        }
        expect_deltas(&mut full, "full", std::slice::from_ref(&first)).await;
        expect_reset(&mut full, "full", generation).await;
        expect_deltas(&mut full, "full", &fresh).await;

        let missing = feed.emit("fresh-257".into(), 257).await;
        assert_eq!(missing.stamp.generation(), generation);
        assert_eq!(missing.stamp.event_seq().get(), 257);
        assert_eq!(missing.stamp.anchor_seq().get(), 257);
        expect_deltas(&mut full, "full", std::slice::from_ref(&missing)).await;
        let later = feed.emit("fresh-258".into(), 258).await;
        expect_deltas(&mut full, "full", &[later]).await;
        expect_deltas(&mut slow, "slow", &[first]).await;
        expect_reset(&mut slow, "slow", generation).await;
        expect_lagged(&mut slow, "slow", missing.stamp).await;
        drop(slow.tx);
        assert!(slow.rx.recv().await.is_none());
    })
    .await;
}

#[tokio::test]
async fn vi040_slow_replay_lags_on_257th_live_frame_only() {
    exercise(build_manual_env(), |env| async move {
        let mut feed = Feed::new(env).await;
        let prefix = [
            feed.prompt("input").await,
            feed.emit("in-transport".into(), 0).await,
            feed.emit("pending-replay".into(), 1).await,
        ];
        let mut slow = feed.subscribe("slow", None).await;
        let cut = prefix[2].stamp;
        expect_deltas(&mut slow, "slow", &prefix[..1]).await;
        wait_full(&slow).await;

        // 旧游标触发的重置已交付，同代积压只需滞后与关闭。
        let cursor = StreamResumeCursor {
            generation: TimelineGeneration::new(0xFEED, 7),
            last_event_seq: 0,
        };
        // 对照从未取走初始重置的接收者，直到超限才开始读取。
        let mut deferred = feed
            .env
            .app
            .session_hub()
            .subscribe_session(&feed.root, Some(cursor))
            .await
            .unwrap();
        let mut crossed = feed.subscribe("crossed", Some(cursor)).await;
        expect_reset(&mut crossed, "crossed", cut.generation()).await;
        wait_full(&crossed).await;

        // 同一分界另挂一个恰好在第 256 条恢复读的对照端。
        let mut full = feed.subscribe("full", None).await;
        let mut live = Vec::new();
        for i in 1..=256 {
            let actual = feed.emit(format!("live-{i}"), i).await;
            assert_eq!(actual.stamp.generation(), cut.generation());
            assert_eq!(
                actual.stamp.event_seq().get(),
                cut.event_seq().get() + u64::try_from(i).unwrap()
            );
            live.push(actual);
        }
        expect_deltas(&mut full, "full", &prefix).await;
        expect_deltas(&mut full, "full", &live).await;

        let missing = feed.emit("live-257".into(), 257).await;
        assert_eq!(missing.stamp.event_seq().get(), cut.event_seq().get() + 257);
        expect_deltas(&mut full, "full", std::slice::from_ref(&missing)).await;
        for i in 258..=260 {
            let later = feed.emit(format!("live-{i}"), i).await;
            assert!(later.stamp.event_seq() > missing.stamp.event_seq());
            expect_deltas(&mut full, "full", &[later]).await;
        }
        expect_deltas(&mut slow, "slow", &prefix[1..2]).await;
        expect_lagged(&mut slow, "slow", missing.stamp).await;
        expect_deltas(&mut crossed, "crossed", &prefix[..1]).await;
        expect_lagged(&mut crossed, "crossed", missing.stamp).await;
        assert_eq!(
            deferred.events.recv().await,
            Some(SessionStreamEvent::Reset(cut.generation()))
        );
        assert!(matches!(
            deferred.events.recv().await,
            Some(SessionStreamEvent::Lagged(notice))
                if notice.generation == cut.generation()
                    && notice.watermark_event_seq == missing.stamp.event_seq().get()
        ));
        assert!(deferred.events.recv().await.is_none());

        // 健康订阅仍在推进，慢端连接可用且没有迟到增量或重复关闭。
        let after = feed.emit("after-close".into(), 261).await;
        expect_deltas(&mut full, "full", &[after]).await;
        slow.send(ClientFrame::Command {
            request_id: "status".into(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        })
        .await;
        assert!(matches!(
            next(&mut slow).await,
            ServerFrame::CommandResult {
                request_id,
                outcome: CommandOutcome::Ok { response: CommandResponse::HostStatus(_) }
            } if request_id == "status"
        ));
        drop(slow.tx);
        assert!(slow.rx.recv().await.is_none());
    })
    .await;
}
