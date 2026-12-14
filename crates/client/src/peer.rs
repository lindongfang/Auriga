use crate::{
    Client, Error,
    local::{self, LocalOwnerEndpoint, LocalOwnerStream},
};
use auriga_platform::{ipc::LocalOwnerListener, process::ManagedProcessRegistry};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, ContractErrorCategory,
    DisconnectReason, EmptyCommandParams, PROTOCOL_VERSION, ServerFrame, StreamLaggedNotice,
    StreamResumeCursor, SubscriptionTarget, TimelineEventStamp, TimelineGeneration, WatchState,
    WatchTopic, WelcomeFrame,
    codec::{encode_frame_bytes, read_frame},
};
use std::io::Read as _;
use std::{
    io::Write,
    num::NonZeroU64,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

fn pair(node: &str, scope: AccessScope) -> (Client, LocalOwnerStream) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let endpoint = LocalOwnerEndpoint::from_tag(&format!(
        "cl-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
    .expect("endpoint");
    let mut listener =
        LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).expect("bind");
    let kind = if scope == AccessScope::LocalOwner {
        ClientKind::LocalWorkbench
    } else {
        ClientKind::LocalAdminCli
    };
    let welcome = WelcomeFrame {
        node_id: node.into(),
        protocol_version: PROTOCOL_VERSION,
        product_version: "test".into(),
        granted_scope: scope,
        accepted_features: vec![],
    };
    let thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        assert!(
            matches!(recv(&mut stream),ClientFrame::Hello{hello,device_assertion:None}if hello.client_kind==kind)
        );
        send(&mut stream, &ServerFrame::Welcome { welcome });
        stream
    });
    let stream = LocalOwnerStream::connect(&endpoint).expect("open");
    let c = local::handshake(stream, kind, Some(node), Duration::from_secs(3)).expect("handshake");
    (Client::from(c), thread.join().expect("server"))
}
fn recv(s: &mut LocalOwnerStream) -> ClientFrame {
    let mut first = [0; 1];
    assert_eq!(
        s.read_with_timeout(&mut first, Duration::from_secs(2))
            .expect("read"),
        Some(1)
    );

    read_frame(&mut first.as_slice().chain(s)).expect("request")
}
fn send(s: &mut LocalOwnerStream, f: &ServerFrame) {
    s.write_all(&encode_frame_bytes(f).expect("encode"))
        .expect("reply");
}
fn watch() -> SubscriptionTarget {
    SubscriptionTarget::Watch {
        topic: WatchTopic::SessionsSummary,
    }
}
fn command() -> CommandPayload {
    CommandPayload::HostShutdown(EmptyCommandParams {})
}
fn outcome(id: &str) -> ServerFrame {
    ServerFrame::CommandResult {
        request_id: id.into(),
        outcome: CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            message: String::new(),
        },
    }
}
async fn next(c: &mut Client) -> ServerFrame {
    tokio::time::timeout(Duration::from_secs(3), c.next())
        .await
        .expect("timeout")
        .expect("event")
}
fn update(revision: u64) -> ServerFrame {
    ServerFrame::WatchUpdate {
        subscription_id: "good".into(),
        state: WatchState::SessionsSummary(vec![]),
        revision,
    }
}

