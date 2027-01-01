#![forbid(unsafe_code)]

//! 由 host/sdk-check.mjs 在独立临时资料目录中启动。
use auriga_plugin_pi::PiPlugin;
use auriga_plugin_spi::{
    ConfigFieldPatch, EphemeralStreamEvent, HarnessPlugin, OpenSessionSpec, PluginError, TurnInput,
    WorkspaceSecurityContext, WorkspaceTrustLevel,
    direct::{DirectDriver, DriverEvent, Finish, Reply},
};
use std::{
    collections::BTreeMap,
    io::Write,
    sync::{Arc, mpsc},
    time::Duration,
};

fn large_history(plugin: &PiPlugin, spec: &OpenSessionSpec) {
    let sessions = std::env::var("AURIGA_PI_TEST_SESSIONS").unwrap();
    let native = "00000000-0000-4000-8000-000000000000";
    let mut spec = spec.clone();
    spec.native_session_ref = Some(native.into());
    let path = std::path::Path::new(&sessions).join(format!("large_{native}.jsonl"));
    let mut file = std::fs::File::create_new(&path).unwrap();
    let header = serde_json::json!({"type":"session","version":3,"id":native,
        "cwd":spec.workspace.canonical_cli_root});
    writeln!(file, "{header}").unwrap();
    let text = "界🪐\\\"\u{2028}\u{2029}\n".repeat(360_000);
    assert!(text.len() > 5 * 1024 * 1024);
    let mut parent = None;
    for (id, content) in [("big", text.as_str()), ("tail", "end")] {
        let entry = serde_json::json!({"id":id, "parentId":parent, "type":"message",
            "message":{"role":"assistant","content":[{"type":"thinking","thinking":"hidden"},
                {"type":"text","text":content}]}
        });
        let mut line = serde_json::to_vec(&entry).unwrap();
        line.push(b'\n');
        file.write_all(&line).unwrap();
        parent = Some(id);
    }
    drop(file);
    let bytes = std::fs::read(&path).unwrap();
    let history = plugin.history(&spec).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history[0].text == text);
    assert_eq!(history[1].text, "end");
    assert!(bytes == std::fs::read(&path).unwrap());
}

fn start(
    plugin: &PiPlugin,
    id: &str,
    spec: &OpenSessionSpec,
    text: &str,
) -> mpsc::Receiver<DriverEvent> {
    try_start(plugin, id, spec, text).unwrap()
}

fn try_start(
    plugin: &PiPlugin,
    id: &str,
    spec: &OpenSessionSpec,
    text: &str,
) -> Result<mpsc::Receiver<DriverEvent>, PluginError> {
    let (tx, rx) = mpsc::channel();
    let input = TurnInput {
        turn_id: format!("turn-{id}"),
        idempotency_key: format!("key-{id}"),
        text: text.to_string(),
        skills: if text == "skill-test" {
            vec!["fixture".into()]
        } else {
            Vec::new()
        },
        attachments: if text == "skill-test" {
            vec!["attachment.txt".into()]
        } else {
            Vec::new()
        },
        config_patch: BTreeMap::from([(
            "model".into(),
            ConfigFieldPatch::Set("loopback/fixture".into()),
        )]),
    };
    plugin.start(
        id,
        spec.clone(),
        input,
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    )?;
    Ok(rx)
}

fn next(rx: &mpsc::Receiver<DriverEvent>) -> DriverEvent {
    let event = rx.recv_timeout(Duration::from_secs(15)).expect("Pi event");
    eprintln!("{event:?}");
    assert!(!matches!(
        event,
        DriverEvent::Finished(Finish::Failed(_)) | DriverEvent::Diverged(_)
    ));
    event
}

fn complete(rx: &mpsc::Receiver<DriverEvent>) -> Option<String> {
    let mut native = None;
    let mut text = String::new();
    let mut usage = false;
    loop {
        match next(rx) {
            DriverEvent::Bound(id) => native = Some(id),
            DriverEvent::Stream(EphemeralStreamEvent::TextDelta(delta)) => text.push_str(&delta),
            DriverEvent::Usage { input, output } => usage = input > 0 && output > 0,
            DriverEvent::Finished(Finish::Completed) => break,
            _ => {}
        }
    }
    assert_eq!(text, "answer\u{2028}\u{2029}");
    assert!(usage);
    native
}

