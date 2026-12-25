//! Milestone 4-1 全链路集成测试：`auriga-platform::keyvault`、持久化签名信任账本、
//! 1A ES256 JWS 核验器、2A `auri device` 配对确认、主动吊销断连及零秘文泄漏校验。

mod support;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::backup::{
    RestoreIdentityMode, create_offline_backup, create_online_backup,
    restore_backup_with_policy_and_terminal, verify_backup,
};
use auriga_node::test_support::control_port::{ControlStore, SessionRecord, WorkspaceRecord};
use auriga_node::test_support::device_cli::{
    DeviceApproveRequest, approve_device_offline_locked, approve_device_with_policy_and_terminal,
    list_devices, revoke_device_with_policy,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::keyvault_adapter::{
    build_keyvault_policy, resolve_allow_linux_keyfile_fallback,
    resolve_allow_linux_keyfile_fallback_with_env,
};
use auriga_node::test_support::logging::{
    RotatingLogConfig, RotatingLogWriter, redact_sensitive_text,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::keyvault::KeyVaultPolicy;
use auriga_protocol::{
    AccessScope, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceApproveParams, DeviceAssertion, DeviceRevokeParams, DisconnectReason, EmptyCommandParams,
    HelloFrame, KeyProtectionLevel, PairingRequestDecideParams, PushTargetRegisterParams,
    RemoteEnableParams, RemotePairingCodeParams, RemotePeerRole, ServerFrame, WatchState,
    WatchTopic,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::SecretKey;
use p256::ecdsa::signature::hazmat::PrehashSigner as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::EncodePrivateKey as _;
use p256::pkcs8::EncodePublicKey as _;
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tracing_subscriber::fmt::MakeWriter as _;

use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, mock_harness_registry,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

fn build_test_paths(tmp: &TempTestDir) -> HostPaths {
    HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths")
}

fn current_unix_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
    .unwrap_or(i64::MAX)
}

fn generate_p256_device_material(seed_byte: u8) -> (SigningKey, String, String) {
    let mut seed = [seed_byte; 32];
    seed[0] = seed_byte.wrapping_add(1).max(1);
    let secret = SecretKey::from_slice(&seed).expect("valid p256 seed");
    let spki_doc = secret
        .public_key()
        .to_public_key_der()
        .expect("encode spki der");
    let spki_b64 = STANDARD.encode(spki_doc.as_bytes());
    let pkcs8_der = secret.to_pkcs8_der().expect("encode pkcs8 der");
    let pkcs8_b64 = STANDARD.encode(pkcs8_der.as_bytes());
    let pkcs8_pem = format!("-----BEGIN PRIVATE KEY-----\n{pkcs8_b64}\n-----END PRIVATE KEY-----");
    (SigningKey::from(secret), spki_b64, pkcs8_pem)
}

#[allow(clippy::too_many_arguments)]
fn sign_device_es256_jws(
    signing_key: &SigningKey,
    alg: &str,
    device_id: &str,
    node_id: &str,
    expected_spki_hex: &str,
    iat: i64,
    exp: i64,
    jti: &str,
    scope: &str,
) -> String {
    let header_json = serde_json::to_vec(&json!({
        "alg": alg,
        "typ": "auriga-device+jwt",
    }))
    .expect("header json");
    let claims_json = serde_json::to_vec(&json!({
        "iss": device_id,
        "aud": node_id,
        "spki": expected_spki_hex,
        "iat": iat,
        "exp": exp,
        "jti": jti,
        "scope": scope,
    }))
    .expect("claims json");

    let h_b64 = URL_SAFE_NO_PAD.encode(header_json);
    let p_b64 = URL_SAFE_NO_PAD.encode(claims_json);
    let signing_input = format!("{h_b64}.{p_b64}");
    let digest = Sha256::digest(signing_input.as_bytes());
    let sig: Signature = signing_key.sign_prehash(&digest).expect("es256 sign");
    let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
    format!("{signing_input}.{s_b64}")
}

fn new_host_config(paths: HostPaths) -> HeadlessHostConfig {
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg
}

async fn assert_tampered_ledger_and_repair(
    paths: HostPaths,
    signing_key_2: &SigningKey,
    spki_b64_2: String,
    revoked_signing_key: &SigningKey,
    revoked_spki_b64: String,
    orig_node_id: &str,
    orig_fp: &str,
) {
    let host3 = HeadlessHost::start(new_host_config(paths)).expect("start host 3");
    assert_eq!(host3.trust_gate().tampered_record_count(), 2);
    let persisted_rows = host3
        .control_store()
        .list_paired_device_records()
        .expect("list sql rows");
    assert_eq!(
        persisted_rows.len(),
        3,
        "离线被篡改行必须原样保留在 control.db 供审计，不得静默删除"
    );

    let mut owner3 = InProcessProtocolClient::connect_local_owner(&host3).await;
    let CommandResponse::DeviceList(after_tamper_list) = owner3
        .send_command(CommandPayload::DeviceList(EmptyCommandParams {}))
        .await
        .expect("list after tamper")
    else {
        panic!("expected DeviceList");
    };
    assert_eq!(after_tamper_list.tampered_record_count, 2);
    assert_eq!(after_tamper_list.devices.len(), 1);
    assert_eq!(after_tamper_list.devices[0].device_id, "dev-notifier-1");

    let CommandResponse::HostStatus(status) = owner3
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("host status")
    else {
        panic!("expected HostStatus");
    };
    assert_eq!(status.trust_tampered_count, 2);
    assert_eq!(status.identity_fingerprint.as_deref(), Some(orig_fp));

    let CommandResponse::HostDoctor(doc) = owner3
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host doctor")
    else {
        panic!("expected HostDoctor");
    };
    assert_eq!(doc.trust_tampered_count, 2);
    assert_eq!(doc.identity_fingerprint.as_deref(), Some(orig_fp));

    let now_s = current_unix_secs();
    for (dev_id, key, jti) in [
        ("dev-client-1", signing_key_2, "jti-tampered-deny-0001"),
        (
            "dev-revoked-1",
            revoked_signing_key,
            "jti-tampered-rev-0001",
        ),
    ] {
        let jws = sign_device_es256_jws(
            key,
            "ES256",
            dev_id,
            orig_node_id,
            orig_fp,
            now_s,
            now_s + 60,
            jti,
            "ws",
        );
        let denied = host3.trust_gate().admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: dev_id.to_owned(),
                compact_jws: jws,
            },
        );
        assert!(matches!(denied, Err(ContractErrorCategory::Unauthorized)));
    }

    let CommandResponse::DeviceApprove(repaired) = owner3
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-client-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: spki_b64_2,
        }))
        .await
        .expect("repair tampered device")
    else {
        panic!("expected DeviceApprove");
    };
    assert_eq!(repaired.auth_generation, 3);
    assert_eq!(host3.trust_gate().tampered_record_count(), 1);

    owner3
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-revoked-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: revoked_spki_b64,
        }))
        .await
        .expect("repair tampered revoked device");
    assert_eq!(host3.trust_gate().tampered_record_count(), 0);
    drop(owner3);
    host3.shutdown().await;
}