#[tokio::test]
async fn recovery_over_real_frames() {
    let (mut c, mut s) = pair("a", AccessScope::LocalOwner);
    for id in ["one", "two", "cancel", "pending"] {
        c.command(id.into(), command()).await.expect("command");
        assert!(matches!(recv(&mut s),ClientFrame::Command{request_id,..}if request_id==id));
    }
    assert!(c.cancel_wait("cancel"));
    for id in ["good", "bad", "limit", "removed"] {
        c.subscribe(id.into(), watch()).await.expect("sub");
        assert!(
            matches!(recv(&mut s),ClientFrame::Subscribe{subscription_id,..}if subscription_id==id)
        );
    }
    c.unsubscribe("removed").await.expect("remove");
    assert!(matches!(recv(&mut s), ClientFrame::Unsubscribe { .. }));
    send(&mut s, &outcome("cancel"));
    send(&mut s, &outcome("unknown"));
    send(&mut s, &outcome("two"));
    send(&mut s, &outcome("two"));
    send(
        &mut s,
        &ServerFrame::WatchUpdate {
            subscription_id: "removed".into(),
            state: WatchState::SessionsSummary(vec![]),
            revision: 1,
        },
    );
    send(&mut s, &update(10));
    assert_eq!(next(&mut c).await, outcome("two"));
    assert_eq!(next(&mut c).await, update(10));
    for (id, category) in [
        ("bad", ContractErrorCategory::Unauthorized),
        ("limit", ContractErrorCategory::InvalidRequest),
    ] {
        let f = ServerFrame::SubscriptionRejected {
            subscription_id: id.into(),
            category,
            message: String::new(),
        };
        send(&mut s, &f);
        assert_eq!(next(&mut c).await, f);
    }
    send(&mut s, &outcome("one"));
    assert_eq!(next(&mut c).await, outcome("one"));
    drop(s);
    assert_eq!(c.next().await, Err(Error::Closed));
    assert!(c.welcome().is_none());
    assert!(!c.cancel_wait("pending"));
    for (node, scope, count) in [
        ("a", AccessScope::LocalOwner, 1),
        ("b", AccessScope::LocalOwner, 0),
        ("b", AccessScope::LocalAdmin, 0),
    ] {
        let (fresh, mut peer) = pair(node, scope);
        c = c.reconnect(fresh).await.expect("resume");
        assert_eq!(c.sent_frames(), count);
        if count == 1 {
            assert_eq!(
                recv(&mut peer),
                ClientFrame::Subscribe {
                    subscription_id: "good".into(),
                    target: watch()
                }
            );
            send(&mut peer, &update(1));
            assert_eq!(next(&mut c).await, update(1));
        } else if scope == AccessScope::LocalOwner {
            c.subscribe("good".into(), watch()).await.expect("sub");
        }
    }
}

#[test]
fn stopped_reader_cannot_hold_cancelled_writer() {
    let (mut c, mut peer) = pair("blocked", AccessScope::LocalOwner);
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            let timeout = tokio::time::timeout(Duration::from_millis(150), async {
                for i in 0..64 {
                    c.command(format!("{i}{}", "x".repeat(190_000)), command())
                        .await
                        .expect("send");
                }
            })
            .await;
            assert!(timeout.is_err());
            assert!(c.welcome().is_none());
        });
        drop(runtime);
        tx.send(()).expect("notify");
    });
    // 对端保持停读，运行时必须能回收已取消写任务。
    rx.recv_timeout(Duration::from_secs(2))
        .expect("writer must exit before peer reads");
    thread.join().expect("writer");
    let start = Instant::now();
    let mut buf = vec![0; 65536];
    loop {
        assert!(start.elapsed() < Duration::from_secs(1));
        match peer.read_with_timeout(&mut buf, Duration::from_millis(50)) {
            Ok(Some(0)) | Err(_) => break,
            _ => {}
        }
    }
}

