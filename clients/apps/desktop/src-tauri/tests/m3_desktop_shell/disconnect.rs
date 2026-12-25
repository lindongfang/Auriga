//! NPKG-008。在同用户的临时目录用真实本机传输验证未回执断线和回调切换。
//! 仅作为受控的客户端管道测试，不代替普通发行窗口的授权与订阅验收。

use super::*;
use auriga_desktop::desktop::attached_pipe::DisconnectCallback;
use auriga_protocol::CommandOutcome;
use std::sync::mpsc;

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug)]
enum Loss {
    Eof,
    Partial,
    Goodbye,
}

fn send(stream: &mut LocalOwnerStream, frame: &ServerFrame) {
    stream
        .write_all(&encode_frame_bytes(frame).expect("frame"))
        .expect("write");
    stream.flush().expect("flush");
}

fn snapshot(id: &str) -> ServerFrame {
    ServerFrame::WatchUpdate {
        subscription_id: id.into(),
        revision: 1,
        state: WatchState::SessionsSummary(vec![]),
    }
}

fn accept(listener: &mut LocalOwnerListener, early: bool) -> LocalOwnerStream {
    let (mut stream, identity) = listener.accept().expect("peer");
    assert_eq!(identity.pid, std::process::id());
    let ClientFrame::Hello {
        hello,
        device_assertion: None,
    } = read_frame(&mut stream).expect("read Hello")
    else {
        panic!("missing Hello")
    };
    assert_eq!(hello.client_kind, ClientKind::LocalWorkbench);
    assert_eq!(hello.protocol_version, PROTOCOL_VERSION);
    let mut bytes = encode_frame_bytes(&ServerFrame::Welcome {
        welcome: WelcomeFrame {
            node_id: "npkg-008-test-node".into(),
            protocol_version: PROTOCOL_VERSION,
            product_version: "0.0.0-test".into(),
            granted_scope: AccessScope::LocalOwner,
            accepted_features: Vec::new(),
        },
    })
    .expect("welcome");
    if early {
        // 首帧紧接一条测试标记，专门观察回调尚未切换时的缓冲，不算业务订阅实收。
        bytes.extend(encode_frame_bytes(&snapshot("early")).unwrap());
    }
    stream.write_all(&bytes).expect("write welcome");
    stream.flush().expect("welcome flush");
    stream
}

fn lose(mut old: LocalOwnerStream, loss: Loss) {
    let ClientFrame::Command {
        request_id,
        command: CommandPayload::SessionPrompt(prompt),
    } = read_frame(&mut old).expect("pending request")
    else {
        panic!("expected request")
    };
    assert_eq!(request_id, "original");
    assert_eq!(prompt.session_id, "npkg-test");
    let goodbye = ServerFrame::Goodbye {
        reason: DisconnectReason::HostShutdown,
    };
    match loss {
        Loss::Eof => (),
        Loss::Partial => {
            let bytes = encode_frame_bytes(&goodbye).unwrap();
            old.write_all(&bytes[..bytes.len() - 1]).unwrap();
            old.flush().unwrap();
        }
        Loss::Goodbye => send(&mut old, &goodbye),
    }
}

fn restored(mut stream: LocalOwnerStream) {
    let ClientFrame::Subscribe {
        subscription_id,
        target:
            SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
    } = read_frame(&mut stream).expect("watch")
    else {
        panic!("unexpected repeat or other request")
    };
    assert_eq!(subscription_id, "new");
    send(&mut stream, &snapshot("new"));
    let ClientFrame::Command {
        request_id,
        command: CommandPayload::SessionList(_),
    } = read_frame(&mut stream).expect("close check")
    else {
        panic!("unexpected replay")
    };
    send(
        &mut stream,
        &ServerFrame::CommandResult {
            request_id,
            outcome: CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                message: "controlled refusal".into(),
            },
        },
    );
    assert_eq!(
        stream
            .read_with_timeout(&mut [0; 1], LIMIT)
            .expect("desktop close"),
        Some(0)
    );
}

fn roots(root: &TempTestDir) -> (AttachedClientConfig, DirectoryLock, LocalOwnerListener) {
    let data = root.sub("data");
    fs::create_dir_all(&data).unwrap();
    let paths = auriga_desktop::DesktopPaths::from_data_dir(&data, root.sub("logs")).unwrap();
    let lock =
        DirectoryLock::try_acquire(&data.join("host.lock"), Some("npkg-008")).expect("own lock");
    let ep = LocalOwnerEndpoint::for_data_dir(&data).unwrap();
    let listener = LocalOwnerListener::bind(ep, ManagedProcessRegistry::new()).unwrap();
    (AttachedClientConfig::for_paths(paths), lock, listener)
}

