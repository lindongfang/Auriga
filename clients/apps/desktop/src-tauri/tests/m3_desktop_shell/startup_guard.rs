//! 桌面退出后仍持有整轮的进程组。收尾只依赖本轮目录和内核身份，不读业务状态。
use super::*;
use auriga_platform::fs::controlled::DirectoryIdentity;
use auriga_platform::process::{ReapState, SpawnedManagedProcess};
use tokio::runtime::Handle;

#[cfg(unix)]
#[path = "startup_guard_unix.rs"]
mod unix;

const SMOKE_TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT_LIMIT: usize = 64 * 1024;

pub(super) struct Cancellation {
    requested: Arc<AtomicBool>,
    watcher: tokio::task::JoinHandle<()>,
}

impl Cancellation {
    pub(super) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    pub(super) fn listen(runtime: &Handle) -> Self {
        let requested = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&requested);
        let _entered = runtime.enter();
        #[cfg(windows)]
        let (mut interrupt, mut terminate) = (
            tokio::signal::windows::ctrl_c().expect("Ctrl+C"),
            tokio::signal::windows::ctrl_break().expect("Ctrl+Break"),
        );
        #[cfg(unix)]
        let (mut interrupt, mut terminate) = {
            use tokio::signal::unix::{SignalKind, signal};
            (
                signal(SignalKind::interrupt()).expect("SIGINT"),
                signal(SignalKind::terminate()).expect("SIGTERM"),
            )
        };
        let watcher = runtime.spawn(async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
            flag.store(true, Ordering::Release);
        });
        Self { requested, watcher }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

pub(super) fn checked_peer(stream: &LocalOwnerStream, binary: &Path) -> Option<Launch> {
    // 收尾不能再依赖触发原始错误的全局进程枚举。Unix 同时核对套接字对端用户。
    let sample = || kernel_identity(stream.test_server_pid().ok()?);
    let launch = sample()?;
    let image = resolve_peer_executable_path(launch.pid).ok()?;
    (image == canonicalize_workspace_path(binary).ok()? && sample()? == launch).then_some(launch)
}

pub(super) fn endpoint_absent(endpoint: &LocalOwnerEndpoint) -> bool {
    use std::io::ErrorKind;
    matches!(
        LocalOwnerStream::try_connect(endpoint),
        Err(auriga_platform::PlatformError::Io { source, .. })
            if matches!(source.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
    )
}

pub(super) fn send_shutdown(
    stream: &mut LocalOwnerStream,
    end: Instant,
) -> Result<(), &'static str> {
    let frame = ClientFrame::Command {
        request_id: "stop".into(),
        command: CommandPayload::HostShutdown(EmptyCommandParams {}),
    };
    stream
        .write_client_until(
            &encode_frame_bytes(&frame).map_err(|_| "shutdown encoding")?,
            end,
            &AtomicBool::new(false),
        )
        .map_err(|_| "shutdown delivery unknown")
}

pub(super) struct StartupRun {
    pub(super) root: TempTestDir,
    dir: PathBuf,
    root_identity: DirectoryIdentity,
    desktop: PathBuf,
    node: PathBuf,
    endpoint: LocalOwnerEndpoint,
    registry: Arc<ManagedProcessRegistry>,
    children: Vec<SpawnedManagedProcess>,
    owner: Option<Launch>,
    node_id: Option<String>,
    unconfirmed: bool,
    shutdown_attempted: bool,
    cancelled: Arc<AtomicBool>,
}

impl StartupRun {
    pub(super) fn new(bin: &Path, prefix: &str, cancellation: &Cancellation) -> Self {
        let root = TempTestDir::new_private(prefix);
        let dir = fs::canonicalize(&root.path).expect("private test root");
        let root_identity = DirectoryIdentity::open(&root.path).expect("test root identity");
        assert!(!root.sub("data").exists());
        let endpoint = LocalOwnerEndpoint::for_data_dir(&root.sub("data")).expect("endpoint");
        assert!(endpoint_absent(&endpoint));
        let binary = |name: &str| bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Self {
            root,
            dir,
            root_identity,
            desktop: binary("auri-desktop"),
            node: binary("auri"),
            endpoint,
            registry: ManagedProcessRegistry::new(),
            children: Vec::new(),
            owner: None,
            node_id: None,
            unconfirmed: false,
            shutdown_attempted: false,
            cancelled: Arc::clone(&cancellation.requested),
        }
    }

