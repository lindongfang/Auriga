//! SESS-005：阻塞真实展示库写线程，逐条对比执行体、直播端与中途断开的两个订阅端。
use super::*;
use crate::control_store::TempTestDir;
use crate::domain::session_hub::DEFAULT_REPLAY_RING_CAPACITY;
use crate::domain::trust::RejectAllDeviceSignatures;
use crate::snapshot_adapter::{HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter};
use auriga_protocol::{CursorStreamFrame, StreamResumeCursor, SubscriptionCloseReason};
use auriga_transcript_store::{TranscriptStore, TranscriptStoreConfig};
use futures_util::FutureExt;
use std::panic::AssertUnwindSafe;
use std::time::Instant;
use tokio::task::JoinSet;
use tokio::time::timeout;

type Delta = CursorStreamFrame<TimelineDelta>;
const LIMIT: Duration = Duration::from_secs(10);

struct WriterGate<'a>(&'a TranscriptStore);
impl Drop for WriterGate<'_> {
    fn drop(&mut self) {
        self.0.set_block_writer_for_test(false);
    }
}

// 在执行体真正向快照队列提交后、向实时流发布前记录定序戳和时间。写入仍走原适配器。
struct DispatchTrace {
    writer: Arc<HostSnapshotWriteAdapter>,
    sent: Mutex<Vec<(TimelineEventStamp, Instant)>>,
}

impl SnapshotWriteSink for DispatchTrace {
    fn mark_session_active(&self, sid: &str) {
        self.writer.mark_session_active(sid);
    }
    fn admit_execution(
        &self,
        sid: &str,
        generation: TimelineGeneration,
        seq: u64,
        run: &str,
    ) -> Result<(), ContractErrorCategory> {
        self.writer.admit_execution(sid, generation, seq, run)
    }
    fn append_delta(
        &self,
        sid: &str,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) {
        self.writer.append_delta(sid, stamp, mode, delta);
    }
    fn submit_execution(
        &self,
        sid: &str,
        run: Option<&str>,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) -> bool {
        let accepted = self.writer.submit_execution(sid, run, stamp, mode, delta);
        if accepted {
            self.sent.lock().unwrap().push((stamp, Instant::now()));
        }
        accepted
    }
    fn flush_session_clean(&self, sid: &str) {
        self.writer.flush_session_clean(sid);
    }
    fn try_flush_clean(&self, sid: &str, generation: TimelineGeneration, seq: u64) -> bool {
        self.writer.try_flush_clean(sid, generation, seq)
    }
    fn subscribe_errors(&self) -> Option<tokio::sync::watch::Receiver<()>> {
        self.writer.subscribe_errors()
    }
    fn has_write_gap(&self, sid: &str, generation: TimelineGeneration) -> bool {
        self.writer.has_write_gap(sid, generation)
    }
}

struct Owners {
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    stop: CancellationToken,
    tasks: JoinSet<()>,
}

impl Owners {
    async fn connect(&mut self) -> TestClient {
        let (tx, input) = mpsc::channel(64);
        let (output, mut rx) = mpsc::channel(64);
        self.tasks.spawn(serve_connection(
            self.app.clone(),
            self.registry.clone(),
            IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            input,
            output,
            self.stop.child_token(),
        ));
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await
        .unwrap();
        assert!(
            matches!(rx.recv().await, Some(ServerFrame::Welcome { welcome })
            if welcome.granted_scope == AccessScope::LocalOwner)
        );
        TestClient::new(tx, rx)
    }

    async fn stream(&mut self, sid: &str, resume_cursor: Option<StreamResumeCursor>) -> TestClient {
        let client = self.connect().await;
        client
            .tx
            .send(ClientFrame::Subscribe {
                subscription_id: "timeline".into(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.into(),
                    resume_cursor,
                },
            })
            .await
            .unwrap();
        client
    }

    async fn disconnect(&mut self, client: TestClient) {
        drop(client);
        self.tasks.join_next().await.unwrap().unwrap();
        assert_eq!(self.registry.active_count().await, self.tasks.len());
    }

