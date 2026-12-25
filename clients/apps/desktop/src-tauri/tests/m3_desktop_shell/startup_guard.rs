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
const STDERR_DIAG_CAPTURE_LIMIT: usize = 4 * 1024;
const STDERR_DIAG_SUMMARY_LIMIT: usize = 320;

#[derive(Debug, Clone, PartialEq, Eq)]
struct WaitOutputError {
    stage: &'static str,
    exit_code: Option<i32>,
    elapsed_ms: u128,
    stdout_bytes: usize,
    stderr_bytes: usize,
    stderr_truncated: bool,
    stderr_summary: String,
}

impl std::fmt::Display for WaitOutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "stage={} exit_code={:?} elapsed_ms={} stdout_bytes={} stderr_bytes={} stderr_truncated={} stderr_summary={:?}",
            self.stage,
            self.exit_code,
            self.elapsed_ms,
            self.stdout_bytes,
            self.stderr_bytes,
            self.stderr_truncated,
            self.stderr_summary
        )
    }
}

/// 仅基于白名单固定分类与结构化计数对子进程 `stderr` 生成脱敏诊断摘要。
///
/// 绝不将无法确认安全性的原始子进程 `stderr` 正文、路径、键值或自由文本带入错误链或日志。
fn sanitize_stderr_summary(
    raw: &[u8],
    captured_truncated: bool,
    _redact_roots: &[&Path],
    max_bytes: usize,
) -> (String, bool) {
    let non_utf8 = std::str::from_utf8(raw).is_err();
    let decoded = String::from_utf8_lossy(raw);
    let non_empty_lines = decoded
        .split(['\n', '\r'])
        .filter(|line| !line.trim().is_empty())
        .count();
    let lower = decoded.to_ascii_lowercase();

    let mut classes: Vec<&'static str> = Vec::new();
    if non_empty_lines == 0 && raw.iter().all(u8::is_ascii_whitespace) {
        classes.push("empty");
    } else {
        if lower.contains("panicked at")
            || (lower.contains("thread '") && lower.contains("panicked"))
        {
            classes.push("panic_detected");
        }
        if lower.contains("unexpected argument")
            || lower.contains("unknown argument")
            || lower.contains("unrecognized")
            || lower.contains("invalid value")
            || lower.contains("usage:")
            || lower.contains("for more information, try '--help'")
            || decoded.contains("未知桌面参数")
            || decoded.contains("缺少路径参数")
        {
            classes.push("invalid_cli_arg");
        }
        if decoded.contains("安装维护尚未完成") {
            classes.push("install_maintenance_incomplete");
        }
        if decoded.contains("初始化桌面日志目录失败")
            || decoded.contains("解析桌面宿主目录失败")
            || decoded.contains("加载桌面客户端配置失败")
        {
            classes.push("startup_init_error");
        }
        if lower.contains("lock contention")
            || lower.contains("already running")
            || lower.contains("host.lock")
        {
            classes.push("lock_or_instance_conflict");
        }
        if lower.contains("named pipe")
            || lower.contains("connection refused")
            || lower.contains("broken pipe")
            || lower.contains("handshake")
            || lower.contains("endpoint")
            || decoded.contains("无法附着本机节点")
        {
            classes.push("ipc_or_endpoint_error");
        }
        if lower.contains("sqlite")
            || lower.contains("migration")
            || lower.contains("incompatible")
            || lower.contains("corrupt")
        {
            classes.push("database_or_migration_error");
        }
        if lower.contains("permission denied")
            || lower.contains("access is denied")
            || lower.contains("no such file")
            || lower.contains("not found")
        {
            classes.push("permission_or_io_error");
        }
        if lower.contains("webview")
            || lower.contains("tauri")
            || lower.contains("window")
            || lower.contains("gpu")
            || decoded.contains("构建 tauri 桌面应用失败")
            || decoded.contains("构建 Tauri 桌面应用失败")
        {
            classes.push("webview_or_window_error");
        }
        if lower.contains("timed out") || lower.contains("timeout") || lower.contains("cancelled") {
            classes.push("timeout_or_cancelled");
        }
        if classes.is_empty() {
            classes.push("unclassified_stderr");
        }
    }

    let summary = format!(
        "classes={} lines={} non_utf8={}",
        classes.join(","),
        non_empty_lines,
        non_utf8
    );
    if summary.len() <= max_bytes {
        return (summary, captured_truncated);
    }
    if max_bytes < 3 {
        let mut cut = 0;
        for (idx, ch) in summary.char_indices() {
            if idx + ch.len_utf8() > max_bytes {
                break;
            }
            cut = idx + ch.len_utf8();
        }
        return (summary[..cut].to_owned(), true);
    }
    let budget = max_bytes - 3;
    let mut cut = 0;
    for (idx, ch) in summary.char_indices() {
        if idx + ch.len_utf8() > budget {
            break;
        }
        cut = idx + ch.len_utf8();
    }
    let mut out = summary[..cut].to_owned();
    out.push_str("...");
    (out, true)
}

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
        spec.stderr = ProcessStdio::Piped;
        self.start(&spec);
        let redact_roots = [self.root.path.as_path(), self.dir.as_path()];
        let sample = wait_for_output(
            self.children.last_mut().unwrap(),
            &self.cancelled,
            start,
            SMOKE_TIMEOUT,
            &redact_roots,
        )
        .unwrap_or_else(|err| panic!("desktop smoke failed: {err}"));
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
            drop(child.stderr.take());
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
    redact_roots: &[&Path],
) -> Result<(Vec<u8>, Duration), WaitOutputError> {
    let mut bytes = Vec::new();
    let mut stderr_kept = Vec::new();
    let mut stderr_total = 0usize;
    let mut exited = None;

    let build_err = |stage: &'static str,
                     exit_code: Option<i32>,
                     stdout_bytes: usize,
                     stderr_kept: &[u8],
                     stderr_total: usize| {
        let (stderr_summary, stderr_truncated) = sanitize_stderr_summary(
            stderr_kept,
            stderr_total > stderr_kept.len(),
            redact_roots,
            STDERR_DIAG_SUMMARY_LIMIT,
        );
        WaitOutputError {
            stage,
            exit_code,
            elapsed_ms: start.elapsed().as_millis(),
            stdout_bytes,
            stderr_bytes: stderr_total,
            stderr_truncated,
            stderr_summary,
        }
    };

    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.test_drain_stderr_bounded(
                &mut stderr_kept,
                STDERR_DIAG_CAPTURE_LIMIT,
                &mut stderr_total,
            );
            return Err(build_err(
                "cancelled",
                None,
                bytes.len(),
                &stderr_kept,
                stderr_total,
            ));
        }
        if start.elapsed() >= timeout {
            let _ = child.test_drain_stderr_bounded(
                &mut stderr_kept,
                STDERR_DIAG_CAPTURE_LIMIT,
                &mut stderr_total,
            );
            return Err(build_err(
                "timeout",
                None,
                bytes.len(),
                &stderr_kept,
                stderr_total,
            ));
        }
        if child.test_drain_stdout(&mut bytes, OUTPUT_LIMIT).is_err() {
            let _ = child.test_drain_stderr_bounded(
                &mut stderr_kept,
                STDERR_DIAG_CAPTURE_LIMIT,
                &mut stderr_total,
            );
            return Err(build_err(
                "drain_stdout",
                None,
                bytes.len(),
                &stderr_kept,
                stderr_total,
            ));
        }
        let _ = child.test_drain_stderr_bounded(
            &mut stderr_kept,
            STDERR_DIAG_CAPTURE_LIMIT,
            &mut stderr_total,
        );
        if exited.is_none() {
            match child.group.try_wait() {
                Ok(Some(code)) => {
                    if code != 0 {
                        // 子进程非零退出后给 stderr 留出最多 50ms 完成最终刷新，确保收集到脱敏摘要。
                        let flush_deadline = Instant::now() + Duration::from_millis(50);
                        while child.stderr.is_some() && Instant::now() < flush_deadline {
                            let _ = child.test_drain_stderr_bounded(
                                &mut stderr_kept,
                                STDERR_DIAG_CAPTURE_LIMIT,
                                &mut stderr_total,
                            );
                            if child.stderr.is_some() {
                                std::thread::sleep(Duration::from_millis(1));
                            }
                        }
                        return Err(build_err(
                            "non_zero_exit",
                            Some(code),
                            bytes.len(),
                            &stderr_kept,
                            stderr_total,
                        ));
                    }
                    exited = Some(start.elapsed());
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(build_err(
                        "wait_status",
                        None,
                        bytes.len(),
                        &stderr_kept,
                        stderr_total,
                    ));
                }
            }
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
            &[run.root.path.as_path()],
        )
        .unwrap_err();
        assert_eq!(error.stage, if cancelled { "cancelled" } else { "timeout" });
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

