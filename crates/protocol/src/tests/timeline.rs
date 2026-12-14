use super::*;

#[test]
fn prot_025_user_prompt_status_compat_and_roundtrip() {
    let cancelled_delta = TimelineDelta {
        display: None,
        item_key: "user_2".to_owned(),
        kind: TimelineItemKind::UserPrompt,
        turn_index: 1,
        is_complete: true,
        text_delta: Some("queued prompt".to_owned()),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: Some(UserPromptStatus::CancelledQueued),
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let delta_val = serde_json::to_value(&cancelled_delta).unwrap_or_default();
    assert_eq!(
        delta_val
            .get("promptStatus")
            .and_then(serde_json::Value::as_str),
        Some("cancelled_queued")
    );
    let frame = ServerFrame::StreamDelta {
        subscription_id: "sub-25".to_owned(),
        frame: CursorStreamFrame {
            stream_id: "sess-25".to_owned(),
            stamp: stamp1(),
            merge_mode: DeltaMergeMode::Replace,
            coalesced: false,
            delta: cancelled_delta.clone(),
        },
    };
    let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
    let mut cursor = std::io::Cursor::new(encoded_bytes);
    let decoded_frame: ServerFrame =
        crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded_frame, frame);

    let history_item = TimelineHistoryItem {
        display: None,
        details: None,
        stamp: stamp1(),
        turn_index: 1,
        item_key: "user_2".to_owned(),
        kind: TimelineItemKind::UserPrompt,
        merge_mode: DeltaMergeMode::Replace,
        is_complete: true,
        text: "queued prompt".to_owned(),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        compacted_at_ms: None,
        created_at_ms: None,
        payload_raw_bytes: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: Some(UserPromptStatus::CancelledQueued),
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
    };
    let hist_json = serde_json::to_string(&history_item).unwrap_or_default();
    assert!(hist_json.contains(r#""promptStatus":"cancelled_queued""#));
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(&hist_json).ok(),
        Some(history_item)
    );

    let legacy_hist_json = format!(
        r#"{{"stamp":{},"turnIndex":0,"itemKey":"user_1","kind":"user_prompt","mergeMode":"replace","isComplete":true,"text":"hello"}}"#,
        serde_json::to_string(&stamp1()).unwrap_or_default()
    );
    let legacy_hist: TimelineHistoryItem =
        serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_hist.prompt_status, None);
    assert!(
        serde_json::to_value(&legacy_hist)
            .unwrap_or_default()
            .get("promptStatus")
            .is_none()
    );

    let future_delta_json = r#"{"itemKey":"user_3","kind":"user_prompt","turnIndex":2,"isComplete":true,"textDelta":"hi","promptStatus":"future_prompt_status"}"#;
    let future_delta: TimelineDelta =
        serde_json::from_str(future_delta_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_delta.prompt_status, Some(UserPromptStatus::Unknown));
}

