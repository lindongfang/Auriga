//! 在专用测试根模拟返回不兼容版本的节点。桌面仍使用未改动的发行入口。

use super::*;

#[test]
#[ignore = "需要 Windows 桌面与独立的快捷方式测试进程"]
fn npkg_008_protocol_peer() {
    let run = PathBuf::from(std::env::var_os("AURIGA_TEST_NPKG_PEER").expect("private test root"));
    assert!(run.is_absolute());
    let data = if std::env::var_os("AURIGA_TEST_NPKG_INSTALLED").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        // 仅供全新隔离用户的实际快捷方式，无自定义数据根参数。下方排他创建。
        auriga_platform::paths::resolve_os_default_dirs()
            .expect("default directories")
            .0
    } else {
        run.join("isolated")
    };
    fs::create_dir(&data).expect("require fresh root");
    let paths = HostPaths::from_data_dir(&data, data.join("logs")).expect("paths");
    let _lock =
        DirectoryLock::try_acquire(&paths.lock_file, Some("npkg-008")).expect("own data lock");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&paths.data_dir).expect("endpoint");
    let mut listener =
        LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).expect("listen");
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    let (cancel, wait) = std::sync::mpsc::channel();
    let watchdog = std::thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            wait.recv_timeout(Duration::from_secs(20))
        {
            LocalOwnerListener::wake_for_shutdown(&endpoint, &signal);
        }
    });
    fs::write(run.join("ready"), b"1").expect("ready flag");
    let (mut stream, peer) = listener
        .accept_interruptible(&stop)
        .expect("accept")
        .expect("desktop timeout");
    cancel.send(()).expect("cancel timeout");
    watchdog.join().expect("watchdog");
    let ClientFrame::Hello {
        hello,
        device_assertion: None,
    } = read_frame(&mut stream).expect("first frame")
    else {
        panic!("expected local Hello")
    };
    assert_eq!(hello.client_kind, ClientKind::LocalWorkbench);
    assert_eq!(hello.protocol_version, PROTOCOL_VERSION);
    let bytes = encode_frame_bytes(&ServerFrame::Welcome {
        welcome: WelcomeFrame {
            node_id: "test-node".to_owned(),
            protocol_version: PROTOCOL_VERSION + 1,
            product_version: PRODUCT_VERSION.to_owned(),
            granted_scope: AccessScope::LocalOwner,
            accepted_features: vec![],
        },
    })
    .expect("encode");
    stream.write_all(&bytes).expect("send incompatible welcome");
    stream.flush().expect("flush");
    assert_eq!(
        stream
            .read_with_timeout(&mut [0; 1], Duration::from_secs(10))
            .expect("check disconnect"),
        Some(0),
        "unexpected request or timeout"
    );
    fs::write(run.join("hello"), peer.pid.to_string()).expect("peer id");
    let end = Instant::now() + Duration::from_secs(20);
    while !run.join("done").is_file() {
        assert!(Instant::now() < end, "desktop failed to exit");
        std::thread::sleep(Duration::from_millis(25));
    }
}
