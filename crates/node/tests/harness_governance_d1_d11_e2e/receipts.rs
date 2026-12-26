//! D8 真实业务状态、去重协调与控制库最小回执。
use super::*;
use auriga_protocol::{SessionMutationAck, SessionRenameParams};

pub(super) fn rename(sid: &str, title: &str) -> CommandPayload {
    CommandPayload::SessionRename(SessionRenameParams {
        session_id: sid.into(),
        title: Some(title.into()),
    })
}
pub(super) fn configure(sid: &str, mode: &str) -> CommandPayload {
    CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
        session_id: sid.into(),
        model: None,
        permission_mode: Some(mode.into()),
        session_options: BTreeMap::new(),
    })
}

pub(super) fn register(reg: &mut HarnessRegistryConfig, tmp: &TempTestDir) {
    reg.register(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".into(), "1".into()),
                ("AURIGA_MOCK_ACP_B03_PROFILE".into(), "agy".into()),
                ("AURIGA_MOCK_ACP_CAPS_IN_INIT".into(), "1".into()),
                (
                    "AURIGA_MOCK_ACP_PERSIST_MODE_FILE".into(),
                    tmp.sub("mode").display().to_string(),
                ),
                (
                    "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE".into(),
                    tmp.sub("mode").display().to_string(),
                ),
                (
                    "AURIGA_MOCK_ACP_WIRE_LOG".into(),
                    tmp.sub("config-wire").display().to_string(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
}

async fn title(
    reader: &mut InProcessProtocolClient,
    sid: &str,
    last: &mut u64,
    expected: &str,
) -> usize {
    let mut count = 0;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let duration = if count == 0 {
            deadline.saturating_duration_since(Instant::now())
        } else {
            Duration::from_millis(80)
        };
        let Some(ServerFrame::WatchUpdate {
            subscription_id,
            revision,
            state: WatchState::SessionsSummary(rows),
        }) = reader.next_frame(duration).await
        else {
            break;
        };
        assert_eq!(subscription_id, "watch-b");
        assert!(revision > *last);
        *last = revision;
        let row = rows.iter().find(|s| s.session_id == sid).unwrap();
        assert!(row.is_running && row.idle_warning.is_some());
        let matched = row.title.as_deref() == Some(expected);
        eprintln!("DREG-007 watch revision={revision} matched={matched} warning=true");
        if matched {
            count += 1;
        } else {
            assert_ne!(
                row.title.as_deref(),
                Some("receipt-title-b"),
                "duplicate old title"
            );
        }
    }
    count
}

pub(super) async fn rename_while_idle(
    host: &HeadlessHost,
    sid: &str,
    reader: &mut InProcessProtocolClient,
    mut revision: u64,
) -> CommandResponse {
    let mut writer = InProcessProtocolClient::connect_local_owner(host).await;
    let mut retry = InProcessProtocolClient::connect_local_owner(host).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let (release, gate) = tokio::sync::oneshot::channel();
    let key = "idle-rename";
    assert!(
        host.app()
            .observe_test_command("local:owner", key, tx, gate)
    );
    let command = || rename(sid, "receipt-title-b");
    let barrier = async {
        assert_eq!(rx.recv().await, Some("leader"));
        assert_eq!(rx.recv().await, Some("waiter"));
        assert!(rx.try_recv().is_err());
        release.send(()).unwrap();
        assert_eq!(rx.recv().await, Some("dispatch"));
    };
    let (first, duplicate, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            writer.send_command_with_id(key, command()),
            retry.send_command_with_id(key, command()),
            barrier
        )
    })
    .await
    .expect("real same-key overlap");
    assert!(rx.try_recv().is_err());
    let first = first.expect("idle rename");
    assert_eq!(first, duplicate.expect("joined"));
    assert_eq!(
        first,
        CommandResponse::SessionRename(SessionMutationAck {
            session_id: sid.into()
        })
    );
    assert_eq!(
        title(reader, sid, &mut revision, "receipt-title-b").await,
        1
    );
    writer
        .send_command_with_id("later-rename", rename(sid, "receipt-title-c"))
        .await
        .unwrap();
    assert_eq!(
        title(reader, sid, &mut revision, "receipt-title-c").await,
        1
    );
    assert_eq!(
        first,
        writer.send_command_with_id(key, command()).await.unwrap()
    );
    assert_eq!(rx.try_recv().unwrap(), "leader");
    assert!(rx.try_recv().is_err());
    assert!(reader.next_frame(Duration::from_millis(80)).await.is_none());
    assert_eq!(
        reader.read_summary(sid).await.title.as_deref(),
        Some("receipt-title-c")
    );
    eprintln!(
        "DREG-007 leaders=1 waiters=1 dispatches=1 joined=2 title_updates=1 replay_dispatches=0"
    );
    first
}

