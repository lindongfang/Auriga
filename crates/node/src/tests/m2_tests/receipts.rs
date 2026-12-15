//! DREG-010 共用 M2 会话与审批链。仅在存储端口控制失败及完成时机。
use super::*;
use crate::control_store::{ControlStoreConfig, SqliteControlStore, TempTestDir};
use crate::domain::trust::ConnectionGrant;
use CommandOutcome as Outcome;
use ContractErrorCategory as Error;
use std::sync::mpsc as sync;

const KEY: &str = "repair-approval";
const DEVICE: &str = "dev-audit-1";
const CLIENT: &str = "device:dev-audit-1";

#[derive(Default)]
pub(super) struct Writes {
    next: Mutex<Option<(oneshot::Sender<()>, sync::Receiver<()>)>>,
    times: Mutex<Vec<i64>>,
}
impl Writes {
    pub(super) fn observe(&self, entry: &PersistentIdempotencyEntry) {
        if entry.request_id != KEY {
            return;
        }
        self.times.lock().unwrap().push(entry.created_at_ms);
        let next = self.next.lock().unwrap().take();
        if let Some((reached, release)) = next {
            reached.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(4)).unwrap();
        }
    }
    fn pause(&self) -> (oneshot::Receiver<()>, sync::Sender<()>) {
        let (tx, rx) = oneshot::channel();
        let (release, held) = sync::channel();
        *self.next.lock().unwrap() = Some((tx, held));
        (rx, release)
    }
}

fn stores(dir: &TempTestDir) -> [(&'static str, Arc<FaultyControlStore>); 2] {
    let disk =
        SqliteControlStore::open(dir.0.join("control.db"), ControlStoreConfig::default()).unwrap();
    [
        ("memory", Arc::new(FaultyControlStore::new())),
        (
            "sqlite",
            Arc::new(FaultyControlStore {
                inner: Arc::new(disk),
                ..FaultyControlStore::new()
            }),
        ),
    ]
}

fn error(outcome: &Outcome, expected: Error) {
    assert!(
        matches!(outcome,Outcome::Err{category,..} if *category==expected),
        "unexpected failure category"
    );
}

fn prompt(sid: &str) -> CommandPayload {
    CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.into(),
        text: "private text".into(),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    })
}

