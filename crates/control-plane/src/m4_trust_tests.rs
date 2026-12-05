use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use auriga_contract::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeltaMergeMode, DeviceApproveParams, DeviceAssertion,
    DeviceRevokeParams, DisconnectReason, EmptyCommandParams, HelloFrame, KeyProtectionLevel,
    RemotePeerRole, ServerFrame, SubscriptionTarget, TimelineDelta, TimelineEventStamp, WatchState,
    WatchTopic,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::SecretKey;
use p256::ecdsa::signature::hazmat::PrehashSigner;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::EncodePublicKey as _;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::app::{AppConfig, ControlPlaneApp};
use crate::domain::trust::{
    ConnectionGrant, DeviceSignatureVerifier, InMemoryNodeKeySigner, LocalPeerEvidence,
    NodeKeySigner, OsUserId, P256DeviceSignatureVerifier, RejectAllDeviceSignatures, TrustGate,
    encode_trust_record_sign_payload, sign_trust_record, verify_trust_record_signature,
};
use crate::ingress::{ConnectionRegistry, IngressPeerAuth, serve_connection};
use crate::ports::control_store::{
    ControlStore, ControlStoreError, InMemoryControlStore, PairedDeviceRecord, PairedDeviceWrite,
};
use crate::ports::harness::{
    BoxFuture, HarnessConnectionHealth, HarnessLaunchSpec, HarnessPort, OpenedHarnessSession,
};
use crate::ports::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
};

fn test_owner() -> OsUserId {
    OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!())
}

struct TestDeviceKey {
    signing: SigningKey,
    spki_der: Vec<u8>,
    spki_b64: String,
}

impl TestDeviceKey {
    fn from_byte(b: u8) -> Self {
        let mut seed = [0_u8; 32];
        seed[31] = b.max(1);
        let secret = SecretKey::from_slice(&seed).unwrap_or_else(|e| panic!("{e}"));
        let spki_der = secret
            .public_key()
            .to_public_key_der()
            .unwrap_or_else(|e| panic!("{e}"))
            .as_bytes()
            .to_vec();
        let spki_b64 = STANDARD.encode(&spki_der);
        Self {
            signing: SigningKey::from(secret),
            spki_der,
            spki_b64,
        }
    }

    fn sign_jws(&self, header_json: &str, payload_json: &str) -> String {
        let h_b64 = URL_SAFE_NO_PAD.encode(header_json.as_bytes());
        let p_b64 = URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
        let signing_input = format!("{h_b64}.{p_b64}");
        let digest = Sha256::digest(signing_input.as_bytes());
        let sig: Signature = self
            .signing
            .sign_prehash(&digest)
            .unwrap_or_else(|e| panic!("{e}"));
        let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("{signing_input}.{s_b64}")
    }

    #[allow(clippy::too_many_arguments)]
    fn sign_standard_jws(
        &self,
        device_id: &str,
        aud: &str,
        spki: &str,
        iat: i64,
        exp: i64,
        jti: &str,
        scope: &str,
    ) -> String {
        let payload = format!(
            r#"{{"iss":"{device_id}","aud":"{aud}","spki":"{spki}","iat":{iat},"exp":{exp},"jti":"{jti}","scope":"{scope}"}}"#
        );
        self.sign_jws(r#"{"alg":"ES256","typ":"auriga-device+jwt"}"#, &payload)
    }
}

struct NoopRecovery;
impl SnapshotRecoverySource for NoopRecovery {
    fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
        SnapshotRecoveryState {
            watermark: None,
            dirty: SessionDirtyState::Clean,
        }
    }
}

struct NoopWriteSink;
impl SnapshotWriteSink for NoopWriteSink {
    fn mark_session_active(&self, _root_session_id: &str) {}
    fn append_delta(
        &self,
        _root_session_id: &str,
        _stamp: TimelineEventStamp,
        _merge_mode: DeltaMergeMode,
        _delta: TimelineDelta,
    ) {
    }
    fn flush_session_clean(&self, _root_session_id: &str) {}
}

struct DummyHarness;
impl HarnessPort for DummyHarness {
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }

    fn start_session(
        &self,
        _spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) })
    }

    fn resume_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) })
    }
}

fn open_pre_authorized_channel(
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    grant: ConnectionGrant,
    shutdown: CancellationToken,
) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
    let (client_tx, server_rx) = mpsc::channel(64);
    let (server_tx, client_rx) = mpsc::channel(64);
    tokio::spawn(async move {
        serve_connection(
            app,
            registry,
            IngressPeerAuth::PreAuthorized(grant),
            server_rx,
            server_tx,
            shutdown,
        )
        .await;
    });
    (client_tx, client_rx)
}

fn node_signer(seed_byte: u8) -> Arc<InMemoryNodeKeySigner> {
    let mut seed = [0_u8; 32];
    seed[31] = seed_byte.max(1);
    Arc::new(
        InMemoryNodeKeySigner::from_seed(seed, KeyProtectionLevel::OsProtectedUserStore)
            .unwrap_or_else(|e| panic!("{e:?}")),
    )
}

#[test]
#[allow(clippy::similar_names, clippy::too_many_lines)]
fn cstr_008_in_memory_trust_ledger_transactions_concurrency_and_rotation() {
    let store = Arc::new(InMemoryControlStore::new());
    let k1 = TestDeviceKey::from_byte(11);
    let k2 = TestDeviceKey::from_byte(12);

    // 1. 首次批准 -> auth_generation == 1
    let rec1 = store
        .approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "dev-1".to_owned(),
                role: "client".to_owned(),
                public_key_b64: k1.spki_b64.clone(),
                push_target_id: None,
                updated_at_ms: 100,
            },
            Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rec1.auth_generation, 1);
    assert!(!rec1.revoked);
    assert_eq!(rec1.record_signature.as_deref(), Some("sig-1"));

    // 2. 重配对 -> auth_generation == 2
    let rec2 = store
        .approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "dev-1".to_owned(),
                role: "notifier".to_owned(),
                public_key_b64: k2.spki_b64.clone(),
                push_target_id: Some("pt-1".to_owned()),
                updated_at_ms: 200,
            },
            Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rec2.auth_generation, 2);
    assert_eq!(rec2.role, "notifier");
    assert_eq!(rec2.push_target_id.as_deref(), Some("pt-1"));

    // 3. 首次撤销 -> gen=3, revoked=true；重复撤销或不存在 -> Ok(None)
    let rev1 = store
        .revoke_paired_device_record(
            "dev-1",
            300,
            Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("必须成功撤销"));
    assert_eq!(rev1.auth_generation, 3);
    assert!(rev1.revoked);
    assert_eq!(rev1.record_signature.as_deref(), Some("sig-3"));

    assert_eq!(
        store
            .revoke_paired_device_record(
                "dev-1",
                310,
                Box::new(|next_gen| Ok(format!("sig-{next_gen}")))
            )
            .unwrap_or_else(|e| panic!("{e}")),
        None
    );
    assert_eq!(
        store
            .revoke_paired_device_record(
                "dev-missing",
                320,
                Box::new(|next_gen| Ok(format!("sig-{next_gen}")))
            )
            .unwrap_or_else(|e| panic!("{e}")),
        None
    );

    // 4. 撤销后重配对 -> gen=4, revoked=false
    let rec4 = store
        .approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "dev-1".to_owned(),
                role: "client".to_owned(),
                public_key_b64: k1.spki_b64.clone(),
                push_target_id: None,
                updated_at_ms: 400,
            },
            Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rec4.auth_generation, 4);
    assert!(!rec4.revoked);

    // 5. sign_fn 失败与非法输入必须回滚零污染
    let err_fail = store.approve_or_repair_device_record(
        PairedDeviceWrite {
            device_id: "dev-1".to_owned(),
            role: "client".to_owned(),
            public_key_b64: k2.spki_b64,
            push_target_id: None,
            updated_at_ms: 500,
        },
        Box::new(|_| Err(ControlStoreError::Unavailable("sign failed".to_owned()))),
    );
    assert!(err_fail.is_err());
    let listed = store
        .list_paired_device_records()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].auth_generation, 4);
    assert_eq!(listed[0].public_key_b64, k1.spki_b64);

    // 6. 多线程并发审批与撤销同一设备，代际与签名必须 100% 匹配
    let mut handles = Vec::new();
    for idx in 0..16 {
        let store_c = Arc::clone(&store);
        let pub_b64 = k1.spki_b64.clone();
        handles.push(std::thread::spawn(move || {
            if idx % 2 == 0 {
                let _ = store_c.approve_or_repair_device_record(
                    PairedDeviceWrite {
                        device_id: "dev-concurrent".to_owned(),
                        role: "client".to_owned(),
                        public_key_b64: pub_b64,
                        push_target_id: None,
                        updated_at_ms: 600 + i64::from(idx),
                    },
                    Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
                );
            } else {
                let _ = store_c.revoke_paired_device_record(
                    "dev-concurrent",
                    600 + i64::from(idx),
                    Box::new(|next_gen| Ok(format!("sig-{next_gen}"))),
                );
            }
        }));
    }
    for h in handles {
        h.join().unwrap_or_else(|_| panic!("thread panicked"));
    }
    let final_rec = store
        .list_paired_device_records()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|r| r.device_id == "dev-concurrent")
        .unwrap_or_else(|| panic!("dev-concurrent 必须存在"));
    assert_eq!(
        final_rec.record_signature.as_deref(),
        Some(format!("sig-{}", final_rec.auth_generation).as_str())
    );

    // 7. 身份轮转彻底清空 paired_devices
    let _ = store
        .rotate_node_identity_and_clear_paired_devices("node_new", "fp_new", 900)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        store
            .list_paired_device_records()
            .unwrap_or_else(|e| panic!("{e}"))
            .is_empty()
    );
}

