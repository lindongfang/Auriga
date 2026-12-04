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
