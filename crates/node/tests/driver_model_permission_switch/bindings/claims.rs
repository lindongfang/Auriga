//! DBND-007。通过真实入口保留原请求，等展示库排空后再核对引用和驱动实收。
use super::*;

#[path = "transactions.rs"]
mod transactions;
use auriga_transcript_store::TranscriptStore;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

const UNAVAILABLE: ContractErrorCategory = ContractErrorCategory::InternalUnavailable;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Idle,
    Queued,
    Steer,
}

impl Route {
    async fn open(self) -> (Rig, String) {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let sid = rig.first().await;
        rig.subscribe(&sid).await;
        if self != Self::Idle {
            rig.hold_turn(&sid).await;
        }
        (rig, sid)
    }

    fn input(self, sid: &str, ids: &[String]) -> CommandPayload {
        if self == Self::Steer {
            return append(sid, ids);
        }
        let CommandPayload::SessionPrompt(mut cmd) = prompt(sid, TEXT, None, None) else {
            unreachable!()
        };
        cmd.attachment_blob_ids = ids.to_vec();
        CommandPayload::SessionPrompt(cmd)
    }

    async fn finish(self, mut rig: Rig, sid: &str) {
        if self == Self::Idle {
            rig.client
                .send_command(prompt(sid, TEXT, None, None))
                .await
                .unwrap();
            wait_retry(&mut rig, sid).await;
        } else {
            rig.client.send_command(append(sid, &[])).await.unwrap();
            rig.end_turn(sid).await;
        }
        assert!(!rig.client.read_summary(sid).await.is_running);
        rig.finish().await;
    }
}

fn clock_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

async fn stage_until(rig: &Rig, suffix: &str, expiry: i64) -> String {
    let grant = rig
        .host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    let file = format!("blob-binding-test-{suffix}");
    rig.host
        .stage_ephemeral_blob_for_grant(
            &grant,
            file.clone(),
            "image/png".into(),
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsample".to_vec(),
            expiry,
        )
        .await
        .unwrap();
    file
}

// 接收方在测试提前退出时也会被唤醒。6.5 秒上限防止失败时遗留挂起的写线程。
fn pause(
    store: &Arc<TranscriptStore>,
    limit: Duration,
) -> (mpsc::SyncSender<()>, std::thread::JoinHandle<i64>) {
    let (resume, gate) = mpsc::sync_channel(1);
    let writer = Arc::clone(store);
    let (ready, entered) = mpsc::sync_channel(1);
    let task = std::thread::spawn(move || {
        writer.set_block_writer_for_test(true);
        if ready.send(()).is_ok() {
            let _ = gate.recv_timeout(limit);
        }
        let released = clock_ms();
        writer.set_block_writer_for_test(false);
        released
    });
    entered.recv_timeout(WAIT).unwrap();
    (resume, task)
}

async fn slow_writer(route: Route) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let calls = attempts(&rig);
    let file = rig.stage("writer-slow").await;
    let ids = [file.clone()];
    let store = Arc::clone(rig.host.transcript_store().unwrap());
    store.flush_pending_keep_dirty(&sid).unwrap();
    let (resume, worker) = pause(&store, Duration::from_millis(6500));
    let start = Instant::now();
    let result = rig.client.send_command(route.input(&sid, &ids)).await;
    let elapsed = start.elapsed();
    let at_response = rig.attachment_state(&file);
    let pending = resume.send(()).is_ok();
    worker.join().unwrap();
    store.flush_pending_keep_dirty(&sid).unwrap();
    drop(store);
    let after = rig.attachment_state(&file);
    let summary = rig.client.read_summary(&sid).await;
    eprintln!(
        "DBND-Q16 {route:?} wait_ms={} blocked={pending} at_reply={at_response:?} drained={after:?}",
        elapsed.as_millis()
    );
    assert_eq!(result.err().map(|e| e.0), Some(UNAVAILABLE));
    assert!(pending && elapsed >= Duration::from_secs(5));
    assert_eq!(at_response, (1, 0));
    assert_eq!(summary.is_running, route != Route::Idle);
    assert_eq!(summary.queued_inputs, 0);
    assert_eq!(rig.history(&sid).await, before);
    assert_eq!(attempts(&rig), calls);
    assert!(rig.sample.calls().binding.steers.is_empty());
    if after == (1, 0) {
        if route == Route::Steer {
            rig.client
                .send_command(route.input(&sid, &ids))
                .await
                .unwrap();
            claimed(&rig, &sid, &ids);
            let expected = [(TEXT.into(), ids.to_vec(), "turn-1".into())];
            assert!(
                rig.sample.calls().binding.steers == expected,
                "steer payload"
            );
        } else {
            rig.release_unclaimed(&file).await;
        }
    }
    route.finish(rig, &sid).await;
    assert_eq!(after, (1, 0), "withdrawn input acquired a reference");
}

