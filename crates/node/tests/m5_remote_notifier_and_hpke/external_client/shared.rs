//! NPKG-007 受控组。独立远端在两回合已运行后接入，本机订阅从发起前开始。
use super::*;
use auriga_node::test_support::harness_adapter::HarnessRegistryConfig;
use auriga_platform::fs::controlled::Directory;
use auriga_protocol::{
    CursorStreamFrame, ExtensionKind, ExtensionOp, SessionCancelParams, SessionCreatedResult,
    TimelineDelta, TimelineEventStamp,
};
use futures_util::FutureExt as _;
use serde_json::Value;
use std::io::Write as _;
use support::process_identity::{Launch, Snapshot};

const COUNTER: &str = "completion-counter";

struct Fixture {
    root: TempTestDir,
    nonce: String,
    config: Vec<u8>,
}

impl Fixture {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let nonce = format!("{:032x}", u128::from_be_bytes(random));
        let parent = Directory::root(&std::env::temp_dir()).unwrap();
        let private = parent.exclusive(&format!("npkg-{nonce}")).unwrap();
        let root = TempTestDir {
            path: private.directory().path().to_owned(),
        };
        for name in ["workspace", "workspace-b", "data", "logs", "codex"] {
            private.directory().private(name).unwrap();
        }
        drop(private);
        let program = root.sub("codex/npkg-codex.exe");
        let source = support::find_mock_codex_exe();
        let expected = std::env::var("AURIGA_TEST_NPKG_CODEX_SHA256")
            .expect("SHA-256 of this build's mock_codex_app_server test executable");
        assert!(sha256_hex(&fs::read(&source).unwrap()).eq_ignore_ascii_case(&expected));
        fs::copy(source, &program).unwrap();
        assert!(sha256_hex(&fs::read(&program).unwrap()).eq_ignore_ascii_case(&expected));

        let mut environment = Sha256::new();
        environment.update(&nonce);
        for key in ["PATH", "PATHEXT", "OS", "PROCESSOR_ARCHITECTURE"] {
            environment.update([0]);
            environment.update(std::env::var(key).unwrap().as_bytes());
        }
        fs::write(
            root.sub("codex/environment.sha256"),
            format!("{:x}", environment.finalize()),
        )
        .unwrap();
        fs::write(root.sub("codex/driver.txt"), format!("v1 codex {nonce}")).unwrap();
        let config = serde_json::to_vec(&json!({
            "version":1, "entries":{
                "agy":{"enabled":false}, "pi":{"enabled":false},
                "codex":{"enabled":true,"customProgram":program,"source":"builtin_plugin"}
            }
        }))
        .unwrap();
        fs::write(root.sub("data/harness-config.json"), &config).unwrap();
        Self {
            root,
            nonce,
            config,
        }
    }

    fn start(&self) -> Arc<HeadlessHost> {
        let mut cfg = HeadlessHostConfig::for_paths(build_test_paths(&self.root)).unwrap();
        cfg.keyvault_prefer_hardware = false;
        cfg.keyvault_isolated_namespace = Some(format!("npkg-{}", self.nonce));
        cfg.native_harness_dir_overrides = Some(Vec::new());
        cfg.trusted_desktop_executables = Some(Vec::new());
        cfg.harness_registry = HarnessRegistryConfig::from_lookup(|key| {
            (key == "AURIGA_CODEX_APP_SERVER_CMD")
                .then(|| self.root.sub("codex/npkg-codex.exe").display().to_string())
        })
        .unwrap();
        assert_eq!(cfg.harness_registry.keys(), ["codex"]);
        Arc::new(HeadlessHost::start(cfg).expect("isolated owner"))
    }

    fn release(&self, label: &str, stage: &str) {
        let step = self.root.sub("codex").join(format!("{label}-{stage}"));
        let mut file = fs::File::create_new(step).expect("fresh release");
        file.write_all(self.nonce.as_bytes()).unwrap();
    }

    fn records(&self, finished: bool) -> Vec<Value> {
        let files = fs::read_dir(self.root.sub("codex"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|s| s == "jsonl"))
            .collect::<Vec<_>>();
        let [file] = files.as_slice() else {
            panic!("expected exactly one shared process")
        };
        let raw = fs::read_to_string(file).expect("driver events");
        let (rows, tail) = raw.rsplit_once('\n').expect("complete launch event");
        assert!(!finished || tail.is_empty(), "truncated driver event");
        let records: Vec<Value> = rows
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert!(records.iter().all(|r| r["event"] != "failed"));
        records
    }

    fn live(&self, host: &HeadlessHost) -> Launch {
        let rows = self.records(false);
        let row = &rows[0];
        assert!(row["event"] == "launch" && row["driver"] == "codex");
        assert!(row["args"] == json!(["app-server", "--stdio"]) && row["cwd"] == "codex-empty-cwd");
        assert!(
            row["noTestOverrides"] == true
                && row["environmentMatches"] == true
                && row["ipcStripped"] == true
        );
        let pid = serde_json::from_value(row["pid"].clone()).unwrap();
        let launch = Launch::new(pid, row["created"].as_str().and_then(|s| s.parse().ok()));
        assert!(host.process_registry().is_pid_managed(pid));
        assert!(Snapshot::read(&[launch]).unwrap().confirms(launch));
        launch
    }

    fn check_wire(&self) {
        assert!(
            fs::read(self.root.sub("data/harness-config.json")).unwrap() == self.config,
            "test host rewrote driver configuration"
        );
        let rows = self.records(true);
        let events = |name: &str| {
            rows.iter()
                .filter(|r| r["event"] == name)
                .collect::<Vec<_>>()
        };
        let threads = events("thread/start");
        assert_eq!(threads.len(), 2);
        let starts = events("turn/start");
        let interrupts = events("turn/interrupt");
        let ends = events("terminal");
        assert_eq!((starts.len(), interrupts.len(), ends.len()), (2, 1, 2));
        assert!(
            starts[0]["native"] != starts[1]["native"] && starts[0]["turn"] != starts[1]["turn"]
        );
        for (i, (label, workspace)) in [("codex-a", "workspace"), ("codex-b", "workspace-b")]
            .into_iter()
            .enumerate()
        {
            assert!(threads[i]["cwd"] == workspace && threads[i]["noOverrides"] == true);
            assert!(threads[i]["native"] == starts[i]["native"], "wrong thread");
            assert!(starts[i]["label"] == label && ends[i]["label"] == label);
            assert!(starts[i]["oneText"] == true && starts[i]["noOverrides"] == true);
            assert_eq!(ends[i]["cancel"].as_bool(), Some(i == 0));
            for field in ["native", "turn"] {
                assert!(starts[i][field].is_string() && starts[i][field] == ends[i][field]);
            }
        }
        for field in ["native", "turn"] {
            assert!(
                interrupts[0][field] == starts[0][field],
                "wrong interrupt target"
            );
        }
    }
}

