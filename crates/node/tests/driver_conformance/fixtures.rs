//! 真实受管测试程序的启动配置、触发信号与独立协议期望。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use auriga_node::test_support::harness::HarnessNativeLifecycle;
use auriga_node::test_support::harness_adapter::HarnessRegistryConfig;
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::DriverTrackWire;
use serde_json::{Value, json};

use super::{Approval, Fixture, OBSERVED, Profile, Request, Scenario};
use crate::support::{TempTestDir, find_mock_codex_exe, mock_harness_registry};

pub(crate) struct Acp;

impl Fixture for Acp {
    const ID: &'static str = "mock";
    const TRACK: DriverTrackWire = DriverTrackWire::StandardAcp;
    const LIFECYCLE: HarnessNativeLifecycle = HarnessNativeLifecycle::SessionProcess;
    const FOREIGN: &'static str = "codex-thread:foreign";
    const PROFILES: &'static [Profile] = &[
        Profile {
            name: "resume",
            restore: &["session/resume"],
        },
        Profile {
            name: "load-only",
            restore: &["session/load"],
        },
        Profile {
            name: "restricted",
            restore: &[],
        },
    ];
    const ARGS: &'static [&'static str] = &[];
    fn handshake() -> Vec<Request> {
        vec![(
            "initialize",
            json!({
                "protocolVersion":2,
                "info":{"name":"auriga-harness-driver","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"elicitation":{"form":{},"url":{}}}
            }),
        )]
    }
    const RESTORED_MODE: &'static str = "plan";
    const APPROVAL: Option<Approval> = Some(Approval {
        prompt: "[PERM_ASK]",
        option: "42",
        raw_option: "42",
        replies: [
            (9001, r#"{"outcome":{"outcome":"selected","optionId":42}}"#),
            (9002, r#"{"outcome":{"outcome":"cancelled"}}"#),
        ],
        cancel_stop: "cancelled",
        before: Some("perm-before "),
        after: [Some("perm-selected:num:42"), Some("perm-cancelled")],
    });
    const CANCEL_PROMPT: &'static str = "[SLOW_CANCEL]";
    const ACTIVE: &'static str = "started-work ";

    fn starts(_turn: u8) -> Vec<String> {
        Vec::new()
    }

    fn reply(_pid: u32, _sibling: bool) -> Vec<String> {
        vec!["ack:".into(), "safe-chunk-1 ".into(), "safe-chunk-2".into()]
    }

    fn setup(tmp: &TempTestDir, scenario: Scenario) -> (HarnessRegistryConfig, LoginEnvSnapshot) {
        let mut env = BTreeMap::from([
            (
                "AURIGA_MOCK_ACP_PROBE_LOG".into(),
                tmp.sub("meta").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_ACP_STDIN_LOG".into(),
                tmp.sub("wire").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_ACP_DYNAMIC_MODELS_FILE".into(),
                "init.json".to_owned(),
            ),
            (
                "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE".into(),
                "restore.json".to_owned(),
            ),
        ]);
        if matches!(scenario, Scenario::FalseClaim(_)) {
            env.insert("AURIGA_MOCK_FAIL_RESUME_AND_LOAD".into(), "1".into());
        }
        let mut commands = mock_harness_registry(env);
        let mut login = BTreeMap::new();
        if matches!(scenario, Scenario::Input { custom: true, .. }) {
            let mut spec = commands.get(Self::ID).expect("ACP command").clone();
            spec.fixed_prefix_args = vec!["hdzprefix".into()];
            spec.args = vec!["".into(), " hdzargument 中文 ".into()];
            spec.display_program = Some(tmp.sub("hdzdisplay"));
            spec.env_overrides
                .insert("AURIGA_TEST_OVERRIDE".into(), "hdzoverride".into());
            commands.register(Self::ID, spec);
            login.insert("AURIGA_TEST_OVERRIDE".into(), "hdzoriginal".into());
            login.insert("AURIGA_TEST_PASSTHROUGH".into(), "hdz透传".into());
            login.insert("AURIGA_LOCAL_IPC_ENDPOINT".into(), "hdzinternal".into());
        }
        (commands, LoginEnvSnapshot::from_filtered_map(login))
    }

    fn prepare(workspace: &Path, profile: &Profile) {
        let caps = json!({
            "agentCapabilities": {
                "resumeSession": profile.restore.contains(&"session/resume"),
                "loadSession": profile.restore.contains(&"session/load"),
            },
            "models":["initial"], "defaultModel":"initial", "modes":["edit"], "defaultMode":"edit"
        });
        fs::write(workspace.join("init.json"), caps.to_string()).expect("handshake");
        let observed = json!({
            "models":[OBSERVED], "defaultModel":OBSERVED,
            "modes":[Self::RESTORED_MODE], "defaultMode": Self::RESTORED_MODE
        });
        fs::write(workspace.join("restore.json"), observed.to_string()).expect("restore");
    }

    fn launches(tmp: &TempTestDir) -> Vec<(u32, Vec<String>)> {
        let meta = tmp.sub("meta");
        if !meta.exists() {
            return vec![];
        }
        fs::read_to_string(meta)
            .expect("probe log")
            .lines()
            .filter_map(|line| {
                let entry: Value = serde_json::from_str(line).expect("probe entry");
                if entry["event"] != "spawn" {
                    return None;
                }
                let args: Vec<String> =
                    serde_json::from_value(entry["args"].clone()).expect("argv");
                assert!(entry["argCount"] == args.len(), "argument count changed");
                if !args.is_empty() {
                    assert!(
                        entry["environmentMatches"] == true,
                        "child environment changed"
                    );
                }
                Some((
                    serde_json::from_value(entry["pid"].clone()).expect("PID"),
                    args,
                ))
            })
            .collect()
    }

    fn create(cwd: &str) -> Request {
        ("session/new", json!({"cwd":cwd, "mcpServers":[]}))
    }

    fn prompt(native: &str, text: &str) -> Request {
        (
            "session/prompt",
            json!({"sessionId":native,"prompt":[{"type":"text","text":text}]}),
        )
    }

    fn recovery_params(native: &str, cwd: &str) -> Value {
        json!({"cwd":cwd, "mcpServers":[], "sessionId":native})
    }

    fn cancel(native: &str) -> Request {
        ("session/cancel", json!({"sessionId":native}))
    }
}

pub(crate) struct Codex;

fn thread(native: &str) -> &str {
    native.strip_prefix("codex-thread:").expect("Codex prefix")
}

impl Fixture for Codex {
    const ID: &'static str = "codex";
    const TRACK: DriverTrackWire = DriverTrackWire::Native;
    const LIFECYCLE: HarnessNativeLifecycle = HarnessNativeLifecycle::SharedServer;
    const FOREIGN: &'static str = "acp:foreign";
    const PROFILES: &'static [Profile] = &[Profile {
        name: "resume",
        restore: &["thread/resume"],
    }];
    const ARGS: &'static [&'static str] = &["app-server", "--stdio"];
    fn handshake() -> Vec<Request> {
        vec![
            (
                "initialize",
                json!({
                    "clientInfo":{"name":"auriga","title":"Auriga","version":env!("CARGO_PKG_VERSION")},
                    "capabilities":{"experimentalApi":false}
                }),
            ),
            ("initialized", Value::Null),
        ]
    }

    fn after_open() -> Option<Request> {
        Some(("model/list", json!({})))
    }

    fn release(native: &str) -> Option<Request> {
        Some(("thread/unsubscribe", json!({"threadId":thread(native)})))
    }
    const RESTORED_MODE: &'static str = "read-only";
    const APPROVAL: Option<Approval> = Some(Approval {
        prompt: "approval",
        option: "d3",
        raw_option: r#""d3""#,
        replies: [
            (
                9951,
                r#"{"decision":{"futureRule":{"seq":900719925474099312345,"nested":true}}}"#,
            ),
            (9951, r#"{"decision":"cancel"}"#),
        ],
        cancel_stop: "end_turn",
        before: None,
        after: [None, None],
    });
    const CANCEL_PROMPT: &'static str = "cancel";
    const ACTIVE: &'static str = "partial-before-interrupt";

    fn starts(turn: u8) -> Vec<String> {
        // 启动回执和紧随其后的 turn/started 通知各提供一次相同的锚点。
        vec![format!("turn-{turn}"); 2]
    }

    fn reply(pid: u32, sibling: bool) -> Vec<String> {
        vec![if sibling {
            format!("reused-pid={pid}")
        } else {
            format!("ok-pid={pid}\u{2028}line2\u{2029}line3")
        }]
    }

    fn setup(tmp: &TempTestDir, scenario: Scenario) -> (HarnessRegistryConfig, LoginEnvSnapshot) {
        let commands = HarnessRegistryConfig::from_lookup(|key| {
            (key == "AURIGA_CODEX_APP_SERVER_CMD")
                .then(|| find_mock_codex_exe().to_string_lossy().into_owned())
        })
        .expect("Codex default entry");
        let mode = match scenario {
            Scenario::Approval => "available_decisions_passthrough",
            Scenario::Cancel => "soft_cancel_reuse",
            _ => "normal",
        };
        let env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([
            (
                "CODEX_HOME".into(),
                tmp.sub("home").to_string_lossy().into_owned(),
            ),
            ("AURIGA_HOST_TEST_MOCK_CODEX".into(), "1".into()),
            ("AURIGA_MOCK_CODEX_MODE".into(), mode.into()),
            (
                "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
                tmp.sub("wire").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_META_LOG".into(),
                tmp.sub("meta").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL".into(),
                OBSERVED.into(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX".into(),
                "readOnly".into(),
            ),
        ]));
        (commands, env)
    }

    fn launches(tmp: &TempTestDir) -> Vec<(u32, Vec<String>)> {
        let meta = tmp.sub("meta");
        if !meta.exists() {
            return vec![];
        }
        let log = fs::read_to_string(meta).expect("Codex startup log");
        let pids = log
            .lines()
            .filter_map(|l| l.strip_prefix("PID="))
            .map(|p| p.parse().expect("PID"));
        let args = log
            .lines()
            .filter_map(|l| l.strip_prefix("ARGS="))
            .map(|a| serde_json::from_str(a).expect("argv"));
        assert_eq!(pids.clone().count(), args.clone().count());
        pids.zip(args).collect()
    }

    fn create(cwd: &str) -> Request {
        ("thread/start", json!({"cwd":cwd}))
    }

    fn prompt(native: &str, text: &str) -> Request {
        (
            "turn/start",
            json!({"threadId":thread(native),"input":[{"type":"text","text":text}]}),
        )
    }

    fn recovery_params(native: &str, cwd: &str) -> Value {
        json!({"cwd":cwd,"threadId":thread(native)})
    }

    fn cancel(native: &str) -> Request {
        (
            "turn/interrupt",
            json!({"threadId":thread(native),"turnId":"turn-1"}),
        )
    }
}