    pub(super) fn smoke(&mut self) -> (Vec<u8>, Duration) {
        assert!(
            !self.cancelled.load(Ordering::Acquire),
            "desktop run cancelled"
        );
        let start = Instant::now();
        let mut spec = ManagedProcessSpec::new(&self.desktop);
        spec.inherit_parent_env = false;
        spec.base_env = std::env::vars()
            .filter(|(key, _)| !key.eq_ignore_ascii_case("AURIGA_TEST_DESK_RELEASE_DIR"))
            .collect();
        spec.args = vec![
            "--data-dir".into(),
            self.root.sub("data").into_os_string(),
            "--log-dir".into(),
            self.root.sub("logs").into_os_string(),
            "--smoke-exit-after-ready".into(),
        ];
        spec.stdout = ProcessStdio::Piped;
        self.start(&spec);
        let sample = wait_for_output(
            self.children.last_mut().unwrap(),
            &self.cancelled,
            start,
            SMOKE_TIMEOUT,
        )
        .expect("desktop smoke");
        // 在解析、状态断言和后续计时前登记身份。提前出错由 Drop 独立查找。
        let stream = LocalOwnerStream::connect(&self.endpoint).expect("node after smoke");
        self.identify(&stream).expect("unverified smoke node");
        sample
    }

    fn start(&mut self, spec: &ManagedProcessSpec) {
        assert!(!self.unconfirmed, "earlier launch or shutdown unconfirmed");
        self.unconfirmed = true;
        let child = self.registry.spawn_captured(spec).expect("start desktop");
        self.children.push(child);
        self.unconfirmed = false;
    }

    pub(super) fn inspect(&mut self) -> Daemon {
        let observed = Daemon::inspect(&self.root.sub("data"), &self.node);
        assert_eq!(Some(observed.launch), self.owner);
        self.node_id = Some(observed.status.node_id.clone());
        observed
    }

    pub(super) async fn seed_history(&mut self, expected: &HostStatusSnapshot) {
        self.unconfirmed = true;
        super::seed_history(&self.root, expected).await;
        self.unconfirmed = false;
    }

    fn owns_endpoint(&self) -> bool {
        self.root_identity.matches(&self.root.path)
            && LocalOwnerEndpoint::for_data_dir(&self.root.sub("data"))
                .ok()
                .as_ref()
                == Some(&self.endpoint)
    }

    fn verified_lock(&self) -> Option<PathBuf> {
        let data = self.root.sub("data");
        let lock = data.join("host.lock");
        (self.owns_endpoint()
            && fs::canonicalize(&data).ok()? == self.dir.join("data")
            && fs::canonicalize(&lock).ok()? == self.dir.join("data").join("host.lock")
            && lock.is_file())
        .then_some(lock)
    }

