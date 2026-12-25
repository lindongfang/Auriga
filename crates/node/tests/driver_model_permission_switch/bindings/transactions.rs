//! DBND-007。按写线程的实际位置放行，独立读取事务外可见的状态。
use super::*;
use auriga_transcript_store::store::claim_probe::{Probe, Step};
use rusqlite::{Connection, OpenFlags};

#[path = "admission.rs"]
mod admission;
#[path = "commit.rs"]
mod commit;
#[path = "lease_time.rs"]
mod lease_time;
#[path = "queue.rs"]
mod queue;

const ALL: [Route; 3] = [Route::Idle, Route::Queued, Route::Steer];

fn reader(store: &TranscriptStore) -> Connection {
    Connection::open_with_flags(store.db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

#[derive(Debug, Eq, PartialEq)]
struct Snapshot {
    owner: String,
    expires: Option<i64>,
    root: Option<String>,
    temporary: bool,
    references: i64,
    created: Option<i64>,
    file: bool,
}

fn snapshot(store: &TranscriptStore, id: &str) -> Option<Snapshot> {
    use rusqlite::OptionalExtension;
    reader(store)
        .query_row(
            "SELECT owner_client_id, expires_at_ms, root_session_id, is_ephemeral,
            (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id=?1),
            (SELECT MIN(created_at_ms) FROM session_blob_refs WHERE blob_id=?1)
         FROM blobs WHERE blob_id=?1",
            [id],
            |row| {
                Ok(Snapshot {
                    owner: row.get(0)?,
                    expires: row.get(1)?,
                    root: row.get(2)?,
                    temporary: row.get(3)?,
                    references: row.get(4)?,
                    created: row.get(5)?,
                    file: auriga_transcript_store::blob_file_path(store.blobs_dir(), id)
                        .unwrap()
                        .is_file(),
                })
            },
        )
        .optional()
        .unwrap()
}

struct Guard(Arc<Probe>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.resume();
    }
}

impl Guard {
    fn hold(store: &TranscriptStore, step: Step) -> Self {
        Self(store.observe_claim(Some(step)))
    }

    async fn reached(&self, step: Step) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while !self.0.steps().contains(&step) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("missing {step:?} {:?}", self.0.steps()));
    }

    fn resume(&self) {
        self.0.resume();
        assert!(!self.0.timed_out());
    }

    fn check(&self, expected: &[Step]) {
        let steps = self.0.steps();
        assert!(!self.0.timed_out());
        // 接收线程可以先于发送线程记录成功送入。写线程内的顺序必须完全一致。
        assert_eq!(steps.iter().filter(|&&s| s == Step::Queued).count(), 1);
        assert_eq!(
            steps
                .into_iter()
                .filter(|s| *s != Step::Queued)
                .collect::<Vec<_>>(),
            expected
        );
    }
}

async fn request(
    rig: &Rig,
    sid: &str,
    route: Route,
    ids: &[String],
) -> tokio::task::JoinHandle<Result<CommandResponse, ContractErrorCategory>> {
    let command = route.input(sid, ids);
    let mut client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    tokio::spawn(async move { client.send_command(command).await.map_err(|e| e.0) })
}

fn store_of(rig: &Rig, sid: &str) -> Arc<TranscriptStore> {
    let store = Arc::clone(rig.host.transcript_store().unwrap());
    store.flush_pending_keep_dirty(sid).unwrap();
    store
}

// 正常返回后再检查真实执行登记、入队出队、历史与实收。
async fn delivered(rig: &mut Rig, sid: &str, route: Route, ids: &[String]) {
    let queued = route == Route::Queued;
    if queued {
        assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 1);
        assert_eq!(attempts(rig).3, 1);
        rig.end_turn(sid).await;
    }
    if route == Route::Steer {
        let calls = rig.sample.calls();
        assert!(
            calls.binding.steers == [(TEXT.into(), ids.to_vec(), "turn-1".into())],
            "steer payload"
        );
    } else {
        wait_retry(rig, sid).await;
        let calls = rig.sample.calls();
        assert_eq!(calls.binding.inputs.len(), 1 + usize::from(queued));
        assert!(
            calls.binding.inputs.last() == Some(&(TEXT.into(), ids.to_vec())),
            "prompt payload"
        );
    }
    claimed(rig, sid, ids);
    assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 0);
    assert_eq!(
        rig.history(sid)
            .await
            .iter()
            .filter(|s| s.as_str() == TEXT)
            .count(),
        1
    );
}

async fn unissued(rig: &mut Rig, sid: &str, route: Route, before: &[String]) {
    let summary = rig.client.read_summary(sid).await;
    assert_eq!(summary.is_running, route != Route::Idle);
    assert_eq!(summary.queued_inputs, 0);
    assert_eq!(attempts(rig).3, usize::from(route != Route::Idle));
    assert!(rig.sample.calls().binding.steers.is_empty());
    assert_eq!(rig.history(sid).await, before);
}

async fn timeout_at(route: Route, step: Step) {
    let (mut rig, sid) = route.open().await;
    let caps = rig.caps(&sid);
    let before = rig.history(&sid).await;
    let ids = pair(&rig, "blocked").await;
    let store = store_of(&rig, &sid);
    let original = ids.each_ref().map(|id| snapshot(&store, id).unwrap());
    let gate = Guard::hold(&store, step);
    let start = Instant::now();
    let response = request(&rig, &sid, route, &ids).await;
    gate.reached(step).await;
    assert_eq!(
        ids.each_ref().map(|id| snapshot(&store, id).unwrap()),
        original
    );
    let result = tokio::time::timeout(Duration::from_secs(7), response)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.err(), Some(UNAVAILABLE));
    assert!(start.elapsed() >= Duration::from_secs(5));
    assert_eq!(
        ids.each_ref().map(|id| snapshot(&store, id).unwrap()),
        original
    );
    gate.resume();
    store.flush_pending_keep_dirty(&sid).unwrap();
    let mut expected = vec![Step::Submitted, Step::Received];
    if step != Step::Received {
        expected.extend([Step::Checked, Step::Prepared]);
    }
    expected.push(Step::Rejected);
    gate.check(&expected);
    assert_eq!(
        ids.each_ref().map(|id| snapshot(&store, id).unwrap()),
        original
    );
    unissued(&mut rig, &sid, route, &before).await;
    unchanged(&mut rig, &sid, &caps).await;
    let next = store.observe_claim(None);
    rig.client
        .send_command(route.input(&sid, &ids))
        .await
        .unwrap();
    delivered(&mut rig, &sid, route, &ids).await;
    assert_eq!(next.steps().iter().filter(|&&s| s == Step::Won).count(), 1);
    if route == Route::Steer {
        rig.end_turn(&sid).await;
    }
    eprintln!(
        "DBND-Q16 {route:?} blocked={step:?} revoked={:?} retry={:?}",
        gate.0.steps(),
        next.steps()
    );
    drop(store);
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_claim_revoke_before_transaction() {
    for route in ALL {
        timeout_at(route, Step::Received).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_revoke_after_first_check() {
    for route in ALL {
        timeout_at(route, Step::Checked).await;
    }
}

#[tokio::test]
async fn dbnd_007_claim_revoke_after_updates_and_references() {
    for route in ALL {
        timeout_at(route, Step::Prepared).await;
    }
}
