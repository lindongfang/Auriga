//! SESS-063、065、066：通过真实会话中枢区分驻留执行体和已建立的原生绑定。
mod interruptions;

use super::*;
use crate::ports::harness::HarnessElicitationRequest;
use auriga_protocol::{HarnessPermissionModeWire, SessionConfigUpdateParams};

impl Fixture {
    fn shutdowns(&self) -> Vec<String> {
        self.harness.calls.shutdowns.calls.lock().unwrap().clone()
    }

    // exercise_with_capacity 为整个用例设置了超时，等待实际状态变更，不用短时静默推断成功。
    async fn wait_for(&self, ready: impl Fn() -> bool) {
        let mut updates = self.hub.subscribe_watch_revisions();
        while !ready() {
            updates.changed().await.unwrap();
        }
    }

    async fn finish_latest(&self, sid: &str) {
        assert!(self.hub.live_summaries()[sid].is_running);
        self.harness
            .sender()
            .send(HarnessStreamEvent::TurnFinished {
                stop_reason: "end_turn".into(),
            })
            .await
            .unwrap();
        self.wait_for(|| !self.hub.live_summaries()[sid].is_running)
            .await;
    }
}

#[tokio::test]
async fn sess_063_cold_subscription_does_not_evict_until_first_input() {
    let hot = ["a", "b", "c", "d", "e", "f", "g", "h"];
    exercise(&[&hot[..], &["x"]].concat(), move |f| async move {
        let hub = &f.hub;
        f.store.bind_native_session_id("x", "native-x", 2).unwrap();
        for sid in hot {
            f.prompt(sid).await.unwrap();
            f.finish_latest(sid).await;
        }
        let generation = TimelineGeneration::new(3, 4);
        *f.snapshots.seeded.lock().unwrap() = Some(SnapshotWatermark::continuous_with_next_turn(
            generation, 12, 6,
        ));
        assert_eq!(hub.active_session_count().await, 8);
        let mut first = hub.subscribe_session("x", None).await.unwrap();
        assert_eq!(f.shutdowns(), Vec::<String>::new());
        assert_eq!(hub.active_session_count().await, 9);
        let instance = hub.active_instance("x").unwrap();
        for _ in 0..3 {
            let cold = hub.subscribe_session("x", None).await.unwrap();
            let mut oldest = hub.subscribe_session("a", None).await.unwrap();
            assert!(matches!(
                oldest.events.recv().await,
                Some(SessionStreamEvent::Delta(_))
            ));
            assert_eq!(hub.live_summaries()["x"].generation, generation);
            assert_eq!(hub.active_instance("x"), Some(instance));
            assert_eq!(hub.hot_order("codex"), hot);
            drop((cold, oldest));
            assert_eq!(hub.hot_order("codex"), hot);
            assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 8);
            assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 0);
            assert!(f.shutdowns().is_empty());
        }

        let (entered, opening) = oneshot::channel();
        let (allow, proceed) = oneshot::channel();
        *f.harness.next_open.lock().unwrap() = Some(Box::new(move |opened| {
            Box::pin(async move {
                entered.send(()).unwrap();
                proceed.await.unwrap();
                Ok(opened)
            })
        }));
        let input = f.prompt("x");
        tokio::pin!(input);
        tokio::select! {
            res = input.as_mut() => panic!("恢复应答前已结束 {res:?}"),
            opened = opening => opened.unwrap(),
        }
        assert_eq!(hub.hot_order("codex"), hot);
        assert!(f.shutdowns().is_empty());
        allow.send(()).unwrap();
        input.await.unwrap();
        f.wait_for(|| !hub.live_summaries().contains_key("a")).await;
        assert_eq!(f.shutdowns(), ["a"]);
        let Some(SessionStreamEvent::Delta(delta)) = first.events.recv().await else {
            panic!("原订阅未收到第一轮输入");
        };
        assert_eq!(delta.stamp.generation(), generation);
        assert_eq!(delta.stamp.event_seq().get(), 13);
        assert_eq!(delta.delta.turn_index, 6);
        assert_eq!(delta.delta.kind, TimelineItemKind::UserPrompt);
        f.finish_latest("x").await;
        f.prompt("x").await.unwrap();
        for (seq, turn) in [(14, 6), (15, 7)] {
            let Some(SessionStreamEvent::Delta(delta)) = first.events.recv().await else {
                panic!("续轮中断");
            };
            assert_eq!(delta.stamp.generation(), generation);
            assert_eq!(delta.stamp.event_seq().get(), seq);
            assert_eq!(delta.delta.turn_index, turn);
        }
        assert_eq!(
            hub.hot_order("codex"),
            ["b", "c", "d", "e", "f", "g", "h", "x"]
        );
        // 手动端口的 resume 也经 start_session 分配句柄，单独核对恢复请求数。
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 9);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);
        assert_eq!(f.shutdowns(), ["a"]);
    })
    .await;
}

