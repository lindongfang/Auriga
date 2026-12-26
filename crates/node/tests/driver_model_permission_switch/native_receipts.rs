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

    fn describe_mismatch(&self, frames: &[(u32, String)], index: usize) -> String {
        match (frames.get(index), self.frames.get(index)) {
            (Some((got_pid, got_raw)), Some((want_pid, want_raw))) => {
                let pid_match = got_pid == want_pid;
                let actual = serde_json::from_str::<Value>(got_raw).ok();
                let expected = serde_json::from_str::<Value>(want_raw).ok();
                let actual_method = classify_method(
                    actual
                        .as_ref()
                        .and_then(|v| v.get("method"))
                        .and_then(Value::as_str),
                );
                let expected_method = classify_method(
                    expected
                        .as_ref()
                        .and_then(|v| v.get("method"))
                        .and_then(Value::as_str),
                );
                let actual_cwd = actual
                    .as_ref()
                    .and_then(|v| v.get("params"))
                    .and_then(|p| p.get("cwd"))
                    .and_then(Value::as_str);
                let expected_cwd = expected
                    .as_ref()
                    .and_then(|v| v.get("params"))
                    .and_then(|p| p.get("cwd"))
                    .and_then(Value::as_str);
                let cwd_only = match (actual_cwd, expected_cwd) {
                    (Some(a), Some(e)) if a != e => {
                        let from = format!(r#""cwd":{}"#, json!(e));
                        let to = format!(r#""cwd":{}"#, json!(a));
                        want_raw.contains(&from) && want_raw.replacen(&from, &to, 1) == *got_raw
                    }
                    _ => false,
                };
                let same_physical_cwd = match (actual_cwd, expected_cwd) {
                    (Some(a), Some(e)) => matches!(
                        (std::fs::canonicalize(a), std::fs::canonicalize(e)),
                        (Ok(pa), Ok(pe)) if pa == pe
                    ),
                    _ => false,
                };
                format!(
                    "pid_match={pid_match} actual_method={actual_method} expected_method={expected_method} cwd_only={cwd_only} same_physical_cwd={same_physical_cwd}"
                )
            }
            (Some((_, got_raw)), None) => {
                let actual_method = classify_frame_method(got_raw);
                format!(
                    "pid_match=false actual_method={actual_method} expected_method=missing cwd_only=false same_physical_cwd=false"
                )
            }
            (None, Some((_, want_raw))) => {
                let expected_method = classify_frame_method(want_raw);
                format!(
                    "pid_match=false actual_method=missing expected_method={expected_method} cwd_only=false same_physical_cwd=false"
                )
            }
            (None, None) => {
                "pid_match=false actual_method=missing expected_method=missing cwd_only=false same_physical_cwd=false"
                    .to_owned()
            }
        }
    }

    fn verify(&self, actual: &Capture) {
        if let Err(index) = self.check(&actual.frames) {
            let diag = self.describe_mismatch(&actual.frames, index);
            panic!(
                "frame identity or bytes at index {index}, received={} expected={} ({diag})",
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

/// 从夹具目录独立解析工作区物理路径，并与平台规范化契约交叉核验。
///
/// 仅用于经控制面 `SessionCreate` 建会话用例构造预期报文，绝不从实测帧反推期望；
/// 直接调用适配器的对照用例继续保留传入工作区路径原值。
fn resolve_session_cwd(workspace: &Path) -> String {
    assert!(workspace.is_dir(), "workspace fixture directory must exist");
    let raw_canonical = std::fs::canonicalize(workspace).expect("canonicalize fixture workspace");
    let independent = {
        #[cfg(windows)]
        {
            let text = raw_canonical.to_string_lossy();
            let stripped = if let Some(unc_tail) = text.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{unc_tail}")
            } else if let Some(drive_tail) = text.strip_prefix(r"\\?\") {
                drive_tail.to_owned()
            } else {
                text.into_owned()
            };
            let bytes = stripped.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                let mut chars: Vec<char> = stripped.chars().collect();
                chars[0] = chars[0].to_ascii_uppercase();
                chars.into_iter().collect::<String>()
            } else {
                stripped
            }
        }
        #[cfg(not(windows))]
        {
            raw_canonical.to_string_lossy().into_owned()
        }
    };
    let platform = auriga_platform::paths::canonicalize_workspace_path(workspace)
        .expect("platform canonical workspace")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        independent, platform,
        "夹具独立物理路径解析与平台工作区规范化契约不一致"
    );
    independent
}

fn classify_frame_method(raw: &str) -> &'static str {
    let parsed = serde_json::from_str::<Value>(raw).ok();
    classify_method(
        parsed
            .as_ref()
            .and_then(|v| v.get("method"))
            .and_then(Value::as_str),
    )
}

fn classify_method(method: Option<&str>) -> &'static str {
    match method {
        Some("initialize") => "initialize",
        Some("initialized") => "initialized",
        Some("session/new") => "session/new",
        Some("session/resume") => "session/resume",
        Some("session/load") => "session/load",
        Some("session/set_mode") => "session/set_mode",
        Some("session/set_model") => "session/set_model",
        Some("session/prompt") => "session/prompt",
        Some("thread/start") => "thread/start",
        Some("thread/resume") => "thread/resume",
        Some("thread/unsubscribe") => "thread/unsubscribe",
        Some("model/list") => "model/list",
        Some("turn/start") => "turn/start",
        Some(_) => "other",
        None => "missing",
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
        let expected_work = resolve_session_cwd(Path::new(&work));
        let mut wire = Expected::default();
        assert_eq!(capture.pids.len(), 2);
        let native = wire.acp_new(capture.pids[0], &expected_work);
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
                json!(expected_work)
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
        let expected_work = resolve_session_cwd(Path::new(&work));
        let mut wire = Expected::default();
        wire.connect(capture.pids[0], true);
        wire.send(
            "session/new",
            &format!(r#"{{"cwd":{}}}"#, json!(expected_work)),
        );
        wire.acp_turn(&native);
        wire.acp_mode(&native);
        wire.connect(capture.pids[1], true);
        wire.send(
            if load {
                "session/load"
            } else {
                "session/resume"
            },
            &format!(
                r#"{{"sessionId":"{native}","cwd":{}}}"#,
                json!(expected_work)
            ),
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
        let expected_work = resolve_session_cwd(Path::new(&work));
        let mut wire = Expected::default();
        wire.connect(capture.pids[0], false);
        wire.start(&expected_work, "");
        wire.turn(A, TEXT, "");
        wire.start(&expected_work, if runtime { "" } else { MODEL_FIELD });
        wire.turn(B, TEXT, "");
        let overrides = if runtime {
            [(A, MODEL_FIELD), (B, MODE_FIELD)]
        } else {
            [(A, ""), (B, "")]
        };
        for (thread, extra) in overrides {
            wire.release(thread);
            wire.restore(&expected_work, thread);
            wire.turn(thread, TEXT, extra);
            wire.turn(thread, TEXT, extra);
        }
        wire.release(A);
        wire.release(B);
        wire.connect(capture.pids[1], false);
        for (thread, extra) in overrides {
            wire.restore(&expected_work, thread);
            wire.turn(thread, TEXT, extra);
        }
        wire.release(A);
        wire.release(B);
        wire.verify(&capture);
        wire.mutations(&capture, A, MINI);
    }
}

#[test]
fn native_receipts_mismatch_summary_is_redacted_and_distinguishes_cwd_only() {
    let tmp = TempTestDir::new("dcr-diag-redacted");
    let ws = tmp.sub("private-workspace-sentinel");
    let other = tmp.sub("private-other-sentinel");
    std::fs::create_dir_all(&ws).expect("workspace");
    std::fs::create_dir_all(&other).expect("other");

    let canonical = resolve_session_cwd(&ws);
    #[cfg(unix)]
    let alias = {
        let link = tmp.sub("private-workspace-alias");
        std::os::unix::fs::symlink(&ws, &link).expect("symlink alias");
        link.to_string_lossy().into_owned()
    };
    #[cfg(windows)]
    let alias = ws
        .join(".")
        .join("..")
        .join("private-workspace-sentinel")
        .to_string_lossy()
        .into_owned();
    let foreign = resolve_session_cwd(&other);
    assert_ne!(alias, canonical);

    let mut expected = Expected::default();
    let _ = expected.acp_new(42, &canonical);

    // 1. 同物理目录别名差异：必须被逐字节拒绝，且脱敏摘要识别为 cwd_only=true, same_physical_cwd=true。
    let mut alias_frames = expected.frames.clone();
    alias_frames[1].1 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"session/new","params":{{"cwd":{},"mcpServers":[]}}}}"#,
        json!(&alias)
    );
    assert_eq!(expected.check(&alias_frames), Err(1));
    let alias_diag = expected.describe_mismatch(&alias_frames, 1);
    assert_eq!(
        alias_diag,
        "pid_match=true actual_method=session/new expected_method=session/new cwd_only=true same_physical_cwd=true"
    );
    assert!(!alias_diag.contains("private-workspace-sentinel"));
    assert!(!alias_diag.contains("private-workspace-alias"));

    // 2. 不同物理目录（真实错误目录）：必须被逐字节拒绝，且 same_physical_cwd=false。
    let mut foreign_frames = expected.frames.clone();
    foreign_frames[1].1 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"session/new","params":{{"cwd":{},"mcpServers":[]}}}}"#,
        json!(&foreign)
    );
    assert_eq!(expected.check(&foreign_frames), Err(1));
    let foreign_diag = expected.describe_mismatch(&foreign_frames, 1);
    assert_eq!(
        foreign_diag,
        "pid_match=true actual_method=session/new expected_method=session/new cwd_only=true same_physical_cwd=false"
    );
    assert!(!foreign_diag.contains("private-other-sentinel"));

    // 3. 含额外字段的真实错误帧变异：cwd_only=false，绝不泄漏敏感哨兵。
    let mut mutated_frames = expected.frames.clone();
    mutated_frames[1].1 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"session/new","params":{{"cwd":{},"mcpServers":[],"extra":"DCR_SECRET_SENTINEL"}}}}"#,
        json!(&canonical)
    );
    assert_eq!(expected.check(&mutated_frames), Err(1));
    let mutated_diag = expected.describe_mismatch(&mutated_frames, 1);
    assert_eq!(
        mutated_diag,
        "pid_match=true actual_method=session/new expected_method=session/new cwd_only=false same_physical_cwd=true"
    );
    assert!(!mutated_diag.contains("DCR_SECRET_SENTINEL"));

    // 4. 进程 PID 身份不匹配：即使字节相同也必须被拒绝且 pid_match=false。
    let mut wrong_pid_frames = expected.frames.clone();
    wrong_pid_frames[1].0 = 99;
    assert_eq!(expected.check(&wrong_pid_frames), Err(1));
    let pid_diag = expected.describe_mismatch(&wrong_pid_frames, 1);
    assert_eq!(
        pid_diag,
        "pid_match=false actual_method=session/new expected_method=session/new cwd_only=false same_physical_cwd=true"
    );
}

