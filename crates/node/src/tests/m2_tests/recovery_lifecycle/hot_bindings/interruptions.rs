//! SESS-071：从会话执行体的打开、收件和退出边界观察候选、已发回合及同根换代。
use super::*;
use auriga_protocol::{StreamResumeCursor, UserPromptStatus};

#[tokio::test]
async fn sess_071_shutdown_between_open_and_install_drains_candidate() {
    for invalid_binding in [true, false] {
        exercise(&["a"], move |f| async move {
            let hub = &f.hub;
            // 与 SESS-065 使用相同的冷态配置路径。set_session_config 在打开成功之后、
            // bind_native_session_id 和 install_harness 之前执行。
            f.harness
                .permission_modes
                .lock()
                .unwrap()
                .push(HarnessPermissionModeWire {
                    id: "once".into(),
                    label: "once".into(),
                    description: None,
                    dangerous: false,
                });
            hub.update_session_config(SessionConfigUpdateParams {
                session_id: "a".into(),
                model: None,
                permission_mode: Some("once".into()),
                session_options: std::collections::BTreeMap::new(),
            })
            .await
            .unwrap();
            if invalid_binding {
                *f.harness.next_open.lock().unwrap() = Some(Box::new(|mut opened| {
                    Box::pin(async move {
                        opened.native_session_id = Some(String::new());
                        Ok(opened)
                    })
                }));
            }
            let (entered, reached) = oneshot::channel();
            let (release, wait) = oneshot::channel();
            *f.harness.calls.pause_config.lock().unwrap() = Some((entered, wait));
            let opening = hub.resume_session_only("a");
            tokio::pin!(opening);
            tokio::select! {
                _ = &mut opening => panic!("候选配置尚未完成"),
                result = reached => result.unwrap(),
            }
            let events = f.harness.sender();
            assert!(!events.is_closed());
            assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 1);
            assert!(hub.hot_order("codex").is_empty());
            assert!(
                f.store
                    .get_session("a")
                    .unwrap()
                    .unwrap()
                    .native_session_id
                    .is_none()
            );

            let stop = hub.shutdown_all();
            tokio::pin!(stop);
            tokio::select! {
                biased;
                () = &mut stop => panic!("停机没有等待已打开的候选"),
                () = std::future::ready(()) => {}
            }
            assert_eq!(hub.active_instance("a"), None);
            assert_eq!(
                hub.ensure_session_ready("a").await,
                Err(InternalUnavailable)
            );
            assert!(hub.hot_order("codex").is_empty());
            assert!(f.shutdowns().is_empty());
            release.send(()).unwrap();
            let (result, ()) = tokio::join!(opening, stop);
            if invalid_binding {
                assert_eq!(result, Err(InvalidRequest));
                assert!(
                    f.store
                        .get_session("a")
                        .unwrap()
                        .unwrap()
                        .native_session_id
                        .is_none()
                );
            } else {
                // 已接手的仅恢复请求允许正常收尾，关停后绝不能留下热路由或触发发言。
                assert!(matches!(result, Ok(_) | Err(InternalUnavailable)));
            }
            assert!(events.is_closed());
            assert_eq!(f.shutdowns(), ["a"]);
            assert!(f.harness.calls.prompts.lock().unwrap().is_empty());
            assert!(hub.hot_order("codex").is_empty());
            assert_eq!(hub.active_session_count().await, 0);
            assert!(hub.live_summaries().is_empty());
        })
        .await;
    }
}

