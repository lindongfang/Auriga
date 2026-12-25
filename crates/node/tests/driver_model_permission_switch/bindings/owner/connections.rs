//! IVL-001/002。通过出站通道确认退出，用独立的执行队列选择旧清理的放行顺序。
use super::*;

fn paired(host: &HeadlessHost) -> ConnectionGrant {
    host.trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "shared-images".into(),
                compact_jws: "valid-test-jws".into(),
            },
        )
        .unwrap()
}

async fn registered(host: &HeadlessHost, owner: &str, expected: usize) {
    assert_eq!(
        host.connection_registry()
            .active_client_connection_count(owner)
            .await,
        expected
    );
}

#[tokio::test]
async fn ivl_001_shared_attachments_survive_either_peer_leaving_first() {
    for preauthorized in [false, true] {
        for uploader_first in [false, true] {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            let sid = rig.first().await;
            let store = store_of(&rig, &sid);
            let grant = if preauthorized {
                disconnect(rig.client).await;
                let device = crate::support::admit_remote_client_grant(&rig.host, "shared-images");
                rig.client = remote(&rig.host, device).await;
                paired(&rig.host)
            } else {
                local(&rig.host)
            };
            let owner = grant.client_id();
            registered(&rig.host, owner, 1).await;
            let mut trace = Trace::new(&rig.host);
            let claimed = upload(&rig.host, &grant, "blob-shared-prompt", 1).await;
            let released = upload(&rig.host, &grant, "blob-shared-release", 2).await;
            let unclaimed = upload(&rig.host, &grant, "blob-shared-spare", 3).await;
            let spare = temporary(&store, &unclaimed, owner);
            let mut peer = if preauthorized {
                remote(&rig.host, paired(&rig.host)).await
            } else {
                InProcessProtocolClient::connect_local_owner(&rig.host).await
            };
            registered(&rig.host, owner, 2).await;
            rig.subscribe(&sid).await;
            for _ in 0..2 {
                assert!(peer.blob_lease_release(&released).await.unwrap().accepted);
                removed(&store, &released);
            }
            let ids = std::slice::from_ref(&claimed);
            peer.send_command(Route::Idle.input(&sid, ids))
                .await
                .unwrap();
            delivered(&mut rig, &sid, Route::Idle, ids).await;
            let formal = persistent(&store, &claimed, &sid, 1);
            assert_eq!(formal.owner, owner);
            assert_eq!(
                rig.client
                    .blob_lease_release(&claimed)
                    .await
                    .err()
                    .map(|e| e.0),
                Some(INVALID)
            );

            let (first, mut last) = if uploader_first {
                (rig.client, peer)
            } else {
                (peer, rig.client)
            };
            disconnect(first).await;
            registered(&rig.host, owner, 1).await;
            cleanup_count(&mut trace, 0, 0);
            assert_eq!(temporary(&store, &unclaimed, owner), spare);
            check_bytes(&store, &unclaimed, 3);
            assert_eq!(last.read_summary(&sid).await.queued_inputs, 0);
            disconnect(last).await;
            registered(&rig.host, owner, 0).await;
            cleanup_count(&mut trace, 1, 1);
            removed(&store, &unclaimed);
            assert_eq!(persistent(&store, &claimed, &sid, 1), formal);
            rig.host.shutdown().await;
            eprintln!(
                "IVL-001 preauthorized={preauthorized} uploader_first={uploader_first} owners=1,2,1,0 cleanup=1 delivered=1"
            );
        }
    }
}

// 清理已经派发到该运行时的阻塞池，但尚未进入展示库。返回的闭包只放行本次退出。
fn pause_cleanup<'a>(
    runtime: &'a Runtime,
    client: InProcessProtocolClient,
    trace: &mut Trace,
) -> impl FnOnce() + use<'a> {
    let (release, blocker) = hold_pool(runtime);
    let mut rx = client.finish_sending();
    runtime.block_on(trace.through(|e| e.2 == "cleanup"));
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    move || {
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        release.send(()).unwrap();
        runtime.block_on(async {
            blocker.await.unwrap();
            assert_eq!(tokio::time::timeout(WAIT, rx.recv()).await.unwrap(), None);
        });
    }
}

