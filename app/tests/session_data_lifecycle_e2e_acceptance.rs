#![cfg(windows)]

use std::{
    ffi::OsString,
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    task::Context,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acp_remote::{
    adapters::acp::{
        Connection, ExtensionFields, FenceRejection, Incoming, PollIo, Response, WriteFence,
        WriteIdentity, WriteReport, WriteStep,
    },
    config::TranscriptCacheConfig,
    domain::native_dispatch::NativeDeleteCapability,
    ipc::{self, LocalIpcAddress},
    platform::process_owner::{OwnedProcess, ProcessSpec},
    transcript_cache::{NoProtectedSessions, SystemRetentionClock, TranscriptCacheStore},
};
use sqlx::sqlite::SqliteConnectOptions;
use tokio::{
    io::AsyncReadExt,
    time::{Instant, timeout},
};

const SECRET_P_TOKEN: &str = "SDL015_SECRET_BODY_ALPHA_9481";
const SECRET_GONE_TOKEN: &str = "SDL015_GONE_SECRET_TOKEN_7319";

struct SdlE2eGuard {
    root: PathBuf,
    ipc_address: LocalIpcAddress,
    node_child: Option<Child>,
    driver_child: Option<Child>,
}

impl Drop for SdlE2eGuard {
    fn drop(&mut self) {
        if let Some(mut driver) = self.driver_child.take() {
            let _ = driver.kill();
            let _ = driver.wait();
        }
        if let Some(mut node) = self.node_child.take() {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let addr = self.ipc_address.clone();
                tokio::task::block_in_place(|| {
                    handle.block_on(async {
                        let _ =
                            tokio::time::timeout(Duration::from_secs(6), ipc::stop(&addr)).await;
                    });
                });
            }
            let _ = node.kill();
            let _ = node.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct SdlProcessJob(std::os::windows::io::OwnedHandle);

impl SdlProcessJob {
    /// 创建匿名 Windows Job Object 并挂接守护进程以跟踪完整进程树。
    fn attach(node: &Child) -> Self {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: 匿名 Job Object 无继承句柄，创建后立即检查非空并接管所有权。
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        assert!(!raw.is_null(), "CreateJobObjectW failed");
        // SAFETY: `raw` 为刚创建的有效独占 Job 句柄。
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: `raw` 与 `node` 句柄在调用期间保持有效。
        assert_ne!(
            unsafe { AssignProcessToJobObject(raw, node.as_raw_handle()) },
            0,
            "AssignProcessToJobObject failed"
        );
        Self(job)
    }

    fn totals(&self) -> (u32, u32) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `self.0` 为有效 Job 句柄且输出缓冲区大小精确匹配结构体。
        assert_ne!(
            unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicAccountingInformation,
                    (&raw mut counts).cast(),
                    u32::try_from(std::mem::size_of_val(&counts)).unwrap(),
                    std::ptr::null_mut(),
                )
            },
            0,
            "QueryInformationJobObject failed"
        );
        (counts.TotalProcesses, counts.ActiveProcesses)
    }
}

struct AllowInitFence;

impl WriteFence for AllowInitFence {
    fn check_and_poll(
        &self,
        _: &WriteIdentity,
        _: WriteStep,
        cx: &mut Context<'_>,
        io: &mut dyn PollIo,
    ) -> Result<(), FenceRejection> {
        let _ = io.poll(cx);
        Ok(())
    }
}

struct SdlTempArea {
    temp_root: PathBuf,
    data_dir: PathBuf,
    workspace_dir: PathBuf,
    work_dir: PathBuf,
    peer_state_dir: PathBuf,
    config_path: PathBuf,
    cert_path: PathBuf,
    stdout_log: PathBuf,
    stderr_log: PathBuf,
    origin: String,
    ipc_addr: LocalIpcAddress,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn free_loopback_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback port");
    listener.local_addr().expect("local addr").port()
}

