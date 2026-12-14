use super::*;

#[test]
#[allow(clippy::too_many_lines)]
fn prot_042_to_044_idle_warning_reload_env_and_declarative_harness_contracts() {
    // PROT-042: TurnIdleWarningPayload 与 SessionSummary.idle_warning 往返、省略、旧版兼容与脱敏 Debug
    let warning = TurnIdleWarningPayload {
        idle_secs: 605,
        triggered_at_ms: 1_796_401_000_000,
    };
    let summary_with_warning = SessionSummary {
        session_id: "sess-idle-1".to_owned(),
        workspace_path: "/secret/ws_SENTINEL".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("秘密标题_SENTINEL".to_owned()),
        generation: g1(),
        is_running: true,
        pending_approvals: 0,
        queued_inputs: 0,
        archived: false,
        capabilities: HarnessCapabilities::default(),
        model: None,
        permission_mode: None,
        git_branch: None,
        is_worktree: true,
        worktree_path: Some("/secret/wt_SENTINEL".to_owned()),
        worktree_cleaned: false,
        idle_warning: Some(warning),
        session_options: BTreeMap::new(),
    };
    let watch_warning_frame = ServerFrame::WatchUpdate {
        subscription_id: "sub-idle".to_owned(),
        revision: 11,
        state: WatchState::SessionsSummary(vec![summary_with_warning.clone()]),
    };
    let watch_bytes = crate::codec::encode_frame_bytes(&watch_warning_frame).unwrap_or_default();
    let watch_dec: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(watch_bytes))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(watch_dec, watch_warning_frame);

    let warning_json = serde_json::to_value(&summary_with_warning).unwrap_or_default();
    assert_eq!(warning_json["idleWarning"]["idleSecs"], 605);
    assert_eq!(
        warning_json["idleWarning"]["triggeredAtMs"],
        1_796_401_000_000_i64
    );

    let summary_dbg = format!("{summary_with_warning:?}");
    assert!(!summary_dbg.contains("ws_SENTINEL"));
    assert!(!summary_dbg.contains("wt_SENTINEL"));
    assert!(!summary_dbg.contains("秘密标题_SENTINEL"));
    assert!(summary_dbg.contains("idle_warning: Some"));
    assert!(summary_dbg.contains("[REDACTED]"));

    // 省略 idleWarning 的旧版 v1 SessionSummary 必须解码为 None 且重新序列化省略该键
    let legacy_summary_json = format!(
        r#"{{"sessionId":"sess-v1-idle","workspacePath":"/work","harnessId":"codex","title":null,"generation":"{}","isRunning":false,"pendingApprovals":0}}"#,
        g1().encode_token()
    );
    let legacy_summary: SessionSummary =
        serde_json::from_str(&legacy_summary_json).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_summary.idle_warning, None);
    assert!(
        serde_json::to_value(&legacy_summary)
            .unwrap_or_default()
            .get("idleWarning")
            .is_none()
    );
    assert!(
        serde_json::from_str::<TurnIdleWarningPayload>(r#"{"idleSecs":"600","triggeredAtMs":1}"#)
            .is_err()
    );

    // PROT-043: harness_reload_env 往返、全量脱敏 Debug 与非法入参拒绝
    let reload_all_cmd: CommandPayload =
        serde_json::from_str(r#"{"action":"harness_reload_env","payload":{}}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        reload_all_cmd,
        CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams { harness_id: None })
    );
    let reload_single_params = HarnessReloadEnvParams {
        harness_id: Some("secret_harness_SENTINEL".to_owned()),
    };
    let reload_params_dbg = format!("{reload_single_params:?}");
    assert!(!reload_params_dbg.contains("secret_harness_SENTINEL"));
    assert!(reload_params_dbg.contains("[REDACTED]"));

    let reload_res = HarnessReloadEnvResult {
        env_revision: 7,
        path_entries_count: 14,
        reloaded_harness_ids: vec![
            "secret_harness_SENTINEL".to_owned(),
            "secret_path_ENV_SENTINEL".to_owned(),
        ],
        reloaded_at_ms: 1_796_401_100_000,
    };
    let reload_res_dbg = format!("{reload_res:?}");
    assert!(!reload_res_dbg.contains("secret_harness_SENTINEL"));
    assert!(!reload_res_dbg.contains("secret_path_ENV_SENTINEL"));
    assert!(reload_res_dbg.contains("reloaded_harness_count: 2"));
    assert!(reload_res_dbg.contains("env_revision: 7"));

    for frame in [
        ClientFrame::Command {
            request_id: "req-reload-all".to_owned(),
            command: reload_all_cmd,
        },
        ClientFrame::Command {
            request_id: "req-reload-one".to_owned(),
            command: CommandPayload::HarnessReloadEnv(reload_single_params),
        },
    ] {
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
    let reload_resp_frame = ServerFrame::CommandResult {
        request_id: "req-reload-one".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::HarnessReloadEnv(reload_res),
        },
    };
    let reload_resp_bytes =
        crate::codec::encode_frame_bytes(&reload_resp_frame).unwrap_or_default();
    let reload_resp_dec: ServerFrame =
        crate::codec::read_frame(&mut std::io::Cursor::new(reload_resp_bytes))
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(reload_resp_dec, reload_resp_frame);
    assert!(
        serde_json::from_str::<CommandPayload>(
            r#"{"action":"harness_reload_env","payload":{"harnessId":123}}"#
        )
        .is_err()
    );

    // PROT-044: 声明式按需集成配置扩展、HarnessCatalogEntry、harness_config_remove、脱敏 Debug 与旧版兼容
    let unknown_src: HarnessIntegrationSource =
        serde_json::from_str(r#""future_source_v9""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(unknown_src, HarnessIntegrationSource::Unknown);

    let catalog_entry = HarnessCatalogEntry {
        harness_id: "custom-claude-acp".to_owned(),
        display_name: "secret_display_SENTINEL".to_owned(),
        driver_track: DriverTrackWire::StandardAcp,
        default_args: vec!["--acp-secret-arg-SENTINEL".to_owned()],
        detected_program: Some("/opt/secret_bin_SENTINEL/claude-acp".to_owned()),
        installed: true,
        integrated: false,
    };
    let catalog_dbg = format!("{catalog_entry:?}");
    for s in [
        "secret_display_SENTINEL",
        "--acp-secret-arg-SENTINEL",
        "secret_bin_SENTINEL",
    ] {
        assert!(!catalog_dbg.contains(s));
    }
    assert!(catalog_dbg.contains("default_args_len: 1"));

    let item_ext = HarnessRuntimeConfigItem {
        harness_id: "custom-acp".to_owned(),
        enabled: true,
        custom_program: Some("/opt/secret_prog_SENTINEL".to_owned()),
        detected_program: Some("/usr/bin/secret_det_SENTINEL".to_owned()),
        default_permission_mode: None,
        capabilities: HarnessCapabilities::default(),
        display_name: Some("secret_name_SENTINEL".to_owned()),
        custom_args: vec!["--token=secret_arg_SENTINEL".to_owned()],
        source: Some(HarnessIntegrationSource::DeclarativeAcp),
        removable: true,
    };
    let item_dbg = format!("{item_ext:?}");
    for s in [
        "secret_prog_SENTINEL",
        "secret_det_SENTINEL",
        "secret_name_SENTINEL",
        "secret_arg_SENTINEL",
    ] {
        assert!(!item_dbg.contains(s));
    }
    assert!(item_dbg.contains("custom_args_len: 1"));

    let update_ext = HarnessConfigUpdateParams {
        harness_id: "custom-acp".to_owned(),
        enabled: true,
        custom_program: Some("/opt/secret_upd_SENTINEL".to_owned()),
        default_permission_mode: None,
        display_name: Some("secret_upd_name_SENTINEL".to_owned()),
        custom_args: Some(vec!["--secret-flag-SENTINEL".to_owned()]),
        source: Some(HarnessIntegrationSource::DeclarativeAcp),
    };
    let update_dbg = format!("{update_ext:?}");
    for s in [
        "secret_upd_SENTINEL",
        "secret_upd_name_SENTINEL",
        "secret_flag_SENTINEL",
    ] {
        assert!(!update_dbg.contains(s));
    }
    assert!(update_dbg.contains("custom_args_len: Some(1)"));

    let remove_params = HarnessConfigRemoveParams {
        harness_id: "secret_remove_id_SENTINEL".to_owned(),
    };
    let remove_res = HarnessConfigRemoveResult {
        harness_id: "secret_remove_id_SENTINEL".to_owned(),
        removed: true,
    };
    assert!(!format!("{remove_params:?}").contains("secret_remove_id_SENTINEL"));
    assert!(!format!("{remove_res:?}").contains("secret_remove_id_SENTINEL"));

    // 旧版 v1 HarnessRuntimeConfigItem / HarnessConfigListResult / HarnessConfigUpdateParams 省略新字段兼容
    let legacy_item: HarnessRuntimeConfigItem =
        serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_item.display_name, None);
    assert!(legacy_item.custom_args.is_empty());
    assert_eq!(legacy_item.source, None);
    assert!(!legacy_item.removable);
    let legacy_item_val = serde_json::to_value(&legacy_item).unwrap_or_default();
    assert!(legacy_item_val.get("removable").is_none());
    assert!(legacy_item_val.get("customArgs").is_none());

    let legacy_update: HarnessConfigUpdateParams =
        serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_update.display_name, None);
    assert_eq!(legacy_update.custom_args, None);
    assert_eq!(legacy_update.source, None);

    let list_ext = HarnessConfigListResult {
        harnesses: vec![item_ext],
        available_catalog: vec![catalog_entry],
    };
    for cmd in [
        CommandPayload::HarnessConfigUpdate(update_ext),
        CommandPayload::HarnessConfigRemove(remove_params),
    ] {
        let frame = ClientFrame::Command {
            request_id: "req-d1-cmd".to_owned(),
            command: cmd,
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let dec: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(dec, frame);
    }
    for resp in [
        CommandResponse::HarnessConfigList(list_ext),
        CommandResponse::HarnessConfigRemove(remove_res),
    ] {
        let frame = ServerFrame::CommandResult {
            request_id: "req-d1-resp".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let dec: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(dec, frame);
    }

    assert!(
        serde_json::from_str::<CommandPayload>(
            r#"{"action":"harness_config_remove","payload":{}}"#
        )
        .is_err()
    );
}

#[test]
fn d10b_url_auth_contract_compat_and_redaction() {
    let url_card = ElicitationCardPayload {
        elicitation_id: "el-url-1".to_owned(),
        mode: ElicitationMode::Url,
        status: ElicitationCardStatus::Pending,
        questions: vec![],
        allow_custom_input: false,
        subagent_session_id: None,
        submitted_answer: None,
        url_auth: Some(ElicitationUrlAuthWire {
            scheme: "https".to_owned(),
            display_origin: "https://auth.example.com".to_owned(),
            display_host: "auth.example.com".to_owned(),
            display_path: "/oauth/authorize".to_owned(),
            has_query_params: true,
            message: Some("URL_MESSAGE_SENTINEL".to_owned()),
            browser_opened: true,
        }),
    };
    let url_dbg = format!("{url_card:?}");
    assert!(!url_dbg.contains("URL_MESSAGE_SENTINEL"));
    assert!(url_dbg.contains("auth.example.com"));
    assert!(url_dbg.contains("[REDACTED]"));

    // 旧版无 mode / urlAuth 的 ElicitationCardPayload 默认回退为 Form 与 None。
    let legacy_card: ElicitationCardPayload =
        serde_json::from_str(r#"{"elicitationId":"el-old","status":"pending","questions":[]}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_card.mode, ElicitationMode::Form);
    assert_eq!(legacy_card.url_auth, None);

    // 未知 ElicitationMode / DiagnosticNoticeKind 降级为 Unknown；ElicitationDecisionInput 保持闭合。
    let future_mode: ElicitationMode =
        serde_json::from_str(r#""future_mode""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_mode, ElicitationMode::Unknown);
    let future_diag_kind: DiagnosticNoticeKind =
        serde_json::from_str(r#""future_diag""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_diag_kind, DiagnosticNoticeKind::Unknown);
    assert_eq!(
        serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"url_auth_completed"}"#).ok(),
        Some(ElicitationDecisionInput::UrlAuthCompleted)
    );
    assert!(
        serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"unknown_action"}"#).is_err()
    );

    let open_cmd = CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
        session_id: "sess-1".to_owned(),
        elicitation_id: "el-url-1".to_owned(),
    });
    let open_resp = CommandResponse::ElicitationOpenUrl(ElicitationOpenUrlResult {
        session_id: "sess-1".to_owned(),
        elicitation_id: "el-url-1".to_owned(),
        opened: true,
    });
    assert_eq!(
        serde_json::from_str::<CommandPayload>(
            &serde_json::to_string(&open_cmd).unwrap_or_default()
        )
        .ok(),
        Some(open_cmd)
    );
    assert_eq!(
        serde_json::from_str::<CommandResponse>(
            &serde_json::to_string(&open_resp).unwrap_or_default()
        )
        .ok(),
        Some(open_resp)
    );
}

