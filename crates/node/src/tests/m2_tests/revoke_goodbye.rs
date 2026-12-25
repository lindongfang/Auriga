//! 只订阅摘要，独立控制普通队列占用、撤权和真正的 WebSocket 收件。
use super::*;
use crate::domain::trust::ConnectionGrant;
use crate::ingress::{open_pre_authenticated_channel, session::PreAuthenticatedChannel};
use crate::remote_gateway_adapter::pump_test_channel;
use futures_util::StreamExt as _;
use tokio::time::timeout;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

const DEVICE: &str = "revoked-peer";
const WAIT: Duration = Duration::from_secs(4);

fn setup() -> (TestEnv, ConnectionGrant) {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let owner = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    (env, owner)
}

async fn queued_summary(
    env: &TestEnv,
    capacity: usize,
) -> (PreAuthenticatedChannel, ConnectionGrant) {
    let grant = pair_and_admit_remote(env, DEVICE, PairedDeviceKind::Client);
    let hello = HelloFrame::current(ClientKind::RemoteSessionClient);
    let old = env
        .app
        .trust()
        .admit_remote(
            &hello,
            &DeviceAssertion {
                device_id: DEVICE.into(),
                compact_jws: "valid-jws".into(),
            },
        )
        .unwrap();
    let mut connection = open_pre_authenticated_channel(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        grant,
        &hello,
        env.shutdown.child_token(),
        capacity,
    )
    .await
    .unwrap();
    assert!(matches!(
        connection.rx.recv().await,
        Some(ServerFrame::Welcome { .. })
    ));
    connection
        .tx
        .send(ClientFrame::Subscribe {
            subscription_id: "summary".into(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await
        .unwrap();
    while connection.rx.is_empty() {
        tokio::task::yield_now().await;
    }
    assert_eq!(connection.rx.len(), 1);
    assert_eq!(connection.rx.capacity(), capacity - 1);
    assert!(!connection.rx.is_closed());
    assert!((connection.check)().is_none());
    (connection, old)
}

async fn expect_terminal(connection: PreAuthenticatedChannel, reason: DisconnectReason) {
    let (server, peer) = tokio::io::duplex(1024);
    let pump = tokio::spawn(pump_test_channel(server, connection));
    let mut reader = WebSocketStream::from_raw_socket(peer, Role::Client, None).await;
    let Some(Ok(Message::Text(data))) = reader.next().await else {
        panic!("missing terminal frame")
    };
    assert!(matches!(serde_json::from_str::<ServerFrame>(&data),
        Ok(ServerFrame::Goodbye { reason: observed }) if observed == reason));
    assert!(matches!(reader.next().await, Some(Ok(Message::Close(_)))));
    drop(reader);
    pump.await.unwrap();
}

#[tokio::test]
async fn rvgb_001_queued_summary_cannot_hide_revocation() {
    for capacity in [2, 1] {
        timeout(WAIT, async {
            let (env, owner) = setup();
            let (connection, old) = queued_summary(&env, capacity).await;
            // 不启动注册表监听。仅依靠连接自己的订阅也应主动唤醒。
            assert_eq!(
                env.app
                    .trust()
                    .revoke_device(owner.admin_token().unwrap(), DEVICE),
                Ok(true)
            );
            assert!(!env.app.trust().is_grant_current(&old));
            connection.invalidated.cancelled().await;
            connection.tx.closed().await;
            assert_eq!(env.registry.active_count().await, 0);
            assert!(connection.rx.is_closed());
            assert_eq!(connection.rx.len(), 1);
            expect_terminal(connection, DisconnectReason::DeviceRevoked).await;
            eprintln!(
                "capacity={capacity} summary_queued=1 active=0 goodbye=DeviceRevoked close=true"
            );
            env.shutdown.cancel();
            env.app.shutdown_sessions().await;
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn rvgb_002_duplicate_sweep_and_late_event_preserve_new_grant() {
    for repair in [false, true] {
        timeout(WAIT, async {
            let (env, owner) = setup();
            let (local, mut frames) = connect_local_owner(&env).await;
            let sid = create_session_via_client(&local, &mut frames, "create").await;
            let (old_channel, old) = queued_summary(&env, 1).await;
            let reason = if repair {
                let _next = pair_and_admit_remote(&env, DEVICE, PairedDeviceKind::Client);
                DisconnectReason::RepairingInvalidated
            } else {
                assert_eq!(
                    env.app
                        .trust()
                        .revoke_device(owner.admin_token().unwrap(), DEVICE),
                    Ok(true)
                );
                DisconnectReason::DeviceRevoked
            };
            // 当前线程未让出，扫除和重复信号在旧连接注销前到达。
            assert_eq!(
                env.registry
                    .sweep_revoked_connections(env.app.trust())
                    .await,
                1
            );
            let cause = (old_channel.check)().unwrap();
            assert_eq!(cause.0, reason);
            assert_eq!(
                env.registry
                    .sweep_revoked_connections(env.app.trust())
                    .await,
                1
            );
            let new = pair_and_admit_remote(&env, DEVICE, PairedDeviceKind::Client);
            let generation = new.auth_generation();
            let (new_tx, mut new_rx) =
                connect_remote_with_grant(&env, new, ClientKind::RemoteSessionClient).await;
            old_channel.tx.closed().await;
            assert_eq!(
                env.registry
                    .disconnect_device(DEVICE, generation, reason)
                    .await,
                0
            );
            assert_eq!((old_channel.check)(), Some(cause));
            expect_terminal(old_channel, reason).await;
            let calls = &env.harness_probe.prompt_calls;
            let before = calls.load(Ordering::SeqCst);
            let result = env
                .app
                .execute_idempotent_command(
                    &old,
                    "stale",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: sid,
                        text: "test".into(),
                        attachment_blob_ids: vec![],
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await;
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
            assert_eq!(calls.load(Ordering::SeqCst), before);
            assert_eq!(env.registry.active_count().await, 2);
            new_tx
                .send(ClientFrame::Subscribe {
                    subscription_id: "new".into(),
                    target: SubscriptionTarget::Watch {
                        topic: WatchTopic::SessionsSummary,
                    },
                })
                .await
                .unwrap();
            assert!(matches!(
                new_rx.recv().await,
                Some(ServerFrame::WatchUpdate { .. })
            ));
            drop((local, new_tx));
            env.shutdown.cancel();
            env.app.shutdown_sessions().await;
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn rvgb_004_unread_transport_does_not_own_registration() {
    for disconnected in [false, true] {
        timeout(WAIT, async {
            let (env, owner) = setup();
            let listener = env.registry.spawn_invalidation_listener(env.app.trust_arc(), env.shutdown.child_token());
            // 让监听任务先完成广播订阅。
            tokio::task::yield_now().await;
            let (local, mut frames) = connect_local_owner(&env).await;
            let (connection, old) = queued_summary(&env, 1).await;
            let tx = connection.tx.clone();
            let (server, peer) = tokio::io::duplex(1);
            let mut pump = std::pin::pin!(pump_test_channel(server, connection));
            // 轮询到首帧写阻塞，随后保持读端停读或立即断开。
            std::future::poll_fn(|cx| {
                assert!(pump.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            }).await;
            let held = (!disconnected).then_some(peer);
            assert_eq!(env.app.trust().revoke_device(owner.admin_token().unwrap(), DEVICE), Ok(true));
            assert!(!env.app.trust().is_grant_current(&old));
            tx.closed().await;
            assert_eq!(env.registry.active_count().await, 1);
            local.send(ClientFrame::Command {
                request_id: "alive".into(), command: CommandPayload::HostStatus(EmptyCommandParams {}),
            }).await.unwrap();
            assert!(matches!(recv_cmd_outcome(&mut frames, "alive").await, CommandOutcome::Ok {..}));
            timeout(Duration::from_secs(1), pump).await.unwrap();
            drop(held);
            env.shutdown.cancel();
            listener.await.unwrap();
            env.app.shutdown_sessions().await;
            while env.registry.active_count().await != 0 {tokio::task::yield_now().await;}
            eprintln!("disconnected={disconnected} registration_released=true owner_alive=true shutdown=true");
        }).await.unwrap();
    }
}

#[cfg(feature = "test-support")]
#[tokio::test]
async fn rvgb_003_host_deadline_interrupts_full_queue_before_gateway_stop() {
    timeout(WAIT, async {
        let (env, owner) = setup();
        let (connection, old) = queued_summary(&env, 1).await;
        let tx = connection.tx.clone();
        let mut trace = env.registry.observe_frames();
        let (server, peer) = tokio::io::duplex(1);
        let mut pump = std::pin::pin!(pump_test_channel(server, connection));
        std::future::poll_fn(|cx| {
            assert!(pump.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        }).await;
        // 首个摘要已在途，下一条结果占满唯一空位。
        tx.send(ClientFrame::Command {
            request_id: "pending".into(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        }).await.unwrap();
        loop {
            let (_, _, stage, capacity, free) = trace.recv().await.unwrap();
            if stage == "result" {
                assert_eq!((capacity, free), (1,0));
                break;
            }
        }
        env.registry.begin_shutdown();
        env.shutdown.cancel();
        let until = env.registry.shutdown_deadline().unwrap();
        loop {
            let (at, _, stage, _, free) = trace.recv().await.unwrap();
            if stage == "reserve_until" {
                assert_eq!(at, until);
                assert_eq!(free, 0);
                break;
            }
        }
        // 宿主已停监听，模拟先前受理的撤销在停机窗口内提交，网关仍未取消。
        assert!(timeout(Duration::from_millis(150), &mut pump).await.is_err());
        assert_eq!(env.app.trust().revoke_device(owner.admin_token().unwrap(), DEVICE), Ok(true));
        assert!(!env.app.trust().is_grant_current(&old));
        let prompt = timeout(Duration::from_millis(150), tx.closed()).await.is_ok();
        let active = env.registry.active_count().await;
        let limit = until + Duration::from_millis(60);
        let ended = tokio::time::timeout_at(limit.into(), &mut pump).await.is_ok();
        eprintln!("host_shutdown late_revoke prompt={prompt} active={active} bounded={ended} overshoot={:?}",until.elapsed());
        drop(peer);
        env.app.shutdown_sessions().await;
        assert!(prompt && active == 0, "失效未中断停机占位等待");
        assert!(ended, "写端未遵守宿主原始截止点");
    }).await.unwrap();
}
