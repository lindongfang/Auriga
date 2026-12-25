//! DESK-003 的正式五轮与 NPKG-007 同根冷启动诊断。计时外核对节点身份及完整退出。

use super::*;
use auriga_client::local::{handshake, read_server_frame_poll, write_client_frame};
use auriga_platform::ipc::resolve_peer_executable_path;
use auriga_protocol::{CommandOutcome, KeyProtectionLevel};
use support::process_identity::{Launch, Snapshot};

#[path = "startup_guard.rs"]
mod guard;
#[path = "standalone.rs"]
pub(super) mod standalone;

use guard::{Cancellation, StartupRun, checked_peer};

const LIMIT: Duration = Duration::from_secs(5);

struct Daemon {
    status: HostStatusSnapshot,
    launch: Launch,
}

impl Daemon {
    fn inspect(data: &Path, binary: &Path) -> Self {
        let endpoint = LocalOwnerEndpoint::for_data_dir(data).expect("endpoint");
        let stream = LocalOwnerStream::connect(&endpoint).expect("node must survive desktop exit");
        let launch = checked_peer(&stream, binary).expect("kernel peer");
        let pid = launch.pid;
        let (mut stream, hello) = handshake(stream, ClientKind::LocalAdminCli, None, LIMIT)
            .expect("admin handshake")
            .into_parts();
        write_client_frame(
            &mut stream,
            &ClientFrame::Command {
                request_id: "status".to_owned(),
                command: CommandPayload::HostStatus(EmptyCommandParams {}),
            },
        )
        .expect("request status");
        let Some(ServerFrame::CommandResult {
            request_id,
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::HostStatus(status),
                },
        }) = read_server_frame_poll(&mut stream, LIMIT, &AtomicBool::new(false)).expect("status")
        else {
            panic!("missing HostStatus")
        };
        assert_eq!(request_id, "status");
        assert!(status.node_id == hello.node_id && status.identity_fingerprint.is_some());
        assert!(
            status.protocol_version == PROTOCOL_VERSION
                && status.product_version == hello.product_version
        );
        assert!(!status.remote_gateway_enabled);
        assert_ne!(status.key_protection, KeyProtectionLevel::Unknown);
        assert!(matches!(
            DirectoryLock::try_acquire(&data.join("host.lock"), None),
            Err(auriga_platform::PlatformError::LockContention { .. })
        ));
        assert!(data.join("control.db").is_file() && data.join("transcript.db").is_file());
        assert_eq!(process_identity(pid), Some(launch));
        Self { status, launch }
    }

    fn compare(&self, prior: &Self, live: bool) {
        assert!(
            self.status.node_id == prior.status.node_id
                && self.status.identity_fingerprint == prior.status.identity_fingerprint
                && self.status.key_protection == prior.status.key_protection
        );
        assert!(expected_launch(self.launch, prior.launch, live));
    }
}

fn expected_launch(current: Launch, prior: Launch, live: bool) -> bool {
    current.created.is_some() && prior.created.is_some() && (current == prior) == live
}

fn kernel_identity(pid: u32) -> Option<Launch> {
    let created = auriga_platform::process::test_process_creation(pid)?;
    (pid != 0 && created != 0).then(|| Launch::new(pid, Some(created)))
}

fn process_identity(pid: u32) -> Option<Launch> {
    let launch = kernel_identity(pid)?;
    Snapshot::read(&[launch])
        .ok()?
        .confirms(launch)
        .then_some(launch)
}

#[test]
fn npkg_007_requires_creation_for_both_live_and_restart() {
    let current = process_identity(std::process::id()).expect("test process creation");
    let prior = Launch::new(current.pid, Some(current.created.unwrap() + 1));
    assert!(expected_launch(current, current, true));
    assert!(!expected_launch(current, prior, true));
    assert!(expected_launch(current, prior, false));
    assert!(!expected_launch(current, current, false));
    for live in [false, true] {
        let unknown = Launch::new(current.pid, None);
        assert!(!expected_launch(current, unknown, live));
        assert!(!expected_launch(unknown, current, live));
    }
}

