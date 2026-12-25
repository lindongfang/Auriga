//! 用受管的测试启动器调用真正的 setsid 自举。仅在新建的测试根运行，节点独立限时退出。
use super::*;
use auriga_platform::ipc::read_exact_with_timeout;
use auriga_platform::process::spawn_detached_daemon;
use std::ffi::OsString;

fn helper_args(name: &str) -> Vec<OsString> {
    vec![
        "--ignored".into(),
        "--exact".into(),
        format!("startup::guard::unix::{name}").into(),
    ]
}

// 仅接受由本测试创建且作为子进程工作目录的临时根。保持与启动器相同的端点派生路径。
fn helper_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap();
    let name = cwd.file_name().unwrap();
    assert!(
        name.to_str()
            .unwrap()
            .starts_with("auriga-node-desk003-detached-")
    );
    let root = std::env::temp_dir().join(name);
    assert!(fs::canonicalize(&root).is_ok_and(|path| path == cwd));
    root
}

#[test]
#[ignore = "仅由隔离的脱组测试启动，工作目录为本轮测试根"]
fn launcher() {
    let root = helper_root();
    let mut child = spawn_detached_daemon(&std::env::current_exe().unwrap(), &helper_args("owner"))
        .expect("detached test node");
    assert!(
        child.try_wait().unwrap().is_none(),
        "detached node exited early"
    );
    fs::write(root.join("pid"), child.id().to_string()).unwrap();
}

fn receive(stream: &mut LocalOwnerStream, stop: &AtomicBool) -> Option<ClientFrame> {
    let mut header = [0; 4];
    read_exact_with_timeout(stream, &mut header, LIMIT, stop).ok()?;
    let size = usize::try_from(u32::from_be_bytes(header)).ok()?;
    if size > OUTPUT_LIMIT {
        return None;
    }
    let mut bytes = vec![0; size];
    read_exact_with_timeout(stream, &mut bytes, LIMIT, stop).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[test]
#[ignore = "由测试启动器脱组自举，独立限时退出"]
fn owner() {
    let root = helper_root();
    let mode = fs::read_to_string(root.join("mode")).unwrap();
    let data = root.join("data");
    let _lock = DirectoryLock::try_acquire(&data.join("host.lock"), None).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let timer = Arc::clone(&stop);
    let release = root.join("release");
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end && !release.exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        timer.store(true, Ordering::Release);
    });
    fs::write(root.join("locked"), []).unwrap();
    if mode == "locked" {
        while !stop.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    }
    if mode == "late" {
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut listener = LocalOwnerListener::bind(
        LocalOwnerEndpoint::for_data_dir(&data).unwrap(),
        ManagedProcessRegistry::new(),
    )
    .unwrap();
    fs::write(root.join("listening"), []).unwrap();
    let mut hellos = 0;
    let mut commands = 0;
    while let Some((mut stream, _)) = listener.accept_interruptible(&stop).unwrap() {
        let Some(ClientFrame::Hello {
            hello,
            device_assertion: None,
        }) = receive(&mut stream, &stop)
        else {
            continue;
        };
        assert_eq!(hello.client_kind, ClientKind::LocalAdminCli);
        hellos += 1;
        fs::write(root.join("hellos"), hellos.to_string()).unwrap();
        if mode == "silent" {
            assert!(receive(&mut stream, &stop).is_none());
            continue;
        }
        if mode == "late" && hellos == 1 {
            continue;
        }
        let welcome = ServerFrame::Welcome {
            welcome: WelcomeFrame {
                node_id: "npkg-007-isolated".into(),
                protocol_version: PROTOCOL_VERSION,
                product_version: PRODUCT_VERSION.into(),
                granted_scope: AccessScope::LocalAdmin,
                accepted_features: vec![],
            },
        };
        stream
            .write_until(
                &encode_frame_bytes(&welcome).unwrap(),
                Instant::now() + LIMIT,
                &stop,
            )
            .unwrap();
        if let Some(ClientFrame::Command {
            command: CommandPayload::HostShutdown(_),
            ..
        }) = receive(&mut stream, &stop)
        {
            commands += 1;
            fs::write(root.join("commands"), commands.to_string()).unwrap();
            if mode != "unconfirmed" {
                return;
            }
        }
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT;
    while !condition() {
        assert!(Instant::now() < end, "detached fixture deadline");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn detached(cancellation: &Cancellation, mode: &str) -> (StartupRun, Launch) {
    let exe = std::env::current_exe().unwrap();
    let mut run = StartupRun::new(exe.parent().unwrap(), "desk003-detached", cancellation);
    run.node.clone_from(&exe);
    fs::write(run.root.sub("mode"), mode).unwrap();
    let mut spec = ManagedProcessSpec::new(&exe);
    spec.args = helper_args("launcher");
    spec.cwd = Some(run.root.path.clone());
    spec.stdout = ProcessStdio::Piped;
    run.start(&spec);
    let redact_roots = [run.root.path.as_path(), run.dir.as_path()];
    wait_for_output(
        &mut run.children[0],
        &run.cancelled,
        Instant::now(),
        LIMIT,
        &redact_roots,
    )
    .unwrap_or_else(|err| panic!("launcher did not exit: {err}"));
    let pid = fs::read_to_string(run.root.sub("pid"))
        .unwrap()
        .parse()
        .unwrap();
    let ready = if matches!(mode, "late" | "locked") {
        "locked"
    } else {
        "listening"
    };
    wait_until(|| run.root.sub(ready).exists());
    let launch = kernel_identity(pid).expect("detached identity");
    assert_ne!(pid, run.children[0].group.pid());
    assert!(!run.registry.is_pid_managed(pid));
    (run, launch)
}

#[tokio::test]
async fn npkg_007_detached_late_listener_and_failed_observation() {
    let cancellation = Cancellation::listen(&Handle::current());
    let (mut other, other_launch) = detached(&cancellation, "ready");
    let (mut run, launch) = detached(&cancellation, "late");
    let path = run.root.path.clone();
    let own = std::mem::replace(&mut run.endpoint, other.endpoint.clone());
    assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
    run.endpoint = own;
    // 模拟观察失败进入真实 Drop。不能依赖首次状态断言或预先记录的 PID。
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _guard = run;
        Snapshot::from_sample(Err(std::io::ErrorKind::TimedOut.into())).expect("observer failed");
    }));
    assert!(failed.is_err());
    assert!(confirmed_exit(launch, Snapshot::read(&[launch])));
    assert!(!path.exists());
    assert_eq!(kernel_identity(other_launch.pid), Some(other_launch));
    assert!(!other.root.sub("commands").exists());
    other.finish().unwrap();
    assert_eq!(fs::read_to_string(other.root.sub("commands")).unwrap(), "1");
}