#[test]
fn ivl_002_two_disconnects_clean_in_reverse_and_preserve_reused_id() {
    let main = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let a = isolated_runtime();
    let b = isolated_runtime();
    let mut rig = main.block_on(Rig::with_scope(true, false, Some(Scope::Turn)));
    let sid = main.block_on(rig.first());
    let sibling = main.block_on(rig.create(Patch::default()));
    let store = store_of(&rig, &sid);
    let mut trace = Trace::new(&rig.host);
    let grant = local(&rig.host);
    let stage = |id: &str, marker| main.block_on(upload(&rig.host, &grant, id, marker));
    let kept = stage("blob-reserved-sibling", 1);
    rig.host
        .claim_for_grant_for_test(&grant, std::slice::from_ref(&kept), &sibling, clock_ms())
        .unwrap();
    let formal = persistent(&store, &kept, &sibling, 1);
    let first = stage("blob-previous-first", 2);
    let reused = stage("blob-previous-reused", 3);
    assert!(
        main.block_on(rig.client.blob_lease_release(&reused))
            .unwrap()
            .accepted
    );
    removed(&store, &reused);
    let last_a = a.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
    main.block_on(disconnect(rig.client));
    main.block_on(registered(&rig.host, OWNER, 1));
    cleanup_count(&mut trace, 0, 0);
    let finish_a = pause_cleanup(&a, last_a, &mut trace);
    main.block_on(registered(&rig.host, OWNER, 0));
    cleanup_count(&mut trace, 1, 0);

    let last_b = b.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
    main.block_on(registered(&rig.host, OWNER, 1));
    let second = stage("blob-previous-second", 4);
    let finish_b = pause_cleanup(&b, last_b, &mut trace);
    main.block_on(registered(&rig.host, OWNER, 0));
    cleanup_count(&mut trace, 2, 0);
    let device = crate::support::admit_remote_client_grant(&rig.host, "overlap");
    let other = main.block_on(upload(&rig.host, &device, "blob-device-overlap", 5));
    let subject = device.client_id().to_owned();
    let mut peer = main.block_on(remote(&rig.host, device));
    main.block_on(registered(&rig.host, &subject, 1));
    rig.client = main.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
    main.block_on(registered(&rig.host, OWNER, 1));
    let spare = stage("blob-current-spare", 6);
    assert_eq!(stage(&reused, 7), reused);

    // 新组的合法项与待回收的同主体旧项、异主体项均不可混合转正。
    main.block_on(async {
        for invalid in [&first, &second, &other] {
            assert_eq!(
                rig.client
                    .blob_lease_release(invalid)
                    .await
                    .err()
                    .map(|e| e.0),
                Some(INVALID)
            );
            let batch = [reused.clone(), invalid.clone()];
            rejected(&mut rig.client, Route::Idle.input(&sid, &batch), INVALID).await;
        }
        assert_eq!(
            peer.blob_lease_release(&reused).await.err().map(|e| e.0),
            Some(INVALID)
        );
        rejected(
            &mut peer,
            Route::Idle.input(&sid, &[other.clone(), reused.clone()]),
            INVALID,
        )
        .await;
        assert!(rig.history(&sid).await.is_empty());
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
        assert!(rig.sample.calls().binding.inputs.is_empty());
    });
    let unaffected = || {
        for (id, owner, mark) in [
            (&other, subject.as_str(), 5),
            (&spare, OWNER, 6),
            (&reused, OWNER, 7),
        ] {
            temporary(&store, id, owner);
            check_bytes(&store, id, mark);
        }
        assert_eq!(persistent(&store, &kept, &sibling, 1), formal);
    };
    temporary(&store, &first, OWNER);
    temporary(&store, &second, OWNER);
    check_bytes(&store, &first, 2);
    check_bytes(&store, &second, 4);
    unaffected();
    finish_b();
    cleanup_count(&mut trace, 2, 1);
    store.flush_pending_keep_dirty(&sid).unwrap();
    removed(&store, &second);
    temporary(&store, &first, OWNER);
    check_bytes(&store, &first, 2);
    unaffected();
    finish_a();
    cleanup_count(&mut trace, 2, 2);
    store.flush_pending_keep_dirty(&sid).unwrap();
    removed(&store, &first);
    removed(&store, &second);
    unaffected();

    main.block_on(async {
        let mut claims = rig.host.blob_lease_adapter().observe_submission().unwrap();
        rig.subscribe(&sid).await;
        let ids = std::slice::from_ref(&reused);
        rig.client
            .send_command(Route::Idle.input(&sid, ids))
            .await
            .unwrap();
        delivered(&mut rig, &sid, Route::Idle, ids).await;
        assert_eq!(claims.try_recv().unwrap().decision(), Some(true));
        assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
        temporary(&store, &spare, OWNER);
        disconnect(rig.client).await;
        cleanup_count(&mut trace, 3, 3);
        removed(&store, &spare);
        temporary(&store, &other, &subject);
        check_bytes(&store, &other, 5);
        disconnect(peer).await;
        cleanup_count(&mut trace, 4, 4);
        removed(&store, &other);
        assert_eq!(persistent(&store, &kept, &sibling, 1), formal);
        persistent(&store, &reused, &sid, 7);
        rig.host.shutdown().await;
    });
    eprintln!("IVL-002 cleanup=2,1,3 isolated=true reused=true claimed=1 delivered=1");
}

