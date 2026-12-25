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
    until_labeled("condition", &mut ok).await;
}

async fn until_labeled(label: &str, mut ok: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timeout waiting for {label}"));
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

#[cfg(windows)]
#[test]
fn live_os_process_ids_handles_high_concurrency_and_excludes_conhost() {
    use std::sync::Barrier;

    // 1. 回归 VI-097：高并发枚举系统进程不得因拉起外部 PowerShell/WMI 触发超时失败。
    let threads = 48;
    let barrier = Arc::new(Barrier::new(threads));
    let self_pid = std::process::id();
    let handles: Vec<_> = (0..threads)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                let pids = support::live_os_process_ids().expect("并发系统进程枚举必须成功");
                assert!(pids.contains(&self_pid), "进程列表必须包含当前测试进程");
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("并发枚举测试线程不得 panic");
    }

    // 2. 语义回归：CREATE_NO_WINDOW 拉起受管控制台进程伴生的 conhost.exe 必须被排除，
    // 且业务子进程退出回收后不再出现在系统进程清单中。
    let scope = ManagedProcessRegistry::new();
    let mut spec = fixture(false);
    spec.stdout = auriga_platform::process::ProcessStdio::Piped;
    spec.stdin = auriga_platform::process::ProcessStdio::Piped;
    let mut spawned = scope.spawn_captured(&spec).expect("拉起受管控制台测试进程");
    let main_pid = spawned.group.pid();
    let managed_before: Vec<u32> = support::live_os_process_ids()
        .expect("枚举运行中受管进程")
        .into_iter()
        .filter(|&pid| scope.is_pid_managed(pid))
        .collect();
    assert_eq!(
        managed_before,
        vec![main_pid],
        "受管进程枚举仅应包含业务子进程 PID，不得混入伴生 conhost.exe"
    );

    drop(spawned.stdin.take());
    drop(spawned.stdout.take());
    spawned
        .group
        .terminate_and_wait(Duration::from_secs(2))
        .expect("回收受管测试进程");
    let live_after = support::live_os_process_ids().expect("枚举回收后系统进程");
    assert!(
        !live_after.contains(&main_pid),
        "回收完成后业务子进程 PID={main_pid} 不得继续存活"
    );
}

#[derive(Default)]
struct StagedWarnCounters {
    remove_incomplete: AtomicUsize,
    cleanup_incomplete: AtomicUsize,
    directory_retained: AtomicUsize,
}

static STAGED_WARN_COUNTERS: std::sync::OnceLock<Arc<StagedWarnCounters>> =
    std::sync::OnceLock::new();

struct StagedWarnLayer(Arc<StagedWarnCounters>);

struct MessageVisitor<'a>(&'a StagedWarnCounters);

impl MessageVisitor<'_> {
    fn observe_text(&self, text: &str) {
        if text.contains("staged_remove_incomplete") {
            self.0.remove_incomplete.fetch_add(1, Ordering::SeqCst);
        }
        if text.contains("staged_cleanup_incomplete") {
            self.0.cleanup_incomplete.fetch_add(1, Ordering::SeqCst);
        }
        if text.contains("staged_directory_retained") {
            self.0.directory_retained.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl tracing::field::Visit for MessageVisitor<'_> {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.observe_text(value);
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.observe_text(&format!("{value:?}"));
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for StagedWarnLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = MessageVisitor(&self.0);
        event.record(&mut visitor);
    }
}

fn ensure_staged_warn_counters() -> &'static Arc<StagedWarnCounters> {
    STAGED_WARN_COUNTERS.get_or_init(|| {
        use tracing_subscriber::layer::SubscriberExt;
        let counters = Arc::new(StagedWarnCounters::default());
        let subscriber =
            tracing_subscriber::registry().with(StagedWarnLayer(Arc::clone(&counters)));
        let _ = tracing::subscriber::set_global_default(subscriber);
        counters
    })
}