const MODE_A: &str = "plan";
const MODE_B: &str = "edit";

pub(super) async fn configure_twice(host: &HeadlessHost, ws: &Path, original: &str) -> String {
    let mut c = InProcessProtocolClient::connect_local_owner(host).await;
    // 损坏样本另占一键，不修改需要正常重放的行。
    c.send_command_with_id("corrupt-rename", rename(original, "receipt-title-c"))
        .await
        .unwrap();
    let sid = create_session(&mut c, ws, "agy", None, None).await;
    send_prompt_and_collect_text(&mut c, &sid, "initial").await;
    for (key, mode) in [("config-a", MODE_A), ("config-b", MODE_B)] {
        let response = c
            .send_command_with_id(key, configure(&sid, mode))
            .await
            .unwrap();
        assert_eq!(
            response,
            CommandResponse::SessionConfigUpdate(SessionMutationAck {
                session_id: sid.clone()
            })
        );
        let current = c.read_summary(&sid).await;
        assert!(!current.is_running && current.permission_mode.as_deref() == Some(mode));
    }
    sid
}

pub(super) fn rows(db: &rusqlite::Connection, sid: &str, configs: &str) {
    for (key, kind, id) in [
        ("idle-rename", "SessionRename", sid),
        ("later-rename", "SessionRename", sid),
        ("corrupt-rename", "SessionRename", sid),
        ("config-a", "SessionConfigUpdate", configs),
        ("config-b", "SessionConfigUpdate", configs),
    ] {
        let row: (u32, String, i64, String) = db
            .query_row(
                "SELECT count(*),kind,receipt_version,payload FROM command_idempotency
          WHERE client_id='local:owner' AND request_id=?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.1, kind);
        assert_eq!(row.2, 1);
        let payload: Value = serde_json::from_str(&row.3).unwrap();
        assert!(
            payload.eq(&json!({(kind):{"session_id":id}})),
            "expected only the session identifier"
        );
    }
}

pub(super) async fn repeated(client: &mut InProcessProtocolClient, sid: &str, configs: &str) {
    for (key, cmd) in [
        ("idle-rename", rename(sid, "changed")),
        ("config-a", configure(configs, MODE_B)),
    ] {
        let (err, _) = client.send_command_with_id(key, cmd).await.unwrap_err();
        assert_eq!(err, ContractErrorCategory::InvalidRequest);
    }
    let ack = client
        .send_command_with_id("config-a", configure(configs, MODE_A))
        .await
        .unwrap();
    assert_eq!(
        ack,
        CommandResponse::SessionConfigUpdate(SessionMutationAck {
            session_id: configs.into()
        })
    );
    // 重启后的未连接摘要没有当前驱动观测，不能从回执补出历史配置。
    assert!(client.read_summary(configs).await.permission_mode.is_none());
    assert_eq!(
        client.read_summary(sid).await.title.as_deref(),
        Some("receipt-title-c")
    );
}

pub(super) async fn verify_native(
    client: &mut InProcessProtocolClient,
    tmp: &TempTestDir,
    configs: &str,
    before: &[u8],
) {
    assert!(
        fs::read(tmp.sub("config-wire")).unwrap().eq(before),
        "replay reached the driver"
    );
    let saved = fs::read(tmp.sub("mode")).unwrap();
    let state: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(state["modes"]["currentModeId"].as_str(), Some(MODE_B));
    assert!(!matches!(
        client.subscribe_cursor("d8-resume", configs, None).await,
        Some(ServerFrame::SubscriptionRejected { .. })
    ));
    send_prompt_and_collect_text(client, configs, "resume").await;
    assert_eq!(
        client
            .read_summary(configs)
            .await
            .permission_mode
            .as_deref(),
        Some(MODE_B)
    );
    assert!(
        fs::read(tmp.sub("mode")).unwrap().eq(&saved),
        "native state was overwritten"
    );
    let log = fs::read_to_string(tmp.sub("config-wire")).unwrap();
    assert_eq!(log.matches("RPC:session/resume:").count(), 1);
    assert_eq!(log.matches("RPC:session/set_mode:").count(), 2);
    eprintln!(
        "DREG-007 configs=2 same_key_replay=1 replay_frames=0 restored_by_native_resume=true"
    );
}
