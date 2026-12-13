use super::*;

#[test]
fn prot_014_device_trust_contracts_roundtrip_compat_and_redaction() {
    assert_prot_014_roundtrip();
    assert_prot_014_compat_and_redaction();
}

fn assert_prot_014_roundtrip() {
    let commands = vec![
        CommandPayload::DeviceList(EmptyCommandParams {}),
        CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-phone-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAAAA".to_owned(),
        }),
        CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "dev-phone-1".to_owned(),
        }),
    ];
    for cmd in &commands {
        let encoded = serde_json::to_string(cmd).unwrap_or_else(|e| panic!("{e}"));
        let decoded: CommandPayload =
            serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&decoded, cmd);
    }
    let approve_val = serde_json::to_value(&commands[1]).unwrap_or_default();
    assert_eq!(approve_val["action"], "device_approve");
    assert_eq!(approve_val["payload"]["deviceId"], "dev-phone-1");
    assert_eq!(approve_val["payload"]["role"], "client");
    assert!(approve_val["payload"]["publicKeyB64"].is_string());

    let responses = vec![
        CommandResponse::DeviceList(DeviceListResult {
            devices: vec![PairedDeviceSummary {
                device_id: "dev-phone-1".to_owned(),
                role: RemotePeerRole::Client,
                revoked: false,
                auth_generation: 1,
                public_key_fingerprint: Some("ab".repeat(32)),
                push_target_configured: None,
                push_binding_notifier_id: None,
                bound_push_target_count: None,
            }],
            tampered_record_count: 2,
        }),
        CommandResponse::DeviceApprove(PairedDeviceSummary {
            device_id: "dev-phone-1".to_owned(),
            role: RemotePeerRole::Client,
            revoked: false,
            auth_generation: 2,
            public_key_fingerprint: Some("cd".repeat(32)),
            push_target_configured: None,
            push_binding_notifier_id: None,
            bound_push_target_count: None,
        }),
        CommandResponse::DeviceRevoke(DeviceRevokeResult {
            device_id: "dev-phone-1".to_owned(),
            revoked: true,
            auth_generation: Some(3),
        }),
    ];
    for resp in &responses {
        let outcome = CommandOutcome::Ok {
            response: resp.clone(),
        };
        let encoded = serde_json::to_string(&outcome).unwrap_or_else(|e| panic!("{e}"));
        let decoded: CommandOutcome =
            serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, outcome);
    }
}

fn assert_prot_014_compat_and_redaction() {
    // 2. 缺失新字段的旧版 v1 HostStatusSnapshot / HostDoctorSummary / PairedDeviceSummary 兼容反序列化。
    let legacy_status: HostStatusSnapshot = serde_json::from_str(
        r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_status.identity_fingerprint, None);
    assert_eq!(legacy_status.key_protection, KeyProtectionLevel::Unknown);
    assert_eq!(legacy_status.trust_tampered_count, 0);

    let legacy_doctor: HostDoctorSummary = serde_json::from_str(
        r#"{"os":"linux","arch":"x86_64","dataDirOk":true,"pathEntriesCount":4,"keyringAvailable":false}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_doctor.key_protection, KeyProtectionLevel::Unknown);
    assert!(!legacy_doctor.key_degraded);
    assert_eq!(legacy_doctor.identity_fingerprint, None);
    assert_eq!(legacy_doctor.trust_tampered_count, 0);

    let future_protection_status: HostStatusSnapshot = serde_json::from_str(
        r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false,"keyProtection":"future_enclave_v9","trustTamperedCount":1}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        future_protection_status.key_protection,
        KeyProtectionLevel::Unknown
    );
    assert_eq!(future_protection_status.trust_tampered_count, 1);

    // 3. 非法指令与未知枚举安全校验。
    assert!(
        serde_json::from_str::<CommandPayload>(r#"{"action":"device_unknown","payload":{}}"#)
            .is_err()
    );
    let unknown_role_cmd: CommandPayload = serde_json::from_str(
        r#"{"action":"device_approve","payload":{"deviceId":"d1","role":"unknown_role","publicKeyB64":"AAAA"}}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        unknown_role_cmd,
        CommandPayload::DeviceApprove(DeviceApproveParams {
            role: RemotePeerRole::Unknown,
            ..
        })
    ));

    // 4. DeviceAssertion Debug 强制脱敏。
    let assertion = DeviceAssertion {
        device_id: "dev-1".to_owned(),
        compact_jws: "eyJhbGciOiJFUzI1NiJ9.SECRET_JWS_TOKEN.sig".to_owned(),
    };
    let dbg = format!("{assertion:?}");
    assert!(dbg.contains("dev-1"));
    assert!(dbg.contains("[REDACTED]"));
    assert!(!dbg.contains("SECRET_JWS_TOKEN"));

    // 5. 核查 crates/protocol/Cargo.toml 保持零新增外部运行时依赖。
    let cargo_toml =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap_or_default();
    assert!(cargo_toml.contains("serde.workspace = true"));
    assert!(cargo_toml.contains("serde_json.workspace = true"));
    assert!(!cargo_toml.contains("p256"));
    assert!(!cargo_toml.contains("tokio"));
    assert!(!cargo_toml.contains("rusqlite"));
}