    async fn close(&mut self) {
        self.stop.cancel();
        while let Some(result) = self.tasks.join_next().await {
            result.unwrap();
        }
        assert_eq!(self.registry.active_count().await, 0);
        self.app.shutdown_sessions().await;
        assert_eq!(self.app.session_hub().active_session_count().await, 0);
    }
}

async fn delta(client: &mut TestClient) -> Delta {
    let Some(ServerFrame::StreamDelta {
        subscription_id,
        frame,
    }) = client.rx.recv().await
    else {
        panic!("预期下一帧为增量，不能重置、降级、关闭或拒绝");
    };
    assert_eq!(subscription_id, "timeline");
    frame
}

fn cursor(frame: &Delta) -> StreamResumeCursor {
    StreamResumeCursor {
        generation: frame.stamp.generation(),
        last_event_seq: frame.stamp.event_seq().get(),
    }
}

async fn create(client: &mut TestClient, dir: &TempTestDir) -> (String, TimelineGeneration) {
    client
        .tx
        .send(ClientFrame::Command {
            request_id: "create".into(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: dir.0.to_string_lossy().into_owned(),
                harness_id: "codex".into(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await
        .unwrap();
    let CommandOutcome::Ok {
        response: CommandResponse::SessionCreate(created),
    } = client.recv_cmd_outcome("create").await
    else {
        panic!("未取得新会话")
    };
    (created.session_id, created.generation)
}

async fn submit(client: &mut TestClient, sid: &str, key: &str) -> String {
    client
        .tx
        .send(ClientFrame::Command {
            request_id: key.into(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.into(),
                text: key.into(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await
        .unwrap();
    let CommandOutcome::Ok {
        response: CommandResponse::SessionPrompt(accepted),
    } = client.recv_cmd_outcome(key).await
    else {
        panic!("输入未获受理")
    };
    assert_eq!(accepted.session_id, sid);
    accepted.run_id
}

fn item(index: usize) -> (TimelineItemKind, DeltaMergeMode) {
    if index.is_multiple_of(2) {
        (TimelineItemKind::ToolCall, DeltaMergeMode::Replace)
    } else {
        (TimelineItemKind::AssistantMessage, DeltaMergeMode::Append)
    }
}

async fn emit(events: &mpsc::Sender<HarnessStreamEvent>, index: usize) {
    let (kind, merge_mode) = item(index);
    events
        .send(HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: format!("piece-{index}"),
            subagent_session_id: None,
            kind,
            is_complete: true,
            merge_mode,
            text_delta: Some(format!("part-{index}")),
        })
        .await
        .unwrap();
}

async fn finish(events: &mpsc::Sender<HarnessStreamEvent>) {
    events
        .send(HarnessStreamEvent::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await
        .unwrap();
}

fn check_piece(frame: &Delta, sid: &str, generation: TimelineGeneration, index: usize, seq: u64) {
    let (kind, mode) = item(index);
    assert!(frame.stream_id == sid && !frame.coalesced);
    assert_eq!(frame.stamp.generation(), generation);
    assert_eq!(frame.stamp.event_seq().get(), seq);
    assert_eq!(frame.stamp.anchor_seq().get(), seq);
    assert_eq!((frame.delta.kind, frame.merge_mode), (kind, mode));
    assert_eq!(
        frame.delta.item_key,
        format!("t{}:piece-{index}", frame.delta.turn_index)
    );
    assert_eq!(
        frame.delta.text_delta.as_deref(),
        Some(format!("part-{index}").as_str())
    );
    assert!(frame.delta.is_complete && frame.delta.subagent_session_id.is_none());
}

async fn lagged(client: &mut TestClient, current: StreamResumeCursor) {
    assert!(matches!(client.rx.recv().await,
        Some(ServerFrame::StreamLagged { subscription_id, notice })
        if subscription_id == "timeline" && notice.generation == current.generation
            && notice.watermark_event_seq == current.last_event_seq));
    assert!(matches!(client.rx.recv().await,
        Some(ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged })
        if subscription_id == "timeline"));
}

async fn reset(client: &mut TestClient, generation: TimelineGeneration) {
    assert!(matches!(client.rx.recv().await,
        Some(ServerFrame::StreamReset { subscription_id, generation: next })
        if subscription_id == "timeline" && next == generation));
}

struct Scenario {
    owners: Owners,
    driver: Arc<ManualHarnessPort>,
    control: Arc<InMemoryControlStore>,
    trace: Arc<DispatchTrace>,
    store: Arc<TranscriptStore>,
}

impl Scenario {
    async fn play(&mut self, dir: &TempTestDir) {
        let mut first = self.owners.connect().await;
        let mut second = self.owners.connect().await;
        let (sid, generation) = create(&mut first, dir).await;
        let mut live = self.owners.stream(&sid, None).await;
        let mut wire = self.owners.stream(&sid, None).await;
        let mut mixed = self.owners.stream(&sid, None).await;

        self.store.set_block_writer_for_test(true);
        let gate = WriterGate(&self.store);
        let started = Instant::now();
        let (a, b) = tokio::join!(
            submit(&mut first, &sid, "alpha"),
            submit(&mut second, &sid, "beta")
        );
        let order = if a.ends_with("_1") {
            ["alpha", "beta"]
        } else {
            ["beta", "alpha"]
        };
        assert!(
            a != b
                && [a.as_str(), b.as_str()].contains(&format!("run_{sid}_1").as_str())
                && [a.as_str(), b.as_str()].contains(&format!("run_{sid}_2").as_str())
        );
        let bound = self.control.get_session(&sid).unwrap().unwrap();
        assert_eq!(bound.native_session_id.as_deref(), Some("native-root-1"));
        assert_eq!(self.driver.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            self.owners.app.session_hub().live_summaries()[&sid].queued_inputs,
            1
        );
        assert_eq!(
            self.driver.calls.received.lock().unwrap().as_slice(),
            [order[0]]
        );
        let events = self.driver.sender();
        let user = delta(&mut live).await;
        assert_eq!(user.delta.kind, TimelineItemKind::UserPrompt);
        assert_eq!(user.stamp.generation(), generation);
        assert_eq!(user.stamp.event_seq().get(), 1);
        assert_eq!(user.delta.text_delta.as_deref(), Some(order[0]));
        assert!(delta(&mut wire).await == user && delta(&mut mixed).await == user);

        // 首帧是 UserPrompt。见证端持续消费，另两端分别在第十帧和第十个驱动增量后真实断开。
        let mut pieces = Vec::with_capacity(20);
        let mut timings = Vec::with_capacity(20);
        let mut wire = Some(wire);
        let mut mixed = Some(mixed);
        for index in 1..=20 {
            // 只在两个断开点停住驱动；每段一次性发出，不逐帧等待接收端确认。
            if matches!(index, 1 | 10 | 11) {
                let through = match index {
                    1 => 9,
                    10 => 10,
                    _ => 20,
                };
                for next in index..=through {
                    emit(&events, next).await;
                }
            }
            let frame = delta(&mut live).await;
            let received = Instant::now();
            let (stamp, dispatched) = self.trace.sent.lock().unwrap()[index];
            assert_eq!(stamp, frame.stamp);
            assert!(dispatched >= started && dispatched <= received);
            assert!(
                received.duration_since(started) < Duration::from_secs(1),
                "第 {index} 条已超出从并发提交开始的亚秒窗口"
            );
            check_piece(
                &frame,
                &sid,
                generation,
                index,
                u64::try_from(index + 1).unwrap(),
            );
            assert_eq!(frame.delta.turn_index, user.delta.turn_index);
            timings.push((
                stamp.event_seq().get(),
                dispatched.duration_since(started).as_micros(),
                received.duration_since(started).as_micros(),
            ));
            if let Some(client) = &mut wire {
                assert_eq!(delta(client).await, frame);
            }
            if let Some(client) = &mut mixed {
                assert_eq!(delta(client).await, frame);
            }
            pieces.push(frame);
            if index == 9 {
                self.owners.disconnect(wire.take().unwrap()).await;
            }
            if index == 10 {
                self.owners.disconnect(mixed.take().unwrap()).await;
            }
        }
        assert_eq!(self.trace.sent.lock().unwrap().len(), 21);
        assert_eq!(
            self.driver.calls.received.lock().unwrap().as_slice(),
            [order[0]]
        );
        let tenth = cursor(&pieces[9]);
        let mut wire = self.owners.stream(&sid, Some(cursor(&pieces[8]))).await;
        let mut mixed = self.owners.stream(&sid, Some(tenth)).await;
        for expected in &pieces[9..] {
            assert_eq!(delta(&mut wire).await, *expected);
        }
        for expected in &pieces[10..] {
            assert_eq!(delta(&mut mixed).await, *expected);
        }
        // 以真实的下一项封住回放尾部，重复尾帧或尾部重置都不能被忽略。
        finish(&events).await;
        let end = delta(&mut live).await;
        assert!(end.delta.is_complete && end.delta.item_key.ends_with(":turn_end"));
        assert_eq!(end.stamp.event_seq().get(), 22);
        let queued = delta(&mut live).await;
        assert_eq!(queued.stamp.event_seq().get(), 23);
        assert_eq!(queued.delta.turn_index, user.delta.turn_index + 1);
        assert_eq!(queued.delta.kind, TimelineItemKind::UserPrompt);
        assert_eq!(queued.delta.text_delta.as_deref(), Some(order[1]));
        for client in [&mut wire, &mut mixed] {
            assert_eq!(delta(client).await, end);
            assert_eq!(delta(client).await, queued);
        }
        assert_eq!(self.driver.calls.received.lock().unwrap().as_slice(), order);
        assert_eq!(self.driver.resume_calls.load(Ordering::SeqCst), 0);
        let before = self.store.recovery_snapshot(&sid).unwrap();
        assert!(before.watermark.is_none() && !before.is_dirty);
        // 在计时窗口结束后确认真实写入队列仍未排空，解除后同一屏障必须成功。
        let probe = self.trace.writer.clone();
        assert!(
            !tokio::task::spawn_blocking(
                move || probe.wait_queue_synced(Duration::from_millis(100))
            )
            .await
            .unwrap()
        );
        drop(gate);
        assert!(self.trace.writer.wait_queue_synced(LIMIT));
        let persisted = self.store.recovery_snapshot(&sid).unwrap();
        assert!(persisted.is_dirty);
        let point = persisted.watermark.unwrap();
        assert!(point.generation == generation && !point.has_write_gap);
        assert_eq!(point.last_event_seq, 23);
        eprintln!("SESS-005 (seq, actor_us, live_us) {timings:?}");

        self.owners.disconnect(wire).await;
        self.owners.disconnect(mixed).await;
        // 先在可完整投递的缓冲范围核实跨代重置后每一帧。
        let wrong = StreamResumeCursor {
            generation: TimelineGeneration::new(0xDEAD, 99),
            ..tenth
        };
        assert_ne!(wrong.generation, generation);
        let mut reset_client = self.owners.stream(&sid, Some(wrong)).await;
        reset(&mut reset_client, generation).await;
        assert_eq!(delta(&mut reset_client).await, user);
        for expected in &pieces {
            assert_eq!(delta(&mut reset_client).await, *expected);
        }
        assert_eq!(delta(&mut reset_client).await, end);
        assert_eq!(delta(&mut reset_client).await, queued);
        self.owners.disconnect(reset_client).await;

        self.overflow(&sid, &mut live, &events, tenth, wrong).await;
        assert_eq!(self.driver.calls.received.lock().unwrap().as_slice(), order);
        assert_eq!(self.driver.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(self.driver.resume_calls.load(Ordering::SeqCst), 0);
    }

    async fn overflow(
        &mut self,
        sid: &str,
        live: &mut TestClient,
        events: &mpsc::Sender<HarnessStreamEvent>,
        tenth: StreamResumeCursor,
        wrong: StreamResumeCursor,
    ) {
        assert_eq!(DEFAULT_REPLAY_RING_CAPACITY, 512);
        let count = DEFAULT_REPLAY_RING_CAPACITY + 1;
        let produce = async {
            for index in 1..=count {
                emit(events, index).await;
                if index.is_multiple_of(32) {
                    tokio::task::yield_now().await;
                }
            }
            finish(events).await;
        };
        let consume = async {
            for index in 1..=count {
                let frame = delta(live).await;
                check_piece(
                    &frame,
                    sid,
                    tenth.generation,
                    index,
                    23 + u64::try_from(index).unwrap(),
                );
            }
            delta(live).await
        };
        let ((), last) = tokio::join!(produce, consume);
        assert!(last.delta.is_complete && last.delta.item_key.ends_with(":turn_end"));
        let current = cursor(&last);
        assert_eq!(current.generation, tenth.generation);
        assert_eq!(current.last_event_seq, 24 + u64::try_from(count).unwrap());
        let mut old = self.owners.stream(sid, Some(tenth)).await;
        lagged(&mut old, current).await;
        self.owners.disconnect(old).await;

        // 满环的换代先核实重置和第一个仍在环内的事件；完整换代回放由上方 23 帧对照单独覆盖。
        let mut stale = self.owners.stream(sid, Some(wrong)).await;
        reset(&mut stale, current.generation).await;
        check_piece(&delta(&mut stale).await, sid, current.generation, 3, 26);
        self.owners.disconnect(stale).await;
        self.owners.app.unload_session(sid).await;
        assert!(self.trace.writer.wait_queue_synced(LIMIT));
        let point = self.store.recovery_snapshot(sid).unwrap();
        assert!(!point.is_dirty);
        let mark = point.watermark.unwrap();
        assert_eq!(mark.last_event_seq, current.last_event_seq);
        assert!(mark.generation == current.generation && !mark.has_write_gap);
        let mut cold = self.owners.stream(sid, Some(tenth)).await;
        lagged(&mut cold, current).await;
        let mut cold_reset = self.owners.stream(sid, Some(wrong)).await;
        reset(&mut cold_reset, current.generation).await;
    }
}

#[tokio::test]
async fn sess_005_two_inputs_blocked_writer_live_cut_and_resume() {
    let dir = TempTestDir::new("sess-005");
    let store = Arc::new(
        TranscriptStore::open(
            dir.0.join("transcript.db"),
            dir.0.join("blobs"),
            TranscriptStoreConfig::default(),
        )
        .unwrap(),
    );
    let writer = Arc::new(HostSnapshotWriteAdapter::new(store.clone()));
    let trace = Arc::new(DispatchTrace {
        writer: writer.clone(),
        sent: Mutex::default(),
    });
    let control = Arc::new(InMemoryControlStore::new());
    let driver = Arc::new(ManualHarnessPort::new());
    let app = Arc::new(ControlPlaneApp::new(
        AppConfig::new("sess-005"),
        Arc::new(TrustGate::new(
            0xB007,
            OsUserId::new("test-owner").unwrap(),
            Box::new(RejectAllDeviceSignatures),
        )),
        control.clone(),
        Arc::new(HostSnapshotRecoveryAdapter::with_write_barrier(
            store.clone(),
            writer.clone(),
        )),
        trace.clone(),
        driver.clone(),
    ));
    let mut test = Scenario {
        owners: Owners {
            app,
            registry: ConnectionRegistry::new(),
            stop: CancellationToken::new(),
            tasks: JoinSet::new(),
        },
        driver,
        control,
        trace,
        store: store.clone(),
    };
    let result = AssertUnwindSafe(timeout(LIMIT, test.play(&dir)))
        .catch_unwind()
        .await;
    timeout(LIMIT, test.owners.close()).await.unwrap();
    writer.drain_timeout(LIMIT).unwrap();
    store.shutdown().unwrap();
    match result {
        Err(payload) => std::panic::resume_unwind(payload),
        Ok(check) => check.expect("受控回放超时"),
    }
}