struct Session {
    client: InProcessProtocolClient,
    created: SessionCreatedResult,
    run: String,
    label: &'static str,
    turn: u32,
}

impl Session {
    async fn begin(
        host: &HeadlessHost,
        workspace: PathBuf,
        title: &str,
        label: &'static str,
    ) -> Self {
        let mut client = InProcessProtocolClient::connect_local_owner(host).await;
        let Ok(CommandResponse::SessionCreate(created)) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.display().to_string(),
                harness_id: "codex".into(),
                title: Some(title.into()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: BTreeMap::new(),
            }))
            .await
        else {
            panic!("create shared session")
        };
        let sid = &created.session_id;
        assert!(client.subscribe_cursor(label, sid, None).await.is_none());
        let text = format!("npkg-{label}");
        let Ok(CommandResponse::SessionPrompt(accepted)) = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: text.clone(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
        else {
            panic!("begin shared prompt")
        };
        assert!(accepted.session_id == *sid && !accepted.run_id.is_empty());
        let mut session = Self {
            client,
            created,
            run: accepted.run_id,
            label,
            turn: 0,
        };
        let prompt = session.next().await;
        assert!(
            prompt.delta.kind == TimelineItemKind::UserPrompt
                && prompt.delta.text_delta == Some(text)
        );
        session.turn = prompt.delta.turn_index;
        session.progress("started").await;
        session
    }

    async fn next(&mut self) -> CursorStreamFrame<TimelineDelta> {
        let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = self.client.next_frame(Duration::from_secs(10)).await
        else {
            panic!("expected local delta")
        };
        assert!(subscription_id == self.label && frame.stream_id == self.created.session_id);
        assert!(
            frame.stamp.generation() == self.created.generation
                && frame.delta.subagent_session_id.is_none()
        );
        frame
    }

    async fn progress(&mut self, stage: &str) {
        let frame = self.next().await;
        let delta = frame.delta;
        assert!(delta.kind == TimelineItemKind::AssistantMessage && !delta.is_complete);
        assert!(
            delta.turn_index == self.turn
                && delta.text_delta == Some(format!("{}-{stage} ", self.label))
        );
    }

    async fn end(&mut self) -> Value {
        let frame = self.next().await;
        assert!(frame.delta.kind == TimelineItemKind::AssistantMessage && frame.delta.is_complete);
        assert!(
            frame.delta.turn_index == self.turn
                && frame.delta.item_key == format!("t{}:turn_end", self.turn)
        );
        assert!(!frame.coalesced && frame.stamp.anchor_seq() == frame.stamp.event_seq());
        self.receipt(frame.stamp)
    }

    fn receipt(&self, stamp: TimelineEventStamp) -> Value {
        json!({
            "rootSession":sha256_hex(&serde_json::to_vec(&self.created.session_id).unwrap()),
            "generation":sha256_hex(&serde_json::to_vec(&self.created.generation).unwrap()),
            "primaryTurn":self.turn, "primaryEndSeq":stamp.event_seq().get()
        })
    }
}

