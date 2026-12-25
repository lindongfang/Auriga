//! 普通连接只关闭发送端。用两个运行时独立控制旧连接的清理交接和新连接的准入。
use super::*;
use crate::local_pump::Trace;
use auriga_node::test_support::ConnectionGrant;
use auriga_transcript_store::blob_file_path;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc::error::TryRecvError;

#[path = "owner/connections.rs"]
mod connections;
#[path = "owner/pending.rs"]
mod pending;
#[path = "owner/replay.rs"]
mod replay;

const OWNER: &str = "local:owner";
const OTHER: &str = "blob-other-subject";

fn local(host: &HeadlessHost) -> ConnectionGrant {
    host.trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap()
}

async fn remote(host: &HeadlessHost, grant: ConnectionGrant) -> InProcessProtocolClient {
    InProcessProtocolClient::connect_pre_authorized(
        host,
        grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await
}

async fn disconnect(client: InProcessProtocolClient) {
    let mut rx = client.finish_sending();
    tokio::time::timeout(WAIT, async { while rx.recv().await.is_some() {} })
        .await
        .unwrap();
}

fn image(marker: u8) -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsample".to_vec();
    data.push(marker);
    data
}

async fn upload(host: &HeadlessHost, grant: &ConnectionGrant, id: &str, marker: u8) -> String {
    host.stage_ephemeral_blob_for_grant(
        grant,
        id.to_owned(),
        "image/png".into(),
        image(marker),
        i64::MAX / 2,
    )
    .await
    .unwrap();
    let store = host.transcript_store().unwrap();
    temporary(store, id, grant.client_id());
    check_bytes(store, id, marker);
    id.to_owned()
}

fn check_bytes(store: &TranscriptStore, id: &str, marker: u8) {
    let path = blob_file_path(store.blobs_dir(), id).unwrap();
    assert!(
        std::fs::read(path).unwrap() == image(marker),
        "受控样本字节改变"
    );
}

fn removed(store: &TranscriptStore, id: &str) {
    assert!(snapshot(store, id).is_none());
    assert!(!blob_file_path(store.blobs_dir(), id).unwrap().exists());
}

fn persistent(store: &TranscriptStore, id: &str, sid: &str, marker: u8) -> Snapshot {
    let row = snapshot(store, id).unwrap();
    assert!(row.file && !row.temporary && row.references == 1);
    assert!(row.expires.is_none());
    assert_eq!(row.root.as_deref(), Some(sid));
    check_bytes(store, id, marker);
    row
}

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

