//! 真实标准管道和实例恢复边界。
use auriga_harness_protocol::{
    DriverError,
    transport::{
        observer::{self, Connection, Observer},
        router::WireDialect,
        runtime::{StdioPipeConfig, StdioPipeHandler, StdioPipeRuntime},
    },
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::process::{LaunchFault, ManagedProcessRegistry, ManagedProcessSpec};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
struct Handler;
impl StdioPipeHandler for Handler {
    fn on_frame(&mut self, _: &[u8]) -> Result<(), DriverError> {
        Ok(())
    }
    fn on_closed(&mut self, _: &DriverError) {}
}
#[test]
#[ignore = "仅由受管子进程调用"]
fn pipe_child() {
    if std::env::var_os("AURI_TEST_PIPE").is_some() {
        std::thread::sleep(Duration::from_secs(20));
    }
}
async fn launch(
    scope: &Arc<ManagedProcessRegistry>,
    missing: bool,
) -> Result<Arc<StdioPipeRuntime>, DriverError> {
    let mut exe = std::env::current_exe().unwrap();
    if missing {
        exe.set_file_name("missing-test-binary");
    }
    let mut spec = ManagedProcessSpec::new(exe);
    spec.args = vec!["--ignored".into(), "--exact".into(), "pipe_child".into()];
    spec.env_overrides
        .insert("AURI_TEST_PIPE".into(), "1".into());
    let mut cfg = StdioPipeConfig::new(spec, WireDialect::TaggedRecordJsonl, "test");
    cfg.shutdown_grace_timeout = Duration::from_millis(200);
    StdioPipeRuntime::spawn(Arc::clone(scope), cfg, |_| Handler)
        .await
        .map(Arc::new)
}
#[derive(Default, Clone)]
struct Counts {
    requests: Arc<AtomicUsize>,
    created: Arc<AtomicUsize>,
    sent: Arc<AtomicUsize>,
}
impl Observer for Counts {
    fn requested(&self, _: &ManagedProcessSpec) -> Box<dyn Connection> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        Box::new(self.clone())
    }
}
impl Connection for Counts {
    fn sent(&mut self, _: &[u8]) {
        self.sent.fetch_add(1, Ordering::SeqCst);
    }
}
impl Counts {
    fn attach(&self, scope: &ManagedProcessRegistry) {
        assert!(observer::attach(
            scope,
            Arc::new(self.clone()),
            self.created.clone()
        ));
    }
    fn read(&self) -> [usize; 3] {
        [&self.requests, &self.created, &self.sent].map(|n| n.load(Ordering::SeqCst))
    }
}
async fn until(mut ok: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn separate_samples() {
    let a = ManagedProcessRegistry::new();
    let b = ManagedProcessRegistry::new();
    let ca = Counts::default();
    let cb = Counts::default();
    ca.attach(&a);
    cb.attach(&b);
    assert!(matches!(
        launch(&a, true).await,
        Err(DriverError::Launch(LaunchFault::SpawnFailed {
            code: Some(_)
        }))
    ));
    let (x, y) = tokio::join!(launch(&a, false), launch(&b, false));
    let (x, y) = (x.unwrap(), y.unwrap());
    x.send_line(b"a".to_vec()).unwrap();
    y.send_line(b"b".to_vec()).unwrap();
    until(|| ca.read() == [2, 1, 1] && cb.read() == [1, 1, 1]).await;
    x.shutdown().await.unwrap();
    a.close_scope();
    assert!(matches!(
        launch(&a, false).await,
        Err(DriverError::Launch(LaunchFault::ScopeClosed))
    ));
    y.send_line(b"again".to_vec()).unwrap();
    until(|| cb.read() == [1, 1, 2]).await;
    assert_eq!(ca.read(), [3, 1, 1]);
    y.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn immutable_close_receipt() {
    let root = std::env::temp_dir().join(
        auriga_platform::random::generate_host_boot_id()
            .unwrap()
            .to_string(),
    );
    let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    let host = Arc::new(HeadlessHost::start(cfg).unwrap());
    let scope = host.process_registry();
    let x = launch(scope, false).await.unwrap();
    let y = launch(scope, false).await.unwrap();
    scope.inject_termination_failure(true);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let first = tokio::spawn({
        let x = x.clone();
        async move { x.shutdown_with(|| tx.send(()).unwrap()).await }
    });
    rx.await.unwrap();
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    let (one, two) = tokio::join!(x.shutdown_with(|| panic!("重复关闭")), x.shutdown());
    assert!(matches!(one, Err(DriverError::ShutdownFailed { .. })));
    assert_eq!(one, two);
    until(|| scope.snapshot().pending.failed > 0).await;
    assert_eq!(x.shutdown().await, one);
    scope.inject_termination_failure(false);
    until(|| scope.snapshot().pending.confirmed == 1).await;
    assert_eq!(x.shutdown().await, one);
    assert!(y.is_alive());
    y.shutdown().await.unwrap();
    host.shutdown_with_timeout(Duration::from_secs(10))
        .await
        .unwrap();
    drop(host);
    let _ = std::fs::remove_dir_all(root);
}
mod support;
use auriga_harness_protocol::{
    AcpLaunchConfig, CodexAppServerLaunchConfig, SessionNewParams, ThreadStartParams, connect_acp,
    connect_codex_app_server,
};

fn fixture(codex: bool) -> ManagedProcessSpec {
    let (program, key) = if codex {
        (
            support::find_mock_codex_exe(),
            "AURIGA_HOST_TEST_MOCK_CODEX",
        )
    } else {
        (support::find_mock_acp_exe(), "AURIGA_HOST_TEST_MOCK_ACP")
    };
    let mut spec = ManagedProcessSpec::new(program);
    spec.env_overrides.insert(key.into(), "1".into());
    spec.env_overrides
        .insert("AURI_TEST_HOLD_EOF".into(), "1".into());
    spec
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn negotiated_shutdown_receipts() {
    check_negotiated_shutdown().await;
}

async fn check_negotiated_shutdown() {
    let tmp = support::TempTestDir::new("negotiated-close");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    let host = Arc::new(HeadlessHost::start(cfg).unwrap());
    let scope = host.process_registry();
    let cwd = tmp.sub("workspace");
    std::fs::create_dir_all(&cwd).unwrap();
    let request = SessionNewParams {
        cwd: cwd.display().to_string(),
        mcp_servers: None,
        extra: std::collections::BTreeMap::new(),
    };
    for (codex_first, drain) in [(true, false), (false, false), (true, true), (false, true)] {
        let (acp, _events) = connect_acp(scope.clone(), AcpLaunchConfig::new(fixture(false)))
            .await
            .unwrap();
        let (codex, _updates) = connect_codex_app_server(
            scope.clone(),
            CodexAppServerLaunchConfig::new(fixture(true)),
        )
        .await
        .unwrap();
        let close = |native| {
            let a = &acp;
            let c = &codex;
            async move {
                if native {
                    c.shutdown().await
                } else {
                    a.shutdown().await
                }
            }
        };
        let before = scope.snapshot().pending.confirmed;
        let previous = scope.drain_failures();
        scope.inject_drain_failure(drain);
        scope.inject_termination_failure(!drain);
        tokio::select! {
        biased;
        _=close(codex_first)=>panic!("首等待者应在收尾中取消"),
        ()=tokio::task::yield_now()=>{}
        }
        let (first, second) = tokio::join!(close(codex_first), close(codex_first));
        assert!(matches!(first, Err(DriverError::ShutdownFailed { .. })));
        assert_eq!(first, second);
        until(|| scope.snapshot().pending.remaining == 1).await;
        if codex_first {
            acp.session_new(&request).await.unwrap();
        } else {
            codex
                .thread_start(&ThreadStartParams {
                    cwd: Some(request.cwd.clone()),
                    model: None,
                    approval_policy: None,
                    sandbox: None,
                    extra: std::collections::BTreeMap::new(),
                })
                .await
                .unwrap();
        }
        assert_eq!(close(codex_first).await, first);
        assert_eq!(scope.drain_failures() > previous, drain);
        scope.inject_drain_failure(false);
        scope.inject_termination_failure(false);
        until(|| scope.snapshot().pending.confirmed > before).await;
        assert_eq!(close(codex_first).await, first);
        let (a, b) = tokio::join!(close(!codex_first), close(!codex_first));
        a.unwrap();
        b.unwrap();
        assert!(scope.snapshot().drained());
    }
    host.shutdown_with_timeout(Duration::from_secs(5))
        .await
        .unwrap();
    let state = scope.snapshot();
    assert!(state.drained());
    assert_eq!(
        [
            state.queued,
            state.creating,
            state.delivering,
            state.ready,
            state.retiring,
            state.failed,
            state.unknown,
            state.registered,
            state.resources,
        ],
        [0; 9]
    );
    drop(auriga_platform::lock::DirectoryLock::try_acquire(&host.paths().lock_file, None).unwrap());
}

// 外部观察者收到每轮信号后采集本进程的线程身份和句柄，再回送轮号。
// 读回执的同一条线程跨过全部采样点。观察者退出或卡住时不得一直等。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "HINTG-006 独占采样，Windows 使用 testing/ci/driver-resource-cycles.ps1"]
async fn hintg_006_process_resource_cycles() {
    use std::io::{BufRead, Write};
    const ROUNDS: usize = 9;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let replies = std::thread::Builder::new()
        .name("hintg-observer".to_owned())
        .spawn(move || {
            for reply in std::io::stdin().lock().lines().take(ROUNDS) {
                tx.send(reply.unwrap()).unwrap();
            }
        })
        .unwrap();
    for round in 0..ROUNDS {
        tokio::time::timeout(Duration::from_secs(90), check_negotiated_shutdown())
            .await
            .expect("dual shutdown");
        // 让运行时的临时阻塞线程退回，避免将它当成宿主常驻线程。
        tokio::time::sleep(Duration::from_secs(12)).await;
        println!("HINTG-006 round={round} drained=true unlocked=true");
        std::io::stdout().flush().unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).unwrap(),
            round.to_string()
        );
    }
    replies.join().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_first_group_cannot_starve_next() {
    let tmp = support::TempTestDir::new("retry-order");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    let host = Arc::new(HeadlessHost::start(cfg).unwrap());
    let scope = host.process_registry();
    let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
    spec.args.push("--list".into());
    let a = scope.spawn(&spec).unwrap();
    let b = scope.spawn(&spec).unwrap();
    scope.inject_slow_group(a.pid());
    scope.inject_termination_failure(true);
    drop(a);
    drop(b);
    until(|| scope.snapshot().pending.active == 1).await;
    assert_eq!(scope.snapshot().pending.remaining, 2);
    scope.inject_termination_failure(false);
    until(|| scope.snapshot().pending.confirmed == 1).await;
    assert_eq!(scope.snapshot().pending.remaining, 1);
    scope.inject_slow_group(0);
    host.shutdown_with_timeout(Duration::from_secs(8))
        .await
        .unwrap();
    assert_eq!(scope.snapshot().pending.confirmed, 2);
}
#[tokio::test]
async fn partial_start_is_not_created() {
    let scope = ManagedProcessRegistry::new();
    let counts = Counts::default();
    counts.attach(&scope);
    scope.inject_partial_start(true);
    assert!(matches!(
        launch(&scope, false).await,
        Err(DriverError::Launch(LaunchFault::SpawnFailed {
            code: Some(5)
        }))
    ));
    until(|| scope.snapshot().drained()).await;
    assert_eq!(counts.read(), [1, 0, 0]);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unassigned_exit_is_confirmed_without_terminating_twice() {
    use auriga_platform::lock::DirectoryLock;
    let tmp = support::TempTestDir::new("unassigned");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).unwrap();
    cfg.keyvault_prefer_hardware = false;
    let host = Arc::new(HeadlessHost::start(cfg).unwrap());
    let scope = host.process_registry();
    let counts = Counts::default();
    counts.attach(scope);
    scope.inject_partial_start(true);
    scope.inject_drain_failure(true);
    let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
    spec.args.push("--list".into());
    assert!(
        matches!(scope.spawn(&spec), Err(auriga_platform::PlatformError::Io{source,..}) if source.raw_os_error()==Some(5))
    );
    assert!(matches!(
        launch(scope, false).await,
        Err(DriverError::Launch(LaunchFault::SpawnFailed {
            code: Some(5)
        }))
    ));
    until(|| scope.drain_failures() >= 2 && scope.snapshot().retired.remaining == 1).await;
    let state = host
        .shutdown_with_timeout(Duration::from_millis(200))
        .await
        .unwrap_err();
    assert_eq!(state.registered, 2);
    assert_eq!(state.pending.remaining, 1);
    assert_eq!(state.retired.remaining, 1);
    assert!(DirectoryLock::try_acquire(&paths.lock_file, None).is_err());
    scope.inject_drain_failure(false);
    let result = host.shutdown_with_timeout(Duration::from_secs(8)).await;
    assert_eq!(scope.direct_terminations(), 2, "每个挂起进程只终止一次");
    result.unwrap();
    let done = scope.snapshot();
    assert!(done.drained());
    assert_eq!((done.pending.confirmed, done.retired.confirmed), (1, 1));
    assert_eq!(counts.read(), [1, 0, 0]);
    drop(DirectoryLock::try_acquire(&paths.lock_file, None).unwrap());
}