// 给独立普通窗口的取证脚本返回内核实测身份。读取自己的合成目录，禁止代发停机。
#[cfg(windows)]
#[test]
#[ignore = "需要 NPKG-007 普通桌面、独立发行节点和隔离测试根"]
fn npkg_007_observe_daemon() {
    let root = PathBuf::from(std::env::var_os("AURIGA_TEST_NPKG_PEER").expect("test root"));
    let node = PathBuf::from(std::env::var_os("AURIGA_TEST_NPKG_NODE").expect("node"));
    assert!(root.is_absolute() && node.is_absolute());
    let nonce = root
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("npkg-")
        .unwrap();
    assert!(nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        fs::read_to_string(root.join("agy/driver.txt")).unwrap(),
        format!("v1 agy {nonce}")
    );
    let data = root.join("data");
    if std::env::var_os("AURIGA_TEST_NPKG_EXITED").is_some() {
        assert!(guard::endpoint_absent(
            &LocalOwnerEndpoint::for_data_dir(&data).unwrap()
        ));
        assert!(data.join("host.lock").is_file());
        drop(DirectoryLock::try_acquire(&data.join("host.lock"), None).expect("lock not released"));
        println!("NPKG-007 exited endpoint=false reacquired=true released=true");
    } else {
        let peer = Daemon::inspect(&data, &node);
        println!(
            "NPKG-007 pid={} created={} protocol={}",
            peer.launch.pid,
            peer.launch.created.unwrap(),
            peer.status.protocol_version
        );
    }
}

#[derive(Default)]
struct Measurements {
    attach: Vec<f64>,
    ready: Vec<f64>,
    total: Vec<f64>,
}

impl Measurements {
    fn run(&mut self, run: &mut StartupRun, group: &str) -> Daemon {
        let (stdout, elapsed) = run.smoke();
        let total = elapsed.as_secs_f64() * 1000.0;
        let (attach, ready) = parse_smoke_metrics(&stdout);
        assert!(attach > 0.0 && ready >= attach && total >= ready);
        self.attach.push(attach);
        self.ready.push(ready);
        self.total.push(total);
        let node = run.inspect();
        println!(
            "DESK-003 group={group} round={} pid={} created={:?} protection={:?} attachMs={attach:.3} firstReadyMs={ready:.3} totalMs={total:.3}",
            self.attach.len(),
            node.launch.pid,
            node.launch.created,
            node.status.key_protection
        );
        node
    }
}

// 为已有根写入一个已完成的合成回合。准备工作在五轮计时之外，
// 只在准备阶段使用测试宿主与外置替身，测量对象仍是普通发行组合。
async fn seed_history(root: &TempTestDir, expected: &HostStatusSnapshot) {
    const INPUT: &str = "desk003-history";
    let (paths, workspace) = build_test_paths(root);
    let mut config = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    config.harness_registry = mock_harness_registry(BTreeMap::new());
    config.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&std::env::current_exe().unwrap()).unwrap(),
    ]);
    let host = Arc::new(HeadlessHost::start(config).expect("fixture host"));
    let client = AttachedOwnerClient::connect_or_spawn(
        &AttachedClientConfig::for_paths(
            auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
                .expect("paths"),
        ),
        None,
    )
    .expect("fixture client");
    let CommandResponse::HostStatus(actual) = client
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}), LIMIT)
        .expect("status")
    else {
        panic!("bad status")
    };
    assert!(
        actual.node_id == expected.node_id
            && actual.identity_fingerprint == expected.identity_fingerprint
            && actual.key_protection == expected.key_protection
    );
    let CommandResponse::SessionCreate(session) = client
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: BTreeMap::new(),
                workspace_path: workspace.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some(INPUT.to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            LIMIT,
        )
        .expect("create")
    else {
        panic!("bad create response")
    };
    client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: session.session_id.clone(),
                text: INPUT.to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: BTreeMap::new(),
            }),
            LIMIT,
        )
        .expect("prompt");
    let deadline = Instant::now() + LIMIT;
    loop {
        assert!(Instant::now() < deadline, "synthetic turn did not finish");
        if !client.query_close_guard(LIMIT).expect("guard").should_warn {
            let CommandResponse::SessionHistoryPage(page) = client
                .send_command(
                    CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                        session_id: session.session_id.clone(),
                        generation: Some(session.generation),
                        continuation: None,
                        recovery_id: None,
                        recovery_after_seq: None,
                        target_seq: None,
                        expanded_scopes: None,
                        subagent_session_id: None,
                        direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                        cursor_turn: None,
                        turns_per_page: Some(10),
                    }),
                    LIMIT,
                )
                .expect("history")
            else {
                panic!("bad history")
            };
            if page.items.iter().any(|item| item.text.contains(INPUT))
                && page
                    .items
                    .iter()
                    .any(|item| item.text.contains("safe-chunk-2"))
            {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    client.close_client();
    host.shutdown_with_timeout(LIMIT)
        .await
        .expect("fixture host shutdown");
    assert!(host.process_registry().snapshot().drained());

    drop(DirectoryLock::try_acquire(&paths.lock_file, None).expect("fixture lock released"));
    println!("DESK-003 syntheticHistory=true sameIdentity=true stopped=true");
}

