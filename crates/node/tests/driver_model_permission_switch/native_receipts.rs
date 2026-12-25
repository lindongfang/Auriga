//! 对照受管进程实收的完整配置调用。原始帧只在临时夹具内比较。
use super::*;
use serde_json::json;
#[path = "acp_subscriptions.rs"]
mod acp_subscriptions;

const TEXT: &str = "  合成内容  \n";
const MODEL: &str = "gemini-3.1-flash";

struct Capture {
    pids: Vec<u32>,
    frames: Vec<(u32, String)>,
}

impl Capture {
    fn launches(meta: &str, acp: bool) -> Vec<Launch> {
        let (mut launches, mut args) = (vec![], 0);
        for line in meta.lines() {
            if acp {
                let e: Value = serde_json::from_str(line).expect("launch event");
                if e["event"] == "spawn" {
                    launches.push(Launch::new(
                        serde_json::from_value(e["pid"].clone()).expect("PID"),
                        e["created"].as_u64(),
                    ));
                    assert!(e["args"] == json!([]) && e["argCount"] == 0, "ACP argv");
                    assert!(e["environmentMatches"] == true, "ACP environment");
                    args += 1;
                }
            } else if let Some(argv) = line.strip_prefix("ARGS=") {
                assert!(argv == "[]", "registered Codex argv");
                args += 1;
            }
        }
        if !acp {
            launches = codex_launches(meta);
            assert_eq!(
                meta.lines().filter(|s| *s == "ENV_MATCH=true").count(),
                launches.len()
            );
        }
        assert!(!launches.is_empty());
        assert_eq!(args, launches.len());
        launches
    }

    fn read(tmp: &TempTestDir, acp: bool, host: &HeadlessHost) -> Self {
        let meta = std::fs::read_to_string(tmp.sub("meta")).expect("launch metadata");
        let launches = Self::launches(&meta, acp);
        let pids: Vec<_> = launches.iter().map(|launch| launch.pid).collect();
        {
            let missing = if acp {
                meta.replacen("\"created\":", "\"omitted\":", 1)
            } else {
                meta.replacen("CREATED=", "OMITTED=", 1)
            };
            let incomplete = Self::launches(&missing, acp);
            assert_eq!(incomplete[0], Launch::new(pids[0], None));
            let reused = Snapshot::from_sample(Ok(vec![(pids[0], Some(1))])).unwrap();
            assert!(reused.remaining(&launches).is_empty());
            assert!(reused.remaining(&incomplete).contains(&pids[0]));
        }
        super::check_receipt_logs(
            tmp,
            &[
                "DCR_NATIVE_PRIVATE",
                "合成内容",
                "dcr-private-path",
                "mock-native-",
                "codex-raw-root-",
                MODEL,
                MINI,
            ],
        );
        assert_no_managed_or_recorded_pids_alive(
            host,
            &launches,
            if acp { "DCR-007 ACP" } else { "DCR-008 Codex" },
        );
        assert!(
            pids.iter()
                .all(|&p| !host.process_registry().is_pid_managed(p))
        );
        let raw = std::fs::read_to_string(tmp.sub("wire")).expect("capture");
        assert!(raw.ends_with('\n'), "incomplete capture");
        let frames = raw
            .split_terminator('\n')
            .map(|line| {
                let (pid, frame) = line.split_once('\t').expect("raw frame");
                (pid.parse().expect("PID"), frame.to_owned())
            })
            .collect();
        Self { pids, frames }
    }
}

fn codex_launches(meta: &str) -> Vec<Launch> {
    let pids = meta
        .lines()
        .filter_map(|s| s.strip_prefix("PID="))
        .map(|pid| pid.parse().expect("PID"))
        .collect::<Vec<_>>();
    let times = meta
        .lines()
        .filter_map(|s| s.strip_prefix("CREATED="))
        .collect::<Vec<_>>()
        .join("\n");
    process_identity::pair_launches(&pids, &times)
}

#[derive(Default)]
struct Expected {
    frames: Vec<(u32, String)>,
    connection: u32,
    id: usize,
    acp: bool,
}

