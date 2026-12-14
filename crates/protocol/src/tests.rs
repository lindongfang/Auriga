use std::path::PathBuf;
use std::{collections::BTreeMap, num::NonZeroU64};

use super::*;

fn g1() -> TimelineGeneration {
    TimelineGeneration::new(0xA1, 1)
}

fn stamp1() -> TimelineEventStamp {
    let Ok(s) = TimelineEventStamp::try_new_anchor(g1(), NonZeroU64::MIN) else {
        unreachable!();
    };
    s
}

#[test]
fn version_hello_and_blob_constants_enforce_protocol_gate() {
    assert!(!product_version().is_empty());
    assert_eq!(BLOB_URI_SCHEME, "auriga-blob");
    assert!(BLOB_HTTP_PREFIX.starts_with('/'));
    assert_eq!(MAX_SAFE_TIMELINE_SEQ, 9_007_199_254_740_991);
    assert_eq!(MAX_CONTROL_FRAME_BYTES, 262_144);

    let welcome = WelcomeFrame {
        node_id: "node_test_01".to_owned(),
        protocol_version: PROTOCOL_VERSION,
        product_version: product_version().to_owned(),
        granted_scope: AccessScope::LocalOwner,
        accepted_features: Vec::new(),
    };
    let welcome_json = serde_json::to_value(&welcome).unwrap_or_default();
    assert_eq!(welcome_json["nodeId"], "node_test_01");
    assert_eq!(welcome_json["grantedScope"], "local_owner");

    let valid_hello = HelloFrame::current(ClientKind::LocalWorkbench);
    assert_eq!(valid_hello.validate_version(), Ok(()));

    let mismatch_hello = HelloFrame {
        protocol_version: PROTOCOL_VERSION + 1,
        product_version: "0.2.0".to_owned(),
        client_kind: ClientKind::RemoteSessionClient,
        features: Vec::new(),
    };
    assert_eq!(
        mismatch_hello.validate_version(),
        Err(ContractErrorCategory::ProtocolIncompatible)
    );
}

#[test]
fn remote_roles_expect_only_known_remote_client_kinds() {
    for role in [RemotePeerRole::Client, RemotePeerRole::Notifier] {
        assert!(
            role.expected_client_kind()
                .is_some_and(ClientKind::is_known_remote)
        );
    }
    assert_eq!(RemotePeerRole::Unknown.expected_client_kind(), None);

    assert!(ClientKind::LocalWorkbench.is_local_only());
    assert!(ClientKind::LocalAdminCli.is_local_only());
    assert!(!ClientKind::Unknown.is_local_only());
    assert!(!ClientKind::Unknown.is_known_remote());
    assert!(!AccessScope::Unknown.is_known());
    assert_eq!(
        RemotePeerRole::Notifier.expected_client_kind(),
        Some(ClientKind::RemoteNotifierRelay)
    );
}

#[test]
fn client_and_server_frames_roundtrip_with_snake_case_discriminators_and_camel_case_fields() {
    let client_frames = vec![
        ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        },
        ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-1".to_owned(),
                compact_jws: "jws-token".to_owned(),
            }),
        },
        ClientFrame::Command {
            request_id: "req-1".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        },
        ClientFrame::Command {
            request_id: "req-2".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: "sess-1".to_owned(),
                text: "hello".to_owned(),
                attachment_blob_ids: vec!["blob-1".to_owned()],
                effort: None,
                turn_options: BTreeMap::new(),
            }),
        },
        ClientFrame::Subscribe {
            subscription_id: "sub-w".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        },
        ClientFrame::Subscribe {
            subscription_id: "sub-s".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: "sess-1".to_owned(),
                resume_cursor: Some(StreamResumeCursor {
                    generation: g1(),
                    last_event_seq: 1,
                }),
            },
        },
        ClientFrame::Unsubscribe {
            subscription_id: "sub-s".to_owned(),
        },
    ];

    for frame in &client_frames {
        let Ok(val) = serde_json::to_value(frame) else {
            unreachable!("ClientFrame 必须可序列化");
        };
        assert!(val["type"].is_string());
        let Ok(json_str) = serde_json::to_string(frame) else {
            unreachable!();
        };
        let decoded: Result<ClientFrame, _> = serde_json::from_str(&json_str);
        assert_eq!(decoded.ok().as_ref(), Some(frame));
    }

    // 验证命令线格式 camelCase 属性与无客户端 durability/controlEpoch 字段。
    let cmd_json = serde_json::to_value(&client_frames[3]).unwrap_or_default();
    assert_eq!(cmd_json["type"], "command");
    assert_eq!(cmd_json["requestId"], "req-2");
    assert_eq!(cmd_json["command"]["action"], "session_prompt");
    assert_eq!(cmd_json["command"]["payload"]["sessionId"], "sess-1");
    assert!(cmd_json["command"]["payload"]["attachmentBlobIds"].is_array());
    assert!(cmd_json.get("durability").is_none());
    assert!(cmd_json.get("controlEpoch").is_none());
}