impl Observer {
    async fn expect_signal(&mut self, signal: &str) {
        assert!(self.next().await == signal, "expected {signal}");
    }
}

async fn exercise_shared(
    fixture: &Fixture,
    host: &HeadlessHost,
    exe: &Path,
) -> (Launch, SocketAddr) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host).await;
    let (address, pin) = enable_gateway_via_owner(&mut owner).await;
    assert!(address.ip().is_loopback());
    let mut counter = extension_owner::owner(host, true).await;
    assert!(!counter.status(COUNTER).await.enabled);
    counter
        .change("enable", COUNTER, ExtensionOp::Enable, None)
        .await;
    let kind = ExtensionKind::TurnCompleted;
    let granted = counter
        .change("grant", COUNTER, ExtensionOp::Grant, Some(kind))
        .await;
    assert_eq!(granted.grants, [kind]);

    let mut a = Session::begin(host, fixture.root.sub("workspace"), "NpkgFirst", "codex-a").await;
    let mut b = Session::begin(
        host,
        fixture.root.sub("workspace-b"),
        "NpkgSecond",
        "codex-b",
    )
    .await;
    assert!(a.run != b.run && a.created.session_id != b.created.session_id);
    let driver = fixture.live(host);
    for stage in ["closed", "reopened"] {
        for session in [&mut a, &mut b] {
            fixture.release(session.label, stage);
            session.progress(stage).await;
        }
    }
    let mut remote = Observer::spawn(exe);
    let (pid, id, public_key): (u32, String, String) =
        serde_json::from_str(&remote.next().await).expect("public test identity");
    assert!(id.starts_with("npkg-") && pid == remote.process.id() && pid != std::process::id());
    remote.send(
        &json!([
            address.to_string(),
            pin,
            host.node_id(),
            fixture.root.path,
            "shared"
        ])
        .to_string(),
    );
    remote.expect_signal("pending-denied").await;
    approve_device_via_owner(&mut owner, &id, RemotePeerRole::Client, &public_key).await;
    remote.send("registered");
    remote.expect_signal("shared-ready").await;

    assert!(matches!(
        owner
            .send_command(CommandPayload::SessionCancel(SessionCancelParams {
                session_id: a.created.session_id.clone(),
            }))
            .await,
        Ok(CommandResponse::SessionCancel(_))
    ));
    remote.expect_signal("shared-first").await;
    let first = a.end().await;
    assert!(!owner.read_summary(&a.created.session_id).await.is_running);
    assert!(owner.read_summary(&b.created.session_id).await.is_running);
    // 出口合帧后不能靠空文本区分终态。B 仍被屏障挡住时，A 取消不能产生正常完成事件。
    counter.wait(COUNTER, 0).await;
    fixture.release(b.label, "sibling-cancelled");
    remote.expect_signal("shared-progress").await;
    b.progress("sibling-cancelled").await;
    assert_eq!(fixture.live(host), driver);
    fixture.release(b.label, "finish");
    let receipt: Value = serde_json::from_str(&remote.next().await).expect("remote receipts");
    let second = b.end().await;
    assert!(
        receipt == json!({"first":first,"second":second}),
        "local and remote receipts differ"
    );
    counter.wait(COUNTER, 1).await;
    assert_eq!(counter.status(COUNTER).await.failures, 0);
    assert!(
        owner
            .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
                device_id: id
            }))
            .await
            .is_ok()
    );
    remote.expect_signal("closed DeviceRevoked").await;
    remote.finish().await;
    assert_eq!(fixture.live(host), driver);
    (driver, address)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the external remote build and AURIGA_TEST_NPKG_CODEX_SHA256 for this mock"]
async fn npkg_007_shared_remote_confirms_turns() {
    let exe = checked_external();
    let fixture = Fixture::new();
    let host = fixture.start();
    let run = tokio::time::timeout(
        Duration::from_secs(120),
        exercise_shared(&fixture, &host, &exe),
    );
    let result = std::panic::AssertUnwindSafe(run).catch_unwind().await;
    host.shutdown_with_timeout(Duration::from_secs(15))
        .await
        .expect("drain test host");
    assert!(host.process_registry().snapshot().drained());
    let (launch, address) = result
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        .expect("controlled exercise deadline");
    assert!(
        Snapshot::read(&[launch])
            .unwrap()
            .remaining(&[launch])
            .is_empty()
    );
    assert!(TcpStream::connect(address).await.is_err());
    fixture.check_wire();
    assert!(checked_external() == exe, "external observer changed");
    eprintln!(
        "NPKG-007 controlled shared=true active=2 cancelled=first progressed=second completed=second receipts=2 revoked=true drained=true"
    );
}
