//! DREG-012。首个连接在命令已受理、答复尚不可能发出时放弃读取。
use super::shared_client::{connect, event};
use super::*;
use auriga_client::{Client, Error};
use auriga_protocol::{SessionRenameParams, TimelineEventStamp};
use futures_util::FutureExt as _;

const KEY: &str = "pending-title";
const STREAM: &str = "b-stream";
const SUMMARY: &str = "a-summary";
const DEVICE: &str = "dreg-client";

fn check_client(client: &Client, node: &str, scope: AccessScope) {
    let welcome = client.welcome().expect("handshake");
    assert_eq!(welcome.node_id, node);
    assert_eq!(welcome.granted_scope, scope);
    assert_eq!(client.sent_frames(), 0);
}

async fn open_local(host: &HeadlessHost) -> Client {
    let c = Client::connect_in_process(host.open_in_process_channel(), host.node_id())
        .await
        .expect("owner");
    check_client(&c, host.node_id(), AccessScope::LocalOwner);
    c
}

async fn subscribe(c: &mut Client, sid: &str) {
    c.subscribe(
        "retired".into(),
        SubscriptionTarget::Watch {
            topic: WatchTopic::HostStatus,
        },
    )
    .await
    .unwrap();
    assert!(
        matches!(event(c).await,ServerFrame::WatchUpdate{subscription_id,..} if subscription_id=="retired")
    );
    c.unsubscribe("retired").await.unwrap();
    c.subscribe(
        STREAM.into(),
        SubscriptionTarget::CursorStream {
            stream_id: sid.into(),
            resume_cursor: None,
        },
    )
    .await
    .unwrap();
    c.subscribe(
        SUMMARY.into(),
        SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    )
    .await
    .unwrap();
    loop {
        match event(c).await {
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(rows),
                ..
            } => {
                assert_eq!(subscription_id, SUMMARY);
                assert!(
                    rows.iter()
                        .any(|row| row.session_id == sid && row.title.as_deref() == Some("before"))
                );
                break;
            }
            ServerFrame::StreamReset {
                subscription_id, ..
            } if subscription_id == STREAM => {}
            _ => panic!("unexpected initial frame"),
        }
    }
    assert_eq!(c.sent_frames(), 4);
}

async fn pending_delta(
    c: &mut Client,
    manager: &mut InProcessProtocolClient,
    sid: &str,
) -> TimelineEventStamp {
    subscribe(c, sid).await;
    manager
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.into(),
            text: "synthetic turn".into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .unwrap();
    let mut pending = None;
    loop {
        match event(c).await {
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } => {
                assert_eq!(subscription_id, STREAM);
                assert_eq!(frame.stream_id, sid);
                let previous = pending.replace(frame.stamp);
                if let Some(applied) = previous {
                    assert!(c.applied(STREAM, applied));
                }
                if frame.delta.kind == TimelineItemKind::AssistantMessage
                    && frame.delta.is_complete
                    && (frame.delta.text_delta.is_none()
                        || frame.delta.item_key.ends_with(":turn_end"))
                {
                    let applied = previous.expect("at least two distinct deltas");
                    assert!(frame.stamp.event_seq() > applied.event_seq());
                    eprintln!(
                        "DREG-012 applied={} received={}",
                        applied.event_seq(),
                        frame.stamp.event_seq()
                    );
                    return frame.stamp;
                }
            }
            ServerFrame::WatchUpdate {
                subscription_id, ..
            } if subscription_id == SUMMARY => {}
            ServerFrame::StreamReset {
                subscription_id, ..
            } if subscription_id == STREAM && pending.is_none() => {}
            _ => panic!("unexpected turn frame"),
        }
    }
}

async fn interrupt(
    host: &HeadlessHost,
    c: &mut Client,
    sid: &str,
    subject: &str,
) -> tokio::sync::mpsc::Receiver<&'static str> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let (release, gate) = tokio::sync::oneshot::channel();
    assert!(host.app().observe_test_command(subject, KEY, tx, gate));
    c.command(
        KEY.into(),
        CommandPayload::SessionRename(SessionRenameParams {
            session_id: sid.into(),
            title: Some("after".into()),
        }),
    )
    .await
    .unwrap();
    assert_eq!(c.sent_frames(), 5);
    assert_eq!(rx.recv().await, Some("leader"));
    // next 一旦挂起即持有旧传输，取消读取会释放它。此时业务派发仍由屏障挡住。
    while let Some(frame) = c.next().now_or_never() {
        assert!(
            matches!(frame,Ok(ServerFrame::WatchUpdate{subscription_id,..}) if subscription_id==SUMMARY)
        );
    }
    assert!(c.welcome().is_none());
    assert!(matches!(c.next().await, Err(Error::Closed)));
    release.send(()).unwrap();
    assert_eq!(rx.recv().await, Some("dispatch"));
    while !host
        .control_store()
        .has_persistent_key(subject, KEY, current_unix_secs() * 1000, 86_400_000)
        .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    rx
}