fn build_workspace_alias(tmp: &TempTestDir, ws: &Path) -> PathBuf {
    // 构造跨平台确定的同物理目录别名：Unix 使用真实符号链接覆盖 /var -> /private/var 类场景，
    // Windows 使用相对段回指原目录，确保传入拼写与规范化物理路径严格不同。
    #[cfg(unix)]
    {
        let link = tmp.sub("dcr-private-alias");
        std::os::unix::fs::symlink(ws, &link).expect("create workspace alias symlink");
        link
    }
    #[cfg(windows)]
    {
        let _ = tmp;
        ws.join(".")
            .join("..")
            .join(ws.file_name().expect("workspace directory name"))
    }
}

#[tokio::test]
async fn native_receipts_session_alias_matches_canonical_and_direct_preserves_raw() {
    // 1. ACP 客户端建会话入口：传入同物理目录别名，宿主按规范化物理目录发帧；
    //    未规范化别名预期、错误目录预期、篡改 cwd 帧与篡改 PID 帧均必须被逐字节拒绝。
    {
        let tmp = TempTestDir::new("dcr-alias-acp-client");
        let _log = install_test_logger(&tmp);
        let ws = tmp.sub("dcr-private-path");
        let other = tmp.sub("dcr-other-workspace");
        std::fs::create_dir_all(&other).expect("other workspace");
        let spec = build_probe_acp_spec(&tmp.sub("meta"), Some("agy"), true, None, None, None);
        let (host, _) = setup_at(&tmp, "agy", spec, &ws);
        let alias_ws = build_workspace_alias(&tmp, &ws);
        let alias_text = alias_ws.to_string_lossy().into_owned();
        let canonical_ws = resolve_session_cwd(&alias_ws);
        let canonical_other = resolve_session_cwd(&other);
        assert_ne!(alias_text, canonical_ws, "别名输入必须与规范化路径不同");
        assert_eq!(canonical_ws, resolve_session_cwd(&ws));

        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create(&mut client, "agy", &alias_text, None).await;
        send(&mut client, &sid, "alias-acp", TEXT).await;
        drop(client);
        host.shutdown().await;

        let capture = Capture::read(&tmp, true, &host);
        assert_eq!(capture.pids.len(), 1);
        let mut wire = Expected::default();
        let native = wire.acp_new(capture.pids[0], &canonical_ws);
        wire.acp_turn(&native);
        wire.verify(&capture);
        wire.mutations(&capture, &native, "text");

        let mut raw_alias_expected = Expected::default();
        let raw_native = raw_alias_expected.acp_new(capture.pids[0], &alias_text);
        raw_alias_expected.acp_turn(&raw_native);
        assert_eq!(raw_alias_expected.check(&capture.frames), Err(1));
        assert_eq!(
            raw_alias_expected.describe_mismatch(&capture.frames, 1),
            "pid_match=true actual_method=session/new expected_method=session/new cwd_only=true same_physical_cwd=true"
        );

        let mut wrong_dir_expected = Expected::default();
        let wrong_native = wrong_dir_expected.acp_new(capture.pids[0], &canonical_other);
        wrong_dir_expected.acp_turn(&wrong_native);
        assert_eq!(wrong_dir_expected.check(&capture.frames), Err(1));
        assert_eq!(
            wrong_dir_expected.describe_mismatch(&capture.frames, 1),
            "pid_match=true actual_method=session/new expected_method=session/new cwd_only=true same_physical_cwd=false"
        );

        let mut mutated_cwd = capture.frames.clone();
        let from = format!(r#""cwd":{}"#, json!(&canonical_ws));
        let to = format!(r#""cwd":{}"#, json!(&canonical_other));
        assert!(mutated_cwd[1].1.contains(&from));
        mutated_cwd[1].1 = mutated_cwd[1].1.replacen(&from, &to, 1);
        assert_eq!(wire.check(&mutated_cwd), Err(1));
    }

    // 2. Codex 客户端建会话入口：传入同物理目录别名，宿主按规范化物理目录发 thread/start；
    //    未规范化别名与错误目录预期必须在索引 2 被逐字节拒绝。
    {
        let tmp = TempTestDir::new("dcr-alias-codex-client");
        let _log = install_test_logger(&tmp);
        let ws = tmp.sub("dcr-private-path");
        let other = tmp.sub("dcr-other-workspace");
        std::fs::create_dir_all(&other).expect("other workspace");
        let (host, _) = codex(&tmp);
        let alias_ws = build_workspace_alias(&tmp, &ws);
        let alias_text = alias_ws.to_string_lossy().into_owned();
        let canonical_ws = resolve_session_cwd(&alias_ws);
        let canonical_other = resolve_session_cwd(&other);
        assert_ne!(alias_text, canonical_ws);

        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create(&mut client, "codex", &alias_text, None).await;
        send(&mut client, &sid, "alias-codex", TEXT).await;
        host.app().unload_session(&sid).await;
        drop(client);
        host.shutdown().await;

        let capture = Capture::read(&tmp, false, &host);
        assert_eq!(capture.pids.len(), 1);
        let mut wire = Expected::default();
        wire.connect(capture.pids[0], false);
        wire.start(&canonical_ws, "");
        wire.turn(A, TEXT, "");
        wire.release(A);
        wire.verify(&capture);
        wire.mutations(&capture, A, "text");

        let mut raw_alias_expected = Expected::default();
        raw_alias_expected.connect(capture.pids[0], false);
        raw_alias_expected.start(&alias_text, "");
        raw_alias_expected.turn(A, TEXT, "");
        raw_alias_expected.release(A);
        assert_eq!(raw_alias_expected.check(&capture.frames), Err(2));
        assert_eq!(
            raw_alias_expected.describe_mismatch(&capture.frames, 2),
            "pid_match=true actual_method=thread/start expected_method=thread/start cwd_only=true same_physical_cwd=true"
        );

        let mut wrong_dir_expected = Expected::default();
        wrong_dir_expected.connect(capture.pids[0], false);
        wrong_dir_expected.start(&canonical_other, "");
        wrong_dir_expected.turn(A, TEXT, "");
        wrong_dir_expected.release(A);
        assert_eq!(wrong_dir_expected.check(&capture.frames), Err(2));
        assert_eq!(
            wrong_dir_expected.describe_mismatch(&capture.frames, 2),
            "pid_match=true actual_method=thread/start expected_method=thread/start cwd_only=true same_physical_cwd=false"
        );
    }

    // 3. 直接适配器对照入口：不经控制面 SessionCreate 时，必须原样保留别名拼写，
    //    用规范化物理路径作为预期反而必须被拒绝。
    {
        let tmp = TempTestDir::new("dcr-alias-acp-direct");
        let _log = install_test_logger(&tmp);
        let ws = tmp.sub("dcr-private-path");
        let spec = build_probe_acp_spec(&tmp.sub("meta"), Some("agy"), true, None, None, None);
        let (host, _) = setup_at(&tmp, "agy", spec, &ws);
        let alias_ws = build_workspace_alias(&tmp, &ws);
        let alias_text = alias_ws.to_string_lossy().into_owned();
        let canonical_ws = resolve_session_cwd(&alias_ws);
        assert_ne!(alias_text, canonical_ws);

        let session = host
            .harness_adapter()
            .start_session(launch("agy", &alias_text))
            .await
            .expect("direct start_session with alias");
        session.handle.shutdown().await.expect("shutdown direct");
        host.shutdown().await;

        let capture = Capture::read(&tmp, true, &host);
        assert_eq!(capture.pids.len(), 1);
        let mut raw_wire = Expected::default();
        let _ = raw_wire.acp_new(capture.pids[0], &alias_text);
        raw_wire.verify(&capture);

        let mut canonical_wire = Expected::default();
        let _ = canonical_wire.acp_new(capture.pids[0], &canonical_ws);
        assert_eq!(canonical_wire.check(&capture.frames), Err(1));
        assert_eq!(
            canonical_wire.describe_mismatch(&capture.frames, 1),
            "pid_match=true actual_method=session/new expected_method=session/new cwd_only=true same_physical_cwd=true"
        );
    }
}
