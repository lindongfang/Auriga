//! #515 恢复阶段、实际派发与宿主命令结果。
mod support;
use auriga_node::test_support::blob::BlobLeasePort;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_protocol::{
    CommandPayload, CommandResponse, ContractErrorCategory, ExternalSessionPromptParams,
    ServerFrame, SessionCreateParams, SessionPromptParams,
};
use std::{collections::BTreeMap, fs, time::Duration};
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient as Client, TempTestDir, mock_harness_registry,
    read_mock_counters,
};

fn start(tmp: &TempTestDir, flags: &[&str]) -> HeadlessHost {
    start_with_idle(tmp, flags, None)
}

fn start_with_idle(tmp: &TempTestDir, flags: &[&str], idle: Option<Duration>) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.idle_reclaim_override = idle;
    cfg.harness_request_timeout = Duration::from_secs(2);
    let mut env = BTreeMap::from([(
        "AURIGA_MOCK_COUNTERS_FILE".to_string(),
        tmp.sub("counts").to_string_lossy().into_owned(),
    )]);
    for (key, file) in [
        ("AURIGA_MOCK_RESTORE_FAULT", "fault"),
        ("AURIGA_MOCK_CAPTURED_PROMPTS_FILE", "prompts"),
    ] {
        env.insert(key.into(), tmp.sub(file).to_string_lossy().into_owned());
    }
    for flag in flags {
        env.insert(format!("AURIGA_MOCK_ACP_{flag}"), "1".to_string());
    }
    cfg.harness_registry = mock_harness_registry(env);
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws)).unwrap()
}

fn input(sid: &str) -> CommandPayload {
    CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.into(),
        text: "next".into(),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: BTreeMap::new(),
    })
}

async fn turn(c: &mut Client, sid: &str, index: u32) {
    c.send_command(input(sid)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(frame) = c.recv_frame().await {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame.delta.item_key.ends_with(":turn_end")
            {
                assert_eq!(frame.delta.turn_index, index);
                return;
            }
        }
        panic!("missing terminal frame");
    })
    .await
    .unwrap();
}

async fn seed(tmp: &TempTestDir) -> String {
    let host = start(tmp, &["NO_RESUME_SESSION", "NO_LOAD_SESSION"]);
    let mut client = Client::connect_local_owner(&host).await;
    let sid = create(tmp, &mut client).await;
    turn(&mut client, &sid, 0).await;
    turn(&mut client, &sid, 1).await;
    drop(client);
    host.shutdown().await;
    assert_eq!(
        read_mock_counters(&tmp.sub("counts")),
        [
            "initialize",
            "session_new",
            "session_prompt",
            "session_prompt"
        ]
    );
    sid
}

async fn create(tmp: &TempTestDir, client: &mut Client) -> String {
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).unwrap();
    let sub_id = "s";
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some(format!("title-{sub_id}")),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_create")
    else {
        panic!("unexpected session_create");
    };
    let extra = client
        .subscribe_cursor(sub_id, &created.session_id, None)
        .await;
    assert!(extra.is_none());

    created.session_id
}

#[tokio::test]
async fn sess_070_no_recovery_after_restart() {
    let tmp = TempTestDir::new("no-recovery");
    let sid = seed(&tmp).await;
    let host = start(&tmp, &["NO_RESUME_SESSION", "NO_LOAD_SESSION"]);
    let mut c = Client::connect_local_owner(&host).await;
    c.subscribe_cursor("history", &sid, None).await;
    assert_eq!(read_mock_counters(&tmp.sub("counts")).len(), 4);
    let blob = "0515000000000001";
    host.blob_lease_adapter()
        .stage_ephemeral_blob(blob, "local:owner", "text/plain", b"synthetic", i64::MAX)
        .unwrap();
    let CommandPayload::SessionPrompt(mut prompt) = input(&sid) else {
        unreachable!()
    };
    prompt.attachment_blob_ids.push(blob.into());
    let err = c
        .send_command(CommandPayload::SessionPrompt(prompt))
        .await
        .unwrap_err();
    c.blob_lease_release(blob).await.unwrap();
    let snapshot = host
        .transcript_store()
        .unwrap()
        .recovery_snapshot(&sid)
        .unwrap();
    drop(c);
    host.shutdown().await;
    assert_eq!(&read_mock_counters(&tmp.sub("counts"))[4..], ["initialize"]);
    assert!(!snapshot.is_dirty);
    assert_eq!(snapshot.watermark.unwrap().next_turn_index, 2);
    assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
    assert_eq!(
        err.1,
        "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。"
    );
}