async fn recovered(old: Client, next: Client, sid: &str, last: TimelineEventStamp) -> Client {
    let mut c = old.reconnect(next).await.expect("reconnect");
    assert_eq!(c.sent_frames(), 2);
    let mut replayed = false;
    let mut snapshot = false;
    while !replayed || !snapshot {
        match event(&mut c).await {
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(rows),
                ..
            } if !snapshot => {
                assert_eq!(subscription_id, SUMMARY);
                assert!(
                    rows.iter()
                        .any(|row| row.session_id == sid && row.title.as_deref() == Some("after"))
                );
                snapshot = true;
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if !replayed => {
                assert_eq!(subscription_id, STREAM);
                assert_eq!(frame.stream_id, sid);
                assert_eq!(frame.stamp, last);
                assert!(c.applied(STREAM, frame.stamp));
                replayed = true;
            }
            _ => panic!("unexpected recovery frame"),
        }
    }
    assert_eq!(c.sent_frames(), 2);
    c
}

async fn exercise_recovery(host: &HeadlessHost, other: &HeadlessHost, ws: &Path, remote: bool) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let CommandResponse::SessionCreate(created) = owner
        .send_command(receipts::create(ws, "before"))
        .await
        .unwrap()
    else {
        panic!("session")
    };
    let sid = created.session_id;
    let (addr, spki) = enable_gateway_via_owner(&mut owner).await;
    assert!(addr.ip().is_loopback());
    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: host.node_id(),
    };
    let (key, public, _) = generate_p256_device_material(83);
    let subject = if remote {
        approve_device_via_owner(&mut owner, DEVICE, RemotePeerRole::Client, &public).await;
        "device:dreg-client"
    } else {
        "local:owner"
    };
    let dial = async |id: &str| {
        if !remote {
            return open_local(host).await;
        }
        let c = connect(&endpoint, &key, DEVICE, ClientKind::RemoteSessionClient, id)
            .await
            .expect("loopback");
        check_client(&c, host.node_id(), AccessScope::RemoteClient);
        c
    };
    let mut old = dial("dreg-client-hello-001").await;
    let last = pending_delta(&mut old, &mut owner, &sid).await;
    let mut trace = interrupt(host, &mut old, &sid, subject).await;
    assert_eq!(
        owner.read_summary(&sid).await.title.as_deref(),
        Some("after")
    );
    let same = recovered(old, dial("dreg-client-hello-002").await, &sid, last).await;
    if remote {
        let (relay, public, _) = generate_p256_device_material(84);
        approve_device_via_owner(&mut owner, "dreg-relay", RemotePeerRole::Notifier, &public).await;
        let fresh = connect(
            &endpoint,
            &relay,
            "dreg-relay",
            ClientKind::RemoteNotifierRelay,
            "dreg-relay-hello-003",
        )
        .await
        .unwrap();
        check_client(&fresh, host.node_id(), AccessScope::RemoteNotifier);
        let mut narrowed = same.reconnect(fresh).await.unwrap();
        assert_eq!(narrowed.sent_frames(), 0);
        for (id, command) in extension_access::relay_commands() {
            assert_eq!(
                narrowed.command(id.into(), command).await,
                Err(Error::Denied)
            );
        }
        assert_eq!(
            narrowed
                .subscribe(
                    "read".into(),
                    SubscriptionTarget::CursorStream {
                        stream_id: sid,
                        resume_cursor: None
                    }
                )
                .await,
            Err(Error::Denied)
        );
        assert_eq!(narrowed.sent_frames(), 0);
    } else {
        assert_ne!(host.node_id(), other.node_id());
        let changed = same.reconnect(open_local(other).await).await.unwrap();
        check_client(&changed, other.node_id(), AccessScope::LocalOwner);
    }
    assert!(trace.try_recv().is_err());
    eprintln!(
        "DREG-012 remote={remote} welcome=3 initial=5 dispatch=1 results_read=0 resumed_subscriptions=2 retired=0 replay_commands=0 switched=0"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_012_real_clients_resume_only_applied_cursor_and_keep_unknown_result() {
    let tmp = TempTestDir::new("dreg-other");
    let other = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "dreg-other")).unwrap();
    for remote in [false, true] {
        let root = TempTestDir::new("dreg-recover");
        let work = root.sub("workspace");
        fs::create_dir(&work).unwrap();
        let host =
            HeadlessHost::start(new_host_config(build_test_paths(&root), "dreg-recover")).unwrap();
        let r = tokio::time::timeout(
            Duration::from_secs(25),
            exercise_recovery(&host, &other, &work, remote),
        )
        .await;
        host.shutdown().await;
        r.expect("client handoff");
    }
    other.shutdown().await;
}
