//! 默认配置的真实本机通道时序，只在单元测试构建中记录重试点。

use super::*;
use std::cell::RefCell;
use std::fs;
use std::io::Write as _;

use auriga_platform::ipc::LocalOwnerListener;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::WelcomeFrame;
use auriga_protocol::codec::{encode_frame_bytes, read_frame};

type Sample = (&'static str, Instant, Duration);
thread_local! {
    static TRACE: RefCell<Vec<Sample>> = const {RefCell::new(Vec::new())};
}

pub(super) fn note(phase: &'static str, duration: Duration) {
    TRACE.with_borrow_mut(|samples| samples.push((phase, Instant::now(), duration)));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Peer {
    Ready,
    Delayed,
    LateWelcome,
    AdminOnly,
    NewProtocol,
    NoListener,
}
impl Peer {
    fn delay(self) -> Duration {
        match self {
            Self::Delayed => Duration::from_millis(1200),
            Self::LateWelcome => Duration::from_millis(3800),
            _ => Duration::ZERO,
        }
    }
}

fn listen(ep: &LocalOwnerEndpoint) -> LocalOwnerListener {
    LocalOwnerListener::bind(ep.clone(), ManagedProcessRegistry::new()).expect("bind")
}

fn serve(
    peer: Peer,
    ep: &LocalOwnerEndpoint,
    stop: &AtomicBool,
    ready: Option<LocalOwnerListener>,
) -> (Instant, Instant) {
    let mut listener = ready.unwrap_or_else(|| {
        std::thread::sleep(peer.delay());
        listen(ep)
    });
    let (mut stream, identity) = listener
        .accept_interruptible(stop)
        .expect("accept")
        .expect("connection");
    assert_eq!(identity.pid, std::process::id());
    let ClientFrame::Hello {
        hello,
        device_assertion: None,
    } = read_frame(&mut stream).expect("Hello")
    else {
        panic!("expected local Hello")
    };
    let received = Instant::now();
    assert_eq!(hello.client_kind, ClientKind::LocalWorkbench);
    assert_eq!(hello.protocol_version, PROTOCOL_VERSION);

    if peer == Peer::LateWelcome {
        std::thread::sleep(Duration::from_millis(2200));
    }
    let response = encode_frame_bytes(&ServerFrame::Welcome {
        welcome: WelcomeFrame {
            node_id: "test-attachment".to_owned(),
            product_version: "0.0.0-test".to_owned(),
            protocol_version: PROTOCOL_VERSION + u32::from(peer == Peer::NewProtocol),
            granted_scope: if peer == Peer::AdminOnly {
                AccessScope::LocalAdmin
            } else {
                AccessScope::LocalOwner
            },
            accepted_features: vec![],
        },
    })
    .expect("encode");
    let sent = Instant::now();
    let result = stream.write_all(&response).and_then(|()| stream.flush());
    if peer != Peer::LateWelcome {
        result.expect("Welcome");
    }
    if !matches!(peer, Peer::Ready | Peer::Delayed | Peer::LateWelcome) {
        assert_eq!(
            stream
                .read_with_timeout(&mut [0; 1], Duration::from_secs(2))
                .expect("disconnect"),
            Some(0),
            "unexpected business bytes or timeout"
        );
    }
    (received, sent)
}

fn timings(peer: Peer, start: Instant, end: Instant, wire: Option<(Instant, Instant)>) {
    let trace = TRACE.take();
    let offset = |time: Instant| time.duration_since(start).as_micros();
    let count = |label| trace.iter().filter(|(key, _, _)| *key == label).count();
    eprintln!(
        "peer={peer:?} offsetUs={:?} wireHelloWelcomeUs={:?} totalUs={}",
        trace
            .iter()
            .map(|(key, t, budget)| (*key, offset(*t), budget.as_micros()))
            .collect::<Vec<_>>(),
        wire.map(|(hello, welcome)| (offset(hello), offset(welcome))),
        offset(end)
    );
    assert_eq!(trace[0].0, "enter");
    assert_eq!(trace[1].0, "search");
    assert_eq!(trace[2].0, "attempt");
    assert_eq!(count("spawn"), 0);
    assert_eq!(count("connected"), usize::from(wire.is_some()));
    if peer.delay().is_zero() && wire.is_some() {
        assert_eq!(count("attempt"), 1);
        assert_eq!(count("held"), 0);
    } else {
        assert_eq!(trace[3].0, "held");
        assert_eq!(count("held"), 1);
        let waits: Vec<_> = trace.iter().filter(|(k, _, _)| *k == "wait").collect();
        assert!(waits.len() > 3);
        for (i, (_, _, wait)) in waits.iter().enumerate() {
            let planned = Duration::from_millis([25, 50, 75][i.min(2)]);
            if i + 1 == waits.len() && peer == Peer::NoListener {
                assert!(*wait <= planned);
            } else {
                assert_eq!(*wait, planned);
            }
        }
    }
    if let Some((hello, sent)) = wire {
        assert!(hello >= start + peer.delay().saturating_sub(Duration::from_millis(100)));
        if peer == Peer::LateWelcome {
            assert!(end >= start + Duration::from_millis(4900) && end < sent);
        } else {
            assert!(end >= sent);
        }
    } else {
        assert!(end >= start + Duration::from_secs(5));
        assert!(end < start + Duration::from_secs(7));
    }
}

fn check(peer: Peer) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let data = std::env::temp_dir().join(format!("auri-attach-{}-{nonce}", std::process::id()));
    fs::create_dir(&data).expect("fresh root");
    let paths = DesktopPaths::from_data_dir(&data, data.join("logs")).expect("paths");
    let lock = DirectoryLock::try_acquire(&paths.lock_file, Some("test-held")).expect("own lock");
    let config = AttachedClientConfig::for_paths(paths.clone());
    assert_eq!(config.attach_deadline, Duration::from_secs(5));
    let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("endpoint");
    let ready = (peer.delay().is_zero() && peer != Peer::NoListener).then(|| listen(&endpoint));
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let server = (peer != Peer::NoListener)
            .then(|| scope.spawn(|| serve(peer, &endpoint, &stop, ready)));
        TRACE.take();
        let start = Instant::now();
        let res = AttachedOwnerClient::connect_or_spawn(&config, None);
        let end = Instant::now();
        if res.is_err() && server.is_some() {
            LocalOwnerListener::wake_for_shutdown(&endpoint, &stop);
        }
        let wire = server.map(|handle| handle.join().expect("complete peer"));
        timings(peer, start, end, wire);
        match peer {
            Peer::Ready | Peer::Delayed => {
                let client = res.expect("accept same protocol");
                assert_eq!(client.product_version, "0.0.0-test");
                assert_eq!(client.granted_scope, AccessScope::LocalOwner);
                client.close_client();
            }
            _ => assert!(res.is_err(), "rejection expected"),
        }
    });
    let meta = DirectoryLock::metadata_path(&paths.lock_file);
    assert_eq!(fs::read_to_string(&meta).expect("metadata"), "test-held");
    assert!(matches!(
        DirectoryLock::try_acquire(&paths.lock_file, None),
        Err(PlatformError::LockContention { .. })
    ));
    drop(lock);
    if meta.exists() {
        fs::remove_file(meta).expect("remove test metadata");
    }
    fs::remove_file(&paths.lock_file).expect("remove released test lock");
    fs::remove_dir(&data).expect("remove empty root");
}

#[test]
fn npkg_008_default_connection_and_handshake_budget() {
    for peer in [
        Peer::Ready,
        Peer::AdminOnly,
        Peer::NewProtocol,
        Peer::Delayed,
        Peer::LateWelcome,
        Peer::NoListener,
    ] {
        check(peer);
    }
}