fn exercise(loss: Loss) {
    let root = TempTestDir::new("npkg-008-disconnect");
    let (cfg, _lock, mut listener) = roots(&root);
    let confirmed = Arc::new(AtomicBool::new(false));
    let check = Arc::clone(&confirmed);
    let server = std::thread::spawn(move || {
        lose(accept(&mut listener, false), loss);
        let next = accept(&mut listener, true);
        assert!(check.load(Ordering::Acquire));
        restored(next);
    });
    let (offline, notices) = mpsc::channel();
    let notify: DisconnectCallback = Arc::new(move |reason| offline.send(reason).unwrap());
    let client = AttachedOwnerClient::connect_or_spawn(&cfg, Some(Arc::clone(&notify)))
        .expect("first client");
    let slot = DesktopClientSlot::new(cfg, Arc::new(client), Some(notify));
    let old = slot.current();
    let guard = DesktopCloseController::default();
    let (tx, rx) = mpsc::channel();
    slot.attach_frame_callback_once(Arc::new(move |frame| tx.send(frame).unwrap()));
    old.send_frame(ClientFrame::Command {
        request_id: "original".into(),
        command: CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: "npkg-test".into(),
            text: "synthetic-pending".into(),
            turn_options: BTreeMap::new(),
            attachment_blob_ids: vec![],
            effort: None,
        }),
    })
    .unwrap();

    let reason = notices.recv_timeout(LIMIT).unwrap();
    assert!(!reason.is_empty() && old.is_disconnected());
    if matches!(loss, Loss::Goodbye) {
        assert!(matches!(
            rx.recv_timeout(LIMIT).unwrap(),
            ServerFrame::Goodbye {
                reason: DisconnectReason::HostShutdown
            }
        ));
        assert!(reason.contains("告别"));
    } else {
        assert!(!reason.contains("告别"));
    }
    assert!(rx.try_recv().is_err());
    assert_eq!(
        guard.evaluate_close_request(&old, LIMIT),
        CloseRequestDecision::AllowClose
    );
    assert!(
        old.send_frame(ClientFrame::Unsubscribe {
            subscription_id: "abandoned".into()
        })
        .is_err()
    );
    assert!(notices.recv_timeout(Duration::from_millis(150)).is_err());
    assert!(Arc::ptr_eq(&old, &slot.current()));
    confirmed.store(true, Ordering::Release);
    let boot = slot.reconnect().expect("explicit reconnect");
    assert_eq!(boot.node_id, "npkg-008-test-node");
    assert!(boot.connected && boot.granted_scope == "local_owner");
    assert!(
        matches!(rx.recv_timeout(LIMIT).unwrap(),ServerFrame::WatchUpdate { subscription_id,.. } if subscription_id=="early")
    );
    let new = slot.current();
    assert!(!Arc::ptr_eq(&old, &new));
    new.send_frame(ClientFrame::Subscribe {
        subscription_id: "new".into(),
        target: SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    })
    .unwrap();
    assert!(
        matches!(rx.recv_timeout(LIMIT).unwrap(),ServerFrame::WatchUpdate { subscription_id,.. } if subscription_id=="new")
    );
    assert_eq!(
        guard.evaluate_close_request(&new, LIMIT),
        CloseRequestDecision::AllowClose
    );
    new.close_client();
    server.join().unwrap();
    assert!(notices.try_recv().is_err() && rx.try_recv().is_err());
    println!(
        "NPKG-008 {loss:?} pending=1 retransmissions=0 disconnect=1 early=1 new=1 guardError=allowed"
    );
}

#[test]
fn npkg_008_late_callback_finishes_before_slot_switch() {
    let root = TempTestDir::new("npkg-008-late");
    let (cfg, _lock, mut listener) = roots(&root);
    let server = std::thread::spawn(move || {
        let mut old = accept(&mut listener, false);
        let ClientFrame::Subscribe {
            subscription_id, ..
        } = read_frame(&mut old).expect("watch")
        else {
            panic!("expected watch")
        };
        send(&mut old, &snapshot(&subscription_id));
        assert_eq!(
            old.read_with_timeout(&mut [0; 1], LIMIT)
                .expect("close old"),
            Some(0)
        );
        drop(old);
        let mut new = accept(&mut listener, true);
        assert_eq!(
            new.read_with_timeout(&mut [0; 1], LIMIT)
                .expect("close new"),
            Some(0)
        );
    });
    let old = Arc::new(AttachedOwnerClient::connect_or_spawn(&cfg, None).expect("connect"));
    let slot = Arc::new(DesktopClientSlot::new(cfg, Arc::clone(&old), None));
    let (release, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let (completed, events) = mpsc::channel();
    let (started, pause) = mpsc::channel();
    slot.attach_frame_callback_once(Arc::new(move |frame| {
        let ServerFrame::WatchUpdate {
            subscription_id, ..
        } = frame
        else {
            panic!("unexpected frame")
        };
        if subscription_id == "old" {
            started.send(()).unwrap();
            gate.lock().unwrap().recv_timeout(LIMIT).unwrap();
        }
        completed.send(subscription_id).unwrap();
    }));
    old.send_frame(ClientFrame::Subscribe {
        subscription_id: "old".into(),
        target: SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    })
    .unwrap();
    pause.recv_timeout(LIMIT).expect("callback entered");
    let worker = Arc::clone(&slot);
    let switching = std::thread::spawn(move || worker.reconnect().expect("new handshake"));
    let clock = Instant::now();
    while !old.is_disconnected() {
        assert!(clock.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!switching.is_finished() && Arc::ptr_eq(&old, &slot.current()));
    release.send(()).unwrap();
    assert_eq!(events.recv_timeout(LIMIT).unwrap(), "old");
    assert!(switching.join().unwrap().connected);
    assert!(!Arc::ptr_eq(&old, &slot.current()));
    assert_eq!(events.recv_timeout(LIMIT).unwrap(), "early");
    slot.current().close_client();
    server.join().unwrap();
    assert!(events.try_recv().is_err());
    println!("NPKG-008 stalledCallback=joined oldBeforeNew=true");
}

#[test]
fn npkg_008_pending_eof_partial_and_shutdown_do_not_replay() {
    for loss in [Loss::Eof, Loss::Partial, Loss::Goodbye] {
        exercise(loss);
    }
}