impl Expected {
    fn connect(&mut self, pid: u32, acp: bool) {
        self.connection = pid;
        self.id = 0;
        self.acp = acp;
        let version = env!("CARGO_PKG_VERSION");
        if acp {
            let init = format!(
                r#"{{"protocolVersion":2,"info":{{"name":"auriga-harness-driver","version":"{version}"}},"capabilities":{{"elicitation":{{"form":{{}},"url":{{}}}}}}}}"#
            );
            self.send("initialize", &init);
        } else {
            let init = format!(
                r#"{{"clientInfo":{{"name":"auriga","title":"Auriga","version":"{version}"}},"capabilities":{{"experimentalApi":false}}}}"#
            );
            self.send("initialize", &init);
            self.frames
                .push((pid, r#"{"method":"initialized"}"#.into()));
        }
    }

    fn send(&mut self, method: &str, params: &str) {
        self.id += 1;
        let prefix = if self.acp { r#""jsonrpc":"2.0","# } else { "" };
        self.frames.push((
            self.connection,
            format!(
                r#"{{{prefix}"id":{},"method":"{method}","params":{params}}}"#,
                self.id
            ),
        ));
    }

    fn check(&self, frames: &[(u32, String)]) -> Result<(), usize> {
        if let Some(index) = frames
            .iter()
            .zip(&self.frames)
            .position(|(got, want)| got != want)
        {
            return Err(index);
        }
        if frames.len() != self.frames.len() {
            return Err(frames.len().min(self.frames.len()));
        }
        Ok(())
    }

    fn verify(&self, actual: &Capture) {
        if let Err(index) = self.check(&actual.frames) {
            panic!(
                "frame identity or bytes at index {index}, received={} expected={}",
                actual.frames.len(),
                self.frames.len()
            );
        }
        eprintln!(
            "native configuration processes={} frames={} reaped={}",
            actual.pids.len(),
            actual.frames.len(),
            actual.pids.len()
        );
    }

    fn mutations(&self, actual: &Capture, target: &str, value: &str) {
        let mut extra = actual.frames.clone();
        extra.push(extra[0].clone());
        assert!(self.check(&extra).is_err(), "extra request");
        let input = if self.acp {
            r#""prompt":["#
        } else {
            r#""input":["#
        };
        let added = format!(r#""effort":"extra",{input}"#);
        for (from, to) in [
            (target, "other-target"),
            (value, "other-value"),
            ("  合成内容", "合成内容"),
            (input, added.as_str()),
        ] {
            let mut changed = actual.frames.clone();
            let (_, line) = changed
                .iter_mut()
                .find(|(_, s)| s.contains(from))
                .expect("mutation target");
            *line = line.replacen(from, to, 1);
            assert!(self.check(&changed).is_err(), "changed frame");
        }
        eprintln!("native configuration rejected changes=5");
    }
}

fn config(model: Option<&str>, permission_mode: Option<&str>) -> SessionOptionPatch {
    SessionOptionPatch {
        model: model.map(str::to_owned),
        permission_mode: permission_mode.map(str::to_owned),
        session_options: BTreeMap::new(),
    }
}

fn setup(tmp: &TempTestDir, id: &str, spec: HarnessCommandSpec) -> (HeadlessHost, String) {
    setup_at(tmp, id, spec, &tmp.sub("dcr-private-path"))
}
fn setup_at(
    tmp: &TempTestDir,
    id: &str,
    mut spec: HarnessCommandSpec,
    workspace: &Path,
) -> (HeadlessHost, String) {
    std::fs::create_dir_all(workspace).expect("workspace");
    let prefix = if id == "codex" { "CODEX" } else { "ACP" };
    spec.env_overrides
        .insert("AURIGA_TEST_OVERRIDE".into(), "hdzoverride".into());
    spec.env_overrides.insert(
        format!("AURIGA_MOCK_{prefix}_STDIN_LOG"),
        tmp.sub("wire").to_string_lossy().into_owned(),
    );
    if id == "codex" {
        spec.env_overrides.insert(
            "AURIGA_MOCK_CODEX_META_LOG".into(),
            tmp.sub("meta").to_string_lossy().into_owned(),
        );
        spec.env_overrides.insert(
            "CODEX_HOME".into(),
            tmp.sub("home").to_string_lossy().into_owned(),
        );
    }
    let mut registry = HarnessRegistryConfig::new();
    registry.register(id, spec);
    let mut cfg = build_host_config(tmp, registry);
    let login = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([
        ("AURIGA_TEST_OVERRIDE".into(), "hdzoriginal".into()),
        ("AURIGA_TEST_PASSTHROUGH".into(), "hdz透传".into()),
        ("AURIGA_LOCAL_IPC_ENDPOINT".into(), "hdzinternal".into()),
    ]));
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(login)));
    tracing::info!("receipt log control");
    if id == "codex" {
        cfg.shared_daemon_idle_sleep_timeout =
            auriga_node::test_support::SharedDaemonIdleSleepOverride::After(Duration::from_secs(1));
    }
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("host");
    (host, workspace.to_string_lossy().into_owned())
}

fn launch(id: &str, workspace: &str) -> HarnessLaunchSpec {
    HarnessLaunchSpec {
        harness_id: id.into(),
        workspace_path: workspace.into(),
        root_session_id: None,
    }
}

async fn create(
    client: &mut InProcessProtocolClient,
    id: &str,
    work: &str,
    model: Option<&str>,
) -> String {
    let Ok(CommandResponse::SessionCreate(created)) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: work.into(),
            harness_id: id.into(),
            title: None,
            model: model.map(str::to_owned),
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }))
        .await
    else {
        panic!("create session")
    };
    created.session_id
}