pub(super) fn baseline() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|dir| {
            dir.join("Cargo.lock").is_file() && dir.join("crates/node/Cargo.toml").is_file()
        })
        .expect("workspace root");
    let bin = std::env::var_os("AURIGA_TEST_DESK_RELEASE_DIR").map_or_else(
        || {
            PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"))
                .parent()
                .and_then(Path::parent)
                .expect("target")
                .join("release")
        },
        PathBuf::from,
    );
    assert!(bin.is_absolute());
    for name in ["auri-desktop", "auri"] {
        assert!(
            bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
                .is_file(),
            "missing Release {name}"
        );
    }
    let signals = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("cancellation runtime");
    let cancellation = Cancellation::listen(signals.handle());
    let mut initial = Measurements::default();
    let mut restart = Measurements::default();
    let mut hot = Measurements::default();
    for round in 0..5 {
        let mut run = StartupRun::new(&bin, &format!("desk003-cold-{round}"), &cancellation);
        initial.run(&mut run, "initial");
        run.stop();
    }
    let mut run = StartupRun::new(&bin, "desk003-same-root", &cancellation);
    let mut prior = Measurements::default().run(&mut run, "warmup");
    for round in 0..5 {
        run.stop();
        if round == 0 {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("fixture runtime")
                .block_on(run.seed_history(&prior.status));
        }
        let current = restart.run(&mut run, "restart");
        current.compare(&prior, false);
        prior = current;
    }
    for _ in 0..5 {
        hot.run(&mut run, "live").compare(&prior, true);
    }
    run.stop();

    let cold_total_median = median_ms(&mut initial.total.clone());
    let cold_ready_median = median_ms(&mut initial.ready.clone());
    let hot_handshake_median = median_ms(&mut hot.attach.clone());
    let record = serde_json::json!({
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "coldAttachHandshakeMs":initial.attach,
        "coldTotalProcessMs":initial.total,
        "coldTotalProcessMedianMs":cold_total_median,
        "coldFirstReadyMs":initial.ready,
        "coldFirstReadyMedianMs":cold_ready_median,
        "coldBudgetMs":1500.0,
        "restartAttachHandshakeMs":restart.attach,
        "restartAttachHandshakeMedianMs":median_ms(&mut restart.attach.clone()),
        "restartTotalProcessMs":restart.total,
        "restartTotalProcessMedianMs":median_ms(&mut restart.total.clone()),
        "restartFirstReadyMs":restart.ready,
        "restartFirstReadyMedianMs":median_ms(&mut restart.ready.clone()),
        "hotAttachHandshakeMs":hot.attach,
        "hotAttachHandshakeMedianMs":hot_handshake_median,
        "hotFirstReadyMs":hot.ready,
        "hotFirstReadyMedianMs":median_ms(&mut hot.ready.clone()),
        "hotTotalProcessMs":hot.total,
        "hotTotalProcessMedianMs":median_ms(&mut hot.total.clone()),
        "hotAttachBudgetMs":300.0,
    });
    let out_dir = repo_root.join("testing/runs/m3-desktop-shell-and-foundation");
    fs::create_dir_all(&out_dir).expect("create testing runs dir");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let filename = format!("desk-003-{}-{nonce}.json", std::process::id());
    let file = fs::File::create_new(out_dir.join(&filename)).expect("fresh results");
    serde_json::to_writer_pretty(file, &record).expect("save measurements");
    println!("DESK-003 baseline {filename}: {record}");
    let hot_attach_handshake_ms = hot.attach;
    assert!(
        cold_ready_median <= 1500.0 && cold_total_median <= 1500.0,
        "DESK-003 冷启动中位数超标：ready={cold_ready_median:.2} ms, total={cold_total_median:.2} ms > 1500 ms"
    );
    assert!(
        hot_handshake_median <= 300.0,
        "DESK-003 守护就绪时桌面热附着握手中位数超标：{hot_handshake_median:.2} ms > 300 ms（样本：{hot_attach_handshake_ms:?}）"
    );
}