#[tokio::test]
async fn sess_069_current_connection_selects_restore_and_sends_once() {
    for (flags, expected) in [
        (&["NO_LOAD_SESSION"][..], "session_resume"),
        (&["NO_RESUME_SESSION"][..], "session_load"),
        (&[][..], "session_resume"),
        (&["V2"][..], "session_resume"),
    ] {
        let tmp = TempTestDir::new("restore-method");
        let sid = seed(&tmp).await;
        let host = start(&tmp, flags);
        let mut c = Client::connect_local_owner(&host).await;
        c.subscribe_cursor("history", &sid, None).await;
        turn(&mut c, &sid, 2).await;
        drop(c);
        host.shutdown().await;
        assert_eq!(
            &read_mock_counters(&tmp.sub("counts"))[4..],
            ["initialize", expected, "session_prompt"]
        );
        let prompts = fs::read_to_string(tmp.sub("prompts")).unwrap();
        let frames: Vec<serde_json::Value> = prompts
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(frames.len(), 3);
        assert!(frames[0]["params"]["sessionId"].is_string());
        assert_eq!(
            frames[2]["params"]["sessionId"],
            frames[0]["params"]["sessionId"]
        );
        assert_eq!(
            frames[2]["params"]["prompt"],
            serde_json::json!([{"type":"text","text":"next"}])
        );
    }
}

#[tokio::test]
async fn sess_070_only_method_absence_allows_fallback() {
    use ContractErrorCategory::{
        CapabilityUnsupported, HarnessAuthRequired, HarnessQuotaExhausted, HarnessTosRestricted,
        InternalUnavailable,
    };
    let tmp = TempTestDir::new("restore-fault");
    let sid = seed(&tmp).await;
    let host = start(&tmp, &[]);
    let mut c = Client::connect_local_owner(&host).await;
    c.subscribe_cursor("history", &sid, None).await;
    for (fault, category, hint) in [
        ("401", HarnessAuthRequired, "401"),
        ("403", HarnessTosRestricted, "403"),
        ("429", HarnessQuotaExhausted, "429"),
        ("timeout", InternalUnavailable, "重试原会话"),
        ("disconnect", InternalUnavailable, "重试原会话"),
        ("both", CapabilityUnsupported, "请新建会话"),
    ] {
        fs::write(tmp.sub("fault"), fault).unwrap();
        let n = read_mock_counters(&tmp.sub("counts")).len();
        for attempt in 0..2 {
            let (actual, message) = c
                .send_command_with_id(fault, input(&sid))
                .await
                .unwrap_err();
            assert_eq!(actual, category);
            if attempt == 0 && category == InternalUnavailable {
                assert_eq!(
                    &read_mock_counters(&tmp.sub("counts"))[n..],
                    ["initialize", "resume_failed"]
                );
            }
            assert!(!message.contains("SYN_RECOVERY_PRIVATE"));
            assert!(message.contains(hint), "{fault}");
        }
        let expected = if category == InternalUnavailable {
            &["initialize", "resume_failed", "initialize", "resume_failed"][..]
        } else if fault == "both" {
            &["initialize", "resume_failed", "load_failed"][..]
        } else {
            &["initialize", "resume_failed"][..]
        };
        assert_eq!(&read_mock_counters(&tmp.sub("counts"))[n..], expected);
    }
    fs::write(tmp.sub("fault"), "-32601").unwrap();
    let n = read_mock_counters(&tmp.sub("counts")).len();
    turn(&mut c, &sid, 2).await;
    drop(c);
    host.shutdown().await;
    assert_eq!(
        &read_mock_counters(&tmp.sub("counts"))[n..],
        [
            "initialize",
            "resume_failed",
            "session_load",
            "session_prompt"
        ]
    );
}