async fn send(client: &mut InProcessProtocolClient, sid: &str, tag: &str, text: &str) {
    assert!(!matches!(
        client.subscribe_cursor(tag, sid, None).await,
        Some(ServerFrame::SubscriptionRejected { .. })
    ));
    prompt(client, sid, tag, text).await;
}

async fn prompt(client: &mut InProcessProtocolClient, sid: &str, tag: &str, text: &str) {
    assert!(
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.into(),
                text: text.into(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
            .is_ok(),
        "prompt"
    );
    let deadline = Instant::now() + WAIT;
    while let Some(event) = client
        .next_frame(deadline.saturating_duration_since(Instant::now()))
        .await
    {
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = event
            && subscription_id == tag
            && frame.stream_id == sid
            && is_turn_terminal(&frame.delta)
        {
            assert!(frame.delta.item_key.ends_with(":turn_end"), "completed");
            return;
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    panic!("no terminal on current subscription");
}

async fn update(
    client: &mut InProcessProtocolClient,
    sid: &str,
    p: SessionOptionPatch,
) -> Result<(), ContractErrorCategory> {
    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid.into(),
                model: p.model,
                permission_mode: p.permission_mode,
                session_options: p.session_options,
            },
        ))
        .await
        .map(|_| ())
        .map_err(|(category, message)| {
            assert!(
                ![
                    "DCR_NATIVE_PRIVATE",
                    "合成内容",
                    "dcr-private-path",
                    "mock-native-",
                    sid,
                    MODEL
                ]
                .iter()
                .any(|s| message.contains(s)),
                "public error exposure"
            );
            category
        })
}