pub(super) fn debug_smoke(bin: &Path) {
    let cancellation = Cancellation::listen(&tokio::runtime::Handle::current());
    let mut run = StartupRun::new(bin, "desk002-real-smoke", &cancellation);
    let log_file = run.root.sub("logs").join("auriga.log");
    let default_log_level = std::env::var_os("RUST_LOG").is_none();

    run.smoke_with_phase("cold_start");
    if default_log_level {
        let cold_stages = guard::extract_desktop_startup_stages_since(&log_file, 0);
        for required in [
            "dirs_ready",
            "attach_spawned",
            "context_ready",
            "window_built",
            "window_shown",
            "event_loop_entered",
            "attach_worker_connected",
            "bootstrap_invoked",
            "bootstrap_wait_ready_ok",
            "smoke_metrics_flushed",
        ] {
            assert!(
                cold_stages.split(',').any(|stage| stage == required),
                "冷启动真实日志缺少预期脱敏阶段 {required}：observed={cold_stages:?}"
            );
        }
    }

    let before = run.inspect();
    let mut status =
        ManagedProcessSpec::new(bin.join(format!("auri{}", std::env::consts::EXE_SUFFIX)));
    status.args = vec![
        "status".into(),
        "--json".into(),
        "--data-dir".into(),
        run.root.sub("data").into_os_string(),
    ];
    status.stdout = ProcessStdio::Piped;
    let end = Instant::now() + LIMIT;
    let output = ManagedProcessRegistry::new()
        .spawn_for_capture(&status)
        .expect("start status")
        .capture(end, Duration::from_millis(500), 64 * 1024, || {
            cancellation.is_requested()
        })
        .expect("status before hot attach");
    assert_eq!(output.exit_code, 0);

    let hot_log_offset = fs::metadata(&log_file).map_or(0, |meta| meta.len());
    run.smoke_with_phase("hot_attach");
    if default_log_level {
        let hot_stages = guard::extract_desktop_startup_stages_since(&log_file, hot_log_offset);
        for required in [
            "dirs_ready",
            "attach_connected",
            "context_ready",
            "window_built",
            "window_shown",
            "event_loop_entered",
            "bootstrap_invoked",
            "bootstrap_wait_ready_ok",
            "smoke_metrics_flushed",
        ] {
            assert!(
                hot_stages.split(',').any(|stage| stage == required),
                "热附着真实日志缺少预期脱敏阶段 {required}：observed={hot_stages:?}"
            );
        }
        assert!(
            !hot_stages.split(',').any(|stage| stage == "attach_spawned"),
            "热附着阶段抽取不得混入冷启动历史里程碑：observed={hot_stages:?}"
        );
    }

    run.inspect().compare(&before, true);
    run.stop();
}

