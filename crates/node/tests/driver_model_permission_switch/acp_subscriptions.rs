//! 实际 ACP 输入、模式持久化及两种恢复入口。仅在内存按首次生成的原生标识归一化。
use super::*;
use crate::extension_traffic::{Ready, Traffic};
use auriga_protocol::ExtensionOp as Op;

const SECOND: &str = "  second\n  ";
const THIRD: &str = "  after resume\n";

async fn run(work: &Path, load: bool, managed: bool) -> Vec<(usize, String)> {
    let tmp = TempTestDir::new("dreg-acp");
    let _log = install_test_logger(&tmp);
    let mut spec = build_probe_acp_spec(&tmp.sub("meta"), Some("agy"), true, None, None, None);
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
    let ready = Ready::observe();
    let (host, workspace) = setup_at(&tmp, "agy", spec, work);
    let mut t = Traffic::start(&host, &tmp, managed, &ready).await;
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create(&mut client, "agy", &workspace, None).await;
    let mut reader = InProcessProtocolClient::connect_local_owner(&host).await;
    assert!(!tmp.sub("meta").exists() && !tmp.sub("wire").exists());
    send(&mut client, &sid, "before", TEXT).await;
    t.completed(&host, &tmp).await;
    let first = reader.read_summary(&sid).await;
    let before = std::fs::read(tmp.sub("wire")).unwrap();
    t.change(&host, &tmp, Op::Revoke).await;
    t.change(&host, &tmp, Op::Disable).await;
    assert_eq!(reader.read_summary(&sid).await.generation, first.generation);
    assert!(
        std::fs::read(tmp.sub("wire")).unwrap().eq(&before),
        "browse changed native calls"
    );
    update(&mut client, &sid, config(None, Some("plan")))
        .await
        .unwrap();
    prompt(&mut client, &sid, "before", SECOND).await;
    t.completed(&host, &tmp).await;
    host.app().unload_session(&sid).await;
    t.change(&host, &tmp, Op::Enable).await;
    t.change(&host, &tmp, Op::Grant).await;
    // 无活动执行体时列表只给宿主的占位代际。原代际须在实际恢复后检查。
    let cold = reader.read_summary(&sid).await;
    assert_eq!(
        cold.generation.host_boot_id(),
        first.generation.host_boot_id()
    );
    assert_eq!(cold.generation.counter(), 0);
    send(&mut client, &sid, "after", THIRD).await;
    t.completed(&host, &tmp).await;
    let restored = reader.read_summary(&sid).await;
    assert_eq!(restored.generation, first.generation);
    assert_eq!(restored.permission_mode.as_deref(), Some("plan"));
    assert_eq!(t.count(), if managed { 2 } else { 0 });
    drop((t, reader, client));
    host.shutdown().await;
    let capture = Capture::read(&tmp, true, &host);
    assert_eq!(capture.pids.len(), 2);
    let expected_workspace = resolve_session_cwd(Path::new(&workspace));
    let mut expected = Expected::default();
    let native = expected.acp_new(capture.pids[0], &expected_workspace);
    expected.acp_turn(&native);
    expected.acp_mode(&native);
    let input = |text: &str| {
        let prompt = json!([{"type":"text","text":text}]);
        format!(r#"{{"sessionId":"{native}","prompt":{prompt}}}"#)
    };
    expected.send("session/prompt", &input(SECOND));
    expected.connect(capture.pids[1], true);
    expected.send(
        if load {
            "session/load"
        } else {
            "session/resume"
        },
        &format!(
            r#"{{"sessionId":"{native}","cwd":{},"mcpServers":[]}}"#,
            json!(expected_workspace)
        ),
    );
    expected.send("session/prompt", &input(THIRD));
    expected.verify(&capture);
    expected.mutations(&capture, &native, "plan");
    capture
        .frames
        .iter()
        .map(|(pid, raw)| {
            let index = capture.pids.iter().position(|p| p == pid).unwrap();
            (index, raw.replace(&native, "SESSION"))
        })
        .collect()
}

#[tokio::test]
async fn dreg_006_acp_with_and_without_subscriptions_preserves_exact_input_and_restore() {
    let tmp = TempTestDir::new("dreg-work");
    let work = tmp.sub("dcr-private-path");
    for load in [false, true] {
        let control = run(&work, load, false).await;
        let active = run(&work, load, true).await;
        assert!(active.eq(&control), "actual ACP requests differ");
    }
}

// 两种预览样本与工作台共用。逐帧对照显式确认、下一轮未选择和相同手输。
// 此处只验证现有会话路径收到这些正文时的实际下行，不模拟浏览器到节点的连接。
#[tokio::test]
async fn dreg_012_confirmed_and_typed_samples_match_exact_acp_and_followup() {
    let samples: [&str; 2] = serde_json::from_str(include_str!(
        "../../../../clients/tests/e2e/dreg-composer.json"
    ))
    .unwrap();
    assert!(samples[0].starts_with('/') && samples[1].starts_with('@'));
    let tmp = TempTestDir::new("dreg-input");
    let _log = install_test_logger(&tmp);
    let spec = build_probe_acp_spec(&tmp.sub("meta"), Some("agy"), true, None, None, None);
    let (host, work) = setup(&tmp, "agy", spec);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create(&mut client, "agy", &work, None).await;
    assert!(!tmp.sub("meta").exists() && !tmp.sub("wire").exists());
    let turns = samples
        .map(|sample| [sample, "plain follow-up", sample])
        .concat();
    send(&mut client, &sid, "composer", turns[0]).await;
    for text in &turns[1..] {
        prompt(&mut client, &sid, "composer", text).await;
    }
    drop(client);
    host.shutdown().await;
    let capture = Capture::read(&tmp, true, &host);
    assert_eq!(capture.pids.len(), 1);
    let expected_work = resolve_session_cwd(Path::new(&work));
    let mut expected = Expected::default();
    let native = expected.acp_new(capture.pids[0], &expected_work);
    for text in turns {
        let prompt = json!([{"type":"text","text":text}]);
        expected.send(
            "session/prompt",
            &format!(r#"{{"sessionId":"{native}","prompt":{prompt}}}"#),
        );
    }
    expected.verify(&capture);
}
