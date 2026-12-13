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
