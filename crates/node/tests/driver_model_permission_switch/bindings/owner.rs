//! 普通连接只关闭发送端。用两个运行时独立控制旧连接的清理交接和新连接的准入。
use super::*;
use crate::local_pump::Trace;
use tokio::runtime::Builder;
use tokio::sync::mpsc::error::TryRecvError;

const OWNER: &str = "local:owner";
const OTHER: &str = "blob-other-subject";

fn temporary(store: &TranscriptStore, id: &str, owner: &str) -> Snapshot {
    let row = snapshot(store, id).unwrap();
    assert!(row.file && row.temporary && row.root.is_none());
    assert_eq!(row.references, 0);
    assert_eq!(row.expires, Some(i64::MAX / 2));
    assert_eq!(row.owner, owner);
    row
}

fn cleanup_count(trace: &mut Trace, started: usize, returned: usize) {
    trace.drain();
    let count = |key: &str| trace.events.iter().filter(|e| e.2 == key).count();
    assert_eq!(count("cleanup"), started);
    assert_eq!(count("cleaned"), returned);
    assert_eq!(count("shutdown"), 0);
    assert!(
        trace
            .events
            .iter()
            .filter(|e| matches!(e.2, "cleanup" | "cleaned"))
            .all(|e| e.4 == 0)
    );
}

#[test]
fn hintg_008_owner_eof_precedes_reconnect_after_cleanup() {
    observe_owner_disconnect(false);
}

#[test]
fn dreg_005_reconnecting_before_cleanup_returns_is_separate() {
    observe_owner_disconnect(true);
}