#[test]
fn server_frames_roundtrip() {
    let host_snap = HostStatusSnapshot {
        node_id: "node-1".to_owned(),
        protocol_version: PROTOCOL_VERSION,
        product_version: PRODUCT_VERSION.to_owned(),
        active_sessions: 2,
        remote_gateway_enabled: false,
        identity_fingerprint: None,
        key_protection: KeyProtectionLevel::Unknown,
        trust_tampered_count: 0,
        remote_listen_addr: None,
        remote_tls_spki_fingerprint: None,
        effective_log_level: HostLogLevel::Info,
        log_level_elevated: false,
    };
    let server_frames = vec![
        ServerFrame::Welcome {
            welcome: WelcomeFrame {
                node_id: "node-1".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                product_version: PRODUCT_VERSION.to_owned(),
                granted_scope: AccessScope::LocalOwner,
                accepted_features: vec![],
            },
        },
        ServerFrame::CommandResult {
            request_id: "req-1".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HostStatus(host_snap),
            },
        },
        ServerFrame::CommandResult {
            request_id: "req-err".to_owned(),
            outcome: CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                message: "bad request".to_owned(),
            },
        },
        ServerFrame::StreamDelta {
            subscription_id: "sub-s".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-1".to_owned(),
                stamp: stamp1(),
                merge_mode: DeltaMergeMode::Append,
                coalesced: false,
                delta: TimelineDelta {
                    display: None,
                    item_key: "msg-1".to_owned(),
                    kind: TimelineItemKind::AssistantMessage,
                    turn_index: 0,
                    is_complete: false,
                    text_delta: Some("hi".to_owned()),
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
                },
            },
        },
        ServerFrame::StreamReset {
            subscription_id: "sub-s".to_owned(),
            generation: g1(),
        },
        ServerFrame::StreamLagged {
            subscription_id: "sub-s".to_owned(),
            notice: StreamLaggedNotice {
                generation: g1(),
                watermark_event_seq: 9,
            },
        },
        ServerFrame::SubscriptionRejected {
            subscription_id: "sub-rej".to_owned(),
            category: ContractErrorCategory::Unauthorized,
            message: "subscription unauthorized".to_owned(),
        },
        ServerFrame::SubscriptionClosed {
            subscription_id: "sub-s".to_owned(),
            reason: SubscriptionCloseReason::StreamEnded,
        },
        ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown,
        },
    ];

    for frame in &server_frames {
        let Ok(val) = serde_json::to_value(frame) else {
            unreachable!("ServerFrame 必须可序列化");
        };
        assert!(val["type"].is_string());
        let Ok(json_str) = serde_json::to_string(frame) else {
            unreachable!();
        };
        let decoded: Result<ServerFrame, _> = serde_json::from_str(&json_str);
        assert_eq!(decoded.ok().as_ref(), Some(frame));
    }
}