#[tokio::test]
async fn sess_065_failed_opens_do_not_displace_an_existing_binding() {
    exercise_with_capacity(
        &["a", "new", "resume", "bind", "mode", "config"],
        1,
        |f| async move {
            f.hub.resume_session_only("a").await.unwrap();
            f.store
                .bind_native_session_id("resume", "native-resume", 2)
                .unwrap();
            for sid in ["new", "resume"] {
                *f.harness.next_open.lock().unwrap() =
                    Some(Box::new(|_| Box::pin(async { Err(InternalUnavailable) })));
                assert_eq!(f.prompt(sid).await, Err(InternalUnavailable));
                assert!(f.shutdowns().is_empty());
                assert_eq!(f.hub.hot_order("codex"), ["a"]);
            }
            assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);
            *f.harness.next_open.lock().unwrap() = Some(Box::new(|mut opened| {
                Box::pin(async move {
                    opened.native_session_id = Some(String::new());
                    Ok(opened)
                })
            }));
            assert_eq!(f.prompt("bind").await, Err(InvalidRequest));
            assert_eq!(f.shutdowns(), ["bind"]);

            // 冷态目录允许所选权限，但本次建连报告不支持。另让恢复后的配置同步明确失败。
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
            for sid in ["mode", "config"] {
                if sid == "mode" {
                    *f.harness.next_open.lock().unwrap() = Some(Box::new(|mut opened| {
                        Box::pin(async move {
                            opened.session_capabilities =
                                Some(auriga_protocol::HarnessCapabilities::default());
                            Ok(opened)
                        })
                    }));
                } else {
                    f.store
                        .bind_native_session_id(sid, "native-config", 2)
                        .unwrap();
                }
                f.hub
                    .update_session_config(SessionConfigUpdateParams {
                        session_id: sid.into(),
                        model: (sid == "config").then(|| "chosen".into()),
                        permission_mode: (sid == "mode").then(|| "once".into()),
                        session_options: std::collections::BTreeMap::new(),
                    })
                    .await
                    .unwrap();
                assert_eq!(
                    f.prompt(sid).await,
                    Err(ContractErrorCategory::CapabilityUnsupported)
                );
                assert_eq!(f.hub.hot_order("codex"), ["a"]);
            }
            assert_eq!(f.shutdowns(), ["bind", "mode", "config"]);
            assert_eq!(f.harness.calls.configs.lock().unwrap().clone(), ["config"]);
            assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 2);
            assert!(f.harness.calls.prompts.lock().unwrap().is_empty());

            f.harness
                .calls
                .reject_next_prompt
                .store(true, Ordering::SeqCst);
            assert_eq!(f.prompt("new").await, Err(InternalUnavailable));
            f.wait_for(|| !f.hub.live_summaries().contains_key("a"))
                .await;
            assert_eq!(f.hub.hot_order("codex"), ["new"]);
            assert_eq!(f.harness.calls.prompts.lock().unwrap().clone(), ["new"]);
            assert_eq!(f.shutdowns(), ["bind", "mode", "config", "a"]);
        },
    )
    .await;
}