#[tokio::test]
async fn sess_071_late_unloader_keeps_only_the_replacement_binding() {
    exercise(&["a", "b"], |f| async move {
        let hub = &f.hub;
        hub.resume_session_only("b").await.unwrap();
        let sibling = f.harness.sender();
        hub.resume_session_only("a").await.unwrap();
        let original = hub.active_instance("a").unwrap();
        let original_events = f.harness.sender();
        assert_eq!(hub.hot_order("codex"), ["b", "a"]);
        let (reserved, release_unloader) = hub.pause_next_unload();
        let unload = hub.unload_session("a");
        tokio::pin!(unload);
        tokio::select! {
            () = &mut unload => panic!("未停在旧实例退出登记后"),
            result = reserved => result.unwrap(),
        }
        assert_eq!(hub.hot_order("codex"), ["b"]);
        let (closing, release_shutdown) = f.harness.calls.shutdowns.pause("a");
        let reconnect = f.prompt("a");
        tokio::pin!(reconnect);
        tokio::select! {
            _ = &mut reconnect => panic!("原句柄尚未退出，不得重连完成"),
            result = closing => result.unwrap(),
        }
        assert_eq!(hub.active_instance("a"), None);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 0);
        assert!(!sibling.is_closed());
        release_shutdown.send(()).unwrap();
        reconnect.await.unwrap();
        let replacement = hub.active_instance("a").unwrap();
        assert_ne!(original, replacement);
        assert!(original_events.is_closed());
        assert_eq!(hub.hot_order("codex"), ["b", "a"]);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);

        // 原先发起卸载的等待者最后才执行 finish_exit，不能清走已发布的新实例。
        release_unloader.send(()).unwrap();
        unload.await;
        assert_eq!(hub.active_instance("a"), Some(replacement));
        assert_eq!(hub.hot_order("codex"), ["b", "a"]);
        assert_eq!(f.shutdowns(), ["a"]);
        assert!(hub.live_summaries()["a"].is_running);
        f.finish_latest("a").await;
        let new_events = f.harness.sender();
        hub.delete_active_session("a").await;
        assert!(new_events.is_closed());
        assert_eq!(hub.active_instance("a"), None);
        assert_eq!(hub.hot_order("codex"), ["b"]);
        assert!(!sibling.is_closed());
        hub.shutdown_all().await;
        assert!(sibling.is_closed());
        assert_eq!(f.shutdowns(), ["a", "a", "b"]);
        assert!(hub.hot_order("codex").is_empty());
        assert_eq!(hub.active_session_count().await, 0);
    })
    .await;
}

async fn next(stream: &mut CursorSubscription, sid: &str, seq: u64, turn: u32) -> TimelineDelta {
    let Some(SessionStreamEvent::Delta(frame)) = stream.events.recv().await else {
        panic!("预期同代连续事件");
    };
    assert_eq!(frame.stream_id, sid);
    assert_eq!(frame.stamp.generation(), stream.generation);
    assert_eq!(frame.stamp.event_seq().get(), seq);
    assert_eq!(frame.delta.turn_index, turn);
    assert!(frame.delta.is_complete);
    frame.delta
}

async fn send(hub: &SessionHub, sid: &str, text: &str) {
    hub.prompt_session(sid, text.into(), vec![], "owner".into())
        .await
        .unwrap();
}

fn check_received(f: &Fixture, roots: &[&str], inputs: &[&str]) {
    assert_eq!(f.harness.calls.prompts.lock().unwrap().as_slice(), roots);
    assert_eq!(f.harness.calls.received.lock().unwrap().as_slice(), inputs);
}