impl Expected {
    fn acp_new(&mut self, pid: u32, work: &str) -> String {
        self.connect(pid, true);
        self.send(
            "session/new",
            &format!(r#"{{"cwd":{},"mcpServers":[]}}"#, json!(work)),
        );
        format!("mock-native-{pid}-1")
    }
    fn acp_mode(&mut self, native: &str) {
        self.send(
            "session/set_mode",
            &format!(r#"{{"sessionId":"{native}","modeId":"plan"}}"#),
        );
    }
    fn acp_model(&mut self, native: &str) {
        self.send(
            "session/set_model",
            &format!(r#"{{"sessionId":"{native}","modelId":"{MODEL}"}}"#),
        );
    }
    fn acp_turn(&mut self, native: &str) {
        let prompt = json!([{"type":"text","text":TEXT}]);
        self.send(
            "session/prompt",
            &format!(r#"{{"sessionId":"{native}","prompt":{prompt}}}"#),
        );
    }
}

#[tokio::test]
async fn dcr_007_acp_normalizes_before_first_step_and_preserves_partial() {
    for profile in ["agy", "agy_unsupported_set", "agy_partial_model_fail"] {
        let tmp = TempTestDir::new("dcr-steps");
        let _log = install_test_logger(&tmp);
        let spec = build_probe_acp_spec(&tmp.sub("meta"), Some(profile), true, None, None, None);
        let (host, work) = setup(&tmp, "agy", spec);
        let session = host
            .harness_adapter()
            .start_session(launch("agy", &work))
            .await
            .unwrap();
        let mut option = config(None, None);
        option
            .session_options
            .insert("other".into(), "value".into());
        for (input, error) in [
            (option, ContractErrorCategory::CapabilityUnsupported),
            (
                config(Some("  "), Some("plan")),
                ContractErrorCategory::InvalidRequest,
            ),
            (
                config(Some(MODEL), Some(" ")),
                ContractErrorCategory::InvalidRequest,
            ),
            (config(None, None), ContractErrorCategory::InvalidRequest),
        ] {
            assert!(
                session.handle.set_session_config(&input).await
                    == Err(SessionConfigApplyError::new(error)),
                "ACP input validation"
            );
        }
        let actual = session
            .handle
            .set_session_config(&config(Some("  gemini-3.1-flash "), Some(" plan  ")))
            .await;
        let expected = match profile {
            "agy" => Ok(()),
            "agy_partial_model_fail" => Err(SessionConfigApplyError::with_applied_patch(
                ContractErrorCategory::CapabilityUnsupported,
                config(None, Some("plan")),
            )),
            _ => Err(SessionConfigApplyError::new(
                ContractErrorCategory::CapabilityUnsupported,
            )),
        };
        assert!(actual == expected, "ACP applied fields");
        session.handle.shutdown().await.unwrap();
        host.shutdown().await;
        let capture = Capture::read(&tmp, true, &host);
        assert_eq!(capture.pids.len(), 1);
        let mut wire = Expected::default();
        let native = wire.acp_new(capture.pids[0], &work);
        wire.acp_mode(&native);
        if profile != "agy_unsupported_set" {
            wire.acp_model(&native);
        }
        wire.verify(&capture);
    }
}

#[tokio::test]
async fn dcr_007_acp_resume_and_load_do_not_repeat_updates() {
    for load in [false, true] {
        let tmp = TempTestDir::new("dcr-recover");
        let _log = install_test_logger(&tmp);
        let mut spec = build_probe_acp_spec(
            &tmp.sub("meta"),
            Some("agy_partial_model_fail"),
            true,
            None,
            None,
            None,
        );
        if load {
            spec.env_overrides
                .insert("AURIGA_MOCK_ACP_NO_RESUME_SESSION".into(), "1".into());
        }
        for key in [
            "AURIGA_MOCK_ACP_PERSIST_MODE_FILE",
            "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE",
        ] {
            spec.env_overrides
                .insert(key.into(), tmp.sub("mode").to_string_lossy().into_owned());
        }
        let (host, work) = setup(&tmp, "agy", spec);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let mut watch = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create(&mut client, "agy", &work, None).await;
        send(&mut client, &sid, "before", TEXT).await;
        assert!(
            watch
                .subscribe_watch("acp-summary", WatchTopic::SessionsSummary)
                .await
                .is_some()
        );
        let error = Err(ContractErrorCategory::CapabilityUnsupported);
        assert_eq!(
            update(&mut client, &sid, config(Some(MODEL), Some("plan"))).await,
            error
        );
        let Some(ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(rows),
            ..
        }) = watch.next_frame(WAIT).await
        else {
            panic!("ACP summary")
        };
        assert!(
            rows.iter().any(|s| s.session_id == sid
                && s.model.as_deref() == Some("gemini-3.1-pro")
                && s.permission_mode.as_deref() == Some("plan")),
            "partial summary"
        );
        assert_eq!(
            update(&mut client, &sid, config(Some(MODEL), None)).await,
            error
        );
        update(&mut client, &sid, config(None, Some("plan")))
            .await
            .unwrap();
        host.app().unload_session(&sid).await;
        send(&mut client, &sid, "after", TEXT).await;
        assert!(
            client.read_summary(&sid).await.permission_mode.as_deref() == Some("plan"),
            "persisted mode"
        );
        drop((client, watch));
        host.shutdown().await;
        let capture = Capture::read(&tmp, true, &host);
        let mut wire = Expected::default();
        assert_eq!(capture.pids.len(), 2);
        let native = wire.acp_new(capture.pids[0], &work);
        wire.acp_turn(&native);
        wire.acp_mode(&native);
        wire.acp_model(&native);
        wire.acp_model(&native);
        wire.acp_mode(&native);
        wire.connect(capture.pids[1], true);
        wire.send(
            if load {
                "session/load"
            } else {
                "session/resume"
            },
            &format!(
                r#"{{"sessionId":"{native}","cwd":{},"mcpServers":[]}}"#,
                json!(work)
            ),
        );
        wire.acp_turn(&native);
        wire.verify(&capture);
        wire.mutations(&capture, &native, MODEL);
    }
}

#[tokio::test]
async fn dcr_007_acp_v2_resume_and_load_omit_mcp_servers() {
    // DCR-007：ACP v2 协商下，session/new、session/resume 与 session/load 原帧均必须省略 mcpServers，
    // 且恢复后不得重复下发 session/set_mode / session/set_model。
    for load in [false, true] {
        let tmp = TempTestDir::new("dcr-v2-recover");
        let _log = install_test_logger(&tmp);
        let mut spec = build_probe_acp_spec(
            &tmp.sub("meta"),
            Some("agy_partial_model_fail"),
            true,
            None,
            None,
            None,
        );
        spec.env_overrides
            .insert("AURIGA_MOCK_ACP_V2".into(), "1".into());
        if load {
            spec.env_overrides
                .insert("AURIGA_MOCK_ACP_NO_RESUME_SESSION".into(), "1".into());
        }
        for key in [
            "AURIGA_MOCK_ACP_PERSIST_MODE_FILE",
            "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE",
        ] {
            spec.env_overrides
                .insert(key.into(), tmp.sub("mode").to_string_lossy().into_owned());
        }
        let (host, work) = setup(&tmp, "agy", spec);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create(&mut client, "agy", &work, None).await;
        send(&mut client, &sid, "before", TEXT).await;
        update(&mut client, &sid, config(None, Some("plan")))
            .await
            .unwrap();
        host.app().unload_session(&sid).await;
        send(&mut client, &sid, "after", TEXT).await;
        assert_eq!(
            client.read_summary(&sid).await.permission_mode.as_deref(),
            Some("plan"),
            "ACP v2 恢复后已保存的原生模式必须保留"
        );
        drop(client);
        host.shutdown().await;

        let capture = Capture::read(&tmp, true, &host);
        assert_eq!(capture.pids.len(), 2);
        let native = format!("mock-native-{}-1", capture.pids[0]);
        let mut wire = Expected::default();
        wire.connect(capture.pids[0], true);
        wire.send("session/new", &format!(r#"{{"cwd":{}}}"#, json!(work)));
        wire.acp_turn(&native);
        wire.acp_mode(&native);
        wire.connect(capture.pids[1], true);
        wire.send(
            if load {
                "session/load"
            } else {
                "session/resume"
            },
            &format!(r#"{{"sessionId":"{native}","cwd":{}}}"#, json!(work)),
        );
        wire.acp_turn(&native);
        for (_, frame) in &capture.frames {
            assert!(
                !frame.contains("mcpServers"),
                "ACP v2 所有 session/new、session/resume、session/load 原帧绝不可包含 mcpServers：{frame}"
            );
        }
        wire.verify(&capture);
    }
}

const A: &str = "codex-raw-root-1";
const B: &str = "codex-raw-root-2";
const DEFAULT: &str = "gpt-5.4";
const MINI: &str = "gpt-5.4-mini";
const MODEL_FIELD: &str = r#","model":"gpt-5.4-mini""#;
const MODE_FIELD: &str = r#","sandboxPolicy":{"type":"readOnly"}"#;

impl Expected {
    fn start(&mut self, work: &str, extra: &str) {
        self.send(
            "thread/start",
            &format!(r#"{{"cwd":{}{extra}}}"#, json!(work)),
        );
        self.send("model/list", "{}");
    }
    fn restore(&mut self, work: &str, thread: &str) {
        self.send(
            "thread/resume",
            &format!(r#"{{"threadId":"{thread}","cwd":{}}}"#, json!(work)),
        );
        self.send("model/list", "{}");
    }
    fn turn(&mut self, thread: &str, text: &str, extra: &str) {
        let input = json!([{"type":"text","text":text}]);
        self.send(
            "turn/start",
            &format!(r#"{{"threadId":"{thread}","input":{input}{extra}}}"#),
        );
    }
    fn release(&mut self, thread: &str) {
        self.send(
            "thread/unsubscribe",
            &format!(r#"{{"threadId":"{thread}"}}"#),
        );
    }
}

fn codex(tmp: &TempTestDir) -> (HeadlessHost, String) {
    let models = tmp.sub("models");
    std::fs::write(
        &models,
        json!([{"id":DEFAULT,"isDefault":true},{"id":MINI,"isDefault":false}]).to_string(),
    )
    .unwrap();
    let mut spec = mock_codex_spec("b03_caps", &tmp.sub("log"), Some(&models), true);
    spec.env_overrides.insert(
        "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL".into(),
        DEFAULT.into(),
    );
    spec.env_overrides.insert(
        "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX".into(),
        "workspaceWrite".into(),
    );
    setup(tmp, "codex", spec)
}

#[tokio::test]
async fn dcr_008_codex_failure_preserves_both_previous_values() {
    let tmp = TempTestDir::new("dcr-atomic");
    let _log = install_test_logger(&tmp);
    let (host, work) = codex(&tmp);
    let mut session = host
        .harness_adapter()
        .start_session(launch("codex", &work))
        .await
        .unwrap();
    session
        .handle
        .set_session_config(&config(Some(MINI), Some("read-only")))
        .await
        .unwrap();
    let mut options = config(Some(DEFAULT), Some("workspace-write"));
    options
        .session_options
        .insert("unexpected".into(), "unused".into());
    for (p, kind) in [
        (
            config(Some(DEFAULT), Some("unknown")),
            ContractErrorCategory::InvalidRequest,
        ),
        (
            config(Some("bad\nmodel"), Some("workspace-write")),
            ContractErrorCategory::InvalidRequest,
        ),
        (options, ContractErrorCategory::CapabilityUnsupported),
        (config(None, None), ContractErrorCategory::InvalidRequest),
    ] {
        let result = session.handle.set_session_config(&p).await;
        assert!(
            result == Err(SessionConfigApplyError::new(kind)),
            "expected empty rejection"
        );
        mode_probe_turn(&mut session).await;
    }
    session.handle.shutdown().await.unwrap();
    host.shutdown().await;
    let capture = Capture::read(&tmp, false, &host);
    assert_eq!(capture.pids.len(), 1);
    let mut wire = Expected::default();
    wire.connect(capture.pids[0], false);
    wire.start(&work, "");
    for _ in 0..4 {
        wire.turn(A, "ping", &format!("{MODEL_FIELD}{MODE_FIELD}"));
    }
    wire.release(A);
    wire.verify(&capture);
}

async fn read_without_waking(tmp: &TempTestDir, client: &mut InProcessProtocolClient, sid: &str) {
    let before = std::fs::read(tmp.sub("wire")).unwrap();
    let history = serde_json::from_value(json!({"sessionId":sid})).unwrap();
    assert!(
        client
            .send_command(CommandPayload::SessionHistoryPage(history))
            .await
            .is_ok()
    );
    assert!(
        std::fs::read(tmp.sub("wire")).unwrap() == before,
        "history traffic"
    );
}

async fn wait_for_sleep(tmp: &TempTestDir, host: &HeadlessHost) {
    let meta = std::fs::read_to_string(tmp.sub("meta")).unwrap();
    let launches = codex_launches(&meta);
    let pid = launches[0].pid;
    tokio::time::timeout(WAIT, async {
        while host.process_registry().is_pid_managed(pid)
            || !Snapshot::read(&launches)
                .unwrap()
                .remaining(&launches)
                .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
    })
    .await
    .expect("daemon idle sleep");
}

#[tokio::test]
async fn dcr_008_codex_isolates_runtime_overrides_and_never_replays_initial_or_observed() {
    for runtime in [true, false] {
        let tmp = TempTestDir::new("dcr-threads");
        let _log = install_test_logger(&tmp);
        let (host, work) = codex(&tmp);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let a = create(&mut client, "codex", &work, None).await;
        send(&mut client, &a, "a", TEXT).await;
        let b = create(&mut client, "codex", &work, (!runtime).then_some(MINI)).await;
        send(&mut client, &b, "b", TEXT).await;
        if runtime {
            update(&mut client, &a, config(Some(MINI), None))
                .await
                .unwrap();
            update(&mut client, &b, config(None, Some("read-only")))
                .await
                .unwrap();
        } else {
            assert!(
                client.read_summary(&b).await.model.as_deref() == Some(MINI),
                "initial model"
            );
        }
        for (sid, tag) in [(&a, "restore-a"), (&b, "restore-b")] {
            host.app().unload_session(sid).await;
            read_without_waking(&tmp, &mut client, sid).await;
            send(&mut client, sid, tag, TEXT).await;
            prompt(&mut client, sid, tag, TEXT).await;
        }
        let first = client.read_summary(&a).await;
        let second = client.read_summary(&b).await;
        assert!(
            first.model.as_deref() == Some(if runtime { MINI } else { DEFAULT })
                && first.permission_mode.as_deref() == Some("workspace-write"),
            "first restored configuration"
        );
        assert!(
            second.model.as_deref() == Some(DEFAULT)
                && second.permission_mode.as_deref()
                    == Some(if runtime {
                        "read-only"
                    } else {
                        "workspace-write"
                    }),
            "second restored configuration"
        );
        host.app().unload_session(&a).await;
        host.app().unload_session(&b).await;
        wait_for_sleep(&tmp, &host).await;
        read_without_waking(&tmp, &mut client, &a).await;
        send(&mut client, &a, "sleep-a", TEXT).await;
        send(&mut client, &b, "sleep-b", TEXT).await;
        host.app().unload_session(&a).await;
        host.app().unload_session(&b).await;
        drop(client);
        host.shutdown().await;
        let capture = Capture::read(&tmp, false, &host);
        assert_eq!(capture.pids.len(), 2);
        let mut wire = Expected::default();
        wire.connect(capture.pids[0], false);
        wire.start(&work, "");
        wire.turn(A, TEXT, "");
        wire.start(&work, if runtime { "" } else { MODEL_FIELD });
        wire.turn(B, TEXT, "");
        let overrides = if runtime {
            [(A, MODEL_FIELD), (B, MODE_FIELD)]
        } else {
            [(A, ""), (B, "")]
        };
        for (thread, extra) in overrides {
            wire.release(thread);
            wire.restore(&work, thread);
            wire.turn(thread, TEXT, extra);
            wire.turn(thread, TEXT, extra);
        }
        wire.release(A);
        wire.release(B);
        wire.connect(capture.pids[1], false);
        for (thread, extra) in overrides {
            wire.restore(&work, thread);
            wire.turn(thread, TEXT, extra);
        }
        wire.release(A);
        wire.release(B);
        wire.verify(&capture);
        wire.mutations(&capture, A, MINI);
    }
}