fn main() {
    let cwd = std::env::var("AURIGA_PI_TEST_CWD").expect("use host/sdk-check.mjs");
    assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
    let plugin = PiPlugin::new();
    let ws = WorkspaceSecurityContext {
        workspace_id: "isolated".into(),
        canonical_cli_root: cwd.clone(),
        allowed_cwd_roots: vec![cwd],
        trust_level: WorkspaceTrustLevel::Untrusted,
        worktree_id: None,
    };
    let catalog = plugin.catalog(&ws).unwrap();
    assert!(catalog.models.iter().any(|s| s == "loopback/fixture"));
    assert!(catalog.skills.iter().any(|s| s == "fixture"));
    let mut spec = OpenSessionSpec {
        workspace: ws,
        native_session_ref: None,
        disable_project_extensions: true,
        force_global_default_session_dir: true,
    };
    let first = start(&plugin, "a", &spec, "prefix-test");
    let native = complete(&first).expect("first turn must bind");
    spec.native_session_ref = Some(native.clone());
    let sessions = plugin.list_native_sessions(&spec.workspace).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].native_ref, native);
    let history = plugin.history(&spec).unwrap();
    assert_eq!(history[0].text, "prefix-test");
    assert_eq!(history[1].text, "answer\u{2028}\u{2029}");
    let (tx, rx) = mpsc::channel();
    plugin
        .observe(
            "a",
            &spec,
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        )
        .unwrap();
    println!("external {native}");
    assert!(matches!(next(&rx), DriverEvent::ExternalUpdated));
    let new_turn = start(&plugin, "a", &spec, "after-cli");
    complete(&new_turn);
    println!("external {native}");
    assert!(matches!(next(&new_turn), DriverEvent::ExternalUpdated));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    plugin.unobserve("a").unwrap();
    assert!(matches!(
        new_turn.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert!(
        plugin
            .history(&spec)
            .unwrap()
            .iter()
            .any(|m| m.text == "external-cli")
    );
    complete(&start(&plugin, "a", &spec, "skill-test"));
    assert!(
        plugin.history(&spec).unwrap().iter().any(
            |m| m.text.contains("Local skill body") && m.text.contains("Local attachment body")
        )
    );
    let fork = start(&plugin, "a", &spec, "fork-test");
    let mut diverged = false;
    loop {
        match fork.recv_timeout(Duration::from_secs(15)).unwrap() {
            DriverEvent::Diverged(_) => diverged = true,
            DriverEvent::Finished(_) => break,
            _ => {}
        }
    }
    assert!(diverged, "concurrent CLI branch must be reported");
    plugin.close("a").unwrap();
    large_history(&plugin, &spec);
    spec.native_session_ref = None;
    let command = start(&plugin, "command", &spec, "launch-cancel");
    let child = std::path::Path::new(&spec.workspace.canonical_cli_root).join("child.pid");
    let limit = std::time::Instant::now() + Duration::from_secs(10);
    while !child.is_file() {
        assert!(
            std::time::Instant::now() < limit,
            "tool did not start: {:?}",
            command.try_iter().collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut same_file = spec.clone();
    loop {
        if let DriverEvent::Bound(id) = next(&command) {
            same_file.native_session_ref = Some(id);
            break;
        }
    }
    let duplicate = try_start(&plugin, "duplicate", &same_file, "must-not-run");
    assert!(matches!(duplicate,Err(PluginError::Runtime(reason)) if reason.contains("活跃写入者")));
    plugin.unobserve("command").unwrap();
    let concurrent = start(&plugin, "concurrent", &spec, "still-working");
    plugin.interrupt("command").unwrap();
    while !matches!(next(&command), DriverEvent::Finished(Finish::Cancelled)) {}
    let pid = std::fs::read_to_string(&child)
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let check_exit = "try {process.kill(+process.argv[1],0);process.exitCode=1} catch(e){if(e.code!=='ESRCH')throw e}";
    let exited = std::process::Command::new("node")
        .args(["-e", check_exit, &pid.to_string()])
        .status()
        .unwrap();
    assert!(exited.success(), "cancelled command still alive");
    complete(&concurrent);
    plugin.close("command").unwrap();
    plugin.close("concurrent").unwrap();
    spec.workspace.trust_level = WorkspaceTrustLevel::Trusted;
    spec.disable_project_extensions = false;
    spec.force_global_default_session_dir = false;
    let expire = start(&plugin, "expire", &spec, "/expire");
    let mut expiring = None;
    loop {
        match next(&expire) {
            DriverEvent::Interaction {
                request_id,
                expires_at,
                ..
            } => {
                assert!(expires_at.is_some());
                expiring = Some(request_id);
            }
            DriverEvent::TimedOut(id) => {
                assert_eq!(expiring, Some(id));
                break;
            }
            _ => {}
        }
    }
    while !matches!(next(&expire), DriverEvent::Finished(Finish::Completed)) {}
    plugin.close("expire").unwrap();
    let a = start(&plugin, "a", &spec, "/dialog");
    let b = start(&plugin, "b", &spec, "/dialog");
    for (id, rx) in [("a", &a), ("b", &b)] {
        loop {
            if let DriverEvent::Interaction {
                request_id, kind, ..
            } = next(rx)
            {
                if kind == "confirm" {
                    plugin.respond(id, &request_id, Reply::Approve).unwrap();
                } else {
                    assert_eq!(kind, "editor");
                    if id == "a" {
                        plugin.interrupt(id).unwrap();
                    } else {
                        plugin
                            .respond(id, &request_id, Reply::Input("changed".into()))
                            .unwrap();
                    }
                    break;
                }
            }
        }
    }
    while !matches!(next(&a), DriverEvent::Finished(Finish::Cancelled)) {}
    let mut notified = false;
    loop {
        match next(&b) {
            DriverEvent::Extension(e) if e.event_type == "notify" => {
                notified = e.payload_json.contains("changed")
            }
            DriverEvent::Finished(Finish::Completed) => break,
            _ => {}
        }
    }
    assert!(notified);
    plugin.close("a").unwrap();
    plugin.close("b").unwrap();
}
