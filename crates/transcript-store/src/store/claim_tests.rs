//! DBND-007。显式时刻、独立提交资格、重开和真实小容量写队列。
use super::*;
use std::sync::OnceLock;

const OWNER: &str = "owner";
const A: &str = "claim-sample-0001";
const B: &str = "claim-sample-0002";
const C: &str = "claim-sample-0003";
const LEASE: i64 = i64::MAX / 2;

pub(super) struct Root(PathBuf);

impl Root {
    pub(super) fn new() -> Self {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("auriga-claim-{}-{stamp}-{seq}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(super) fn open(&self) -> Arc<TranscriptStore> {
        Arc::new(
            TranscriptStore::open(
                self.0.join("transcript.db"),
                self.0.join("blobs"),
                TranscriptStoreConfig {
                    queue_capacity: 1,
                    ..TranscriptStoreConfig::default()
                },
            )
            .unwrap(),
        )
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stage(store: &TranscriptStore, id: &str, expiry: i64) {
    store
        .stage_ephemeral_blob(id, OWNER, "image/png", b"sample", expiry)
        .unwrap();
}

fn temporary(store: &TranscriptStore, id: &str, expiry: i64) {
    let db =
        Connection::open_with_flags(store.db_path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let count:i64=db.query_row(
        "SELECT count(*) FROM blobs WHERE blob_id=?1 AND is_ephemeral=1 AND root_session_id IS NULL
         AND owner_client_id=?2 AND expires_at_ms=?3
         AND NOT EXISTS (SELECT 1 FROM session_blob_refs WHERE blob_id=?1)",
        params![id,OWNER,expiry],|r|r.get(0)).unwrap();
    assert_eq!(count, 1);
    let bytes = std::fs::read(blob_file_path(store.blobs_dir(), id).unwrap()).unwrap();
    assert!(bytes == b"sample", "contents unchanged");
}

pub(super) fn reach(probe: &claim_probe::Probe, step: Step) {
    let end = Instant::now() + Duration::from_secs(2);
    while !probe.steps().contains(&step) {
        assert!(Instant::now() < end, "missing {step:?} {:?}", probe.steps());
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn dbnd_007_claim_explicit_clock_still_uses_supplied_time() {
    let root = Root::new();
    let store = root.open();
    let now = 1_700_000_000_000;
    for (file, delta) in [(A, 60_000), (B, 0), (C, -1000)] {
        stage(&store, file, now + delta);
        let answer =
            store.claim_for_session(&[file.to_owned(), file.to_owned()], "root", OWNER, now);
        if delta > 0 {
            assert_eq!(answer.unwrap().len(), 1);
            assert!(store.is_claimed_session_attachment("root", file).unwrap());
        } else {
            assert!(matches!(
                answer,
                Err(TranscriptError::BlobLeaseError { .. })
            ));
            temporary(&store, file, now + delta);
        }
    }
    store.shutdown().unwrap();
}

#[test]
fn dbnd_007_claim_expired_writer_refuses_even_without_waiter() {
    // 这里不启动等待方的计时器。单靠最后的写方裁决也不能超过期限。
    let decision = Arc::new(OnceLock::new());
    let live = ClaimClock::Live {
        deadline: Instant::now(),
        decision: Arc::clone(&decision),
        probe: None,
    };
    assert!(!live.try_commit(LEASE).unwrap());
    assert_eq!(decision.get(), Some(&false));
    let decision = Arc::new(OnceLock::new());
    let live = ClaimClock::Live {
        deadline: Instant::now() + Duration::from_secs(3),
        decision: Arc::clone(&decision),
        probe: None,
    };
    assert!(live.try_commit(LEASE).unwrap());
    assert!(!live.try_commit(LEASE).unwrap());
    assert!(decision.set(false).is_err());
}

#[test]
fn dbnd_007_claim_rollback_reopens_with_original_lease_and_independent_winner() {
    let root = Root::new();
    let store = root.open();
    for id in [A, B, C] {
        stage(&store, id, LEASE);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let a: Arc<OnceLock<bool>> = Arc::default();
    let b: Arc<OnceLock<bool>> = Arc::default();
    let first = store.observe_claim(Some(Step::Prepared));
    let handle = {
        let store = Arc::clone(&store);
        let ticket = Arc::clone(&a);
        std::thread::spawn(move || {
            store.claim_for_input(&[A.into(), B.into()], "first", OWNER, deadline, ticket)
        })
    };
    reach(&first, Step::Prepared);
    let second = store.observe_claim(None);
    let next = {
        let store = Arc::clone(&store);
        let ticket = Arc::clone(&b);
        std::thread::spawn(move || {
            store.claim_for_input(&[C.into(), C.into()], "second", OWNER, deadline, ticket)
        })
    };
    reach(&second, Step::Queued);
    let waiting = store.observe_claim(None);
    let third = store
        .claim_for_input(
            &[B.into()],
            "third",
            OWNER,
            Instant::now() + Duration::from_millis(120),
            Arc::default(),
        )
        .unwrap();
    assert!(third.is_none());
    assert_eq!(waiting.steps(), [Step::Submitted, Step::Full]);
    assert_eq!(b.get(), None);
    a.set(false).unwrap();
    first.resume();
    assert!(handle.join().unwrap().unwrap().is_none());
    assert_eq!(next.join().unwrap().unwrap().unwrap().len(), 1);
    assert_eq!(b.get(), Some(&true));
    assert!(!first.timed_out());
    store.flush_pending_keep_dirty("second").unwrap();
    assert!(first.steps().contains(&Step::Rejected));
    assert!(second.steps().contains(&Step::Committed));
    for id in [A, B] {
        temporary(&store, id, LEASE);
    }
    store.shutdown().unwrap();
    drop(store);
    let reopened = root.open();
    for id in [A, B] {
        temporary(&reopened, id, LEASE);
    }
    assert!(reopened.is_claimed_session_attachment("second", C).unwrap());
    assert!(!reopened.is_claimed_session_attachment("first", C).unwrap());
    reopened.release_ephemeral(A, OWNER).unwrap();
    assert!(!blob_file_path(reopened.blobs_dir(), A).unwrap().exists());
    let result = reopened
        .claim_for_input(
            &[B.into()],
            "retry",
            OWNER,
            Instant::now() + Duration::from_secs(2),
            Arc::default(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(result.len(), 1);
    assert!(reopened.is_claimed_session_attachment("retry", B).unwrap());
    assert_eq!(reopened.release_owner_leases(OWNER).unwrap(), 0);
    reopened.shutdown().unwrap();
}