// 从真实节点关闭前的合法先传开始，而非手工构造数据库行或伪造组标记。
#[test]
fn ivl_005_first_connection_inherits_unmarked_rows_without_uploading() {
    for reverse in [false, true] {
        reopened(reverse);
    }
}

fn reopened(reverse: bool) {
    const ROOT: &str = "reopened-root";
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let first = isolated_runtime();
    let second = isolated_runtime();
    let tmp = TempTestDir::new("reopened");
    let start =
        || HeadlessHost::start(build_host_config(&tmp, HarnessRegistryConfig::new())).unwrap();
    let (old, formal, other) = runtime.block_on(async {
        let host = start();
        let grant = local(&host);
        registered(&host, OWNER, 0).await;
        let old = upload(&host, &grant, "blob-reopen-legacy", 1).await;
        let formal = upload(&host, &grant, "blob-reopen-formal", 2).await;
        host.claim_for_grant_for_test(&grant, std::slice::from_ref(&formal), ROOT, clock_ms())
            .unwrap();
        let store = host.transcript_store().unwrap();
        store
            .stage_ephemeral_blob(OTHER, "device:other", "image/png", &image(3), i64::MAX / 2)
            .unwrap();
        let other = temporary(store, OTHER, "device:other");
        Arc::new(host).shutdown_with_timeout(WAIT).await.unwrap();
        (old, formal, other)
    });
    let host = runtime.block_on(async { start() });
    let grant = local(&host);
    let store = host.transcript_store().unwrap();
    let original = temporary(store, &old, OWNER);
    check_bytes(store, &old, 1);
    let permanent = persistent(store, &formal, ROOT, 2);
    let mut trace = Trace::new(&host);
    let first_connection = first.block_on(InProcessProtocolClient::connect_local_owner(&host));
    let release_old = pause_cleanup(&first, first_connection, &mut trace);
    runtime.block_on(registered(&host, OWNER, 0));
    let mut b = second.block_on(InProcessProtocolClient::connect_local_owner(&host));
    let b_id = runtime.block_on(upload(&host, &grant, "blob-reopen-second", 4));
    let reject_old = |client: &mut InProcessProtocolClient, worker: &Runtime| {
        assert_eq!(
            host.claim_for_grant_for_test(&grant, std::slice::from_ref(&old), ROOT, clock_ms())
                .err(),
            Some(INVALID)
        );
        assert_eq!(
            worker
                .block_on(client.blob_lease_release(&old))
                .err()
                .map(|e| e.0),
            Some(INVALID)
        );
        assert_eq!(temporary(store, &old, OWNER), original);
        check_bytes(store, &old, 1);
    };
    reject_old(&mut b, &second);
    let (current, id) = if reverse {
        let release_second = pause_cleanup(&second, b, &mut trace);
        let mut c = runtime.block_on(InProcessProtocolClient::connect_local_owner(&host));
        let c_id = runtime.block_on(upload(&host, &grant, "blob-reopen-third", 5));
        release_second();
        removed(store, &b_id);
        reject_old(&mut c, &runtime);
        (c, c_id)
    } else {
        (b, b_id)
    };
    release_old();
    removed(store, &old);
    let marker = if reverse { 5 } else { 4 };
    temporary(store, &id, OWNER);
    check_bytes(store, &id, marker);
    host.claim_for_grant_for_test(&grant, std::slice::from_ref(&id), ROOT, clock_ms())
        .unwrap();
    let spare = runtime.block_on(upload(&host, &grant, "blob-reopen-spare", 6));
    if reverse {
        runtime.block_on(disconnect(current));
    } else {
        second.block_on(disconnect(current));
    }
    removed(store, &spare);
    persistent(store, &id, ROOT, marker);
    assert_eq!(persistent(store, &formal, ROOT, 2), permanent);
    assert_eq!(temporary(store, OTHER, "device:other"), other);
    check_bytes(store, OTHER, 3);
    let groups = if reverse { 3 } else { 2 };
    cleanup_count(&mut trace, groups, groups);
    runtime
        .block_on(Arc::new(host).shutdown_with_timeout(WAIT))
        .unwrap();
    eprintln!("IVL-005 reverse={reverse} first_uploads=0 old_removed=true formal=2 other=1");
}