#[test]
fn server_watch_update_frames_roundtrip() {
    let host_snap = HostStatusSnapshot {
        node_id: "node-1".to_owned(),
        protocol_version: PROTOCOL_VERSION,
        product_version: PRODUCT_VERSION.to_owned(),
        active_sessions: 2,
        remote_gateway_enabled: false,
        identity_fingerprint: None,
        key_protection: KeyProtectionLevel::Unknown,
        trust_tampered_count: 0,
        remote_listen_addr: None,
        remote_tls_spki_fingerprint: None,
        effective_log_level: HostLogLevel::Info,
        log_level_elevated: false,
    };
    let watch_frames = vec![
        ServerFrame::WatchUpdate {
            subscription_id: "sub-w".to_owned(),
            revision: 5,
            state: WatchState::HostStatus(host_snap),
        },
        ServerFrame::WatchUpdate {
            subscription_id: "sub-d".to_owned(),
            revision: 6,
            state: WatchState::PairedDevices(vec![PairedDeviceSummary {
                device_id: "phone".to_owned(),
                role: RemotePeerRole::Client,
                revoked: false,
                auth_generation: 1,
                public_key_fingerprint: None,
                push_target_configured: None,
                push_binding_notifier_id: None,
                bound_push_target_count: None,
            }]),
        },
        ServerFrame::WatchUpdate {
            subscription_id: "sub-ss".to_owned(),
            revision: 7,
            state: WatchState::SessionsSummary(vec![SessionSummary {
                session_id: "sess-1".to_owned(),
                workspace_path: "/work".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("Task".to_owned()),
                generation: g1(),
                is_running: true,
                pending_approvals: 0,
                queued_inputs: 2,
                archived: false,
                capabilities: HarnessCapabilities::default(),
                model: None,
                permission_mode: None,
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
                idle_warning: None,
                session_options: BTreeMap::new(),
            }]),
        },
        ServerFrame::WatchUpdate {
            subscription_id: "sub-ad".to_owned(),
            revision: 8,
            state: WatchState::AttentionDigest(vec![AttentionDigestEnvelope {
                push_target_id: "pt-1".to_owned(),
                notification_id: "n-1".to_owned(),
                revision: 1,
                urgency: AttentionUrgency::Alert,
                ciphertext: "AAAA".to_owned(),
            }]),
        },
    ];

    for frame in &watch_frames {
        let Ok(json_str) = serde_json::to_string(frame) else {
            unreachable!();
        };
        let decoded: Result<ServerFrame, _> = serde_json::from_str(&json_str);
        assert_eq!(decoded.ok().as_ref(), Some(frame));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn strongly_typed_commands_cover_all_8_actions_and_reject_unknown_or_invalid() {
    let payloads = vec![
        CommandPayload::HostStatus(EmptyCommandParams {}),
        CommandPayload::HostShutdown(EmptyCommandParams {}),
        CommandPayload::HostDoctor(EmptyCommandParams {}),
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }),
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: "s1".to_owned(),
            text: "go".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }),
        CommandPayload::SessionCancel(SessionCancelParams {
            session_id: "s1".to_owned(),
        }),
        CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: "s1".to_owned(),
            approval_id: "appr-1".to_owned(),
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }),
        CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: "s1".to_owned(),
            approval_id: "appr-2".to_owned(),
            decision: PermissionDecisionInput::Cancelled,
        }),
        CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
            blob_id: "deadbeef01234567".to_owned(),
        }),
    ];
    for cmd in payloads {
        let raw = serde_json::to_string(&cmd).unwrap_or_default();
        assert_eq!(serde_json::from_str::<CommandPayload>(&raw).ok(), Some(cmd));
    }

    let responses = vec![
        CommandResponse::HostStatus(HostStatusSnapshot {
            node_id: "n1".to_owned(),
            protocol_version: 1,
            product_version: "0.1.0".to_owned(),
            active_sessions: 0,
            remote_gateway_enabled: false,
            identity_fingerprint: None,
            key_protection: KeyProtectionLevel::Unknown,
            trust_tampered_count: 0,
            remote_listen_addr: None,
            remote_tls_spki_fingerprint: None,
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        }),
        CommandResponse::HostShutdown(EmptyCommandAck { accepted: true }),
        CommandResponse::HostDoctor(HostDoctorSummary {
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            data_dir_ok: true,
            path_entries_count: 5,
            keyring_available: false,
            key_protection: KeyProtectionLevel::Unknown,
            key_degraded: false,
            identity_fingerprint: None,
            trust_tampered_count: 0,
            harnesses: Vec::new(),
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        }),
        CommandResponse::SessionCreate(SessionCreatedResult {
            session_id: "s1".to_owned(),
            generation: g1(),
            capabilities: HarnessCapabilities::default(),
        }),
        CommandResponse::SessionPrompt(SessionPromptAcceptedResult {
            session_id: "s1".to_owned(),
            run_id: "r1".to_owned(),
        }),
        CommandResponse::SessionCancel(EmptyCommandAck { accepted: true }),
        CommandResponse::ApprovalDecide(ApprovalDecidedResult {
            session_id: "s1".to_owned(),
            approval_id: "appr-1".to_owned(),
            applied: true,
        }),
        CommandResponse::BlobLeaseRelease(EmptyCommandAck { accepted: true }),
    ];
    for resp in responses {
        let outcome = CommandOutcome::Ok { response: resp };
        let raw = serde_json::to_string(&outcome).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<CommandOutcome>(&raw).ok(),
            Some(outcome)
        );
    }

    // 未知 action、参数缺字段或类型不匹配必须拒绝。
    for bad in [
        r#"{"action":"unknown_action","payload":{}}"#,
        r#"{"action":"session_prompt","payload":{"text":"hi"}}"#,
        r#"{"action":"session_create","payload":{"workspacePath":123,"harnessId":"codex","title":null}}"#,
        r#"{"action":"approval_decide","payload":{"sessionId":"s1","approvalId":"a1","decision":{"outcome":"selected"}}}"#,
        r#"{"action":"blob_lease_release","payload":{}}"#,
    ] {
        assert!(
            serde_json::from_str::<CommandPayload>(bad).is_err(),
            "非法指令必须拒绝：{bad}"
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn prot_009_approval_card_wire_lexical_fidelity_and_v1_backwards_compatibility() {
    let pending_card = ApprovalCardPayload {
        approval_id: "appr-42".to_owned(),
        tool_call_id: "tc-9".to_owned(),
        tool_name: "shell.exec".to_owned(),
        status: ApprovalCardStatus::Pending,
        selected_option_id: None,
        options: vec![
            PermissionOptionWire {
                option_id: "allow_once".to_owned(),
                option_id_raw_json: "\"allow_once\"".to_owned(),
                label: Some("允许一次".to_owned()),
                kind: Some("allow_once".to_owned()),
                raw_json: r#"{"optionId":"allow_once","name":"允许一次","kind":"allow_once","extra":{"scope":"turn"}}"#.to_owned(),
            },
            PermissionOptionWire {
                option_id: "42".to_owned(),
                option_id_raw_json: "42".to_owned(),
                label: None,
                kind: None,
                raw_json: r#"{"optionId":42,"custom":true}"#.to_owned(),
            },
        ],
        subagent_session_id: None,
    };
    let pending_delta = TimelineDelta {
        display: None,
        item_key: "approval:appr-42".to_owned(),
        kind: TimelineItemKind::ApprovalCard,
        turn_index: 1,
        is_complete: false,
        text_delta: Some("请求执行命令".to_owned()),
        subagent_session_id: None,
        delegation: None,
        approval_card: Some(pending_card),
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let pending_json = serde_json::to_string(&pending_delta).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(&pending_json).ok(),
        Some(pending_delta)
    );

    let complete_delta = TimelineDelta {
        display: None,
        item_key: "approval:appr-42".to_owned(),
        kind: TimelineItemKind::ApprovalCard,
        turn_index: 1,
        is_complete: true,
        text_delta: None,
        subagent_session_id: None,
        delegation: None,
        approval_card: Some(ApprovalCardPayload {
            approval_id: "appr-42".to_owned(),
            tool_call_id: "tc-9".to_owned(),
            tool_name: "shell.exec".to_owned(),
            status: ApprovalCardStatus::Approved,
            selected_option_id: Some("42".to_owned()),
            options: vec![],
            subagent_session_id: None,
        }),
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    };
    let complete_json = serde_json::to_string(&complete_delta).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(&complete_json).ok(),
        Some(complete_delta)
    );

    // 未知 ApprovalCardStatus 应平滑降级为 Unknown。
    assert_eq!(
        serde_json::from_str::<ApprovalCardStatus>("\"future_status\"").ok(),
        Some(ApprovalCardStatus::Unknown)
    );

    // 校验缺失 queuedInputs 与 approvalCard 的旧版 v1 JSON 样本零破坏兼容反序列化。
    let legacy_summary_json = format!(
        r#"{{"sessionId":"sess-v1","workspacePath":"/work","harnessId":"codex","title":null,"generation":"{}","isRunning":false,"pendingApprovals":0}}"#,
        g1().encode_token()
    );
    let decoded_summary: SessionSummary =
        serde_json::from_str(&legacy_summary_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded_summary.queued_inputs, 0);

    let legacy_delta_json = r#"{"itemKey":"msg-v1","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"done"}"#;
    let decoded_delta: TimelineDelta =
        serde_json::from_str(legacy_delta_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded_delta.approval_card, None);

    // 非审批卡 TimelineDelta 不应多余输出 approvalCard / subagentSessionId / delegation / promptStatus 字段。
    let serialized_non_card = serde_json::to_value(&decoded_delta).unwrap_or_default();
    assert!(serialized_non_card.get("approvalCard").is_none());
    assert!(serialized_non_card.get("subagentSessionId").is_none());
    assert!(serialized_non_card.get("delegation").is_none());
    assert!(serialized_non_card.get("promptStatus").is_none());

    // 核查 crates/protocol/Cargo.toml 零新增外部运行时依赖。
    let cargo_toml =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap_or_default();
    assert!(cargo_toml.contains("serde.workspace = true"));
    assert!(cargo_toml.contains("serde_json.workspace = true"));
    assert!(!cargo_toml.contains("tokio"));
    assert!(!cargo_toml.contains("rusqlite"));
}

#[test]
fn prot_011_subagent_tree_and_history_paging_contracts_roundtrip_and_fallback() {
    assert_prot_011_minimal_and_frames();
    assert_prot_011_responses_and_fallbacks();
}

#[allow(clippy::too_many_lines)]
fn assert_prot_011_minimal_and_frames() {
    let history_req_json = r#"{"action":"session_history_page","payload":{"sessionId":"sess-1"}}"#;
    let history_req: CommandPayload =
        serde_json::from_str(history_req_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        history_req,
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "sess-1".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
        })
    );

    let subagents_req_json =
        r#"{"action":"session_subagents_list","payload":{"sessionId":"sess-1"}}"#;
    let subagents_req: CommandPayload =
        serde_json::from_str(subagents_req_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        subagents_req,
        CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
            session_id: "sess-1".to_owned(),
            generation: None,
            parent_session_id: None,
        })
    );

    let delegation = SubagentDelegationPayload {
        delegation_id: "del-1".to_owned(),
        subagent_session_id: "sub-alpha".to_owned(),
        parent_session_id: "sess-1".to_owned(),
        parent_tool_call_id: Some("tc-del-1".to_owned()),
        title: "Analyze crates".to_owned(),
        status: SubagentStatus::Running,
    };
    let sub_delta_frame = ServerFrame::StreamDelta {
        subscription_id: "sub-s".to_owned(),
        frame: CursorStreamFrame {
            stream_id: "sess-1".to_owned(),
            stamp: stamp1(),
            merge_mode: DeltaMergeMode::Replace,
            coalesced: false,
            delta: TimelineDelta {
                display: None,
                item_key: "delegation:del-1".to_owned(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: 0,
                is_complete: false,
                text_delta: Some("delegated".to_owned()),
                subagent_session_id: None,
                delegation: Some(delegation),
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        },
    };
    let sub_card_frame = ServerFrame::StreamDelta {
        subscription_id: "sub-s".to_owned(),
        frame: CursorStreamFrame {
            stream_id: "sess-1".to_owned(),
            stamp: stamp1(),
            merge_mode: DeltaMergeMode::Replace,
            coalesced: false,
            delta: TimelineDelta {
                display: None,
                item_key: "approval:appr-sub-1".to_owned(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index: 0,
                is_complete: false,
                text_delta: None,
                subagent_session_id: Some("sub-alpha".to_owned()),
                delegation: None,
                approval_card: Some(ApprovalCardPayload {
                    approval_id: "appr-sub-1".to_owned(),
                    tool_call_id: "tc-sub-1".to_owned(),
                    tool_name: "read_file".to_owned(),
                    status: ApprovalCardStatus::Pending,
                    selected_option_id: None,
                    options: vec![],
                    subagent_session_id: Some("sub-alpha".to_owned()),
                }),
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        },
    };
    for frame in [sub_delta_frame, sub_card_frame] {
        let mut framed = Vec::new();
        crate::codec::write_frame(&mut framed, &frame).unwrap_or_else(|e| panic!("{e}"));
        let mut cursor = std::io::Cursor::new(framed);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
}

fn assert_prot_011_responses_and_fallbacks() {
    let delegation = SubagentDelegationPayload {
        delegation_id: "del-1".to_owned(),
        subagent_session_id: "sub-alpha".to_owned(),
        parent_session_id: "sess-1".to_owned(),
        parent_tool_call_id: Some("tc-del-1".to_owned()),
        title: "Analyze crates".to_owned(),
        status: SubagentStatus::Running,
    };

    let hist_resp = CommandOutcome::Ok {
        response: CommandResponse::SessionHistoryPage(SessionHistoryPageResult {
            boundary_seq: None,
            recovery_id: None,
            required_scopes: None,
            first_turn: None,
            last_turn: None,
            first_turn_complete: None,
            last_turn_complete: None,
            next_continuation: None,
            session_id: "sess-1".to_owned(),
            generation: Some(g1()),
            subagent_session_id: Some("sub-alpha".to_owned()),
            items: vec![TimelineHistoryItem {
                display: None,
                details: None,
                stamp: stamp1(),
                turn_index: 0,
                item_key: "delegation:del-1".to_owned(),
                kind: TimelineItemKind::SubagentDelegation,
                merge_mode: DeltaMergeMode::Replace,
                is_complete: true,
                text: "delegated".to_owned(),
                subagent_session_id: None,
                delegation: Some(delegation),
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                compacted_at_ms: None,
                created_at_ms: None,
                payload_raw_bytes: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
            }],
            next_cursor_turn: Some(1),
            persisted_watermark_seq: 1,
            has_write_gap: false,
        }),
    };
    let list_resp = CommandOutcome::Ok {
        response: CommandResponse::SessionSubagentsList(SessionSubagentsListResult {
            session_id: "sess-1".to_owned(),
            generation: Some(g1()),
            subagents: vec![SubagentIndexEntry {
                delegation_id: "del-1".to_owned(),
                subagent_session_id: "sub-alpha".to_owned(),
                parent_session_id: "sess-1".to_owned(),
                parent_anchor_seq: 1,
                parent_turn_index: 0,
                parent_tool_call_id: Some("tc-del-1".to_owned()),
                title: "Analyze crates".to_owned(),
                status: SubagentStatus::Completed,
                has_history: true,
            }],
        }),
    };
    for outcome in [hist_resp, list_resp] {
        let encoded = serde_json::to_string(&outcome).unwrap_or_default();
        assert!(!encoded.contains("durability"));
        assert!(!encoded.contains("controlEpoch"));
        let decoded: CommandOutcome =
            serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, outcome);
    }

    assert_history_unknown_fallbacks();
}

fn assert_history_unknown_fallbacks() {
    // 2. 未知 SubagentStatus / TurnPageDirectionWire 兜底为 Unknown 且不破坏整帧解析。
    let future_hist_cmd: CommandPayload = serde_json::from_str(
        r#"{"action":"session_history_page","payload":{"sessionId":"sess-1","direction":"future_page_dir","futureHint":true}}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        future_hist_cmd,
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "sess-1".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::Unknown),
            cursor_turn: None,
            turns_per_page: None,
        })
    );
    let future_entry: SubagentIndexEntry = serde_json::from_str(
        r#"{"delegationId":"del-f","subagentSessionId":"sub-f","parentSessionId":"sess-1","parentAnchorSeq":2,"parentTurnIndex":0,"title":"Future","status":"future_subagent_status","hasHistory":false,"extraMeta":123}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_entry.status, SubagentStatus::Unknown);

    // 3. 未识别 action 必须明确拒绝。
    assert!(
        serde_json::from_str::<CommandPayload>(
            r#"{"action":"session_unknown_op","payload":{"sessionId":"sess-1"}}"#,
        )
        .is_err()
    );
}

fn assert_m2_3_command_roundtrips() {
    let payloads = vec![
        CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }),
        CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }),
        CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: "sess-1".to_owned(),
            archived: true,
            cleanup_worktree: false,
        }),
        CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: "sess-1".to_owned(),
            cleanup_worktree: false,
        }),
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            cursor: None,
        }),
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            cursor: Some("cur-2".to_owned()),
        }),
        CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: "nat-1".to_owned(),
        }),
        CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: "nat-1".to_owned(),
            title: None,
            text: None,
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: BTreeMap::new(),
        }),
        CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: "nat-2".to_owned(),
            title: Some("Imported".to_owned()),
            text: Some("continue".to_owned()),
            attachment_blob_ids: vec!["blob-ext-1".to_owned()],
            effort: None,
            turn_options: BTreeMap::new(),
        }),
        CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: "D:/tmp/node.aurigabak".to_owned(),
        }),
    ];

    for cmd in payloads {
        let frame = ClientFrame::Command {
            request_id: "req-m23".to_owned(),
            command: cmd.clone(),
        };
        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded_frame: ClientFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            decoded_frame,
            ClientFrame::Command {
                request_id: "req-m23".to_owned(),
                command: cmd,
            }
        );
    }
}