fn cursor(id: &str, resume_cursor: Option<StreamResumeCursor>) -> SubscriptionTarget {
    SubscriptionTarget::CursorStream {
        stream_id: id.into(),
        resume_cursor,
    }
}
fn stamp(g: TimelineGeneration, n: u64) -> TimelineEventStamp {
    TimelineEventStamp::try_new_anchor(g, NonZeroU64::new(n).expect("seq")).expect("stamp")
}
fn delta(id: &str, g: TimelineGeneration, n: u64) -> ServerFrame {
    ServerFrame::StreamDelta {
        subscription_id: id.into(),
        frame: auriga_protocol::CursorStreamFrame {
            stream_id: id.into(),
            stamp: stamp(g, n),
            merge_mode: auriga_protocol::DeltaMergeMode::Append,
            coalesced: false,
            delta: serde_json::from_str(
                r#"{"itemKey":"k","kind":"assistant_message","turnIndex":0,"isComplete":false}"#,
            )
            .expect("delta"),
        },
    }
}
#[tokio::test]
async fn independent_applied_positions() {
    let (mut c, mut s) = pair("a", AccessScope::LocalOwner);
    let g = TimelineGeneration::new(1, 1);
    let h = TimelineGeneration::new(1, 2);
    for id in ["x", "y"] {
        c.subscribe(id.into(), cursor(id, None))
            .await
            .expect("subscribe");
        assert_eq!(
            recv(&mut s),
            ClientFrame::Subscribe {
                subscription_id: id.into(),
                target: cursor(id, None)
            }
        );
    }
    for n in [2, 5, 5, 3, 9] {
        send(&mut s, &delta("x", g, n));
    }
    for n in [2, 5, 9] {
        assert_eq!(next(&mut c).await, delta("x", g, n));
    }
    assert!(c.applied("x", stamp(g, 5)));
    assert!(!c.applied("y", stamp(g, 5)));
    let (mut c, mut peer) = reconnect_without_replay(c, s).await;
    let pos = |generation, last_event_seq| {
        Some(StreamResumeCursor {
            generation,
            last_event_seq,
        })
    };
    assert_eq!(
        recv(&mut peer),
        ClientFrame::Subscribe {
            subscription_id: "x".into(),
            target: cursor("x", pos(g, 5))
        }
    );
    assert_eq!(
        recv(&mut peer),
        ClientFrame::Subscribe {
            subscription_id: "y".into(),
            target: cursor("y", None)
        }
    );
    let reset = ServerFrame::StreamReset {
        subscription_id: "x".into(),
        generation: h,
    };
    send(&mut peer, &delta("x", g, 9));
    send(&mut peer, &reset);
    assert_eq!(next(&mut c).await, delta("x", g, 9));
    assert_eq!(next(&mut c).await, reset);
    assert!(!c.applied("x", stamp(g, 9)));
    send(&mut peer, &delta("x", h, 1));
    assert_eq!(next(&mut c).await, delta("x", h, 1));
    assert!(c.applied("x", stamp(h, 1)));
    let lag = ServerFrame::StreamLagged {
        subscription_id: "x".into(),
        notice: StreamLaggedNotice {
            generation: h,
            watermark_event_seq: 100,
        },
    };
    send(&mut peer, &lag);
    assert_eq!(next(&mut c).await, lag);
    let (fresh, mut peer) = pair("a", AccessScope::LocalOwner);
    let mut c = c.reconnect(fresh).await.expect("resume");
    assert_eq!(c.sent_frames(), 1);
    assert_eq!(
        recv(&mut peer),
        ClientFrame::Subscribe {
            subscription_id: "y".into(),
            target: cursor("y", None)
        }
    );
    c.subscribe("new".into(), cursor("x", pos(h, 42)))
        .await
        .expect("page");
    assert_eq!(
        recv(&mut peer),
        ClientFrame::Subscribe {
            subscription_id: "new".into(),
            target: cursor("x", pos(h, 42))
        }
    );
    send(
        &mut peer,
        &ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked,
        },
    );
    assert_eq!(
        c.next().await,
        Err(Error::Goodbye(DisconnectReason::DeviceRevoked))
    );
    assert_eq!(c.command("no".into(), command()).await, Err(Error::Closed));
    let (fresh, _peer) = pair("a", AccessScope::LocalOwner);
    assert_eq!(c.reconnect(fresh).await.expect("resume").sent_frames(), 0);
}

async fn reconnect_without_replay(
    mut c: Client,
    mut s: LocalOwnerStream,
) -> (Client, LocalOwnerStream) {
    c.command("unconfirmed".into(), command())
        .await
        .expect("command");
    assert!(
        matches!(recv(&mut s),ClientFrame::Command{request_id,..} if request_id=="unconfirmed")
    );
    drop(s);
    assert_eq!(c.next().await, Err(Error::Closed));
    let (fresh, peer) = pair("a", AccessScope::LocalOwner);
    let c = c.reconnect(fresh).await.expect("resume");
    assert_eq!(
        c.sent_frames(),
        2,
        "only the two subscriptions may be replayed"
    );
    (c, peer)
}

