//! 内存认领与显式时间入口保持同一批次的原子性。
use super::*;
use std::cell::Cell;
use std::time::Duration;

const OWNER: &str = "tester";
const A: &str = "memory-claim-0001";
const B: &str = "memory-claim-0002";
const BUSY: ContractErrorCategory = ContractErrorCategory::InternalUnavailable;

fn ticket() -> InputClaim {
    InputClaim::until(Instant::now() + Duration::from_secs(3))
}

fn fresh() -> InMemoryBlobLeasePort {
    let port = InMemoryBlobLeasePort::new();
    for id in [A, B] {
        port.stage_ephemeral_blob(id, OWNER, "image/png", b"sample", i64::MAX / 2)
            .unwrap();
    }
    port
}

struct Legacy(std::sync::atomic::AtomicUsize);

impl BlobLeasePort for Legacy {
    fn stage_ephemeral_blob(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[u8],
        _: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        unreachable!()
    }
    fn claim_for_session(
        &self,
        _: &[String],
        _: &str,
        _: &str,
        _: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Vec::new())
    }
    fn release_ephemeral(&self, _: &str, _: &str) -> Result<(), ContractErrorCategory> {
        unreachable!()
    }
    fn release_owner_leases(&self, _: &str) -> Result<usize, ContractErrorCategory> {
        unreachable!()
    }
    fn purge_expired(&self, _: i64) -> Result<usize, ContractErrorCategory> {
        unreachable!()
    }
    fn put_session_readonly_blob(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        unreachable!()
    }
}

#[test]
fn dbnd_007_claim_legacy_port_denies_without_fallback_and_empty_skips() {
    let permit = ticket();
    let port = Legacy(std::sync::atomic::AtomicUsize::new(0));
    assert_eq!(
        port.claim_for_input(&[A.into()], "root", OWNER, permit.clone())
            .unwrap_err(),
        BUSY
    );
    assert!(
        port.claim_for_input(&[], "root", OWNER, permit.clone())
            .unwrap()
            .is_empty()
    );
    assert_eq!(port.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(permit.decision.get(), None);
    let port = fresh();
    assert!(
        port.claim_for_input(&[], "root", OWNER, permit.clone())
            .unwrap()
            .is_empty()
    );
    assert_eq!(permit.decision.get(), None);
}

#[test]
fn dbnd_007_claim_in_memory_withdraw_while_waiting_for_lock() {
    let port = Arc::new(fresh());
    let submitted = ticket();
    let before = port.entries.lock().unwrap();
    let (entered, ready) = std::sync::mpsc::sync_channel(1);
    let task = {
        let port = Arc::clone(&port);
        let request = submitted.clone();
        std::thread::spawn(move || {
            assert!(matches!(
                port.entries.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            entered.send(()).unwrap();
            port.claim_for_input(&[A.into(), B.into()], "root", OWNER, request)
        })
    };
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(submitted.withdraw());
    let rows = before.clone();
    drop(before);
    assert_eq!(task.join().unwrap().unwrap_err(), BUSY);
    assert!(
        *port.entries.lock().unwrap() == rows,
        "unchanged while cancelled"
    );
}

#[test]
fn dbnd_007_claim_in_memory_first_expiry_and_withdraw_before_change() {
    let expiry = i64::MAX / 2;
    for delta in [-1, 0, 1] {
        for revoke in [false, true] {
            let port = fresh();
            let permit = ticket();
            let times = Cell::new(0);
            let result = port.claim_checked(
                &[A.into(), B.into(), A.into()],
                "root",
                OWNER,
                || {
                    let first = times.get() == 0;
                    times.set(times.get() + 1);
                    if first {
                        return Ok(expiry - 2);
                    }
                    assert!(matches!(
                        port.entries.try_lock(),
                        Err(std::sync::TryLockError::WouldBlock)
                    ));
                    if revoke {
                        assert!(permit.withdraw());
                    }
                    Ok(expiry + delta)
                },
                || permit.try_commit(),
            );
            assert_eq!(times.get(), 2);
            if delta < 0 && !revoke {
                assert_eq!(result.unwrap().len(), 2);
                assert!(!permit.withdraw());
                assert!(!permit.try_commit());
            } else {
                let category = if delta < 0 {
                    BUSY
                } else {
                    ContractErrorCategory::InvalidRequest
                };
                assert_eq!(result.unwrap_err(), category);
            }
            for id in [A, B] {
                let info = port.get_blob(id).unwrap();
                let success = delta < 0 && !revoke;
                assert_eq!(info.is_ephemeral, !success);
                assert_eq!(info.expires_at_ms, (!success).then_some(expiry));
                assert_eq!(info.root_session_id.as_deref(), success.then_some("root"));
            }
        }
    }
}

#[test]
fn dbnd_007_claim_in_memory_two_tickets_and_one_decision_each() {
    let port = fresh();
    let expired = InputClaim::until(Instant::now());
    assert_eq!(
        port.claim_for_input(&[A.into()], "one", OWNER, expired)
            .unwrap_err(),
        BUSY
    );
    let first = ticket();
    let second = ticket();
    assert!(first.withdraw());
    assert_eq!(
        port.claim_for_input(&[A.into()], "one", OWNER, first)
            .unwrap_err(),
        BUSY
    );
    let metas = port
        .claim_for_input(&[B.into(), B.into()], "two", OWNER, second.clone())
        .unwrap();
    assert_eq!(metas.len(), 1);
    assert!(!second.withdraw());
    assert_eq!(
        port.claim_for_input(&[A.into()], "two", OWNER, second)
            .unwrap_err(),
        BUSY
    );
    port.release_ephemeral(A, OWNER).unwrap();
    assert!(!port.get_blob(B).unwrap().is_ephemeral);
}