#[test]
fn d10b_diagnostic_notice_contract_compat_and_redaction() {
    let notice = DiagnosticNoticePayload {
        notice_id: "diag-1".to_owned(),
        kind: DiagnosticNoticeKind::UnsupportedReverseRequest,
        method: Some("experimental/futurePrompt".to_owned()),
        summary: "SUMMARY_SENTINEL".to_owned(),
        subagent_session_id: None,
    };
    let notice_dbg = format!("{notice:?}");
    assert!(!notice_dbg.contains("SUMMARY_SENTINEL"));
    assert!(notice_dbg.contains("experimental/futurePrompt"));
    assert!(notice_dbg.contains("[REDACTED]"));

    let diag_delta = TimelineDelta {
        display: None,
        item_key: "diag:diag-1".to_owned(),
        kind: TimelineItemKind::DiagnosticNotice,
        turn_index: 1,
        is_complete: true,
        text_delta: Some("notice".to_owned()),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: Some(notice.clone()),
        created_at_ms: None,
    };
    let diag_history = TimelineHistoryItem {
        display: None,
        details: None,
        stamp: stamp1(),
        turn_index: 1,
        item_key: "diag:diag-1".to_owned(),
        kind: TimelineItemKind::DiagnosticNotice,
        merge_mode: DeltaMergeMode::Replace,
        is_complete: true,
        text: "notice".to_owned(),
        subagent_session_id: None,
        delegation: None,
        approval_card: None,
        compacted_at_ms: None,
        created_at_ms: None,
        payload_raw_bytes: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: None,
        diagnostic_notice: Some(notice),
    };
    assert_eq!(
        serde_json::from_str::<TimelineDelta>(
            &serde_json::to_string(&diag_delta).unwrap_or_default()
        )
        .ok(),
        Some(diag_delta)
    );
    assert_eq!(
        serde_json::from_str::<TimelineHistoryItem>(
            &serde_json::to_string(&diag_history).unwrap_or_default()
        )
        .ok(),
        Some(diag_history)
    );
}