async fn setup_restart_devices(
    host1: &HeadlessHost,
    pk1: String,
    pk2: String,
    notifier_pk: String,
    revoked_pk: String,
) {
    let mut owner = InProcessProtocolClient::connect_local_owner(host1).await;
    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-client-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: pk1,
        }))
        .await
        .expect("approve k1");
    let CommandResponse::DeviceApprove(repaired_k2) = owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-client-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: pk2,
        }))
        .await
        .expect("re-pair k2")
    else {
        panic!("expected DeviceApprove");
    };
    assert_eq!(repaired_k2.auth_generation, 2);

    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-notifier-1".to_owned(),
            role: RemotePeerRole::Notifier,
            public_key_b64: notifier_pk,
        }))
        .await
        .expect("approve notifier");

    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-revoked-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: revoked_pk,
        }))
        .await
        .expect("approve revoked dev");
    owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "dev-revoked-1".to_owned(),
        }))
        .await
        .expect("revoke dev-revoked-1");
}

async fn assert_restarted_host_trust_gate(
    paths: &HostPaths,
    orig_node_id: &str,
    orig_fp: &str,
    signing_key_1: &SigningKey,
    signing_key_2: &SigningKey,
    notifier_key: &SigningKey,
    revoked_key: &SigningKey,
) {
    let host2 = HeadlessHost::start(new_host_config(paths.clone())).expect("start host 2");
    assert_eq!(host2.node_id(), orig_node_id);
    assert_eq!(host2.identity_fingerprint(), orig_fp);
    assert_eq!(host2.trust_gate().tampered_record_count(), 0);

    let now_s = current_unix_secs();
    let trust2 = host2.trust_gate();
    let admitted = trust2
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    signing_key_2,
                    "ES256",
                    "dev-client-1",
                    orig_node_id,
                    orig_fp,
                    now_s,
                    now_s + 60,
                    "jti-restart-k2-0001",
                    "ws",
                ),
            },
        )
        .expect("restarted host must admit K2");
    assert_eq!(admitted.client_id(), "device:dev-client-1");

    assert!(matches!(
        trust2.admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    signing_key_1,
                    "ES256",
                    "dev-client-1",
                    orig_node_id,
                    orig_fp,
                    now_s,
                    now_s + 60,
                    "jti-restart-oldk1-01",
                    "ws",
                ),
            },
        ),
        Err(ContractErrorCategory::Unauthorized)
    ));
    let notifier_ok = trust2
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-notifier-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    notifier_key,
                    "ES256",
                    "dev-notifier-1",
                    orig_node_id,
                    orig_fp,
                    now_s,
                    now_s + 60,
                    "jti-restart-notif-01",
                    "ws",
                ),
            },
        )
        .expect("restarted host must admit notifier");
    assert_eq!(notifier_ok.remote_role(), Some(RemotePeerRole::Notifier));
    assert!(matches!(
        trust2.admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-revoked-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    revoked_key,
                    "ES256",
                    "dev-revoked-1",
                    orig_node_id,
                    orig_fp,
                    now_s,
                    now_s + 60,
                    "jti-restart-rev-0001",
                    "ws",
                ),
            },
        ),
        Err(ContractErrorCategory::Unauthorized)
    ));
    host2.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)]
async fn cstr_008_and_trst_001_002_host_restart_and_offline_tamper_detection() {
    let tmp = TempTestDir::new("m4-trst-001-002");
    let paths = build_test_paths(&tmp);
    let (signing_key_1, spki_b64_1, _) = generate_p256_device_material(11);
    let (signing_key_2, spki_b64_2, _) = generate_p256_device_material(12);
    let (notifier_signing_key, notifier_spki_b64, _) = generate_p256_device_material(22);
    let (revoked_signing_key, revoked_spki_b64, _) = generate_p256_device_material(25);

    let host1 = HeadlessHost::start(new_host_config(paths.clone())).expect("start host 1");
    let orig_node_id = host1.node_id().to_owned();
    let orig_fp = host1.identity_fingerprint().to_owned();
    assert_eq!(orig_fp.len(), 64);
    assert_eq!(orig_node_id, format!("node_{}", &orig_fp[..32]));
    setup_restart_devices(
        &host1,
        spki_b64_1,
        spki_b64_2.clone(),
        notifier_spki_b64,
        revoked_spki_b64.clone(),
    )
    .await;
    host1.shutdown().await;

    assert_restarted_host_trust_gate(
        &paths,
        &orig_node_id,
        &orig_fp,
        &signing_key_1,
        &signing_key_2,
        &notifier_signing_key,
        &revoked_signing_key,
    )
    .await;

    {
        let conn = Connection::open(&paths.control_db).expect("open control.db offline");
        assert_eq!(
            conn.execute(
                "UPDATE paired_devices SET role = 'notifier' WHERE device_id = 'dev-client-1'",
                [],
            )
            .expect("tamper role"),
            1
        );
        assert_eq!(
            conn.execute(
                "UPDATE paired_devices SET revoked = 0 WHERE device_id = 'dev-revoked-1'",
                [],
            )
            .expect("tamper revoked 1->0"),
            1
        );
    }

    assert_tampered_ledger_and_repair(
        paths.clone(),
        &signing_key_2,
        spki_b64_2.clone(),
        &revoked_signing_key,
        revoked_spki_b64,
        &orig_node_id,
        &orig_fp,
    )
    .await;

    // TRST-002 补齐后两类离线篡改（public_key_b64 篡改与 record_signature = NULL）
    // 及管理员重批后重启 host4 告警归零与有效 JWS 准入恢复验证。
    let (other_key, other_pk, _) = generate_p256_device_material(29);
    {
        let conn = Connection::open(&paths.control_db).expect("open control.db offline round2");
        assert_eq!(
            conn.execute(
                "UPDATE paired_devices SET public_key_b64 = ?1 WHERE device_id = 'dev-client-1'",
                rusqlite::params![other_pk],
            )
            .expect("tamper public_key_b64"),
            1
        );
        assert_eq!(
            conn.execute(
                "UPDATE paired_devices SET record_signature = NULL WHERE device_id = 'dev-revoked-1'",
                [],
            )
            .expect("tamper record_signature NULL"),
            1
        );
    }

    let host_tamper2 =
        HeadlessHost::start(new_host_config(paths.clone())).expect("start host tamper2");
    assert_eq!(
        host_tamper2.trust_gate().tampered_record_count(),
        2,
        "篡改 public_key_b64 与 record_signature=NULL 两行均必须被启动验签识别并作废"
    );
    let now_s = current_unix_secs();
    for (dev_id, jti, signer) in [
        ("dev-client-1", "jti-tamper-pk-deny-01", &other_key),
        ("dev-client-1", "jti-tamper-pk-deny-02", &signing_key_2),
        (
            "dev-revoked-1",
            "jti-tamper-nullsig-01",
            &revoked_signing_key,
        ),
    ] {
        assert_eq!(
            host_tamper2
                .trust_gate()
                .admit_remote(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &DeviceAssertion {
                        device_id: dev_id.to_owned(),
                        compact_jws: sign_device_es256_jws(
                            signer,
                            "ES256",
                            dev_id,
                            &orig_node_id,
                            &orig_fp,
                            now_s,
                            now_s + 60,
                            jti,
                            "ws",
                        ),
                    },
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
    let mut owner_t2 = InProcessProtocolClient::connect_local_owner(&host_tamper2).await;
    for (dev_id, pk) in [
        ("dev-client-1", spki_b64_2.clone()),
        ("dev-revoked-1", other_pk),
    ] {
        owner_t2
            .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
                device_id: dev_id.to_owned(),
                role: RemotePeerRole::Client,
                public_key_b64: pk,
            }))
            .await
            .expect("repair round2 tampered device");
    }
    assert_eq!(host_tamper2.trust_gate().tampered_record_count(), 0);
    drop(owner_t2);
    host_tamper2.shutdown().await;

    // 重启 host4：验证离线篡改告警彻底归零且重批后的设备准入完全恢复。
    let host4 = HeadlessHost::start(new_host_config(paths)).expect("start host4");
    assert_eq!(host4.trust_gate().tampered_record_count(), 0);
    let mut owner4 = InProcessProtocolClient::connect_local_owner(&host4).await;
    let CommandResponse::HostStatus(status4) = owner4
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("host4 status")
    else {
        panic!("expected HostStatus");
    };
    assert_eq!(status4.trust_tampered_count, 0);
    let now_s4 = current_unix_secs();
    assert!(
        host4
            .trust_gate()
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "dev-client-1".to_owned(),
                    compact_jws: sign_device_es256_jws(
                        &signing_key_2,
                        "ES256",
                        "dev-client-1",
                        &orig_node_id,
                        &orig_fp,
                        now_s4,
                        now_s4 + 60,
                        "jti-host4-recovered-01",
                        "ws",
                    ),
                },
            )
            .is_ok(),
        "重批重启 host4 后 dev-client-1 必须恢复合法准入"
    );
    drop(owner4);
    host4.shutdown().await;
}

