//! 同一宿主上的驱动和可信接收者。临时根相互独立，重启使用原目录。
use super::*;
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig, HostStartError, host_paths::HostPaths,
};
use std::sync::atomic::Ordering;

fn config(root: &TempTestDir) -> HeadlessHostConfig {
    let paths = HostPaths::from_data_dir(root.sub("data"), root.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_isolated_namespace = Some("dreg".into());
    cfg.allow_linux_keyfile_fallback = true;
    cfg.harness_registry = support::mock_harness_registry(
        [
            (
                "AURIGA_MOCK_ACP_WIRE_LOG".into(),
                root.sub("wire").display().to_string(),
            ),
            (
                "AURIGA_MOCK_COUNTERS_FILE".into(),
                root.sub("calls").display().to_string(),
            ),
            (
                "AURIGA_MOCK_PID_LOG".into(),
                root.sub("pids").display().to_string(),
            ),
        ]
        .into(),
    );
    cfg
}

#[path = "active.rs"]
mod active;
#[path = "authorization.rs"]
mod authorization;
#[path = "effects.rs"]
mod effects;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "receipts.rs"]
mod receipts;

use crate::registration::{First, ID, ORDERS, PEER, Pair, WAIT, backup, until};
use auriga_extension::api::Receipt;
use auriga_protocol::ContractErrorCategory as Error;
use std::collections::{BTreeMap, BTreeSet};

const COMPLETED: Option<K> = Some(K::TurnCompleted);

impl Pair {
    async fn start(self: &Arc<Self>, root: &TempTestDir) -> HeadlessHost {
        self.start_with(config(root)).await
    }
}

async fn denied(o: &mut Owner, key: &str, id: &str, op: Op, kind: Option<K>, expected: Error) {
    let command = o.op(id, op, kind);
    let outcome = o.send(key, command).await;
    assert!(matches!(outcome,CommandOutcome::Err{category,..} if category==expected));
}

async fn enable(o: &mut Owner, id: &str) {
    let on = o
        .change(&format!("enable-{id}"), id, Op::Enable, None)
        .await;
    assert!(on.enabled && on.grants.is_empty());
    assert_eq!(
        o.change(&format!("grant-{id}"), id, Op::Grant, COMPLETED)
            .await
            .grants,
        [K::TurnCompleted]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dreg_001_rejected_start_consumes_only_its_own_probe() {
    let occupied = TempTestDir::new("dreg-lock");
    let clean = TempTestDir::new("dreg-clean");
    let occupied_host = HeadlessHost::start(config(&occupied)).unwrap();
    let conflict = config(&occupied);
    let next = config(&clean);
    let watch = Pair::new(First::Factory);
    // NEXT 属于启动线程。两次启动之间不能切换任务或再次设置探针。
    observe_next_start(watch.clone());
    assert!(matches!(
        HeadlessHost::start(conflict),
        Err(HostStartError::Platform(
            auriga_platform::PlatformError::LockContention { .. }
        ))
    ));
    let other = HeadlessHost::start(next).unwrap();
    let called = watch.order.lock().unwrap().len();
    assert!(watch.bus.get().is_none());
    assert!(
        !other
            .harness_adapter()
            .catalog_harness_ids()
            .unwrap()
            .iter()
            .any(|s| s == ID)
    );
    let mut clean_owner = owner(&other, true).await;
    denied(
        &mut clean_owner,
        "no-old",
        ID,
        Op::Status,
        None,
        Error::InvalidRequest,
    )
    .await;
    assert!(!clean_owner.status("counter").await.enabled);
    other.shutdown().await;
    occupied_host.shutdown().await;
    assert_eq!(
        called, 0,
        "failed startup leaked the probe into another host"
    );
    let fresh = TempTestDir::new("dreg-new");
    let host = watch.start(&fresh).await;
    let mut o = owner(&host, true).await;
    assert!(
        host.harness_adapter()
            .catalog_harness_ids()
            .unwrap()
            .iter()
            .any(|s| s == ID)
    );
    assert!(!o.status(ID).await.enabled);
    host.shutdown().await;
}

fn accepted(db: &rusqlite::Connection, id: &str, event: &Event) -> Option<bool> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT accepted FROM extension_delivery WHERE id=?1 AND event=?2",
        [id, &event.id],
        |row| row.get(0),
    )
    .optional()
    .unwrap()
}