    fn identify(&mut self, stream: &LocalOwnerStream) -> Result<Launch, &'static str> {
        let lock = self
            .verified_lock()
            .ok_or("data root or endpoint mismatch")?;
        if self.children.is_empty()
            || !matches!(
                DirectoryLock::try_acquire(&lock, None),
                Err(auriga_platform::PlatformError::LockContention { .. })
            )
        {
            return Err("data root or lock mismatch");
        }
        let owner = checked_peer(stream, &self.node).ok_or("unknown node")?;
        #[cfg(windows)]
        if !self.registry.is_pid_managed(owner.pid) {
            return Err("not a descendant of this desktop run");
        }
        if self.owner.is_some_and(|expected| expected != owner) {
            return Err("different node creation");
        }
        self.owner = Some(owner);
        Ok(owner)
    }

    // 桌面退出后节点可能仍在初始化。仅在尚未写入任何命令时重连，每次都复核同一实例。
    fn shutdown_connection(&mut self, end: Instant) -> Result<LocalOwnerStream, &'static str> {
        if self.shutdown_attempted || !self.owns_endpoint() {
            return Err("shutdown already attempted or endpoint mismatch");
        }
        let mut failure = "no verified node endpoint";
        while Instant::now() < end {
            if let Ok(stream) = LocalOwnerStream::try_connect(&self.endpoint) {
                let owner = self.identify(&stream)?;
                let timeout = end.saturating_duration_since(Instant::now());
                if let Ok(connected) = handshake(
                    stream,
                    ClientKind::LocalAdminCli,
                    self.node_id.as_deref(),
                    timeout.min(Duration::from_millis(500)),
                ) {
                    let (stream, _) = connected.into_parts();
                    if self.identify(&stream)? != owner {
                        return Err("node changed before shutdown");
                    }
                    return Ok(stream);
                }
                failure = "shutdown handshake failed";
            }
            let remaining = end.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(20)));
        }
        Err(failure)
    }

    fn shutdown(&mut self, end: Instant) -> Result<(), &'static str> {
        let mut stream = self.shutdown_connection(end)?;
        self.shutdown_attempted = true;
        send_shutdown(&mut stream, end)?;
        // 允许服务端先送达回执，再等待实际退出。退出证据独立于回执。
        while Instant::now() < end {
            if self.released() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("node did not release its process, endpoint and lock")
    }

    fn released(&self) -> bool {
        let Some(lock) = self.verified_lock() else {
            return false;
        };
        DirectoryLock::try_acquire(&lock, None).is_ok()
            && self
                .owner
                .is_none_or(|launch| confirmed_exit(launch, Snapshot::read(&[launch])))
            && endpoint_absent(&self.endpoint)
    }

    fn finish(&mut self) -> Result<(), &'static str> {
        self.finish_within(LIMIT)
    }

    fn finish_within(&mut self, timeout: Duration) -> Result<(), &'static str> {
        let missing_handoff = std::mem::replace(&mut self.unconfirmed, true);
        let stopped = self.shutdown(Instant::now() + timeout);
        // Windows 作业对象包括启动器的后代，须在有序停机后才释放。失败路径同样按持有的
        // 原始组句柄收尾，不能仅凭 PID 发信号。所有组共用一个收尾期限。
        let end = Instant::now() + timeout;
        let mut drained = true;
        for mut child in self.children.drain(..) {
            drop(child.stdout.take());
            let remaining = end.saturating_duration_since(Instant::now());
            if child.group.terminate_and_wait(remaining).is_err()
                || child.group.reap_state() != ReapState::Confirmed
            {
                drained = false;
            }
        }
        stopped?;
        if missing_handoff || !drained || !self.released() {
            return Err("unconfirmed desktop group, node, endpoint or lock");
        }
        self.owner = None;
        self.unconfirmed = false;
        self.shutdown_attempted = false;
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        let launch = self.owner.expect("missing node identity");
        self.finish().expect("desktop run cleanup");
        println!(
            "DESK-003 pid={} exited=true endpoint=false reacquired=true released=true",
            launch.pid
        );
        assert!(
            !self.cancelled.load(Ordering::Acquire),
            "desktop run cancelled"
        );
    }
}

impl Drop for StartupRun {
    fn drop(&mut self) {
        if !self.children.is_empty()
            && let Err(reason) = self.finish()
        {
            let _ = writeln!(std::io::stderr(), "desktop emergency cleanup: {reason}");
        }
        if self.unconfirmed || !self.root_identity.matches(&self.root.path) {
            self.root.preserve();
            let _ = writeln!(
                std::io::stderr(),
                "desktop test root retained: handoff, shutdown or root identity unconfirmed"
            );
        }
    }
}

fn confirmed_exit(launch: Launch, snapshot: std::io::Result<Snapshot>) -> bool {
    snapshot.is_ok_and(|s| s.remaining(&[launch]).is_empty())
}

#[test]
fn npkg_007_unknown_process_table_does_not_prove_exit() {
    let pid = std::process::id();
    assert!(
        live_os_process_ids()
            .expect("bounded enumeration")
            .contains(&pid)
    );
    let launch = process_identity(pid).expect("current process");
    let failed = Err(std::io::ErrorKind::TimedOut.into());
    assert!(!confirmed_exit(launch, Snapshot::from_sample(failed)));
    assert!(!confirmed_exit(launch, Snapshot::from_sample(Ok(vec![]))));
    assert!(!confirmed_exit(
        launch,
        Snapshot::from_sample(Ok(vec![(pid, None)]))
    ));
    assert!(!confirmed_exit(launch, Snapshot::read(&[launch])));
}

