#[path = "../../../../app/tests/acp_runtime_acceptance/support/mod.rs"]
mod support;

use acp_remote::adapters::acp::{AcpError, ExtensionFields, Version};
use serde_json::json;
use support::{Rig, deadline, finish, send, setup, sid};

#[tokio::test]
async fn each_connection_selects_its_own_wire_and_capabilities() {
    for (name, caps, resume) in [
        ("Combo-A", json!({"list":{},"resume":{},"close":{}}), true),
        ("Combo-B", json!({"list":{}}), false),
    ] {
        let mut peer = Rig::spawn();
        let reservation = peer
            .client
            .reserve_initialize(Version::V2, deadline())
            .unwrap();
        let id = reservation.id().unwrap().clone();
        finish(&send(&peer.client, reservation)).await;
        peer.respond(
            &id,
            json!({
                "protocolVersion":1,"agentInfo":{"name":"controlled-peer","version":name},
                "agentCapabilities":{"sessionCapabilities":caps}
            }),
        )
        .await;
        let strategy = peer.client.strategy().unwrap();
        let v1 = setup(Version::V1, "C:/isolated");
        assert!(strategy.new_session(&v1).is_ok());
        assert!(matches!(
            strategy.new_session(&setup(Version::V2, "C:/isolated")),
            Err(AcpError::ConfigurationVersionMismatch)
        ));
        assert_eq!(strategy.resume(sid("existing"), &v1).is_ok(), resume);
        assert!(!strategy.negotiated().capabilities.standard_replay);
        assert!(strategy.replay(sid("existing"), &v1).is_err());
        let audio = support::owned(br#"[{"type":"audio","mimeType":"audio/wav","data":"AA=="}]"#);
        assert!(
            strategy
                .prompt(sid("existing"), audio, ExtensionFields::empty().unwrap())
                .is_err()
        );
        use acp_remote::adapters::acp::{
            ConfigSourceStamp, Known, McpServer, SessionSetup, SetupSnapshot,
        };
        for (servers, directories) in [
            (vec![], vec!["C:/fixture/extra".into()]),
            (vec![McpServer::from_raw(Version::V1, support::owned(br#"{"type":"http","name":"local","url":"https://localhost/","headers":[]}"#)).unwrap()], vec![]),
            (vec![McpServer::from_raw(Version::V1, support::owned(br#"{"type":"sse","name":"local","url":"https://localhost/","headers":[]}"#)).unwrap()], vec![]),
        ] {
            let unsupported = SessionSetup::try_from_snapshot(SetupSnapshot {
                wire: Version::V1, source: ConfigSourceStamp { reference: "probe".into(), revision: 1 },
                cwd: Known::Known("C:/fixture".into()), mcp_servers: Known::Known(servers),
                additional_directories: Known::Known(directories), extra: ExtensionFields::empty().unwrap()
            }).unwrap();
            assert!(strategy.new_session(&unsupported).is_err());
        }
        assert_eq!(
            strategy
                .close(sid("existing"), ExtensionFields::empty().unwrap())
                .is_ok(),
            resume
        );
        println!(
            "{}",
            json!({"peer":"controlled","generation":name,"wire":1,"resume":resume,"close":resume,"otherModelBehavior":"unverified"})
        );
        peer.close().await;
    }
}

#[tokio::test]
async fn non_acp_and_pi_rpc_output_cannot_initialize_a_connection() {
    for output in [
        b"ordinary startup banner".as_slice(),
        br#"{"type":"response","command":"get_state","success":true,"data":{}}"#,
    ] {
        let mut peer = Rig::spawn();
        let reservation = peer
            .client
            .reserve_initialize(Version::V2, deadline())
            .unwrap();
        finish(&send(&peer.client, reservation)).await;
        peer.read.frame(output);
        peer.read.eof();
        let _termination = peer.next().await;
        assert!(peer.client.strategy().is_none());
        peer.close().await;
    }
}

#[tokio::test]
async fn invalid_native_entries_reject_and_redact_environment() {
    use acp_remote::platform::process_owner::{OwnedProcess, ProcessSpec};
    use std::path::{Path, PathBuf};
    let cwd = std::env::current_dir().unwrap();
    for executable in [
        PathBuf::from("relative.exe"),
        cwd.join("missing-native-pi-probe.exe"),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("node-https.ps1"),
    ] {
        let spec = ProcessSpec {
            executable,
            args: Vec::new(),
            cwd: cwd.clone(),
            env: vec![("PI_PROBE_SENTINEL".into(), "PRIVATE_TEST_VALUE".into())],
        };
        match OwnedProcess::spawn(spec, deadline()).await {
            Err(error) => assert!(!format!("{error:?} {error}").contains("PRIVATE_TEST_VALUE")),
            Ok(mut child) => {
                child.shutdown(deadline()).await.unwrap();
                panic!("invalid executable accepted")
            }
        }
    }
}

#[test]
fn profile_parser_preserves_windows_arguments_and_rejects_reserved_setup_fields() {
    use acp_remote::adapters::acp::node_configuration_profile::parse_profile;
    use base64::{Engine, engine::general_purpose::STANDARD};
    let bytes = include_bytes!("../profiles/windows-node.json");
    let mut profile: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let argument = "  中 文 \"quoted\"  ";
    let encoded = STANDARD.encode(
        argument
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    profile["launch"]["arguments_utf16le_base64"] = json!([encoded]);
    let serialized = serde_json::to_vec(&profile).unwrap();
    assert_eq!(
        parse_profile(serialized.clone()).unwrap().document(),
        serialized
    );
    profile["recipes"][0]["extra"] = json!({"cwd":"reserved"});
    assert!(parse_profile(serde_json::to_vec(&profile).unwrap()).is_err());
}

#[tokio::test]
async fn cancelling_first_session_preserves_second_on_the_same_connection() {
    use acp_remote::adapters::acp::ResponseDeadline;
    let mut peer = Rig::ready(Version::V1).await;
    let mut requests = Vec::new();
    for name in ["S1", "S2"] {
        let prompt = peer
            .client
            .strategy()
            .unwrap()
            .prompt(
                sid(name),
                support::owned(br#"[{"type":"text","text":"controlled"}]"#),
                ExtensionFields::empty().unwrap(),
            )
            .unwrap();
        let reservation = peer
            .client
            .reserve_request(prompt, ResponseDeadline::Unbounded)
            .unwrap();
        requests.push(reservation.id().unwrap().clone());
        finish(&send(&peer.client, reservation)).await;
    }
    let cancel = peer
        .client
        .reserve_cancel(sid("S1"), ExtensionFields::empty().unwrap())
        .unwrap();
    finish(&send(&peer.client, cancel)).await;
    let wire = String::from_utf8(peer.write.bytes()).unwrap();
    let frame: serde_json::Value = serde_json::from_str(wire.lines().last().unwrap()).unwrap();
    assert_eq!(frame["method"], "session/cancel");
    assert_eq!(frame["params"]["sessionId"], "S1");
    use acp_remote::adapters::acp::{Incoming, PromptResult, Response};
    for (request, reason) in requests.iter().zip(["cancelled", "end_turn"]) {
        let reply = peer.respond(request, json!({"stopReason":reason})).await;
        let Incoming::Response {
            id,
            response: Response::Prompt(PromptResult::Completed { .. }),
            raw,
        } = reply.incoming()
        else {
            panic!("controlled session did not reach a terminal prompt result")
        };
        assert_eq!(id, request);
        let frame: serde_json::Value = serde_json::from_slice(raw.bytes()).unwrap();
        assert_eq!(frame["result"]["stopReason"], reason);
    }
    assert!(peer.client.strategy().is_some());
    peer.close().await;
}

#[tokio::test]
async fn expired_job_shutdown_retains_owner_until_zero_and_spares_external_process() {
    observe_expired_shutdown(false).await;
}

#[tokio::test]
#[ignore = "PIH-011 strict reproduction of native Incomplete"]
async fn strict_incomplete_disposition() {
    observe_expired_shutdown(true).await;
}

async fn observe_expired_shutdown(require_incomplete: bool) {
    use acp_remote::platform::process_owner::{OwnedProcess, ProcessSpec, ShutdownDisposition};
    use std::{env, path::PathBuf};
    let exe = PathBuf::from(env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Start-Sleep -Seconds 60",
    ];
    let mut external = tokio::process::Command::new(&exe)
        .args(args)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let spec = ProcessSpec {
        executable: exe,
        args: [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Write-Output READY; Start-Sleep -Seconds 60",
        ]
        .iter()
        .map(Into::into)
        .collect(),
        cwd: env::current_dir().unwrap(),
        env: vec![],
    };
    let mut owner = OwnedProcess::spawn(spec, deadline()).await.unwrap();
    let io = owner.take_io().unwrap();
    use tokio::io::{AsyncBufReadExt, BufReader};
    let line = tokio::time::timeout_at(deadline(), BufReader::new(io.stdout).lines().next_line())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(line.as_deref(), Some("READY"));
    let first = owner.shutdown(tokio::time::Instant::now()).await.unwrap();
    let final_report = owner.shutdown(deadline()).await.unwrap();
    assert_eq!(final_report.active_processes, 0);
    assert!(external.try_wait().unwrap().is_none());
    external.kill().await.unwrap();
    println!(
        "PIH-011 initial={:?} initial_count={} final_count=0",
        first.disposition, first.active_processes
    );
    if require_incomplete {
        assert_eq!(first.disposition, ShutdownDisposition::Incomplete);
    } else if first.disposition == ShutdownDisposition::Incomplete {
        assert!(first.active_processes > 0);
    } else {
        assert_eq!(first.active_processes, 0);
    }
}

#[tokio::test]
async fn unsupported_client_io_is_rejected_and_unknown_updates_retain_raw_fields() {
    use acp_remote::adapters::acp::{Incoming, SessionEvent};
    let mut peer = Rig::ready(Version::V1).await;
    for method in ["fs/read_text_file", "terminal/create"] {
        let received = peer
            .feed(
                serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","method":method,"id":method,"params":{}}),
                )
                .unwrap(),
            )
            .await;
        let Incoming::UnsupportedRequest(request) = received.incoming() else {
            panic!("unexpected delegated capability")
        };
        let reply = peer.client.reserve_unsupported(request).unwrap();
        finish(&send(&peer.client, reply)).await;
        let bytes = peer.write.bytes();
        let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire["error"]["code"], -32601);
        assert_eq!(wire["id"], method);
        peer.write.clear();
    }
    let frame = br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"future_update","extra":{"raw":1e9999}}}}"#;
    let received = peer.feed(frame).await;
    let Incoming::Update {
        raw,
        event: SessionEvent::Other { .. },
        ..
    } = received.incoming()
    else {
        panic!("unknown update lost")
    };
    assert_eq!(raw.bytes(), frame);
    peer.close().await;
}

#[tokio::test]
async fn native_pe_receives_quotes_spaces_and_utf16_arguments_verbatim() {
    use acp_remote::platform::process_owner::{OwnedProcess, ProcessSpec};
    use std::{env, process::Command};
    use tokio::io::{AsyncBufReadExt, BufReader};
    let where_node = Command::new("where.exe").arg("node.exe").output().unwrap();
    assert!(where_node.status.success());
    let path = String::from_utf8(where_node.stdout).unwrap();
    let argument = "  中 文 \"quoted\"  ";
    let spec = ProcessSpec {
        executable: path.lines().next().unwrap().trim().into(),
        args: [
            "-e",
            "console.log(JSON.stringify(process.argv[1]))",
            argument,
        ]
        .iter()
        .map(Into::into)
        .collect(),
        cwd: env::current_dir().unwrap(),
        env: vec![],
    };
    let mut owner = OwnedProcess::spawn(spec, deadline()).await.unwrap();
    let io = owner.take_io().unwrap();
    let line = tokio::time::timeout_at(deadline(), BufReader::new(io.stdout).lines().next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(serde_json::from_str::<String>(&line).unwrap(), argument);
    assert_eq!(
        owner.shutdown(deadline()).await.unwrap().active_processes,
        0
    );
}