fn isolated_runtime() -> Runtime {
    Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

// 暂时占住旧连接唯一的阻塞线程。异步任务仍能完成注销并发出清理请求。
fn hold_pool(runtime: &Runtime) -> (mpsc::SyncSender<()>, tokio::task::JoinHandle<()>) {
    let (release, held) = mpsc::sync_channel(1);
    let (ready, entered) = mpsc::sync_channel(1);
    let blocker = runtime.spawn_blocking(move || {
        ready.send(()).unwrap();
        held.recv_timeout(WAIT).unwrap();
    });
    entered.recv_timeout(WAIT).unwrap();
    (release, blocker)
}

#[test]
fn hintg_008_owner_eof_precedes_reconnect_after_cleanup() {
    observe_owner_disconnect(Reconnect::AfterEof);
}

#[test]
fn dreg_005_reconnecting_before_cleanup_returns_is_separate() {
    observe_owner_disconnect(Reconnect::BeforeCleanup);
}

#[test]
fn ivl_002_cleanup_commits_before_upload_but_previous_eof_is_still_pending() {
    observe_owner_disconnect(Reconnect::AfterCommit);
}

const FRESH: &str = "blob-binding-test-reconnect";

#[test]
fn ivw_018_both_calls_pending_on_one_writer_in_both_orders() {
    for first in [true, false] {
        observe_owner_disconnect(Reconnect::BothPending {
            cleanup_first: first,
        });
    }
}

fn overlap_on_writer(
    main: &Runtime,
    host: &HeadlessHost,
    store: &TranscriptStore,
    grant: &ConnectionGrant,
    release: &mpsc::SyncSender<()>,
    cleanup_first: bool,
) -> (InProcessProtocolClient, String) {
    let cleanup = store.pause_next_lease_write(true);
    let stage = store.pause_next_lease_write(false);
    let (first, second) = if cleanup_first {
        (&cleanup, &stage)
    } else {
        (&stage, &cleanup)
    };
    let client = main.block_on(InProcessProtocolClient::connect_local_owner(host));
    let id = std::thread::scope(|threads| {
        if cleanup_first {
            release.send(()).unwrap();
            first.queued.recv_timeout(WAIT).unwrap();
            first.entered.recv_timeout(WAIT).unwrap();
        }
        let new = threads.spawn(|| main.block_on(upload(host, grant, FRESH, 4)));
        if !cleanup_first {
            first.queued.recv_timeout(WAIT).unwrap();
            first.entered.recv_timeout(WAIT).unwrap();
            release.send(()).unwrap();
        }
        second.queued.recv_timeout(WAIT).unwrap();
        assert!(matches!(
            second.entered.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert!(!new.is_finished());
        assert_eq!(main.block_on(host.connection_registry().active_count()), 2);
        eprintln!(
            "IVW-018 cleanup_first={cleanup_first} first=writing second=queued pending=2 active=2"
        );
        first.resume.send(()).unwrap();
        second.entered.recv_timeout(WAIT).unwrap();
        second.resume.send(()).unwrap();
        new.join().unwrap()
    });
    (client, id)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reconnect {
    BothPending { cleanup_first: bool },
    BeforeCleanup,
    AfterCommit,
    AfterEof,
}

fn observe_owner_disconnect(point: Reconnect) {
    let overlap = point == Reconnect::BeforeCleanup;
    let main = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    // 只有最后一条旧连接在这里运行。阻塞工作与异步续体可分两步放行。
    let old = isolated_runtime();
    let mut rig = main.block_on(Rig::with_scope(true, false, Some(Scope::Turn)));
    let sid = main.block_on(rig.first());
    let sibling = main.block_on(rig.create(Patch::default()));
    assert_ne!(sibling, sid);
    let store = store_of(&rig, &sid);
    let mut trace = Trace::new(&rig.host);
    let owners = &Arc::clone(rig.host.connection_registry());
    let grant = local(&rig.host);
    let kept = main.block_on(upload(&rig.host, &grant, "blob-binding-test-kept", 1));
    rig.host
        .claim_for_grant_for_test(&grant, std::slice::from_ref(&kept), &sibling, clock_ms())
        .unwrap();
    let formal = persistent(&store, &kept, &sibling, 1);
    let orphan = main.block_on(upload(&rig.host, &grant, "blob-binding-test-orphan", 2));
    let initial = temporary(&store, &orphan, OWNER);
    store
        .stage_ephemeral_blob(OTHER, "device:other", "image/png", b"fixture", i64::MAX / 2)
        .unwrap();
    let other = temporary(&store, OTHER, "device:other");
    let device = crate::support::admit_remote_client_grant(&rig.host, "online");
    let online = main.block_on(upload(&rig.host, &device, "blob-online-device", 3));
    let subject = device.client_id().to_owned();
    let remote = main.block_on(remote(&rig.host, device));
    let active = temporary(&store, &online, &subject);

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

    // 旧连接另有一份已核权、拥有完整正文但尚未进入单写线程的暂存。
    let late = isolated_runtime();
    let (resume_upload, waiting_upload) = hold_pool(&late);
    let mut late_request = Box::pin(rig.host.stage_ephemeral_blob_for_grant(
        &grant,
        FRESH.to_owned(),
        "image/png".into(),
        image(9),
        i64::MAX / 2,
    ));
    late.block_on(std::future::poll_fn(|cx| {
        assert!(late_request.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    }));
    let (release, blocker) = hold_pool(&old);
    let mut rx = last.finish_sending();
    old.block_on(wait_count(0));
    cleanup_count(&mut trace, 1, 0);
    let early = match rx.try_recv() {
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => true,
        Ok(_) => panic!("旧连接还存在未读帧"),
    };
    assert_eq!(temporary(&store, &orphan, OWNER), initial);
    let reconnect = || {
        let client = main.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
        let id = main.block_on(upload(&rig.host, &grant, FRESH, 4));
        temporary(&store, &id, OWNER);
        (client, id)
    };
    let mut connected = (early || overlap).then(reconnect);
    // 不再驱动 old，直到上一笔阻塞任务已完成。此时写线程已执行真实清理，
    // 而 release_owner_leases 的异步调用还没有返回给原连接。
    let (done, drained) = mpsc::sync_channel(1);
    let sentinel = old.spawn_blocking(move || done.send(()).unwrap());
    if let Reconnect::BothPending { cleanup_first } = point {
        assert!(connected.is_none());
        connected = Some(overlap_on_writer(
            &main,
            &rig.host,
            &store,
            &grant,
            &release,
            cleanup_first,
        ));
    } else {
        release.send(()).unwrap();
    }
    drained.recv_timeout(WAIT).unwrap();
    store.flush_pending_keep_dirty(&sid).unwrap();
    removed(&store, &orphan);
    cleanup_count(&mut trace, 1, 0);
    if point == Reconnect::AfterCommit {
        assert!(connected.is_none());
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        connected = Some(reconnect());
        cleanup_count(&mut trace, 1, 0);
    }
    let before_return = rx.try_recv();
    old.block_on(async {
        blocker.await.unwrap();
        sentinel.await.unwrap();
        trace.through(|e| e.2 == "cleaned").await;
        assert_eq!(tokio::time::timeout(WAIT, rx.recv()).await.unwrap(), None);
    });
    cleanup_count(&mut trace, 1, 1);
    let (client, fresh) = connected.unwrap_or_else(reconnect);
    rig.client = client;
    main.block_on(wait_count(1));
    assert_eq!(snapshot(&store, &kept).as_ref(), Some(&formal));
    assert_eq!(temporary(&store, OTHER, "device:other"), other);
    assert_eq!(temporary(&store, &online, &subject), active);
    check_bytes(&store, &online, 3);
    let survived = snapshot(&store, &fresh).is_some();
    if overlap {
        assert!(!early && matches!(before_return, Err(TryRecvError::Empty)));
        let file_exists = auriga_transcript_store::blob_file_path(store.blobs_dir(), &fresh)
            .unwrap()
            .exists();
        assert_eq!(file_exists, survived);
        eprintln!(
            "DREG-005 overlap registered=1 before_previous_eof=true staged_before_cleanup=true survived={survived} file={file_exists}"
        );
        assert!(survived && file_exists, "旧连接清理删除了重连后的暂存附件");
    } else if let Reconnect::BothPending { cleanup_first } = point {
        eprintln!("IVW-018 cleanup_first={cleanup_first} old_removed=true survived={survived}");
    } else if point == Reconnect::AfterCommit {
        eprintln!(
            "IVL-002 cleanup_committed=true staged_before_previous_eof=true survived={survived}"
        );
    } else {
        eprintln!(
            "HINTG-008 owners=2,1,0,1 cleanup=0,1 before_queue_eof={early} before_return_pending={} orphan_removed=true kept=true other=true fresh_on_disk_before_cleanup={early} survived={survived}",
            matches!(before_return, Err(TryRecvError::Empty))
        );
    }
    assert!(survived && !early && matches!(before_return, Err(TryRecvError::Empty)));
    temporary(&store, &fresh, OWNER);
    check_bytes(&store, &fresh, 4);
    let mut claims = rig.host.blob_lease_adapter().observe_submission().unwrap();
    main.block_on(async {
        let _ = rig
            .client
            .subscribe_cursor(&format!("sub-{sid}"), &sid, None)
            .await;
        let files = std::slice::from_ref(&fresh);
        rig.client
            .send_command(Route::Idle.input(&sid, files))
            .await
            .unwrap();
    });
    resume_upload.send(()).unwrap();
    late.block_on(waiting_upload).unwrap();
    assert_eq!(late.block_on(late_request).err(), Some(INVALID));
    persistent(&store, &fresh, &sid, 4);
    main.block_on(async {
        delivered(&mut rig, &sid, Route::Idle, std::slice::from_ref(&fresh)).await;
    });
    assert_eq!(claims.try_recv().unwrap().decision(), Some(true));
    assert!(matches!(claims.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(attempts(&rig), (1, 0, 0, 1));
    assert!(
        rig.sample.calls().starts == [Patch::default()],
        "出现额外启动或启动覆写"
    );
    assert!(
        rig.sample.calls().prompts == [api::TurnPromptOptions::default()],
        "回合次数或本轮选项改变"
    );
    let spare = main.block_on(upload(&rig.host, &grant, "blob-binding-test-unclaimed", 5));
    temporary(&store, &spare, OWNER);
    let mut end = rig.client.finish_sending();
    main.block_on(async {
        tokio::time::timeout(WAIT, async { while end.recv().await.is_some() {} })
            .await
            .unwrap();
        wait_count(0).await;
        cleanup_count(&mut trace, 2, 2);
        removed(&store, &spare);
        assert_eq!(temporary(&store, &online, &subject), active);
        check_bytes(&store, &online, 3);
        disconnect(remote).await;
        cleanup_count(&mut trace, 3, 3);
        removed(&store, &online);
        let host = Arc::new(rig.host);
        if let Err(snapshot) = host.shutdown_with_timeout(WAIT).await {
            let diag = host.shutdown_diagnostics_for_test();
            panic!(
                "owner disconnect host shutdown_with_timeout failed: outcome={:?} diag={diag:?} snapshot={snapshot:?}",
                diag.outcome
            );
        }
        let diag = host.shutdown_diagnostics_for_test();
        assert_eq!(
            diag.outcome,
            auriga_node::test_support::runtime::HostShutdownOutcome::Completed
        );
        assert!(diag.completed);
        assert_eq!(diag.step3_substage, Some("done"));
        assert!(diag.step3_wait_registry_ms.is_some());
        assert!(diag.current_step_elapsed_ms.is_none());
        assert!(diag.step3_substage_elapsed_ms.is_none());
        assert!(diag.step_ms.iter().all(Option::is_some));
    });
    let reopened = TranscriptStore::open(
        store.db_path(),
        store.blobs_dir(),
        TranscriptStoreConfig::default(),
    )
    .unwrap();
    assert_eq!(persistent(&reopened, &kept, &sibling, 1), formal);
    persistent(&reopened, &fresh, &sid, 4);
    assert_eq!(temporary(&reopened, OTHER, "device:other"), other);
    removed(&reopened, &orphan);
    removed(&reopened, &spare);
    removed(&reopened, &online);
    reopened.shutdown().unwrap();
    let case = match point {
        Reconnect::BothPending { .. } => "IVW-018",
        Reconnect::BeforeCleanup => "DREG-005",
        Reconnect::AfterCommit => "IVL-002",
        Reconnect::AfterEof => "HINTG-008",
    };
    eprintln!(
        "{case} reconnect prompt=1 payload_checked=true reopened_refs=2 files=2 other_temporary=1"
    );
}