#[test]
fn host_log_level_roundtrip_legacy_compat_and_unknown_fallback() {
    assert!(!HostLogLevel::Off.is_elevated());
    assert!(!HostLogLevel::Error.is_elevated());
    assert!(!HostLogLevel::Warn.is_elevated());
    assert!(!HostLogLevel::Info.is_elevated());
    assert!(HostLogLevel::Debug.is_elevated());
    assert!(HostLogLevel::Trace.is_elevated());
    assert!(!HostLogLevel::Unknown.is_elevated());

    for (level, expected_str) in [
        (HostLogLevel::Off, "off"),
        (HostLogLevel::Error, "error"),
        (HostLogLevel::Warn, "warn"),
        (HostLogLevel::Info, "info"),
        (HostLogLevel::Debug, "debug"),
        (HostLogLevel::Trace, "trace"),
    ] {
        assert_eq!(level.as_str(), expected_str);
        let status = HostStatusSnapshot {
            node_id: "node-log".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions: 1,
            remote_gateway_enabled: false,
            identity_fingerprint: None,
            key_protection: KeyProtectionLevel::Unknown,
            trust_tampered_count: 0,
            remote_listen_addr: None,
            remote_tls_spki_fingerprint: None,
            effective_log_level: level,
            log_level_elevated: level.is_elevated(),
        };
        let json_val = serde_json::to_value(&status).expect("序列化 HostStatusSnapshot");
        assert_eq!(json_val["effectiveLogLevel"], expected_str);
        assert_eq!(json_val["logLevelElevated"], level.is_elevated());
        let decoded_status: HostStatusSnapshot =
            serde_json::from_value(json_val).expect("反序列化 HostStatusSnapshot");
        assert_eq!(decoded_status, status);

        let doctor = HostDoctorSummary {
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            data_dir_ok: true,
            path_entries_count: 4,
            keyring_available: true,
            key_protection: KeyProtectionLevel::OsProtectedUserStore,
            key_degraded: false,
            identity_fingerprint: None,
            trust_tampered_count: 0,
            harnesses: Vec::new(),
            effective_log_level: level,
            log_level_elevated: level.is_elevated(),
        };
        let doc_val = serde_json::to_value(&doctor).expect("序列化 HostDoctorSummary");
        assert_eq!(doc_val["effectiveLogLevel"], expected_str);
        assert_eq!(doc_val["logLevelElevated"], level.is_elevated());
        let decoded_doc: HostDoctorSummary =
            serde_json::from_value(doc_val).expect("反序列化 HostDoctorSummary");
        assert_eq!(decoded_doc, doctor);
    }

    // 省略新字段的旧版 JSON 样本默认解析为 Info / false。
    let legacy_status: HostStatusSnapshot = serde_json::from_str(
        r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
    )
    .expect("旧版 HostStatusSnapshot 兼容解析");
    assert_eq!(legacy_status.effective_log_level, HostLogLevel::Info);
    assert!(!legacy_status.log_level_elevated);

    let legacy_doctor: HostDoctorSummary = serde_json::from_str(
        r#"{"os":"windows","arch":"x86_64","dataDirOk":true,"pathEntriesCount":5,"keyringAvailable":true}"#,
    )
    .expect("旧版 HostDoctorSummary 兼容解析");
    assert_eq!(legacy_doctor.effective_log_level, HostLogLevel::Info);
    assert!(!legacy_doctor.log_level_elevated);

    // 未知日志级别字符串前向兼容收口至 Unknown。
    let future_status: HostStatusSnapshot = serde_json::from_str(
        r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false,"effectiveLogLevel":"future_verbose","logLevelElevated":false}"#,
    )
    .expect("未知日志级别应收口至 Unknown");
    assert_eq!(future_status.effective_log_level, HostLogLevel::Unknown);
    assert!(!future_status.log_level_elevated);
}