fn toml_escaped(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

fn setup_temp_area() -> SdlTempArea {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_root =
        std::env::temp_dir().join(format!("acp-remote-sdl015-{}-{nanos}", std::process::id()));
    let data_dir = temp_root.join("node-data");
    let workspace_dir = temp_root.join("workspace");
    let work_dir = temp_root.join("driver-work");
    let peer_state_dir = temp_root.join("peer-state");
    for dir in [&data_dir, &workspace_dir, &work_dir, &peer_state_dir] {
        fs::create_dir_all(dir).unwrap();
    }

    let cert =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])
            .expect("generate self-signed cert");
    let cert_path = temp_root.join("node.crt.pem");
    let key_path = temp_root.join("node.key.pem");
    fs::write(&cert_path, cert.cert.pem()).unwrap();
    fs::write(&key_path, cert.signing_key.serialize_pem()).unwrap();

    let port = free_loopback_port();
    let origin = format!("https://127.0.0.1:{port}");
    let config_path = temp_root.join("config.toml");
    let config_toml = format!(
        "data_dir = \"{}\"\nlisten = \"127.0.0.1:{port}\"\ncanonical_origin = \"{origin}\"\ntls_cert = \"{}\"\ntls_key = \"{}\"\n",
        toml_escaped(&data_dir),
        toml_escaped(&cert_path),
        toml_escaped(&key_path),
    );
    fs::write(&config_path, config_toml).unwrap();

    let ipc_addr = LocalIpcAddress::for_data_directory(&data_dir).expect("IPC address");
    SdlTempArea {
        stdout_log: temp_root.join("node-stdout.log"),
        stderr_log: temp_root.join("node-stderr.log"),
        temp_root,
        data_dir,
        workspace_dir,
        work_dir,
        peer_state_dir,
        config_path,
        cert_path,
        origin,
        ipc_addr,
    }
}

fn spawn_daemon(bin: &Path, config_path: &Path, stdout_path: &Path, stderr_path: &Path) -> Child {
    let stdout = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(stdout_path)
        .expect("open stdout log");
    let stderr = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(stderr_path)
        .expect("open stderr log");
    Command::new(bin)
        .arg("--config")
        .arg(config_path)
        .arg("daemon")
        .arg("start")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .expect("spawn acp-remote daemon")
}

async fn wait_node_ready(address: &LocalIpcAddress) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(status) = ipc::status(address).await
            && status.state == "ready"
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for acp-remote ready"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn pair_client(address: &LocalIpcAddress, out_file: &Path) {
    let (mut session, start) = ipc::begin_pairing(address)
        .await
        .expect("begin pairing via IPC");
    fs::write(
        out_file,
        serde_json::to_vec(&serde_json::json!({ "code": start.code })).unwrap(),
    )
    .expect("write pairing code file");
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for browser pairing claim"
        );
        let ev = session.next_event().await.expect("pairing event");
        if ev.event == "pending_confirmation" {
            session.approve().await.expect("approve browser pairing");
            return;
        }
    }
}