async fn validate_initial(o: &mut Owner) {
    let s = o.status(ID).await;
    assert_eq!(s.version, "1.0.0");
    assert_eq!(
        s.subscriptions,
        [K::TurnCompleted, K::TurnFailed, K::ApprovalPending]
    );
    assert!(!s.enabled && s.grants.is_empty());
    assert_eq!(s.received + s.pending + s.enqueue_errors + s.failures, 0);
    assert_eq!(o.status(PEER).await.version, "2.0.0");
    assert_eq!(o.status(&"a".repeat(64)).await.version, "3");
    assert_eq!(o.status("counter").await.version, "1.0.0");
    for id in [
        "empty-version",
        "empty-list",
        "repeat",
        "old",
        "future",
        &"a".repeat(65),
    ] {
        denied(
            o,
            &format!("absent-{id}"),
            id,
            Op::Status,
            None,
            Error::InvalidRequest,
        )
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_001_002_both_orders_route_only_authorized_completions() {
    for first in ORDERS {
        let root = TempTestDir::new("dreg-order");
        let pair = Pair::new(first);
        let host = pair.start(&root).await;
        let mut o = owner(&host, true).await;
        validate_initial(&mut o).await;
        enable(&mut o, PEER).await;
        let mut inputs = Vec::new();
        for (stage, expected) in [
            ("default", 0),
            ("enabled", 0),
            ("granted", 1),
            ("revoked", 1),
        ] {
            match stage {
                "enabled" => assert!(
                    o.change("activate", ID, Op::Enable, None)
                        .await
                        .grants
                        .is_empty()
                ),
                "granted" => assert_eq!(
                    o.change("only", ID, Op::Grant, COMPLETED).await.grants,
                    [K::TurnCompleted]
                ),
                "revoked" => assert!(
                    o.change("stop", ID, Op::Revoke, COMPLETED)
                        .await
                        .grants
                        .is_empty()
                ),
                _ => {}
            }
            let text = format!("  private synthetic input {stage}\n");
            let sid = o.prompt_via(&root, stage, &text, ID).await;
            inputs.push(text);
            o.state(&sid, false, 0).await;
            o.wait(PEER, u32::try_from(inputs.len()).unwrap()).await;
            o.wait(ID, expected).await;
            let watch = pair.peer.events();
            assert_eq!(watch.len(), inputs.len());
            let event = watch.last().unwrap();
            assert_eq!(event.kind, Kind::TurnCompleted);
            let db = backup(&root, &host, stage);
            assert_eq!(accepted(&db, PEER, event), Some(true));
            assert_eq!(
                accepted(&db, ID, event),
                (stage == "granted").then_some(true)
            );
            if stage == "granted" {
                assert!(
                    pair.sink
                        .events()
                        .as_slice()
                        .eq(std::slice::from_ref(event)),
                    "unexpected event identity or order"
                );
            }
            let calls = pair.driver.calls();
            assert_eq!(calls.creates, 1);
            assert!(calls.inputs.eq(&inputs), "unexpected driver input sequence");
            assert_eq!(calls.completed, u32::try_from(inputs.len()).unwrap());
            assert_eq!(calls.cancelled + calls.probes, 0);
        }
        assert_eq!(pair.sink.events().len(), 1);
        assert_eq!(pair.sink.returned.load(Ordering::SeqCst), 1);
        assert_eq!(pair.sink.peak.load(Ordering::SeqCst), 1);
        assert_eq!(pair.driver.calls().opens, 4);
        host.shutdown().await;
        pair.assert_rejected();
        let calls = pair.driver.calls();
        assert_eq!((calls.shutdowns, calls.released), (1, 4));
    }
}