#[tokio::test]
async fn dreg_010_precheck_transient_and_ordinary_write_failure() {
    let dir = TempTestDir::new("precheck");
    for (label, store) in stores(&dir) {
        let service = TwoTierIdempotencyService::new(store.clone());
        let cmd = CommandPayload::SessionRename(SessionRenameParams {
            session_id: "s".into(),
            title: None,
        });
        let query = CommandPayload::HostStatus(EmptyCommandParams {});
        store.fail_idempotency_check.store(true, Ordering::SeqCst);
        for c in [&cmd, &query] {
            let result = service
                .execute("local:owner", "before", c, || async {
                    panic!("precheck failed")
                })
                .await;
            error(&result, Error::InternalUnavailable);
        }
        store.fail_idempotency_check.store(false, Ordering::SeqCst);
        let calls = AtomicUsize::new(0);
        let run = || async {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Outcome::Err {
                    category: Error::InternalUnavailable,
                    message: "temporary".into(),
                }
            } else {
                Outcome::Ok {
                    response: CommandResponse::SessionRename(auriga_protocol::SessionMutationAck {
                        session_id: "s".into(),
                    }),
                }
            }
        };
        error(
            &service.execute("local:owner", "before", &cmd, run).await,
            Error::InternalUnavailable,
        );
        assert_eq!(store.persistent_record_calls.load(Ordering::SeqCst), 0);
        for _ in 0..2 {
            assert!(matches!(
                service.execute("local:owner", "before", &cmd, run).await,
                Outcome::Ok { .. }
            ));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(store.persistent_record_calls.load(Ordering::SeqCst), 1);
        let env = build_env_with_store(
            InteractiveScript::Immediate,
            SessionResourcePolicy::standard(),
            DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
            store.clone(),
        );
        let (tx, mut rx) = connect_local_owner(&env).await;
        let sid = create_session_via_client(&tx, &mut rx, "create").await;
        let mut user = TestClient::new(tx, rx);
        store
            .fail_idempotency_write_once
            .store(true, Ordering::SeqCst);
        user.send(ClientFrame::Command {
            request_id: "effect".into(),
            command: prompt(&sid),
        })
        .await;
        let out = user.recv_cmd_outcome("effect").await;
        assert!(
            matches!(out,Outcome::Err{category:Error::InternalUnavailable,message} if message.contains("结果未知")&&message.contains("勿自动重发"))
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while env.harness_probe.prompt_calls.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(
            !store
                .has_persistent_key(
                    "local:owner",
                    "effect",
                    crate::domain::ops::current_unix_ms(),
                    DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS
                )
                .unwrap()
        );
        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
        assert_eq!(env.harness_probe.prompt_calls.load(Ordering::SeqCst), 1);
        eprintln!(
            "DREG-010 {label} precheck_dispatch=0 transient_calls=2 prompt=1 outcome=unknown"
        );
    }
}

async fn prepare(env: &TestEnv) -> (TestClient, String) {
    let (tx, mut rx) = connect_local_owner(env).await;
    let sid = create_session_via_client(&tx, &mut rx, "audit-create").await;
    let mut user = TestClient::new(tx, rx);
    user.send(ClientFrame::Subscribe {
        subscription_id: "watch".into(),
        target: SubscriptionTarget::CursorStream {
            stream_id: sid.clone(),
            resume_cursor: None,
        },
    })
    .await;
    user.send(ClientFrame::Command {
        request_id: "ask".into(),
        command: prompt(&sid),
    })
    .await;
    assert!(matches!(
        user.recv_cmd_outcome("ask").await,
        Outcome::Ok { .. }
    ));
    let _ = user.wait_for_approval_card(false).await;
    (user, sid)
}

fn approval(sid: &str, allow: bool) -> CommandPayload {
    CommandPayload::ApprovalDecide(ApprovalDecideParams {
        session_id: sid.into(),
        approval_id: "appr-audit-1".into(),
        decision: if allow {
            PermissionDecisionInput::Selected {
                option_id: "allow_once".into(),
            }
        } else {
            PermissionDecisionInput::Cancelled
        },
    })
}

async fn ask(env: &TestEnv, grant: &ConnectionGrant, sid: &str, allow: bool) -> Outcome {
    env.app
        .execute_idempotent_command(grant, KEY, approval(sid, allow))
        .await
}

async fn reject_others(env: &TestEnv, sid: &str) {
    let other = admit_with_key(env, DEVICE, PairedDeviceKind::Client, vec![9, 8, 7]);
    error(
        &ask(env, &other, sid, true).await,
        Error::ReceiptUnavailable,
    );
    error(&ask(env, &other, sid, false).await, Error::InvalidRequest);
    let relay = pair_and_admit_remote(
        env,
        DEVICE,
        PairedDeviceKind::Notifier {
            notifier_scope_id: 1,
        },
    );
    error(&ask(env, &relay, sid, true).await, Error::Unauthorized);
    error(&ask(env, &relay, sid, false).await, Error::Unauthorized);
    error(&ask(env, &other, sid, true).await, Error::Unauthorized);
}

async fn repair(env: &TestEnv, sid: &str) {
    let writes = &env.store.writes;
    let grant = pair_and_admit_remote(env, DEVICE, PairedDeviceKind::Client);
    let (reached, release) = writes.pause();
    env.store
        .fail_idempotency_write_once
        .store(true, Ordering::SeqCst);
    let (applied, ()) = tokio::join!(ask(env, &grant, sid, true), async {
        reached.await.unwrap();
        assert_eq!(
            env.harness_probe.recorded_decisions.lock().unwrap().len(),
            1
        );
        tokio::time::timeout(Duration::from_secs(2), reject_others(env, sid))
            .await
            .unwrap();
        release.send(()).unwrap();
    });
    assert!(
        matches!(&applied,Outcome::Ok{response:CommandResponse::ApprovalDecide(r)} if r.applied)
    );
    let exists = || {
        env.store
            .has_persistent_key(
                CLIENT,
                KEY,
                crate::domain::ops::current_unix_ms(),
                DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
            )
            .unwrap()
    };
    assert!(!exists());
    reject_others(env, sid).await;
    error(&ask(env, &grant, sid, true).await, Error::Unauthorized);
    assert_eq!(writes.times.lock().unwrap().len(), 1);
    assert!(!exists());
    let first = writes.times.lock().unwrap()[0];
    tokio::time::sleep(Duration::from_millis(12)).await;
    let original = pair_and_admit_remote(env, DEVICE, PairedDeviceKind::Client);
    error(
        &ask(env, &original, sid, false).await,
        Error::InvalidRequest,
    );
    assert_eq!(ask(env, &original, sid, true).await, applied);
    assert!(exists());
    reject_others(env, sid).await;
    let renewed = pair_and_admit_remote(env, DEVICE, PairedDeviceKind::Client);
    error(&ask(env, &original, sid, true).await, Error::Unauthorized);
    assert_eq!(ask(env, &renewed, sid, true).await, applied);
    assert_eq!(*writes.times.lock().unwrap(), [first, first]);
    assert!(
        !env.store
            .has_persistent_key(
                CLIENT,
                KEY,
                first + DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
                DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS
            )
            .unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dreg_010_approval_subject_before_during_and_after_repair() {
    let dir = TempTestDir::new("repair");
    for (label, store) in stores(&dir) {
        let env = build_env_with_store(
            audit_script(),
            SessionResourcePolicy::standard(),
            DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
            store,
        );
        let (mut user, sid) = prepare(&env).await;
        repair(&env, &sid).await;
        assert_eq!(
            user.wait_for_approval_card(true).await.status,
            ApprovalCardStatus::Approved
        );
        wait_for_audit_finalization(&env).await;
        assert_final_approval_audit(&env, &sid, "private text", "private tool");
        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
        eprintln!(
            "DREG-010 {label} phases=3 attempted_writes=2 repair=1 audit=1 answer=1 timestamp_retained=true"
        );
    }
}