fn assert_es256_jws_admit_and_negatives(
    host: &HeadlessHost,
    dev1_key: &SigningKey,
    node_id: &str,
    spki_hex: &str,
    now_s: i64,
) -> auriga_node::test_support::ConnectionGrant {
    let valid_jws = sign_device_es256_jws(
        dev1_key,
        "ES256",
        "dev-ws-1",
        node_id,
        spki_hex,
        now_s,
        now_s + 60,
        "jti-ws-valid-000001",
        "ws",
    );
    let grant = host
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-ws-1".to_owned(),
                compact_jws: valid_jws.clone(),
            },
        )
        .expect("valid ES256 JWS must pass");

    let replay = host.trust_gate().admit_remote(
        &HelloFrame::current(ClientKind::RemoteSessionClient),
        &DeviceAssertion {
            device_id: "dev-ws-1".to_owned(),
            compact_jws: valid_jws,
        },
    );
    assert!(matches!(replay, Err(ContractErrorCategory::Unauthorized)));

    for bad_jws in [
        sign_device_es256_jws(
            dev1_key,
            "ES256",
            "dev-ws-1",
            "wrong-node",
            spki_hex,
            now_s,
            now_s + 60,
            "jti-bad-aud-000001",
            "ws",
        ),
        sign_device_es256_jws(
            dev1_key,
            "ES256",
            "dev-ws-1",
            node_id,
            &"0".repeat(64),
            now_s,
            now_s + 60,
            "jti-bad-spki-00001",
            "ws",
        ),
        sign_device_es256_jws(
            dev1_key,
            "ES256",
            "dev-ws-1",
            node_id,
            spki_hex,
            now_s - 200,
            now_s - 120,
            "jti-expired-000001",
            "ws",
        ),
        sign_device_es256_jws(
            dev1_key,
            "RS256",
            "dev-ws-1",
            node_id,
            spki_hex,
            now_s,
            now_s + 60,
            "jti-bad-alg-000001",
            "ws",
        ),
        sign_device_es256_jws(
            dev1_key,
            "ES256",
            "dev-ws-1",
            node_id,
            spki_hex,
            now_s,
            now_s + 60,
            "short-jti",
            "ws",
        ),
    ] {
        let res = host.trust_gate().admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-ws-1".to_owned(),
                compact_jws: bad_jws,
            },
        );
        assert!(matches!(res, Err(ContractErrorCategory::Unauthorized)));
    }
    grant
}

async fn assert_revoke_watch_and_goodbye(
    host: &HeadlessHost,
    owner: &mut InProcessProtocolClient,
    remote_client: &mut InProcessProtocolClient,
    dev1_key: &SigningKey,
    node_id: &str,
    spki_hex: &str,
    now_s: i64,
) {
    let revoke_resp = owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "dev-ws-1".to_owned(),
        }))
        .await
        .expect("revoke dev1");
    assert!(matches!(
        revoke_resp,
        CommandResponse::DeviceRevoke(ref r) if r.revoked && r.auth_generation == Some(2)
    ));

    let watch_after_revoke = owner
        .next_frame(Duration::from_secs(2))
        .await
        .expect("watch event after revoke");
    assert!(matches!(
        watch_after_revoke,
        ServerFrame::WatchUpdate {
            state: WatchState::PairedDevices(ref devices),
            ..
        } if devices.iter().any(|d| d.device_id == "dev-ws-1" && d.revoked && d.auth_generation == 2)
    ));

    let goodbye = remote_client
        .next_frame(Duration::from_secs(2))
        .await
        .expect("remote client must receive Goodbye on revoke");
    assert_eq!(
        goodbye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked,
        }
    );

    let after_revoke_jws = sign_device_es256_jws(
        dev1_key,
        "ES256",
        "dev-ws-1",
        node_id,
        spki_hex,
        now_s,
        now_s + 60,
        "jti-after-revoke-0001",
        "ws",
    );
    assert!(matches!(
        host.trust_gate().admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-ws-1".to_owned(),
                compact_jws: after_revoke_jws,
            },
        ),
        Err(ContractErrorCategory::Unauthorized)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trst_003_004_es256_jws_admit_watch_paired_devices_and_revoke_goodbye() {
    let tmp = TempTestDir::new("m4-trst-003-004");
    let paths = build_test_paths(&tmp);
    let host = HeadlessHost::start(new_host_config(paths)).expect("start host");
    let node_id = host.node_id().to_owned();
    let spki_hex = host.identity_fingerprint().to_owned();
    let (dev1_key, dev1_pk, _) = generate_p256_device_material(31);
    let (_dev2_key, dev2_pk, _) = generate_p256_device_material(41);

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let init_watch = owner
        .subscribe_watch("w-paired", WatchTopic::PairedDevices)
        .await
        .expect("initial watch event");
    assert!(matches!(
        init_watch,
        ServerFrame::WatchUpdate {
            state: WatchState::PairedDevices(ref devices),
            ..
        } if devices.is_empty()
    ));

    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-ws-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: dev1_pk,
        }))
        .await
        .expect("approve dev1");
    let watch_after_approve1 = owner
        .next_frame(Duration::from_secs(2))
        .await
        .expect("watch event after approve 1");
    assert!(matches!(
        watch_after_approve1,
        ServerFrame::WatchUpdate {
            state: WatchState::PairedDevices(ref devices),
            ..
        } if devices.len() == 1 && devices[0].device_id == "dev-ws-1" && !devices[0].revoked
    ));

    let now_s = current_unix_secs();
    let grant = assert_es256_jws_admit_and_negatives(&host, &dev1_key, &node_id, &spki_hex, now_s);
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-ws-2".to_owned(),
            role: RemotePeerRole::Notifier,
            public_key_b64: dev2_pk,
        }))
        .await
        .expect("approve dev2");
    let _watch2 = owner.next_frame(Duration::from_secs(2)).await.expect("w2");

    assert_revoke_watch_and_goodbye(
        &host,
        &mut owner,
        &mut remote_client,
        &dev1_key,
        &node_id,
        &spki_hex,
        now_s,
    )
    .await;

    drop(owner);
    drop(remote_client);
    host.shutdown().await;
}

