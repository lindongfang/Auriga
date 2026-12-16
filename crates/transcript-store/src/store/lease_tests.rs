//! IVL-002 至 005。对照真实写队列、独立读连接和临时目录中的原始文件。
use super::claim_tests::{Root, reach};
use super::lease_probe::observe;
use super::*;
use std::fs;

const OWNER: &str = "owner";
const OTHER: &str = "other";
const WORKSPACE: &str = "__auriga_workspace_readonly__";
const A: &str = "lease-sample-0001";
const B: &str = "lease-sample-0002";
const C: &str = "lease-sample-0003";
const REUSED: &str = "lease-sample-used";
const FORMAL: &str = "lease-sample-root";
const FOREIGN: &str = "lease-sample-away";
const INTERNAL: &str = "ws-sample-readonly";
const LEASE: i64 = i64::MAX / 2;
const WAIT: Duration = Duration::from_secs(8);

fn group(inherits: bool) -> LeaseScope {
    LeaseScope::new(Arc::default(), inherits)
}

fn stage(store: &TranscriptStore, scope: &LeaseScope, id: &str, data: &[u8]) {
    store
        .stage_ephemeral_blob_scoped(id, OWNER, "image/png", data, LEASE, Some(scope.clone()))
        .unwrap();
}

fn claim(store: &TranscriptStore, scope: &LeaseScope, id: &str) {
    let batch = [id.to_owned(), id.to_owned()];
    let metas = store
        .claim_for_session_scoped(&batch, "root", OWNER, 1000, Some(scope.clone()))
        .unwrap();
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].blob_id, id);
    assert!(
        store
            .claim_for_session_scoped(&batch, "root", OWNER, 1000, Some(scope.clone()))
            .is_err()
    );
}

fn reader(store: &TranscriptStore) -> Connection {
    crate::connection::reader(store.db_path()).unwrap()
}

fn object(store: &TranscriptStore, id: &str, owner: &str, data: &[u8], expiry: Option<i64>) {
    let root = expiry.is_none().then_some("root");
    let exists: bool = reader(store)
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blobs WHERE blob_id=?1 AND owner_client_id=?2
         AND byte_len=?3 AND sha256_hex=?4 AND is_ephemeral=?5 AND expires_at_ms IS ?6
         AND root_session_id IS ?7 AND media_type='image/png' AND storage_kind='attachment'
         AND (SELECT count(*) FROM session_blob_refs WHERE blob_id=?1)=?8
         AND (SELECT root_session_id FROM session_blob_refs WHERE blob_id=?1) IS ?7)",
            params![
                id,
                owner,
                i64::try_from(data.len()).unwrap(),
                sha256_hex(data),
                expiry.is_some(),
                expiry,
                root,
                root.is_some()
            ],
            |r| r.get(0),
        )
        .unwrap();
    assert!(exists, "unexpected metadata or references");
    let stored = fs::read(blob_file_path(store.blobs_dir(), id).unwrap()).unwrap();
    assert!(stored.iter().eq(data), "附件字节不匹配");
}

fn absent(store: &TranscriptStore, id: &str) {
    let missing: bool = reader(store)
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM blobs WHERE blob_id=?1)
         AND NOT EXISTS(SELECT 1 FROM session_blob_refs WHERE blob_id=?1)",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(missing);
    assert!(
        !blob_file_path(store.blobs_dir(), id)
            .unwrap()
            .try_exists()
            .unwrap()
    );
    assert!(
        !store
            .blobs_dir()
            .join(format!(".publishing-{id}"))
            .try_exists()
            .unwrap()
    );
}

fn seed_controls(store: &TranscriptStore, scope: &LeaseScope) {
    stage(store, scope, FORMAL, b"accepted");
    claim(store, scope, FORMAL);
    store
        .stage_ephemeral_blob_scoped(
            FOREIGN,
            OTHER,
            "image/png",
            b"other",
            LEASE,
            Some(group(true)),
        )
        .unwrap();
    store
        .stage_ephemeral_blob(INTERNAL, WORKSPACE, "image/png", b"internal", LEASE)
        .unwrap();
}