async fn wait_driver_signal(driver: &mut Child, path: &Path, timeout_secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while !path.is_file() {
        if driver.try_wait().unwrap().is_some() {
            return false;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for signal {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

fn find_node() -> PathBuf {
    for candidate in [
        PathBuf::from(r"D:\Application\Node\nodejs\node.exe"),
        PathBuf::from(r"C:\Program Files\nodejs\node.exe"),
    ] {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("node.exe")
}

fn find_codex_exe() -> Option<PathBuf> {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app_data).join(r"Programs\OpenAI\Codex\bin\codex.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// 执行单次 `initialize` 握手并映射原生删除能力分类。
async fn handshake_and_classify(
    label: &str,
    connection: &Connection,
    events: &mut acp_remote::adapters::acp::EventReceiver,
) -> serde_json::Value {
    let fallback = serde_json::json!({
        "adapter": label,
        "status": "not-run",
        "reason": "initialize timed out or failed",
    });
    let Ok(init_res) =
        connection.reserve_preferred_initialize(Instant::now() + Duration::from_secs(20))
    else {
        return fallback;
    };
    let Ok(frame) = init_res.encode() else {
        return fallback;
    };
    let Ok(ticket) = connection.enqueue(
        init_res,
        frame,
        Arc::new(AllowInitFence),
        Instant::now() + Duration::from_secs(5),
    ) else {
        return fallback;
    };
    if timeout(Duration::from_secs(5), ticket.wait()).await != Ok(WriteReport::Written) {
        return fallback;
    }
    let init_wait = timeout(Duration::from_secs(15), async {
        while let Ok(Some(event)) = events.next().await {
            if let Incoming::Response {
                response: Response::Initialized(strategy),
                ..
            } = event.incoming()
            {
                return Some(strategy.clone());
            }
        }
        None
    })
    .await;
    let Ok(Some(strategy)) = init_wait else {
        return fallback;
    };
    let negotiated = strategy.negotiated();
    let mapped = match negotiated.capabilities.delete_capability() {
        NativeDeleteCapability::Unsupported => "unsupported",
        NativeDeleteCapability::UnverifiedScope => "unverified_scope",
        NativeDeleteCapability::VerifiedFixedScope => "verified_fixed_scope",
    };
    assert_ne!(
        negotiated.capabilities.delete_capability(),
        NativeDeleteCapability::VerifiedFixedScope,
        "unexpected verified_fixed_scope claimed without upstream contract check for {label}"
    );
    let _ = ExtensionFields::empty();
    serde_json::json!({
        "adapter": label,
        "status": "observed",
        "version": format!("{:?}", strategy.version()),
        "deleteDeclared": negotiated.capabilities.delete,
        "deleteScopeGuardDeclared": negotiated.capabilities.delete_scope_guard,
        "mappedCapability": mapped,
    })
}

/// 在隔离临时目录内只读执行真实 ACP 适配器握手探测，禁止读取或写入用户真实数据目录。
async fn probe_real_adapter_capabilities(
    label: &str,
    node_exe: &Path,
    adapter_entry: &Path,
    extra_env: Vec<(OsString, OsString)>,
    probe_root: &Path,
) -> serde_json::Value {
    if !node_exe.is_file() || !adapter_entry.is_file() {
        return serde_json::json!({
            "adapter": label,
            "status": "not-run",
            "reason": format!("missing entrypoint: {}", adapter_entry.display()),
        });
    }
    let ws = probe_root.join(format!("{label}-ws"));
    fs::create_dir_all(&ws).unwrap();

    let Ok(mut owner) = OwnedProcess::spawn(
        ProcessSpec {
            executable: node_exe.to_path_buf(),
            args: vec![adapter_entry.as_os_str().to_os_string()],
            cwd: ws,
            env: extra_env,
        },
        Instant::now() + Duration::from_secs(20),
    )
    .await
    else {
        return serde_json::json!({
            "adapter": label,
            "status": "not-run",
            "reason": "failed to spawn adapter in isolated workspace",
        });
    };

    let io = owner.take_io().expect("take adapter stdio");
    let mut stderr = io.stderr;
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });
    let Ok((connection, mut events, acp_owner)) = Connection::spawn(io.stdout, io.stdin) else {
        let _ = owner
            .shutdown(Instant::now() + Duration::from_secs(5))
            .await;
        return serde_json::json!({
            "adapter": label,
            "status": "not-run",
            "reason": "failed to establish ACP transport",
        });
    };

    let mut report = handshake_and_classify(label, &connection, &mut events).await;

    drop(connection);
    drop(events);
    let _ = acp_owner
        .shutdown(Instant::now() + Duration::from_secs(5))
        .await;
    let shutdown_report = owner
        .shutdown(Instant::now() + Duration::from_secs(5))
        .await;
    let _ = stderr_task.await;
    if let Ok(rep) = shutdown_report {
        report["activeProcessesAfterStop"] = serde_json::json!(rep.active_processes);
    }
    report
}

/// 扫描文件原始字节流中出现的禁用子串总数（覆盖 SQLite 主库、`-wal`、`-shm` 及节点日志）。
fn count_secret_bytes(paths: &[PathBuf], needles: &[&str]) -> usize {
    let mut hits = 0;
    for p in paths {
        if !p.is_file() {
            continue;
        }
        let Ok(raw) = fs::read(p) else {
            continue;
        };
        let lossy = String::from_utf8_lossy(&raw);
        for needle in needles {
            if lossy.contains(needle) {
                hits += lossy.matches(needle).count();
            }
        }
    }
    hits
}

/// 验证二次重启后平台核心管理锚点表保持完整且被删会话缓存不复现。
async fn verify_restart_and_purge_invariants(
    bin: &Path,
    area: &SdlTempArea,
) -> (i64, i64, i64, usize) {
    let restarted = spawn_daemon(bin, &area.config_path, &area.stdout_log, &area.stderr_log);
    let job_restart = SdlProcessJob::attach(&restarted);
    wait_node_ready(&area.ipc_addr).await;
    ipc::stop(&area.ipc_addr)
        .await
        .expect("ipc stop after restart check");
    let mut restarted = restarted;
    assert!(restarted.wait().expect("restarted exit").success());
    assert_eq!(
        job_restart.totals().1,
        0,
        "restarted daemon job must leave 0 active processes"
    );

    let node_db = area.data_dir.join("node.sqlite3");
    let pool = sqlx::SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&node_db)
            .read_only(true),
    )
    .await
    .expect("open node sqlite read-only");
    let clients_cnt: (i64,) = sqlx::query_as("SELECT count(*) FROM clients")
        .fetch_one(&pool)
        .await
        .expect("query clients");
    let sec_audit_cnt: (i64,) = sqlx::query_as("SELECT count(*) FROM security_audit")
        .fetch_one(&pool)
        .await
        .expect("query security_audit");
    let auto_rel_cnt: (i64,) =
        sqlx::query_as("SELECT count(*) FROM node_session_automatic_releases")
            .fetch_one(&pool)
            .await
            .expect("query node_session_automatic_releases");
    let del_audit_cnt: (i64,) = sqlx::query_as("SELECT count(*) FROM node_session_delete_audit")
        .fetch_one(&pool)
        .await
        .expect("query node_session_delete_audit");
    assert!(
        del_audit_cnt.0 >= 1,
        "expected durable node_session_delete_audit rows after confirmed delete"
    );
    pool.close().await;

    let cache_db = area.data_dir.join("transcript-cache.sqlite3");
    let cache_pool = sqlx::SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&cache_db)
            .read_only(true),
    )
    .await
    .expect("open transcript cache sqlite read-only");
    let gone_present: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM transcript_sessions WHERE native_session_id = 'ext-sdl015-gone'",
    )
    .fetch_one(&cache_pool)
    .await
    .expect("query cache sessions");
    cache_pool.close().await;

    let store = TranscriptCacheStore::open(
        cache_db,
        TranscriptCacheConfig::default(),
        Arc::new(SystemRetentionClock),
        Arc::new(NoProtectedSessions),
    )
    .await
    .expect("reopen transcript cache store");
    store.shutdown().await.expect("shutdown cache store");

    (
        clients_cnt.0,
        sec_audit_cnt.0,
        auto_rel_cnt.0,
        usize::try_from(gone_present.0).unwrap_or(usize::MAX),
    )
}

