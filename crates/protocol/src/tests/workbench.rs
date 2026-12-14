use super::*;

#[test]
#[allow(clippy::too_many_lines)]
fn prot_030_031_032_workbench_c01_contracts_compat_and_redaction() {
    let caps = HarnessCapabilities {
        driver_track: DriverTrackWire::Native,
        supports_effort: true,
        supported_efforts: vec!["low".to_owned(), "high".to_owned()],
        supports_steer: true,
        supports_fork: true,
        supports_revert: true,
        supports_review: true,
        supports_structured_diff: true,
        supports_usage_telemetry: true,
        models: vec!["gpt-5.4".to_owned(), "o4-mini".to_owned()],
        default_model: Some("gpt-5.4".to_owned()),
        permission_modes: vec![
            HarnessPermissionModeWire {
                id: "workspace-write".to_owned(),
                label: "工作区编辑".to_owned(),
                description: Some("受控修改工作区文件".to_owned()),
                dangerous: false,
            },
            HarnessPermissionModeWire {
                id: "danger-full-access".to_owned(),
                label: "完全访问".to_owned(),
                description: Some("免确认执行".to_owned()),
                dangerous: true,
            },
        ],
        default_permission_mode: Some("workspace-write".to_owned()),
        ..HarnessCapabilities::default()
    };

    let summary_full = SessionSummary {
        session_id: "sess-c01".to_owned(),
        workspace_path: "/secret/workspace/path_SENTINEL".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("敏感会话标题_SENTINEL".to_owned()),
        generation: g1(),
        is_running: false,
        pending_approvals: 0,
        queued_inputs: 0,
        archived: false,
        capabilities: caps.clone(),
        model: Some("gpt-5.4".to_owned()),
        permission_mode: Some("danger-full-access".to_owned()),
        git_branch: Some("feat/c01".to_owned()),
        is_worktree: true,
        worktree_path: Some("/secret/worktree/dir_SENTINEL".to_owned()),
        worktree_cleaned: false,
        idle_warning: None,
        session_options: BTreeMap::new(),
    };

    // 脱敏 Debug 校验：绝不泄露物理工作区路径、worktree 路径与标题原文。
    let rename_with_title = SessionRenameParams {
        session_id: "sess-c01".to_owned(),
        title: Some("敏感会话标题_SENTINEL".to_owned()),
    };
    let rename_dbg = format!("{rename_with_title:?}");
    assert!(!rename_dbg.contains("敏感会话标题_SENTINEL"));
    assert!(rename_dbg.contains("[REDACTED]"));

    let create_full = SessionCreateParams {
        workspace_path: "/secret/workspace/path_SENTINEL".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("敏感会话标题_SENTINEL".to_owned()),
        model: Some("gpt-5.4".to_owned()),
        permission_mode: Some("workspace-write".to_owned()),
        use_worktree: Some(true),
        base_branch: Some("main".to_owned()),
        new_branch: Some("feat/wt-1".to_owned()),
        session_options: BTreeMap::new(),
    };
    let create_dbg = format!("{create_full:?}");
    assert!(!create_dbg.contains("path_SENTINEL"));
    assert!(!create_dbg.contains("敏感会话标题_SENTINEL"));
    assert!(create_dbg.contains("[REDACTED]"));

    let summary_dbg = format!("{summary_full:?}");
    assert!(!summary_dbg.contains("path_SENTINEL"));
    assert!(!summary_dbg.contains("敏感会话标题_SENTINEL"));
    assert!(!summary_dbg.contains("dir_SENTINEL"));
    assert!(summary_dbg.contains("[REDACTED]"));

    // session_rename(title: None) 显式保留 "title": null 以表达清空恢复默认。
    let rename_clear = SessionRenameParams {
        session_id: "sess-c01".to_owned(),
        title: None,
    };
    let rename_clear_json = serde_json::to_value(&rename_clear).unwrap_or_default();
    assert_eq!(
        rename_clear_json.get("title"),
        Some(&serde_json::Value::Null)
    );

    let commands = vec![
        CommandPayload::SessionCreate(create_full),
        CommandPayload::SessionRename(rename_with_title),
        CommandPayload::SessionRename(rename_clear),
        CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
            session_id: "sess-c01".to_owned(),
            model: Some("o4-mini".to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            session_options: BTreeMap::new(),
        }),
        CommandPayload::SessionFork(SessionForkParams {
            session_id: "sess-c01".to_owned(),
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/fork-wt".to_owned()),
        }),
        CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: "sess-c01".to_owned(),
            archived: true,
            cleanup_worktree: true,
        }),
        CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: "sess-c01".to_owned(),
            cleanup_worktree: true,
        }),
        CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
            harness_id: "codex".to_owned(),
            enabled: true,
            custom_program: None,
            default_permission_mode: Some("read-only".to_owned()),
            display_name: None,
            custom_args: None,
            source: None,
        }),
        CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
            request_id: "preq_01".to_owned(),
            approve: true,
            granted_role: Some(RemotePeerRole::Notifier),
        }),
    ];
    for cmd in &commands {
        let frame = ClientFrame::Command {
            request_id: "req-c01".to_owned(),
            command: cmd.clone(),
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    let responses = vec![
        CommandResponse::SessionRename(SessionMutationAck {
            session_id: summary_full.session_id.clone(),
        }),
        CommandResponse::SessionConfigUpdate(SessionMutationAck {
            session_id: summary_full.session_id.clone(),
        }),
        CommandResponse::HarnessConfigList(HarnessConfigListResult {
            harnesses: Vec::new(),
            available_catalog: Vec::new(),
        }),
    ];
    for resp in responses {
        let frame = ServerFrame::CommandResult {
            request_id: "req-c01-resp".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    // 旧版 JSON 缺省与多余历史字段忽略向后兼容验证。
    let legacy_list: HarnessConfigListResult = serde_json::from_str(
        r#"{"harnesses":[],"globalMaxConcurrentProcesses":8,"activeRootProcesses":0}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(legacy_list.harnesses.is_empty());

    let omitted_max_upd: HarnessConfigUpdateParams =
        serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(omitted_max_upd.custom_program, None);
    assert_eq!(omitted_max_upd.default_permission_mode, None);

    let legacy_archive: SessionArchiveParams =
        serde_json::from_str(r#"{"sessionId":"s1","archived":true}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert!(!legacy_archive.cleanup_worktree);

    let legacy_del: SessionDeleteHardParams =
        serde_json::from_str(r#"{"sessionId":"s1"}"#).unwrap_or_else(|e| panic!("{e}"));
    assert!(!legacy_del.cleanup_worktree);

    let legacy_decide: PairingRequestDecideParams =
        serde_json::from_str(r#"{"requestId":"preq_1","approve":true}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_decide.granted_role, None);

    let unknown_role_decide: PairingRequestDecideParams = serde_json::from_str(
        r#"{"requestId":"preq_1","approve":true,"grantedRole":"future_peer_role"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        unknown_role_decide.granted_role,
        Some(RemotePeerRole::Unknown)
    );

    let legacy_summary: SessionSummary = serde_json::from_str(
        r#"{"sessionId":"s-old","workspacePath":"/w","harnessId":"codex","title":null,"generation":"tg1_00000000000000a1_0000000000000001","isRunning":false,"pendingApprovals":0}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!legacy_summary.is_worktree);
    assert!(!legacy_summary.worktree_cleaned);
    assert_eq!(legacy_summary.worktree_path, None);
    assert_eq!(legacy_summary.model, None);
    assert_eq!(legacy_summary.permission_mode, None);
    assert_eq!(legacy_summary.git_branch, None);
    assert!(legacy_summary.capabilities.models.is_empty());
    assert!(legacy_summary.capabilities.permission_modes.is_empty());
}

#[test]
#[allow(clippy::too_many_lines)]
fn prot_033_034_035_workbench_c02_contracts_compat_and_redaction() {
    assert_eq!(WORKSPACE_READ_FILE_MAX_BYTES, 512 * 1024);
    assert_eq!(WORKSPACE_READ_FILE_INLINE_MAX_BYTES, 128 * 1024);
    const {
        assert!(WORKSPACE_READ_FILE_INLINE_MAX_BYTES < MAX_CONTROL_FRAME_BYTES);
    }

    // 1. PlanChecklist 编解码、旧版兼容、Unknown 兜底与脱敏 Debug
    let checklist = PlanChecklistPayload {
        title: Some("计划标题_SENTINEL".to_owned()),
        items: vec![
            PlanChecklistItem {
                id: "step-1".to_owned(),
                text: "步骤秘文_SENTINEL_1".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            },
            PlanChecklistItem {
                id: "step-2".to_owned(),
                text: "步骤秘文_SENTINEL_2".to_owned(),
                status: PlanChecklistItemStatus::InProgress,
            },
            PlanChecklistItem {
                id: "step-3".to_owned(),
                text: "步骤秘文_SENTINEL_3".to_owned(),
                status: PlanChecklistItemStatus::Pending,
            },
        ],
    };
    let checklist_delta = TimelineDelta {
        display: None,
        item_key: "plan:t1".to_owned(),
        kind: TimelineItemKind::PlanChecklist,
        turn_index: 1,
        is_complete: false,
        text_delta: None,
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: Some(checklist.clone()),
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let checklist_history = TimelineHistoryItem {
        display: None,
        details: None,
        stamp: stamp1(),
        turn_index: 1,
        item_key: "plan:t1".to_owned(),
        kind: TimelineItemKind::PlanChecklist,
        merge_mode: DeltaMergeMode::Replace,
        is_complete: true,
        text: String::new(),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        compacted_at_ms: None,
        created_at_ms: None,
        payload_raw_bytes: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: Some(checklist.clone()),
        elicitation_card: None,
        diagnostic_notice: None,
    };
    let checklist_dbg = format!("{checklist_delta:?} {checklist_history:?}");
    assert!(!checklist_dbg.contains("计划标题_SENTINEL"));
    assert!(!checklist_dbg.contains("步骤秘文_SENTINEL"));
    assert!(checklist_dbg.contains("[REDACTED]"));

    let checklist_frame = ServerFrame::StreamDelta {
        subscription_id: "sub-c02".to_owned(),
        frame: CursorStreamFrame {
            stream_id: "sess-c02".to_owned(),
            stamp: stamp1(),
            merge_mode: DeltaMergeMode::Replace,
            coalesced: false,
            delta: checklist_delta.clone(),
        },
    };
    let raw_plan = crate::codec::encode_frame_bytes(&checklist_frame).unwrap_or_default();
    let decoded_plan: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(raw_plan))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded_plan, checklist_frame);
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(
            &serde_json::to_string(&checklist_history).unwrap_or_default()
        )
        .ok(),
        Some(checklist_history)
    );
    let future_step_status: PlanChecklistItemStatus =
        serde_json::from_str(r#""future_step_status""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_step_status, PlanChecklistItemStatus::Unknown);

    // 2. ElicitationCard 与 elicitation_respond 编解码、闭合枚举失败关闭及脱敏
    let pending_card = ElicitationCardPayload {
        elicitation_id: "el-1".to_owned(),
        mode: ElicitationMode::Form,
        status: ElicitationCardStatus::Pending,
        questions: vec![ElicitationQuestionWire {
            id: "q-1".to_owned(),
            short_stem: Some("stem_SENTINEL".to_owned()),
            prompt: "prompt_SENTINEL".to_owned(),
            multi_select: true,
            options: vec![ElicitationOptionWire {
                id: "opt-1".to_owned(),
                label: "label_SENTINEL".to_owned(),
                description: Some("desc_SENTINEL".to_owned()),
                recommended: true,
            }],
        }],
        allow_custom_input: true,
        subagent_session_id: Some("sub-c02".to_owned()),
        submitted_answer: None,
        url_auth: None,
    };
    let submitted_card = ElicitationCardPayload {
        status: ElicitationCardStatus::Submitted,
        submitted_answer: Some(ElicitationAnswerSnapshot {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "q-1".to_owned(),
                selected_option_ids: vec!["opt-1".to_owned()],
            }],
            custom_note: Some("note_SENTINEL".to_owned()),
        }),
        ..pending_card.clone()
    };
    let card_delta = TimelineDelta {
        display: None,
        item_key: "elicit:el-1".to_owned(),
        kind: TimelineItemKind::ElicitationCard,
        turn_index: 2,
        is_complete: true,
        text_delta: None,
        subagent_session_id: Some("sub-c02".to_owned()),
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: Some(submitted_card.clone()),
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let card_history = TimelineHistoryItem {
        display: None,
        details: None,
        stamp: stamp1(),
        turn_index: 2,
        item_key: "elicit:el-1".to_owned(),
        kind: TimelineItemKind::ElicitationCard,
        merge_mode: DeltaMergeMode::Replace,
        is_complete: true,
        text: String::new(),
        subagent_session_id: Some("sub-c02".to_owned()),
        delegation: None,
        approval_card: None,
        compacted_at_ms: None,
        created_at_ms: None,
        payload_raw_bytes: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: Some(submitted_card),
        diagnostic_notice: None,
    };
    let card_dbg = format!("{pending_card:?} {card_delta:?} {card_history:?}");
    for sentinel in [
        "stem_SENTINEL",
        "prompt_SENTINEL",
        "label_SENTINEL",
        "desc_SENTINEL",
        "note_SENTINEL",
    ] {
        assert!(!card_dbg.contains(sentinel));
    }
    assert!(card_dbg.contains("[REDACTED]"));

    assert_eq!(
        serde_json::from_str::<TimelineDelta>(
            &serde_json::to_string(&card_delta).unwrap_or_default()
        )
        .ok(),
        Some(card_delta)
    );
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(
            &serde_json::to_string(&card_history).unwrap_or_default()
        )
        .ok(),
        Some(card_history)
    );
    let future_card_status: ElicitationCardStatus =
        serde_json::from_str(r#""future_card_status""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_card_status, ElicitationCardStatus::Unknown);
    // 闭合裁决枚举未知变体必须失败关闭。
    assert!(
        serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"future_decision"}"#).is_err()
    );

    // 旧版时间线样本省略 planChecklist / elicitationCard 时必须兼容解码为 None。
    let legacy_delta: TimelineDelta = serde_json::from_str(
        r#"{"itemKey":"a-1","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"ok"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_delta.plan_checklist, None);
    assert_eq!(legacy_delta.elicitation_card, None);
    let legacy_hist_json = format!(
        r#"{{"stamp":{},"turnIndex":0,"itemKey":"a-1","kind":"assistant_message","mergeMode":"replace","isComplete":true,"text":"ok"}}"#,
        serde_json::to_string(&stamp1()).unwrap_or_default()
    );
    let legacy_hist: TimelineHistoryItem =
        serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_hist.plan_checklist, None);
    assert_eq!(legacy_hist.elicitation_card, None);

    // 3. 三条新增指令与响应往返及脱敏 Debug 校验
    let cmd_submit = ElicitationRespondParams {
        session_id: "sess-c02".to_owned(),
        elicitation_id: "el-1".to_owned(),
        decision: ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "q-1".to_owned(),
                selected_option_ids: vec!["opt-1".to_owned()],
            }],
            custom_note: Some("note_SENTINEL".to_owned()),
        },
    };
    let cmd_submit_dbg = format!("{cmd_submit:?}");
    assert!(!cmd_submit_dbg.contains("note_SENTINEL"));
    assert!(cmd_submit_dbg.contains("[REDACTED]"));

    let cmd_files = WorkspaceFilesListParams {
        session_id: "sess-c02".to_owned(),
        changed_only: true,
        path_prefix: Some("secret_prefix_SENTINEL".to_owned()),
    };
    let cmd_files_dbg = format!("{cmd_files:?}");
    assert!(!cmd_files_dbg.contains("secret_prefix_SENTINEL"));
    assert!(cmd_files_dbg.contains("[REDACTED]"));

    let cmd_read = WorkspaceReadFileParams {
        session_id: "sess-c02".to_owned(),
        path: "secret_path_SENTINEL.rs".to_owned(),
        include_base: true,
    };
    let cmd_read_dbg = format!("{cmd_read:?}");
    assert!(!cmd_read_dbg.contains("secret_path_SENTINEL"));
    assert!(cmd_read_dbg.contains("[REDACTED]"));

    for cmd in [
        CommandPayload::ElicitationRespond(cmd_submit),
        CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: "sess-c02".to_owned(),
            elicitation_id: "el-2".to_owned(),
            decision: ElicitationDecisionInput::Cancelled,
        }),
        CommandPayload::WorkspaceFilesList(cmd_files),
        CommandPayload::WorkspaceReadFile(cmd_read),
    ] {
        let frame = ClientFrame::Command {
            request_id: "req-c02".to_owned(),
            command: cmd,
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    let files_res = WorkspaceFilesListResult {
        changes_available: Some(true),
        session_id: "sess-c02".to_owned(),
        files: vec![WorkspaceFileEntryWire {
            path: "secret_path_SENTINEL.rs".to_owned(),
            change_kind: Some(WorkspaceFileChangeKind::Modified),
            additions: Some(12),
            deletions: Some(3),
        }],
        truncated: true,
        total_count: Some(256),
    };
    let files_res_dbg = format!("{files_res:?}");
    assert!(!files_res_dbg.contains("secret_path_SENTINEL"));
    assert!(files_res_dbg.contains("files_len: 1"));

    let read_inline_res = WorkspaceReadFileResult {
        session_id: "sess-c02".to_owned(),
        path: "secret_path_SENTINEL.rs".to_owned(),
        content: Some("secret_content_SENTINEL".to_owned()),
        base_content: Some("secret_base_SENTINEL".to_owned()),
        content_blob_id: None,
        base_content_blob_id: None,
        is_binary: false,
        exceeds_size_limit: false,
        byte_len: 23,
        base_byte_len: Some(20),
    };
    let read_blob_res = WorkspaceReadFileResult {
        session_id: "sess-c02".to_owned(),
        path: "secret_large_SENTINEL.rs".to_owned(),
        content: None,
        base_content: None,
        content_blob_id: Some("ws-blob-cur-01".to_owned()),
        base_content_blob_id: Some("ws-blob-base-01".to_owned()),
        is_binary: false,
        exceeds_size_limit: false,
        byte_len: 200 * 1024,
        base_byte_len: Some(190 * 1024),
    };
    let read_dbg = format!("{read_inline_res:?} {read_blob_res:?}");
    for sentinel in [
        "secret_path_SENTINEL",
        "secret_large_SENTINEL",
        "secret_content_SENTINEL",
        "secret_base_SENTINEL",
    ] {
        assert!(!read_dbg.contains(sentinel));
    }
    assert!(read_dbg.contains("[REDACTED]"));

    for resp in [
        CommandResponse::ElicitationRespond(ElicitationRespondedResult {
            session_id: "sess-c02".to_owned(),
            elicitation_id: "el-1".to_owned(),
            status: ElicitationCardStatus::Submitted,
        }),
        CommandResponse::WorkspaceFilesList(files_res),
        CommandResponse::WorkspaceReadFile(read_inline_res),
        CommandResponse::WorkspaceReadFile(read_blob_res),
    ] {
        let frame = ServerFrame::CommandResult {
            request_id: "req-c02-resp".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    let future_change: WorkspaceFileChangeKind =
        serde_json::from_str(r#""future_change_kind""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_change, WorkspaceFileChangeKind::Unknown);

    // host_list_directories 请求/响应往返序列化与 Debug 全路径脱敏验证
    let dir_req_empty: CommandPayload =
        serde_json::from_str(r#"{"action":"host_list_directories","payload":{}}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        dir_req_empty,
        CommandPayload::HostListDirectories(HostListDirectoriesParams { path: None })
    );
    let dir_req_tilde = HostListDirectoriesParams {
        path: Some("~/secret_workspace_SENTINEL".to_owned()),
    };
    let dir_req_dbg = format!("{dir_req_tilde:?}");
    assert!(!dir_req_dbg.contains("secret_workspace_SENTINEL"));
    assert!(dir_req_dbg.contains("[REDACTED]"));

    let dir_res = HostListDirectoriesResult {
        current_path: "/home/secret_user_SENTINEL/projects".to_owned(),
        parent_path: Some("/home/secret_user_SENTINEL".to_owned()),
        home_path: Some("/home/secret_user_SENTINEL".to_owned()),
        roots: vec!["/".to_owned()],
        entries: vec![HostDirectoryEntryWire {
            name: "secret_repo_SENTINEL".to_owned(),
            path: "/home/secret_user_SENTINEL/projects/secret_repo_SENTINEL".to_owned(),
            is_git_repo: true,
        }],
        truncated: false,
    };
    let dir_res_debug = format!("{dir_res:?}");
    assert!(!dir_res_debug.contains("secret_user_SENTINEL"));
    assert!(!dir_res_debug.contains("secret_repo_SENTINEL"));
    assert!(dir_res_debug.contains("entries_len: 1"));

    let req_frame = ClientFrame::Command {
        request_id: "req-host-dirs".to_owned(),
        command: CommandPayload::HostListDirectories(dir_req_tilde),
    };
    let req_bytes = crate::codec::encode_frame_bytes(&req_frame).unwrap_or_default();
    let req_dec: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(req_bytes))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(req_dec, req_frame);

    let resp_frame = ServerFrame::CommandResult {
        request_id: "req-host-dirs".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::HostListDirectories(dir_res),
        },
    };
    let resp_bytes = crate::codec::encode_frame_bytes(&resp_frame).unwrap_or_default();
    let resp_dec: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(resp_bytes))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(resp_dec, resp_frame);

    // host_create_directory 请求/响应往返序列化与 Debug 全路径脱敏验证
    let create_req_json = r#"{"action":"host_create_directory","payload":{"parentPath":"~/secret_parent_SENTINEL","name":"secret_dir_SENTINEL"}}"#;
    let create_cmd: CommandPayload =
        serde_json::from_str(create_req_json).unwrap_or_else(|e| panic!("{e}"));
    let create_params = HostCreateDirectoryParams {
        parent_path: "~/secret_parent_SENTINEL".to_owned(),
        name: "secret_dir_SENTINEL".to_owned(),
    };
    assert_eq!(
        create_cmd,
        CommandPayload::HostCreateDirectory(create_params.clone())
    );
    let create_params_dbg = format!("{create_params:?}");
    assert!(!create_params_dbg.contains("secret_parent_SENTINEL"));
    assert!(!create_params_dbg.contains("secret_dir_SENTINEL"));
    assert!(create_params_dbg.contains("[REDACTED]"));

    let create_res = HostCreateDirectoryResult {
        path: "/home/secret_parent_SENTINEL/secret_dir_SENTINEL".to_owned(),
        name: "secret_dir_SENTINEL".to_owned(),
        parent_path: "/home/secret_parent_SENTINEL".to_owned(),
    };
    let create_res_dbg = format!("{create_res:?}");
    assert!(!create_res_dbg.contains("secret_parent_SENTINEL"));
    assert!(!create_res_dbg.contains("secret_dir_SENTINEL"));
    assert!(create_res_dbg.contains("has_path: true"));
    assert!(create_res_dbg.contains("has_name: true"));
    assert!(create_res_dbg.contains("has_parent_path: true"));

    let create_req_frame = ClientFrame::Command {
        request_id: "req-host-create-dir".to_owned(),
        command: CommandPayload::HostCreateDirectory(create_params),
    };
    let create_req_bytes = crate::codec::encode_frame_bytes(&create_req_frame).unwrap_or_default();
    let create_req_dec: ClientFrame =
        crate::codec::read_frame(&mut std::io::Cursor::new(create_req_bytes))
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(create_req_dec, create_req_frame);

    let create_resp_frame = ServerFrame::CommandResult {
        request_id: "req-host-create-dir".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::HostCreateDirectory(create_res),
        },
    };
    let create_resp_bytes =
        crate::codec::encode_frame_bytes(&create_resp_frame).unwrap_or_default();
    let create_resp_dec: ServerFrame =
        crate::codec::read_frame(&mut std::io::Cursor::new(create_resp_bytes))
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(create_resp_dec, create_resp_frame);
}

#[test]
fn wgit_changes_available_contract() {
    #[derive(serde::Deserialize)]
    struct Legacy {
        truncated: bool,
    }
    let mut sample = serde_json::json!({"sessionId":"session","files":[],"truncated":false});
    for value in [None, Some(true), Some(false)] {
        if let Some(b) = value {
            sample["changesAvailable"] = b.into();
        }
        let parsed: WorkspaceFilesListResult = serde_json::from_value(sample.clone()).unwrap();
        assert_eq!(parsed.changes_available, value);
        assert_eq!(serde_json::to_value(parsed).unwrap(), sample);
        assert!(
            !serde_json::from_value::<Legacy>(sample.clone())
                .unwrap()
                .truncated
        );
    }
    let nullable: crate::SessionCreateParams = serde_json::from_value(serde_json::json!({
        "workspacePath":"example","harnessId":"example","useWorktree":null
    }))
    .unwrap();
    assert_eq!(nullable.use_worktree, None);
    sample["changesAvailable"] = 0.into();
    assert!(serde_json::from_value::<WorkspaceFilesListResult>(sample.clone()).is_err());
    sample["changesAvailable"] = serde_json::Value::Null;
    assert!(serde_json::from_value::<WorkspaceFilesListResult>(sample.clone()).is_err());
    sample["changesAvailable"] = "false".into();
    assert!(serde_json::from_value::<WorkspaceFilesListResult>(sample).is_err());
}