#[tokio::test]
async fn oversized_command_is_rejected_before_writing() {
    let (mut c, mut server) = pair("a", AccessScope::LocalOwner);
    assert_eq!(
        c.command(
            "x".repeat(auriga_protocol::MAX_CONTROL_FRAME_BYTES),
            command()
        )
        .await,
        Err(Error::NotSent)
    );
    assert!(
        c.welcome().is_some(),
        "local rejection must preserve the connection"
    );
    assert_eq!(c.identifier_usage().count, 0);
    c.command("next".into(), command()).await.expect("valid");
    assert!(matches!(recv(&mut server),ClientFrame::Command{request_id,..} if request_id=="next"));
}
#[tokio::test]
async fn shared_budget_keeps_history_but_allows_finishing() {
    use crate::{IdentifierBudget, IdentifierUsage};
    for (count, bytes) in [(Some(2), Some(6)), (Some(2), None), (None, Some(6))] {
        let (mut c, mut s) = pair("a", AccessScope::LocalOwner);
        c.set_identifier_budget(IdentifierBudget {
            max_count: count,
            max_bytes: bytes,
        })
        .expect("budget");
        c.command("甲".into(), command()).await.expect("command");
        c.subscribe("甲".into(), watch()).await.expect("watch");
        assert!(matches!(recv(&mut s), ClientFrame::Command { .. }));
        assert!(matches!(recv(&mut s), ClientFrame::Subscribe { .. }));
        assert_eq!(
            c.command("x".into(), command()).await,
            Err(Error::BudgetExceeded)
        );
        assert_eq!(
            c.subscribe("x".into(), watch()).await,
            Err(Error::BudgetExceeded)
        );
        send(&mut s, &outcome("甲"));
        assert_eq!(next(&mut c).await, outcome("甲"));
        c.unsubscribe("甲").await.expect("unsubscribe");
        assert!(matches!(recv(&mut s), ClientFrame::Unsubscribe { .. }));
        assert_eq!(
            c.command("甲".into(), command()).await,
            Err(Error::Duplicate)
        );
        assert_eq!(
            c.subscribe("甲".into(), watch()).await,
            Err(Error::Duplicate)
        );
        assert_eq!(c.identifier_usage(), IdentifierUsage { count: 2, bytes: 6 });
        assert_eq!(c.sent_frames(), 3);
    }
}

#[tokio::test]
async fn reconnect_preflights_all_authorized_subscriptions() {
    use crate::IdentifierBudget;
    for (count, bytes) in [(0, 0), (1, 6), (2, 5), (2, 6), (3, 7)] {
        let (mut old, mut peer) = pair("a", AccessScope::LocalOwner);
        old.command("a".into(), command()).await.expect("command");
        recv(&mut peer);
        assert!(old.cancel_wait("a"));
        assert_eq!(
            old.command("a".into(), command()).await,
            Err(Error::Duplicate)
        );
        for id in ["甲", "乙"] {
            old.subscribe(id.into(), watch()).await.expect("watch");
            recv(&mut peer);
        }
        let (mut fresh, mut server) = pair("a", AccessScope::LocalOwner);
        fresh
            .set_identifier_budget(IdentifierBudget {
                max_count: Some(count),
                max_bytes: Some(bytes),
            })
            .expect("budget");
        let result = old.reconnect(fresh).await;
        if count < 2 || bytes < 6 {
            assert!(matches!(result, Err(Error::BudgetExceeded)));
            let mut buf = [0u8; 4];
            assert!(matches!(
                server.read_with_timeout(&mut buf, Duration::from_secs(1)),
                Ok(Some(0)) | Err(_)
            ));
        } else {
            let mut c = result.expect("resume");
            assert_eq!(c.identifier_usage().bytes, 6);
            assert_eq!(c.sent_frames(), 2);
            if count > 2 {
                c.command("a".into(), command()).await.expect("fresh id");
            }
        }
    }
}

#[tokio::test]
async fn malformed_reply_while_waiting_is_protocol_failure() {
    let (mut c, mut peer) = pair("a", AccessScope::LocalOwner);
    c.command("q".into(), command()).await.expect("sent");
    recv(&mut peer);
    peer.write_all(&[0, 0, 0, 1, b'{']).expect("invalid");
    assert_eq!(c.next().await, Err(Error::Protocol));
    assert!(c.welcome().is_none());
}

#[tokio::test]
async fn reduced_scope_only_charges_the_remaining_watch() {
    let (mut old, mut peer) = pair("a", AccessScope::LocalOwner);
    let host = SubscriptionTarget::Watch {
        topic: WatchTopic::HostStatus,
    };
    for (id, target) in [("x", watch()), ("y", host.clone())] {
        old.subscribe(id.into(), target).await.expect("subscribe");
        recv(&mut peer);
    }
    let (mut fresh, mut server) = pair("a", AccessScope::LocalAdmin);
    fresh
        .set_identifier_budget(crate::IdentifierBudget {
            max_count: Some(1),
            max_bytes: Some(1),
        })
        .expect("budget");
    let c = old.reconnect(fresh).await.expect("resume");
    assert_eq!(c.identifier_usage().count, 1);
    assert_eq!(c.sent_frames(), 1);
    assert_eq!(
        recv(&mut server),
        ClientFrame::Subscribe {
            subscription_id: "y".into(),
            target: host
        }
    );
}