fn assert_m2_3_response_and_legacy_roundtrips() {
    let responses = vec![
        CommandResponse::SessionList(SessionListResult {
            sessions: vec![SessionSummary {
                session_id: "sess-1".to_owned(),
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("A".to_owned()),
                generation: g1(),
                is_running: false,
                pending_approvals: 0,
                queued_inputs: 0,
                archived: true,
                capabilities: HarnessCapabilities::default(),
                model: None,
                permission_mode: None,
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
                idle_warning: None,
                session_options: BTreeMap::new(),
            }],
        }),
        CommandResponse::SessionArchive(SessionArchivedResult {
            session_id: "sess-1".to_owned(),
            archived: true,
        }),
        CommandResponse::SessionDeleteHard(SessionDeletedResult {
            session_id: "sess-1".to_owned(),
            deleted: true,
            native_delete_attempted: true,
            native_delete_succeeded: false,
        }),
        CommandResponse::ExternalSessionsList(ExternalSessionsListResult {
            sessions: vec![ExternalNativeSessionSummary {
                native_session_id: "nat-1".to_owned(),
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("Ext".to_owned()),
                updated_at: Some("2026-12-03T00:00:00Z".to_owned()),
                registered_session_id: Some("sess-1".to_owned()),
            }],
            next_cursor: Some("cur-3".to_owned()),
        }),
        CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
            native_session_id: "nat-1".to_owned(),
            items: vec![ExternalPreviewItem {
                kind: TimelineItemKind::AssistantMessage,
                text: "hello".to_owned(),
                is_complete: true,
                subagent_session_id: None,
            }],
            truncated: false,
        }),
        CommandResponse::ExternalSessionPrompt(ExternalSessionPromptResult {
            session_id: "sess-ext".to_owned(),
            generation: g1(),
            run_id: Some("run-ext-1".to_owned()),
            newly_registered: true,
        }),
        CommandResponse::HostBackupCreate(HostBackupCreatedResult {
            output_path: "D:/tmp/node.aurigabak".to_owned(),
            node_id: "node_01".to_owned(),
            identity_fingerprint: "fp1234".to_owned(),
            control_schema_version: 4,
            control_db_sha256: "abc".to_owned(),
            byte_len: 4096,
        }),
    ];

    for resp in responses {
        let frame = ServerFrame::CommandResult {
            request_id: "req-m23".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded_frame: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded_frame, frame);
    }

    // 旧版 SessionSummary 缺失 archived 字段时默认反序列化为 false。
    let legacy_summary: SessionSummary = serde_json::from_str(
        r#"{"sessionId":"s-old","workspacePath":"/w","harnessId":"codex","title":null,"generation":"tg1_00000000000000a1_0000000000000001","isRunning":false,"pendingApprovals":0}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(!legacy_summary.archived);
    assert_eq!(legacy_summary.queued_inputs, 0);

    for bad in [
        r#"{"action":"session_unknown_lifecycle","payload":{}}"#,
        r#"{"action":"session_archive","payload":{"sessionId":"s1"}}"#,
        r#"{"action":"session_delete_hard","payload":{}}"#,
        r#"{"action":"external_session_preview","payload":{"workspacePath":"/w"}}"#,
        r#"{"action":"host_backup_create","payload":{}}"#,
    ] {
        assert!(
            serde_json::from_str::<CommandPayload>(bad).is_err(),
            "非法指令必须拒绝：{bad}"
        );
    }
}