#[test]
fn trst_001_delimited_payload_prevents_field_boundary_injection() {
    let signer = node_signer(2);
    let dev_key = TestDeviceKey::from_byte(20);

    // 构造跨字段拼接等价边界：("a|client", "b") vs ("a", "client|b")。
    let p1 = encode_trust_record_sign_payload(
        signer.node_id(),
        "a|client",
        "b",
        &dev_key.spki_b64,
        1,
        false,
        None,
    );
    let p2 = encode_trust_record_sign_payload(
        signer.node_id(),
        "a",
        "client|b",
        &dev_key.spki_b64,
        1,
        false,
        None,
    );
    assert_ne!(p1, p2);

    let sig = sign_trust_record(
        signer.as_ref(),
        "dev-a",
        "client",
        &dev_key.spki_b64,
        1,
        false,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let rec_valid = PairedDeviceRecord {
        device_id: "dev-a".to_owned(),
        role: "client".to_owned(),
        public_key_b64: dev_key.spki_b64.clone(),
        auth_generation: 1,
        revoked: false,
        push_target_id: None,
        record_signature: Some(sig),
        updated_at_ms: 100,
    };
    assert!(verify_trust_record_signature(
        signer.node_id(),
        signer.spki_der(),
        &rec_valid
    ));

    // 修改相邻字段边界必须验签失败。
    let mut rec_shifted = rec_valid.clone();
    rec_shifted.device_id = "dev-a|c".to_owned();
    rec_shifted.role = "lient".to_owned();
    assert!(!verify_trust_record_signature(
        signer.node_id(),
        signer.spki_der(),
        &rec_shifted
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn trst_002_offline_ledger_tampering_rejects_load_preserves_db_and_alerts_until_reapproved() {
    let signer = node_signer(3);
    let k_valid = TestDeviceKey::from_byte(30);
    let k_att = TestDeviceKey::from_byte(31);

    let sig_valid = sign_trust_record(
        signer.as_ref(),
        "dev-valid",
        "client",
        &k_valid.spki_b64,
        1,
        false,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let sig_role = sign_trust_record(
        signer.as_ref(),
        "dev-tamper-role",
        "client",
        &k_valid.spki_b64,
        1,
        false,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let sig_rev = sign_trust_record(
        signer.as_ref(),
        "dev-tamper-revoked",
        "client",
        &k_valid.spki_b64,
        2,
        true,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));

    let records = vec![
        PairedDeviceRecord {
            device_id: "dev-valid".to_owned(),
            role: "client".to_owned(),
            public_key_b64: k_valid.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some(sig_valid),
            updated_at_ms: 1,
        },
        PairedDeviceRecord {
            device_id: "dev-tamper-role".to_owned(),
            role: "notifier".to_owned(), // 篡改 role
            public_key_b64: k_valid.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some(sig_role),
            updated_at_ms: 2,
        },
        PairedDeviceRecord {
            device_id: "dev-tamper-pubkey".to_owned(),
            role: "client".to_owned(),
            public_key_b64: k_att.spki_b64, // 篡改公钥
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some("AAAA".repeat(16)),
            updated_at_ms: 3,
        },
        PairedDeviceRecord {
            device_id: "dev-tamper-revoked".to_owned(),
            role: "client".to_owned(),
            public_key_b64: k_valid.spki_b64.clone(),
            auth_generation: 2,
            revoked: false, // 已撤销记录被离线篡改回未撤销
            push_target_id: None,
            record_signature: Some(sig_rev),
            updated_at_ms: 4,
        },
        PairedDeviceRecord {
            device_id: "dev-missing-sig".to_owned(),
            role: "client".to_owned(),
            public_key_b64: k_valid.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: None,
            updated_at_ms: 5,
        },
    ];

    let now = 1_700_000_000_i64;
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock(Arc::new(move || now));
    let gate = TrustGate::new(9, test_owner(), Box::new(verifier));
    let report = gate
        .load_verified_records(signer.node_id(), signer.spki_der(), &records)
        .unwrap_or_else(|e| panic!("{e:?}"));

    assert_eq!(report.loaded_count, 1);
    assert_eq!(report.tampered_notices.len(), 4);
    assert_eq!(gate.tampered_record_count(), 4);

    // 脱敏告警日志不得含公钥 Base64。
    for notice in &report.tampered_notices {
        assert!(!notice.device_id_hash.contains(&k_valid.spki_b64));
    }

    // dev-valid 可准入，其余 4 个篡改设备一律拒绝。
    let valid_jws = k_valid.sign_standard_jws(
        "dev-valid",
        signer.node_id(),
        signer.identity_fingerprint(),
        now,
        now + 30,
        "jti-valid-00000001",
        "ws",
    );
    let grant = gate
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-valid".to_owned(),
                compact_jws: valid_jws,
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(grant.access_scope(), AccessScope::RemoteClient);

    for bad_id in [
        "dev-tamper-role",
        "dev-tamper-pubkey",
        "dev-tamper-revoked",
        "dev-missing-sig",
    ] {
        let jws = k_valid.sign_standard_jws(
            bad_id,
            signer.node_id(),
            signer.identity_fingerprint(),
            now,
            now + 30,
            &format!("jti-{bad_id}-0001"),
            "ws",
        );
        assert_eq!(
            gate.admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: bad_id.to_owned(),
                    compact_jws: jws,
                },
            )
            .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    // 管理员重新签署覆盖其中一个篡改设备，计数随之减 1；不可回退旧代际。
    let admin = gate
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let admin_tok = admin.admin_token().unwrap_or_else(|| unreachable!());
    let repaired_sig = sign_trust_record(
        signer.as_ref(),
        "dev-missing-sig",
        "client",
        &k_valid.spki_b64,
        1,
        false,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let _ = gate
        .apply_persisted_device_record(
            admin_tok,
            &PairedDeviceRecord {
                device_id: "dev-missing-sig".to_owned(),
                role: "client".to_owned(),
                public_key_b64: k_valid.spki_b64,
                auth_generation: 1,
                revoked: false,
                push_target_id: None,
                record_signature: Some(repaired_sig),
                updated_at_ms: 99,
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(gate.tampered_record_count(), 3);
}

#[test]
#[allow(clippy::too_many_lines)]
fn trst_003_es256_jws_verifier_positive_12_negatives_poison_and_capacity() {
    let signer = node_signer(4);
    let now_cell = Arc::new(AtomicI64::new(1_700_000_000));
    let clock_fn = {
        let c = Arc::clone(&now_cell);
        Arc::new(move || c.load(Ordering::Acquire))
    };

    let dev_client = TestDeviceKey::from_byte(40);
    let dev_notifier = TestDeviceKey::from_byte(41);
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock(clock_fn);

    let gate = TrustGate::new(10, test_owner(), Box::new(verifier));
    let admin = gate
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let admin_tok = admin.admin_token().unwrap_or_else(|| unreachable!());

    let records = vec![
        PairedDeviceRecord {
            device_id: "dev-client".to_owned(),
            role: "client".to_owned(),
            public_key_b64: dev_client.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some(
                sign_trust_record(
                    signer.as_ref(),
                    "dev-client",
                    "client",
                    &dev_client.spki_b64,
                    1,
                    false,
                    None,
                )
                .unwrap_or_else(|e| panic!("{e:?}")),
            ),
            updated_at_ms: 1,
        },
        PairedDeviceRecord {
            device_id: "dev-notifier".to_owned(),
            role: "notifier".to_owned(),
            public_key_b64: dev_notifier.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: Some("pt-1".to_owned()),
            record_signature: Some(
                sign_trust_record(
                    signer.as_ref(),
                    "dev-notifier",
                    "notifier",
                    &dev_notifier.spki_b64,
                    1,
                    false,
                    Some("pt-1"),
                )
                .unwrap_or_else(|e| panic!("{e:?}")),
            ),
            updated_at_ms: 1,
        },
        PairedDeviceRecord {
            device_id: "dev-revoked".to_owned(),
            role: "client".to_owned(),
            public_key_b64: dev_client.spki_b64.clone(),
            auth_generation: 2,
            revoked: true,
            push_target_id: None,
            record_signature: Some(
                sign_trust_record(
                    signer.as_ref(),
                    "dev-revoked",
                    "client",
                    &dev_client.spki_b64,
                    2,
                    true,
                    None,
                )
                .unwrap_or_else(|e| panic!("{e:?}")),
            ),
            updated_at_ms: 1,
        },
    ];
    let _ = gate
        .load_verified_records(signer.node_id(), signer.spki_der(), &records)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let _ = admin_tok;

    let now = now_cell.load(Ordering::Acquire);
    let node_id = signer.node_id();
    let fp = signer.identity_fingerprint();

    // 1. 正向核验 Client & Notifier，RejectAll 仍拒入。
    let ok_client_jws = dev_client.sign_standard_jws(
        "dev-client",
        node_id,
        fp,
        now,
        now + 60,
        "jti-client-000001",
        "ws",
    );
    let client_assertion = DeviceAssertion {
        device_id: "dev-client".to_owned(),
        compact_jws: ok_client_jws.clone(),
    };
    let dbg = format!("{client_assertion:?}");
    assert!(dbg.contains("[REDACTED]") && !dbg.contains(&ok_client_jws));
    let client_grant = gate
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &client_assertion,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(client_grant.access_scope(), AccessScope::RemoteClient);
    assert!(client_grant.owner_token().is_none() && client_grant.admin_token().is_none());
    assert!(!RejectAllDeviceSignatures.verify(&dev_client.spki_der, &client_assertion));

    let ok_notifier_jws = dev_notifier.sign_standard_jws(
        "dev-notifier",
        node_id,
        fp,
        now,
        now + 60,
        "jti-notif-0000001",
        "blob",
    );
    let notif_grant = gate
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-notifier".to_owned(),
                compact_jws: ok_notifier_jws,
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(notif_grant.access_scope(), AccessScope::RemoteNotifier);
    assert!(notif_grant.read_token().is_none() && notif_grant.admin_token().is_none());

    // 2. 12+ 类负向安全矩阵全部返回 Unauthorized。
    let mut bad_cases: Vec<(ClientKind, &str, String)> = Vec::new();
    // (a) 签名篡改 1 字节
    let mut flipped = ok_client_jws.clone();
    let last = flipped.pop().unwrap_or('A');
    flipped.push(if last == 'A' { 'B' } else { 'A' });
    bad_cases.push((ClientKind::RemoteSessionClient, "dev-client", flipped));
    // (b) 超 8 KiB
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        format!("{}.{}", ok_client_jws, "a".repeat(9000)),
    ));
    // (c) alg="none" & alg="HS256" & typ 错误
    let claims_ok = format!(
        r#"{{"iss":"dev-client","aud":"{node_id}","spki":"{fp}","iat":{now},"exp":{},"jti":"jti-bad-alg-00001","scope":"ws"}}"#,
        now + 30
    );
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_jws(r#"{"alg":"none","typ":"auriga-device+jwt"}"#, &claims_ok),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_jws(r#"{"alg":"HS256","typ":"auriga-device+jwt"}"#, &claims_ok),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_jws(r#"{"alg":"ES256","typ":"wrong-typ"}"#, &claims_ok),
    ));
    // (d) iss 不一致
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "other-dev",
            node_id,
            fp,
            now,
            now + 30,
            "jti-bad-iss-00001",
            "ws",
        ),
    ));
    // (e) aud 跨节点
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            "node_other",
            fp,
            now,
            now + 30,
            "jti-bad-aud-00001",
            "ws",
        ),
    ));
    // (f) spki 跨指纹
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            &"00".repeat(32),
            now,
            now + 30,
            "jti-bad-spki-0001",
            "ws",
        ),
    ));
    // (g) exp <= iat 及 exp - iat == 121
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now,
            now,
            "jti-bad-exp1-0001",
            "ws",
        ),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now,
            now + 121,
            "jti-bad-exp2-0001",
            "ws",
        ),
    ));
    // (h) i64::MIN / i64::MAX 防整数溢出
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            i64::MIN,
            i64::MIN + 10,
            "jti-bad-min-00001",
            "ws",
        ),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            i64::MAX - 10,
            i64::MAX,
            "jti-bad-max-00001",
            "ws",
        ),
    ));
    // (i) 超出 ±60s 时钟窗口
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now + 61,
            now + 90,
            "jti-bad-fut-00001",
            "ws",
        ),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now - 90,
            now - 61,
            "jti-bad-old-00001",
            "ws",
        ),
    ));
    // (j) 未知或已撤销设备
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-unknown",
        dev_client.sign_standard_jws(
            "dev-unknown",
            node_id,
            fp,
            now,
            now + 30,
            "jti-bad-unk-00001",
            "ws",
        ),
    ));
    bad_cases.push((
        ClientKind::RemoteSessionClient,
        "dev-revoked",
        dev_client.sign_standard_jws(
            "dev-revoked",
            node_id,
            fp,
            now,
            now + 30,
            "jti-bad-rev-00001",
            "ws",
        ),
    ));
    // (k) Hello.clientKind 冲突
    bad_cases.push((
        ClientKind::RemoteNotifierRelay,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now,
            now + 30,
            "jti-bad-kind-0001",
            "ws",
        ),
    ));
    bad_cases.push((
        ClientKind::Unknown,
        "dev-client",
        dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now,
            now + 30,
            "jti-bad-unkk-0001",
            "ws",
        ),
    ));
    // (l) 同一 (device_id, jti) 重放
    bad_cases.push((ClientKind::RemoteSessionClient, "dev-client", ok_client_jws));

    for (idx, (kind, dev_id, bad_jws)) in bad_cases.into_iter().enumerate() {
        assert_eq!(
            gate.admit_remote(
                &HelloFrame::current(kind),
                &DeviceAssertion {
                    device_id: dev_id.to_owned(),
                    compact_jws: bad_jws,
                },
            )
            .err(),
            Some(ContractErrorCategory::Unauthorized),
            "negative case #{idx} must be rejected"
        );
    }

    // 3. 防污染：先提交篡改签名携带 jti_poison 失败，再提交合法签名仍必须通过一次随后重放被拒。
    let valid_poison_jws = dev_client.sign_standard_jws(
        "dev-client",
        node_id,
        fp,
        now,
        now + 30,
        "jti-poison-000001",
        "ws",
    );
    let mut bad_poison = valid_poison_jws.clone();
    let tail = bad_poison.pop().unwrap_or('a');
    bad_poison.push(if tail == 'a' { 'b' } else { 'a' });
    assert!(
        gate.admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client".to_owned(),
                compact_jws: bad_poison,
            },
        )
        .is_err()
    );
    assert!(
        gate.admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client".to_owned(),
                compact_jws: valid_poison_jws.clone(),
            },
        )
        .is_ok()
    );
    assert!(
        gate.admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client".to_owned(),
                compact_jws: valid_poison_jws,
            },
        )
        .is_err()
    );

    // 4. 防重放有界滑窗上限与过期淘汰验证。
    let verifier_cap = P256DeviceSignatureVerifier::new(node_id, fp)
        .with_clock(Arc::new(move || now))
        .with_replay_capacity(64);
    assert_eq!(verifier_cap.replay_cache_capacity(), 16_384);
    for idx in 0..100_u32 {
        let jws = dev_client.sign_standard_jws(
            "dev-client",
            node_id,
            fp,
            now,
            now + 60,
            &format!("jti-cap-{idx:09}"),
            "ws",
        );
        assert!(crate::domain::trust::DeviceSignatureVerifier::verify(
            &verifier_cap,
            &dev_client.spki_der,
            &DeviceAssertion {
                device_id: "dev-client".to_owned(),
                compact_jws: jws,
            }
        ));
    }
    assert!(verifier_cap.replay_cache_len() <= 64);
}

