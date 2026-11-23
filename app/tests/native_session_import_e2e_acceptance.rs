#![cfg(windows)]

use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acp_remote::ipc::{self, LocalIpcAddress};

struct NsiE2eGuard {
    root: PathBuf,
    ipc_address: LocalIpcAddress,
    node_child: Option<Child>,
    driver_child: Option<Child>,
}

impl Drop for NsiE2eGuard {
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

struct NsiProcessJob(std::os::windows::io::OwnedHandle);

impl NsiProcessJob {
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

struct NsiTempArea {
    temp_root: PathBuf,
    data_dir: PathBuf,
    workspace_dir: PathBuf,
    work_dir: PathBuf,
    peer_state_dir_a: PathBuf,
    peer_state_dir_b: PathBuf,
    peer_state_dir_c: PathBuf,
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

fn setup_temp_area(tag: &str) -> NsiTempArea {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_root =
        std::env::temp_dir().join(format!("acp-remote-{tag}-{}-{nanos}", std::process::id()));
    let data_dir = temp_root.join("node-data");
    let workspace_dir = temp_root.join("workspace");
    let work_dir = temp_root.join("driver-work");
    let peer_state_dir_a = temp_root.join("peer-a");
    let peer_state_dir_b = temp_root.join("peer-b");
    let peer_state_dir_c = temp_root.join("peer-c");
    for dir in [
        &data_dir,
        &workspace_dir,
        &work_dir,
        &peer_state_dir_a,
        &peer_state_dir_b,
        &peer_state_dir_c,
    ] {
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
    NsiTempArea {
        temp_root,
        data_dir,
        workspace_dir,
        work_dir,
        peer_state_dir_a,
        peer_state_dir_b,
        peer_state_dir_c,
        config_path,
        origin,
        ipc_addr,
    }
}

fn seed_peer_state(
    state_dir: &Path,
    config: &serde_json::Value,
    sessions: &[(&str, &[(&str, &str)])],
) {
    fs::create_dir_all(state_dir.join("sessions")).unwrap();
    fs::write(
        state_dir.join("peer-config.json"),
        serde_json::to_vec_pretty(config).unwrap(),
    )
    .unwrap();
    for (sid, turns) in sessions {
        let enc: String = url::form_urlencoded::byte_serialize(sid.as_bytes()).collect();
        let turn_json: Vec<serde_json::Value> = turns
            .iter()
            .map(|(u, a)| serde_json::json!({ "user": u, "agent": a }))
            .collect();
        fs::write(
            state_dir.join("sessions").join(format!("{enc}.json")),
            serde_json::to_vec_pretty(&serde_json::json!({
                "sessionId": sid,
                "title": format!("External {sid}"),
                "turns": turn_json,
            }))
            .unwrap(),
        )
        .unwrap();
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

fn seed_nsi014_peers(area: &NsiTempArea) {
    seed_peer_state(
        &area.peer_state_dir_a,
        &serde_json::json!({
            "protocolVersion": 2,
            "list": true,
            "close": true,
            "occupancyDetection": true,
            "loadMode": "standard_replay",
            "delayResumeMs": 0,
            "occupiedSessions": [],
            "failReplaySessions": [],
            "failCloseSessions": []
        }),
        &[
            (
                "ext-nsi-1",
                &[("ext-user-1", "ext-agent-1"), ("ext-user-2", "ext-agent-2")],
            ),
            ("ext-nsi-race", &[("race-user-1", "race-agent-1")]),
            ("ext-occupied-1", &[("occ-user-1", "occ-agent-1")]),
            ("ext-rb-solo", &[("rb-user-1", "rb-agent-1")]),
        ],
    );
    seed_peer_state(
        &area.peer_state_dir_b,
        &serde_json::json!({
            "protocolVersion": 1,
            "list": false,
            "close": true,
            "occupancyDetection": false,
            "loadMode": "resume_only"
        }),
        &[("ext-resume-only-1", &[("ro-u1", "ro-a1")])],
    );
    seed_peer_state(
        &area.peer_state_dir_c,
        &serde_json::json!({
            "protocolVersion": 1,
            "list": true,
            "close": false,
            "occupancyDetection": true,
            "loadMode": "standard_replay"
        }),
        &[
            ("ext-nc-healthy", &[("nc-u1", "nc-a1")]),
            ("ext-nc-fail", &[("ncf-u1", "ncf-a1")]),
        ],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "NSI-014: requires npm run build:rust, Edge and Playwright"]
async fn nsi_014_controlled_dual_browser_e2e() {
    let repo = repo_root();
    let area = setup_temp_area("nsi014");
    seed_nsi014_peers(&area);

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    assert!(bin.is_file(), "missing binary at {}", bin.display());

    let mut guard = NsiE2eGuard {
        root: area.temp_root.clone(),
        ipc_address: area.ipc_addr.clone(),
        node_child: Some(spawn_daemon(&bin, &area.config_path)),
        driver_child: None,
    };
    let job = NsiProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;

    let evidence_out = repo.join("testing/runs/deliver-native-session-import/nsi-014-e2e.json");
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
            "peerStateDirA": area.peer_state_dir_a,
            "peerStateDirB": area.peer_state_dir_b,
            "peerStateDirC": area.peer_state_dir_c,
            "peerScript": scripts.join("nsi-peer.mjs"),
            "evidenceOut": evidence_out,
        }))
        .unwrap(),
    )
    .unwrap();

    guard.driver_child = Some(
        Command::new("node")
            .arg(scripts.join("native-session-import.mjs"))
            .arg("--config")
            .arg(&driver_cfg)
            .current_dir(&repo)
            .stdin(Stdio::null())
            .spawn()
            .expect("spawn Playwright NSI-014 driver"),
    );

    pair_client(&area.ipc_addr, &area.work_dir.join("pairing-a.json")).await;
    assert!(
        wait_driver_signal(
            guard.driver_child.as_mut().unwrap(),
            &area.work_dir.join("pair-a-done.json"),
            60
        )
        .await
    );
    pair_client(&area.ipc_addr, &area.work_dir.join("pairing-b.json")).await;

    let driver_status = guard.driver_child.take().unwrap().wait().unwrap();
    assert!(
        driver_status.success(),
        "NSI-014 browser driver failed: {driver_status}"
    );

    ipc::stop(&area.ipc_addr).await.expect("ipc stop after E2E");
    assert!(guard.node_child.as_mut().unwrap().wait().unwrap().success());
    assert_eq!(
        job.totals().1,
        0,
        "zero active processes in Job Object after stop"
    );

    let mut report: serde_json::Value =
        serde_json::from_slice(&fs::read(&evidence_out).unwrap()).unwrap();
    report["nodeChecks"] = serde_json::json!({
        "activeJobProcessesAfterStop": job.totals().1
    });
    fs::write(&evidence_out, serde_json::to_vec_pretty(&report).unwrap()).unwrap();

    let root_check = area.temp_root.clone();
    drop(guard);
    assert!(!root_check.exists());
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

fn config_provider_name(parsed: &toml::Table) -> Option<&str> {
    parsed.get("model_provider").and_then(|v| v.as_str())
}

fn prepare_isolated_codex(
    repo: &Path,
    temp_root: &Path,
) -> Option<(PathBuf, PathBuf, PathBuf, String, Vec<String>)> {
    let adapter = repo.join(
        "testing/probes/codex-session-loop/node_modules/@agentclientprotocol/codex-acp/dist/index.js",
    );
    let adapter_pkg = repo.join(
        "testing/probes/codex-session-loop/node_modules/@agentclientprotocol/codex-acp/package.json",
    );
    let codex = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Programs/OpenAI/Codex/bin/codex.exe");
    let source = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex");
    let auth = source.join("auth.json");
    if !adapter.is_file() || !codex.is_file() || !auth.is_file() {
        return None;
    }
    let adapter_version = fs::read_to_string(&adapter_pkg)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| {
            v.get("version")
                .and_then(|ver| ver.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "unknown".to_owned());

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
    fs::write(
        home.join("config.toml"),
        toml::to_string(&selected).unwrap(),
    )
    .unwrap();
    Some((adapter, codex, home, adapter_version, secret_tokens))
}

fn parse_codex_thread_id(stdout: &[u8]) -> Option<String> {
    for line in String::from_utf8_lossy(stdout).lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        if let Some(tid) = v.get("thread_id").and_then(|x| x.as_str())
            && !tid.is_empty()
        {
            return Some(tid.to_owned());
        }
        if let Some(tid) = v.pointer("/thread/id").and_then(|x| x.as_str())
            && !tid.is_empty()
        {
            return Some(tid.to_owned());
        }
    }
    None
}

fn verify_nsi015_no_secret_leaks(
    data_dir: &Path,
    evidence_out: &Path,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    secret_tokens: &[String],
) -> Vec<&'static str> {
    let mut scan_buffers = vec![
        ("daemon.stdout", stdout),
        ("daemon.stderr", stderr),
        ("nsi-015-real-e2e.json", fs::read(evidence_out).unwrap()),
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

fn run_external_codex_init(
    codex: &Path,
    workspace_dir: &Path,
    codex_home: &Path,
) -> Result<String, String> {
    let init_output = Command::new(codex)
        .args([
            "exec",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
            "-C",
        ])
        .arg(workspace_dir)
        .arg("--json")
        .arg("Concatenate NSI, EXTERNAL, and INIT with underscores and reply only with the resulting token.")
        .env("CODEX_HOME", codex_home)
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        .stdin(Stdio::null())
        .output()
        .expect("spawn initial codex exec");

    let init_stdout = String::from_utf8_lossy(&init_output.stdout);
    let maybe_session_id = parse_codex_thread_id(&init_output.stdout);
    if !init_output.status.success()
        || maybe_session_id.is_none()
        || !init_stdout.contains("NSI_EXTERNAL_INIT")
    {
        return Err(format!(
            "Isolated codex.exe initial exec could not establish a live baseline session (exit={:?})",
            init_output.status.code()
        ));
    }
    Ok(maybe_session_id.unwrap())
}

async fn run_external_codex_resume_step(
    driver: &mut Child,
    area: &NsiTempArea,
    codex: &Path,
    codex_home: &Path,
    native_session_id: &str,
) {
    let resume_sig = area.work_dir.join("before-external-resume");
    if wait_driver_signal(driver, &resume_sig, 180).await {
        let mut resumed = false;
        for _attempt in 0..8 {
            let res_out = Command::new(codex)
                .args([
                    "exec",
                    "resume",
                    "--skip-git-repo-check",
                    "--json",
                    native_session_id,
                    "Concatenate NSI, EXTERNAL, and THREE with underscores and reply only with the resulting token.",
                ])
                .current_dir(&area.workspace_dir)
                .env("CODEX_HOME", codex_home)
                .env_remove("OPENAI_API_KEY")
                .env_remove("CODEX_API_KEY")
                .stdin(Stdio::null())
                .output()
                .expect("spawn external codex resume");
            if res_out.status.success() {
                resumed = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        assert!(resumed, "external codex exec resume failed after retries");
        fs::write(area.work_dir.join("before-external-resume.done"), b"{}").unwrap();
    }
}

fn write_nsi015_not_run(
    evidence_out: &Path,
    temp_root: &Path,
    adapter_version: Option<&str>,
    reason: &str,
) {
    fs::write(
        evidence_out,
        serde_json::to_vec_pretty(&serde_json::json!({
            "caseId": "NSI-015",
            "status": "not-run",
            "codexAcpVersion": adapter_version,
            "notRunReason": reason,
        }))
        .unwrap(),
    )
    .unwrap();
    let _ = fs::remove_dir_all(temp_root);
}

fn finalize_nsi015_report(
    evidence_out: &Path,
    adapter_version: &str,
    job: &NsiProcessJob,
    targets: &[&'static str],
    secret_tokens: &[String],
) {
    let mut report: serde_json::Value =
        serde_json::from_slice(&fs::read(evidence_out).unwrap()).unwrap();
    report["codexAcpVersion"] = serde_json::json!(adapter_version);
    report["occupancySignalNote"] = serde_json::json!(if report
        .pointer("/steps/importedAndContinued/initialAdvisory")
        .and_then(|v| v.as_str())
        == Some("occupancy_detection_available")
    {
        "occupancy_detection advertised by upstream codex-acp"
    } else {
        "Upstream @agentclientprotocol/codex-acp does not advertise standard occupancyDetection; concurrencyAdvisory reported as no_occupancy_detection and live occupancy signal check recorded as not-run"
    });
    report["nodeChecks"] = serde_json::json!({
        "activeJobProcessesAfterStop": job.totals().1,
        "credentialLeakScanTargets": targets,
        "secretTokensChecked": secret_tokens.len()
    });
    fs::write(evidence_out, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}

fn spawn_nsi015_driver(
    repo: &Path,
    area: &NsiTempArea,
    adapter: &Path,
    codex_home: &Path,
    codex: &Path,
    native_session_id: &str,
    evidence_out: &Path,
) -> Child {
    let driver_cfg = area.temp_root.join("driver-config.json");
    let scripts = repo.join("clients/web/tests/e2e");
    fs::write(
        &driver_cfg,
        serde_json::to_vec_pretty(&serde_json::json!({
            "realCodexMode": true,
            "codexAdapter": adapter,
            "codexHome": codex_home,
            "codexPath": codex,
            "initialNativeSessionId": native_session_id,
            "origin": area.origin,
            "workspaceDir": area.workspace_dir,
            "workDir": area.work_dir,
            "evidenceOut": evidence_out,
        }))
        .unwrap(),
    )
    .unwrap();
    Command::new("node")
        .arg(scripts.join("native-session-import.mjs"))
        .arg("--config")
        .arg(&driver_cfg)
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        .current_dir(repo)
        .stdin(Stdio::null())
        .spawn()
        .expect("spawn Playwright NSI-015 driver")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "NSI-015: real Codex CLI + codex-acp E2E with isolated CODEX_HOME"]
async fn nsi_015_real_codex_e2e() {
    let repo = repo_root();
    let area = setup_temp_area("nsi015");
    let evidence_out =
        repo.join("testing/runs/deliver-native-session-import/nsi-015-real-e2e.json");
    fs::create_dir_all(evidence_out.parent().unwrap()).unwrap();

    let Some((adapter, codex, codex_home, adapter_version, secret_tokens)) =
        prepare_isolated_codex(&repo, &area.temp_root)
    else {
        write_nsi015_not_run(
            &evidence_out,
            &area.temp_root,
            None,
            "Missing local codex.exe, codex-acp adapter, or ~/.codex/auth.json",
        );
        return;
    };

    let native_session_id = match run_external_codex_init(&codex, &area.workspace_dir, &codex_home)
    {
        Ok(id) => id,
        Err(reason) => {
            write_nsi015_not_run(
                &evidence_out,
                &area.temp_root,
                Some(&adapter_version),
                &reason,
            );
            return;
        }
    };

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    let mut guard = NsiE2eGuard {
        root: area.temp_root.clone(),
        ipc_address: area.ipc_addr.clone(),
        node_child: Some(spawn_daemon(&bin, &area.config_path)),
        driver_child: None,
    };
    let job = NsiProcessJob::attach(guard.node_child.as_ref().unwrap());
    wait_node_ready(&area.ipc_addr).await;

    guard.driver_child = Some(spawn_nsi015_driver(
        &repo,
        &area,
        &adapter,
        &codex_home,
        &codex,
        &native_session_id,
        &evidence_out,
    ));

    pair_client(&area.ipc_addr, &area.work_dir.join("pairing-a.json")).await;
    run_external_codex_resume_step(
        guard.driver_child.as_mut().unwrap(),
        &area,
        &codex,
        &codex_home,
        &native_session_id,
    )
    .await;

    let driver_status = guard.driver_child.take().unwrap().wait().unwrap();
    ipc::stop(&area.ipc_addr).await.unwrap();
    let node_output = guard.node_child.take().unwrap().wait_with_output().unwrap();
    assert!(node_output.status.success());
    assert_eq!(job.totals().1, 0);

    let targets = verify_nsi015_no_secret_leaks(
        &area.data_dir,
        &evidence_out,
        node_output.stdout,
        node_output.stderr,
        &secret_tokens,
    );
    finalize_nsi015_report(
        &evidence_out,
        &adapter_version,
        &job,
        &targets,
        &secret_tokens,
    );

    let root_check = area.temp_root.clone();
    drop(guard);
    assert!(!root_check.exists());
    assert!(driver_status.success(), "NSI-015 driver failed");
}
