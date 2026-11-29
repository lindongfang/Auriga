#![cfg(windows)]

use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acp_remote::ipc::{self, LocalIpcAddress};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};

struct AstE2eGuard {
    root: PathBuf,
    ipc_address: LocalIpcAddress,
    node_child: Option<Child>,
    driver_child: Option<Child>,
}

impl Drop for AstE2eGuard {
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

struct AstProcessJob(std::os::windows::io::OwnedHandle);

impl AstProcessJob {
    fn attach(node: &Child) -> Self {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: anonymous job without inherited handles; validated non-null before wrapping.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        assert!(!raw.is_null(), "CreateJobObjectW failed");
        // SAFETY: `raw` is a valid newly created job handle owned exclusively here.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: `raw` and `node` handle outlive this call.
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
        // SAFETY: valid job handle and correctly sized accounting buffer.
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

struct AstTempArea {
    temp_root: PathBuf,
    data_dir: PathBuf,
    workspace_dir: PathBuf,
    work_dir: PathBuf,
    peer_state_dir: PathBuf,
    config_path: PathBuf,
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

fn setup_temp_area(tag: &str) -> AstTempArea {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_root =
        std::env::temp_dir().join(format!("acp-remote-{tag}-{}-{nanos}", std::process::id()));
    let data_dir = temp_root.join("node-data");
    let workspace_dir = temp_root.join("workspace");
    let work_dir = temp_root.join("driver-work");
    let peer_state_dir = temp_root.join("peer-state");
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(&workspace_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(&peer_state_dir).unwrap();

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
    AstTempArea {
        temp_root,
        data_dir,
        workspace_dir,
        work_dir,
        peer_state_dir,
        config_path,
        origin,
        ipc_addr,
    }
}

fn spawn_daemon(bin: &Path, config_path: &Path) -> Child {
    Command::new(bin)
        .arg("--config")
        .arg(config_path)
        .arg("daemon")
        .arg("start")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn acp-remote daemon")
}

async fn wait_node_ready(address: &LocalIpcAddress) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(status) = ipc::status(address).await
            && status.state == "ready"
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    while !path.is_file() {
        if driver.try_wait().unwrap().is_some() {
            return false;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for signal {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

async fn pair_two_browsers(ipc_addr: &LocalIpcAddress, work_dir: &Path, driver: &mut Child) {
    pair_client(ipc_addr, &work_dir.join("pairing-a.json")).await;
    wait_driver_signal(driver, &work_dir.join("pair-a-done.json"), 60).await;
    pair_client(ipc_addr, &work_dir.join("pairing-b.json")).await;
}

async fn verify_ast015_pruned_sqlite(data_dir: &Path) -> (i64, i64) {
    let node_pool = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(data_dir.join("node.sqlite3"))
            .read_only(true),
    )
    .await
    .unwrap();
    let old_parent_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM node_session_parents WHERE child_native_id LIKE '%old-worker%'",
    )
    .fetch_one(&node_pool)
    .await
    .unwrap();
    node_pool.close().await;
    assert_eq!(old_parent_rows, 0, "old-worker edge pruned on sync");

    let cache_pool = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(data_dir.join("transcript-cache.sqlite3"))
            .read_only(true),
    )
    .await
    .unwrap();
    let old_cache_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transcript_sessions WHERE native_session_id LIKE '%old-worker%'",
    )
    .fetch_one(&cache_pool)
    .await
    .unwrap();
    cache_pool.close().await;
    assert_eq!(old_cache_rows, 0, "old-worker cache pruned on sync");
    (old_parent_rows, old_cache_rows)
}

async fn run_ast015_restart_and_offline(
    area: &AstTempArea,
    bin: &Path,
    guard: &mut AstE2eGuard,
    job: &mut AstProcessJob,
) -> (u32, u32) {
    let restart_sig = area.work_dir.join("before-restart");
    assert!(
        wait_driver_signal(guard.driver_child.as_mut().unwrap(), &restart_sig, 90).await,
        "driver exited before restart signal"
    );
    ipc::stop(&area.ipc_addr).await.expect("ipc stop");
    assert!(guard.node_child.as_mut().unwrap().wait().unwrap().success());
    assert_eq!(job.totals().1, 0, "all peer processes exited on restart");

    fs::write(area.peer_state_dir.join("fail-spawn"), b"1").unwrap();
    guard.node_child = Some(spawn_daemon(bin, &area.config_path));
    *job = AstProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;
    fs::write(area.work_dir.join("before-restart.done"), b"{}").unwrap();

    let before_off = area.work_dir.join("before-offline-paging");
    assert!(
        wait_driver_signal(guard.driver_child.as_mut().unwrap(), &before_off, 60).await,
        "driver exited before offline paging"
    );
    let settle_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while job.totals().1 > 0 && tokio::time::Instant::now() < settle_deadline {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let totals_before = job.totals().0;
    fs::write(area.work_dir.join("before-offline-paging.done"), b"{}").unwrap();

    let after_off = area.work_dir.join("after-offline-paging");
    assert!(
        wait_driver_signal(guard.driver_child.as_mut().unwrap(), &after_off, 60).await,
        "driver exited during offline paging"
    );
    let totals_after = job.totals().0;
    assert_eq!(
        totals_after, totals_before,
        "offline child paging must spawn 0 processes"
    );
    fs::write(area.work_dir.join("after-offline-paging.done"), b"{}").unwrap();
    (totals_before, totals_after)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "AST-015: requires npm run build:rust, Edge and Playwright"]
async fn ast_015_controlled_dual_browser_e2e() {
    let repo = repo_root();
    let area = setup_temp_area("ast015");
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    assert!(bin.is_file(), "missing binary at {}", bin.display());

    let mut guard = AstE2eGuard {
        root: area.temp_root.clone(),
        ipc_address: area.ipc_addr.clone(),
        node_child: Some(spawn_daemon(&bin, &area.config_path)),
        driver_child: None,
    };
    let mut job = AstProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;

    let evidence_out = repo.join("testing/runs/deliver-agent-session-tree/ast-015-e2e.json");
    if let Some(parent) = evidence_out.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let driver_cfg = area.temp_root.join("driver-config.json");
    let scripts = repo.join("clients/web/tests/e2e");
    fs::write(
        &driver_cfg,
        serde_json::to_vec_pretty(&serde_json::json!({
            "origin": area.origin,
            "workspaceDir": area.workspace_dir,
            "workDir": area.work_dir,
            "peerStateDir": area.peer_state_dir,
            "peerScript": scripts.join("ast-v2-peer.mjs"),
            "evidenceOut": evidence_out,
        }))
        .unwrap(),
    )
    .unwrap();

    guard.driver_child = Some(
        Command::new("node")
            .arg(scripts.join("agent-session-tree.mjs"))
            .arg("--config")
            .arg(&driver_cfg)
            .current_dir(&repo)
            .stdin(Stdio::null())
            .spawn()
            .expect("spawn Playwright AST-015 driver"),
    );

    pair_two_browsers(
        &area.ipc_addr,
        &area.work_dir,
        guard.driver_child.as_mut().unwrap(),
    )
    .await;
    let (totals_before, totals_after) =
        run_ast015_restart_and_offline(&area, &bin, &mut guard, &mut job).await;

    let driver_status = guard.driver_child.take().unwrap().wait().unwrap();
    assert!(
        driver_status.success(),
        "AST-015 browser driver failed: {driver_status}"
    );

    ipc::stop(&area.ipc_addr).await.expect("ipc stop after E2E");
    assert!(guard.node_child.as_mut().unwrap().wait().unwrap().success());
    assert_eq!(
        job.totals().1,
        0,
        "zero active processes in Job Object after stop"
    );

    let (old_parent_rows, old_cache_rows) = verify_ast015_pruned_sqlite(&area.data_dir).await;

    let mut report: serde_json::Value =
        serde_json::from_slice(&fs::read(&evidence_out).unwrap()).unwrap();
    report["nodeChecks"] = serde_json::json!({
        "offlineNewJobProcesses": totals_after - totals_before,
        "activeJobProcessesAfterStop": job.totals().1,
        "prunedOldWorkerRows": old_parent_rows,
        "prunedOldWorkerCacheRows": old_cache_rows
    });
    fs::write(&evidence_out, serde_json::to_vec_pretty(&report).unwrap()).unwrap();

    let root_check = area.temp_root.clone();
    drop(guard);
    assert!(
        !root_check.exists(),
        "temp dir must be removed: {}",
        root_check.display()
    );
    assert!(TcpListener::bind(area.origin.trim_start_matches("https://")).is_ok());
}

fn collect_secret_tokens(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) if s.len() >= 24 => out.push(s.clone()),
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_secret_tokens(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_secret_tokens(v, out);
            }
        }
        _ => {}
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn prepare_isolated_codex(
    repo: &Path,
    temp_root: &Path,
) -> Option<(PathBuf, PathBuf, PathBuf, Vec<String>)> {
    let adapter = repo.join(
        "testing/probes/codex-session-loop/node_modules/@agentclientprotocol/codex-acp/dist/index.js",
    );
    let codex = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Programs/OpenAI/Codex/bin/codex.exe");
    let source = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex");
    let auth = source.join("auth.json");
    if !adapter.is_file() || !codex.is_file() || !auth.is_file() {
        return None;
    }
    let home = temp_root.join("codex-home");
    fs::create_dir_all(&home).unwrap();
    fs::copy(&auth, home.join("auth.json")).unwrap();
    let mut secret_tokens = Vec::new();
    if let Ok(auth_json) = serde_json::from_slice::<serde_json::Value>(&fs::read(&auth).unwrap()) {
        collect_secret_tokens(&auth_json, &mut secret_tokens);
    }
    let cfg_path = source.join("config.toml");
    let mut selected = toml::Table::new();
    selected.insert("thread_unload_delay_secs".to_owned(), 0.into());
    if cfg_path.is_file() {
        let parsed: toml::Table = fs::read_to_string(&cfg_path).unwrap().parse().unwrap();
        for key in [
            "model",
            "model_provider",
            "openai_base_url",
            "model_catalog_json",
            "model_reasoning_effort",
            "service_tier",
            "features",
        ] {
            if let Some(v) = parsed.get(key) {
                selected.insert(key.to_owned(), v.clone());
            }
        }
        if let Some(catalog) = selected.get("model_catalog_json").and_then(|v| v.as_str()) {
            let p = source.join(catalog);
            if p.is_file() {
                fs::copy(p, home.join("models.json")).unwrap();
                selected.insert(
                    "model_catalog_json".to_owned(),
                    home.join("models.json").to_str().unwrap().into(),
                );
            }
        }
        if let Some(name) = config_provider_name(&parsed)
            && let Some(provider) = parsed.get("model_providers").and_then(|v| v.get(name))
        {
            let mut providers = toml::Table::new();
            providers.insert(name.to_owned(), provider.clone());
            selected.insert("model_providers".to_owned(), providers.into());
        }
    }
    let mut features = selected
        .get("features")
        .and_then(|v| v.as_table())
        .cloned()
        .unwrap_or_default();
    features.insert("multi_agent".to_owned(), true.into());
    selected.insert("features".to_owned(), features.into());
    fs::write(
        home.join("config.toml"),
        toml::to_string(&selected).unwrap(),
    )
    .unwrap();
    Some((adapter, codex, home, secret_tokens))
}

fn config_provider_name(parsed: &toml::Table) -> Option<&str> {
    parsed.get("model_provider").and_then(|v| v.as_str())
}

async fn run_ast016_restart_and_offline(
    area: &AstTempArea,
    bin: &Path,
    guard: &mut AstE2eGuard,
    job: &mut AstProcessJob,
) -> (u32, u32) {
    let restart_sig = area.work_dir.join("before-restart");
    let mut totals_before = 0_u32;
    let mut totals_after = 0_u32;
    if wait_driver_signal(guard.driver_child.as_mut().unwrap(), &restart_sig, 150).await {
        ipc::stop(&area.ipc_addr).await.unwrap();
        assert!(guard.node_child.as_mut().unwrap().wait().unwrap().success());
        assert_eq!(job.totals().1, 0, "all real Codex processes exited on stop");

        guard.node_child = Some(spawn_daemon(bin, &area.config_path));
        *job = AstProcessJob::attach(guard.node_child.as_ref().unwrap());
        wait_node_ready(&area.ipc_addr).await;
        fs::write(area.work_dir.join("before-restart.done"), b"{}").unwrap();

        let before_off = area.work_dir.join("before-offline-paging");
        if wait_driver_signal(guard.driver_child.as_mut().unwrap(), &before_off, 60).await {
            let settle_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while job.totals().1 > 1 && tokio::time::Instant::now() < settle_deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            totals_before = job.totals().0;
            fs::write(area.work_dir.join("before-offline-paging.done"), b"{}").unwrap();

            let after_off = area.work_dir.join("after-offline-paging");
            assert!(
                wait_driver_signal(guard.driver_child.as_mut().unwrap(), &after_off, 60).await,
                "driver exited during real Codex offline paging"
            );
            totals_after = job.totals().0;
            assert_eq!(
                totals_after, totals_before,
                "offline child paging must spawn 0 real Codex processes"
            );
            fs::write(area.work_dir.join("after-offline-paging.done"), b"{}").unwrap();
        }
    }
    (totals_before, totals_after)
}

fn verify_ast016_no_secret_leaks(
    data_dir: &Path,
    evidence_out: &Path,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    secret_tokens: &[String],
) -> Vec<&'static str> {
    let mut scan_buffers = vec![
        ("daemon.stdout", stdout),
        ("daemon.stderr", stderr),
        ("ast-016-real-e2e.json", fs::read(evidence_out).unwrap()),
        (
            "node.sqlite3",
            fs::read(data_dir.join("node.sqlite3")).unwrap(),
        ),
    ];
    let cache_path = data_dir.join("transcript-cache.sqlite3");
    if cache_path.is_file() {
        scan_buffers.push(("transcript-cache.sqlite3", fs::read(&cache_path).unwrap()));
    }
    for token in secret_tokens {
        for (label, buf) in &scan_buffers {
            assert!(
                !contains_bytes(buf, token.as_bytes()),
                "secret credential leaked in {label}"
            );
        }
    }
    scan_buffers.into_iter().map(|(label, _)| label).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "AST-016: real Codex CLI + codex-acp E2E with isolated CODEX_HOME"]
async fn ast_016_real_codex_e2e() {
    let repo = repo_root();
    let area = setup_temp_area("ast016");
    let evidence_out = repo.join("testing/runs/deliver-agent-session-tree/ast-016-real-e2e.json");
    fs::create_dir_all(evidence_out.parent().unwrap()).unwrap();
    let Some((adapter, codex, codex_home, secret_tokens)) =
        prepare_isolated_codex(&repo, &area.temp_root)
    else {
        fs::write(
            &evidence_out,
            serde_json::to_vec_pretty(&serde_json::json!({
                "caseId": "AST-016",
                "status": "not-run",
                "notRunReason": "Missing local codex.exe, codex-acp adapter, or ~/.codex/auth.json"
            }))
            .unwrap(),
        )
        .unwrap();
        let _ = fs::remove_dir_all(&area.temp_root);
        return;
    };
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    let mut guard = AstE2eGuard {
        root: area.temp_root.clone(),
        ipc_address: area.ipc_addr.clone(),
        node_child: Some(spawn_daemon(&bin, &area.config_path)),
        driver_child: None,
    };
    let mut job = AstProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;

    let driver_cfg = area.temp_root.join("driver-config.json");
    let scripts = repo.join("clients/web/tests/e2e");
    fs::write(
        &driver_cfg,
        serde_json::to_vec_pretty(&serde_json::json!({
            "realCodexMode": true,
            "codexAdapter": adapter,
            "codexHome": codex_home,
            "codexPath": codex,
            "origin": area.origin,
            "workspaceDir": area.workspace_dir,
            "workDir": area.work_dir,
            "evidenceOut": evidence_out,
        }))
        .unwrap(),
    )
    .unwrap();

    guard.driver_child = Some(
        Command::new("node")
            .arg(scripts.join("agent-session-tree.mjs"))
            .arg("--config")
            .arg(&driver_cfg)
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .current_dir(&repo)
            .stdin(Stdio::null())
            .spawn()
            .expect("spawn Playwright AST-016 driver"),
    );

    pair_two_browsers(
        &area.ipc_addr,
        &area.work_dir,
        guard.driver_child.as_mut().unwrap(),
    )
    .await;
    let (totals_before, totals_after) =
        run_ast016_restart_and_offline(&area, &bin, &mut guard, &mut job).await;

    let driver_status = guard.driver_child.take().unwrap().wait().unwrap();
    ipc::stop(&area.ipc_addr).await.unwrap();
    let node_output = guard.node_child.take().unwrap().wait_with_output().unwrap();
    assert!(node_output.status.success());
    assert_eq!(job.totals().1, 0);

    let targets = verify_ast016_no_secret_leaks(
        &area.data_dir,
        &evidence_out,
        node_output.stdout,
        node_output.stderr,
        &secret_tokens,
    );

    let mut report: serde_json::Value =
        serde_json::from_slice(&fs::read(&evidence_out).unwrap()).unwrap();
    report["nodeChecks"] = serde_json::json!({
        "offlineNewJobProcesses": totals_after.saturating_sub(totals_before),
        "activeJobProcessesAfterStop": job.totals().1,
        "credentialLeakScanTargets": targets,
        "secretTokensChecked": secret_tokens.len()
    });
    fs::write(&evidence_out, serde_json::to_vec_pretty(&report).unwrap()).unwrap();

    let root_check = area.temp_root.clone();
    drop(guard);
    assert!(!root_check.exists());
    assert!(driver_status.success(), "AST-016 driver failed");
}