#[test]
fn prot_013_m2_3_lifecycle_external_and_backup_commands() {
    assert_m2_3_command_roundtrips();
    assert_m2_3_response_and_legacy_roundtrips();
}

#[test]
fn forward_compatible_unknown_fields_and_unknown_enum_variants_parse_cleanly() {
    let unknown_str = "\"future_unknown_variant\"";
    assert_eq!(
        serde_json::from_str::<PrimitiveKind>(unknown_str).ok(),
        Some(PrimitiveKind::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<DeltaMergeMode>(unknown_str).ok(),
        Some(DeltaMergeMode::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<AttentionUrgency>(unknown_str).ok(),
        Some(AttentionUrgency::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<ContractErrorCategory>(unknown_str).ok(),
        Some(ContractErrorCategory::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<TimelineItemKind>(unknown_str).ok(),
        Some(TimelineItemKind::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<WatchTopic>(unknown_str).ok(),
        Some(WatchTopic::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<DisconnectReason>(unknown_str).ok(),
        Some(DisconnectReason::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<SubscriptionCloseReason>(unknown_str).ok(),
        Some(SubscriptionCloseReason::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<ClientKind>("\"future_client\"").ok(),
        Some(ClientKind::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<RemotePeerRole>("\"future_role\"").ok(),
        Some(RemotePeerRole::Unknown)
    );
    assert_eq!(
        serde_json::from_str::<AccessScope>("\"future_scope\"").ok(),
        Some(AccessScope::Unknown)
    );

    let raw_goodbye =
        r#"{"type":"goodbye","reason":"future_unknown_variant","extraObj":{"nested":true}}"#;
    assert_eq!(
        serde_json::from_str::<ServerFrame>(raw_goodbye).ok(),
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unknown
        })
    );

    let raw_sub_closed = r#"{"type":"subscription_closed","subscriptionId":"s1","reason":"future_unknown_variant","futureField":42}"#;
    assert_eq!(
        serde_json::from_str::<ServerFrame>(raw_sub_closed).ok(),
        Some(ServerFrame::SubscriptionClosed {
            subscription_id: "s1".to_owned(),
            reason: SubscriptionCloseReason::Unknown
        })
    );

    let mut framed = Vec::new();
    let len_bytes = u32::try_from(raw_goodbye.len()).unwrap_or(0).to_be_bytes();
    framed.extend_from_slice(&len_bytes);
    framed.extend_from_slice(raw_goodbye.as_bytes());
    let mut reader = std::io::Cursor::new(framed);
    assert_eq!(
        crate::codec::read_frame::<_, ServerFrame>(&mut reader).ok(),
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unknown
        })
    );
}

#[test]
fn timeline_generation_is_opaque_and_never_matches_across_host_restarts() {
    let before_restart = TimelineGeneration::new(0xA1, 1);
    let after_restart = TimelineGeneration::new(0xB2, 1);
    assert_ne!(before_restart, after_restart);
    assert_eq!(
        TimelineGeneration::decode_token(&before_restart.encode_token()),
        Some(before_restart)
    );
    assert_eq!(
        TimelineGeneration::decode_token("other_00000000000000a1_0000000000000001"),
        None
    );
    assert_eq!(TimelineGeneration::decode_token("tg1_00_00"), None);
    assert_eq!(TimelineGeneration::decode_token("invalid"), None);
}

#[test]
fn timeline_event_stamp_enforces_anchor_order_and_safe_js_integer_bounds() {
    let g = g1();
    let s1 = NonZeroU64::MIN;
    let s3 = NonZeroU64::new(3).unwrap_or(NonZeroU64::MIN);

    let first = TimelineEventStamp::try_new_anchor(g, s1);
    assert!(first.is_ok());
    if let Ok(stamp) = first {
        assert!(!stamp.is_in_place_update());
        assert_eq!(stamp.anchor_seq(), s1);
    }

    let update = TimelineEventStamp::try_in_place_update(g, s3, s1);
    assert!(update.is_ok());
    if let Ok(stamp) = update {
        assert!(stamp.is_in_place_update());
        assert_eq!(stamp.anchor_seq(), s1);
        assert_eq!(stamp.event_seq(), s3);
    }

    assert_eq!(
        TimelineEventStamp::try_in_place_update(g, s1, s3),
        Err(EventStampError::AnchorExceedsEventSeq {
            anchor_seq: s3,
            event_seq: s1,
        })
    );

    let unsafe_js_seq = NonZeroU64::new(MAX_SAFE_TIMELINE_SEQ + 1).unwrap_or(NonZeroU64::MIN);
    assert_eq!(
        TimelineEventStamp::try_new_anchor(g, unsafe_js_seq),
        Err(EventStampError::ExceedsSafeJsInteger {
            value: unsafe_js_seq,
        })
    );
}

#[test]
fn timeline_event_stamp_deserialization_revalidates_invariants() {
    let g = g1().encode_token();
    let ok: Result<TimelineEventStamp, _> = serde_json::from_str(&format!(
        r#"{{"generation":"{g}","eventSeq":3,"anchorSeq":1}}"#
    ));
    assert!(ok.is_ok_and(|stamp| stamp.is_in_place_update()));

    for raw in [
        format!(r#"{{"generation":"{g}","eventSeq":1,"anchorSeq":3}}"#),
        format!(r#"{{"generation":"{g}","eventSeq":9007199254740992,"anchorSeq":1}}"#),
        format!(r#"{{"generation":"{g}","eventSeq":0,"anchorSeq":1}}"#),
        r#"{"generation":1,"eventSeq":1,"anchorSeq":1}"#.to_owned(),
    ] {
        assert!(
            serde_json::from_str::<TimelineEventStamp>(&raw).is_err(),
            "{raw}"
        );
    }
}

#[test]
fn v1_wire_fixture_samples_regress_cleanly() {
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1/wire_samples.json");
    let Ok(raw) = std::fs::read_to_string(&fixture_path) else {
        unreachable!("缺少 v1 线上消息样本文件：{}", fixture_path.display());
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&raw) else {
        unreachable!("v1 样本文件必须是合法 JSON");
    };

    let Some(client_samples) = root["clientFrames"].as_array() else {
        unreachable!("v1 样本必须包含 clientFrames 数组");
    };
    assert!(client_samples.len() >= 9, "clientFrames 样本数不足");
    for sample in client_samples {
        let parsed: Result<ClientFrame, _> = serde_json::from_value(sample.clone());
        assert!(
            parsed.is_ok(),
            "clientFrame 样本解析失败：{sample} -> {parsed:?}"
        );
    }

    let Some(server_samples) = root["serverFrames"].as_array() else {
        unreachable!("v1 样本必须包含 serverFrames 数组");
    };
    assert!(server_samples.len() >= 15, "serverFrames 样本数不足");
    for sample in server_samples {
        let parsed: Result<ServerFrame, _> = serde_json::from_value(sample.clone());
        assert!(
            parsed.is_ok(),
            "serverFrame 样本解析失败：{sample} -> {parsed:?}"
        );
    }
}

mod capabilities;
mod extensions;
mod operations;
mod timeline;
mod trust;
mod workbench;

#[test]
fn tsref_001_history_position_and_frame_boundaries() {
    let mut page: SessionHistoryPageParams =
        serde_json::from_str(r#"{"sessionId":"s"}"#).expect("legacy");
    assert!(page.valid_position());
    assert_eq!(page.turn_limit(), 10);
    for (input, expected) in [(0, 1), (1, 1), (2, 2), (49, 49), (50, 50), (51, 50)] {
        page.turns_per_page = Some(input);
        assert_eq!(page.turn_limit(), expected);
    }
    page.continuation = Some("cursor".into());
    page.cursor_turn = Some(0);
    assert!(!page.valid_position());
    page.continuation = None;
    page.cursor_turn = None;
    page.expanded_scopes = Some(vec![]);
    page.recovery_after_seq = Some(0);
    page.target_seq = Some(MAX_SAFE_TIMELINE_SEQ);
    assert!(page.valid_position());
    page.target_seq = Some(MAX_SAFE_TIMELINE_SEQ + 1);
    assert!(!page.valid_position());

    let mut frame = serde_json::json!({"type":"command_result","requestId":"\n\"","outcome":{"status":"ok","response":{"action":"session_history_page","data":{"sessionId":"s","items":[],"persistedWatermarkSeq":0,"hasWriteGap":false,"nextContinuation":""}}}});
    let base = serde_json::to_vec(&frame).expect("frame").len();
    for size in MAX_CONTROL_FRAME_BYTES - 1..=MAX_CONTROL_FRAME_BYTES + 1 {
        frame["outcome"]["response"]["data"]["nextContinuation"] =
            serde_json::json!("a".repeat(size - base));
        let parsed: ServerFrame = serde_json::from_value(frame.clone()).expect("history");
        assert_eq!(
            encode_frame_bytes(&parsed).is_ok(),
            size <= MAX_CONTROL_FRAME_BYTES
        );
    }
}