fn check_controls(store: &TranscriptStore) {
    object(store, FORMAL, OWNER, b"accepted", None);
    object(store, FOREIGN, OTHER, b"other", Some(LEASE));
    object(store, INTERNAL, WORKSPACE, b"internal", Some(LEASE));
    assert!(store.permits_sideband(INTERNAL, OWNER, 1000).unwrap());
}

fn no_tags(store: &TranscriptStore, scope: &LeaseScope) {
    store.flush_pending_keep_dirty("root").unwrap();
    assert_eq!(Arc::strong_count(&scope.end), 1);
}

fn cleanup(store: &TranscriptStore, scope: &LeaseScope, expected: usize) {
    assert!(scope.end.get().is_some());
    assert_eq!(
        store
            .release_owner_leases_scoped(OWNER, Some(scope.clone()))
            .unwrap(),
        expected
    );
}

fn rejected(store: &TranscriptStore, scope: Option<&LeaseScope>, id: &str, owner: &str) {
    assert!(matches!(
        store.release_ephemeral_scoped(id, owner, scope.cloned()),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    assert!(matches!(
        store.claim_for_session_scoped(&[id.to_owned()], "root", owner, 1000, scope.cloned()),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    let decision = Arc::<OnceLock<bool>>::default();
    assert!(matches!(
        store.claim_for_input_scoped(
            &[id.to_owned()],
            "root",
            owner,
            Instant::now() + Duration::from_secs(5),
            decision.clone(),
            scope.cloned(),
        ),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    assert!(decision.get().is_none());
}

fn start(
    store: &Arc<TranscriptStore>,
    first: &LeaseScope,
    next: &LeaseScope,
    release: bool,
) -> JoinHandle<()> {
    let lease = if release { first } else { next }.clone();
    let store = Arc::clone(store);
    std::thread::spawn(move || {
        if release {
            cleanup(&store, &lease, 1);
        } else {
            stage(&store, &lease, B, b"new");
        }
    })
}

#[test]
fn ivl_002_queued_cleanup_and_stage_in_both_orders() {
    for release_first in [true, false] {
        let root = Root::new();
        let store = root.open();
        let old = group(true);
        let new = group(false);
        seed_controls(&store, &old);
        stage(&store, &old, A, b"old");
        old.end.set(()).unwrap();

        let first = store.pause_next_lease_write(release_first);
        let second = store.pause_next_lease_write(!release_first);
        let caller = start(&store, &old, &new, release_first);
        first.queued.recv_timeout(WAIT).unwrap();
        first.entered.recv_timeout(WAIT).unwrap();
        let waiter = start(&store, &old, &new, !release_first);
        second.queued.recv_timeout(WAIT).unwrap();
        // 第二个 send 已成功返回，第一笔仍停在写线程，两个调用都没有拿到回复。
        assert!(matches!(
            second.entered.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert!(!caller.is_finished() && !waiter.is_finished());
        eprintln!("IVL-002 cleanup_first={release_first} first=paused second=queued in_flight=2");
        object(&store, A, OWNER, b"old", Some(LEASE));
        absent(&store, B);

        first.resume.send(()).unwrap();
        second.entered.recv_timeout(WAIT).unwrap();
        caller.join().unwrap();
        if release_first {
            absent(&store, A);
            absent(&store, B);
        } else {
            object(&store, A, OWNER, b"old", Some(LEASE));
            object(&store, B, OWNER, b"new", Some(LEASE));
        }
        eprintln!(
            "IVL-002 cleanup_first={release_first} first=committed_and_returned second=paused"
        );
        second.resume.send(()).unwrap();
        waiter.join().unwrap();
        cleanup(&store, &old, 0);
        absent(&store, A);
        object(&store, B, OWNER, b"new", Some(LEASE));
        eprintln!(
            "IVL-002 cleanup_first={release_first} second=committed_and_returned replay_deleted=0"
        );
        claim(&store, &new, B);
        object(&store, B, OWNER, b"new", None);
        check_controls(&store);
        no_tags(&store, &old);
        no_tags(&store, &new);
        store.shutdown().unwrap();
    }
}

#[test]
fn ivl_002_three_groups_reusing_id_cleanup_in_reverse_at_same_timestamp() {
    let root = Root::new();
    let store = root.open();
    // 固定合成记录的时间字段，防止用墙钟边界代替组身份。
    crate::connection::writer(store.db_path())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER ivl_same_ms AFTER INSERT ON blobs
         BEGIN UPDATE blobs SET created_at_ms=1000 WHERE blob_id=NEW.blob_id; END;",
        )
        .unwrap();
    let one = group(true);
    let two = group(false);
    let three = group(false);
    seed_controls(&store, &one);
    stage(&store, &one, A, b"one");
    stage(&store, &one, REUSED, b"old");
    store
        .release_ephemeral_scoped(REUSED, OWNER, Some(one.clone()))
        .unwrap();
    one.end.set(()).unwrap();
    stage(&store, &two, B, b"two");
    two.end.set(()).unwrap();
    stage(&store, &three, C, b"three");
    stage(&store, &three, REUSED, b"new");
    assert_eq!(reader(&store).query_row(
        "SELECT count(*) FROM blobs WHERE created_at_ms=1000 AND owner_client_id=?1 AND is_ephemeral=1",
        [OWNER], |r| r.get::<_, i64>(0),
    ).unwrap(), 4);
    cleanup(&store, &two, 1);
    absent(&store, B);
    object(&store, A, OWNER, b"one", Some(LEASE));
    object(&store, C, OWNER, b"three", Some(LEASE));
    object(&store, REUSED, OWNER, b"new", Some(LEASE));
    cleanup(&store, &one, 1);
    cleanup(&store, &two, 0);
    cleanup(&store, &one, 0);
    absent(&store, A);
    rejected(&store, Some(&one), REUSED, OWNER);
    object(&store, REUSED, OWNER, b"new", Some(LEASE));
    claim(&store, &three, REUSED);
    object(&store, C, OWNER, b"three", Some(LEASE));
    three.end.set(()).unwrap();
    cleanup(&store, &three, 1);
    absent(&store, C);
    object(&store, REUSED, OWNER, b"new", None);
    check_controls(&store);
    for lease in [&one, &two, &three] {
        no_tags(&store, lease);
    }
    store.shutdown().unwrap();
}

#[test]
fn ivl_003_stage_rechecks_seal_on_writer() {
    let root = Root::new();
    let store = root.open();
    let blocker = group(true);
    let old = group(false);
    let new = group(false);
    blocker.end.set(()).unwrap();
    let (blocking, pause) = observe(&blocker);
    let (delayed, pending) = observe(&old);
    std::thread::scope(|s| {
        let holder = s.spawn(|| cleanup(&store, &blocking, 0));
        pause.entered.recv_timeout(WAIT).unwrap();
        let upload = s.spawn(|| {
            store.stage_ephemeral_blob_scoped(A, OWNER, "image/png", b"late", LEASE, Some(delayed))
        });
        pending.queued.recv_timeout(WAIT).unwrap();
        old.end.set(()).unwrap();
        pause.resume.send(()).unwrap();
        holder.join().unwrap();
        assert!(matches!(
            upload.join().unwrap(),
            Err(TranscriptError::BlobLeaseError { .. })
        ));
    });
    assert!(matches!(
        pending.entered.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    no_tags(&store, &old);
    absent(&store, A);
    cleanup(&store, &old, 0);
    // 清理已返回、尚无同名新图时，迟到任务也不能重新发布。
    assert!(matches!(
        store.stage_ephemeral_blob_scoped(A, OWNER, "image/png", b"late", LEASE, Some(old.clone())),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    no_tags(&store, &old);
    absent(&store, A);
    stage(&store, &new, A, b"new");
    assert!(matches!(
        store.stage_ephemeral_blob_scoped(A, OWNER, "image/png", b"late", LEASE, Some(old.clone())),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    object(&store, A, OWNER, b"new", Some(LEASE));
    claim(&store, &new, A);
    object(&store, A, OWNER, b"new", None);
    store.shutdown().unwrap();
}

#[test]
fn ivl_003_stage_already_admitted_is_collected_by_its_group() {
    let root = Root::new();
    let store = root.open();
    let old = group(true);
    let (writing, upload) = observe(&old);
    let (sealed, release) = observe(&old);
    std::thread::scope(|s| {
        let first = s.spawn(|| stage(&store, &writing, A, b"in flight"));
        upload.entered.recv_timeout(WAIT).unwrap();
        old.end.set(()).unwrap();
        let last = s.spawn(|| cleanup(&store, &sealed, 1));
        release.queued.recv_timeout(WAIT).unwrap();
        upload.resume.send(()).unwrap();
        release.entered.recv_timeout(WAIT).unwrap();
        first.join().unwrap();
        object(&store, A, OWNER, b"in flight", Some(LEASE));
        release.resume.send(()).unwrap();
        last.join().unwrap();
    });
    absent(&store, A);
    drop((writing, sealed));
    no_tags(&store, &old);
    store.shutdown().unwrap();
}

#[test]
fn ivl_004_scoped_claim_and_release_are_atomic() {
    let root = Root::new();
    let store = root.open();
    let old = group(true);
    let new = group(false);
    stage(&store, &old, A, b"old");
    stage(&store, &old, REUSED, b"before");
    for _ in 0..2 {
        store
            .release_ephemeral_scoped(REUSED, OWNER, Some(old.clone()))
            .unwrap();
        absent(&store, REUSED);
    }
    old.end.set(()).unwrap();
    stage(&store, &new, REUSED, b"after");
    stage(&store, &new, B, b"valid");
    store
        .stage_ephemeral_blob_scoped(C, OWNER, "image/png", b"expired", 1000, Some(new.clone()))
        .unwrap();

    rejected(&store, Some(&old), REUSED, OWNER);
    rejected(&store, Some(&new), REUSED, OTHER);
    rejected(&store, None, REUSED, OWNER);
    assert_eq!(store.release_owner_leases(OWNER).unwrap(), 0);
    for bad in [A, C, "lease-sample-missing"] {
        let batch = [B.to_owned(), bad.to_owned()];
        assert!(
            store
                .claim_for_session_scoped(&batch, "root", OWNER, 1000, Some(new.clone()))
                .is_err()
        );
        let decision = Arc::<OnceLock<bool>>::default();
        assert!(
            store
                .claim_for_input_scoped(
                    &batch,
                    "root",
                    OWNER,
                    Instant::now() + Duration::from_secs(5),
                    decision.clone(),
                    Some(new.clone()),
                )
                .is_err()
        );
        assert!(decision.get().is_none());
        object(&store, B, OWNER, b"valid", Some(LEASE));
        object(&store, C, OWNER, b"expired", Some(1000));
        object(&store, A, OWNER, b"old", Some(LEASE));
        object(&store, REUSED, OWNER, b"after", Some(LEASE));
    }
    assert_eq!(store.purge_expired_ephemeral_blobs(1000).unwrap(), 1);
    absent(&store, C);
    cleanup(&store, &old, 1);
    absent(&store, A);
    claim(&store, &new, REUSED);
    rejected(&store, Some(&new), REUSED, OWNER);
    new.end.set(()).unwrap();
    cleanup(&store, &new, 1);
    absent(&store, B);
    object(&store, REUSED, OWNER, b"after", None);
    no_tags(&store, &old);
    no_tags(&store, &new);
    store.shutdown().unwrap();
}

#[test]
fn ivl_004_scoped_claim_preserves_withdrawal_and_first_expiry() {
    let root = Root::new();
    let store = root.open();
    let old = group(true);
    stage(&store, &old, A, b"valid");
    store
        .stage_ephemeral_blob_scoped(B, OWNER, "image/png", b"earlier", 2000, Some(old.clone()))
        .unwrap();
    for withdraw in [true, false] {
        let probe = store.observe_claim(Some(Step::Prepared));
        probe.set_time(1000);
        let decision = Arc::<OnceLock<bool>>::default();
        std::thread::scope(|s| {
            let request = s.spawn(|| {
                store.claim_for_input_scoped(
                    &[A.into(), B.into()],
                    "root",
                    OWNER,
                    Instant::now() + Duration::from_secs(5),
                    decision.clone(),
                    Some(old.clone()),
                )
            });
            reach(&probe, Step::Prepared);
            if withdraw {
                decision.set(false).unwrap();
            } else {
                probe.set_time(2000);
            }
            probe.resume();
            let answer = request.join().unwrap();
            if withdraw {
                assert!(answer.unwrap().is_none());
            } else {
                assert!(matches!(
                    answer,
                    Err(TranscriptError::BlobLeaseError { .. })
                ));
                assert_eq!(probe.times(), (Some(1000), Some(2000)));
            }
        });
        assert!(!probe.timed_out());
        assert!(probe.steps().contains(&Step::Rejected));
        assert_eq!(decision.get(), Some(&false));
        assert_eq!(store.release_owner_leases(OWNER).unwrap(), 0);
        object(&store, A, OWNER, b"valid", Some(LEASE));
        object(&store, B, OWNER, b"earlier", Some(2000));
    }
    old.end.set(()).unwrap();
    cleanup(&store, &old, 2);
    no_tags(&store, &old);
    store.shutdown().unwrap();
}

#[test]
fn ivl_004_winning_claim_finishes_before_queued_cleanup() {
    for fail in [false, true] {
        let root = Root::new();
        let store = root.open();
        // 本组不接手无标记行，提交失败时丢失任一标记都会使清理计数不符。
        let old = group(false);
        stage(&store, &old, A, b"first");
        stage(&store, &old, B, b"second");
        if fail {
            // 沿 DBND-007 仅在合成库设置延迟外键，确保真正失败的是 commit。
            crate::connection::writer(store.db_path())
                .unwrap()
                .execute_batch(
                    "CREATE TABLE ivl_parent (id INTEGER PRIMARY KEY);
                 CREATE TABLE ivl_pending (id INTEGER REFERENCES ivl_parent(id)
                     DEFERRABLE INITIALLY DEFERRED);
                 CREATE TRIGGER ivl_fault AFTER INSERT ON session_blob_refs
                     BEGIN INSERT INTO ivl_pending VALUES(1); END;",
                )
                .unwrap();
        }
        let probe = store.observe_claim(Some(Step::Won));
        let decision = Arc::<OnceLock<bool>>::default();
        let (sealed, gate) = observe(&old);
        std::thread::scope(|s| {
            let request = s.spawn(|| {
                store.claim_for_input_scoped(
                    &[A.into(), B.into()],
                    "root",
                    OWNER,
                    Instant::now() + Duration::from_secs(5),
                    decision.clone(),
                    Some(old.clone()),
                )
            });
            reach(&probe, Step::Won);
            old.end.set(()).unwrap();
            let close = s.spawn(|| cleanup(&store, &sealed, if fail { 2 } else { 0 }));
            gate.queued.recv_timeout(WAIT).unwrap();
            assert_eq!(decision.get(), Some(&true));
            assert!(decision.set(false).is_err());
            assert!(!request.is_finished() && !close.is_finished());
            probe.resume();
            gate.entered.recv_timeout(WAIT).unwrap();
            let result = request.join().unwrap();
            if fail {
                assert!(matches!(result, Err(TranscriptError::Sqlite { .. })));
                assert!(probe.steps().contains(&Step::CommitFailed));
            } else {
                assert_eq!(result.unwrap().unwrap().len(), 2);
                assert!(probe.steps().contains(&Step::Committed));
            }
            object(&store, A, OWNER, b"first", fail.then_some(LEASE));
            object(&store, B, OWNER, b"second", fail.then_some(LEASE));
            gate.resume.send(()).unwrap();
            close.join().unwrap();
        });
        assert!(!probe.timed_out());
        if fail {
            absent(&store, A);
            absent(&store, B);
        } else {
            object(&store, A, OWNER, b"first", None);
            object(&store, B, OWNER, b"second", None);
        }
        drop(sealed);
        no_tags(&store, &old);
        store.shutdown().unwrap();
    }
}

#[test]
fn ivl_005_reopen_untagged_and_reverse_cleanup() {
    for reverse in [false, true] {
        let root = Root::new();
        {
            let store = root.open();
            let previous = group(true);
            seed_controls(&store, &previous);
            stage(&store, &previous, A, b"survives");
            store.shutdown().unwrap();
            assert_eq!(Arc::strong_count(&previous.end), 1);
        }
        let store = root.open();
        let first = group(true);
        // 首组无任何写入，仅接手无标记旧行并封存。清理令牌尚未进入写队列。
        first.end.set(()).unwrap();
        let second = group(false);
        stage(&store, &second, B, b"second");
        rejected(&store, Some(&second), A, OWNER);
        rejected(&store, None, B, OWNER);
        object(&store, A, OWNER, b"survives", Some(LEASE));
        object(&store, B, OWNER, b"second", Some(LEASE));
        check_controls(&store);
        if reverse {
            second.end.set(()).unwrap();
            let latest = group(false);
            stage(&store, &latest, C, b"latest");
            cleanup(&store, &second, 1);
            absent(&store, B);
            object(&store, A, OWNER, b"survives", Some(LEASE));
            cleanup(&store, &first, 1);
            object(&store, C, OWNER, b"latest", Some(LEASE));
            claim(&store, &latest, C);
            stage(&store, &latest, REUSED, b"temporary");
            latest.end.set(()).unwrap();
            cleanup(&store, &latest, 1);
            absent(&store, REUSED);
            object(&store, C, OWNER, b"latest", None);
            no_tags(&store, &latest);
        } else {
            cleanup(&store, &first, 1);
            object(&store, B, OWNER, b"second", Some(LEASE));
            claim(&store, &second, B);
            object(&store, B, OWNER, b"second", None);
        }
        cleanup(&store, &first, 0);
        absent(&store, A);
        check_controls(&store);
        no_tags(&store, &first);
        no_tags(&store, &second);
        store.shutdown().unwrap();
    }
}

#[test]
fn ivl_005_reopen_first_group_claim_release_expiry_and_collision() {
    let root = Root::new();
    {
        let store = root.open();
        let previous = group(true);
        seed_controls(&store, &previous);
        stage(&store, &previous, A, b"claim");
        stage(&store, &previous, B, b"release");
        store
            .stage_ephemeral_blob_scoped(
                C,
                OWNER,
                "image/png",
                b"stale",
                1000,
                Some(previous.clone()),
            )
            .unwrap();
        store.shutdown().unwrap();
    }
    let store = root.open();
    let first = group(true);
    rejected(&store, Some(&first), A, OTHER);
    rejected(&store, Some(&first), FOREIGN, OWNER);
    rejected(&store, Some(&first), INTERNAL, OWNER);
    rejected(&store, Some(&first), FORMAL, OWNER);
    for id in [A, B, C, FOREIGN, INTERNAL, FORMAL] {
        assert!(matches!(
            store.stage_ephemeral_blob_scoped(
                id,
                OWNER,
                "image/png",
                b"changed",
                LEASE,
                Some(first.clone())
            ),
            Err(TranscriptError::BlobConflict { .. })
        ));
    }
    object(&store, A, OWNER, b"claim", Some(LEASE));
    object(&store, B, OWNER, b"release", Some(LEASE));
    object(&store, C, OWNER, b"stale", Some(1000));
    claim(&store, &first, A);
    store
        .release_ephemeral_scoped(B, OWNER, Some(first.clone()))
        .unwrap();
    absent(&store, B);
    assert!(matches!(
        store.claim_for_session_scoped(&[C.into()], "root", OWNER, 1000, Some(first.clone())),
        Err(TranscriptError::BlobLeaseError { .. })
    ));
    assert_eq!(store.purge_expired_ephemeral_blobs(1000).unwrap(), 1);
    absent(&store, C);
    stage(&store, &first, B, b"again");
    rejected(&store, None, B, OWNER);
    assert_eq!(store.release_owner_leases(OWNER).unwrap(), 0);
    object(&store, B, OWNER, b"again", Some(LEASE));
    first.end.set(()).unwrap();
    cleanup(&store, &first, 1);
    object(&store, A, OWNER, b"claim", None);
    absent(&store, B);
    no_tags(&store, &first);
    check_controls(&store);
    store.shutdown().unwrap();
}

fn pending(store: &TranscriptStore, id: &str) -> bool {
    reader(store)
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_blob_gc WHERE blob_id=?1)",
            [id],
            |r| r.get(0),
        )
        .unwrap()
}

fn obstruct_removal(store: &TranscriptStore, id: &str) -> impl FnOnce() + use<> {
    let path = blob_file_path(store.blobs_dir(), id).unwrap();
    let saved = path.with_extension("saved");
    fs::rename(&path, &saved).unwrap();
    fs::create_dir(&path).unwrap();
    move || {
        fs::remove_dir(&path).unwrap();
        fs::rename(saved, path).unwrap();
    }
}

#[test]
fn ivl_005_rollback_and_pending_delete_preserve_scope() {
    let root = Root::new();
    let store = root.open();
    let old = group(true);
    let new = group(false);
    seed_controls(&store, &old);
    stage(&store, &old, A, b"retry");
    stage(&store, &old, B, b"replace");
    old.end.set(()).unwrap();

    let fault = crate::connection::writer(store.db_path()).unwrap();
    fault.execute_batch(
        "CREATE TRIGGER ivl_abort AFTER DELETE ON blobs
         WHEN NOT EXISTS(SELECT 1 FROM blobs WHERE owner_client_id=OLD.owner_client_id AND is_ephemeral=1)
         BEGIN SELECT RAISE(ABORT, 'forced rollback'); END;",
    ).unwrap();
    assert!(matches!(
        store.release_owner_leases_scoped(OWNER, Some(old.clone())),
        Err(TranscriptError::Sqlite { .. })
    ));
    fault.execute_batch("DROP TRIGGER ivl_abort;").unwrap();
    drop(fault);
    for id in [A, B] {
        assert!(!pending(&store, id));
        rejected(&store, Some(&new), id, OWNER);
        rejected(&store, None, id, OWNER);
    }
    object(&store, A, OWNER, b"retry", Some(LEASE));
    object(&store, B, OWNER, b"replace", Some(LEASE));

    // 将真实文件暂移开，在同一位置放目录，三平台都不能将其当作普通文件删除。
    let restore_a = obstruct_removal(&store, A);
    let restore_b = obstruct_removal(&store, B);
    assert!(matches!(
        store.release_ephemeral_scoped(A, OWNER, Some(old.clone())),
        Err(TranscriptError::Io { .. })
    ));
    cleanup(&store, &old, 0);
    for id in [A, B] {
        assert!(pending(&store, id));
        assert!(!store.permits_sideband(id, OWNER, 1000).unwrap());
    }
    no_tags(&store, &old);
    restore_b();
    stage(&store, &new, B, b"new");
    assert!(!pending(&store, B));
    cleanup(&store, &old, 0);
    object(&store, B, OWNER, b"new", Some(LEASE));
    store.shutdown().unwrap();
    drop(store);
    restore_a();

    let reopened = root.open();
    absent(&reopened, A);
    assert!(!pending(&reopened, A));
    object(&reopened, B, OWNER, b"new", Some(LEASE));
    claim(&reopened, &group(true), B);
    object(&reopened, B, OWNER, b"new", None);
    check_controls(&reopened);
    reopened.shutdown().unwrap();
}