#[test]
fn prot_016_remote_gateway_and_pairing_contracts_roundtrip_compat_and_redaction() {
    assert_prot_016_commands_and_responses();
    assert_prot_016_compat_unknown_and_redaction();
}

fn assert_prot_016_commands_and_responses() {
    assert_prot_016_commands();
    assert_prot_016_responses();
}

fn assert_prot_016_commands() {
    let commands = vec![
        (
            "remote_status",
            CommandPayload::RemoteStatus(EmptyCommandParams {}),
        ),
        (
            "remote_enable",
            CommandPayload::RemoteEnable(RemoteEnableParams::default()),
        ),
        (
            "remote_enable",
            CommandPayload::RemoteEnable(RemoteEnableParams {
                listen_addr: Some("127.0.0.1:8443".to_owned()),
                tls_cert_pem_path: Some("/etc/auriga/cert.pem".to_owned()),
                tls_key_pem_path: Some("/etc/auriga/key.pem".to_owned()),
            }),
        ),
        (
            "remote_disable",
            CommandPayload::RemoteDisable(EmptyCommandParams {}),
        ),
        (
            "remote_pairing_code",
            CommandPayload::RemotePairingCode(RemotePairingCodeParams::default()),
        ),
        (
            "remote_pairing_code",
            CommandPayload::RemotePairingCode(RemotePairingCodeParams {
                advertise_url: Some("https://127.0.0.1:8443".to_owned()),
                ttl_seconds: Some(300),
            }),
        ),
        (
            "pairing_requests_list",
            CommandPayload::PairingRequestsList(EmptyCommandParams {}),
        ),
        (
            "pairing_request_decide",
            CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                request_id: "preq_01".to_owned(),
                approve: true,
                granted_role: None,
            }),
        ),
    ];

    for (expected_action, cmd) in &commands {
        let frame = ClientFrame::Command {
            request_id: "req-prot-016".to_owned(),
            command: cmd.clone(),
        };
        let json_val = serde_json::to_value(&frame).unwrap_or_default();
        assert_eq!(json_val["command"]["action"], *expected_action);
        assert!(json_val.get("durability").is_none());
        assert!(json_val.get("controlEpoch").is_none());

        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded: ClientFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    // 校验全缺省 `{}` payload 反序列化。
    let min_enable: CommandPayload =
        serde_json::from_str(r#"{"action":"remote_enable","payload":{}}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        min_enable,
        CommandPayload::RemoteEnable(RemoteEnableParams::default())
    );
    let min_pair: CommandPayload =
        serde_json::from_str(r#"{"action":"remote_pairing_code","payload":{}}"#)
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        min_pair,
        CommandPayload::RemotePairingCode(RemotePairingCodeParams::default())
    );
}