fn wait_for_output(
    child: &mut SpawnedManagedProcess,
    cancelled: &AtomicBool,
    start: Instant,
    timeout: Duration,
) -> Result<(Vec<u8>, Duration), &'static str> {
    let mut bytes = Vec::new();
    let mut exited = None;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        if start.elapsed() >= timeout {
            return Err("desktop or output timeout");
        }
        child
            .test_drain_stdout(&mut bytes, OUTPUT_LIMIT)
            .map_err(|_| "invalid stdout")?;
        if exited.is_none()
            && let Some(code) = child.group.try_wait().map_err(|_| "desktop wait")?
        {
            if code != 0 {
                return Err("desktop exited unsuccessfully");
            }
            exited = Some(start.elapsed());
        }
        if let Some(total) = exited
            && child.stdout.is_none()
        {
            return Ok((bytes, total));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

// 用本次构建的前台节点代替永不返回的启动器。与真实窗口的首屏和性能判据分开。
fn stalled_child(cancellation: &Cancellation) -> (StartupRun, Launch) {
    let bin = Path::new(env!("CARGO_BIN_EXE_auri-desktop"))
        .parent()
        .unwrap();
    let mut run = StartupRun::new(bin, "desk003-cleanup", cancellation);
    let mut spec = ManagedProcessSpec::new(&run.node);
    spec.args = vec![
        "daemon".into(),
        "start".into(),
        "--foreground".into(),
        "--data-dir".into(),
        run.root.sub("data").into_os_string(),
        "--log-dir".into(),
        run.root.sub("logs").into_os_string(),
    ];
    spec.stdout = ProcessStdio::Piped;
    run.start(&spec);
    let pid = run.children[0].group.pid();
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Ok(stream) = LocalOwnerStream::try_connect(&run.endpoint) {
            let launch = checked_peer(&stream, &run.node).expect("test owner");
            assert_eq!(launch.pid, pid);
            // 首次观察尚未交付，收尾不可依赖已经填好的 owner。
            return (run, launch);
        }
        assert!(Instant::now() < deadline, "test owner did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[tokio::test]
async fn npkg_007_preserve_without_launch_handoff() {
    let cancellation = Cancellation::listen(&Handle::current());
    let mut run = StartupRun::new(Path::new(""), "desk003-no-launch", &cancellation);
    let path = run.root.path.clone();
    let identity = DirectoryIdentity::open(&path).unwrap();
    let missing = ManagedProcessSpec::new(run.root.sub("never-created"));
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || run.start(&missing)));
    assert!(result.is_err());
    assert!(identity.matches(&path));
    // 此反例的程序路径从未存在，已知没有子进程，核实保留后由测试接回清理责任。
    drop(TempTestDir { path });
}

#[tokio::test]
async fn npkg_007_reap_on_stall_cancel_and_invalid_metrics() {
    let cancellation = Cancellation::listen(&Handle::current());
    let (mut other, other_launch) = stalled_child(&cancellation);
    let stream = LocalOwnerStream::connect(&other.endpoint).expect("other endpoint");
    other.identify(&stream).unwrap();
    drop(stream);
    for cancelled in [false, true] {
        let (mut run, launch) = stalled_child(&cancellation);
        let error = wait_for_output(
            &mut run.children[0],
            &AtomicBool::new(cancelled),
            Instant::now(),
            Duration::from_millis(50),
        )
        .unwrap_err();
        assert_eq!(
            error,
            if cancelled {
                "cancelled"
            } else {
                "desktop or output timeout"
            }
        );
        assert!(run.owner.is_none());
        let own_endpoint = std::mem::replace(&mut run.endpoint, other.endpoint.clone());
        assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
        run.endpoint = own_endpoint;
        run.owner = Some(Launch::new(launch.pid, Some(launch.created.unwrap() + 1)));
        assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
        run.owner = None;
        run.finish().expect("independent cleanup without status");
        assert!(run.released());
        assert!(!Snapshot::read(&[launch]).unwrap().confirms(launch));
        assert_eq!(other.inspect().launch, other_launch);
    }
    let (run, launch) = stalled_child(&cancellation);
    let endpoint = run.endpoint.clone();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _guard = run;
        parse_smoke_metrics(b"{}")
    }))
    .unwrap_err();
    let message = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failure.downcast_ref::<&str>().copied());
    assert!(message.is_some_and(|m| m.contains("missing attachHandshakeMs")));
    assert!(
        Snapshot::read(&[launch])
            .unwrap()
            .remaining(&[launch])
            .is_empty()
    );
    assert!(endpoint_absent(&endpoint));
    assert_eq!(other.inspect().launch, other_launch);
    other.stop();
}