#[test]
#[allow(clippy::too_many_lines)]
fn prot_046_capabilities_boundaries_and_session_options_contract() {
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
        models: vec!["m-1".to_owned()],
        default_model: Some("m-1".to_owned()),
        permission_modes: vec![],
        default_permission_mode: None,
        supports_interactive_approval: true,
        supports_elicitation: true,
        supports_native_resume: true,
        supports_external_sessions: true,
        supports_external_preview: true,
        supports_image_attachments: true,
        option_descriptors: vec![
            SessionOptionDescriptorWire {
                key: "thinking_budget".to_owned(),
                label: "思考预算".to_owned(),
                scope: SessionOptionScopeWire::Session,
                description: Some("控制推演配额".to_owned()),
                choices: vec![
                    SessionOptionChoiceWire {
                        value: "low".to_owned(),
                        label: "低".to_owned(),
                        description: None,
                    },
                    SessionOptionChoiceWire {
                        value: "high".to_owned(),
                        label: "高".to_owned(),
                        description: Some("深度分析".to_owned()),
                    },
                ],
                default_value: Some("low".to_owned()),
            },
            SessionOptionDescriptorWire {
                key: "turn_tag".to_owned(),
                label: "单轮标记".to_owned(),
                scope: SessionOptionScopeWire::Turn,
                description: None,
                choices: vec![],
                default_value: None,
            },
        ],
    };

    let caps_json = serde_json::to_string(&caps).expect("序列化完整 HarnessCapabilities");
    let caps_decoded: HarnessCapabilities =
        serde_json::from_str(&caps_json).expect("反序列化完整 HarnessCapabilities");
    assert_eq!(caps_decoded, caps);

    // 省略所有新增字段的旧版 v1 JSON 样本向后兼容且 6 布尔位默认 false
    let legacy_caps: HarnessCapabilities = serde_json::from_str(
        r#"{"driverTrack":"standard_acp","supportsEffort":false,"supportedEfforts":[],"supportsSteer":false,"supportsFork":false,"supportsRevert":false,"supportsReview":false,"supportsStructuredDiff":false,"supportsUsageTelemetry":false,"models":[],"permissionModes":[]}"#,
    )
    .expect("旧版 HarnessCapabilities 兼容解析");
    assert!(!legacy_caps.supports_interactive_approval);
    assert!(!legacy_caps.supports_elicitation);
    assert!(!legacy_caps.supports_native_resume);
    assert!(!legacy_caps.supports_external_sessions);
    assert!(!legacy_caps.supports_external_preview);
    assert!(!legacy_caps.supports_image_attachments);
    assert!(legacy_caps.option_descriptors.is_empty());

    // 开放枚举 SessionOptionScopeWire 未知作用域降级为 Unknown
    let future_desc: SessionOptionDescriptorWire = serde_json::from_str(
        r#"{"key":"x_opt","label":"未知作用域","scope":"future_scope_v2","choices":[]}"#,
    )
    .expect("未知作用域描述解析");
    assert_eq!(future_desc.scope, SessionOptionScopeWire::Unknown);

    let mut sess_opts = BTreeMap::new();
    sess_opts.insert(
        "thinking_budget".to_owned(),
        "SECRET_OPTION_TOKEN_498_SESS".to_owned(),
    );
    let mut turn_opts = BTreeMap::new();
    turn_opts.insert(
        "turn_tag".to_owned(),
        "SECRET_OPTION_TOKEN_498_TURN".to_owned(),
    );

    let create = SessionCreateParams {
        workspace_path: "/ws/secret_path".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("secret_title".to_owned()),
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: sess_opts.clone(),
    };
    let update = SessionConfigUpdateParams {
        session_id: "s-1".to_owned(),
        model: None,
        permission_mode: None,
        session_options: sess_opts.clone(),
    };
    let prompt = SessionPromptParams {
        session_id: "s-1".to_owned(),
        text: "SECRET_PROMPT_BODY_498".to_owned(),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: turn_opts.clone(),
    };
    let ext_prompt = ExternalSessionPromptParams {
        workspace_path: "/ws/secret_path".to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: "nat-1".to_owned(),
        title: Some("secret_title".to_owned()),
        text: Some("SECRET_EXT_PROMPT_498".to_owned()),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: turn_opts,
    };
    let summary = SessionSummary {
        session_id: "s-1".to_owned(),
        workspace_path: "/ws/secret_path".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("secret_title".to_owned()),
        generation: g1(),
        is_running: false,
        pending_approvals: 0,
        queued_inputs: 0,
        archived: false,
        capabilities: caps,
        model: None,
        permission_mode: None,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        idle_warning: None,
        session_options: sess_opts,
    };

    for dbg in [
        format!("{create:?}"),
        format!("{update:?}"),
        format!("{prompt:?}"),
        format!("{ext_prompt:?}"),
        format!("{summary:?}"),
    ] {
        assert!(!dbg.contains("SECRET_OPTION_TOKEN_498"));
        assert!(!dbg.contains("SECRET_PROMPT_BODY_498"));
        assert!(!dbg.contains("SECRET_EXT_PROMPT_498"));
        assert!(dbg.contains("[REDACTED; 1 entries]"));
    }

    // 空 sessionOptions/turnOptions 序列化时省略，旧版 JSON 缺失对应键可反序列化为空映射
    let empty_create = SessionCreateParams {
        workspace_path: "/ws/a".to_owned(),
        harness_id: "codex".to_owned(),
        title: None,
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: BTreeMap::new(),
    };
    let empty_create_json = serde_json::to_value(&empty_create).expect("序列化空创建参数");
    assert!(empty_create_json.get("sessionOptions").is_none());

    let legacy_prompt: SessionPromptParams =
        serde_json::from_str(r#"{"sessionId":"s1","text":"hi","attachmentBlobIds":[]}"#)
            .expect("旧版 SessionPromptParams 反序列化");
    assert!(legacy_prompt.turn_options.is_empty());

    let empty_prompt_json = serde_json::to_value(&legacy_prompt).expect("序列化空 turnOptions");
    assert!(empty_prompt_json.get("turnOptions").is_none());

    // codec 往返校验
    let frame = ClientFrame::Command {
        request_id: "req-498".to_owned(),
        command: CommandPayload::SessionConfigUpdate(update),
    };
    let encoded = crate::codec::encode_frame_bytes(&frame).expect("编码带 sessionOptions 的帧");
    let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(&encoded))
        .expect("解码带 sessionOptions 的帧");
    assert_eq!(decoded, frame);

    // 显式 null 拒收校验（F-PRE-01）
    let null_err = serde_json::from_str::<SessionConfigUpdateParams>(
        r#"{"sessionId":"s1","sessionOptions":null}"#,
    );
    assert!(null_err.is_err(), "显式 null 不得误解为 BTreeMap");

    // crates/protocol/Cargo.toml 零新增外部运行时依赖
    let manifest = std::fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
    )
    .expect("读取 crates/protocol/Cargo.toml");
    assert!(!manifest.contains("tokio"));
    assert!(!manifest.contains("reqwest"));
}