/// 运行双无痕 Edge 浏览器受控端到端测试脚本，并返回零活跃进程校验结果。
async fn run_controlled_browser_phase(
    guard: &mut SdlE2eGuard,
    area: &SdlTempArea,
    repo: &Path,
    driver_out: &Path,
    job: &SdlProcessJob,
) {
    let driver_cfg = area.temp_root.join("driver-config.json");
    let scripts = repo.join("clients/web/tests/e2e");
    fs::write(
        &driver_cfg,
        serde_json::to_vec_pretty(&serde_json::json!({
            "origin": area.origin,
            "certPath": area.cert_path,
            "workspaceDir": area.workspace_dir,
            "workDir": area.work_dir,
            "peerStateDir": area.peer_state_dir,
            "peerScript": scripts.join("session-data-lifecycle-peer.mjs"),
            "evidenceOut": driver_out,
            "secretToken": SECRET_P_TOKEN,
            "goneSecretToken": SECRET_GONE_TOKEN,
        }))
        .unwrap(),
    )
    .unwrap();

    guard.driver_child = Some(
        Command::new("node")
            .arg(scripts.join("session-data-lifecycle.mjs"))
            .arg("--config")
            .arg(&driver_cfg)
            .current_dir(repo)
            .stdin(Stdio::null())
            .spawn()
            .expect("spawn SDL-015 headless Edge CDP driver"),
    );

    pair_client(&area.ipc_addr, &area.work_dir.join("pairing-a.json")).await;
    assert!(
        wait_driver_signal(
            guard.driver_child.as_mut().unwrap(),
            &area.work_dir.join("pair-a-done.json"),
            60
        )
        .await,
        "Client A pairing signal missing"
    );
    pair_client(&area.ipc_addr, &area.work_dir.join("pairing-b.json")).await;

    let driver_status = guard.driver_child.take().unwrap().wait().unwrap();
    assert!(
        driver_status.success(),
        "SDL-015 browser driver failed: {driver_status}"
    );

    ipc::stop(&area.ipc_addr).await.expect("ipc stop after E2E");
    assert!(
        guard.node_child.take().unwrap().wait().unwrap().success(),
        "initial node daemon did not exit cleanly"
    );
    assert_eq!(
        job.totals().1,
        0,
        "zero active processes in Job Object after initial stop"
    );
}