#[tokio::test]
async fn sess_071_peer_eof_finishes_queued_inputs_and_keeps_sibling() {
    exercise(&["a", "b"], |f| async move {
        let hub = &f.hub;
        hub.resume_session_only("b").await.unwrap();
        let sibling = f.harness.sender();
        let sibling_id = hub.active_instance("b").unwrap();
        let mut sibling_stream = hub.subscribe_session("b", None).await.unwrap();
        let (peer, incoming) = mpsc::channel(8);
        *f.harness.next_open.lock().unwrap() = Some(Box::new(move |mut opened| {
            Box::pin(async move {
                opened.events = incoming;
                Ok(opened)
            })
        }));
        let mut stream = hub.subscribe_session("a", None).await.unwrap();
        send(hub, "a", "sent").await;
        check_received(&f, &["a"], &["sent"]);
        let first = next(&mut stream, "a", 1, 0).await;
        assert_eq!(first.kind, TimelineItemKind::UserPrompt);
        assert!(first.text_delta.as_deref() == Some("sent") && first.prompt_status.is_none());
        for text in ["pending-one", "pending-two"] {
            send(hub, "a", text).await;
        }
        assert_eq!(hub.live_summaries()["a"].queued_inputs, 2);
        check_received(&f, &["a"], &["sent"]);
        // 只有服务端接收了第一条且另两条确实排队后才断开其事件通道。
        drop(peer);
        let failure = next(&mut stream, "a", 2, 0).await;
        assert_eq!(failure.kind, TimelineItemKind::AssistantMessage);
        assert!(failure.item_key.ends_with(":error") && failure.prompt_status.is_none());
        assert_eq!(
            failure.text_delta.as_deref(),
            Some("下行 Harness 连接意外关闭")
        );
        for (seq, turn, expected) in [(3, 1, "pending-one"), (4, 2, "pending-two")] {
            let cancelled = next(&mut stream, "a", seq, turn).await;
            assert_eq!(cancelled.kind, TimelineItemKind::UserPrompt);
            assert_eq!(
                cancelled.prompt_status,
                Some(UserPromptStatus::CancelledQueued)
            );
            assert_eq!(cancelled.text_delta.as_deref(), Some(expected));
        }
        f.wait_for(|| !hub.live_summaries()["a"].is_running).await;
        assert_eq!(hub.live_summaries()["a"].queued_inputs, 0);
        assert_eq!(hub.hot_order("codex"), ["b"]);
        check_received(&f, &["a"], &["sent"]);
        let dirty = f.snapshots.memory.recovery_state("a");
        assert_eq!(dirty.dirty, SessionDirtyState::DirtyUnclosed);
        let point = dirty.watermark.unwrap();
        assert_eq!(point.generation(), stream.generation);
        assert_eq!(point.last_event_seq(), 4);

        send(hub, "b", "sibling").await;
        assert_eq!(hub.active_instance("b"), Some(sibling_id));
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 2);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 0);
        let sibling_input = next(&mut sibling_stream, "b", 1, 0).await;
        assert_eq!(sibling_input.text_delta.as_deref(), Some("sibling"));
        sibling
            .send(HarnessStreamEvent::TurnFinished {
                stop_reason: "end_turn".into(),
            })
            .await
            .unwrap();
        assert!(
            next(&mut sibling_stream, "b", 2, 0)
                .await
                .item_key
                .ends_with(":turn_end")
        );
        check_received(&f, &["a", "b"], &["sent", "sibling"]);
        hub.shutdown_all().await;
        assert!(sibling.is_closed());
        assert!(stream.events.recv().await.is_none());
        assert_eq!(hub.active_session_count().await, 0);
        assert!(hub.hot_order("codex").is_empty());

        // 保存中断时的真实脏水位。先关停原执行体，再将该时点的快照交给全新中枢。
        let reboot = SessionHub::new(
            534,
            SessionResourcePolicy::standard(),
            16,
            f.store.clone(),
            Arc::new(crate::m2_tests::recovery_tests::Snapshots {
                reads: ReadProbe::default(),
                state: Mutex::new(dirty),
            }),
            f.snapshots.memory.clone(),
            f.harness.clone(),
        );
        let mut resumed = reboot
            .subscribe_session(
                "a",
                Some(StreamResumeCursor {
                    generation: point.generation(),
                    last_event_seq: point.last_event_seq(),
                }),
            )
            .await
            .unwrap();
        assert_ne!(resumed.generation, point.generation());
        assert!(
            matches!(resumed.events.recv().await, Some(SessionStreamEvent::Reset(generation))
            if generation == resumed.generation)
        );
        assert!(reboot.hot_order("codex").is_empty());
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 2);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 0);
        check_received(&f, &["a", "b"], &["sent", "sibling"]);
        send(&reboot, "a", "explicit").await;
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);
        // ManualHarnessPort 的恢复也经 start_session 分配句柄。
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 3);
        let fresh = next(&mut resumed, "a", 1, 0).await;
        assert!(
            fresh.kind == TimelineItemKind::UserPrompt
                && fresh.text_delta.as_deref() == Some("explicit")
        );
        let current = f.harness.sender();
        current
            .send(HarnessStreamEvent::TurnFinished {
                stop_reason: "end_turn".into(),
            })
            .await
            .unwrap();
        assert!(
            next(&mut resumed, "a", 2, 0)
                .await
                .item_key
                .ends_with(":turn_end")
        );
        assert_eq!(reboot.hot_order("codex"), ["a"]);
        reboot.shutdown_all().await;
        assert!(current.is_closed());
        assert_eq!(reboot.active_session_count().await, 0);
        assert!(reboot.hot_order("codex").is_empty());
        assert!(resumed.events.recv().await.is_none());
        check_received(&f, &["a", "b", "a"], &["sent", "sibling", "explicit"]);
    })
    .await;
}
