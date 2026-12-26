//! 直接读取通道，避免客户端丢弃末帧而看不到欢迎及结束的真实先后。
use super::*;
use crate::domain::trust::ConnectionGrant;
use crate::ingress::open_pre_authenticated_channel;
use std::task::Poll;

const DEVICE: &str = "attachment-peer";
const FILE: &str = "blob-exchange-sample";
const WAIT: Duration = Duration::from_secs(8);

fn environment() -> TestEnv {
    build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    )
}

fn local(env: &TestEnv) -> ConnectionGrant {
    env.app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap()
}

fn peer(env: &TestEnv) -> ConnectionGrant {
    env.app
        .trust()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: DEVICE.into(),
                compact_jws: "valid-jws".into(),
            },
        )
        .unwrap()
}

async fn stage(env: &TestEnv, grant: &ConnectionGrant, bytes: &[u8]) {
    env.app
        .stage_ephemeral_blob(
            env.app.lease_owner(grant),
            grant.write_token().unwrap(),
            FILE.to_owned(),
            "image/png".to_owned(),
            bytes.to_vec(),
            i64::MAX / 2,
        )
        .await
        .unwrap();
}

async fn closed(rx: &mut mpsc::Receiver<ServerFrame>) {
    assert!(
        tokio::time::timeout(WAIT, rx.recv())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn ivl_001_unpublished_welcome_releases_only_on_last_connection() {
    for existing in [false, true] {
        for remote in [false, true] {
            let env = environment();
            let (grant, evidence, kind) = if remote {
                let grant = pair_and_admit_remote(&env, DEVICE, PairedDeviceKind::Client);
                (
                    grant,
                    IngressPeerAuth::PreAuthorized(peer(&env)),
                    ClientKind::RemoteSessionClient,
                )
            } else {
                (
                    local(&env),
                    IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
                    ClientKind::LocalWorkbench,
                )
            };
            stage(&env, &grant, b"unpublished").await;
            let surviving = if !existing {
                None
            } else if remote {
                Some(connect_remote_with_grant(&env, peer(&env), kind).await)
            } else {
                Some(connect_local_owner(&env).await)
            };
            let count = Arc::new(AtomicUsize::new(0));
            let observed = Arc::clone(&count);
            env.registry
                .observe_handshake(move |step, _| {
                    if step == "removed" {
                        observed.fetch_add(1, Ordering::AcqRel);
                    }
                })
                .await;
            let (tx, rx) = mpsc::channel(1);
            tx.send(ClientFrame::Hello {
                hello: HelloFrame::current(kind),
                device_assertion: None,
            })
            .await
            .unwrap();
            let (out, discarded) = mpsc::channel(1);
            drop(discarded);
            serve_connection(
                Arc::clone(&env.app),
                Arc::clone(&env.registry),
                evidence,
                rx,
                out,
                env.shutdown.child_token(),
            )
            .await;
            assert_eq!(count.load(Ordering::Acquire), 1);
            assert_eq!(env.registry.active_count().await, usize::from(existing));
            assert_eq!(env.blob_lease.get_blob(FILE).is_some(), existing);
            if let Some((tx, mut rx)) = surviving {
                drop(tx);
                closed(&mut rx).await;
                assert_eq!(count.load(Ordering::Acquire), 2);
            }
            assert!(env.blob_lease.get_blob(FILE).is_none());
            assert_eq!(env.registry.active_count().await, 0);
        }
    }
}

async fn drain_invalidated(
    tx: &mpsc::Sender<ClientFrame>,
    mut rx: mpsc::Receiver<ServerFrame>,
    reason: DisconnectReason,
    welcome: bool,
) {
    if welcome {
        assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
    }
    assert!(
        matches!(rx.recv().await, Some(ServerFrame::Goodbye { reason: observed }) if reason == observed)
    );
    closed(&mut rx).await;
    // 两个通道独立关闭。整组已有 WAIT 上限，出站耗尽不等于入站已同步析构。
    tx.closed().await;
    assert!(matches!(
        tx.try_send(ClientFrame::Command {
            request_id: "after-invalidation".into(),
            command: release_file(),
        }),
        Err(mpsc::error::TrySendError::Closed(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn ivl_001_invalidation_order_is_serialized_with_publication() {
    for repair in [false, true] {
        for shared in [false, true] {
            for gateway in [false, true] {
                for pause in ["registered", "checked"] {
                    tokio::time::timeout(WAIT, invalidate(pause, repair, shared, gateway))
                        .await
                        .unwrap();
                }
            }
        }
    }
}

// 只有测试态登记回调持有屏障。生产路径不在登记锁内等待。
async fn invalidate(pause: &'static str, repair: bool, shared: bool, gateway: bool) {
    let env = environment();
    let grant = pair_and_admit_remote(&env, DEVICE, PairedDeviceKind::Client);
    let stale = peer(&env);
    stage(&env, &stale, b"owner").await;
    let sibling = if shared {
        Some(connect_remote_with_grant(&env, peer(&env), ClientKind::RemoteSessionClient).await)
    } else {
        None
    };
    let (events, mut observed) = mpsc::unbounded_channel();
    let (release, hold) = std::sync::mpsc::sync_channel(1);
    let hold = Mutex::new(hold);
    env.registry
        .observe_handshake(move |step, id| {
            events.send((step, id)).unwrap();
            if step == pause {
                hold.lock().unwrap().recv_timeout(WAIT).unwrap();
            }
        })
        .await;
    let app = Arc::clone(&env.app);
    let registry = Arc::clone(&env.registry);
    let stop = env.shutdown.child_token();
    let channel = tokio::spawn(async move {
        let hello = HelloFrame::current(ClientKind::RemoteSessionClient);
        if gateway {
            open_pre_authenticated_channel(app, registry, grant, &hello, stop, 64)
                .await
                .map(|channel| {
                    (
                        channel.tx,
                        channel.rx,
                        Some((channel.invalidated, channel.check)),
                    )
                })
        } else {
            let (tx, rx) = mpsc::channel(4);
            let (out, frames) = mpsc::channel(4);
            tx.send(ClientFrame::Hello {
                hello,
                device_assertion: None,
            })
            .await
            .unwrap();
            tokio::spawn(serve_connection(
                app,
                registry,
                IngressPeerAuth::PreAuthorized(grant),
                rx,
                out,
                stop,
            ));
            Ok((tx, frames, None))
        }
    });
    let (first, id) = observed.recv().await.unwrap();
    assert_eq!(first, "registered");
    if pause == "checked" {
        assert_eq!(observed.recv().await, Some(("checked", id)));
    }
    let reason = if repair {
        let _new_peer = pair_and_admit_remote(&env, DEVICE, PairedDeviceKind::Client);
        DisconnectReason::RepairingInvalidated
    } else {
        let owner = local(&env);
        assert!(
            env.app
                .trust()
                .revoke_device(owner.admin_token().unwrap(), DEVICE)
                .unwrap()
        );
        DisconnectReason::DeviceRevoked
    };
    // 失效已经生效，但登记尚未退出临界区，扫除操作必须仍在等待。
    let mut sweep = Box::pin(env.registry.sweep_revoked_connections(env.app.trust()));
    std::future::poll_fn(|cx| {
        assert!(sweep.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    release.send(()).unwrap();
    let _ = sweep.await;
    let frames = channel.await.unwrap();
    if gateway && pause == "registered" {
        assert_eq!(frames.err(), Some(ContractErrorCategory::Unauthorized));
    } else {
        let (tx, mut rx, signal) = frames.unwrap();
        if let Some((invalidated, check)) = signal {
            assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));
            invalidated.cancelled().await;
            assert_eq!(check().map(|v| v.0), Some(reason));
            closed(&mut rx).await;
            tx.closed().await;
            assert!(matches!(
                tx.try_send(ClientFrame::Command {
                    request_id: "after-invalidation".into(),
                    command: release_file(),
                }),
                Err(mpsc::error::TrySendError::Closed(_))
            ));
        } else {
            drain_invalidated(&tx, rx, reason, pause == "checked").await;
        }
    }
    if let Some((tx, rx)) = sibling {
        drain_invalidated(&tx, rx, reason, false).await;
    }
    let mut removed = Vec::new();
    while let Ok((step, identifier)) = observed.try_recv() {
        assert_eq!(step, "removed");
        removed.push(identifier);
    }
    assert_eq!(removed.len(), 1 + usize::from(shared));
    assert_eq!(removed.iter().filter(|v| **v == id).count(), 1);
    assert_eq!(env.registry.active_count().await, 0);
    assert!(env.blob_lease.get_blob(FILE).is_none());
    let rejected = env
        .app
        .execute_idempotent_command(&stale, "after", release_file())
        .await;
    assert!(matches!(
        rejected,
        CommandOutcome::Err {
            category: ContractErrorCategory::Unauthorized,
            ..
        }
    ));
}

fn release_file() -> CommandPayload {
    CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
        blob_id: FILE.into(),
    })
}

#[tokio::test]
async fn ivl_003_memory_rechecks_at_write_and_refuses_unscoped_access() {
    for new_first in [true, false] {
        let env = environment();
        let (tx, mut rx) = connect_local_owner(&env).await;
        let grant = local(&env);
        let old = env.app.lease_owner(&grant);
        let write = grant.write_token().unwrap();
        let pending = env.app.stage_ephemeral_blob(
            old,
            write,
            FILE.to_owned(),
            "image/png".to_owned(),
            b"first".to_vec(),
            i64::MAX / 2,
        );
        drop(tx);
        closed(&mut rx).await;
        let (tx, mut rx) = connect_local_owner(&env).await;
        if new_first {
            stage(&env, &grant, b"next").await;
        }
        assert_eq!(
            pending.await.err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        if !new_first {
            assert!(env.blob_lease.get_blob(FILE).is_none());
            stage(&env, &grant, b"next").await;
        }
        let new = env.blob_lease.get_blob(FILE).unwrap();
        assert_eq!(new.byte_len, 4);
        assert_eq!(
            env.blob_lease
                .release_owner_leases(grant.client_id())
                .unwrap(),
            0
        );
        assert_eq!(
            env.blob_lease.release_ephemeral(FILE, grant.client_id()),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            env.blob_lease
                .claim_for_session(&[FILE.into()], "test", grant.client_id(), 1)
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert!(
            env.blob_lease.get_blob(FILE).unwrap() == new,
            "新租约被改变"
        );
        drop(tx);
        closed(&mut rx).await;
        assert!(env.blob_lease.get_blob(FILE).is_none());
    }
}

#[tokio::test]
async fn ivl_004_tasks_awaiting_first_poll_must_keep_their_origin() {
    let env = environment();
    let (tx, mut rx) = connect_local_owner(&env).await;
    let grant = local(&env);
    let sid = create_session_via_client(&tx, &mut rx, "target").await;
    stage(&env, &grant, b"first").await;
    let old = env.app.lease_owner(&grant);
    let prompt = CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid,
        text: "test".to_owned(),
        attachment_blob_ids: vec![FILE.into()],
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    });
    let release = env
        .app
        .execute_in_group(old.clone(), &grant, "release", release_file());
    let claim = env
        .app
        .execute_in_group(old, &grant, "claim", prompt.clone());
    drop(tx);
    closed(&mut rx).await;
    assert!(env.blob_lease.get_blob(FILE).is_none());
    let (tx, mut rx) = connect_local_owner(&env).await;
    stage(&env, &grant, b"next").await;
    for outcome in [release.await, claim.await] {
        assert!(matches!(
            outcome,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert!(env.blob_lease.get_blob(FILE).unwrap().is_ephemeral);
        assert_eq!(env.harness_probe.prompt_calls.load(Ordering::Acquire), 0);
    }
    tx.send(ClientFrame::Command {
        request_id: "new".to_owned(),
        command: prompt,
    })
    .await
    .unwrap();
    assert!(matches!(
        recv_cmd_outcome(&mut rx, "new").await,
        CommandOutcome::Ok { .. }
    ));
    drop(tx);
    closed(&mut rx).await;
    assert!(!env.blob_lease.get_blob(FILE).unwrap().is_ephemeral);
    assert_eq!(env.harness_probe.prompt_calls.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn ivl_004_queued_steer_and_external_awaiting_first_poll_keep_origin() {
    use auriga_protocol::{ExternalSessionPromptParams, SessionSteerParams};
    use std::collections::VecDeque;

    // 覆盖 IVL-004 首次轮询前未执行三路（排队输入 / 追加 / 外部接管）跨重连绝不误认领、不重发。
    let release_notify = Arc::new(Notify::new());
    let release_queue = Arc::new(Mutex::new(VecDeque::from([Arc::clone(&release_notify)])));
    let env = build_env(
        InteractiveScript::BlockUntilSignal { release_queue },
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let (tx, mut rx) = connect_local_owner(&env).await;
    let grant = local(&env);
    let sid = create_session_via_client(&tx, &mut rx, "target-3way").await;

    // 占住一个活跃回合（阻塞在 BlockUntilSignal）以便构造排队与追加。
    tx.send(ClientFrame::Command {
        request_id: "busy-turn".to_owned(),
        command: CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "hold-active".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    })
    .await
    .unwrap();
    assert!(matches!(
        recv_cmd_outcome(&mut rx, "busy-turn").await,
        CommandOutcome::Ok { .. }
    ));
    let baseline_prompts = env.harness_probe.prompt_calls.load(Ordering::Acquire);

    stage(&env, &grant, b"old-3way").await;
    let old = env.app.lease_owner(&grant);

    let queued_fut = env.app.execute_in_group(
        old.clone(),
        &grant,
        "old-queued",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-text".to_owned(),
            attachment_blob_ids: vec![FILE.into()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    );
    let steer_fut = env.app.execute_in_group(
        old.clone(),
        &grant,
        "old-steer",
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: sid.clone(),
            text: "steer-text".to_owned(),
            attachment_blob_ids: vec![FILE.into()],
        }),
    );
    let external_fut = env.app.execute_in_group(
        old,
        &grant,
        "old-external",
        CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
            workspace_path: "/tmp/ws-target-3way".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: "nat-ivl004-ext".to_owned(),
            title: None,
            text: Some("ext-text".to_owned()),
            attachment_blob_ids: vec![FILE.into()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    );

    // 断开旧连接触发旧组租约回收，随后重新建连并在新组暂存同名附件。
    drop(tx);
    closed(&mut rx).await;
    assert!(env.blob_lease.get_blob(FILE).is_none());

    let (tx2, mut rx2) = connect_local_owner(&env).await;
    stage(&env, &grant, b"new-3way").await;

    for outcome in [queued_fut.await, steer_fut.await, external_fut.await] {
        assert!(
            matches!(outcome, CommandOutcome::Err { .. }),
            "旧组三路首次轮询前暂停任务跨重连必须被拒绝：{outcome:?}"
        );
        let current = env
            .blob_lease
            .get_blob(FILE)
            .expect("新连接同名租约不得被旧任务删除");
        assert!(
            current.is_ephemeral && current.byte_len == 8,
            "新连接同名租约必须保持临时态且内容完整"
        );
    }
    assert_eq!(
        env.harness_probe.prompt_calls.load(Ordering::Acquire),
        baseline_prompts,
        "旧组三路任务绝不可重发至驱动"
    );
    release_notify.notify_waiters();
    drop(tx2);
    closed(&mut rx2).await;
}