/// 在独立隔离目录中探测本机 `codex-acp` 与 `pi-acp` 的真实初始化能力声明。
async fn collect_real_adapter_reports(repo: &Path, probe_root: &Path) -> Vec<serde_json::Value> {
    let node_exe = find_node();
    let codex_adapter =
        repo.join(r"testing\probes\codex-session-loop\node_modules\@agentclientprotocol\codex-acp\dist\index.js");
    let codex_report = match find_codex_exe() {
        Some(codex) => {
            let codex_home = probe_root.join("codex-home");
            fs::create_dir_all(&codex_home).unwrap();
            probe_real_adapter_capabilities(
                "codex-acp",
                &node_exe,
                &codex_adapter,
                vec![
                    (OsString::from("CODEX_HOME"), codex_home.into_os_string()),
                    (OsString::from("CODEX_PATH"), codex.into_os_string()),
                    (OsString::from("NO_BROWSER"), OsString::from("1")),
                    (
                        OsString::from("INITIAL_AGENT_MODE"),
                        OsString::from("read-only"),
                    ),
                ],
                probe_root,
            )
            .await
        }
        None => serde_json::json!({
            "adapter": "codex-acp",
            "status": "not-run",
            "reason": "codex.exe not found under LOCALAPPDATA",
        }),
    };

    let pi_adapter =
        repo.join(r"testing\probes\pi-harness\discovery\node_modules\pi-acp\dist\index.js");
    let pi_home = probe_root.join("pi-home");
    let pi_agent = probe_root.join("pi-agent");
    let pi_sessions = probe_root.join("pi-sessions");
    for d in [&pi_home, &pi_agent, &pi_sessions] {
        fs::create_dir_all(d).unwrap();
    }
    let pi_report = probe_real_adapter_capabilities(
        "pi-acp",
        &node_exe,
        &pi_adapter,
        vec![
            (OsString::from("HOME"), pi_home.clone().into_os_string()),
            (OsString::from("USERPROFILE"), pi_home.into_os_string()),
            (
                OsString::from("PI_CODING_AGENT_DIR"),
                pi_agent.into_os_string(),
            ),
            (
                OsString::from("PI_CODING_AGENT_SESSION_DIR"),
                pi_sessions.into_os_string(),
            ),
        ],
        probe_root,
    )
    .await;
    vec![codex_report, pi_report]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "SDL-015: requires npm run build:rust and headless Edge"]