#[tokio::test]
#[allow(clippy::similar_names, clippy::too_many_lines)]
async fn trst_004_watch_paired_devices_concurrent_race_rbac_and_goodbye_disconnect() {
    let signer = node_signer(5);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));

    let k1 = TestDeviceKey::from_byte(50);
    let k2 = TestDeviceKey::from_byte(51);
    let k3 = TestDeviceKey::from_byte(52);

    let store = Arc::new(InMemoryControlStore::new());
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint());
    let trust = Arc::new(TrustGate::new(11, test_owner(), Box::new(verifier)));
    let mut cfg = AppConfig::new(signer.node_id());
    cfg.node_key_signer = Some(Arc::clone(&signer) as Arc<dyn NodeKeySigner>);
    let app = Arc::new(ControlPlaneApp::new(
        cfg,
        Arc::clone(&trust),
        Arc::clone(&store) as Arc<dyn ControlStore>,
        Arc::new(NoopRecovery),
        Arc::new(NoopWriteSink),
        Arc::new(DummyHarness),
    ));
    let registry = ConnectionRegistry::new();
    let shutdown = CancellationToken::new();
    let _inval_listener =
        registry.spawn_invalidation_listener(Arc::clone(&trust), shutdown.clone());

    // 1. LocalOwner 订阅 WatchTopic::PairedDevices
    let (owner_in, mut owner_out) = crate::ingress::open_in_process_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        shutdown.clone(),
    );
    owner_in
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let _welcome = owner_out.recv().await;

    owner_in
        .send(ClientFrame::Subscribe {
            subscription_id: "watch-devs".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::PairedDevices,
            },
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let init_watch = owner_out.recv().await.unwrap_or_else(|| unreachable!());
    assert!(matches!(
        init_watch,
        ServerFrame::WatchUpdate {
            revision: 1,
            state: WatchState::PairedDevices(ref devs),
            ..
        } if devs.is_empty()
    ));

    // 2. LocalOwner 批准 dev-race (K1)
    owner_in
        .send(ClientFrame::Command {
            request_id: "req-approve-1".to_owned(),
            command: CommandPayload::DeviceApprove(DeviceApproveParams {
                device_id: "dev-race".to_owned(),
                role: RemotePeerRole::Client,
                public_key_b64: k1.spki_b64.clone(),
            }),
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut saw_cmd_ok = false;
    let mut saw_watch_2 = false;
    for _ in 0..4 {
        if let Some(frame) = tokio::time::timeout(Duration::from_secs(2), owner_out.recv())
            .await
            .unwrap_or_else(|_| panic!("timeout waiting owner frames"))
        {
            match frame {
                ServerFrame::CommandResult {
                    outcome:
                        CommandOutcome::Ok {
                            response: CommandResponse::DeviceApprove(summary),
                        },
                    ..
                } => {
                    assert_eq!(summary.auth_generation, 1);
                    saw_cmd_ok = true;
                }
                ServerFrame::WatchUpdate {
                    revision: 2,
                    state: WatchState::PairedDevices(devs),
                    ..
                } => {
                    assert_eq!(devs.len(), 1);
                    assert_eq!(devs[0].device_id, "dev-race");
                    saw_watch_2 = true;
                }
                _ => {}
            }
        }
        if saw_cmd_ok && saw_watch_2 {
            break;
        }
    }
    assert!(saw_cmd_ok && saw_watch_2);

    // 3. 建立 dev-race 远程连接 conn_a (gen=1) 与另一 notifier 连接，核验 RBAC 拒绝调用 device_* 和 PairedDevices
    let jws_a = k1.sign_standard_jws(
        "dev-race",
        signer.node_id(),
        signer.identity_fingerprint(),
        now,
        now + 60,
        "jti-conn-a-000001",
        "ws",
    );
    let grant_a = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-race".to_owned(),
                compact_jws: jws_a,
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let (conn_a_in, mut conn_a_out) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_a,
        shutdown.clone(),
    );
    conn_a_in
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: None,
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = conn_a_out.recv().await;

    // RemoteClient 调用 device_list / device_approve / device_revoke 一律返回 Unauthorized
    for (idx, cmd) in [
        CommandPayload::DeviceList(EmptyCommandParams {}),
        CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: "dev-hack".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: k2.spki_b64.clone(),
        }),
        CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "dev-race".to_owned(),
        }),
    ]
    .into_iter()
    .enumerate()
    {
        conn_a_in
            .send(ClientFrame::Command {
                request_id: format!("rc-deny-{idx}"),
                command: cmd,
            })
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let resp = conn_a_out.recv().await.unwrap_or_else(|| unreachable!());
        assert!(matches!(
            resp,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));
    }

    // RemoteClient 订阅 PairedDevices 返回 SubscriptionRejected(Unauthorized)
    conn_a_in
        .send(ClientFrame::Subscribe {
            subscription_id: "sub-bad".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::PairedDevices,
            },
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let sub_rej = conn_a_out.recv().await.unwrap_or_else(|| unreachable!());
    assert!(matches!(
        sub_rej,
        ServerFrame::SubscriptionRejected {
            category: ContractErrorCategory::Unauthorized,
            ..
        }
    ));

    // 4. 重配对 dev-race (K2) -> conn_a 收到 RepairingInvalidated Goodbye 并断开
    let local_admin = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let admin_tok = local_admin.admin_token().unwrap_or_else(|| unreachable!());
    let repaired = app
        .device_approve(
            admin_tok,
            DeviceApproveParams {
                device_id: "dev-race".to_owned(),
                role: RemotePeerRole::Client,
                public_key_b64: k2.spki_b64.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(repaired.auth_generation, 2);
    let goodbye_a = tokio::time::timeout(Duration::from_secs(2), conn_a_out.recv())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting goodbye_a"))
        .unwrap_or_else(|| unreachable!());
    assert_eq!(
        goodbye_a,
        ServerFrame::Goodbye {
            reason: DisconnectReason::RepairingInvalidated
        }
    );

    // 5. 用 K2 重连 conn_b (gen=2) 后并发拉起 approve(K3) 与 revoke
    let jws_b = k2.sign_standard_jws(
        "dev-race",
        signer.node_id(),
        signer.identity_fingerprint(),
        now,
        now + 60,
        "jti-conn-b-000001",
        "ws",
    );
    let grant_b = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-race".to_owned(),
                compact_jws: jws_b,
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let (conn_b_in, mut conn_b_out) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_b,
        shutdown.clone(),
    );
    conn_b_in
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: None,
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = conn_b_out.recv().await;

    let app_1 = Arc::clone(&app);
    let trust_1 = Arc::clone(&trust);
    let k3_b64 = k3.spki_b64;
    let t1 = tokio::spawn(async move {
        let g = trust_1
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(test_owner()),
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        app_1
            .device_approve(
                g.admin_token().unwrap_or_else(|| unreachable!()),
                DeviceApproveParams {
                    device_id: "dev-race".to_owned(),
                    role: RemotePeerRole::Client,
                    public_key_b64: k3_b64,
                },
            )
            .await
    });
    let app_2 = Arc::clone(&app);
    let trust_2 = Arc::clone(&trust);
    let t2 = tokio::spawn(async move {
        let g = trust_2
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(test_owner()),
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        app_2
            .device_revoke(
                g.admin_token().unwrap_or_else(|| unreachable!()),
                DeviceRevokeParams {
                    device_id: "dev-race".to_owned(),
                },
            )
            .await
    });
    let (r1, r2) = tokio::join!(t1, t2);
    assert!(r1.unwrap_or_else(|e| panic!("{e}")).is_ok());
    assert!(r2.unwrap_or_else(|e| panic!("{e}")).is_ok());

    let goodbye_b = tokio::time::timeout(Duration::from_secs(2), conn_b_out.recv())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting goodbye_b"))
        .unwrap_or_else(|| unreachable!());
    assert!(matches!(
        goodbye_b,
        ServerFrame::Goodbye {
            reason: DisconnectReason::RepairingInvalidated | DisconnectReason::DeviceRevoked
        }
    ));

    // 确认最终控制面持久化账本签名与认证代际 100% 匹配并可被节点公钥验签
    let persisted = store
        .list_paired_device_records()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(persisted.len(), 1);
    assert!(verify_trust_record_signature(
        signer.node_id(),
        signer.spki_der(),
        &persisted[0]
    ));
    let mem_list = trust
        .list_device_summaries()
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(mem_list[0].auth_generation, persisted[0].auth_generation);
    assert_eq!(mem_list[0].revoked, persisted[0].revoked);

    shutdown.cancel();
}

#[test]
#[allow(clippy::too_many_lines)]
fn trst_005_scope_isolation_dynamic_spki_and_no_replay_pollution() {
    let now = 1_796_400_000_i64;
    let clock = Arc::new(move || now);
    let spki_self = "11".repeat(32);
    let spki_custom = "22".repeat(32);

    let verifier =
        P256DeviceSignatureVerifier::new("node_trst_005", spki_self.clone()).with_clock(clock);
    let trust = TrustGate::new(7, test_owner(), Box::new(verifier));

    let k_client = TestDeviceKey::from_byte(11);
    let k_notifier = TestDeviceKey::from_byte(12);
    let local_admin = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let admin = local_admin.admin_token().unwrap_or_else(|| unreachable!());
    trust
        .approve_pairing(
            admin,
            crate::domain::trust::PairedDevice {
                device_id: "dev-client".to_owned(),
                kind: crate::domain::trust::PairedDeviceKind::Client,
                public_key: k_client.spki_der.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    trust
        .approve_pairing(
            admin,
            crate::domain::trust::PairedDevice {
                device_id: "dev-notifier".to_owned(),
                kind: crate::domain::trust::PairedDeviceKind::Notifier {
                    notifier_scope_id: 99,
                },
                public_key: k_notifier.spki_der.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

    let jws_ws = k_client.sign_standard_jws(
        "dev-client",
        "node_trst_005",
        &spki_self,
        now,
        now + 60,
        "jti-ws-only-000001",
        "ws",
    );
    let jws_blob = k_client.sign_standard_jws(
        "dev-client",
        "node_trst_005",
        &spki_self,
        now,
        now + 60,
        "jti-blob-only-0001",
        "blob",
    );
    let jws_notifier_blob = k_notifier.sign_standard_jws(
        "dev-notifier",
        "node_trst_005",
        &spki_self,
        now,
        now + 60,
        "jti-notifier-blob1",
        "blob",
    );

    let ws_hello = HelloFrame::current(ClientKind::RemoteSessionClient);
    let assert_ws = DeviceAssertion {
        device_id: "dev-client".to_owned(),
        compact_jws: jws_ws.clone(),
    };
    let assert_blob = DeviceAssertion {
        device_id: "dev-client".to_owned(),
        compact_jws: jws_blob.clone(),
    };

    // 1. 错域（ws 断言发往 blob 上下文）被拒且不得污染 (device_id, jti) 防重放滑窗。
    assert_eq!(
        trust
            .authorize_remote_blob_access(&assert_ws, &spki_self)
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    assert_eq!(
        trust
            .admit_remote_with_context(&ws_hello, &assert_blob, &spki_self, "ws")
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    // 同一 jws_ws / jws_blob 在正确上下文首次仍必须获准，再次重放则被拒。
    let ws_grant = trust
        .admit_remote_with_context(&ws_hello, &assert_ws, &spki_self, "ws")
        .unwrap_or_else(|e| panic!("错域未污染防重放窗，正确 ws 上下文必须首次通过：{e:?}"));
    assert_eq!(ws_grant.access_scope(), AccessScope::RemoteClient);
    assert!(
        !format!("{assert_ws:?}").contains(&jws_ws),
        "Debug 输出绝不泄漏 compact_jws"
    );
    assert_eq!(
        trust
            .admit_remote_with_context(&ws_hello, &assert_ws, &spki_self, "ws")
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    let blob_grant = trust
        .authorize_remote_blob_access(&assert_blob, &spki_self)
        .unwrap_or_else(|e| panic!("blob 上下文首次必须通过：{e:?}"));
    assert!(blob_grant.read_token().is_some());
    assert!(blob_grant.write_token().is_some());

    // RemoteNotifier 虽通过 blob 验签，但绝无 read_token / write_token（供网关返 403）。
    let notifier_grant = trust
        .authorize_remote_blob_access(
            &DeviceAssertion {
                device_id: "dev-notifier".to_owned(),
                compact_jws: jws_notifier_blob,
            },
            &spki_self,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(notifier_grant.access_scope(), AccessScope::RemoteNotifier);
    assert!(notifier_grant.read_token().is_none());
    assert!(notifier_grant.write_token().is_none());

    // 2. 动态切换至自定义证书 SPKI_CUSTOM：旧 SPKI_SELF 断言被拒（不污染滑窗），新 SPKI_CUSTOM 立即获准。
    let jws_old_spki = k_client.sign_standard_jws(
        "dev-client",
        "node_trst_005",
        &spki_self,
        now,
        now + 60,
        "jti-custom-switch1",
        "ws",
    );
    let jws_new_spki_ws = k_client.sign_standard_jws(
        "dev-client",
        "node_trst_005",
        &spki_custom,
        now,
        now + 60,
        "jti-custom-ws-0001",
        "ws",
    );
    let jws_new_spki_blob = k_client.sign_standard_jws(
        "dev-client",
        "node_trst_005",
        &spki_custom,
        now,
        now + 60,
        "jti-custom-blob-01",
        "blob",
    );
    assert_eq!(
        trust
            .admit_remote_with_context(
                &ws_hello,
                &DeviceAssertion {
                    device_id: "dev-client".to_owned(),
                    compact_jws: jws_old_spki,
                },
                &spki_custom,
                "ws",
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    assert!(
        trust
            .admit_remote_with_context(
                &ws_hello,
                &DeviceAssertion {
                    device_id: "dev-client".to_owned(),
                    compact_jws: jws_new_spki_ws,
                },
                &spki_custom,
                "ws",
            )
            .is_ok()
    );
    assert!(
        trust
            .authorize_remote_blob_access(
                &DeviceAssertion {
                    device_id: "dev-client".to_owned(),
                    compact_jws: jws_new_spki_blob,
                },
                &spki_custom,
            )
            .is_ok()
    );
}

struct MockToggleRemotePort {
    status: std::sync::Mutex<crate::ports::remote_gateway::RemoteGatewayStatusSnapshot>,
}

impl MockToggleRemotePort {
    fn new(spki_hex: String) -> Self {
        Self {
            status: std::sync::Mutex::new(
                crate::ports::remote_gateway::RemoteGatewayStatusSnapshot {
                    enabled: false,
                    listen_addr: None,
                    tls_mode: None,
                    tls_spki_fingerprint: Some(spki_hex),
                    active_remote_connections: 0,
                },
            ),
        }
    }
}

impl crate::ports::remote_gateway::RemoteGatewayPort for MockToggleRemotePort {
    fn current_status(&self) -> crate::ports::remote_gateway::RemoteGatewayStatusSnapshot {
        self.status.lock().map_or_else(
            |_| crate::ports::remote_gateway::RemoteGatewayStatusSnapshot::default(),
            |g| g.clone(),
        )
    }

    fn enable(
        &self,
        req: crate::ports::remote_gateway::RemoteEnableRequest,
    ) -> crate::ports::harness::BoxFuture<
        '_,
        Result<
            crate::ports::remote_gateway::RemoteGatewayStatusSnapshot,
            (ContractErrorCategory, String),
        >,
    > {
        Box::pin(async move {
            let mut g = self.status.lock().map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "锁异常".to_owned(),
                )
            })?;
            g.enabled = true;
            g.listen_addr = Some(
                req.listen_addr
                    .unwrap_or_else(|| "127.0.0.1:9443".to_owned()),
            );
            g.tls_mode = Some(auriga_contract::RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned);
            if g.tls_spki_fingerprint.is_none() {
                g.tls_spki_fingerprint = Some("aa".repeat(32));
            }
            Ok(g.clone())
        })
    }

    fn disable(
        &self,
    ) -> crate::ports::harness::BoxFuture<
        '_,
        Result<
            crate::ports::remote_gateway::RemoteGatewayStatusSnapshot,
            (ContractErrorCategory, String),
        >,
    > {
        Box::pin(async move {
            let mut g = self.status.lock().map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "锁异常".to_owned(),
                )
            })?;
            g.enabled = false;
            g.listen_addr = None;
            g.tls_mode = None;
            Ok(g.clone())
        })
    }
}

struct FailOnApproveStore {
    inner: Arc<InMemoryControlStore>,
    fail_approve: std::sync::atomic::AtomicBool,
}

impl ControlStore for FailOnApproveStore {
    fn readiness(
        &self,
    ) -> Result<crate::ports::control_store::StoreReadiness, ContractErrorCategory> {
        self.inner.readiness()
    }

    fn register_workspace(
        &self,
        record: crate::ports::control_store::WorkspaceRecord,
    ) -> Result<crate::ports::control_store::WorkspaceRecord, ControlStoreError> {
        self.inner.register_workspace(record)
    }

    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<crate::ports::control_store::WorkspaceRecord>, ControlStoreError> {
        self.inner.get_workspace(workspace_id)
    }

    fn list_workspaces(
        &self,
    ) -> Result<Vec<crate::ports::control_store::WorkspaceRecord>, ControlStoreError> {
        self.inner.list_workspaces()
    }

    fn create_session(
        &self,
        record: crate::ports::control_store::SessionRecord,
    ) -> Result<crate::ports::control_store::SessionRecord, ControlStoreError> {
        self.inner.create_session(record)
    }

    fn get_session(
        &self,
        session_id: &str,
    ) -> Result<Option<crate::ports::control_store::SessionRecord>, ControlStoreError> {
        self.inner.get_session(session_id)
    }

    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<crate::ports::control_store::SessionRecord>, ControlStoreError> {
        self.inner.list_sessions(include_archived)
    }

    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<crate::ports::control_store::SessionRecord, ControlStoreError> {
        self.inner
            .update_session_title(session_id, title, updated_at_ms)
    }

    fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<crate::ports::control_store::SessionRecord, ControlStoreError> {
        self.inner
            .bind_native_session_id(session_id, native_session_id, updated_at_ms)
    }

    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<crate::ports::control_store::PersistentIdempotencyLookup, ControlStoreError> {
        self.inner.check_persistent_idempotency(
            client_id,
            request_id,
            fingerprint,
            now_ms,
            window_ms,
        )
    }

    fn record_persistent_idempotency(
        &self,
        entry: crate::ports::control_store::PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError> {
        self.inner
            .record_persistent_idempotency(entry, max_per_client, prune_before_ms)
    }

    fn record_approval_audit(
        &self,
        record: crate::ports::control_store::ApprovalAuditRecord,
    ) -> Result<(), ControlStoreError> {
        self.inner.record_approval_audit(record)
    }

    fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError> {
        self.inner
            .finalize_approval_audit(session_id, approval_id, committed)
    }

    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<crate::ports::control_store::ApprovalAuditRecord>, ControlStoreError> {
        self.inner.list_approval_audits(session_id)
    }

    fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
        updated_at_ms: i64,
    ) -> Result<crate::ports::control_store::SessionRecord, ControlStoreError> {
        self.inner
            .set_session_archived(session_id, archived, updated_at_ms)
    }

    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        self.inner.delete_session_hard(session_id)
    }

    fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<crate::ports::control_store::SessionRecord>, ControlStoreError> {
        self.inner
            .find_session_by_native_id(workspace_id, harness_id, native_session_id)
    }

    fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<crate::ports::control_store::NodeIdentityRecord, ControlStoreError> {
        self.inner
            .get_or_init_node_identity(default_node_id, default_fingerprint, now_ms)
    }

    fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<crate::ports::control_store::NodeIdentityRecord, ControlStoreError> {
        self.inner.rotate_node_identity_and_clear_paired_devices(
            new_node_id,
            new_fingerprint,
            now_ms,
        )
    }

    fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError> {
        self.inner.upsert_paired_device_record(record)
    }

    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        self.inner.list_paired_device_records()
    }

    fn approve_or_repair_device_record(
        &self,
        write: PairedDeviceWrite,
        sign_fn: crate::ports::control_store::TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError> {
        if self.fail_approve.load(Ordering::Acquire) {
            return Err(ControlStoreError::Unavailable("模拟落库失败".to_owned()));
        }
        self.inner.approve_or_repair_device_record(write, sign_fn)
    }

    fn revoke_paired_device_record(
        &self,
        device_id: &str,
        updated_at_ms: i64,
        sign_fn: crate::ports::control_store::TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
        self.inner
            .revoke_paired_device_record(device_id, updated_at_ms, sign_fn)
    }

    fn backup_online_to_path(
        &self,
        dest_sqlite_path: &std::path::Path,
    ) -> Result<crate::ports::control_store::ControlBackupMetadata, ControlStoreError> {
        self.inner.backup_online_to_path(dest_sqlite_path)
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn trst_006_pairing_window_bounded_queue_rate_limit_and_pre_auth_channel() {
    use crate::domain::ops::{CommandDurability, command_durability};
    use crate::domain::trust::{
        PairingPollError, PairingSubmitError, PendingPairingRegistry, ct_eq,
    };
    use auriga_contract::{
        PairingRequestDecideParams, PairingRequestStatusWire, RemoteEnableParams,
        RemotePairingCodeParams,
    };

    // 1. 常量时间比较验证 + 持久级别静态判定校验。
    assert!(ct_eq(b"token-abc", b"token-abc"));
    assert!(!ct_eq(b"token-abc", b"token-abd"));
    assert!(!ct_eq(b"token-ab", b"token-abc"));
    assert!(!ct_eq(b"xoken-abc", b"token-abc"));
    assert_eq!(
        command_durability(&CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: "r1".to_owned(),
                approve: true,
            }
        )),
        CommandDurability::Persistent
    );
    for cmd in [
        CommandPayload::RemoteStatus(EmptyCommandParams {}),
        CommandPayload::RemoteEnable(RemoteEnableParams::default()),
        CommandPayload::RemoteDisable(EmptyCommandParams {}),
        CommandPayload::RemotePairingCode(RemotePairingCodeParams::default()),
        CommandPayload::PairingRequestsList(EmptyCommandParams {}),
    ] {
        assert_eq!(command_durability(&cmd), CommandDurability::Ephemeral);
    }

    let signer = Arc::new(
        InMemoryNodeKeySigner::from_seed([21_u8; 32], KeyProtectionLevel::DegradedKeyFile)
            .unwrap_or_else(|e| panic!("{e:?}")),
    );
    let now_ms = Arc::new(AtomicI64::new(1_796_400_000_000));
    let clock_for_reg = {
        let now_ms = Arc::clone(&now_ms);
        Arc::new(move || now_ms.load(Ordering::Acquire))
    };
    let clock_for_jws = {
        let now_ms = Arc::clone(&now_ms);
        Arc::new(move || now_ms.load(Ordering::Acquire) / 1000)
    };

    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock(clock_for_jws);
    let trust = Arc::new(TrustGate::new(9, test_owner(), Box::new(verifier)));
    let store = Arc::new(FailOnApproveStore {
        inner: Arc::new(InMemoryControlStore::new()),
        fail_approve: std::sync::atomic::AtomicBool::new(false),
    });

    let mut cfg = AppConfig::new(signer.node_id());
    cfg.node_key_signer = Some(Arc::clone(&signer) as Arc<dyn NodeKeySigner>);
    cfg.remote_gateway_port = Arc::new(MockToggleRemotePort::new(
        signer.identity_fingerprint().to_owned(),
    ));
    let pending_reg = Arc::new(PendingPairingRegistry::new().with_clock(clock_for_reg));
    let app = Arc::new(
        ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(NoopRecovery),
            Arc::new(NoopWriteSink),
            Arc::new(DummyHarness),
        )
        .with_pending_pairings(pending_reg),
    );
    let registry = ConnectionRegistry::new();
    let shutdown = CancellationToken::new();

    let local_owner = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let owner_admin = local_owner.admin_token().unwrap_or_else(|| unreachable!());

    // 2. 网关未开时 issue_pairing_code 报错；开启后默认 30s 下限校验；RemoteClient / Notifier 越权一律拒绝。
    assert_eq!(
        app.remote_pairing_code(owner_admin, RemotePairingCodeParams::default())
            .err(),
        Some(ContractErrorCategory::InvalidRequest)
    );
    let enabled = app
        .remote_enable(owner_admin, RemoteEnableParams::default())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(enabled.enabled);
    for bad_ttl in [0, 29, 601] {
        assert_eq!(
            app.remote_pairing_code(
                owner_admin,
                RemotePairingCodeParams {
                    advertise_url: None,
                    ttl_seconds: Some(bad_ttl),
                },
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
    }
    let code = app
        .remote_pairing_code(
            owner_admin,
            RemotePairingCodeParams {
                advertise_url: Some("https://127.0.0.1:9443".to_owned()),
                ttl_seconds: Some(30),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(code.pairing_code.starts_with("auriga-pair:v1:"));
    let code_dbg = format!("{code:?}");
    assert!(!code_dbg.contains(&code.pairing_token));
    assert!(!code_dbg.contains(&code.pairing_code));

    // 3. 占满 Pending 8 条后第 9 条 429；错 token 返回 InvalidPairingToken；批准与拒绝释放 Pending 名额且独立轮询缓存不挤占。
    let k1 = TestDeviceKey::from_byte(31);
    let first = app
        .submit_remote_pairing_request(&code.pairing_token, "dev-p0", "client", &k1.spki_b64)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        app.submit_remote_pairing_request("wrong-token", "dev-bad", "client", &k1.spki_b64)
            .err(),
        Some(PairingSubmitError::InvalidPairingToken)
    );
    for idx in 1..8 {
        let kd = TestDeviceKey::from_byte(40 + u8::try_from(idx).unwrap_or(1));
        app.submit_remote_pairing_request(
            &code.pairing_token,
            &format!("dev-p{idx}"),
            "client",
            &kd.spki_b64,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert_eq!(
        app.submit_remote_pairing_request(&code.pairing_token, "dev-p8", "client", &k1.spki_b64)
            .err(),
        Some(PairingSubmitError::RateLimitedOrFull)
    );

    // 模拟写库失败时不丢失 Pending 记录。
    store.fail_approve.store(true, Ordering::Release);
    assert_eq!(
        app.pairing_request_decide(
            owner_admin,
            PairingRequestDecideParams {
                request_id: first.request_id.clone(),
                approve: true,
            },
        )
        .await
        .err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    assert_eq!(
        app.pairing_requests_list(owner_admin)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .requests
            .len(),
        8
    );

    // 恢复落库后批准 first（同时拒绝 dev-p1）并验证释放名额与独立轮询缓存。
    store.fail_approve.store(false, Ordering::Release);
    let watch_rx = app.subscribe_watch_revisions();
    let decided_ok = app
        .pairing_request_decide(
            owner_admin,
            PairingRequestDecideParams {
                request_id: first.request_id.clone(),
                approve: true,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(decided_ok.status, PairingRequestStatusWire::Approved);
    assert!(watch_rx.has_changed().unwrap_or(false));

    let list_after = app
        .pairing_requests_list(owner_admin)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(list_after.requests.len(), 7);
    let reject_id = list_after.requests[0].request_id.clone();
    let decided_rej = app
        .pairing_request_decide(
            owner_admin,
            PairingRequestDecideParams {
                request_id: reject_id.clone(),
                approve: false,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(decided_rej.status, PairingRequestStatusWire::Rejected);

    // 释出槽位后仍可接纳新请求。
    app.submit_remote_pairing_request(&code.pairing_token, "dev-p-new", "notifier", &k1.spki_b64)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let polled = app
        .poll_remote_pairing_request(&first.request_id, &first.poll_token)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(polled.status, PairingRequestStatusWire::Approved);
    assert_eq!(
        app.poll_remote_pairing_request(&first.request_id, "bad-poll")
            .err(),
        Some(PairingPollError::Unauthorized)
    );

    // 4. 批准设备以单次 Hello 走 open_pre_authenticated_channel 直接收 Welcome，且验证远程无法调用管控命令与撤销即刻断开。
    let sec_now = now_ms.load(Ordering::Acquire) / 1000;
    let ws_jws = k1.sign_standard_jws(
        "dev-p0",
        signer.node_id(),
        signer.identity_fingerprint(),
        sec_now,
        sec_now + 60,
        "jti-preauth-000001",
        "ws",
    );
    let ws_hello = HelloFrame::current(ClientKind::RemoteSessionClient);
    let remote_grant = trust
        .admit_remote_with_context(
            &ws_hello,
            &DeviceAssertion {
                device_id: "dev-p0".to_owned(),
                compact_jws: ws_jws,
            },
            signer.identity_fingerprint(),
            "ws",
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let (in_tx, mut out_rx) = crate::ingress::open_pre_authenticated_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        remote_grant,
        &ws_hello,
        shutdown.clone(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));

    // 首帧必须直接是 Welcome，无需客户端发第二次 Hello。
    let first_frame = tokio::time::timeout(Duration::from_secs(1), out_rx.recv())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting welcome"))
        .unwrap_or_else(|| unreachable!());
    assert!(matches!(first_frame, ServerFrame::Welcome { .. }));

    // 远程客户端调用管控指令（如 pairing_requests_list / remote_status）必须返 Unauthorized。
    in_tx
        .send(ClientFrame::Command {
            request_id: "req-unauth-remote".to_owned(),
            command: CommandPayload::PairingRequestsList(EmptyCommandParams {}),
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let cmd_res = tokio::time::timeout(Duration::from_secs(1), out_rx.recv())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting cmd_res"))
        .unwrap_or_else(|| unreachable!());
    assert!(matches!(
        cmd_res,
        ServerFrame::CommandResult {
            outcome: CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            },
            ..
        }
    ));

    // 撤销 dev-p0 后应实时收到 Goodbye(DeviceRevoked)。
    app.device_revoke(
        owner_admin,
        DeviceRevokeParams {
            device_id: "dev-p0".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let bye = tokio::time::timeout(Duration::from_secs(1), out_rx.recv())
        .await
        .unwrap_or_else(|_| panic!("timeout waiting goodbye"))
        .unwrap_or_else(|| unreachable!());
    assert_eq!(
        bye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked
        }
    );

    // 5. 推进时钟越过 TTL 验证所有配对窗口关闭后提交返 WindowClosed (404)，且超过滑窗限流返 RateLimitedOrFull。
    now_ms.fetch_add(40_000, Ordering::AcqRel);
    assert_eq!(
        app.submit_remote_pairing_request(&code.pairing_token, "dev-late", "client", &k1.spki_b64)
            .err(),
        Some(PairingSubmitError::WindowClosed)
    );

    // 滑窗速率限制验证：16 次以内不触发限流，第 17 次触发 RateLimitedOrFull。
    let mut cfg_short = AppConfig::new(signer.node_id());
    cfg_short.min_pairing_ttl_seconds = 1;
    cfg_short.remote_gateway_port = Arc::new(MockToggleRemotePort::new(
        signer.identity_fingerprint().to_owned(),
    ));
    let reg_rate = Arc::new(PendingPairingRegistry::new());
    let app_rate = Arc::new(
        ControlPlaneApp::new(
            cfg_short,
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(NoopRecovery),
            Arc::new(NoopWriteSink),
            Arc::new(DummyHarness),
        )
        .with_pending_pairings(reg_rate),
    );
    app_rate
        .remote_enable(owner_admin, RemoteEnableParams::default())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let short_code = app_rate
        .remote_pairing_code(
            owner_admin,
            RemotePairingCodeParams {
                advertise_url: None,
                ttl_seconds: Some(1),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    for _ in 0..16 {
        let _ = app_rate.submit_remote_pairing_request("wrong", "dev-rate", "client", &k1.spki_b64);
    }
    assert_eq!(
        app_rate
            .submit_remote_pairing_request(
                &short_code.pairing_token,
                "dev-rate",
                "client",
                &k1.spki_b64
            )
            .err(),
        Some(PairingSubmitError::RateLimitedOrFull)
    );

    // 写库提交后若原 Pending 记录在异步窗口期恰好过期，finalize_approved_decision 仍须保持账本与轮询一致。
    let race_now_ms = Arc::new(AtomicI64::new(10_000));
    let race_clock = {
        let race_now_ms = Arc::clone(&race_now_ms);
        Arc::new(move || race_now_ms.load(Ordering::Acquire))
    };
    let race_reg = Arc::new(PendingPairingRegistry::new().with_clock(race_clock));
    let race_code = race_reg
        .issue_window(
            signer.node_id(),
            "https://127.0.0.1:9443",
            signer.identity_fingerprint(),
            30,
            1,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let race_sub = race_reg
        .submit_request(
            &race_code.pairing_token,
            "dev-race-ttl",
            "client",
            &k1.spki_b64,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let snapshot = race_reg
        .get_pending_for_decision(&race_sub.request_id)
        .unwrap_or_else(|e| panic!("{e:?}"));
    race_now_ms.store(snapshot.expires_at_ms.saturating_add(1), Ordering::Release);
    assert_eq!(
        race_reg.finalize_approved_decision(snapshot),
        Ok(PairingRequestStatusWire::Approved)
    );
    let race_poll = race_reg
        .poll_request(&race_sub.request_id, &race_sub.poll_token)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(race_poll.status, PairingRequestStatusWire::Approved);

    shutdown.cancel();
}

struct MockStorageMaintenancePort {
    stats_calls: std::sync::atomic::AtomicUsize,
    compact_calls: std::sync::atomic::AtomicUsize,
    last_compact_archived: std::sync::Mutex<Vec<String>>,
}

impl MockStorageMaintenancePort {
    fn new() -> Self {
        Self {
            stats_calls: std::sync::atomic::AtomicUsize::new(0),
            compact_calls: std::sync::atomic::AtomicUsize::new(0),
            last_compact_archived: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl crate::ports::snapshot::StorageMaintenancePort for MockStorageMaintenancePort {
    fn query_storage_stats(
        &self,
        archived_session_ids: &[String],
    ) -> Result<auriga_contract::StorageStatsResult, ContractErrorCategory> {
        self.stats_calls.fetch_add(1, Ordering::SeqCst);
        Ok(auriga_contract::StorageStatsResult {
            control_db_bytes: 2048,
            transcript_db_bytes: 8192,
            eligible_archived_sessions: u64::try_from(archived_session_ids.len()).unwrap_or(0),
            native_harness_dirs: vec![auriga_contract::NativeHarnessStorageRef {
                harness_id: "codex".to_owned(),
                display_path: Some(r"C:\Users\secret\.codex".to_owned()),
                byte_len: 4096,
                file_count: 10,
                truncated: false,
            }],
            ..auriga_contract::StorageStatsResult::default()
        })
    }

    fn compact_cold_history(
        &self,
        archived_session_ids: &[String],
        _params: auriga_contract::StorageCompactColdParams,
    ) -> Result<auriga_contract::StorageCompactColdResult, ContractErrorCategory> {
        self.compact_calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.last_compact_archived.lock() {
            *guard = archived_session_ids.to_vec();
        }
        Ok(auriga_contract::StorageCompactColdResult {
            compacted_items: 4,
            compacted_sessions: u64::try_from(archived_session_ids.len()).unwrap_or(0),
            ..auriga_contract::StorageCompactColdResult::default()
        })
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn cstr_storage_ops_four_role_rbac_path_redaction_and_ephemeral_durability() {
    use crate::domain::ops::{CommandDurability, command_durability};
    use auriga_contract::{
        HostBackupCreateParams, StorageCompactColdParams, StorageCompactColdResult,
        StorageStatsResult,
    };

    assert_eq!(
        command_durability(&CommandPayload::StorageStats(EmptyCommandParams {})),
        CommandDurability::Ephemeral
    );
    assert_eq!(
        command_durability(&CommandPayload::StorageCompactCold(
            StorageCompactColdParams::default()
        )),
        CommandDurability::Ephemeral
    );

    let signer = node_signer(77);
    let now_sec = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1_796_400_000_i64, |d| {
            i64::try_from(d.as_secs()).unwrap_or(1_796_400_000)
        });
    let now_ms = now_sec.saturating_mul(1000);

    let dev_client = TestDeviceKey::from_byte(81);
    let dev_notifier = TestDeviceKey::from_byte(82);
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint());
    let trust = Arc::new(TrustGate::new(77, test_owner(), Box::new(verifier)));

    let records = vec![
        PairedDeviceRecord {
            device_id: "dev-client".to_owned(),
            role: "client".to_owned(),
            public_key_b64: dev_client.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some(
                sign_trust_record(
                    signer.as_ref(),
                    "dev-client",
                    "client",
                    &dev_client.spki_b64,
                    1,
                    false,
                    None,
                )
                .unwrap_or_else(|e| panic!("{e:?}")),
            ),
            updated_at_ms: 1,
        },
        PairedDeviceRecord {
            device_id: "dev-notifier".to_owned(),
            role: "notifier".to_owned(),
            public_key_b64: dev_notifier.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: Some("pt-82".to_owned()),
            record_signature: Some(
                sign_trust_record(
                    signer.as_ref(),
                    "dev-notifier",
                    "notifier",
                    &dev_notifier.spki_b64,
                    1,
                    false,
                    Some("pt-82"),
                )
                .unwrap_or_else(|e| panic!("{e:?}")),
            ),
            updated_at_ms: 1,
        },
    ];
    trust
        .load_verified_records(signer.node_id(), signer.spki_der(), &records)
        .unwrap_or_else(|e| panic!("{e:?}"));

    let store = Arc::new(InMemoryControlStore::new());
    store
        .register_workspace(crate::ports::control_store::WorkspaceRecord {
            workspace_id: "ws-1".to_owned(),
            canonical_path: "D:/repo".to_owned(),
            display_name: "repo".to_owned(),
            created_at_ms: 100,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    for (sid, archived, updated_at_ms) in [
        ("sess-arch-old", true, 1_000_i64),
        ("sess-arch-recent", true, now_ms),
        ("sess-live", false, 1_000_i64),
    ] {
        store
            .create_session(crate::ports::control_store::SessionRecord {
                session_id: sid.to_owned(),
                workspace_id: "ws-1".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: None,
                title: None,
                archived,
                created_at_ms: 100,
                updated_at_ms,
            })
            .unwrap_or_else(|e| panic!("{e}"));
    }

    let storage_port = Arc::new(MockStorageMaintenancePort::new());
    let mut cfg = AppConfig::new(signer.node_id());
    cfg.node_key_signer = Some(Arc::clone(&signer) as Arc<dyn NodeKeySigner>);
    cfg.storage_maintenance_port =
        Arc::clone(&storage_port) as Arc<dyn crate::ports::snapshot::StorageMaintenancePort>;
    let app = ControlPlaneApp::new(
        cfg,
        Arc::clone(&trust),
        Arc::clone(&store) as Arc<dyn ControlStore>,
        Arc::new(NoopRecovery),
        Arc::new(NoopWriteSink),
        Arc::new(DummyHarness),
    );

    let owner_grant = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let admin_grant = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let client_grant = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-client".to_owned(),
                compact_jws: dev_client.sign_standard_jws(
                    "dev-client",
                    signer.node_id(),
                    signer.identity_fingerprint(),
                    now_sec,
                    now_sec + 60,
                    "jti-storage-client-001",
                    "ws",
                ),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let notifier_grant = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-notifier".to_owned(),
                compact_jws: dev_notifier.sign_standard_jws(
                    "dev-notifier",
                    signer.node_id(),
                    signer.identity_fingerprint(),
                    now_sec,
                    now_sec + 60,
                    "jti-storage-notifier-001",
                    "ws",
                ),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

    // 1. LocalOwner & LocalAdmin 获取完整含展示路径的存储账单，并可执行瘦身
    for (label, grant) in [("owner", &owner_grant), ("admin", &admin_grant)] {
        let stats_out = app
            .execute_idempotent_command(
                grant,
                &format!("req-stats-{label}"),
                CommandPayload::StorageStats(EmptyCommandParams {}),
            )
            .await;
        assert!(matches!(
            stats_out,
            CommandOutcome::Ok {
                response: CommandResponse::StorageStats(StorageStatsResult {
                    eligible_archived_sessions: 2,
                    ref native_harness_dirs,
                    ..
                }),
            } if native_harness_dirs[0].display_path.as_deref() == Some(r"C:\Users\secret\.codex")
        ));

        let compact_out = app
            .execute_idempotent_command(
                grant,
                &format!("req-compact-{label}"),
                CommandPayload::StorageCompactCold(StorageCompactColdParams::default()),
            )
            .await;
        assert!(matches!(
            compact_out,
            CommandOutcome::Ok {
                response: CommandResponse::StorageCompactCold(StorageCompactColdResult {
                    compacted_sessions: 2,
                    ..
                }),
            }
        ));
    }

    // 2. RemoteClient 获准查看脱敏账单（display_path 强置 None），可按超期天数触发瘦身，但仍禁止本机专属管理操作
    let remote_stats_out = app
        .execute_idempotent_command(
            &client_grant,
            "req-stats-remote",
            CommandPayload::StorageStats(EmptyCommandParams {}),
        )
        .await;
    let remote_json = serde_json::to_string(&remote_stats_out).unwrap_or_default();
    assert!(!remote_json.contains(r"C:\Users\secret") && !remote_json.contains(".codex"));
    assert!(matches!(
        remote_stats_out,
        CommandOutcome::Ok {
            response: CommandResponse::StorageStats(StorageStatsResult {
                ref native_harness_dirs,
                ..
            }),
        } if native_harness_dirs[0].display_path.is_none()
    ));

    let remote_compact_out = app
        .execute_idempotent_command(
            &client_grant,
            "req-compact-remote-aged",
            CommandPayload::StorageCompactCold(StorageCompactColdParams {
                archived_min_age_days: Some(1),
                subagent_min_age_days: Some(7),
            }),
        )
        .await;
    assert!(matches!(
        remote_compact_out,
        CommandOutcome::Ok {
            response: CommandResponse::StorageCompactCold(StorageCompactColdResult {
                compacted_sessions: 1,
                ..
            }),
        }
    ));
    assert_eq!(
        storage_port
            .last_compact_archived
            .lock()
            .unwrap_or_else(|e| panic!("{e}"))
            .as_slice(),
        &["sess-arch-old".to_owned()]
    );

    for (idx, forbidden) in [
        CommandPayload::HostDoctor(EmptyCommandParams {}),
        CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: "D:/tmp/x.bak".to_owned(),
        }),
        CommandPayload::HostShutdown(EmptyCommandParams {}),
    ]
    .into_iter()
    .enumerate()
    {
        let res = app
            .execute_idempotent_command(&client_grant, &format!("req-forbidden-{idx}"), forbidden)
            .await;
        assert!(matches!(
            res,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
    }

    // 3. RemoteNotifier 严禁调用 storage_stats 与 storage_compact_cold，且不触发端口调用
    let before_stats = storage_port.stats_calls.load(Ordering::SeqCst);
    let before_compact = storage_port.compact_calls.load(Ordering::SeqCst);
    for (rid, cmd) in [
        (
            "req-notif-stats",
            CommandPayload::StorageStats(EmptyCommandParams {}),
        ),
        (
            "req-notif-compact",
            CommandPayload::StorageCompactCold(StorageCompactColdParams::default()),
        ),
    ] {
        let out = app
            .execute_idempotent_command(&notifier_grant, rid, cmd)
            .await;
        assert!(matches!(
            out,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
    }
    assert_eq!(
        storage_port.stats_calls.load(Ordering::SeqCst),
        before_stats
    );
    assert_eq!(
        storage_port.compact_calls.load(Ordering::SeqCst),
        before_compact
    );
}