#[cfg(windows)]
fn rejected_desktop(root: &TempTestDir, stderr: ProcessStdio) -> String {
    let mut spec = ManagedProcessSpec::new(env!("CARGO_BIN_EXE_auri-desktop"));
    spec.cwd = Some(root.path.clone());
    spec.args = vec![
        "--data-dir".into(),
        "private-data-marker".into(),
        "--log-dir".into(),
        "private-log-marker".into(),
    ];
    spec.inherit_parent_env = false;
    spec.base_env = std::env::vars()
        .filter(|(key, _)| !key.eq_ignore_ascii_case("RUST_LOG"))
        .collect();
    spec.stderr = stderr;
    let output = ManagedProcessRegistry::new()
        .spawn_for_capture(&spec)
        .expect("desktop start")
        .capture(
            Instant::now() + LIMIT,
            Duration::from_millis(500),
            65536,
            || false,
        )
        .expect("desktop exit");
    assert_eq!(output.exit_code, 1);
    let error = String::from_utf8(output.stderr.expect("bounded stderr")).expect("utf8");
    assert!(!error.contains("private-"));
    assert!(!root.sub("private-data-marker/host.lock").exists());
    error
}

#[cfg(windows)]
#[test]
fn wpath_profile_failure_is_logged_without_stderr() {
    let root = TempTestDir::new_private("wpath-profile");
    let data = root.sub("private-data-marker");
    fs::create_dir(&data).unwrap();
    let profile = data.join("webview-profile");
    fs::write(&profile, "private-profile-content").unwrap();
    let code = fs::create_dir_all(&profile)
        .unwrap_err()
        .raw_os_error()
        .unwrap();

    assert!(rejected_desktop(&root, ProcessStdio::Null).is_empty());
    let log = fs::read_to_string(root.sub("private-log-marker/auriga.log")).unwrap();
    assert!(log.contains(&format!("stage=\"profile\" os_error=\"{code}\"")));
    assert!(!log.contains("private-") && !log.contains("webview-profile"));
    assert_eq!(
        fs::read_to_string(&profile).unwrap(),
        "private-profile-content"
    );
    assert_eq!(fs::read_dir(data).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn wpath_client_config_rejection_hides_paths_and_values() {
    for payload in [
        None,
        Some(r#"{"schemaVersion":"private-value-marker"}"#),
        Some(r#"{"schemaVersion":123456789}"#),
    ] {
        let root = TempTestDir::new_private("wpath-config");
        let data = root.sub("private-data-marker");
        fs::create_dir(&data).unwrap();
        let config = data.join("desktop_client.json");
        let expected = if let Some(json) = payload {
            fs::write(&config, json).unwrap();
            if json.contains("private-") {
                "stage=config-parse category=Data os_error=unavailable".to_owned()
            } else {
                "stage=config-version category=unsupported os_error=unavailable".to_owned()
            }
        } else {
            fs::create_dir(&config).unwrap();
            let err = fs::read_to_string(&config).unwrap_err();
            format!(
                "stage=config-read category={:?} os_error={}",
                err.kind(),
                err.raw_os_error().unwrap()
            )
        };
        let error = rejected_desktop(&root, ProcessStdio::Piped);
        let log = fs::read_to_string(root.sub("private-log-marker/auriga.log")).unwrap();
        assert_eq!(
            error.trim(),
            format!("auri-desktop: 加载桌面客户端配置失败：{expected}")
        );
        assert!(log.contains(&expected));
        assert!(
            !log.contains("private-")
                && !log.contains("123456789")
                && !log.contains("desktop_client.json")
        );
        if let Some(json) = payload {
            assert_eq!(fs::read_to_string(&config).unwrap(), json);
        } else {
            assert_eq!(fs::read_dir(config).unwrap().count(), 0);
        }
    }
}

#[cfg(windows)]
#[test]
fn wpath_log_directory_failure_reports_only_category_and_code() {
    let root = TempTestDir::new_private("wpath-logs");
    let log = root.sub("private-log-marker");
    fs::write(&log, "private-log-content").unwrap();
    let err = fs::create_dir_all(&log).unwrap_err();
    let expected = format!(
        "auri-desktop: stage=log-dir category={:?} os_error={}",
        err.kind(),
        err.raw_os_error().unwrap()
    );
    assert_eq!(
        rejected_desktop(&root, ProcessStdio::Piped).trim(),
        expected
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), "private-log-content");
    assert!(!root.sub("private-data-marker").exists());
}