#[test]
#[allow(clippy::too_many_lines)]
fn prot_026_capabilities_superset_commands_and_effort_roundtrip_and_redaction() {
    let caps = HarnessCapabilities {
        driver_track: DriverTrackWire::Native,
        supports_effort: true,
        supported_efforts: vec!["low".to_owned(), "medium".to_owned(), "high".to_owned()],
        supports_steer: true,
        supports_fork: true,
        supports_revert: true,
        supports_review: true,
        supports_structured_diff: true,
        supports_usage_telemetry: true,
        models: vec!["gpt-5.4".to_owned()],
        default_model: Some("gpt-5.4".to_owned()),
        permission_modes: vec![HarnessPermissionModeWire {
            id: "workspace-write".to_owned(),
            label: "工作区写入".to_owned(),
            description: None,
            dangerous: false,
        }],
        default_permission_mode: Some("workspace-write".to_owned()),
        ..HarnessCapabilities::default()
    };
    let summary = SessionSummary {
        session_id: "sess-sup-1".to_owned(),
        workspace_path: "D:/repo".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("Superset".to_owned()),
        generation: g1(),
        is_running: false,
        pending_approvals: 0,
        queued_inputs: 0,
        archived: false,
        capabilities: caps.clone(),
        model: Some("gpt-5.4".to_owned()),
        permission_mode: Some("workspace-write".to_owned()),
        git_branch: Some("main".to_owned()),
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        idle_warning: None,
        session_options: BTreeMap::new(),
    };
    let created = SessionCreatedResult {
        session_id: "sess-sup-1".to_owned(),
        generation: g1(),
    };
    assert_eq!(
        serde_json::from_str::<SessionSummary>(
            &serde_json::to_string(&summary).unwrap_or_default()
        )
        .ok(),
        Some(summary)
    );
    assert_eq!(
        serde_json::from_str::<SessionCreatedResult>(
            &serde_json::to_string(&created).unwrap_or_default()
        )
        .ok(),
        Some(created)
    );

    let commands = vec![
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: "sess-sup-1".to_owned(),
            text: "analyze".to_owned(),
            attachment_blob_ids: vec![],
            effort: Some("high".to_owned()),
            turn_options: BTreeMap::new(),
        }),
        CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: "thr-1".to_owned(),
            title: None,
            text: Some("go".to_owned()),
            attachment_blob_ids: vec![],
            effort: Some("medium".to_owned()),
            turn_options: BTreeMap::new(),
        }),
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: "sess-sup-1".to_owned(),
            text: "secret-steer-text".to_owned(),
            attachment_blob_ids: vec!["blob-steer".to_owned()],
        }),
        CommandPayload::SessionFork(SessionForkParams {
            session_id: "sess-sup-1".to_owned(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }),
        CommandPayload::SessionRevert(SessionRevertParams {
            session_id: "sess-sup-1".to_owned(),
            before_turn_index: 1,
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: "sess-sup-1".to_owned(),
            target: ReviewTargetWire::UncommittedChanges,
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: "sess-sup-1".to_owned(),
            target: ReviewTargetWire::BaseBranch {
                branch: "main".to_owned(),
            },
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: "sess-sup-1".to_owned(),
            target: ReviewTargetWire::Commit {
                sha: "abcdef1".to_owned(),
                title: Some("feat: superset".to_owned()),
            },
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: "sess-sup-1".to_owned(),
            target: ReviewTargetWire::Custom {
                instructions: "secret-review-prompt".to_owned(),
            },
        }),
    ];
    for cmd in &commands {
        let encoded = crate::codec::encode_frame_bytes(&ClientFrame::Command {
            request_id: "req-24".to_owned(),
            command: cmd.clone(),
        })
        .unwrap_or_default();
        let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(encoded))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            decoded,
            ClientFrame::Command {
                request_id: "req-24".to_owned(),
                command: cmd.clone(),
            }
        );
    }

    // 脱敏 Debug：steer 正文与 custom 指令不得泄露到日志。
    let steer_dbg = format!("{:?}", commands[2]);
    assert!(!steer_dbg.contains("secret-steer-text"));
    assert!(steer_dbg.contains("[REDACTED]"));
    let custom_dbg = format!("{:?}", commands[8]);
    assert!(!custom_dbg.contains("secret-review-prompt"));
    assert!(custom_dbg.contains("[REDACTED]"));

    // Wire 形态约束与负向反序列化断言：SessionSteerParams 不得暴露 expectedTurnId，非法 ReviewTarget / beforeTurnIndex 必须拒绝。
    let steer_wire = serde_json::to_string(&commands[2]).unwrap_or_default();
    assert!(!steer_wire.contains("expectedTurnId"));
    assert!(serde_json::from_str::<ReviewTargetWire>(r#"{"type":"baseBranch"}"#).is_err());
    assert!(serde_json::from_str::<ReviewTargetWire>(r#"{"type":"bogus"}"#).is_err());
    assert!(
        serde_json::from_str::<SessionRevertParams>(r#"{"sessionId":"s1","beforeTurnIndex":-1}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<SessionRevertParams>(r#"{"sessionId":"s1"}"#).is_err());

    let responses = vec![
        CommandResponse::SessionSteer(SessionSteeredResult {
            session_id: "sess-sup-1".to_owned(),
            run_id: "run-2".to_owned(),
            turn_id: "turn-2".to_owned(),
        }),
        CommandResponse::SessionFork(SessionForkedResult {
            source_session_id: "sess-sup-1".to_owned(),
            forked_session_id: "sess-sup-2".to_owned(),
            generation: g1(),
        }),
        CommandResponse::SessionRevert(SessionRevertedResult {
            session_id: "sess-sup-1".to_owned(),
            generation: g1(),
            reverted_to_turn_index: 1,
            filesystem_unchanged: true,
        }),
        CommandResponse::SessionReview(SessionReviewStartedResult {
            session_id: "sess-sup-1".to_owned(),
            run_id: "rev-1".to_owned(),
            generation: g1(),
        }),
    ];
    for resp in responses {
        let frame = ServerFrame::CommandResult {
            request_id: "req-24-resp".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let raw = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(raw))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn prot_027_file_diff_and_turn_usage_roundtrip_and_redaction() {
    let diff_payload = FileDiffPayload {
        item_id: "item-9".to_owned(),
        files: vec![FileDiffEntry {
            path: "crates/contract/src/lib.rs".to_owned(),
            kind: FileDiffChangeKind::Update,
            move_path: Some("crates/contract/src/protocol.rs".to_owned()),
            byte_len: 20480,
            preview: "@@ -1,2 +1,3 @@\n+secret-code-line".to_owned(),
            truncated: true,
            diff_blob_id: Some("df-0123456789abcdef0123456789abcdef".to_owned()),
        }],
        total_raw_bytes: 20480,
    };
    let entry_dbg = format!("{:?}", diff_payload.files[0]);
    assert!(!entry_dbg.contains("secret-code-line"));
    assert!(!entry_dbg.contains("crates/contract/src/lib.rs"));
    assert!(!entry_dbg.contains("crates/contract/src/protocol.rs"));
    assert!(entry_dbg.contains("[REDACTED]"));

    let usage_payload = TurnUsagePayload {
        last: TokenUsageBreakdownWire {
            input_tokens: 1200,
            cached_input_tokens: 300,
            cache_write_input_tokens: 50,
            output_tokens: 450,
            reasoning_output_tokens: 100,
            total_tokens: 2100,
        },
        total: TokenUsageBreakdownWire {
            input_tokens: 4200,
            cached_input_tokens: 800,
            cache_write_input_tokens: 150,
            output_tokens: 1650,
            reasoning_output_tokens: 300,
            total_tokens: 7100,
        },
        model_context_window: Some(258_400),
    };

    let diff_delta = TimelineDelta {
        display: None,
        item_key: "t1:diff:item-9".to_owned(),
        kind: TimelineItemKind::FileDiff,
        turn_index: 1,
        is_complete: false,
        text_delta: None,
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: Some(diff_payload.clone()),
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let usage_delta = TimelineDelta {
        display: None,
        item_key: "t1:usage".to_owned(),
        kind: TimelineItemKind::TurnUsage,
        turn_index: 1,
        is_complete: true,
        text_delta: None,
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: Some(usage_payload),
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let history_item = TimelineHistoryItem {
        display: None,
        details: None,
        stamp: stamp1(),
        turn_index: 1,
        item_key: "t1:diff:item-9".to_owned(),
        kind: TimelineItemKind::FileDiff,
        merge_mode: DeltaMergeMode::Replace,
        is_complete: true,
        text: String::new(),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: Some(diff_payload),
        turn_usage: Some(usage_payload),
        compacted_at_ms: None,
        created_at_ms: None,
        payload_raw_bytes: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
    };
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(
            &serde_json::to_string(&diff_delta).unwrap_or_default()
        )
        .ok(),
        Some(diff_delta)
    );
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(
            &serde_json::to_string(&usage_delta).unwrap_or_default()
        )
        .ok(),
        Some(usage_delta)
    );
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(
            &serde_json::to_string(&history_item).unwrap_or_default()
        )
        .ok(),
        Some(history_item)
    );
}

#[test]
fn prot_028_omits_absent_diff_and_usage_fields() {
    let plain_delta = TimelineDelta {
        display: None,
        item_key: "k-plain".to_owned(),
        kind: TimelineItemKind::AssistantMessage,
        turn_index: 0,
        is_complete: true,
        text_delta: Some("ok".to_owned()),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let plain_json = serde_json::to_string(&plain_delta).unwrap_or_default();
    assert!(!plain_json.contains("fileDiff"));
    assert!(!plain_json.contains("turnUsage"));
    assert!(!plain_json.contains("createdAtMs"));

    let legacy_delta: TimelineDelta = serde_json::from_str(
        r#"{"itemKey":"k-legacy","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"ok"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_delta.created_at_ms, None);

    let ts_delta = TimelineDelta {
        display: None,
        created_at_ms: Some(1_733_740_920_000),
        ..plain_delta
    };
    let ts_json = serde_json::to_string(&ts_delta).unwrap_or_default();
    assert!(ts_json.contains(r#""createdAtMs":1733740920000"#));
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(&ts_json).ok(),
        Some(ts_delta)
    );

    let legacy_hist_json = format!(
        r#"{{"stamp":{},"turnIndex":0,"itemKey":"u1","kind":"user_prompt","mergeMode":"replace","isComplete":true,"text":"hi"}}"#,
        serde_json::to_string(&stamp1()).unwrap_or_default()
    );
    let legacy_history: TimelineHistoryItem =
        serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_history.created_at_ms, None);
    let ts_history = TimelineHistoryItem {
        display: None,
        details: None,
        created_at_ms: Some(1_733_740_920_000),
        ..legacy_history
    };
    let ts_hist_json = serde_json::to_string(&ts_history).unwrap_or_default();
    assert!(ts_hist_json.contains(r#""createdAtMs":1733740920000"#));
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(&ts_hist_json).ok(),
        Some(ts_history)
    );
}

#[test]
fn prot_028_forward_compat_unknown_and_legacy_defaults() {
    let future_track: DriverTrackWire =
        serde_json::from_str(r#""future_driver_track""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_track, DriverTrackWire::Unknown);

    let future_kind: FileDiffChangeKind =
        serde_json::from_str(r#""rename_only""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_kind, FileDiffChangeKind::Unknown);

    let future_item_kind: TimelineItemKind =
        serde_json::from_str(r#""future_timeline_kind""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_item_kind, TimelineItemKind::Unknown);

    // 省略 capabilities / effort 的旧版 JSON 样本应无损填充默认值。
    let legacy_prompt: SessionPromptParams =
        serde_json::from_str(r#"{"sessionId":"s1","text":"hi","attachmentBlobIds":[]}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_prompt.effort, None);

    let legacy_created: SessionCreatedResult = serde_json::from_str(&format!(
        r#"{{"sessionId":"s1","generation":"{}"}}"#,
        g1().encode_token()
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        serde_json::to_value(legacy_created)
            .unwrap()
            .as_object()
            .unwrap()
            .len(),
        2
    );

    let legacy_caps: HarnessCapabilities =
        serde_json::from_str("{}").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_caps.driver_track, DriverTrackWire::Unknown);
    assert!(!legacy_caps.supports_steer);
}

#[test]
fn external_session_preview_result_truncated_roundtrip_and_compat() {
    let legacy: ExternalSessionPreviewResult = serde_json::from_str(
        r#"{"nativeSessionId":"nat-legacy","items":[{"kind":"assistant_message","text":"ok","isComplete":true}]}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!legacy.truncated);

    let truncated_res = ExternalSessionPreviewResult {
        native_session_id: "nat-trunc".to_owned(),
        items: vec![ExternalPreviewItem {
            kind: TimelineItemKind::UserPrompt,
            text: "short".to_owned(),
            is_complete: true,
            subagent_session_id: None,
        }],
        truncated: true,
    };
    let json_val = serde_json::to_value(&truncated_res).unwrap_or_default();
    assert_eq!(json_val["truncated"], true);

    let frame = ServerFrame::CommandResult {
        request_id: "req-preview-trunc".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::ExternalSessionPreview(truncated_res),
        },
    };
    let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_else(|e| panic!("{e}"));
    let mut cursor = std::io::Cursor::new(encoded);
    let decoded: ServerFrame =
        crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded, frame);
}