#[tokio::test]
async fn sess_065_failure_and_eof_release_only_the_current_binding() {
    for eof in [false, true] {
        exercise(&["a", "b", "c"], move |f| async move {
            let hub = &f.hub;
            hub.resume_session_only("b").await.unwrap();
            let (tx, rx) = mpsc::channel(8);
            *f.harness.next_open.lock().unwrap() = Some(Box::new(move |mut opened| {
                Box::pin(async move {
                    opened.events = rx;
                    Ok(opened)
                })
            }));
            f.prompt("a").await.unwrap();
            let instance = hub.active_instance("a").unwrap();
            assert_eq!(hub.hot_order("codex"), ["b", "a"]);
            let stale = if eof {
                drop(tx);
                None
            } else {
                tx.send(HarnessStreamEvent::Failed {
                    category: InternalUnavailable,
                    message: "offline".into(),
                })
                .await
                .unwrap();
                tx.closed().await;
                Some(tx)
            };
            f.wait_for(|| !hub.live_summaries()["a"].is_running).await;
            assert_eq!(hub.hot_order("codex"), ["b"]);
            assert_eq!(hub.active_instance("a"), Some(instance));
            f.prompt("a").await.unwrap();
            assert_eq!(hub.active_instance("a"), Some(instance));
            if let Some(old) = stale {
                assert!(
                    old.send(HarnessStreamEvent::Failed {
                        category: InternalUnavailable,
                        message: "late failure".into(),
                    })
                    .await
                    .is_err()
                );
            }
            assert_eq!(hub.hot_order("codex"), ["b", "a"]);
            f.finish_latest("a").await;
            let mut sub = hub.subscribe_session("a", None).await.unwrap();
            for sid in ["a", "c"] {
                f.store.set_session_archived(sid, true, 3).unwrap();
                hub.clear_archived_session_runtime(sid).await;
            }
            assert_eq!(hub.hot_order("codex"), ["b", "a"]);
            assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 3);
            assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);
            assert!(!sub.events.is_closed());
            hub.delete_active_session("a").await;
            while !matches!(
                sub.events.recv().await.unwrap(),
                SessionStreamEvent::Deleted
            ) {}
            assert_eq!(hub.hot_order("codex"), ["b"]);
            assert_eq!(hub.shutdown_actors_for_workspace("/repo/b").await, 1);
            assert!(hub.hot_order("codex").is_empty());
            f.store.set_session_archived("c", false, 4).unwrap();
            hub.resume_session_only("c").await.unwrap();
            assert_eq!(hub.hot_order("codex"), ["c"]);
            hub.shutdown_all().await;
            assert_eq!(hub.active_session_count().await, 0);
            assert!(hub.hot_order("codex").is_empty());
            assert_eq!(f.shutdowns(), ["a", "b", "c"]);
        })
        .await;
    }
}

#[tokio::test]
async fn sess_065_deletion_wins_over_reclaim_and_abort_rechecks() {
    for timer in [false, true] {
        for commit in [false, true] {
            exercise_with_timeout(
                &["a", "b"],
                1,
                SessionResourcePolicy::standard(),
                timer.then(|| Duration::from_millis(150)),
                move |f| async move {
                    let hub = &f.hub;
                    hub.resume_session_only("a").await.unwrap();
                    let mut sub = hub.subscribe_session("a", None).await.unwrap();
                    let mut checks = hub.observe_reclaim("a");
                    // 模拟删除已登记，元数据检查尚未完成。
                    let deleting = hub.begin_deleting_session("a").unwrap();
                    if !timer {
                        hub.resume_session_only("b").await.unwrap();
                    }
                    checks.changed().await.unwrap();
                    assert!(hub.lru_contains("a"));
                    assert!(!sub.events.is_closed());
                    assert!(f.shutdowns().is_empty());
                    if commit {
                        hub.delete_active_session("a").await;
                        assert!(matches!(
                            sub.events.recv().await,
                            Some(SessionStreamEvent::Deleted)
                        ));
                    }
                    drop(deleting);
                    // 失败或取消后也必须自行复查，不靠下次建连。
                    f.wait_for(|| !hub.live_summaries().contains_key("a")).await;
                    assert!(sub.events.recv().await.is_none());
                    assert_eq!(f.shutdowns(), ["a"]);
                    assert_eq!(hub.lru_contains("b"), !timer);
                },
            )
            .await;
        }
    }
}

