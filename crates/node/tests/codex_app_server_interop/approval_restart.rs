//! DAEM-041：两个真正独立的宿主进程共享同一对临时数据库。
use super::*;
use std::fs;

const ROOT: &str = "AURIGA_TEST_CODEX_APPROVAL_RESTART_ROOT";

#[tokio::test]
async fn codex_approval_restart() {
    if let Some(root) = std::env::var_os(ROOT) {
        run_host(Path::new(&root)).await;
        return;
    }
    let tmp = TempTestDir::new("approval-restart");
    for phase in ["seed", "resume"] {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "approval_restart::codex_approval_restart",
                "--nocapture",
            ])
            .env(ROOT, &tmp.path)
            .status()
            .unwrap();
        assert!(status.success(), "{phase} host failed");
        assert!(tmp.sub(phase).is_file(), "{phase} did not run");
    }
}

async fn run_host(root: &Path) {
    let seed = root.join("seed");
    let resumed = seed.exists();
    let wire = root.join(if resumed {
        "resume.jsonl"
    } else {
        "seed.jsonl"
    });
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let host = start_host(root, &wire);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = if resumed {
        let sid = fs::read_to_string(&seed).unwrap();
        assert!(
            client
                .subscribe_cursor(SUBSCRIPTION, &sid, None)
                .await
                .is_none()
        );
        sid
    } else {
        create_codex_session(&mut client, &workspace).await
    };
    let audits = || host.control_store().list_approval_audits(&sid).unwrap();
    let before = audits();
    assert_eq!(before.len(), usize::from(resumed));
    let id = request_approval(&mut client, &sid).await;
    let accept = || PermissionDecisionInput::Selected {
        option_id: "accept".into(),
    };
    if let Some(old) = before.first() {
        assert_ne!(old.approval_id, id, "reused approval after restart");
        assert_eq!(
            client
                .approval_decide(&sid, &old.approval_id, accept())
                .await
                .unwrap_err()
                .0,
            ContractErrorCategory::InvalidRequest
        );
        assert_eq!(audits(), before);
        assert!(!fs::read_to_string(&wire).unwrap().contains("\"id\":8801"));
    }
    assert!(
        client
            .approval_decide(&sid, &id, accept())
            .await
            .unwrap()
            .applied
    );
    let (_, _, end) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(end.delta.item_key.ends_with(":turn_end"));
    assert_eq!(
        client
            .approval_decide(&sid, &id, accept())
            .await
            .unwrap_err()
            .0,
        ContractErrorCategory::InvalidRequest
    );
    let after = audits();
    assert_eq!(after.len(), before.len() + 1);
    assert!(before.iter().all(|old| after.contains(old)));
    assert!(after.iter().any(|a| a.approval_id == id
        && a.decision == ApprovalAuditDecision::Selected
        && a.selected_option_id.as_deref() == Some("accept")));
    verify_history(&mut client, &sid, &after).await;
    host.shutdown().await;
    let log = fs::read_to_string(wire).unwrap();
    assert_eq!(log.contains("thread/resume"), resumed);
    let replies: Vec<_> = log
        .lines()
        .filter(|line| line.contains("\"id\":8801"))
        .collect();
    assert_eq!(replies.len(), 1);
    assert!(replies[0].contains("\"decision\":\"accept\""));
    fs::write(root.join(if resumed { "resume" } else { "seed" }), sid).unwrap();
}

fn start_host(root: &Path, wire: &Path) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        ),
    ));
    cfg.harness_registry = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".into(), "approval_suspend".into()),
        (
            "AURIGA_MOCK_CODEX_LOG".into(),
            wire.to_string_lossy().into_owned(),
        ),
    ]));
    HeadlessHost::start(cfg).unwrap()
}

async fn request_approval(client: &mut InProcessProtocolClient, sid: &str) -> String {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: "trigger approval".into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(WAIT, async {
        loop {
            if let ServerFrame::StreamDelta { frame, .. } = client.next_frame(WAIT).await.unwrap()
                && let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                assert_eq!(card.tool_call_id, "cmd-suspend");
                return card.approval_id;
            }
        }
    })
    .await
    .expect("pending approval")
}

async fn verify_history(
    client: &mut InProcessProtocolClient,
    sid: &str,
    after: &[auriga_control_plane::ports::control_store::ApprovalAuditRecord],
) {
    let CommandResponse::SessionHistoryPage(page) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: sid.to_owned(),
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(10),
                continuation: None,
                expanded_scopes: None,
                recovery_after_seq: None,
                target_seq: None,
                recovery_id: None,
            },
        ))
        .await
        .unwrap()
    else {
        panic!("history")
    };
    for audit in after {
        assert!(
            page.items
                .iter()
                .filter_map(|item| item.approval_card.as_ref())
                .any(|card| card.approval_id == audit.approval_id
                    && card.status == ApprovalCardStatus::Approved)
        );
    }
}