#[tokio::test]
async fn npkg_007_detached_unconfirmed_preserves_root_without_replay() {
    for mode in ["locked", "silent", "unconfirmed"] {
        let cancellation = Cancellation::listen(&Handle::current());
        let (mut run, launch) = detached(&cancellation, mode);
        let path = run.root.path.clone();
        let identity = DirectoryIdentity::open(&path).unwrap();
        let registry = Arc::clone(&run.registry);
        let endpoint = run.endpoint.clone();
        cancellation.requested.store(true, Ordering::Release);
        let redact_roots = [run.root.path.as_path(), run.dir.as_path()];
        let err = wait_for_output(
            &mut run.children[0],
            &run.cancelled,
            Instant::now(),
            LIMIT,
            &redact_roots,
        )
        .expect_err("cancelled wait_for_output must fail");
        assert_eq!(err.stage, "cancelled");
        assert_eq!(err.exit_code, None);
        assert!(
            !err.stderr_summary.is_empty() && err.stderr_summary.len() <= STDERR_DIAG_SUMMARY_LIMIT,
            "取消诊断应保留非空有界脱敏摘要：{err:?}"
        );
        let diag_text = err.to_string();
        for root in redact_roots {
            if let Some(root_str) = root.to_str() {
                assert!(
                    !err.stderr_summary.contains(root_str) && !diag_text.contains(root_str),
                    "取消诊断不得泄漏隔离根路径：{diag_text}"
                );
            }
            if let Some(name) = root.file_name().and_then(std::ffi::OsStr::to_str) {
                assert!(
                    !err.stderr_summary.contains(name) && !diag_text.contains(name),
                    "取消诊断不得泄漏隔离根目录名：{diag_text}"
                );
            }
        }
        let started = Instant::now();
        let failure = run.finish_within(Duration::from_millis(800)).unwrap_err();
        if mode == "unconfirmed" {
            assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
        }
        drop(run);
        assert!(started.elapsed() < LIMIT, "unbounded detached cleanup");
        assert!(identity.matches(&path));
        assert_eq!(kernel_identity(launch.pid), Some(launch));
        let lock = path.join("data/host.lock");
        assert!(matches!(
            DirectoryLock::try_acquire(&lock, None),
            Err(auriga_platform::PlatformError::LockContention { .. })
        ));
        match mode {
            "locked" => assert_eq!(failure, "no verified node endpoint"),
            "silent" => {
                assert_eq!(failure, "shutdown handshake failed");
                assert!(path.join("hellos").is_file());
            }
            _ => assert_eq!(
                failure,
                "node did not release its process, endpoint and lock"
            ),
        }
        if mode == "unconfirmed" {
            assert_eq!(fs::read_to_string(path.join("commands")).unwrap(), "1");
        } else {
            assert!(!path.join("commands").exists());
        }
        // 测试反例单独释放，确认节点、继承的探测管道和原组退出后接回保留根。
        fs::write(path.join("release"), []).unwrap();
        wait_until(|| confirmed_exit(launch, Snapshot::read(&[launch])));
        registry.retry_pending(1, LIMIT);
        assert!(registry.snapshot().drained());
        assert!(endpoint_absent(&endpoint));
        drop(DirectoryLock::try_acquire(&lock, None).unwrap());
        assert!(identity.matches(&path));
        drop(TempTestDir { path });
    }
}