#[tokio::test]
async fn sess_066_capacity_skips_protected_routes_and_rechecks_without_another_open() {
    exercise_with_capacity(
        &["run", "queue", "approval", "question", "idle", "e", "x"],
        5,
        |f| async move {
            let hub = &f.hub;
            f.prompt("run").await.unwrap();
            f.prompt("queue").await.unwrap();
            f.prompt("queue").await.unwrap();
            assert_eq!(hub.live_summaries()["queue"].queued_inputs, 1);
            // 单独挂起审批、提问，避免被活跃回合保护掩盖实际判据。
            hub.resume_session_only("approval").await.unwrap();
            let approval = f.harness.sender();
            let (responder, decision) = oneshot::channel();
            let (_commit_approval, response_committed) = oneshot::channel();
            approval
                .send(HarnessStreamEvent::PermissionRequested(
                    HarnessPermissionRequest {
                        approval_id: "p".into(),
                        subagent_session_id: None,
                        tool_call_id: "t".into(),
                        tool_name: "test".into(),
                        options: Vec::new(),
                        responder,
                        response_committed,
                    },
                ))
                .await
                .unwrap();
            f.wait_for(|| hub.live_summaries()["approval"].pending_approvals == 1)
                .await;
            assert!(!hub.live_summaries()["approval"].is_running);

            hub.resume_session_only("question").await.unwrap();
            let mut sub = hub.subscribe_session("question", None).await.unwrap();
            let (responder, mut answer) = oneshot::channel();
            let (_commit_question, response_committed) = oneshot::channel();
            f.harness
                .sender()
                .send(HarnessStreamEvent::ElicitationRequested(
                    HarnessElicitationRequest {
                        elicitation_id: "q".into(),
                        subagent_session_id: None,
                        questions: vec![auriga_protocol::ElicitationQuestionWire {
                            id: "q1".into(),
                            short_stem: None,
                            prompt: "确认".into(),
                            multi_select: false,
                            options: vec![auriga_protocol::ElicitationOptionWire {
                                id: "yes".into(),
                                label: "是".into(),
                                description: None,
                                recommended: true,
                            }],
                        }],
                        allow_custom_input: false,
                        url_auth: None,
                        responder,
                        response_committed,
                    },
                ))
                .await
                .unwrap();
            assert!(
                matches!(sub.events.recv().await, Some(SessionStreamEvent::Delta(d))
            if d.delta.elicitation_card.is_some())
            );
            assert!(!hub.live_summaries()["question"].is_running);

            hub.resume_session_only("idle").await.unwrap();
            assert_eq!(
                hub.hot_order("codex"),
                ["run", "queue", "approval", "question", "idle"]
            );
            f.prompt("e").await.unwrap();
            f.wait_for(|| !hub.live_summaries().contains_key("idle"))
                .await;
            assert_eq!(f.shutdowns(), ["idle"]);
            f.prompt("x").await.unwrap();
            assert_eq!(
                hub.hot_order("codex"),
                ["run", "queue", "approval", "question", "e", "x"]
            );
            approval
                .send(HarnessStreamEvent::PermissionCancelled {
                    approval_id: "p".into(),
                })
                .await
                .unwrap();
            assert_eq!(
                decision.await.unwrap(),
                HarnessPermissionDecision::Cancelled
            );
            f.wait_for(|| !hub.live_summaries().contains_key("approval"))
                .await;
            assert_eq!(f.shutdowns(), ["idle", "approval"]);
            assert_eq!(
                hub.hot_order("codex"),
                ["run", "queue", "question", "e", "x"]
            );
            assert_eq!(answer.try_recv(), Err(oneshot::error::TryRecvError::Empty));
            assert_eq!(hub.live_summaries()["queue"].queued_inputs, 1);
        },
    )
    .await;
}

