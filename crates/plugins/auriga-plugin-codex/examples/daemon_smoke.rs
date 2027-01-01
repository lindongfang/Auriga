#![forbid(unsafe_code)]
use auriga_plugin_codex::CodexPlugin;
use auriga_plugin_spi::direct::{DriverEvent, Finish, Reply, Sink};
use auriga_plugin_spi::{
    EphemeralStreamEvent, HarnessPlugin, OpenSessionSpec, TurnInput, WorkspaceSecurityContext,
    WorkspaceTrustLevel,
};
use std::sync::{Arc, mpsc};
use std::time::Duration;

fn input(text: &str) -> TurnInput {
    TurnInput {
        turn_id: text.into(),
        idempotency_key: text.into(),
        text: text.into(),
        skills: vec![],
        attachments: vec![],
        config_patch: Default::default(),
    }
}

fn channel() -> (Sink, mpsc::Receiver<DriverEvent>) {
    let (tx, rx) = mpsc::channel();
    (
        Arc::new(move |event| {
            let _ = tx.send(event);
        }),
        rx,
    )
}

fn main() {
    let cwd = std::env::var("AURIGA_CODEX_TEST_ROOT").expect("run via daemon-live.mjs");
    let home = std::path::PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
    assert_eq!(
        home.parent().unwrap().join("ws"),
        std::path::Path::new(&cwd)
    );
    let config = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(config.contains("http://127.0.0.1:"));
    let ws = WorkspaceSecurityContext {
        workspace_id: "smoke".into(),
        canonical_cli_root: cwd.clone(),
        allowed_cwd_roots: vec![cwd],
        trust_level: WorkspaceTrustLevel::Untrusted,
        worktree_id: None,
    };
    let mut spec = OpenSessionSpec {
        workspace: ws.clone(),
        native_session_ref: None,
        disable_project_extensions: true,
        force_global_default_session_dir: true,
    };
    let plugin = CodexPlugin::new();
    let driver = plugin.direct().unwrap();
    let catalog = driver.catalog(&ws).unwrap();
    assert!(catalog.skills.iter().any(|s| s == "auriga-sample"));
    assert!(!catalog.models.is_empty());
    assert!(driver.history(&spec).unwrap().is_empty());
    let (sink, rx) = channel();
    driver
        .start("first", spec.clone(), input("unicode"), sink)
        .unwrap();
    let mut text = String::new();
    let mut usage = None;
    loop {
        let ev = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        match ev {
            DriverEvent::Bound(reference) => spec.native_session_ref = Some(reference),
            DriverEvent::Stream(EphemeralStreamEvent::TextDelta(delta)) => text.push_str(&delta),
            DriverEvent::Usage { input, output } => usage = Some((input, output)),
            DriverEvent::Finished(Finish::Completed) => break,
            DriverEvent::Finished(other) => panic!("{other:?}"),
            _ => {}
        }
    }
    assert_eq!(text, "one\u{2028}two\u{2029}three");
    assert_eq!(usage, Some((23, 9)));
    let history = driver.history(&spec).unwrap();
    assert!(
        history
            .iter()
            .any(|e| e.role == "assistant" && e.text == text)
    );
    let sessions = plugin.list_native_sessions(&ws).unwrap();
    assert!(
        sessions
            .iter()
            .any(|s| Some(&s.native_ref) == spec.native_session_ref.as_ref())
    );

    driver.close("first").unwrap();
    let (watch, observer) = channel();
    driver.observe("observer", &spec, watch).unwrap();
    let (sink, rx) = channel();
    driver
        .start("resume", spec.clone(), input("second"), sink)
        .unwrap();
    assert!(matches!(done(&rx), Finish::Completed));
    assert!(matches!(
        observer.recv_timeout(Duration::from_secs(4)),
        Ok(DriverEvent::ExternalUpdated)
    ));
    driver.close("observer").unwrap();
    driver.close("resume").unwrap();
    let mut sample = input("invoke-sample");
    sample.skills.push("auriga-sample".into());
    let (sink, rx) = channel();
    driver.start("skill", spec.clone(), sample, sink).unwrap();
    assert!(matches!(done(&rx), Finish::Completed));
    let history = driver.history(&spec).unwrap();
    assert!(
        history
            .iter()
            .any(|e| e.role == "assistant" && e.text == "native-skill-expanded")
    );
    driver.close("skill").unwrap();
    println!("native skill expansion passed");
    let mut draft = spec.clone();
    draft.native_session_ref = None;
    let (sink, rx) = channel();
    driver
        .start("child", draft.clone(), input("child"), sink)
        .unwrap();
    let mut log = String::new();
    let pid = loop {
        match rx.recv_timeout(Duration::from_secs(12)).unwrap() {
            DriverEvent::Interaction {
                request_id, title, ..
            } => {
                assert!(title.contains("auriga-child:") && title.contains("Start-Sleep"));
                driver
                    .respond("child", &request_id, Reply::Approve)
                    .unwrap();
            }
            DriverEvent::Stream(EphemeralStreamEvent::ToolOutputChunk(chunk)) => {
                log.push_str(&chunk);
                if let Some((_, marker)) = log.split_once("auriga-child:")
                    && let Some((pid, _)) = marker.split_once('!')
                {
                    break pid.parse::<u32>().unwrap();
                }
            }
            DriverEvent::Finished(result) => {
                panic!("PowerShell did not report its PID: {result:?}")
            }
            _ => {}
        }
    };
    assert!(alive(pid));
    let (sink, two) = channel();
    driver
        .start("two", draft.clone(), input("parallel"), sink)
        .unwrap();
    let start = std::time::Instant::now();
    driver.interrupt("child").unwrap();
    assert!(matches!(done(&rx), Finish::Cancelled));
    assert!(matches!(done(&two), Finish::Completed));
    while start.elapsed() < Duration::from_secs(12) && alive(pid) {
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(
        !alive(pid),
        "the interrupted PowerShell process remained alive"
    );
    for id in ["child", "two"] {
        driver.close(id).unwrap();
    }
    let (sink, one) = channel();
    driver
        .start("one", draft.clone(), input("hold"), sink)
        .unwrap();
    loop {
        match one.recv_timeout(Duration::from_secs(10)).unwrap() {
            DriverEvent::Stream(EphemeralStreamEvent::TextDelta(_)) => break,
            DriverEvent::Finished(result) => panic!("unexpected end before steer: {result:?}"),
            _ => {}
        }
    }
    driver.steer("one", "steer").unwrap();
    driver.interrupt("one").unwrap();
    assert!(matches!(done(&one), Finish::Cancelled));
    driver.close("one").unwrap();
    for (token, accept) in [("decline", false), ("approve", true)] {
        let (sink, rx) = channel();
        driver
            .start(token, draft.clone(), input(token), sink)
            .unwrap();
        let mut decisions = 0;
        loop {
            let event = rx.recv_timeout(Duration::from_secs(15)).unwrap();
            match event {
                DriverEvent::Interaction {
                    request_id,
                    detail_json,
                    ..
                } => {
                    if accept {
                        let detail: serde_json::Value = serde_json::from_str(&detail_json).unwrap();
                        let changes = detail["item"]["changes"].as_array().unwrap();
                        assert_eq!(changes.len(), 1);
                        assert_eq!(
                            std::path::Path::new(changes[0]["path"].as_str().unwrap()),
                            std::path::Path::new(&ws.canonical_cli_root).join("approve.txt")
                        );
                    }
                    decisions += 1;
                    driver
                        .respond(
                            token,
                            &request_id,
                            if accept { Reply::Approve } else { Reply::Deny },
                        )
                        .unwrap();
                    assert!(driver.respond(token, &request_id, Reply::Approve).is_err());
                }
                DriverEvent::Finished(Finish::Completed) => break,
                DriverEvent::Finished(result) => panic!("{result:?}"),
                _ => {}
            }
        }
        assert_eq!(decisions, 1);
        assert_eq!(
            std::path::Path::new(&ws.canonical_cli_root)
                .join(format!("{token}.txt"))
                .exists(),
            accept
        );
        driver.close(token).unwrap();
    }
    println!("catalog, streaming, history, broadcast, interrupt, steer and approvals passed");
    for action in ["review/start", "thread/compact/start"] {
        let mut input = input(action);
        input.config_patch.insert(
            "action".into(),
            auriga_plugin_spi::ConfigFieldPatch::Set(action.into()),
        );
        let (sink, rx) = channel();
        driver.start(action, spec.clone(), input, sink).unwrap();
        let finish = done(&rx);
        println!("{action}: {finish:?}");
        assert!(matches!(finish, Finish::Completed));
        driver.close(action).unwrap();
    }
}

fn alive(pid: u32) -> bool {
    let check = format!(
        "if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{exit 0}} else {{exit 3}}"
    );
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &check])
        .status()
        .unwrap();
    match status.code() {
        Some(0) => true,
        Some(3) => false,
        _ => panic!("failed to check child process"),
    }
}

fn done(rx: &mpsc::Receiver<DriverEvent>) -> Finish {
    loop {
        let ev = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        if let DriverEvent::Finished(result) = ev {
            return result;
        }
    }
}
