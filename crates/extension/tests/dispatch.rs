#![cfg(feature = "runtime")]
use auriga_extension::{
    api::{API_VERSION, Declaration, Event, Kind, Receipt, Reception, Subscriber},
    runtime::{Delivery, Outbox, Registry, Rejection},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

struct Probe(&'static str, u16, Arc<Notify>);
impl Subscriber for Probe {
    fn declaration(&self) -> Declaration {
        Declaration {
            id: self.0.into(),
            api_version: self.1,
            version: "1".into(),
            subscriptions: vec![Kind::TurnCompleted],
        }
    }
    fn receive(&self, _event: Event) -> Reception {
        self.2.notify_one();
        match self.0 {
            "slow" => Box::pin(std::future::pending()),
            "panic" => Box::pin(async { panic!("isolated test failure") }),
            _ => Box::pin(std::future::ready(Receipt::Accepted)),
        }
    }
}
#[test]
fn roext_002_validation() {
    let mut registry = Registry::default();
    let probe = |name, v| Arc::new(Probe(name, v, Arc::default()));
    for name in [
        "",
        "BAD",
        "bad/id",
        "01234567890123456789012345678901234567890123456789012345678901234",
    ] {
        assert_eq!(registry.register(probe(name, 1)), Err(Rejection::Invalid));
    }
    for v in [0, 2] {
        assert_eq!(
            registry.register(probe("a", v)),
            Err(Rejection::Incompatible)
        );
    }
    registry.register(probe("a", API_VERSION)).unwrap();
    assert_eq!(registry.register(probe("a", 1)), Err(Rejection::Duplicate));
    assert_eq!(registry.declarations().count(), 1);
}

#[derive(Default)]
struct Source {
    accepted: AtomicUsize,
    failed: AtomicUsize,
    cancel: CancellationToken,
    slow: AtomicUsize,
}
impl Outbox for Source {
    fn next(&self, id: &str) -> Option<Delivery> {
        if id == "slow" && self.cancel.is_cancelled() {
            return None;
        }
        if id == "panic" && self.failed.load(Ordering::SeqCst) > 0 {
            return None;
        }
        if id == "fast" && self.accepted.load(Ordering::SeqCst) > 0 {
            return None;
        }
        Some(Delivery {
            event: Event {
                id: "same".into(),
                kind: Kind::TurnCompleted,
            },
            epoch: 1,
            cancelled: if id == "slow" {
                self.cancel.child_token()
            } else {
                CancellationToken::new()
            },
        })
    }
    fn finish(&self, id: &str, item: &Delivery, accepted: bool) -> bool {
        assert_eq!(item.event.id, "same");
        match id {
            "fast" => {
                assert!(accepted);
                self.accepted.fetch_add(1, Ordering::SeqCst);
            }
            "slow" => {
                assert!(!accepted);
                self.slow.fetch_add(1, Ordering::SeqCst);
            }
            _ => {
                assert!(!accepted);
                self.failed.fetch_add(1, Ordering::SeqCst);
            }
        }
        true
    }
}
#[tokio::test]
async fn roext_005_008_cancel_timeout_and_panic_are_isolated() {
    let mut registry = Registry::default();
    let started = Arc::new(Notify::new());
    for name in ["slow", "fast", "panic"] {
        registry
            .register(Arc::new(Probe(
                name,
                1,
                if name == "slow" {
                    started.clone()
                } else {
                    Arc::default()
                },
            )))
            .unwrap();
    }
    let src = Arc::new(Source::default());
    let db: Arc<dyn Outbox> = src.clone();
    let stop = CancellationToken::new();
    let tasks = registry.start(&db, &Arc::default(), &stop);
    tokio::time::timeout(Duration::from_secs(10), async {
        started.notified().await;
        while src.accepted.load(Ordering::SeqCst) != 1 || src.failed.load(Ordering::SeqCst) != 1 {
            tokio::task::yield_now().await;
        }
        assert_eq!(src.slow.load(Ordering::SeqCst), 0);
        started.notified().await;
        assert_eq!(src.slow.load(Ordering::SeqCst), 1);
        src.cancel.cancel();
        stop.cancel();
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(src.slow.load(Ordering::SeqCst), 1);
    })
    .await
    .unwrap();
}