#[tokio::test]
async fn sess_066_recheck_oldest_after_native_activity_or_another_release() {
    for free_slot in [false, true] {
        exercise_with_capacity(&["a", "b", "c"], 2, move |f| async move {
            let hub = &f.hub;
            hub.resume_session_only("a").await.unwrap();
            hub.resume_session_only("b").await.unwrap();
            let (arrived, issued) = oneshot::channel();
            let (allow, release) = oneshot::channel();
            *f.harness.calls.pause_config.lock().unwrap() = Some((arrived, release));
            let update = hub.update_session_config(SessionConfigUpdateParams {
                session_id: "a".into(),
                model: Some("changed".into()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            });
            tokio::pin!(update);
            tokio::select! {
                result = update.as_mut() => panic!("配置应答前提前结束 {result:?}"),
                result = issued => result.unwrap(),
            }
            // A 尚未收到成功应答时被选为候选，随后按最新顺序和容量重新裁决。
            f.prompt("c").await.unwrap();
            assert_eq!(hub.hot_order("codex"), ["a", "b", "c"]);
            if free_slot {
                hub.unload_session("c").await;
            }
            allow.send(()).unwrap();
            update.await.unwrap();
            if free_slot {
                assert_eq!(hub.hot_order("codex"), ["b", "a"]);
                assert_eq!(f.shutdowns(), ["c"]);
            } else {
                f.wait_for(|| !hub.live_summaries().contains_key("b")).await;
                assert_eq!(hub.hot_order("codex"), ["c", "a"]);
                assert_eq!(f.shutdowns(), ["b"]);
            }
            assert_eq!(hub.live_summaries()["a"].model.as_deref(), Some("changed"));
        })
        .await;
    }
}

#[tokio::test]
async fn sess_066_concurrent_opens_reclaim_only_the_excess_and_isolate_drivers() {
    exercise_with_capacity(&["a", "b", "c", "d"], 2, |f| async move {
        let hub = &f.hub;
        let mut isolated = f.store.get_session("a").unwrap().unwrap();
        "other".clone_into(&mut isolated.harness_id);
        "isolated".clone_into(&mut isolated.session_id);
        f.store.create_session(isolated).unwrap();
        hub.resume_session_only("a").await.unwrap();
        hub.resume_session_only("b").await.unwrap();
        let (closing, release) = f.harness.calls.shutdowns.pause("a");
        let (c, d) = tokio::join!(f.prompt("c"), f.prompt("d"));
        c.unwrap();
        d.unwrap();
        closing.await.unwrap();
        f.prompt("isolated").await.unwrap();
        assert_eq!(hub.hot_order("other"), ["isolated"]);
        release.send(()).unwrap();
        f.wait_for(|| {
            let summaries = hub.live_summaries();
            !summaries.contains_key("a") && !summaries.contains_key("b")
        })
        .await;
        let mut closed = f.shutdowns();
        closed.sort();
        assert_eq!(closed, ["a", "b"]);
        let mut hot = hub.hot_order("codex");
        hot.sort();
        assert_eq!(hot, ["c", "d"]);
        assert_eq!(hub.hot_order("other"), ["isolated"]);
    })
    .await;
}

#[tokio::test]
async fn sess_070_legacy_failure_preserves_phase_without_declaring_exhaustion() {
    use crate::domain::session_hub::PromptError;
    use crate::ports::harness::{RecoveryError, TurnPromptOptions};
    use ContractErrorCategory::CapabilityUnsupported;
    exercise_with_capacity(&["hot", "fresh", "cold"], 1, |f| async move {
        f.hub.resume_session_only("hot").await.unwrap();
        f.store
            .bind_native_session_id("cold", "native-cold", 2)
            .unwrap();
        let mut history = f.hub.subscribe_session("cold", None).await.unwrap();
        for (sid, expected) in [
            ("fresh", PromptError::Other(CapabilityUnsupported)),
            (
                "cold",
                PromptError::Recovery(RecoveryError::Failed(CapabilityUnsupported)),
            ),
            (
                "cold",
                PromptError::Recovery(RecoveryError::Failed(InternalUnavailable)),
            ),
        ] {
            let category = ContractErrorCategory::from(expected);
            *f.harness.next_open.lock().unwrap() =
                Some(Box::new(move |_| Box::pin(async move { Err(category) })));
            let result = f
                .hub
                .prompt_session_with_options_detailed(
                    sid,
                    "run".into(),
                    vec![],
                    TurnPromptOptions::default(),
                    "owner".to_owned().into(),
                    #[cfg(feature = "test-support")]
                    None,
                )
                .await;
            assert_eq!(result.err(), Some(expected));
            assert_eq!(f.hub.hot_order("codex"), ["hot"]);
            assert!(f.shutdowns().is_empty());
        }
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 2);
        f.prompt("cold").await.unwrap();
        let Some(SessionStreamEvent::Delta(first)) = history.events.recv().await else {
            panic!("expected first accepted input")
        };
        assert_eq!(first.delta.kind, TimelineItemKind::UserPrompt);
        assert_eq!(first.delta.turn_index, 0);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 3);
        f.wait_for(|| !f.hub.live_summaries().contains_key("hot"))
            .await;
        assert_eq!(f.shutdowns(), ["hot"]);
    })
    .await;
}