fn assert_prot_016_responses() {
    let status_res = RemoteGatewayStatusResult {
        enabled: true,
        listen_addr: Some("127.0.0.1:8443".to_owned()),
        tls_mode: Some(RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned),
        tls_spki_fingerprint: Some("ab".repeat(32)),
        active_remote_connections: 2,
        active_pairing_windows: 1,
    };
    let pending_summary = PendingPairingRequestSummary {
        request_id: "preq_01".to_owned(),
        device_id: "dev-phone-2".to_owned(),
        role: RemotePeerRole::Client,
        public_key_fingerprint: "cd".repeat(32),
        status: PairingRequestStatusWire::Pending,
        created_at_ms: 1_796_400_000_000,
        expires_at_ms: 1_796_400_300_000,
    };
    let summary_json = serde_json::to_value(&pending_summary).unwrap_or_default();
    assert!(summary_json.get("pollToken").is_none());
    assert!(summary_json.get("pairingToken").is_none());

    let responses = vec![
        (
            "remote_status",
            CommandResponse::RemoteStatus(status_res.clone()),
        ),
        (
            "remote_enable",
            CommandResponse::RemoteEnable(status_res.clone()),
        ),
        (
            "remote_disable",
            CommandResponse::RemoteDisable(RemoteGatewayStatusResult {
                enabled: false,
                listen_addr: None,
                tls_mode: None,
                tls_spki_fingerprint: None,
                active_remote_connections: 0,
                active_pairing_windows: 0,
            }),
        ),
        (
            "remote_pairing_code",
            CommandResponse::RemotePairingCode(RemotePairingCodeResult {
                pairing_code: "auriga-pair:v1:SECRET_CODE".to_owned(),
                pairing_token: "SECRET_TOKEN_1234".to_owned(),
                advertise_url: "https://127.0.0.1:8443".to_owned(),
                node_id: "node_01".to_owned(),
                tls_spki_fingerprint: "ab".repeat(32),
                expires_at_ms: 1_796_400_300_000,
            }),
        ),
        (
            "pairing_requests_list",
            CommandResponse::PairingRequestsList(PairingRequestsListResult {
                requests: vec![pending_summary],
            }),
        ),
        (
            "pairing_request_decide",
            CommandResponse::PairingRequestDecide(PairingRequestDecidedResult {
                request_id: "preq_01".to_owned(),
                status: PairingRequestStatusWire::Approved,
                approved_device: Some(PairedDeviceSummary {
                    device_id: "dev-phone-2".to_owned(),
                    role: RemotePeerRole::Client,
                    revoked: false,
                    auth_generation: 1,
                    public_key_fingerprint: Some("cd".repeat(32)),
                    push_target_configured: None,
                    push_binding_notifier_id: None,
                    bound_push_target_count: None,
                }),
            }),
        ),
        (
            "pairing_request_decide",
            CommandResponse::PairingRequestDecide(PairingRequestDecidedResult {
                request_id: "preq_02".to_owned(),
                status: PairingRequestStatusWire::Rejected,
                approved_device: None,
            }),
        ),
    ];

    for (expected_action, resp) in responses {
        let frame = ServerFrame::CommandResult {
            request_id: "req-prot-016".to_owned(),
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

fn assert_prot_016_compat_unknown_and_redaction() {
    // 1. 缺失 remoteListenAddr / remoteTlsSpkiFingerprint 的旧版 HostStatusSnapshot 兼容解析。
    let legacy_status: HostStatusSnapshot = serde_json::from_str(
        r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_status.remote_listen_addr, None);
    assert_eq!(legacy_status.remote_tls_spki_fingerprint, None);

    // 2. 未知枚举值平滑收口至 Unknown。
    let future_status: RemoteGatewayStatusResult = serde_json::from_str(
        r#"{"enabled":true,"tlsMode":"future_tls_mode","activeRemoteConnections":0,"activePairingWindows":0}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        future_status.tls_mode,
        Some(RemoteTlsProvisioningModeWire::Unknown)
    );

    let future_req: PendingPairingRequestSummary = serde_json::from_str(
        r#"{"requestId":"r1","deviceId":"d1","role":"client","publicKeyFingerprint":"aa","status":"future_pairing_status","createdAtMs":1,"expiresAtMs":2}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(future_req.status, PairingRequestStatusWire::Unknown);

    // 3. RemotePairingCodeResult Debug 强制脱敏。
    let code_res = RemotePairingCodeResult {
        pairing_code: "auriga-pair:v1:SECRET_CODE".to_owned(),
        pairing_token: "SECRET_TOKEN_1234".to_owned(),
        advertise_url: "https://127.0.0.1:8443".to_owned(),
        node_id: "node_01".to_owned(),
        tls_spki_fingerprint: "ab".repeat(32),
        expires_at_ms: 1_796_400_300_000,
    };
    let dbg = format!("{code_res:?}");
    assert!(dbg.contains("[REDACTED]"));
    assert!(!dbg.contains("SECRET_CODE"));
    assert!(!dbg.contains("SECRET_TOKEN_1234"));

    // 4. auriga-protocol 零新增外部运行时依赖。
    let cargo_toml =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap_or_default();
    assert!(cargo_toml.contains("serde.workspace = true"));
    assert!(cargo_toml.contains("serde_json.workspace = true"));
    assert!(!cargo_toml.contains("rustls"));
    assert!(!cargo_toml.contains("tokio"));
    assert!(!cargo_toml.contains("hpke"));
}

fn assert_prot_022_frame_roundtrips() {
    let secret_pubkey = "BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988".to_owned();
    let reg_params = PushTargetRegisterParams {
        notifier_device_id: "notifier-1".to_owned(),
        hpke_public_key_b64: secret_pubkey.clone(),
    };
    let reg_dbg = format!("{reg_params:?}");
    assert!(reg_dbg.contains("[REDACTED]"));
    assert!(!reg_dbg.contains(&secret_pubkey));

    let client_frames = vec![
        ClientFrame::Command {
            request_id: "req-pt-reg".to_owned(),
            command: CommandPayload::PushTargetRegister(reg_params),
        },
        ClientFrame::Command {
            request_id: "req-pt-unreg".to_owned(),
            command: CommandPayload::PushTargetUnregister(EmptyCommandParams {}),
        },
    ];
    for frame in &client_frames {
        let val = serde_json::to_value(frame).unwrap_or_default();
        assert!(val["command"]["payload"].get("clientDeviceId").is_none());
        let encoded = crate::codec::encode_frame_bytes(frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ClientFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&decoded, frame);
    }

    let server_frames = vec![
        ServerFrame::CommandResult {
            request_id: "req-pt-reg".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::PushTargetRegister(PushTargetRegisteredResult {
                    push_target_id: "pt_00112233445566778899aabbccddeeff".to_owned(),
                    notifier_device_id: "notifier-1".to_owned(),
                    updated_at_ms: 1_796_400_500_000,
                }),
            },
        },
        ServerFrame::CommandResult {
            request_id: "req-pt-unreg-1".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::PushTargetUnregister(PushTargetUnregisteredResult {
                    removed: true,
                    push_target_id: Some("pt_00112233445566778899aabbccddeeff".to_owned()),
                }),
            },
        },
        ServerFrame::CommandResult {
            request_id: "req-pt-unreg-2".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::PushTargetUnregister(PushTargetUnregisteredResult {
                    removed: false,
                    push_target_id: None,
                }),
            },
        },
        ServerFrame::WatchUpdate {
            subscription_id: "sub-ad".to_owned(),
            revision: 2,
            state: WatchState::AttentionDigest(vec![AttentionDigestEnvelope {
                push_target_id: "pt_00112233445566778899aabbccddeeff".to_owned(),
                notification_id: "notif-42".to_owned(),
                revision: 42,
                urgency: AttentionUrgency::Alert,
                ciphertext: "A".repeat(450),
            }]),
        },
    ];
    for frame in &server_frames {
        let encoded = crate::codec::encode_frame_bytes(frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&decoded, frame);
    }
}

fn assert_prot_022_compat_and_rejects() {
    let plaintext_full = AttentionDigestPlaintext {
        schema_version: 1,
        pending_approval_count: 2,
        failed_run_count: 1,
        pending_approval_ids: vec!["appr-1".to_owned(), "appr-2".to_owned()],
        session_ids: vec!["sess-1".to_owned()],
        generated_at_ms: 1_796_400_600_000,
    };
    let pt_full_json = serde_json::to_string(&plaintext_full).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<AttentionDigestPlaintext>(&pt_full_json).ok(),
        Some(plaintext_full)
    );
    let plaintext_empty = AttentionDigestPlaintext {
        schema_version: 1,
        pending_approval_count: 0,
        failed_run_count: 0,
        pending_approval_ids: Vec::new(),
        session_ids: Vec::new(),
        generated_at_ms: 1_796_400_700_000,
    };
    let pt_empty_val = serde_json::to_value(&plaintext_empty).unwrap_or_default();
    assert!(pt_empty_val.get("pendingApprovalIds").is_none());
    assert!(pt_empty_val.get("sessionIds").is_none());

    let legacy_env: AttentionDigestEnvelope = serde_json::from_str(
        r#"{"pushTargetId":"pt_1","notificationId":"n1","urgency":"silent","ciphertext":"AAAA"}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_env.revision, 0);

    let legacy_dev: PairedDeviceSummary = serde_json::from_str(
        r#"{"deviceId":"dev-1","role":"client","revoked":false,"authGeneration":1}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(legacy_dev.push_target_configured, None);
    assert_eq!(legacy_dev.push_binding_notifier_id, None);
    assert_eq!(legacy_dev.bound_push_target_count, None);

    let summary_with_binding = PairedDeviceSummary {
        device_id: "dev-client".to_owned(),
        role: RemotePeerRole::Client,
        revoked: false,
        auth_generation: 1,
        public_key_fingerprint: Some("ab".repeat(32)),
        push_target_configured: Some(true),
        push_binding_notifier_id: Some("notifier-1".to_owned()),
        bound_push_target_count: None,
    };
    let summary_val = serde_json::to_value(&summary_with_binding).unwrap_or_default();
    assert!(summary_val.get("hpkePublicKeyB64").is_none());
    assert!(summary_val.get("pushTargetId").is_none());

    for invalid in [
        r#"{"action":"push_target_register","payload":{"notifierDeviceId":"n1"}}"#,
        r#"{"action":"push_target_register","payload":{"hpkePublicKeyB64":"AAAA"}}"#,
        r#"{"action":"push_target_unregister","payload":123}"#,
        r#"{"action":"push_target_unknown","payload":{}}"#,
    ] {
        assert!(serde_json::from_str::<CommandPayload>(invalid).is_err());
    }
}

#[test]
fn prot_022_push_target_binding_and_attention_plaintext_contracts_and_compat() {
    assert_eq!(FEATURE_ATTENTION_DIGEST_HPKE_V1, "attention_digest_hpke_v1");
    assert_eq!(FEATURE_PUSH_TARGET_BINDING_V1, "push_target_binding_v1");
    assert_prot_022_frame_roundtrips();
    assert_prot_022_compat_and_rejects();
}