fn observe_owner_disconnect(overlap: bool) {
    let main = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    // 只有最后一条旧连接在这里运行。阻塞工作与异步续体可分两步放行。
    let old = Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let mut rig = main.block_on(Rig::with_scope(true, false, Some(Scope::Turn)));
    let sid = main.block_on(rig.first());
    let store = store_of(&rig, &sid);
    let mut trace = Trace::new(&rig.host);
    let owners = &Arc::clone(rig.host.connection_registry());
    let kept = main.block_on(rig.stage("kept"));
    store
        .claim_for_session(std::slice::from_ref(&kept), &sid, OWNER, clock_ms())
        .unwrap();
    let formal = snapshot(&store, &kept).unwrap();
    assert!(!formal.temporary && formal.file && formal.references == 1);
    let orphan = main.block_on(rig.stage("orphan"));
    let initial = temporary(&store, &orphan, OWNER);
    store
        .stage_ephemeral_blob(OTHER, "device:other", "image/png", b"fixture", i64::MAX / 2)
        .unwrap();
    let other = temporary(&store, OTHER, "device:other");

    let last = old.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
    let wait_count = |n| async move {
        tokio::time::timeout(WAIT, async {
            while owners.active_client_connection_count(OWNER).await != n {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    };
    old.block_on(wait_count(2));
    let mut first = rig.client.finish_sending();
    main.block_on(async {
        assert_eq!(
            tokio::time::timeout(WAIT, first.recv()).await.unwrap(),
            None
        );
        wait_count(1).await;
    });
    cleanup_count(&mut trace, 0, 0);
    assert_eq!(temporary(&store, &orphan, OWNER), initial);

    let (release, held) = mpsc::sync_channel(1);
    let (ready, entered) = mpsc::sync_channel(1);
    let blocker = old.spawn_blocking(move || {
        ready.send(()).unwrap();
        held.recv_timeout(WAIT).unwrap();
    });
    entered.recv_timeout(WAIT).unwrap();
    let mut rx = last.finish_sending();
    old.block_on(wait_count(0));
    cleanup_count(&mut trace, 1, 0);
    let early = match rx.try_recv() {
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => true,
        Ok(_) => panic!("旧连接还存在未读帧"),
    };
    assert_eq!(temporary(&store, &orphan, OWNER), initial);
    // 不再驱动 old，直到上一笔阻塞任务已完成。此时写线程已执行真实清理，
    // 而 release_owner_leases 的异步调用还没有返回给原连接。
    let finish = |trace: &mut Trace| {
        let (done, drained) = mpsc::sync_channel(1);
        let sentinel = old.spawn_blocking(move || done.send(()).unwrap());
        release.send(()).unwrap();
        drained.recv_timeout(WAIT).unwrap();
        store.flush_pending_keep_dirty(&sid).unwrap();
        assert!(snapshot(&store, &orphan).is_none());
        assert!(
            !auriga_transcript_store::blob_file_path(store.blobs_dir(), &orphan)
                .unwrap()
                .exists()
        );
        cleanup_count(trace, 1, 0);
        let before_return = rx.try_recv();
        old.block_on(async {
            blocker.await.unwrap();
            sentinel.await.unwrap();
            trace.through(|e| e.2 == "cleaned").await;
            assert_eq!(tokio::time::timeout(WAIT, rx.recv()).await.unwrap(), None);
        });
        cleanup_count(trace, 1, 1);
        before_return
    };
    let fresh;
    let before_return;
    if early || overlap {
        // 普通路径等通道结束。重叠组在旧清理仍排队、通道尚未结束时登记同一主体。
        rig.client = main.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
        fresh = main.block_on(rig.stage("reconnect"));
        temporary(&store, &fresh, OWNER);
        before_return = finish(&mut trace);
    } else {
        before_return = finish(&mut trace);
        rig.client = main.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
        fresh = main.block_on(rig.stage("reconnect"));
    }
    main.block_on(wait_count(1));
    assert_eq!(snapshot(&store, &kept).as_ref(), Some(&formal));
    assert_eq!(temporary(&store, OTHER, "device:other"), other);
    let survived = snapshot(&store, &fresh).is_some();
    if overlap {
        assert!(!early && matches!(before_return, Err(TryRecvError::Empty)));
        let file_exists = auriga_transcript_store::blob_file_path(store.blobs_dir(), &fresh)
            .unwrap()
            .exists();
        assert_eq!(file_exists, survived);
        if survived {
            temporary(&store, &fresh, OWNER);
        }
        eprintln!(
            "DREG-005 overlap registered=1 before_previous_eof=true staged_before_cleanup=true survived={survived} file={file_exists}"
        );
        let mut rx = rig.client.finish_sending();
        main.block_on(async {
            tokio::time::timeout(WAIT, async { while rx.recv().await.is_some() {} })
                .await
                .unwrap();
            wait_count(0).await;
            cleanup_count(&mut trace, 2, 2);
            assert!(snapshot(&store, &fresh).is_none());
            Arc::new(rig.host)
                .shutdown_with_timeout(WAIT)
                .await
                .unwrap();
        });
        return;
    }
    eprintln!(
        "HINTG-008 owners=2,1,0,1 cleanup=0,1 before_queue_eof={early} before_return_pending={} orphan_removed=true kept=true other=true fresh_on_disk_before_cleanup={early} survived={survived}",
        matches!(before_return, Err(TryRecvError::Empty))
    );
    assert!(survived && !early && matches!(before_return, Err(TryRecvError::Empty)));
    temporary(&store, &fresh, OWNER);
    main.block_on(async {
        rig.subscribe(&sid).await;
        let files = std::slice::from_ref(&fresh);
        rig.client
            .send_command(Route::Idle.input(&sid, files))
            .await
            .unwrap();
        delivered(&mut rig, &sid, Route::Idle, files).await;
    });
    let mut end = rig.client.finish_sending();
    main.block_on(async {
        tokio::time::timeout(WAIT, async { while end.recv().await.is_some() {} })
            .await
            .unwrap();
        wait_count(0).await;
        cleanup_count(&mut trace, 2, 2);
        Arc::new(rig.host)
            .shutdown_with_timeout(WAIT)
            .await
            .unwrap();
    });
    let reopened = TranscriptStore::open(
        store.db_path(),
        store.blobs_dir(),
        TranscriptStoreConfig::default(),
    )
    .unwrap();
    assert_eq!(snapshot(&reopened, &kept).as_ref(), Some(&formal));
    let row = snapshot(&reopened, &fresh).unwrap();
    assert!(row.file && !row.temporary && row.references == 1);
    assert_eq!(row.root.as_deref(), Some(sid.as_str()));
    assert_eq!(temporary(&reopened, OTHER, "device:other"), other);
    assert!(snapshot(&reopened, &orphan).is_none());
    reopened.shutdown().unwrap();
    eprintln!(
        "HINTG-008 reconnect prompt=1 payload_checked=true reopened_refs=2 files=2 other_temporary=1"
    );
}
