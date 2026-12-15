//! DESK-003 的正式五轮与 NPKG-007 同根冷启动诊断。计时外核对节点身份及完整退出。

use super::*;
use auriga_client::local::{handshake, read_server_frame_poll, write_client_frame};
use auriga_platform::ipc::resolve_peer_executable_path;
use auriga_protocol::{CommandOutcome, KeyProtectionLevel};
use support::process_identity::{Launch, Snapshot};

#[path = "standalone.rs"]
mod standalone;

const LIMIT: Duration = Duration::from_secs(5);

struct Daemon {
    status: HostStatusSnapshot,
    launch: Launch,
}

impl Daemon {
    fn inspect(data: &Path, binary: &Path) -> Self {
        let endpoint = LocalOwnerEndpoint::for_data_dir(data).expect("endpoint");
        let stream = LocalOwnerStream::connect(&endpoint).expect("node must survive desktop exit");
        let pid = stream.test_server_pid().expect("kernel peer");
        let launch = process_identity(pid);
        assert_eq!(
            resolve_peer_executable_path(pid).unwrap(),
            canonicalize_workspace_path(binary).unwrap()
        );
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
        assert_eq!(process_identity(pid), launch);
        Self { status, launch }
    }

    fn compare(&self, prior: &Self, live: bool) {
        assert!(
            self.status.node_id == prior.status.node_id
                && self.status.identity_fingerprint == prior.status.identity_fingerprint
                && self.status.key_protection == prior.status.key_protection
        );
        if live {
            assert_eq!(self.launch, prior.launch);
        }
        #[cfg(windows)]
        if !live {
            assert_ne!(self.launch, prior.launch);
        }
    }

    fn stop(&self, root: &TempTestDir) {
        let data = root.sub("data");
        shutdown_daemon_and_wait(&data, &root.sub("logs"));
        let start = Instant::now();
        while !Snapshot::read(&[self.launch])
            .expect("process table")
            .remaining(&[self.launch])
            .is_empty()
        {
            assert!(start.elapsed() < LIMIT, "node did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            LocalOwnerStream::try_connect(&LocalOwnerEndpoint::for_data_dir(&data).unwrap())
                .is_err()
        );
        drop(
            DirectoryLock::try_acquire(&data.join("host.lock"), None)
                .expect("reacquire released lock"),
        );
        println!(
            "DESK-003 pid={} exited=true endpoint=false reacquired=true released=true",
            self.launch.pid
        );
    }
}

fn process_identity(pid: u32) -> Launch {
    #[cfg(windows)]
    let created = Some(
        auriga_platform::process::test_windows_processes(&[pid])
            .expect("process table")
            .into_iter()
            .find_map(|(candidate, created)| (candidate == pid).then_some(created).flatten())
            .expect("process creation FILETIME"),
    );
    #[cfg(unix)]
    let created = None;
    let launch = Launch::new(pid, created);
    assert!(
        Snapshot::read(&[launch])
            .expect("process table")
            .confirms(launch)
    );
    launch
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
        assert!(
            LocalOwnerStream::try_connect(&LocalOwnerEndpoint::for_data_dir(&data).unwrap())
                .is_err()
        );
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
    fn run(&mut self, bin: &Path, root: &TempTestDir, group: &str) -> Daemon {
        let data = root.sub("data");
        let logs = root.sub("logs");
        let t0 = Instant::now();
        let output =
            Command::new(bin.join(format!("auri-desktop{}", std::env::consts::EXE_SUFFIX)))
                .env_remove("AURIGA_TEST_DESK_RELEASE_DIR")
                .arg("--data-dir")
                .arg(&data)
                .arg("--log-dir")
                .arg(&logs)
                .arg("--smoke-exit-after-ready")
                .output()
                .expect("spawn release auri-desktop");
        let total = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            output.status.success(),
            "DESK-003 group={group}, exit={}",
            output.status
        );
        let (attach, ready) = parse_smoke_metrics(&output.stdout);
        assert!(attach > 0.0 && ready >= attach && total >= ready);
        self.attach.push(attach);
        self.ready.push(ready);
        self.total.push(total);
        let node = Daemon::inspect(
            &data,
            &bin.join(format!("auri{}", std::env::consts::EXE_SUFFIX)),
        );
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
    let host = HeadlessHost::start(config).expect("fixture host");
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
    host.shutdown().await;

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
    let mut initial = Measurements::default();
    let mut restart = Measurements::default();
    let mut hot = Measurements::default();
    for round in 0..5 {
        let root = TempTestDir::new(&format!("desk003-cold-{round}"));
        assert!(!root.sub("data").exists());
        initial.run(&bin, &root, "initial").stop(&root);
    }
    let root = TempTestDir::new("desk003-same-root");
    let mut prior = Measurements::default().run(&bin, &root, "warmup");
    for round in 0..5 {
        prior.stop(&root);
        if round == 0 {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("fixture runtime")
                .block_on(seed_history(&root, &prior.status));
        }
        let current = restart.run(&bin, &root, "restart");
        current.compare(&prior, false);
        prior = current;
    }
    for _ in 0..5 {
        hot.run(&bin, &root, "live").compare(&prior, true);
    }
    prior.stop(&root);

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