fn assert_cli_approve_guards(auri: &std::path::Path, data_dir: &std::path::Path, dev_pk: &str) {
    for (flag_idx, bad_flag) in ["--yes", "-y", "--force", "-f", "--non-interactive"]
        .into_iter()
        .enumerate()
    {
        let pk_flag = if flag_idx % 2 == 0 {
            "--pubkey"
        } else {
            "--pubkey-b64"
        };
        let out = Command::new(auri)
            .args([
                "device",
                "approve",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--device-id",
                "cli-dev-1",
                "--role",
                "client",
                pk_flag,
                dev_pk,
                bad_flag,
            ])
            .output()
            .expect("run auri device approve with forbidden flag");
        assert_eq!(
            out.status.code(),
            Some(2),
            "flag {bad_flag} must be rejected"
        );
    }

    let null_out = Command::new(auri)
        .args([
            "device",
            "approve",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--device-id",
            "cli-dev-1",
            "--role",
            "client",
            "--pubkey",
            dev_pk,
        ])
        .stdin(Stdio::null())
        .output()
        .expect("null stdin device approve");
    assert!(!null_out.status.success());
    assert!(!data_dir.join("control.db").exists());

    let mut piped = Command::new(auri)
        .args([
            "device",
            "approve",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--device-id",
            "cli-dev-1",
            "--role",
            "client",
            "--pubkey",
            dev_pk,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn non-tty approve");
    if let Some(mut stdin) = piped.stdin.take() {
        use std::io::Write as _;
        let _ = stdin.write_all(b"APPROVE\n");
    }
    let piped_res = piped.wait_with_output().expect("wait piped approve");
    assert!(!piped_res.status.success());
    assert!(!data_dir.join("control.db").exists());
}

fn assert_linux_fallback_policy_priority_and_deny(tmp: &TempTestDir, auri: &std::path::Path) {
    let prio_dir = tmp.sub("prio-data");
    std::fs::create_dir_all(&prio_dir).expect("create prio dir");
    std::fs::write(
        prio_dir.join("auriga.toml"),
        "[security]\nallow_linux_keyfile_fallback = true\n",
    )
    .expect("write auriga.toml");
    assert!(resolve_allow_linux_keyfile_fallback_with_env(
        &prio_dir, false, None
    ));
    assert!(!resolve_allow_linux_keyfile_fallback_with_env(
        &prio_dir,
        false,
        Some("0")
    ));
    assert!(resolve_allow_linux_keyfile_fallback_with_env(
        &prio_dir,
        true,
        Some("0")
    ));

    #[cfg(target_os = "linux")]
    {
        let linux_deny_tmp = tmp.sub("linux-deny");
        let deny_data = linux_deny_tmp.join("data");
        let deny_logs = linux_deny_tmp.join("logs");
        let empty_bin = linux_deny_tmp.join("empty-bin");
        std::fs::create_dir_all(&empty_bin).expect("empty bin");
        let deny_out = Command::new(auri)
            .args([
                "daemon",
                "start",
                "--foreground",
                "--data-dir",
                deny_data.to_string_lossy().as_ref(),
                "--log-dir",
                deny_logs.to_string_lossy().as_ref(),
            ])
            .env_remove("AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env("PATH", &empty_bin)
            .output()
            .expect("spawn linux deny daemon");
        assert!(
            !deny_out.status.success(),
            "Linux 无桌面密钥环且未授权降级时必须默认拒启"
        );
        assert!(
            !deny_data.join("control.db").exists(),
            "默认拒启路径不得在目标目录遗留 control.db"
        );

        let allow_out = Command::new(auri)
            .args([
                "device",
                "list",
                "--json",
                "--allow-linux-keyfile-fallback",
                "--data-dir",
                deny_data.to_string_lossy().as_ref(),
            ])
            .env_remove("AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env("PATH", &empty_bin)
            .output()
            .expect("spawn linux allow flag device list");
        assert!(
            allow_out.status.success(),
            "CLI 显式 --allow-linux-keyfile-fallback 在无 env/dbus 时必须放行"
        );
    }
    let _ = auri;
}

async fn assert_online_repair_and_cli_revoke_goodbye(
    host: &HeadlessHost,
    auri: &std::path::Path,
    data_dir: &std::path::Path,
    policy: &KeyVaultPolicy,
    dev_key: &SigningKey,
    dev_pk: &str,
) {
    assert_online_repair_goodbye(host, data_dir, policy, dev_key, dev_pk).await;
    assert_cli_revoke_goodbye(host, auri, data_dir, dev_key).await;
}

async fn assert_online_repair_goodbye(
    host: &HeadlessHost,
    data_dir: &std::path::Path,
    policy: &KeyVaultPolicy,
    dev_key: &SigningKey,
    dev_pk: &str,
) {
    let now_s = current_unix_secs();
    let jws_1 = sign_device_es256_jws(
        dev_key,
        "ES256",
        "cli-dev-1",
        host.node_id(),
        host.identity_fingerprint(),
        now_s,
        now_s + 60,
        "jti-cli-online-0001",
        "ws",
    );
    let grant_1 = host
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "cli-dev-1".to_owned(),
                compact_jws: jws_1,
            },
        )
        .expect("admit offline-approved device");
    let mut active_conn_1 = InProcessProtocolClient::connect_pre_authorized(
        host,
        grant_1,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let req = DeviceApproveRequest {
        device_id: "cli-dev-1".to_owned(),
        role: "client".to_owned(),
        public_key_b64: dev_pk.to_owned(),
    };
    let mut online_in = Cursor::new(b"APPROVE\n");
    let mut online_out = Vec::new();
    let online_repaired = approve_device_with_policy_and_terminal(
        data_dir,
        policy,
        &req,
        true,
        &mut online_in,
        &mut online_out,
    )
    .expect("online ipc approve must succeed");
    assert_eq!(online_repaired.auth_generation, 2);

    let repaired_goodbye = active_conn_1
        .next_frame(Duration::from_secs(2))
        .await
        .expect("repaired conn must receive RepairingInvalidated");
    assert_eq!(
        repaired_goodbye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::RepairingInvalidated,
        }
    );
}

async fn assert_cli_revoke_goodbye(
    host: &HeadlessHost,
    auri: &std::path::Path,
    data_dir: &std::path::Path,
    dev_key: &SigningKey,
) {
    let now_s = current_unix_secs();
    let grant_2 = host
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "cli-dev-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    dev_key,
                    "ES256",
                    "cli-dev-1",
                    host.node_id(),
                    host.identity_fingerprint(),
                    now_s,
                    now_s + 60,
                    "jti-cli-online-0002",
                    "ws",
                ),
            },
        )
        .expect("admit repaired device");
    let mut active_conn_2 = InProcessProtocolClient::connect_pre_authorized(
        host,
        grant_2,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let revoke_out = Command::new(auri)
        .args([
            "device",
            "revoke",
            "--json",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--device-id",
            "cli-dev-1",
        ])
        .output()
        .expect("auri device revoke --json");
    assert!(
        revoke_out.status.success(),
        "auri device revoke failed: {}",
        String::from_utf8_lossy(&revoke_out.stderr)
    );
    let rev_json: Value = serde_json::from_slice(&revoke_out.stdout).expect("parse revoke json");
    assert_eq!(rev_json["revoked"], true);
    assert_eq!(rev_json["authGeneration"], 3);

    let revoked_goodbye = active_conn_2
        .next_frame(Duration::from_secs(2))
        .await
        .expect("revoked conn must receive DeviceRevoked");
    assert_eq!(
        revoked_goodbye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked,
        }
    );
    assert!(matches!(
        host.trust_gate().admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "cli-dev-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    dev_key,
                    "ES256",
                    "cli-dev-1",
                    host.node_id(),
                    host.identity_fingerprint(),
                    now_s,
                    now_s + 60,
                    "jti-cli-after-rev-03",
                    "ws",
                ),
            },
        ),
        Err(ContractErrorCategory::Unauthorized)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_015_auri_device_cli_online_offline_tty_guard_and_linux_fallback_policy() {
    let tmp = TempTestDir::new("m4-daem-015");
    let paths = build_test_paths(&tmp);
    let data_dir = &paths.data_dir;
    let auri = auri_bin_path();
    let (dev_key, dev_pk, _) = generate_p256_device_material(51);

    assert_cli_approve_guards(&auri, data_dir, &dev_pk);

    let allow_fallback = resolve_allow_linux_keyfile_fallback(data_dir, false);
    let policy: KeyVaultPolicy = build_keyvault_policy(data_dir, false, allow_fallback, None);
    for (wrong_input, bad_pk) in [
        (b"yes\n".as_slice(), dev_pk.as_str()),
        (b"approve\n".as_slice(), dev_pk.as_str()),
        (b"\n".as_slice(), dev_pk.as_str()),
        (b"APPROVE\n".as_slice(), "!!!not-base64!!!"),
        (b"APPROVE\n".as_slice(), "AAAA"),
    ] {
        let mut r = Cursor::new(wrong_input);
        let mut w = Vec::new();
        let bad_req = DeviceApproveRequest {
            device_id: "cli-dev-1".to_owned(),
            role: "client".to_owned(),
            public_key_b64: bad_pk.to_owned(),
        };
        assert!(
            approve_device_with_policy_and_terminal(
                data_dir, &policy, &bad_req, true, &mut r, &mut w
            )
            .is_err()
        );
        assert!(!data_dir.join("control.db").exists());
    }

    let req = DeviceApproveRequest {
        device_id: "cli-dev-1".to_owned(),
        role: "client".to_owned(),
        public_key_b64: dev_pk.clone(),
    };
    let mut ok_in = Cursor::new(b"APPROVE\n");
    let mut ok_out = Vec::new();
    let offline_approved = approve_device_with_policy_and_terminal(
        data_dir,
        &policy,
        &req,
        true,
        &mut ok_in,
        &mut ok_out,
    )
    .expect("offline tty approve must succeed");
    assert_eq!(offline_approved.device_id, "cli-dev-1");
    assert_eq!(offline_approved.auth_generation, 1);

    let offline_listed = list_devices(data_dir, &policy).expect("offline list_devices");
    assert_eq!(offline_listed.devices.len(), 1);
    assert_eq!(offline_listed.tampered_record_count, 0);

    let host = HeadlessHost::start(new_host_config(paths.clone())).expect("start online host");
    let lock_err = approve_device_offline_locked(data_dir, &policy, &req)
        .expect_err("offline path must reject while host holds host.lock");
    assert!(lock_err.contains("独占锁"));

    assert_online_repair_and_cli_revoke_goodbye(&host, &auri, data_dir, &policy, &dev_key, &dev_pk)
        .await;

    // 幂等再次调用 revoke_device_with_policy 验证返回 revoked=false 并通过 list --json 核验最终代次 3
    let idemp =
        revoke_device_with_policy(data_dir, &policy, "cli-dev-1").expect("idempotent revoke");
    assert!(!idemp.revoked);

    let list_out = Command::new(&auri)
        .args([
            "device",
            "list",
            "--json",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("auri device list --json");
    assert!(list_out.status.success());
    let list_json: Value =
        serde_json::from_slice(&list_out.stdout).expect("parse device list json");
    assert_eq!(list_json["tamperedRecordCount"], 0);
    assert_eq!(list_json["devices"][0]["deviceId"], "cli-dev-1");
    assert_eq!(list_json["devices"][0]["authGeneration"], 3);
    assert_eq!(list_json["devices"][0]["revoked"], true);

    host.shutdown().await;
    assert_linux_fallback_policy_priority_and_deny(&tmp, &auri);
}

fn assert_doctor_json_matches(
    paths: &HostPaths,
    expected_lock: bool,
    expected_fp: &str,
    expected_level: KeyProtectionLevel,
    expected_tampered: u32,
) {
    let out_doc = Command::new(auri_bin_path())
        .args([
            "doctor",
            "--json",
            "--data-dir",
            paths.data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            paths.log_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("auri doctor --json");
    assert!(out_doc.status.success());
    let doc_json: Value = serde_json::from_slice(&out_doc.stdout).expect("doctor json");
    assert_eq!(doc_json["lockActive"], expected_lock);
    assert_eq!(
        doc_json["identityFingerprint"],
        Value::String(expected_fp.to_owned())
    );
    assert_eq!(doc_json["trustTamperedCount"], expected_tampered);
    assert_ne!(
        doc_json["keyProtection"],
        Value::String("unknown".to_owned())
    );
    if expected_level == KeyProtectionLevel::DegradedKeyFile {
        assert_eq!(doc_json["keyDegraded"], true);
        assert_eq!(doc_json["keyringAvailable"], false);
    } else {
        assert_eq!(doc_json["keyDegraded"], false);
        assert_eq!(doc_json["keyringAvailable"], true);
    }
}

async fn assert_tampered_daemon_doctor_and_warn_log(
    paths: &HostPaths,
    orig_fp: &str,
    expected_level: KeyProtectionLevel,
) {
    {
        let conn = Connection::open(&paths.control_db).expect("open control.db offline");
        conn.execute(
            "INSERT OR REPLACE INTO paired_devices
             (device_id, role, public_key_b64, auth_generation, revoked, push_target_id, record_signature, updated_at_ms)
             VALUES ('dev-tamper-cli', 'client', 'cGs=', 1, 0, NULL, NULL, 999)",
            [],
        )
        .expect("insert tampered row");
    }

    assert_doctor_json_matches(paths, false, orig_fp, expected_level, 1);

    let mut child = Command::new(auri_bin_path())
        .args([
            "daemon",
            "start",
            "--foreground",
            "--data-dir",
            paths.data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            paths.log_dir.to_string_lossy().as_ref(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn foreground daemon");

    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    let mut ready = false;
    while std::time::Instant::now() < deadline {
        if let Ok(out) = Command::new(auri_bin_path())
            .args([
                "status",
                "--data-dir",
                paths.data_dir.to_string_lossy().as_ref(),
            ])
            .output()
            && out.status.success()
        {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(ready, "auri daemon foreground must become ready");
    assert_doctor_json_matches(paths, true, orig_fp, expected_level, 1);

    let stop_out = Command::new(auri_bin_path())
        .args([
            "stop",
            "--data-dir",
            paths.data_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("auri stop");
    assert!(stop_out.status.success());
    let _ = child.wait();

    let log_text =
        std::fs::read_to_string(paths.log_dir.join("auriga.log")).expect("read auriga.log");
    assert!(
        log_text.contains("WARN") && log_text.contains("tampered_count=1"),
        "轮转日志必须记录篡改 WARN 告警: {log_text}"
    );

    let conn = Connection::open(&paths.control_db).expect("clean tampered row");
    conn.execute(
        "DELETE FROM paired_devices WHERE device_id = 'dev-tamper-cli'",
        [],
    )
    .expect("delete tampered row");
}

async fn assert_real_key_backup_same_and_cross_machine(
    tmp: &TempTestDir,
    paths: &HostPaths,
    orig_node_id: &str,
    orig_fp: &str,
    dev_key: &SigningKey,
    dev_pk: &str,
) {
    let bak_trusted = tmp.path.join("bak_trusted.aurigabk");
    create_and_verify_real_key_backup(paths, orig_node_id, dev_pk, &bak_trusted).await;
    assert_same_machine_restore_and_jws(paths, orig_node_id, orig_fp, dev_key, &bak_trusted).await;
    assert_cross_machine_restore_rotates(tmp, orig_node_id, orig_fp, &bak_trusted);
}

async fn create_and_verify_real_key_backup(
    paths: &HostPaths,
    orig_node_id: &str,
    dev_pk: &str,
    bak_trusted: &std::path::Path,
) {
    let host = HeadlessHost::start(new_host_config(paths.clone())).expect("start for backup");
    host.control_store()
        .register_workspace(WorkspaceRecord {
            workspace_id: "ws-bak".to_owned(),
            canonical_path: "D:/ws/bak".to_owned(),
            display_name: "WS Bak".to_owned(),
            created_at_ms: 100,
        })
        .expect("reg ws");
    host.control_store()
        .create_session(SessionRecord {
            session_id: "sess-keep".to_owned(),
            workspace_id: "ws-bak".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: None,
            title: Some("Saved".to_owned()),
            archived: false,
            created_at_ms: 100,
            updated_at_ms: 100,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        })
        .expect("create sess");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-bak-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: dev_pk.to_owned(),
        }))
        .await
        .expect("approve dev-bak-1");
    let created = create_online_backup(&paths.data_dir, host.control_store().as_ref(), bak_trusted)
        .expect("create backup");
    assert_eq!(created.node_id, orig_node_id);
    drop(owner);
    host.shutdown().await;

    let verified = verify_backup(bak_trusted).expect("verify backup");
    assert!(verified.manifest.excludes_transcript_db);
}

async fn assert_same_machine_restore_and_jws(
    paths: &HostPaths,
    orig_node_id: &str,
    orig_fp: &str,
    dev_key: &SigningKey,
    bak_trusted: &std::path::Path,
) {
    {
        let conn = Connection::open(&paths.control_db).expect("open control.db");
        conn.execute("DELETE FROM sessions WHERE session_id = 'sess-keep'", [])
            .expect("delete session");
    }
    let policy = build_keyvault_policy(
        &paths.data_dir,
        false,
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, false),
        None,
    );
    let mut r_same = Cursor::new(b"RESTORE\n");
    let mut w_same = Vec::new();
    let same_res = restore_backup_with_policy_and_terminal(
        &paths.data_dir,
        bak_trusted,
        true,
        &policy,
        &mut r_same,
        &mut w_same,
    )
    .expect("same machine restore");
    assert_eq!(same_res.mode, RestoreIdentityMode::SameMachinePreserved);
    assert_eq!(same_res.node_id, orig_node_id);
    assert_eq!(same_res.identity_fingerprint, orig_fp);
    assert!(same_res.paired_devices_count >= 1);

    let restarted =
        HeadlessHost::start(new_host_config(paths.clone())).expect("restart after same");
    assert_eq!(restarted.node_id(), orig_node_id);
    assert!(
        restarted
            .control_store()
            .get_session("sess-keep")
            .expect("get")
            .is_some()
    );
    let now_s = current_unix_secs();
    restarted
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-bak-1".to_owned(),
                compact_jws: sign_device_es256_jws(
                    dev_key,
                    "ES256",
                    "dev-bak-1",
                    orig_node_id,
                    orig_fp,
                    now_s,
                    now_s + 60,
                    "jti-same-restored-01",
                    "ws",
                ),
            },
        )
        .expect("同机恢复后已配对设备必须能通过真实 ES256 JWS 认证");
    restarted.shutdown().await;
}

fn assert_cross_machine_restore_rotates(
    tmp: &TempTestDir,
    orig_node_id: &str,
    orig_fp: &str,
    bak_trusted: &std::path::Path,
) {
    let cross_paths = HostPaths::from_data_dir(tmp.sub("cross-data"), tmp.sub("cross-logs"))
        .expect("cross paths");
    std::fs::create_dir_all(&cross_paths.data_dir).expect("create cross dir");
    std::fs::write(
        cross_paths.data_dir.join("transcript.db"),
        b"KEEP-CROSS-TRNS",
    )
    .expect("trns");
    let cross_policy = build_keyvault_policy(
        &cross_paths.data_dir,
        false,
        resolve_allow_linux_keyfile_fallback(&cross_paths.data_dir, false),
        None,
    );
    let mut r_cross = Cursor::new(b"RESTORE\n");
    let mut w_cross = Vec::new();
    let cross_res = restore_backup_with_policy_and_terminal(
        &cross_paths.data_dir,
        bak_trusted,
        true,
        &cross_policy,
        &mut r_cross,
        &mut w_cross,
    )
    .expect("cross machine restore");
    assert_eq!(cross_res.mode, RestoreIdentityMode::CrossMachineRotated);
    assert_ne!(cross_res.node_id, orig_node_id);
    assert_ne!(cross_res.identity_fingerprint, orig_fp);
    assert_eq!(cross_res.paired_devices_count, 0);
    assert_eq!(
        std::fs::read(cross_paths.data_dir.join("transcript.db")).unwrap_or_default(),
        b"KEEP-CROSS-TRNS"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_016_zero_secret_leakage_across_logs_doctor_errors_and_keys_dir_guard() {
    let tmp = TempTestDir::new("m4-daem-016");
    let paths = build_test_paths(&tmp);
    let host = HeadlessHost::start(new_host_config(paths.clone())).expect("start host");
    let orig_node_id = host.node_id().to_owned();
    let orig_fp = host.identity_fingerprint().to_owned();
    let expected_level = host.key_protection_level();

    let (dev_key, dev_pk, dev_pkcs8_pem) = generate_p256_device_material(77);
    let pem_body = dev_pkcs8_pem
        .lines()
        .find(|line| !line.starts_with("-----") && !line.trim().is_empty())
        .expect("pem body line")
        .to_owned();
    let sample_jws = sign_device_es256_jws(
        &dev_key,
        "ES256",
        "dev-sec-1",
        &orig_node_id,
        &orig_fp,
        current_unix_secs(),
        current_unix_secs() + 60,
        "jti-secret-check-0001",
        "ws",
    );
    let assertion_debug = format!(
        "{:?}",
        DeviceAssertion {
            device_id: "dev-sec-1".to_owned(),
            compact_jws: sample_jws.clone(),
        }
    );
    assert!(assertion_debug.contains("[REDACTED]"));
    assert!(!assertion_debug.contains(&sample_jws));

    let rot_dir = tmp.sub("rot-logs");
    let writer = RotatingLogWriter::new(RotatingLogConfig::for_dir(&rot_dir), false);
    {
        use std::io::Write as _;
        let mut handle = writer.make_writer();
        let leaked_attempt = format!(
            "probe device_id=dev-sec-1 compact_jws={sample_jws} pkcs8={pem_body}\n{dev_pkcs8_pem}\n"
        );
        handle
            .write_all(leaked_attempt.as_bytes())
            .expect("write sanitized log");
    }
    let jws_sig_part = sample_jws.split('.').nth(2).expect("sig part").to_owned();
    assert_dir_zero_secret_occurrences(
        &rot_dir,
        &[&sample_jws, &jws_sig_part, &pem_body, "BEGIN PRIVATE KEY"],
    );

    let redacted_err = redact_sensitive_text(&format!(
        "握手断言失败 assertion={sample_jws} private_key={pem_body}"
    ));
    assert!(!redacted_err.contains(&sample_jws));
    assert!(!redacted_err.contains(&pem_body));
    assert_doctor_json_matches(&paths, true, &orig_fp, expected_level, 0);

    let forbidden_bak = paths.data_dir.join("keys").join("leak.aurigabk");
    assert!(matches!(
        create_online_backup(
            &paths.data_dir,
            host.control_store().as_ref(),
            &forbidden_bak
        ),
        Err(ContractErrorCategory::InvalidRequest)
    ));
    host.shutdown().await;

    assert!(create_offline_backup(&paths.data_dir, &forbidden_bak).is_err());
    assert_doctor_json_matches(&paths, false, &orig_fp, expected_level, 0);

    assert_tampered_daemon_doctor_and_warn_log(&paths, &orig_fp, expected_level).await;
    assert_real_key_backup_same_and_cross_machine(
        &tmp,
        &paths,
        &orig_node_id,
        &orig_fp,
        &dev_key,
        &dev_pk,
    )
    .await;

    assert_dir_zero_secret_occurrences(
        &paths.log_dir,
        &[&sample_jws, &jws_sig_part, &pem_body, "BEGIN PRIVATE KEY"],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)]
async fn trst_005_006_007_host_sqlite_pairing_wrong_spki_and_push_target_tamper_e2e() {
    use p256::elliptic_curve::sec1::ToSec1Point as _;

    let tmp = TempTestDir::new("m4-trst-005-006-007");
    let paths = build_test_paths(&tmp);
    let (approved_key, approved_pk, _) = generate_p256_device_material(81);
    let (rejected_key, rejected_pk, _) = generate_p256_device_material(82);
    let (_notifier_key, notifier_pk, _) = generate_p256_device_material(83);
    let (keep_client_key, keep_client_pk, _) = generate_p256_device_material(84);

    // 1) TRST-006：真实 HeadlessHost + SqliteControlStore 2A 配对审批通过与拒绝闭环。
    let host1 = HeadlessHost::start(new_host_config(paths.clone())).expect("start host1");
    let node_id = host1.node_id().to_owned();
    let fp = host1.identity_fingerprint().to_owned();
    let mut owner1 = InProcessProtocolClient::connect_local_owner(&host1).await;

    // 先启用远程网关以获取活跃 SPKI 并签发 2A 配对窗口。
    let CommandResponse::RemoteEnable(enabled) = owner1
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams::default()))
        .await
        .expect("remote enable")
    else {
        panic!("expected RemoteEnable");
    };
    let active_spki = enabled
        .tls_spki_fingerprint
        .expect("remote enable must expose tls_spki_fingerprint");
    let CommandResponse::RemotePairingCode(code) = owner1
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: None,
            ttl_seconds: Some(60),
        }))
        .await
        .expect("pairing code")
    else {
        panic!("expected RemotePairingCode");
    };
    let approved_req = host1
        .app()
        .submit_remote_pairing_request(&code.pairing_token, "dev-pair-ok", "client", &approved_pk)
        .expect("submit approved req");
    let rejected_req = host1
        .app()
        .submit_remote_pairing_request(&code.pairing_token, "dev-pair-no", "client", &rejected_pk)
        .expect("submit rejected req");

    owner1
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: approved_req.request_id,
                approve: true,
                granted_role: None,
            },
        ))
        .await
        .expect("approve dev-pair-ok");
    owner1
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: rejected_req.request_id,
                approve: false,
                granted_role: None,
            },
        ))
        .await
        .expect("reject dev-pair-no");

    // TRST-005 端到端错指纹 jws 拒斥精确返回 Unauthorized（含 ws 与 blob 双作用域）。
    let now_s = current_unix_secs();
    let wrong_spki = "ff".repeat(32);
    let bad_spki_ws = sign_device_es256_jws(
        &approved_key,
        "ES256",
        "dev-pair-ok",
        &node_id,
        &wrong_spki,
        now_s,
        now_s + 60,
        "jti-bad-spki-ws-01",
        "ws",
    );
    let bad_spki_blob = sign_device_es256_jws(
        &approved_key,
        "ES256",
        "dev-pair-ok",
        &node_id,
        &wrong_spki,
        now_s,
        now_s + 60,
        "jti-bad-spki-blob1",
        "blob",
    );
    assert_eq!(
        host1
            .trust_gate()
            .admit_remote_with_context(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "dev-pair-ok".to_owned(),
                    compact_jws: bad_spki_ws,
                },
                &active_spki,
                "ws",
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    assert_eq!(
        host1
            .trust_gate()
            .authorize_remote_blob_access(
                &DeviceAssertion {
                    device_id: "dev-pair-ok".to_owned(),
                    compact_jws: bad_spki_blob,
                },
                &active_spki,
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    // 2) TRST-007：在真实 SqliteControlStore 注册两条推送目标绑定，随后离线篡改其中一条。
    owner1
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-push-notifier".to_owned(),
            role: RemotePeerRole::Notifier,
            public_key_b64: notifier_pk,
        }))
        .await
        .expect("approve notifier");
    owner1
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-push-keep".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: keep_client_pk,
        }))
        .await
        .expect("approve keep client");

    let hpke_pub_for = |seed: u8| -> String {
        let mut raw = [seed; 32];
        raw[0] = seed.max(1);
        let sk = SecretKey::from_slice(&raw).expect("hpke p256 secret");
        STANDARD.encode(sk.public_key().to_sec1_point(false).as_bytes())
    };
    let hpke_ok = hpke_pub_for(91);
    let hpke_keep = hpke_pub_for(92);
    let hpke_tampered = hpke_pub_for(93);

    for (dev_id, key, hpke_pk, jti) in [
        ("dev-pair-ok", &approved_key, hpke_ok, "jti-reg-push-ok01"),
        (
            "dev-push-keep",
            &keep_client_key,
            hpke_keep,
            "jti-reg-push-kp01",
        ),
    ] {
        let grant = host1
            .trust_gate()
            .admit_remote_with_context(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: dev_id.to_owned(),
                    compact_jws: sign_device_es256_jws(
                        key,
                        "ES256",
                        dev_id,
                        &node_id,
                        &active_spki,
                        now_s,
                        now_s + 60,
                        jti,
                        "ws",
                    ),
                },
                &active_spki,
                "ws",
            )
            .expect("admit push client");
        let mut client = InProcessProtocolClient::connect_pre_authorized(
            &host1,
            grant,
            ClientKind::RemoteSessionClient,
            AccessScope::RemoteClient,
        )
        .await;
        let CommandResponse::PushTargetRegister(reg) = client
            .send_command(CommandPayload::PushTargetRegister(
                PushTargetRegisterParams {
                    notifier_device_id: "dev-push-notifier".to_owned(),
                    hpke_public_key_b64: hpke_pk,
                },
            ))
            .await
            .expect("register push target")
        else {
            panic!("expected PushTargetRegister");
        };
        assert!(reg.push_target_id.starts_with("pt_"));
    }

    drop(owner1);
    host1.shutdown().await;

    // 重启前先验证 TRST-006：重启后获批设备验签入网、被拒设备仍无权；同时对 push_targets 植入离线篡改。
    {
        let conn = Connection::open(&paths.control_db).expect("open control.db for push tamper");
        assert_eq!(
            conn.execute(
                "UPDATE push_targets SET hpke_public_key_b64 = ?1 WHERE client_device_id = 'dev-pair-ok'",
                rusqlite::params![hpke_tampered],
            )
            .expect("tamper push_targets"),
            1
        );
    }

    let host2 = HeadlessHost::start(new_host_config(paths)).expect("start host2");
    assert_eq!(
        host2.trust_gate().tampered_record_count(),
        1,
        "TRST-007 离线篡改 push_targets 启动验签必须检测并计入 tampered_record_count"
    );
    let persisted_push = host2
        .control_store()
        .list_push_target_records()
        .expect("list push_targets");
    assert_eq!(
        persisted_push.len(),
        2,
        "离线被篡改 push_targets 行必须保留于 control.db 供审计取证"
    );

    let now_s2 = current_unix_secs();
    // 获批设备重启后正常通过 JWS 验签入网（dev-pair-ok 自身 paired_devices 未被篡改）。
    assert!(
        host2
            .trust_gate()
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "dev-pair-ok".to_owned(),
                    compact_jws: sign_device_es256_jws(
                        &approved_key,
                        "ES256",
                        "dev-pair-ok",
                        &node_id,
                        &fp,
                        now_s2,
                        now_s2 + 60,
                        "jti-pair-ok-reopen1",
                        "ws",
                    ),
                },
            )
            .is_ok(),
        "TRST-006 重启后获批设备必须可验签入网"
    );
    // 被拒设备重启后零权限返回 Unauthorized。
    assert_eq!(
        host2
            .trust_gate()
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "dev-pair-no".to_owned(),
                    compact_jws: sign_device_es256_jws(
                        &rejected_key,
                        "ES256",
                        "dev-pair-no",
                        &node_id,
                        &fp,
                        now_s2,
                        now_s2 + 60,
                        "jti-pair-no-reopen1",
                        "ws",
                    ),
                },
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized),
        "TRST-006 重启后被拒设备必须零权限"
    );
    // 完好推送目标仍正常可见，篡改记录不污染其他有效绑定。
    let mut owner2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let CommandResponse::DeviceList(list2) = owner2
        .send_command(CommandPayload::DeviceList(EmptyCommandParams {}))
        .await
        .expect("device list host2")
    else {
        panic!("expected DeviceList");
    };
    assert_eq!(list2.tampered_record_count, 1);
    let keep_item = list2
        .devices
        .iter()
        .find(|d| d.device_id == "dev-push-keep")
        .expect("keep client visible");
    assert_eq!(keep_item.push_target_configured, Some(true));
    let tampered_item = list2
        .devices
        .iter()
        .find(|d| d.device_id == "dev-pair-ok")
        .expect("pair-ok visible");
    assert_eq!(
        tampered_item.push_target_configured,
        Some(false),
        "被篡改的 push_target 必须隔离作废，不得对外宣称有效配置"
    );
    drop(owner2);
    host2.shutdown().await;
}