#[test]
fn desk_002_wait_for_output_preserves_exit_code_stage_and_redacted_stderr() {
    let tmp = TempTestDir::new_private("desk002-diag");
    let secret_root = tmp.path.join("private_secret_dir");
    let spaced_root = tmp.path.join("My Secret Folder");
    let raw = format!(
        "startup failed at {} and \"{}\" and C:\\Users\\alice\\secret\\vault.key and \\\\fileserver\\private\\k.pem and /Users/alice/private.pem\n\
         stage ok token: QA_SYNTHETIC_VALUE secret = \"QA_QUOTED_SECRET\" Bearer\nQA_NEWLINE_SECRET\n\
         arbitrary QA_SYNTHETIC_BODY token=abc123secret password=hunter2 中文正文哨兵 {}",
        secret_root.display(),
        spaced_root.display(),
        "x".repeat(STDERR_DIAG_CAPTURE_LIMIT * 2)
    );
    let (summary, truncated) = sanitize_stderr_summary(
        raw.as_bytes(),
        true,
        &[tmp.path.as_path()],
        STDERR_DIAG_SUMMARY_LIMIT,
    );
    assert!(truncated, "超长 stderr 必须标记截断");
    assert!(
        summary.len() <= STDERR_DIAG_SUMMARY_LIMIT,
        "摘要长度必须严格受限：{}",
        summary.len()
    );
    for forbidden in [
        "private_secret_dir",
        "My Secret Folder",
        "alice",
        "fileserver",
        "vault.key",
        "private.pem",
        "QA_SYNTHETIC_VALUE",
        "QA_QUOTED_SECRET",
        "QA_NEWLINE_SECRET",
        "QA_SYNTHETIC_BODY",
        "abc123secret",
        "hunter2",
        "中文正文哨兵",
    ] {
        assert!(
            !summary.contains(forbidden),
            "脱敏摘要不得泄漏敏感片段或原始正文 {forbidden}: {summary}"
        );
    }

    // 覆盖非 UTF-8 字节与多字节/极小预算截断边界。
    let mut non_utf8 = vec![0xff, 0xfe, 0x80];
    non_utf8.extend_from_slice(
        b" panicked at \"/home/bob/secret/file.rs\" token: non_utf8_aaa_bbb \xe4\xb8\xad\xe6\x96\x87",
    );
    let (non_utf8_summary, _) =
        sanitize_stderr_summary(&non_utf8, false, &[], STDERR_DIAG_SUMMARY_LIMIT);
    assert!(!non_utf8_summary.contains("non_utf8_aaa_bbb"));
    assert!(!non_utf8_summary.contains("bob"));
    assert!(non_utf8_summary.contains("panic_detected"));
    assert!(non_utf8_summary.contains("non_utf8=true"));
    for tiny_limit in [0usize, 3, 8, 15, 24] {
        let (cut, was_trunc) = sanitize_stderr_summary(&non_utf8, false, &[], tiny_limit);
        assert!(cut.len() <= tiny_limit, "limit={tiny_limit} got={cut:?}");
        if non_utf8_summary.len() > tiny_limit {
            assert!(was_trunc, "缩小至 {tiny_limit} 时应标记截断");
        }
    }

    // 使用真实受管子进程触发无效参数非零退出，验证 wait_for_output 保留退出码、阶段和有界安全分类摘要。
    let registry = ManagedProcessRegistry::new();
    let mut spec = ManagedProcessSpec::new(env!("CARGO_BIN_EXE_auri-desktop"));
    let sentinel_flag = "--definitely-unknown-flag-for-desk002-diag";
    spec.args = vec![sentinel_flag.into()];
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Piped;
    let mut spawned = registry
        .spawn_captured(&spec)
        .expect("spawn failing auri-desktop");
    let err = wait_for_output(
        &mut spawned,
        &AtomicBool::new(false),
        Instant::now(),
        Duration::from_secs(5),
        &[tmp.path.as_path()],
    )
    .expect_err("invalid flag must exit non-zero");
    assert_eq!(err.stage, "non_zero_exit");
    assert!(
        err.exit_code.is_some_and(|code| code != 0),
        "必须保留非零退出码：{err:?}"
    );
    assert!(err.stderr_bytes > 0, "应捕获到 stderr 字节计数：{err:?}");
    assert!(
        !err.stderr_summary.is_empty() && err.stderr_summary.len() <= STDERR_DIAG_SUMMARY_LIMIT,
        "应保留非空有界安全分类摘要：{err:?}"
    );
    assert!(
        !err.stderr_summary.contains(sentinel_flag) && !err.to_string().contains(sentinel_flag),
        "真实子进程错误链不得回显原始参数/正文：{err}"
    );
    assert!(
        err.stderr_summary.contains("invalid_cli_arg"),
        "应准确归类为固定 CLI 参数错误分类：{err}"
    );
    let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
}
