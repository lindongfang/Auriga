//! SESS-064：关闭定时卸载后，仅由订阅恢复的共享根仍按接收端寿命退出。
use super::*;
use auriga_contract::StreamResumeCursor;

async fn exercise_no_idle<F: Future<Output = ()> + Send + 'static>(
    test: impl FnOnce(Fixture) -> F,
) {
    let policy = SessionResourcePolicy {
        idle_reclaim_seconds: 0,
        ..SessionResourcePolicy::standard()
    };
    exercise_with_policy(
        &["a", "b"],
        DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
        policy,
        test,
    )
    .await;
}

// 外层夹具限制总时长。这里只观察监督表和版本通知，不发可能重新唤醒该根的命令。
async fn wait_for_release(hub: &SessionHub, sid: &str) {
    let mut watch = hub.subscribe_watch_revisions();
    while hub.active_instance(sid).is_some() || hub.live_summaries().contains_key(sid) {
        watch.changed().await.unwrap();
    }
    assert_eq!(hub.recovery_waiters(sid), 0);
    assert!(!hub.lru_contains(sid));
}

#[tokio::test]
async fn sess_064_last_receiver_releases_only_subscription_owned_roots() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let created = hub
            .create_session("/repo/new".into(), "codex".into(), None)
            .await
            .unwrap();
        let sid = &created.session_id;
        let original = hub.active_instance(sid).unwrap();
        drop(hub.subscribe_session(sid, None).await.unwrap());

        for reads in 1..=3 {
            let first = hub.subscribe_session("a", None).await.unwrap();
            let instance = hub.active_instance("a").unwrap();
            let second = hub.subscribe_session("a", None).await.unwrap().events;
            drop(first);
            // 让另一个根完成完整的订阅和退出，持有移出的接收端仍须保护 A。
            drop(hub.subscribe_session("b", None).await.unwrap());
            wait_for_release(hub, "b").await;
            assert_eq!(hub.active_instance("a"), Some(instance));
            assert_eq!(f.snapshots.reads.count("a"), reads);
            assert!(!second.is_closed());
            drop(second);
            wait_for_release(hub, "a").await;
            assert_eq!(hub.active_instance(sid), Some(original));
            assert_eq!(hub.active_session_count().await, 1);
        }
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
        assert!(f.harness.calls.shutdowns.calls.lock().unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn sess_064_cancelled_recovery_lost_reply_and_lagged_cursor_leave_no_root() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let mut blocked = f.snapshots.reads.pause("a");
        tokio::select! {
            () = blocked.wait() => {}
            _ = hub.subscribe_session("a", None) => panic!("快照放行前不应完成订阅"),
        }
        assert_eq!(hub.recovery_waiters("a"), 0);
        blocked.open().await;
        assert_eq!(hub.active_instance("a"), None);

        // 单线程执行器上优先推进请求，发布通知到达时丢弃仍在等待挂接回复的请求。
        let mut watch = hub.subscribe_watch_revisions();
        tokio::select! {
            biased;
            _ = hub.subscribe_session("a", None) => panic!("尚未让执行体处理订阅"),
            result = watch.changed() => result.unwrap(),
        }
        assert!(hub.active_instance("a").is_some());
        wait_for_release(hub, "a").await;

        let generation = TimelineGeneration::new(1, 3);
        *f.snapshots.seeded.lock().unwrap() = Some(SnapshotWatermark::continuous(generation, 7));
        let cursor = StreamResumeCursor {
            generation,
            last_event_seq: 1,
        };
        let mut stream = hub.subscribe_session("a", Some(cursor)).await.unwrap();
        assert!(
            matches!(stream.events.recv().await, Some(SessionStreamEvent::Lagged(notice))
            if notice.generation == generation && notice.watermark_event_seq == 7)
        );
        assert!(stream.events.recv().await.is_none());
        wait_for_release(hub, "a").await;
        assert_eq!(hub.active_session_count().await, 0);
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn sess_064_recovery_waiter_still_owns_root_before_attach() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let mut blocked = f.snapshots.reads.pause("a");
        let first = hub.subscribe_session("a", None);
        tokio::pin!(first);
        tokio::select! {
            () = blocked.wait() => {}
            _ = &mut first => panic!("快照放行前不应完成订阅"),
        }
        let second = hub.subscribe_session("a", None);
        tokio::pin!(second);
        tokio::select! {
            biased;
            _ = &mut second => panic!("不能绕过同根恢复"),
            () = std::future::ready(()) => {}
        }
        assert_eq!(hub.recovery_waiters("a"), 2);
        blocked.open().await;
        let subscribed = first.await.unwrap();
        let instance = hub.active_instance("a").unwrap();
        drop(subscribed);

        // 第二个请求仍持有原恢复的等待凭据，尚未取得已发布的执行体。
        drop(hub.subscribe_session("b", None).await.unwrap());
        wait_for_release(hub, "b").await;
        let remaining = second.await.unwrap();
        assert_eq!(hub.active_instance("a"), Some(instance));
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert!(!remaining.events.is_closed());
        drop(remaining);
        wait_for_release(hub, "a").await;
    })
    .await;
}

