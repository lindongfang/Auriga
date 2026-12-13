use super::*;

#[test]
#[allow(clippy::too_many_lines)]
fn prot_018_storage_ops_contracts_roundtrip_compat_and_unknown_fallback() {
    let commands = vec![
        (
            "storage_stats",
            CommandPayload::StorageStats(EmptyCommandParams {}),
        ),
        (
            "storage_compact_cold",
            CommandPayload::StorageCompactCold(StorageCompactColdParams::default()),
        ),
        (
            "storage_compact_cold",
            CommandPayload::StorageCompactCold(StorageCompactColdParams {
                archived_min_age_days: Some(30),
                subagent_min_age_days: Some(7),
            }),
        ),
    ];

    for (expected_action, cmd) in &commands {
        let frame = ClientFrame::Command {
            request_id: "req-prot-018".to_owned(),
            command: cmd.clone(),
        };
        let json_val = serde_json::to_value(&frame).unwrap_or_default();
        assert_eq!(json_val["command"]["action"], *expected_action);
        assert!(json_val.get("durability").is_none());
        assert!(json_val.get("controlEpoch").is_none());

        let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ClientFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    // 全缺省 `{}` 反序列化
    let min_compact: CommandPayload =
        serde_json::from_str(r#"{"action":"storage_compact_cold","payload":{}}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        min_compact,
        CommandPayload::StorageCompactCold(StorageCompactColdParams::default())
    );

    let stats_res = StorageStatsResult {
        control_db_bytes: 1024,
        transcript_db_bytes: 65536,
        transcript_wal_bytes: 4096,
        transcript_used_bytes: 49152,
        transcript_freelist_bytes: 16384,
        transcript_freelist_pages: 4,
        transcript_page_count: 16,
        transcript_page_size: 4096,
        subagent_events_bytes: 20480,
        subagent_share_bps: 3200,
        blobs_total_bytes: 12000,
        blobs_attachments_bytes: 2000,
        blobs_inline_media_bytes: 4000,
        blobs_offloaded_text_bytes: 5000,
        blobs_ephemeral_bytes: 1000,
        auriga_managed_total_bytes: 82656,
        disk_available_bytes: Some(100_000_000_000),
        native_harness_dirs: vec![
            NativeHarnessStorageRef {
                harness_id: "codex".to_owned(),
                display_path: Some("~/.codex".to_owned()),
                byte_len: 10240,
                file_count: 12,
                truncated: false,
            },
            NativeHarnessStorageRef {
                harness_id: "pi".to_owned(),
                display_path: None,
                byte_len: 4096,
                file_count: 500,
                truncated: true,
            },
        ],
        soft_warnings: vec![
            StorageSoftWarning {
                kind: StorageSoftWarningKind::SnapshotExceedsSoftLimit,
                threshold_bytes: 10_737_418_240,
                actual_bytes: 12_000_000_000,
                message: "快照占用超出软水位".to_owned(),
            },
            StorageSoftWarning {
                kind: StorageSoftWarningKind::DiskLowSpace,
                threshold_bytes: 5_368_709_120,
                actual_bytes: 1_000_000_000,
                message: "磁盘剩余空间偏低".to_owned(),
            },
        ],
        eligible_archived_sessions: 3,
        eligible_settled_subagents: 5,
        already_compacted_items: 42,
        auto_compact_enabled: true,
    };
    let compact_res = StorageCompactColdResult {
        compacted_items: 18,
        compacted_sessions: 2,
        compacted_subagents: 4,
        freed_logical_bytes: 524_288,
        freed_blob_bytes: 131_072,
        freed_blob_files: 6,
        skipped_active_sessions: 1,
        vacuum_reclaimed_pages: 12,
    };

    for (expected_action, resp) in [
        ("storage_stats", CommandResponse::StorageStats(stats_res)),
        (
            "storage_compact_cold",
            CommandResponse::StorageCompactCold(compact_res),
        ),
    ] {
        let frame = ServerFrame::CommandResult {
            request_id: "req-prot-018".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let json_val = serde_json::to_value(&frame).unwrap_or_default();
        assert_eq!(json_val["outcome"]["response"]["action"], expected_action);

        let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    // 旧版省略 compactedAtMs / payloadRawBytes 的 TimelineHistoryItem 兼容解码
    let legacy_hist_item: TimelineHistoryItem = serde_json::from_str(
        r#"{
          "stamp":{"generation":"tg1_00000000000000a1_0000000000000001","eventSeq":1,"anchorSeq":1},
          "turnIndex":0,
          "itemKey":"k1",
          "kind":"tool_call",
          "mergeMode":"append",
          "isComplete":true,
          "text":"legacy-item"
        }"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_hist_item.compacted_at_ms, None);
    assert_eq!(legacy_hist_item.payload_raw_bytes, None);

    // 未知未来软水位枚举兜底
    let future_warning: StorageSoftWarning = serde_json::from_str(
        r#"{"kind":"future_storage_warning","thresholdBytes":100,"actualBytes":200,"message":"future"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_warning.kind, StorageSoftWarningKind::Unknown);

    // 零新增外部运行时依赖守卫
    let cargo_toml =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap_or_default();
    assert!(!cargo_toml.contains("rusqlite"));
    assert!(!cargo_toml.contains("tokio"));
    assert!(!cargo_toml.contains("zstd"));
}

#[test]
fn prot_020_harness_guardrail_contracts_roundtrip_and_compat() {
    assert_prot_020_commands();
    assert_prot_020_responses();
    assert_prot_020_error_categories();
    assert_prot_020_enum_compat_and_legacy_doctor();
}

fn assert_prot_020_commands() {
    let commands = vec![
        (
            "harness_config_list",
            CommandPayload::HarnessConfigList(EmptyCommandParams {}),
        ),
        (
            "harness_config_update",
            CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some("/opt/google/agy".to_owned()),
                default_permission_mode: Some("ask".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            }),
        ),
    ];

    for (expected_action, cmd) in &commands {
        let frame = ClientFrame::Command {
            request_id: "req-prot-020".to_owned(),
            command: cmd.clone(),
        };
        let json_val = serde_json::to_value(&frame).unwrap_or_default();
        assert_eq!(json_val["command"]["action"], *expected_action);

        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded: ClientFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
}

fn assert_prot_020_responses() {
    let item = HarnessRuntimeConfigItem {
        harness_id: "agy".to_owned(),
        enabled: true,
        custom_program: Some("/opt/google/agy".to_owned()),
        detected_program: Some("/usr/local/bin/agy".to_owned()),
        default_permission_mode: Some("ask".to_owned()),
        capabilities: HarnessCapabilities::default(),
        display_name: None,
        custom_args: Vec::new(),
        source: None,
        removable: false,
    };
    let doctor = HostDoctorSummary {
        os: "linux".to_owned(),
        arch: "x86_64".to_owned(),
        data_dir_ok: true,
        path_entries_count: 8,
        keyring_available: true,
        key_protection: KeyProtectionLevel::OsProtectedUserStore,
        key_degraded: false,
        identity_fingerprint: Some("ab".repeat(32)),
        trust_tampered_count: 0,
        harnesses: vec![HarnessDoctorEntry {
            harness_id: "agy".to_owned(),
            enabled: true,
            binary_found: true,
            binary_path: Some("/usr/local/bin/agy".to_owned()),
            acp_probe_ok: Some(false),
            version_summary: Some("agy 2.0".to_owned()),
            capabilities: HarnessCapabilities::default(),
        }],
        effective_log_level: HostLogLevel::Info,
        log_level_elevated: false,
    };
    let responses = vec![
        (
            "harness_config_list",
            CommandResponse::HarnessConfigList(HarnessConfigListResult {
                harnesses: vec![item.clone()],
                available_catalog: Vec::new(),
            }),
        ),
        (
            "harness_config_update",
            CommandResponse::HarnessConfigUpdate(item),
        ),
        ("host_doctor", CommandResponse::HostDoctor(doctor)),
    ];
    for (expected_action, resp) in responses {
        let frame = ServerFrame::CommandResult {
            request_id: "req-prot-020".to_owned(),
            outcome: CommandOutcome::Ok { response: resp },
        };
        let json_val = serde_json::to_value(&frame).unwrap_or_default();
        assert_eq!(json_val["outcome"]["response"]["action"], expected_action);

        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
}

fn assert_prot_020_error_categories() {
    for cat in [
        ContractErrorCategory::HarnessAuthRequired,
        ContractErrorCategory::HarnessTosRestricted,
        ContractErrorCategory::HarnessQuotaExhausted,
    ] {
        let frame = ServerFrame::CommandResult {
            request_id: "req-prot-020-err".to_owned(),
            outcome: CommandOutcome::Err {
                category: cat,
                message: "guardrail".to_owned(),
            },
        };
        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }
}

fn assert_prot_020_enum_compat_and_legacy_doctor() {
    let legacy_doctor: HostDoctorSummary = serde_json::from_str(
        r#"{"os":"windows","arch":"x86_64","dataDirOk":true,"pathEntriesCount":5,"keyringAvailable":true}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(legacy_doctor.harnesses.is_empty());

    let min_update: HarnessConfigUpdateParams =
        serde_json::from_str(r#"{"harnessId":"agy","enabled":true,"maxConcurrentProcesses":2}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(min_update.custom_program, None);
    assert_eq!(min_update.default_permission_mode, None);

    let future_item: HarnessRuntimeConfigItem = serde_json::from_str(
        r#"{"harnessId":"agy","enabled":true,"maxConcurrentProcesses":2,"futureField":"ignored"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_item.harness_id, "agy");
    assert!(future_item.enabled);
    assert_eq!(future_item.default_permission_mode, None);

    let min_update_json = serde_json::to_value(&min_update).unwrap_or_default();
    assert!(min_update_json.get("defaultPermissionMode").is_none());

    let future_cat: ContractErrorCategory =
        serde_json::from_str(r#""future_harness_err""#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_cat, ContractErrorCategory::Unknown);
}
