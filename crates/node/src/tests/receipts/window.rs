//! 同一组命令分别走内存控制端口和 SQLite 写线程。
use super::*;
use crate::domain::ops::{
    DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY as TRANSIENT,
    DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT as LIMIT,
    DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS as WINDOW,
};
use crate::ports::control_store::{InMemoryControlStore, PersistentIdempotencyLookup as Lookup};
use tokio::sync::{mpsc, oneshot};

fn pair(path: &Path) -> [(&'static str, Arc<dyn ControlStore>); 2] {
    [
        ("memory", Arc::new(InMemoryControlStore::default())),
        ("sqlite", open(path)),
    ]
}
fn query() -> C {
    C::SessionList(w::SessionListParams::default())
}
fn listed() -> O {
    O::Ok {
        response: R::SessionList(w::SessionListResult { sessions: vec![] }),
    }
}
fn ack() -> O {
    O::Ok {
        response: R::SessionRename(w::SessionMutationAck {
            session_id: "s".into(),
        }),
    }
}
async fn replay(service: &Service, key: &str, command: &C, subject: &str) -> O {
    service
        .execute_for_subject(OWNER, key, command, subject, || async {
            panic!("duplicate {key}")
        })
        .await
}
fn denied(result: &O, expected: Error) {
    assert!(
        matches!(result,O::Err{category,message} if *category==expected&&!message.contains("private"))
    );
}

async fn overlap(store: Arc<dyn ControlStore>) {
    let service = Arc::new(Service::new(store));
    let (tx, mut rx) = mpsc::channel(12);
    let (admit, gate) = oneshot::channel();
    assert!(service.observe_key(OWNER, "common", tx, gate));
    admit.send(()).unwrap();
    let (release, pause) = oneshot::channel();
    let (started, ready) = oneshot::channel();
    let svc = service.clone();
    let leader = tokio::spawn(async move {
        svc.execute(OWNER, "common", &rename("s", "a"), || async {
            started.send(()).unwrap();
            pause.await.unwrap();
            ack()
        })
        .await
    });
    ready.await.unwrap();
    assert_eq!(rx.recv().await, Some("leader"));
    assert_eq!(rx.recv().await, Some("dispatch"));
    let waiter = || {
        let svc = service.clone();
        tokio::spawn(async move { replay(&svc, "common", &rename("s", "a"), "").await })
    };
    let cancelled = waiter();
    assert_eq!(rx.recv().await, Some("waiter"));
    let live = waiter();
    assert_eq!(rx.recv().await, Some("waiter"));
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    for command in [
        rename("other", "a"),
        rename("s", "b"),
        C::SessionCancel(w::SessionCancelParams {
            session_id: "s".into(),
        }),
        query(),
    ] {
        denied(
            &replay(&service, "common", &command, "").await,
            Error::InvalidRequest,
        );
    }
    denied(
        &replay(&service, "common", &rename("s", "a"), "other").await,
        Error::ReceiptUnavailable,
    );
    assert_eq!(
        service
            .execute("local:admin", "common", &query(), || async { listed() })
            .await,
        listed()
    );
    assert!(!leader.is_finished() && !live.is_finished());
    release.send(()).unwrap();
    assert_eq!(leader.await.unwrap(), ack());
    assert_eq!(live.await.unwrap(), ack());
    assert_eq!(
        replay(&service, "common", &rename("s", "a"), "").await,
        ack()
    );
    // 重新取得执行资格后由持久命中短路，原槽位未滞留。
    assert_eq!(rx.recv().await, Some("leader"));
    assert!(rx.try_recv().is_err());
    denied(
        &replay(&service, "common", &rename("s", "a"), "other").await,
        Error::ReceiptUnavailable,
    );
}

#[tokio::test]
async fn dreg_008_waiter_cancellation_and_client_isolation() {
    let dir = TempTestDir::new("overlap");
    for (label, store) in pair(&dir.0.join("control.db")) {
        tokio::time::timeout(std::time::Duration::from_secs(12), overlap(store))
            .await
            .unwrap();
        eprintln!("DREG-008 {label} dispatch=1 waiters=2 cancelled=1 survivor=1 replay_dispatch=0");
    }
}

async fn tiers(store: Arc<dyn ControlStore>) {
    // 写在同一毫秒时按请求标识排序，使 p、p2、z 与时间先后一致。
    let service = Service::with_limits(store, 1, WINDOW, 1);
    let cmd = rename("s", "a");
    assert_eq!(
        service.execute(OWNER, "p", &cmd, || async { ack() }).await,
        ack()
    );
    assert_eq!(
        service
            .execute(OWNER, "z", &query(), || async { listed() })
            .await,
        listed()
    );
    denied(
        &replay(&service, "z", &cmd, "").await,
        Error::InvalidRequest,
    );
    denied(
        &replay(&service, "p", &query(), "").await,
        Error::InvalidRequest,
    );
    assert_eq!(
        service.execute(OWNER, "p2", &cmd, || async { ack() }).await,
        ack()
    );
    assert_eq!(replay(&service, "z", &query(), "").await, listed());
    assert_eq!(
        service
            .execute(OWNER, "p", &query(), || async { listed() })
            .await,
        listed()
    );
    assert_eq!(replay(&service, "p2", &cmd, "").await, ack());
    assert_eq!(
        service.execute(OWNER, "z", &cmd, || async { ack() }).await,
        ack()
    );
    assert_eq!(replay(&service, "p", &query(), "").await, listed());
}

#[tokio::test]
async fn dreg_008_cross_window_conflicts_and_eviction() {
    let dir = TempTestDir::new("tiers");
    for (label, store) in pair(&dir.0.join("control.db")) {
        tiers(store.clone()).await;
        let service = Service::new(store);
        for index in 1..=TRANSIENT {
            assert_eq!(
                service
                    .execute(OWNER, &format!("e{index}"), &query(), || async { listed() })
                    .await,
                listed()
            );
        }
        assert_eq!(replay(&service, "e1", &query(), "").await, listed());
        service
            .execute(OWNER, "extra", &query(), || async { listed() })
            .await;
        assert_eq!(
            service
                .execute(OWNER, "e1", &rename("s", "c"), || async { ack() })
                .await,
            ack()
        );
        assert_eq!(replay(&service, "e2", &query(), "").await, listed());
        assert_eq!(replay(&service, "z", &rename("s", "a"), "").await, ack());
        eprintln!("DREG-008 {label} transient_capacity={TRANSIENT} cross_conflicts=2");
    }
}

fn entry(
    client: &str,
    key: &str,
    command: &C,
    receipt: Receipt,
    created_at_ms: i64,
) -> PersistentIdempotencyEntry {
    PersistentIdempotencyEntry {
        client_id: client.into(),
        request_id: key.into(),
        fingerprint: fingerprint(command, ""),
        receipt,
        created_at_ms,
    }
}
fn put(store: &dyn ControlStore, client: &str, key: &str, at: i64) {
    store
        .record_persistent_idempotency(
            entry(
                client,
                key,
                &rename("s", "a"),
                Receipt::SessionRename(w::SessionMutationAck {
                    session_id: "s".into(),
                }),
                at,
            ),
            LIMIT,
            at - WINDOW,
        )
        .unwrap();
}
fn check(store: &dyn ControlStore, client: &str, key: &str, now: i64, exists: bool) {
    let index = || store.has_persistent_key(client, key, now, WINDOW).unwrap();
    assert_eq!(index(), exists, "index before {key}");
    let result = store
        .check_persistent_idempotency(
            client,
            key,
            &fingerprint(&rename("s", "a"), ""),
            now,
            WINDOW,
        )
        .unwrap();
    let expected = if exists {
        Lookup::Replay(Receipt::SessionRename(w::SessionMutationAck {
            session_id: "s".into(),
        }))
    } else {
        Lookup::Fresh
    };
    assert_eq!(result, expected, "lookup {key}");
    assert_eq!(index(), exists, "index after {key}");
}
fn retained(store: &dyn ControlStore, start: i64) {
    check(store, "device:b", "1", start + 514, true);
    for i in 1..=513 {
        check(store, OWNER, &i.to_string(), start + 514, i != 1);
    }
    check(store, OWNER, "expired", start + 514, false);
}

#[test]
fn dreg_008_exact_expiry_and_bound_per_client() {
    assert_eq!(WINDOW, 86_400_000);
    assert_eq!(LIMIT, 512);
    let dir = TempTestDir::new("prune");
    let path = dir.0.join("control.db");
    let start = current_unix_ms() - 1000;
    for (label, store) in pair(&path) {
        let store = &*store;
        let created = start - WINDOW;
        put(store, OWNER, "expired", created);
        check(store, OWNER, "expired", start - 1, true);
        put(store, OWNER, "expired", start - 1);
        check(store, OWNER, "expired", start, false);
        // 平局按 request_id 排序，不把插入顺序误作独立时钟。
        for key in ["z", "a"] {
            store
                .record_persistent_idempotency(
                    entry(
                        "tie",
                        key,
                        &rename("s", "a"),
                        Receipt::SessionRename(w::SessionMutationAck {
                            session_id: "s".into(),
                        }),
                        start,
                    ),
                    1,
                    0,
                )
                .unwrap();
        }
        check(store, "tie", "a", start, false);
        check(store, "tie", "z", start, true);
        put(store, "device:b", "1", start);
        for i in 1..=512 {
            put(store, OWNER, &i.to_string(), start + i);
        }
        for i in 1..=512 {
            check(store, OWNER, &i.to_string(), start + 512, true);
        }
        put(store, OWNER, "513", start + 513);
        retained(store, start);
        eprintln!("DREG-008 {label} ttl={WINDOW} cap={LIMIT} retained=2..513 other=1");
    }
    retained(&*open(&path), start);
}

async fn reject_corrupt(service: &Service, key: &str, command: &C) {
    for _ in 0..2 {
        denied(
            &replay(service, key, command, "").await,
            Error::ReceiptUnavailable,
        );
        denied(
            &replay(service, key, &rename("s", "changed"), "").await,
            Error::InvalidRequest,
        );
        denied(
            &replay(service, key, &query(), "").await,
            Error::InvalidRequest,
        );
    }
}

#[tokio::test]
async fn dreg_008_unusable_results_do_not_disclose_or_dispatch() {
    let dir = TempTestDir::new("unavailable");
    let path = dir.0.join("control.db");
    let cases = [
        ("marker", rename("s", "a"), Receipt::Unavailable),
        (
            "blank",
            rename("s", "a"),
            Receipt::SessionRename(w::SessionMutationAck {
                session_id: " ".into(),
            }),
        ),
        (
            "wrong",
            rename("s", "a"),
            Receipt::SessionRename(w::SessionMutationAck {
                session_id: "private".into(),
            }),
        ),
        (
            "delete",
            C::SessionDeleteHard(w::SessionDeleteHardParams {
                session_id: "s".into(),
                cleanup_worktree: false,
            }),
            Receipt::SessionDeleteHard(w::SessionDeletedResult {
                session_id: "s".into(),
                deleted: true,
                native_delete_attempted: false,
                native_delete_succeeded: true,
            }),
        ),
        (
            "revoke",
            C::DeviceRevoke(w::DeviceRevokeParams {
                device_id: "d".into(),
            }),
            Receipt::DeviceRevoke(w::DeviceRevokeResult {
                device_id: "d".into(),
                revoked: true,
                auth_generation: None,
            }),
        ),
        (
            "unregister",
            C::PushTargetUnregister(w::EmptyCommandParams {}),
            Receipt::PushTargetUnregister(w::PushTargetUnregisteredResult {
                removed: false,
                push_target_id: Some("private".into()),
            }),
        ),
    ];
    for (label, store) in pair(&path) {
        let service = Service::new(store.clone());
        for (key, command, receipt) in &cases {
            store
                .record_persistent_idempotency(
                    entry(OWNER, key, command, receipt.clone(), current_unix_ms()),
                    LIMIT,
                    0,
                )
                .unwrap();
            reject_corrupt(&service, key, command).await;
        }
        eprintln!("DREG-008 {label} unusable={} dispatch=0", cases.len());
    }
    let service = Service::new(open(&path));
    for (key, command, _) in &cases {
        reject_corrupt(&service, key, command).await;
    }
}

#[tokio::test]
async fn dreg_008_malformed_disk_rows_are_occupied() {
    let dir = TempTestDir::new("damaged");
    let path = dir.0.join("control.db");
    let valid = r#"{"SessionRename":{"session_id":"s"}}"#;
    let variants = [
        ("version", "SessionRename", 2, valid),
        ("kind", "SessionCreate", 1, valid),
        (
            "extra",
            "SessionRename",
            1,
            r#"{"SessionRename":{"session_id":"s","title":"private"}}"#,
        ),
        ("broken", "SessionRename", 1, "{"),
    ];
    {
        let store = open(&path);
        for (key, ..) in variants {
            put(&*store, OWNER, key, current_unix_ms());
        }
    }
    let snapshot = dir.0.join("copy.db");
    std::fs::copy(&path, &snapshot).unwrap();
    {
        let db = Connection::open(&snapshot).unwrap();
        for (key, kind, version, payload) in variants {
            assert_eq!(db.execute("UPDATE command_idempotency SET kind=?1,receipt_version=?2,payload=?3 WHERE request_id=?4",
                (kind,version,payload,key)).unwrap(),1);
        }
    }
    let service = Service::new(open(&snapshot));
    let original = Service::new(open(&path));
    for (key, ..) in variants {
        let cmd = rename("s", "a");
        reject_corrupt(&service, key, &cmd).await;
        assert_eq!(replay(&original, key, &cmd, "").await, ack());
    }
}