#[tokio::test]
async fn sess_064_invalidated_subscription_cannot_pin_a_new_instance() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let mut blocked = f.snapshots.reads.pause("a");
        let old = hub.subscribe_session("a", None);
        tokio::pin!(old);
        tokio::select! {
            () = blocked.wait() => {}
            _ = &mut old => panic!("旧实例仍在读取快照"),
        }
        hub.unload_session("a").await;
        let fresh = hub.subscribe_session("a", None).await.unwrap();
        drop(fresh);
        // 故意保持旧挂接凭据，直到新实例确认退出。
        wait_for_release(hub, "a").await;
        blocked.open().await;
        assert!(matches!(old.await, Err(InvalidRequest)));
        assert_eq!(f.snapshots.reads.count("a"), 2);
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn sess_064_subscription_takes_over_cancelled_recovery() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let mut blocked = f.snapshots.reads.pause("a");
        let mut initial = Box::pin(hub.ensure_session_ready("a"));
        tokio::select! {
            () = blocked.wait() => {}
            _ = &mut initial => panic!("快照尚未就绪"),
        }
        let subscriber = hub.subscribe_session("a", None);
        tokio::pin!(subscriber);
        tokio::select! {
            biased;
            _ = &mut subscriber => panic!("应等待已有恢复"),
            () = std::future::ready(()) => {}
        }
        assert_eq!(hub.recovery_waiters("a"), 2);
        drop(initial);
        assert_eq!(hub.recovery_waiters("a"), 1);
        blocked.open().await;
        drop(subscriber.await.unwrap());
        wait_for_release(hub, "a").await;
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn sess_064_last_disconnect_yields_to_reserved_unload() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let sub = hub.subscribe_session("a", None).await.unwrap();
        let mut checks = hub.observe_reclaim("a");
        let (closing, release) = hub.pause_next_unload();
        let mut tasks = JoinSet::new();
        let unloading = hub.clone();
        tasks.spawn(async move { unloading.unload_session("a").await });
        closing.await.unwrap();
        drop(sub);
        checks.changed().await.unwrap();
        // 让其他根往返一次，已交给外部关闭的执行体不得反复唤醒自己。
        drop(hub.subscribe_session("b", None).await.unwrap());
        wait_for_release(hub, "b").await;
        assert_eq!(*checks.borrow(), 1);
        release.send(()).unwrap();
        tasks.join_next().await.unwrap().unwrap();
        wait_for_release(hub, "a").await;
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn sess_064_new_subscription_and_prompt_can_cross_last_disconnect() {
    exercise_no_idle(|f| async move {
        let hub = &f.hub;
        let first = hub.subscribe_session("a", None).await.unwrap();
        let instance = hub.active_instance("a").unwrap();
        // 把第二次订阅投进同根邮箱，旧接收端在其取得回执前退出。
        let next = hub.subscribe_session("a", None);
        tokio::pin!(next);
        tokio::select! {
            biased;
            _ = &mut next => panic!("新订阅尚未被执行体处理"),
            () = std::future::ready(()) => drop(first),
        }
        let attached = next.await.unwrap();
        assert_eq!(hub.active_instance("a"), Some(instance));
        assert!(!attached.events.is_closed());
        drop(attached);
        wait_for_release(hub, "a").await;

        // 完全退出后再订阅需要新实例。首次输入与最后一个接收端离开交错。
        let last = hub.subscribe_session("a", None).await.unwrap();
        assert_ne!(hub.active_instance("a").unwrap(), instance);
        let input = f.prompt("a");
        tokio::pin!(input);
        tokio::select! {
            biased;
            _ = &mut input => panic!("首次输入尚未被执行体处理"),
            () = std::future::ready(()) => drop(last),
        }
        input.await.unwrap();
        let bound = hub.active_instance("a").unwrap();
        drop(hub.subscribe_session("a", None).await.unwrap());
        drop(hub.subscribe_session("b", None).await.unwrap());
        wait_for_release(hub, "b").await;
        assert_eq!(hub.active_instance("a"), Some(bound));
        assert_eq!(hub.active_session_count().await, 1);
        assert!(hub.lru_contains("a"));
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(*f.harness.calls.prompts.lock().unwrap(), ["a"]);
        assert!(f.harness.calls.shutdowns.calls.lock().unwrap().is_empty());
    })
    .await;
}