#[tokio::test]
async fn sess_070_external_restore_only_and_direct_input() {
    use ContractErrorCategory::{
        CapabilityUnsupported, HarnessAuthRequired, HarnessQuotaExhausted, HarnessTosRestricted,
        InternalUnavailable,
    };
    for (fault, category, hint) in [
        ("both", CapabilityUnsupported, "请新建会话"),
        ("401", HarnessAuthRequired, "401"),
        ("403", HarnessTosRestricted, "403"),
        ("429", HarnessQuotaExhausted, "429"),
        ("timeout", InternalUnavailable, "重试原会话"),
        ("disconnect", InternalUnavailable, "重试原会话"),
    ] {
        let tmp = TempTestDir::new("external-restore");
        let ws = tmp.sub("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(tmp.sub("fault"), fault).unwrap();
        let host = start(&tmp, &[]);
        let mut c = Client::connect_local_owner(&host).await;
        for text in [None, Some("next".into())] {
            let err = c
                .send_command(CommandPayload::ExternalSessionPrompt(
                    ExternalSessionPromptParams {
                        workspace_path: ws.to_string_lossy().into_owned(),
                        harness_id: "mock".into(),
                        native_session_id: "native-external".into(),
                        title: None,
                        text,
                        attachment_blob_ids: vec![],
                        effort: None,
                        turn_options: BTreeMap::new(),
                    },
                ))
                .await
                .unwrap_err();
            assert_eq!(err.0, category);
            assert!(!err.1.contains("SYN_RECOVERY_PRIVATE"));
            assert!(err.1.contains(hint));
        }
        drop(c);
        host.shutdown().await;
        let mut attempt = vec!["initialize", "resume_failed"];
        if fault == "both" {
            attempt.push("load_failed");
        }
        assert_eq!(read_mock_counters(&tmp.sub("counts")), attempt.repeat(2));
    }
}

#[tokio::test]
async fn sess_070_unsupported_handshake_is_not_method_exhaustion() {
    for (flags, category, expected) in [
        (
            &["INIT_UNSUPPORTED"][..],
            ContractErrorCategory::ProtocolIncompatible,
            &["initialize"][..],
        ),
        (
            &[][..],
            ContractErrorCategory::CapabilityUnsupported,
            &["initialize", "session_resume"][..],
        ),
    ] {
        let tmp = TempTestDir::new("handshake");
        let sid = seed(&tmp).await;
        let host = start(&tmp, flags);
        let mut c = Client::connect_local_owner(&host).await;
        let CommandPayload::SessionPrompt(mut prompt) = input(&sid) else {
            unreachable!()
        };
        prompt.effort = Some("high".into());
        let err = c
            .send_command(CommandPayload::SessionPrompt(prompt))
            .await
            .unwrap_err();
        drop(c);
        host.shutdown().await;
        assert_eq!(err.0, category);
        assert_eq!(err.1, "提交提示词失败");
        assert_eq!(&read_mock_counters(&tmp.sub("counts"))[4..], expected);
    }
}

#[tokio::test]
async fn sess_068_idle_reclaim_uses_current_handshake() {
    for (flags, method) in [
        (&["NO_LOAD_SESSION"][..], Some("session_resume")),
        (&["NO_RESUME_SESSION"][..], Some("session_load")),
        (&["NO_RESUME_SESSION", "NO_LOAD_SESSION"][..], None),
    ] {
        let tmp = TempTestDir::new("idle-recovery");
        let host = start_with_idle(&tmp, flags, Some(Duration::from_millis(150)));
        let mut c = Client::connect_local_owner(&host).await;
        let sid = create(&tmp, &mut c).await;
        turn(&mut c, &sid, 0).await;
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let CommandResponse::HostStatus(status) = c
                    .send_command(CommandPayload::HostStatus(
                        auriga_protocol::EmptyCommandParams {},
                    ))
                    .await
                    .unwrap()
                else {
                    panic!("status")
                };
                if status.active_sessions == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
        let watermark = host
            .transcript_store()
            .unwrap()
            .recovery_snapshot(&sid)
            .unwrap()
            .watermark
            .unwrap();
        let cursor = auriga_protocol::StreamResumeCursor {
            generation: watermark.generation,
            last_event_seq: watermark.last_event_seq,
        };
        let mut second = Client::connect_local_owner(&host).await;
        assert!(
            second
                .subscribe_cursor("resume", &sid, Some(cursor))
                .await
                .is_none()
        );
        assert_eq!(
            read_mock_counters(&tmp.sub("counts")),
            ["initialize", "session_new", "session_prompt"]
        );
        let mut expected = vec!["initialize"];
        if let Some(method) = method {
            turn(&mut second, &sid, 1).await;
            expected.extend([method, "session_prompt"]);
        } else {
            let err = second.send_command(input(&sid)).await.unwrap_err();
            assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
            assert!(err.1.contains("请新建会话"));
        }
        drop((c, second));
        host.shutdown().await;
        assert_eq!(&read_mock_counters(&tmp.sub("counts"))[3..], expected);
    }
}

#[tokio::test]
async fn trns_031_healthy_and_mismatched_recovery_points() {
    for damage in [false, true] {
        let tmp = TempTestDir::new("paired-receipts");
        let root = seed(&tmp).await;
        let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
        {
            let db = rusqlite::Connection::open(paths.control_db).unwrap();
            let receipt:String=db.query_row("SELECT close_receipt FROM transcript_recovery WHERE session_id=?1 AND pending_action IS NULL",[&root],|r|r.get(0)).unwrap();
            assert!(!receipt.is_empty());
            if damage {
                assert_eq!(
                    db.execute(
                        "UPDATE transcript_recovery SET close_receipt='stale' WHERE session_id=?1",
                        [&root]
                    )
                    .unwrap(),
                    1
                );
            }
        }
        let host = start(&tmp, &[]);
        let snap = host
            .transcript_store()
            .unwrap()
            .recovery_snapshot(&root)
            .unwrap();
        assert_eq!(snap.watermark.unwrap().has_write_gap, damage);
        host.shutdown().await;
    }
}

#[tokio::test]
async fn trns_029_registration_blocked_does_not_block_live_turn() {
    let tmp = TempTestDir::new("registration-barrier");
    let host = start(&tmp, &[]);
    let mut client = Client::connect_local_owner(&host).await;
    let sid = create(&tmp, &mut client).await;
    let store = host.transcript_store().unwrap();
    store.set_block_writer_for_test(true);
    let result = tokio::time::timeout(Duration::from_secs(4), turn(&mut client, &sid, 0)).await;
    store.set_block_writer_for_test(false);
    result.expect("实时输出不得等待展示存储");
    drop(client);
    host.shutdown().await;
}