fn build_codex_host_config(paths: HostPaths, wire_log: &std::path::Path) -> HeadlessHostConfig {
    use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
    use auriga_node::test_support::login_env::LoginEnvProvider;
    use auriga_platform::env::LoginEnvSnapshot;
    use std::collections::BTreeMap;

    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "codex",
        HarnessCommandSpec {
            program: support::find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_log.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    cfg.harness_registry = reg;
    cfg
}

struct StagedTurnInput<'a> {
    blob_id: &'a str,
    payload: &'a [u8],
    title: &'a str,
    sub_id: &'a str,
}

fn extract_last_staged_local_image_path(wire_log: &std::path::Path) -> std::path::PathBuf {
    use serde_json::Value;

    let wire_text = std::fs::read_to_string(wire_log).expect("read codex wire log");
    let turn_line = wire_text
        .lines()
        .rfind(|l| l.contains("\"method\":\"turn/start\"") && l.contains("localImage"))
        .expect("turn/start with localImage in wire log");
    let turn_val: Value = serde_json::from_str(turn_line).expect("parse turn/start json");
    std::path::PathBuf::from(
        turn_val["params"]["input"]
            .as_array()
            .expect("input array")
            .iter()
            .find(|item| item["type"] == "localImage")
            .expect("localImage input item")["path"]
            .as_str()
            .expect("localImage path"),
    )
}