#[tokio::test]
async fn dbnd_007_claim_timeout_idle() {
    slow_writer(Route::Idle).await;
}

#[tokio::test]
async fn dbnd_007_claim_timeout_queued() {
    slow_writer(Route::Queued).await;
}

#[tokio::test]
async fn dbnd_007_claim_timeout_steer() {
    slow_writer(Route::Steer).await;
}

async fn expires_in_queue(route: Route) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let calls = attempts(&rig);
    let stable = rig.stage("lease-z").await;
    let expiry = clock_ms() + 1500;
    let short = stage_until(&rig, "lease-a", expiry).await;
    let ids = [stable, short];
    let store = Arc::clone(rig.host.transcript_store().unwrap());
    store.flush_pending_keep_dirty(&sid).unwrap();
    let (hold, worker) = pause(&store, Duration::from_millis(3400));
    let sent = clock_ms();
    let mut request = Box::pin(rig.client.send_command(route.input(&sid, &ids)));
    let pending = tokio::time::timeout(Duration::from_millis(2100), &mut request).await;
    assert!(pending.is_err());
    let tick = clock_ms();
    let db = rusqlite::Connection::open_with_flags(
        rig.tmp.sub("data").join("transcript.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let snapshot:(i64, i64, i64) = db.query_row(
        "SELECT SUM(is_ephemeral), (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id IN (?1,?2)),
            MIN(expires_at_ms) FROM blobs WHERE blob_id IN (?1,?2)",
        [&ids[0], &ids[1]], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    ).unwrap();
    drop(db);
    let result = request.await;
    let done = clock_ms();
    let released = worker.join().unwrap();
    drop(hold);
    assert!(
        sent < expiry
            && expiry <= tick
            && tick < released
            && released <= done
            && done - sent < 5000
    );
    assert_eq!(snapshot, (2, 0, expiry));
    store.flush_pending_keep_dirty(&sid).unwrap();
    drop(store);
    let states = ids.each_ref().map(|id| rig.attachment_state(id));
    let error = result.err().map(|e| e.0);
    eprintln!(
        "DBND-Q17 {route:?} sent={sent} expiry={expiry} sample={tick} released={released} done={done} drained={states:?} err={error:?}"
    );
    if error.is_none() {
        if route == Route::Queued {
            rig.end_turn(&sid).await;
        }
        if route == Route::Steer {
            rig.end_turn(&sid).await;
        } else {
            wait_retry(&mut rig, &sid).await;
        }
        rig.finish().await;
    } else {
        assert_eq!(attempts(&rig), calls);
        assert!(rig.sample.calls().binding.steers.is_empty());
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
        assert_eq!(rig.history(&sid).await, before);
        for file in &ids {
            rig.release_unclaimed(file).await;
        }
        route.finish(rig, &sid).await;
    }
    assert_eq!(error, Some(INVALID));
    assert_eq!(states, [(1, 0); 2]);
}

#[tokio::test]
async fn dbnd_007_claim_expiry_idle() {
    expires_in_queue(Route::Idle).await;
}

#[tokio::test]
async fn dbnd_007_claim_expiry_queued() {
    expires_in_queue(Route::Queued).await;
}

#[tokio::test]
async fn dbnd_007_claim_expiry_steer() {
    expires_in_queue(Route::Steer).await;
}