async fn sdl_015_real_node_dual_edge_and_adapter_probe_e2e() {
    let repo = repo_root();
    let area = setup_temp_area();
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    assert!(bin.is_file(), "missing binary at {}", bin.display());

    let mut guard = SdlE2eGuard {
        root: area.temp_root.clone(),
        ipc_address: area.ipc_addr.clone(),
        node_child: Some(spawn_daemon(
            &bin,
            &area.config_path,
            &area.stdout_log,
            &area.stderr_log,
        )),
        driver_child: None,
    };
    let job = SdlProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;

    let evidence_out = repo.join("testing/runs/deliver-session-data-lifecycle/sdl-015-e2e.json");
    if let Some(parent) = evidence_out.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let driver_out = area.work_dir.join("driver-evidence.json");
    run_controlled_browser_phase(&mut guard, &area, &repo, &driver_out, &job).await;

    let (clients_cnt, sec_audit_cnt, auto_rel_cnt, gone_present) =
        verify_restart_and_purge_invariants(&bin, &area).await;
    assert!(
        clients_cnt >= 2,
        "expected paired clients >= 2, got {clients_cnt}"
    );
    assert!(sec_audit_cnt >= 1, "expected security_audit intact");
    assert_eq!(auto_rel_cnt, 0, "unexpected stale auto_release rows");
    assert_eq!(
        gone_present, 0,
        "deleted session still present in cache after restart"
    );

    let real_adapters =
        collect_real_adapter_reports(&repo, &area.temp_root.join("real-adapter-probes")).await;

    let scan_targets = vec![
        area.data_dir.join("node.sqlite3"),
        area.data_dir.join("node.sqlite3-wal"),
        area.data_dir.join("node.sqlite3-shm"),
        area.data_dir.join("transcript-cache.sqlite3"),
        area.data_dir.join("transcript-cache.sqlite3-wal"),
        area.data_dir.join("transcript-cache.sqlite3-shm"),
        area.stdout_log.clone(),
        area.stderr_log.clone(),
        driver_out.clone(),
    ];
    let leak_hits = count_secret_bytes(&scan_targets, &[SECRET_P_TOKEN, SECRET_GONE_TOKEN]);
    assert_eq!(
        leak_hits, 0,
        "deleted transcript secret markers leaked into disk/WAL/logs/driver report"
    );

    let browser_report: serde_json::Value =
        serde_json::from_slice(&fs::read(&driver_out).expect("read driver report")).unwrap();
    let final_report = serde_json::json!({
        "browser": browser_report,
        "restartInvariants": {
            "clientsCount": clients_cnt,
            "securityAuditCount": sec_audit_cnt,
            "goneCacheRows": gone_present,
            "activeJobProcessesAfterStop": job.totals().1,
        },
        "storageLeakScanHits": leak_hits,
        "realAdapters": real_adapters,
    });
    fs::write(
        &evidence_out,
        serde_json::to_vec_pretty(&final_report).unwrap(),
    )
    .unwrap();

    let root_check = area.temp_root.clone();
    drop(guard);
    assert!(!root_check.exists(), "temp root still exists after drop");
    assert!(
        TcpListener::bind(area.origin.trim_start_matches("https://")).is_ok(),
        "loopback port not released"
    );
}