async fn run_real_codex_staged_image_turn(
    host: &HeadlessHost,
    client: &mut support::InProcessProtocolClient,
    workspace: &std::path::Path,
    wire_log: &std::path::Path,
    input: StagedTurnInput<'_>,
) -> (String, std::path::PathBuf) {
    use auriga_node::test_support::LocalPeerEvidence;
    use auriga_protocol::{
        ClientKind, CommandPayload, CommandResponse, HelloFrame, ServerFrame, SessionCreateParams,
        SessionPromptParams,
    };

    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some(input.title.to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("SessionCreate codex")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    assert!(
        client
            .subscribe_cursor(input.sub_id, &sid, None)
            .await
            .is_none()
    );

    let grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit owner grant");
    host.stage_ephemeral_blob_for_grant(
        &grant,
        input.blob_id.to_owned(),
        "image/png".to_owned(),
        input.payload.to_vec(),
        i64::MAX / 2,
    )
    .await
    .expect("stage big png blob");

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: format!("imb006-{}", input.title),
            attachment_blob_ids: vec![input.blob_id.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("SessionPrompt with staged localImage");

    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    let mut saw_turn_end = false;
    while std::time::Instant::now() < deadline {
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) =
            client.next_frame(Duration::from_secs(2)).await
            && d.stream_id == sid
            && d.delta.subagent_session_id.is_none()
        {
            assert!(
                !d.delta.item_key.ends_with(":error"),
                "unexpected error on {sid}: {}",
                d.delta.item_key
            );
            if d.delta.item_key.ends_with(":turn_end") {
                saw_turn_end = true;
                break;
            }
        }
    }
    assert!(saw_turn_end, "timeout waiting for :turn_end on {sid}");

    let staged_path = extract_last_staged_local_image_path(wire_log);
    assert!(
        staged_path.is_file(),
        "真实宿主生成的受控暂存副本必须存在：{}",
        staged_path.display()
    );
    assert_eq!(
        std::fs::read(&staged_path).expect("read staged copy"),
        input.payload,
        "受控暂存副本内容必须与源图逐字节一致"
    );
    (sid, staged_path)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[allow(clippy::too_many_lines)]
async fn imb_006_dual_instance_shared_pool_shutdown_and_fault_recovery() {
    use auriga_node::test_support::runtime::HostShutdownOutcome;
    use auriga_platform::lock::DirectoryLock;
    use auriga_platform::process::spawner::Outcome;

    // IMB-006：双实例 A、B 共享进程创建池，各自运行真实受管进程与真实宿主会话暂存操作；
    // 1) 运行中复测：实例 A 真实会话回合结束后的定时文件清理遭遇阻断，发出 staged_remove_incomplete，留存受控残渣且不影响 B；
    // 2) 真实宿主停机中双故障同窗：实例 A 另一真实会话的在途暂存副本（持有 ResourceLease，30s 定时未到期）
    //    被阻断删除，同时注入进程回收失败 + ready/late 并发票据，在同一 host_a.shutdown_with_timeout 窗口内：
    //    - 证明真实宿主停机 Step 3 确实执行了文件清理并受阻（staged_cleanup_incomplete & staged_directory_retained 递增）；
    //    - 证明 Step 1 关闭准入、ready/late 票据按 ScopeClosed 回收并因故障进入 RecoveryFailed；
    //    - 证明 Step 3 归零前严格保持 host.lock 且绝不提前进入 Step 4 存储排空；
    // 3) A 阻塞停机期间同池实例 B 持续健康运行、新建受管进程与活跃暂存副本逐字节完好；
    // 4) 解除 A 进程回收故障后，继续等待同一次停机完成 Step 3 -> Step 4 存储排空 -> Step 5 释放锁；
    // 5) 释放两处文件阻断句柄后冷启动 A2，清扫运行中残渣、停机中残渣与确认孤儿，绝不触碰 B 活跃暂存副本。
    let counters = ensure_staged_warn_counters();
    let tmp_a = support::TempTestDir::new("imb006-inst-a");
    let tmp_b = support::TempTestDir::new("imb006-inst-b");
    let ws_a = tmp_a.sub("workspace-a");
    let ws_b = tmp_b.sub("workspace-b");
    std::fs::create_dir_all(&ws_a).unwrap();
    std::fs::create_dir_all(&ws_b).unwrap();
    let wire_a = tmp_a.sub("wire-a.jsonl");
    let wire_b = tmp_b.sub("wire-b.jsonl");
    let paths_a = HostPaths::from_data_dir(tmp_a.sub("data"), tmp_a.sub("logs")).unwrap();
    let paths_b = HostPaths::from_data_dir(tmp_b.sub("data"), tmp_b.sub("logs")).unwrap();

    let host_a = Arc::new(
        HeadlessHost::start(build_codex_host_config(paths_a.clone(), &wire_a))
            .expect("start host A"),
    );
    let host_b = Arc::new(
        HeadlessHost::start(build_codex_host_config(paths_b.clone(), &wire_b))
            .expect("start host B"),
    );
    let scope_a = host_a.process_registry();
    let scope_b = host_b.process_registry();

    // A、B 各自拉起独立受管进程，且 B 建立真实宿主活跃暂存副本（30s 长窗口，确保全程活跃）。
    let proc_a = launch(scope_a, false).await.expect("launch proc A");
    let proc_b1 = launch(scope_b, false).await.expect("launch proc B1");

    host_b
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_secs(30));
    let mut big_png_b = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png_b.resize(2 * 1024 * 1024 + 64, 0x42);
    let mut client_b = support::InProcessProtocolClient::connect_local_owner(&host_b).await;
    let (_sid_b, staged_b) = run_real_codex_staged_image_turn(
        &host_b,
        &mut client_b,
        &ws_b,
        &wire_b,
        StagedTurnInput {
            blob_id: "00b1060000000001",
            payload: &big_png_b,
            title: "live-b",
            sub_id: "sub-imb006-b",
        },
    )
    .await;

    // 1) 运行中复测：A 设置 400ms 延迟清理，通过真实 Codex 会话生成暂存文件并立即加文件删除锁；
    //    等待运行中定时清理真实执行并触发 staged_remove_incomplete。
    host_a
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_millis(400));
    let mut big_png_a_rt = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png_a_rt.resize(2 * 1024 * 1024 + 64, 0x31);
    let mut client_a = support::InProcessProtocolClient::connect_local_owner(&host_a).await;
    let remove_before = counters.remove_incomplete.load(Ordering::SeqCst);
    let (_sid_a_rt, staged_a_runtime) = run_real_codex_staged_image_turn(
        &host_a,
        &mut client_a,
        &ws_a,
        &wire_a,
        StagedTurnInput {
            blob_id: "00a1060000000001",
            payload: &big_png_a_rt,
            title: "runtime-fail-a",
            sub_id: "sub-imb006-a-rt",
        },
    )
    .await;
    let file_lock_guard_runtime = hold_file_delete_block(&staged_a_runtime);
    until_labeled("runtime staged_remove_incomplete", || {
        counters.remove_incomplete.load(Ordering::SeqCst) > remove_before
    })
    .await;
    eprintln!(
        "IMB-006 runtime_file_fault=observed remove_incomplete_delta={}",
        counters.remove_incomplete.load(Ordering::SeqCst) - remove_before
    );
    assert!(
        staged_a_runtime.is_file(),
        "运行中文件回收持续受阻时，有界重试结束后应留下受控残渣待释放后由冷启动清扫"
    );
    assert_eq!(
        std::fs::read(&staged_b).expect("read B during A runtime fault"),
        big_png_b,
        "A 运行中文件回收失败绝不得影响 B 活跃暂存副本"
    );

    // 2) 为真实宿主停机窗口准备尚未开始清理的在途暂存文件（30s 长延迟，持有 ResourceLease）+ 并发票据 + 进程回收故障。
    host_a
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_secs(30));
    let mut big_png_a_sd = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png_a_sd.resize(2 * 1024 * 1024 + 64, 0x32);
    let (_sid_a_sd, staged_a_shutdown) = run_real_codex_staged_image_turn(
        &host_a,
        &mut client_a,
        &ws_a,
        &wire_a,
        StagedTurnInput {
            blob_id: "00a1060000000002",
            payload: &big_png_a_sd,
            title: "shutdown-fail-a",
            sub_id: "sub-imb006-a-sd",
        },
    )
    .await;
    assert_ne!(
        staged_a_shutdown, staged_a_runtime,
        "停机窗口在途暂存文件必须是独立新建的真实会话暂存副本"
    );
    assert!(
        scope_a.snapshot().resources >= 1,
        "停机前真实会话必须仍持有受控暂存 ResourceLease，不能预先由独立清理器完成"
    );
    let file_lock_guard_shutdown = hold_file_delete_block(&staged_a_shutdown);
    let cleanup_incomplete_before = counters.cleanup_incomplete.load(Ordering::SeqCst);

    // 在关闭 A 前向共享池投递两张 A 票据（ready_ticket 已就绪、late_ticket 卡在创建钩子）
    let mut pipe_spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
    pipe_spec.args = vec!["--ignored".into(), "--exact".into(), "pipe_child".into()];
    pipe_spec
        .env_overrides
        .insert("AURI_TEST_PIPE".into(), "1".into());
    let mut ready_ticket = scope_a.submit(pipe_spec.clone()).expect("submit ready A");
    until(|| scope_a.snapshot().ready >= 1).await;

    let (hook_entered_tx, hook_entered_rx) = std::sync::mpsc::sync_channel(1);
    let (hook_release_tx, hook_release_rx) = std::sync::mpsc::sync_channel(1);
    let mut late_ticket = scope_a
        .submit_instrumented(
            pipe_spec.clone(),
            Box::new(move || {
                let _ = hook_entered_tx.send(());
                let _ = hook_release_rx.recv_timeout(Duration::from_secs(10));
            }),
        )
        .expect("submit late A");
    hook_entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("late ticket entered shared creator pool");

    // 注入 A 进程回收失败并触发 proc_a 停机失败进入未确认恢复队列。
    scope_a.inject_termination_failure(true);
    let shut_err = proc_a.shutdown().await.expect_err("A 回收注入失败必须报错");
    assert!(matches!(shut_err, DriverError::ShutdownFailed { .. }));
    until(|| scope_a.snapshot().pending.remaining >= 1).await;

    // 3) 发起真实宿主 A 限时停机：
    //    在途文件清理故障（Step 3 sessions -> StagedAttachmentCleanup::shutdown）与进程回收故障在同一停机窗口并发发生。
    drop(client_a);
    let pending_snap = host_a
        .shutdown_with_timeout(Duration::from_millis(300))
        .await
        .expect_err("存在在途文件清理与未确认进程回收故障时 A 限时停机必须报未完成");
    assert!(
        pending_snap.pending.remaining >= 1
            || pending_snap.creating >= 1
            || pending_snap.resources >= 1,
        "未完成快照必须如实汇报未确认进程、创建中或受控暂存资源：{pending_snap:?}"
    );
    assert_eq!(
        host_a.shutdown_diagnostics_for_test().outcome,
        HostShutdownOutcome::WaitTimeout,
        "停机窗口受阻时诊断结果分类必须为 WaitTimeout"
    );

    // 并发接管已就绪但尚未移交的票据，在关闭准入后必须按 ScopeClosed 回收而非交出。
    assert!(
        matches!(
            ready_ticket.take_ready(),
            Some(Err(LaunchFault::ScopeClosed))
        ),
        "关闭 A 后未接管的 ready 票据必须退回 ScopeClosed 并由 A 回收"
    );
    // 放行在创建池中迟到完成的票据：已受理但创建过程中遭遇关闭的资源归 A 自动回收，不外泄。
    hook_release_tx.send(()).unwrap();
    until(|| scope_a.snapshot().creating == 0).await;
    assert!(
        matches!(
            late_ticket.take_ready(),
            Some(Err(LaunchFault::ScopeClosed))
        ),
        "迟到投递完成的票据必须返回 ScopeClosed 并留在 A 回收队列"
    );
    assert_eq!(
        late_ticket.outcome(),
        Outcome::RecoveryFailed,
        "A 处于终止故障注入期间，迟到投递被关闭域拦截后应报告 RecoveryFailed 并转入未确认恢复队列"
    );

    // 铁证：在同一次真实宿主停机窗口内，A 的真实会话文件清理必须已经执行并真实受阻（绝非预先完成的独立清理器）。
    // 注：cleanup() 在有界重试预算耗尽（Kind::Budget）时记录 staged_cleanup_incomplete 并立即返回，保留受控目录及残渣。
    until_labeled(
        "shutdown staged_cleanup_incomplete and step3 registry substage",
        || {
            counters.cleanup_incomplete.load(Ordering::SeqCst) > cleanup_incomplete_before
                && host_a.shutdown_diagnostics_for_test().step3_substage == Some("registry")
        },
    )
    .await;
    let cleanup_delta =
        counters.cleanup_incomplete.load(Ordering::SeqCst) - cleanup_incomplete_before;
    eprintln!(
        "IMB-006 shutdown_window_dual_fault=observed cleanup_incomplete_delta={cleanup_delta} step3_substage={:?}",
        host_a.shutdown_diagnostics_for_test().step3_substage
    );
    assert!(
        staged_a_shutdown.is_file()
            && staged_a_shutdown
                .parent()
                .is_some_and(std::path::Path::is_dir),
        "宿主停机期间受阻的在途暂存文件与受控会话目录必须保留残渣"
    );
    let snap_mid = scope_a.snapshot();
    assert!(
        snap_mid.pending.remaining >= 1 && snap_mid.failed >= 1 && !snap_mid.drained(),
        "原故障进程（pending.remaining）与共享池票据回收失败（failed）均须阻止域归零：{snap_mid:?}"
    );

    // 4) 核心次序断言：Step 3 归零前必须保持 host.lock 且绝未进入 Step 4 存储排空！
    let diag_blocked = host_a.shutdown_diagnostics_for_test();
    assert_eq!(
        diag_blocked.current_step, 3,
        "未确认回收归零前停机必须停留在 Step 3：{diag_blocked:?}"
    );
    assert_eq!(
        diag_blocked.step3_substage,
        Some("registry"),
        "Step 3 停机完成受阻文件清理后应停留在 registry 等待进程归零：{diag_blocked:?}"
    );
    assert!(
        diag_blocked.step3_sessions_ms.is_some()
            && diag_blocked.step3_harness_ms.is_some()
            && diag_blocked.step3_wait_registry_ms.is_none(),
        "停机窗口内 sessions 与 harness 子阶段已推进且 registry 尚未归零：{diag_blocked:?}"
    );
    assert!(
        !diag_blocked.completed
            && diag_blocked.step_ms[2].is_none()
            && diag_blocked.step4_drain_ok.is_none()
            && diag_blocked.step4_store_shutdown_ok.is_none(),
        "Step 3 归零前严禁提前排空或关闭存储：{diag_blocked:?}"
    );
    assert!(
        DirectoryLock::try_acquire(&paths_a.lock_file, None).is_err(),
        "未确认回收归零前 A 的 host.lock 必须保持锁定"
    );
    // 关闭准入后向 A 并发提交新受管进程必须被 ScopeClosed 拒绝。
    assert!(matches!(
        launch(scope_a, false).await,
        Err(DriverError::Launch(LaunchFault::ScopeClosed))
    ));

    // 5) A 阻塞停机期间，同池实例 B 必须持续运行并允许继续新建受管进程与保持暂存副本逐字节完好。
    assert!(proc_b1.is_alive(), "实例 B 原受管进程必须不受 A 故障影响");
    let proc_b2 = launch(scope_b, false)
        .await
        .expect("A 故障停机期间实例 B 必须可新建受管进程");
    assert!(proc_b2.is_alive());
    assert_eq!(
        std::fs::read(&staged_b).expect("read B during A shutdown fault"),
        big_png_b,
        "实例 B 活跃暂存副本在 A 停机故障期间必须逐字节保持完好"
    );

    // 6) 解除 A 进程回收故障，继续等待同一次关闭收尾：
    //    Step 3 归零 -> Step 4 排空关闭存储 -> Step 5 释放 host.lock。
    scope_a.inject_termination_failure(false);
    host_a
        .shutdown_with_timeout(Duration::from_secs(10))
        .await
        .expect("解除故障后 A 继续等待同一停机必须成功收敛");
    let diag_done = host_a.shutdown_diagnostics_for_test();
    assert_eq!(diag_done.outcome, HostShutdownOutcome::Completed);
    assert!(diag_done.completed, "收敛后五步停机必须 completed=true");
    assert_eq!(diag_done.step3_substage, Some("done"));
    assert_eq!(diag_done.step4_drain_ok, Some(true));
    assert_eq!(diag_done.step4_store_shutdown_ok, Some(true));
    assert!(
        diag_done.step_ms.iter().all(Option::is_some),
        "全部五步耗时必须记录完成：{diag_done:?}"
    );
    assert!(scope_a.snapshot().drained());
    assert_eq!(
        ready_ticket.outcome(),
        Outcome::Reclaimed,
        "解除故障收敛后 ready_ticket 必须最终转为 Reclaimed"
    );
    assert_eq!(
        late_ticket.outcome(),
        Outcome::Reclaimed,
        "解除故障收敛后迟到投递票据必须从 RecoveryFailed 最终转为 Reclaimed"
    );
    drop(host_a);
    let relock_a = DirectoryLock::try_acquire(&paths_a.lock_file, None)
        .expect("A 停机彻底归零并排空存储后必须释放 host.lock");
    drop(relock_a);

    // 释放 A 两处文件占用锁并额外预置一条孤儿残渣 -> 冷启动 A2：
    // 必须同时清扫运行中残渣、停机中残渣与确认孤儿，绝不触碰 B 的活跃暂存副本。
    drop(file_lock_guard_runtime);
    drop(file_lock_guard_shutdown);
    assert!(
        staged_a_runtime.is_file() && staged_a_shutdown.is_file(),
        "释放占用后此前运行中与停机中文件回收失败残渣均应在 A 受控目录，待 A2 冷启动清扫"
    );
    let orphan_a = paths_a
        .data_dir
        .join("runtime/staged-attachments/codex/s-777-1-888/1-orphan.png");
    std::fs::create_dir_all(orphan_a.parent().unwrap()).unwrap();
    std::fs::write(&orphan_a, b"orphan-a").unwrap();

    let mut cfg_a2 = HeadlessHostConfig::for_paths(paths_a.clone()).unwrap();
    cfg_a2.keyvault_prefer_hardware = false;
    cfg_a2.bind_local_ipc = false;
    let host_a2 = Arc::new(HeadlessHost::start(cfg_a2).expect("cold restart host A2"));
    assert!(!orphan_a.exists(), "冷启动 A2 必须清扫本实例确认孤儿");
    assert!(
        !staged_a_runtime.exists(),
        "冷启动 A2 必须清扫此前 A 运行中文件回收失败遗留的受控残渣"
    );
    assert!(
        !staged_a_shutdown.exists(),
        "冷启动 A2 必须清扫此前 A 真实停机窗口文件回收失败遗留的受控残渣"
    );
    assert_eq!(
        std::fs::read(&staged_b).expect("read B after A2 cold start"),
        big_png_b,
        "冷启动 A2 绝不可误删或改写并发实例 B 的活跃暂存副本"
    );

    // 最终优雅停机 A2（附带正常态迟到投递 Reclaimed 验证）与 B，验证进程与锁全部归零。
    proc_b1.shutdown().await.unwrap();
    proc_b2.shutdown().await.unwrap();
    drop(client_b);
    let scope_a2 = host_a2.process_registry();
    let (a2_hook_entered_tx, a2_hook_entered_rx) = std::sync::mpsc::sync_channel(1);
    let (a2_hook_release_tx, a2_hook_release_rx) = std::sync::mpsc::sync_channel(1);
    let mut late_a2_ticket = scope_a2
        .submit_instrumented(
            pipe_spec.clone(),
            Box::new(move || {
                let _ = a2_hook_entered_tx.send(());
                let _ = a2_hook_release_rx.recv_timeout(Duration::from_secs(10));
            }),
        )
        .expect("submit normal late ticket to A2");
    a2_hook_entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("A2 late ticket entered shared pool");
    let a2_shutdown_task = tokio::spawn({
        let h = Arc::clone(&host_a2);
        async move { h.shutdown_with_timeout(Duration::from_secs(8)).await }
    });
    until(|| scope_a2.snapshot().blocked.is_some()).await;
    a2_hook_release_tx.send(()).unwrap();
    a2_shutdown_task.await.unwrap().unwrap();
    assert!(matches!(
        late_a2_ticket.take_ready(),
        Some(Err(LaunchFault::ScopeClosed))
    ));
    assert_eq!(
        late_a2_ticket.outcome(),
        Outcome::Reclaimed,
        "无故障停机期间迟到投递必须被直接回收为 Outcome::Reclaimed"
    );
    host_b
        .shutdown_with_timeout(Duration::from_secs(8))
        .await
        .unwrap();
    assert!(host_a2.process_registry().snapshot().drained());
    assert!(host_b.process_registry().snapshot().drained());
    drop(host_a2);
    drop(host_b);
    drop(DirectoryLock::try_acquire(&paths_a.lock_file, None).unwrap());
    drop(DirectoryLock::try_acquire(&paths_b.lock_file, None).unwrap());
}

struct FileDeleteBlockGuard {
    #[cfg(windows)]
    _file: std::fs::File,
    #[cfg(unix)]
    parent: std::path::PathBuf,
}

impl Drop for FileDeleteBlockGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.parent, std::fs::Permissions::from_mode(0o700));
        }
    }
}

fn hold_file_delete_block(path: &std::path::Path) -> FileDeleteBlockGuard {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0b011) // 拒绝 FILE_SHARE_DELETE，确定性阻塞文件删除
            .open(path)
            .expect("open file denying FILE_SHARE_DELETE");
        assert!(std::fs::remove_file(path).is_err());
        FileDeleteBlockGuard { _file: file }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let parent = path.parent().expect("staged parent").to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o500))
            .expect("set parent read-only");
        assert!(std::fs::remove_file(path).is_err());
        FileDeleteBlockGuard { parent }
    }
}
