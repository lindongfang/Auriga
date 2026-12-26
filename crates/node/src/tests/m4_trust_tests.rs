use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use auriga_protocol::{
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
use crate::ports::harness::{BoxFuture, HarnessLaunchSpec, HarnessPort, OpenedHarnessSession};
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
    assert_eq!(
        P256DeviceSignatureVerifier::default_replay_cache_capacity(),
        16_384
    );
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
                    compact_jws: jws_old_spki.clone(),
                },
                &spki_custom,
                "ws",
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    // TRST-005：错指纹 jws_old_spki 遭 SPKI_CUSTOM 拒绝后绝不污染 (device_id, jti) 防重放滑窗，
    // 在匹配其原 SPKI_SELF 上下文时首次仍必须获准，随后再次重放才被拒绝。
    assert!(
        trust
            .admit_remote_with_context(
                &ws_hello,
                &DeviceAssertion {
                    device_id: "dev-client".to_owned(),
                    compact_jws: jws_old_spki.clone(),
                },
                &spki_self,
                "ws",
            )
            .is_ok(),
        "错指纹被拒的 jws_old_spki 不得污染防重放滑窗"
    );
    assert_eq!(
        trust
            .admit_remote_with_context(
                &ws_hello,
                &DeviceAssertion {
                    device_id: "dev-client".to_owned(),
                    compact_jws: jws_old_spki,
                },
                &spki_self,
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
            g.tls_mode = Some(auriga_protocol::RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned);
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

    fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        self.inner.has_persistent_key(client, request, now, window)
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

    fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
        updated_at_ms: i64,
    ) -> Result<crate::ports::control_store::SessionRecord, ControlStoreError> {
        self.inner
            .mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)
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

    fn upsert_push_target_record(
        &self,
        record: crate::ports::control_store::PushTargetRecord,
    ) -> Result<crate::ports::control_store::PushTargetRecord, ControlStoreError> {
        self.inner.upsert_push_target_record(record)
    }

    fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError> {
        self.inner.delete_push_target_for_client(client_device_id)
    }

    fn list_push_target_records(
        &self,
    ) -> Result<Vec<crate::ports::control_store::PushTargetRecord>, ControlStoreError> {
        self.inner.list_push_target_records()
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn trst_006_pairing_window_bounded_queue_rate_limit_and_pre_auth_channel() {
    use crate::domain::ops::{CommandDurability, command_durability};
    use crate::domain::trust::{
        PairingPollError, PairingSubmitError, PendingPairingRegistry, ct_eq,
    };
    use auriga_protocol::{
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
                granted_role: None,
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
                granted_role: None,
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
                granted_role: None,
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
                granted_role: None,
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
    let channel = crate::ingress::open_pre_authenticated_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        remote_grant,
        &ws_hello,
        shutdown.clone(),
        64,
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));

    let (in_tx, mut out_rx) = (channel.tx, channel.rx);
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
    tokio::time::timeout(Duration::from_secs(1), channel.invalidated.cancelled())
        .await
        .unwrap();
    assert_eq!(
        (channel.check)().map(|v| v.0),
        Some(DisconnectReason::DeviceRevoked)
    );
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), out_rx.recv()).await,
        Ok(None)
    ));

    // 5. 推进时钟越过 TTL 验证所有配对窗口关闭后提交返 WindowClosed (404)，且超过滑窗限流返 RateLimitedOrFull。
    now_ms.fetch_add(40_000, Ordering::AcqRel);
    assert_eq!(
        app.poll_remote_pairing_request(&first.request_id, &first.poll_token)
            .err(),
        Some(PairingPollError::NotFound)
    );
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
    assert!(
        race_reg
            .poll_request(&race_sub.request_id, &race_sub.poll_token)
            .is_ok()
    );
    race_reg
        .issue_window(
            signer.node_id(),
            "https://127.0.0.1:9443",
            signer.identity_fingerprint(),
            60,
            1,
        )
        .unwrap();
    race_now_ms.fetch_add(30_000, Ordering::AcqRel);
    assert!(
        race_reg
            .poll_request(&race_sub.request_id, &race_sub.poll_token)
            .is_ok()
    );
    race_now_ms.fetch_add(30_000, Ordering::AcqRel);
    assert_eq!(
        race_reg
            .poll_request(&race_sub.request_id, &race_sub.poll_token)
            .err(),
        Some(PairingPollError::NotFound)
    );
    let snapshot = race_reg
        .get_pending_for_decision(&race_sub.request_id)
        .unwrap_or_else(|e| panic!("{e:?}"));
    race_now_ms.store(snapshot.expires_at_ms.saturating_add(1), Ordering::Release);
    assert_eq!(
        race_reg.finalize_approved_decision(snapshot, RemotePeerRole::Client),
        Ok(PairingRequestStatusWire::Approved)
    );
    assert_eq!(
        race_reg
            .poll_request(&race_sub.request_id, &race_sub.poll_token)
            .err(),
        Some(PairingPollError::NotFound)
    );
    race_reg
        .issue_window(
            signer.node_id(),
            "https://127.0.0.1:9443",
            signer.identity_fingerprint(),
            30,
            1,
        )
        .unwrap();
    let race_poll = race_reg
        .poll_request(&race_sub.request_id, &race_sub.poll_token)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(race_poll.status, PairingRequestStatusWire::Approved);
    assert_eq!(race_poll.role, RemotePeerRole::Client);

    shutdown.cancel();
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn trst_009_pairing_role_downgrade_matrix_and_escalation_guard() {
    use crate::domain::trust::{PendingPairingRegistry, resolve_pairing_granted_role};
    use auriga_protocol::{
        PairingRequestDecideParams, PairingRequestStatusWire, RemoteEnableParams,
        RemotePairingCodeParams,
    };

    // 1. resolve_pairing_granted_role 全真值矩阵覆盖
    for req_role in [
        RemotePeerRole::Client,
        RemotePeerRole::Notifier,
        RemotePeerRole::Unknown,
    ] {
        assert_eq!(
            resolve_pairing_granted_role(req_role, false, None),
            Ok(None)
        );
        for bad_granted in [
            RemotePeerRole::Client,
            RemotePeerRole::Notifier,
            RemotePeerRole::Unknown,
        ] {
            assert_eq!(
                resolve_pairing_granted_role(req_role, false, Some(bad_granted)),
                Err(ContractErrorCategory::InvalidRequest)
            );
        }
    }
    for granted in [
        None,
        Some(RemotePeerRole::Client),
        Some(RemotePeerRole::Notifier),
        Some(RemotePeerRole::Unknown),
    ] {
        assert_eq!(
            resolve_pairing_granted_role(RemotePeerRole::Unknown, true, granted),
            Err(ContractErrorCategory::InvalidRequest)
        );
    }
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Client, true, None),
        Ok(Some(RemotePeerRole::Client))
    );
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Client, true, Some(RemotePeerRole::Client)),
        Ok(Some(RemotePeerRole::Client))
    );
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Client, true, Some(RemotePeerRole::Notifier)),
        Ok(Some(RemotePeerRole::Notifier))
    );
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Client, true, Some(RemotePeerRole::Unknown)),
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Notifier, true, None),
        Ok(Some(RemotePeerRole::Notifier))
    );
    assert_eq!(
        resolve_pairing_granted_role(
            RemotePeerRole::Notifier,
            true,
            Some(RemotePeerRole::Notifier)
        ),
        Ok(Some(RemotePeerRole::Notifier))
    );
    assert_eq!(
        resolve_pairing_granted_role(RemotePeerRole::Notifier, true, Some(RemotePeerRole::Client)),
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(
        resolve_pairing_granted_role(
            RemotePeerRole::Notifier,
            true,
            Some(RemotePeerRole::Unknown)
        ),
        Err(ContractErrorCategory::InvalidRequest)
    );

    // 2. finalize_approved_decision(..., Unknown) 防御性失败关闭，不移出原 Pending
    let def_reg = PendingPairingRegistry::new();
    let def_code = def_reg
        .issue_window(
            "node-def",
            "https://127.0.0.1:9443",
            &"11".repeat(32),
            60,
            1,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let k_def = TestDeviceKey::from_byte(51);
    let def_sub = def_reg
        .submit_request(
            &def_code.pairing_token,
            "dev-def",
            "client",
            &k_def.spki_b64,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let def_snap = def_reg
        .get_pending_for_decision(&def_sub.request_id)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        def_reg.finalize_approved_decision(def_snap, RemotePeerRole::Unknown),
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(
        def_reg
            .list_pending_summaries()
            .unwrap_or_else(|e| panic!("{e:?}"))
            .len(),
        1
    );
    assert_eq!(
        def_reg
            .poll_request(&def_sub.request_id, &def_sub.poll_token)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .status,
        PairingRequestStatusWire::Pending
    );

    // 3. 装配 ControlPlaneApp + InMemoryControlStore + TrustGate + NodeKeySigner + PairedDevices Watch
    let signer = Arc::new(
        InMemoryNodeKeySigner::from_seed([29_u8; 32], KeyProtectionLevel::DegradedKeyFile)
            .unwrap_or_else(|e| panic!("{e:?}")),
    );
    let now_ms = Arc::new(AtomicI64::new(1_796_500_000_000));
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
    let store = Arc::new(InMemoryControlStore::new());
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
    app.remote_enable(owner_admin, RemoteEnableParams::default())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let code = app
        .remote_pairing_code(
            owner_admin,
            RemotePairingCodeParams {
                advertise_url: Some("https://127.0.0.1:9443".to_owned()),
                ttl_seconds: Some(120),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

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
    let _ = owner_out.recv().await;
    owner_in
        .send(ClientFrame::Subscribe {
            subscription_id: "watch-paired-b08".to_owned(),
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
            state: WatchState::PairedDevices(ref devs),
            ..
        } if devs.is_empty()
    ));

    // 执行 5 组合法批准（Client None / Client / Notifier；Notifier None / Notifier）
    let cases = [
        (
            "dev-c-none",
            "client",
            None,
            RemotePeerRole::Client,
            "client",
            61_u8,
        ),
        (
            "dev-c-same",
            "client",
            Some(RemotePeerRole::Client),
            RemotePeerRole::Client,
            "client",
            62_u8,
        ),
        (
            "dev-c-down",
            "client",
            Some(RemotePeerRole::Notifier),
            RemotePeerRole::Notifier,
            "notifier",
            63_u8,
        ),
        (
            "dev-n-none",
            "notifier",
            None,
            RemotePeerRole::Notifier,
            "notifier",
            64_u8,
        ),
        (
            "dev-n-same",
            "notifier",
            Some(RemotePeerRole::Notifier),
            RemotePeerRole::Notifier,
            "notifier",
            65_u8,
        ),
    ];

    let mut device_keys = std::collections::HashMap::new();
    let mut poll_tokens = Vec::new();
    for (idx, (dev_id, req_role_raw, granted_role, expected_role, expected_db_role, key_byte)) in
        cases.into_iter().enumerate()
    {
        let dev_key = TestDeviceKey::from_byte(key_byte);
        let sub = app
            .submit_remote_pairing_request(
                &code.pairing_token,
                dev_id,
                req_role_raw,
                &dev_key.spki_b64,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!format!("{sub:?}").contains(&sub.poll_token));
        poll_tokens.push(sub.poll_token.clone());
        device_keys.insert(dev_id.to_owned(), dev_key);

        let cmd_id = format!("cmd-ok-{idx}");
        owner_in
            .send(ClientFrame::Command {
                request_id: cmd_id.clone(),
                command: CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                    request_id: sub.request_id.clone(),
                    approve: true,
                    granted_role,
                }),
            })
            .await
            .unwrap_or_else(|e| panic!("{e}"));

        let mut got_cmd = false;
        let mut got_watch = false;
        for _ in 0..4 {
            let frame = tokio::time::timeout(Duration::from_secs(2), owner_out.recv())
                .await
                .unwrap_or_else(|_| panic!("timeout waiting frame for {dev_id}"))
                .unwrap_or_else(|| unreachable!());
            match frame {
                ServerFrame::CommandResult {
                    request_id,
                    outcome:
                        CommandOutcome::Ok {
                            response: CommandResponse::PairingRequestDecide(res),
                        },
                } if request_id == cmd_id => {
                    assert_eq!(res.status, PairingRequestStatusWire::Approved);
                    let dev = res.approved_device.unwrap_or_else(|| unreachable!());
                    assert_eq!(dev.device_id, dev_id);
                    assert_eq!(dev.role, expected_role);
                    got_cmd = true;
                }
                ServerFrame::WatchUpdate {
                    state: WatchState::PairedDevices(devs),
                    ..
                } => {
                    if let Some(found) = devs.iter().find(|d| d.device_id == dev_id) {
                        assert_eq!(found.role, expected_role);
                        got_watch = true;
                    }
                }
                _ => {}
            }
            if got_cmd && got_watch {
                break;
            }
        }
        assert!(got_cmd && got_watch, "missing cmd/watch for {dev_id}");

        let polled = app
            .poll_remote_pairing_request(&sub.request_id, &sub.poll_token)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(polled.status, PairingRequestStatusWire::Approved);
        assert_eq!(polled.role, expected_role);

        let records = store
            .list_paired_device_records()
            .unwrap_or_else(|e| panic!("{e}"));
        let rec = records
            .iter()
            .find(|r| r.device_id == dev_id)
            .unwrap_or_else(|| unreachable!());
        assert_eq!(rec.role, expected_db_role);
        assert!(verify_trust_record_signature(
            signer.node_id(),
            signer.spki_der(),
            rec
        ));
    }

    // 4. 模拟跨重启从持久化账本重新加载 TrustGate，验证降级设备仅获 RemoteNotifier
    let persisted_records = store
        .list_paired_device_records()
        .unwrap_or_else(|e| panic!("{e}"));
    let restarted_verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock({
                let now_ms = Arc::clone(&now_ms);
                Arc::new(move || now_ms.load(Ordering::Acquire) / 1000)
            });
    let restarted_trust = TrustGate::new(9, test_owner(), Box::new(restarted_verifier));
    let load_report = restarted_trust
        .load_verified_records(signer.node_id(), signer.spki_der(), &persisted_records)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(load_report.loaded_count, 5);
    assert!(load_report.tampered_notices.is_empty());

    let sec_now = now_ms.load(Ordering::Acquire) / 1000;
    let k_down = device_keys
        .get("dev-c-down")
        .unwrap_or_else(|| unreachable!());
    let jws_down_client = k_down.sign_standard_jws(
        "dev-c-down",
        signer.node_id(),
        signer.identity_fingerprint(),
        sec_now,
        sec_now + 60,
        "jti-down-cli-0001",
        "ws",
    );
    assert_eq!(
        restarted_trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "dev-c-down".to_owned(),
                    compact_jws: jws_down_client.clone(),
                },
            )
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    let jws_down_notif = k_down.sign_standard_jws(
        "dev-c-down",
        signer.node_id(),
        signer.identity_fingerprint(),
        sec_now,
        sec_now + 60,
        "jti-down-not-0001",
        "ws",
    );
    let down_grant = restarted_trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-c-down".to_owned(),
                compact_jws: jws_down_notif.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(down_grant.access_scope(), AccessScope::RemoteNotifier);

    let k_cli = device_keys
        .get("dev-c-none")
        .unwrap_or_else(|| unreachable!());
    let jws_cli = k_cli.sign_standard_jws(
        "dev-c-none",
        signer.node_id(),
        signer.identity_fingerprint(),
        sec_now,
        sec_now + 60,
        "jti-cli-ok-000001",
        "ws",
    );
    let cli_grant = restarted_trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-c-none".to_owned(),
                compact_jws: jws_cli.clone(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(cli_grant.access_scope(), AccessScope::RemoteClient);

    // 5. Notifier -> Client 越权提级、Unknown 与 approve: false 附带 grantedRole 硬拦截，零写入且原 Pending 留存
    let k_esc = TestDeviceKey::from_byte(66);
    let sub_esc = app
        .submit_remote_pairing_request(
            &code.pairing_token,
            "dev-n-esc",
            "notifier",
            &k_esc.spki_b64,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    poll_tokens.push(sub_esc.poll_token.clone());

    let records_before = store
        .list_paired_device_records()
        .unwrap_or_else(|e| panic!("{e}"));
    let mem_before = trust
        .list_device_summaries()
        .unwrap_or_else(|e| panic!("{e:?}"));

    let mut error_messages = Vec::new();
    for (idx, (approve, granted_role)) in [
        (true, Some(RemotePeerRole::Client)),
        (true, Some(RemotePeerRole::Unknown)),
        (false, Some(RemotePeerRole::Unknown)),
        (false, Some(RemotePeerRole::Client)),
        (false, Some(RemotePeerRole::Notifier)),
    ]
    .into_iter()
    .enumerate()
    {
        let out = app
            .execute_idempotent_command(
                &local_owner,
                &format!("cmd-reject-{idx}"),
                CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                    request_id: sub_esc.request_id.clone(),
                    approve,
                    granted_role,
                }),
            )
            .await;
        match out {
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                message,
                ..
            } => error_messages.push(message),
            other => panic!("expected InvalidRequest, got {other:?}"),
        }
    }

    assert_eq!(
        store
            .list_paired_device_records()
            .unwrap_or_else(|e| panic!("{e}")),
        records_before
    );
    assert_eq!(
        trust
            .list_device_summaries()
            .unwrap_or_else(|e| panic!("{e:?}")),
        mem_before
    );
    let pending_after_bad = app
        .pairing_requests_list(owner_admin)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        pending_after_bad
            .requests
            .iter()
            .any(|item| item.request_id == sub_esc.request_id
                && item.role == RemotePeerRole::Notifier)
    );
    assert_eq!(
        app.poll_remote_pairing_request(&sub_esc.request_id, &sub_esc.poll_token)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .status,
        PairingRequestStatusWire::Pending
    );

    // 留存记录随后仍可按原角色 Notifier 正常批准
    let esc_fixed = app
        .pairing_request_decide(
            owner_admin,
            PairingRequestDecideParams {
                request_id: sub_esc.request_id.clone(),
                approve: true,
                granted_role: None,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(esc_fixed.status, PairingRequestStatusWire::Approved);
    assert_eq!(
        esc_fixed.approved_device.as_ref().map(|d| d.role),
        Some(RemotePeerRole::Notifier)
    );
    let esc_polled = app
        .poll_remote_pairing_request(&sub_esc.request_id, &sub_esc.poll_token)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(esc_polled.status, PairingRequestStatusWire::Approved);
    assert_eq!(esc_polled.role, RemotePeerRole::Notifier);

    // 6. RemoteClient 与 RemoteNotifier 调用 pairing_request_decide 一律返回 Unauthorized
    for (tag, remote_grant) in [("rc", &cli_grant), ("rn", &down_grant)] {
        let res = app
            .execute_idempotent_command(
                remote_grant,
                &format!("cmd-unauth-{tag}"),
                CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                    request_id: "any-req".to_owned(),
                    approve: true,
                    granted_role: Some(RemotePeerRole::Notifier),
                }),
            )
            .await;
        match res {
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message,
                ..
            } => error_messages.push(message),
            other => panic!("expected Unauthorized for {tag}, got {other:?}"),
        }
    }

    // 7. 哨兵脱敏校验：pairingToken、pollToken 与 compact_jws 原文不得出现在错误与 Debug 文本中
    let list_dbg = format!("{pending_after_bad:?}");
    let code_dbg = format!("{code:?}");
    let combined_text = format!("{}\n{list_dbg}\n{code_dbg}", error_messages.join("\n"));
    assert!(!combined_text.contains(&code.pairing_token));
    for tok in &poll_tokens {
        assert!(!combined_text.contains(tok));
    }
    for jws in [&jws_down_client, &jws_down_notif, &jws_cli] {
        assert!(!combined_text.contains(jws));
    }

    shutdown.cancel();
}

#[tokio::test]
#[allow(clippy::similar_names, clippy::too_many_lines)]
async fn trst_007_push_target_self_binding_random_id_tamper_and_cascade() {
    use auriga_protocol::PushTargetRegisterParams;
    use hpke::{Kem as _, Serializable as _, kem::DhP256HkdfSha256};

    use crate::domain::ops::{CommandDurability, command_durability};
    use crate::domain::trust::sign_push_target_record;
    use crate::ports::control_store::PushTargetRecord;

    fn make_hpke_pubkey_b64(seed_byte: u8) -> String {
        let ikm = [seed_byte.max(1); 32];
        let (_sk, pk) = DhP256HkdfSha256::derive_keypair(&ikm);
        STANDARD.encode(pk.to_bytes())
    }

    fn is_valid_pt_id(id: &str) -> bool {
        id.starts_with("pt_")
            && id.len() == 35
            && id[3..]
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    assert_eq!(
        command_durability(&CommandPayload::PushTargetRegister(
            PushTargetRegisterParams {
                notifier_device_id: "n".to_owned(),
                hpke_public_key_b64: "pk".to_owned(),
            }
        )),
        CommandDurability::Persistent
    );
    assert_eq!(
        command_durability(&CommandPayload::PushTargetUnregister(EmptyCommandParams {})),
        CommandDurability::Persistent
    );

    let signer = node_signer(77);
    let now_sec = Arc::new(AtomicI64::new(1_796_500_000));
    let clock = {
        let now_sec = Arc::clone(&now_sec);
        Arc::new(move || now_sec.load(Ordering::Acquire))
    };
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock(clock);
    let trust = Arc::new(TrustGate::new(7, test_owner(), Box::new(verifier)));
    let store = Arc::new(InMemoryControlStore::new());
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

    let local_owner = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let local_admin = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(test_owner()),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let owner_admin = local_owner.admin_token().unwrap_or_else(|| unreachable!());

    let k_client_a = TestDeviceKey::from_byte(11);
    let k_client_b = TestDeviceKey::from_byte(12);
    let k_notifier_1 = TestDeviceKey::from_byte(13);
    let k_notifier_2 = TestDeviceKey::from_byte(14);
    let k_notifier_rev = TestDeviceKey::from_byte(15);

    for (dev, role, pk) in [
        ("client-a", RemotePeerRole::Client, &k_client_a.spki_b64),
        ("client-b", RemotePeerRole::Client, &k_client_b.spki_b64),
        (
            "notifier-1",
            RemotePeerRole::Notifier,
            &k_notifier_1.spki_b64,
        ),
        (
            "notifier-2",
            RemotePeerRole::Notifier,
            &k_notifier_2.spki_b64,
        ),
        (
            "notifier-revoked",
            RemotePeerRole::Notifier,
            &k_notifier_rev.spki_b64,
        ),
    ] {
        let approved = app
            .device_approve(
                owner_admin,
                DeviceApproveParams {
                    device_id: dev.to_owned(),
                    role,
                    public_key_b64: pk.clone(),
                },
            )
            .await
            .unwrap_or_else(|e| panic!("{e:?}"));
        match role {
            RemotePeerRole::Client => {
                assert_eq!(approved.push_target_configured, Some(false));
                assert_eq!(approved.push_binding_notifier_id, None);
            }
            RemotePeerRole::Notifier => {
                assert_eq!(approved.push_target_configured, None);
                assert_eq!(approved.bound_push_target_count, Some(0));
            }
            RemotePeerRole::Unknown => {}
        }
    }
    app.device_revoke(
        owner_admin,
        DeviceRevokeParams {
            device_id: "notifier-revoked".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));

    // 核对新配对 notifier-1 的 paired_devices.push_target_id 恒为 None，且旧 v4 签名兼容通过。
    let notifier1_rec = store
        .list_paired_device_records()
        .unwrap_or_default()
        .into_iter()
        .find(|r| r.device_id == "notifier-1")
        .expect("notifier-1 persisted");
    assert_eq!(notifier1_rec.push_target_id, None);
    let legacy_sig = sign_trust_record(
        signer.as_ref(),
        "notifier-legacy",
        "notifier",
        &k_notifier_1.spki_b64,
        1,
        false,
        Some("pt_legacy_placeholder_0001"),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(verify_trust_record_signature(
        signer.node_id(),
        signer.spki_der(),
        &PairedDeviceRecord {
            device_id: "notifier-legacy".to_owned(),
            role: "notifier".to_owned(),
            public_key_b64: k_notifier_1.spki_b64.clone(),
            auth_generation: 1,
            revoked: false,
            push_target_id: Some("pt_legacy_placeholder_0001".to_owned()),
            record_signature: Some(legacy_sig),
            updated_at_ms: 100,
        },
    ));

    let admit_ws = |dev: &str, kind: ClientKind, key: &TestDeviceKey, jti: &str| {
        let now = now_sec.load(Ordering::Acquire);
        let jws = key.sign_standard_jws(
            dev,
            signer.node_id(),
            signer.identity_fingerprint(),
            now,
            now + 120,
            jti,
            "ws",
        );
        trust
            .admit_remote_with_context(
                &HelloFrame::current(kind),
                &DeviceAssertion {
                    device_id: dev.to_owned(),
                    compact_jws: jws,
                },
                signer.identity_fingerprint(),
                "ws",
            )
            .unwrap_or_else(|e| panic!("{e:?}"))
    };

    let grant_client_a = admit_ws(
        "client-a",
        ClientKind::RemoteSessionClient,
        &k_client_a,
        "jti-client-a-0001",
    );
    let grant_client_b = admit_ws(
        "client-b",
        ClientKind::RemoteSessionClient,
        &k_client_b,
        "jti-client-b-0001",
    );
    let grant_notifier_1 = admit_ws(
        "notifier-1",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_1,
        "jti-notifier1-0001",
    );
    let _grant_notifier_2 = admit_ws(
        "notifier-2",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_2,
        "jti-notifier2-0001",
    );

    let k_hpke_1 = make_hpke_pubkey_b64(41);
    let k_hpke_2 = make_hpke_pubkey_b64(42);

    // 1. 越权调用（LocalOwner / LocalAdmin / RemoteNotifier）与非法参数拒绝矩阵
    for grant in [&local_owner, &local_admin, &grant_notifier_1] {
        assert_eq!(
            app.push_target_register(
                grant,
                PushTargetRegisterParams {
                    notifier_device_id: "notifier-1".to_owned(),
                    hpke_public_key_b64: k_hpke_1.clone(),
                },
            )
            .await
            .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        assert_eq!(
            app.push_target_unregister(grant).await.err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    // 指向不存在 / 非 notifier / 已撤销中继
    for bad_notifier in ["missing-notifier", "client-b", "notifier-revoked", "   "] {
        assert_eq!(
            app.push_target_register(
                &grant_client_a,
                PushTargetRegisterParams {
                    notifier_device_id: bad_notifier.to_owned(),
                    hpke_public_key_b64: k_hpke_1.clone(),
                },
            )
            .await
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
    }

    // 非法 HPKE 公钥（非 Base64 / 33B 压缩点 / 64B 错误长度 / 全零 / [0x04;65] 非 P-256 曲线点）
    let compressed_pk = STANDARD.encode([0x02_u8; 33]);
    let wrong_len_pk = STANDARD.encode([0x04_u8; 64]);
    let all_zero_pk = STANDARD.encode([0_u8; 65]);
    let off_curve_pk = STANDARD.encode([0x04_u8; 65]);
    for bad_pk in [
        "",
        "not!valid!base64",
        &compressed_pk,
        &wrong_len_pk,
        &all_zero_pk,
        &off_curve_pk,
    ] {
        assert_eq!(
            app.push_target_register(
                &grant_client_a,
                PushTargetRegisterParams {
                    notifier_device_id: "notifier-1".to_owned(),
                    hpke_public_key_b64: bad_pk.to_owned(),
                },
            )
            .await
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
    }
    assert!(
        store
            .list_push_target_records()
            .unwrap_or_default()
            .is_empty()
    );

    // 2. 自属绑定、随机非确定性 pt_<32hex>、重复覆盖与二次空注销
    let reg1 = app
        .push_target_register(
            &grant_client_a,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: k_hpke_1.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(is_valid_pt_id(&reg1.push_target_id));
    assert_eq!(reg1.notifier_device_id, "notifier-1");

    let reg2 = app
        .push_target_register(
            &grant_client_a,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: k_hpke_2.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(is_valid_pt_id(&reg2.push_target_id));
    assert_ne!(reg1.push_target_id, reg2.push_target_id);
    assert_eq!(
        store.list_push_target_records().unwrap_or_default().len(),
        1
    );

    let unreg1 = app
        .push_target_unregister(&grant_client_a)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(unreg1.removed);
    assert_eq!(
        unreg1.push_target_id.as_deref(),
        Some(reg2.push_target_id.as_str())
    );

    let unreg2 = app
        .push_target_unregister(&grant_client_a)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!unreg2.removed);
    assert_eq!(unreg2.push_target_id, None);

    // 重新绑定 client-a -> notifier-1 (pt_3) 与 client-b -> notifier-2 (pt_4)
    let reg3 = app
        .push_target_register(
            &grant_client_a,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: k_hpke_1.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let _reg4 = app
        .push_target_register(
            &grant_client_b,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-2".to_owned(),
                hpke_public_key_b64: k_hpke_2.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(reg3.push_target_id, reg2.push_target_id);

    // 3. 离线篡改签名与孤儿记录启动验签拦截（不删原行，累计 tampered_record_count）
    {
        let offline_store = InMemoryControlStore::new();
        for rec in store.list_paired_device_records().unwrap_or_default() {
            offline_store
                .upsert_paired_device_record(rec)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        // a) 篡改 signature 的行（先合法写再替换为坏签名，使用构造好的离线孤儿与坏签名列表直接测试 TrustGate::load_verified_push_targets）
        let mut pts = store.list_push_target_records().unwrap_or_default();
        assert_eq!(pts.len(), 2);
        // 破坏第一条 (client-a) 签名 1 字符
        let mut tampered_sig = pts[0].record_signature.clone();
        let replacement = if tampered_sig.starts_with('A') {
            'B'
        } else {
            'A'
        };
        tampered_sig.replace_range(0..1, &replacement.to_string());
        pts[0].record_signature = tampered_sig;
        // 构造第三条孤儿行：签名有效但引用了已撤销的 notifier-revoked
        let orphan_sig = sign_push_target_record(
            signer.as_ref(),
            "client-a",
            "notifier-revoked",
            "pt_deadbeefdeadbeefdeadbeefdeadbeef",
            &k_hpke_1,
            1,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        pts.push(PushTargetRecord {
            client_device_id: "client-orphan".to_owned(),
            notifier_device_id: "notifier-revoked".to_owned(),
            push_target_id: "pt_deadbeefdeadbeefdeadbeefdeadbeef".to_owned(),
            hpke_public_key_b64: k_hpke_1.clone(),
            auth_generation: 1,
            record_signature: orphan_sig,
            updated_at_ms: 999,
        });
        // 第四条：代际 mismatch 孤儿行
        let stale_gen_sig = sign_push_target_record(
            signer.as_ref(),
            "client-b",
            "notifier-2",
            "pt_11112222333344445555666677778888",
            &k_hpke_2,
            999,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
        pts.push(PushTargetRecord {
            client_device_id: "client-b".to_owned(),
            notifier_device_id: "notifier-2".to_owned(),
            push_target_id: "pt_11112222333344445555666677778888".to_owned(),
            hpke_public_key_b64: k_hpke_2.clone(),
            auth_generation: 999,
            record_signature: stale_gen_sig,
            updated_at_ms: 999,
        });

        let trust_reload = TrustGate::new(7, test_owner(), Box::new(RejectAllDeviceSignatures));
        trust_reload
            .load_verified_records(
                signer.node_id(),
                signer.spki_der(),
                &offline_store
                    .list_paired_device_records()
                    .unwrap_or_default(),
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let report = trust_reload
            .load_verified_push_targets(signer.node_id(), signer.spki_der(), &pts)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(report.loaded_count, 1); // 仅原始 client-b -> notifier-2 合法
        assert_eq!(report.tampered_notices.len(), 3);
        assert_eq!(trust_reload.tampered_record_count(), 3);
        // 确认未删篡改原始记录
        assert_eq!(
            store.list_push_target_records().unwrap_or_default().len(),
            2
        );
    }

    // 4. 运行期客户端撤销、并发竞态、跨角色重配对与中继撤销 Goodbye 级联
    let grant_n1_ws = admit_ws(
        "notifier-1",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_1,
        "jti-n1-live-00001",
    );
    let grant_n2_ws = admit_ws(
        "notifier-2",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_2,
        "jti-n2-live-00001",
    );
    let (tx_n1, mut rx_n1) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_n1_ws,
        shutdown.clone(),
    );
    let (tx_n2, mut rx_n2) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_n2_ws,
        shutdown.clone(),
    );
    for (tx, rx, sub_id) in [
        (&tx_n1, &mut rx_n1, "sub-n1"),
        (&tx_n2, &mut rx_n2, "sub-n2"),
    ] {
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteNotifierRelay),
            device_assertion: None,
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let welcome = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("welcome frame");
        assert!(matches!(welcome, ServerFrame::Welcome { .. }));
        tx.send(ClientFrame::Subscribe {
            subscription_id: sub_id.to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::AttentionDigest,
            },
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("initial watch frame");
        assert!(matches!(first, ServerFrame::WatchUpdate { .. }));
    }

    // 撤销 client-a -> 仅 client-a 绑定被擦除，client-b 仍存在，notifier-1 不断连
    app.device_revoke(
        owner_admin,
        DeviceRevokeParams {
            device_id: "client-a".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let remaining_pts = store.list_push_target_records().unwrap_or_default();
    assert_eq!(remaining_pts.len(), 1);
    assert_eq!(remaining_pts[0].client_device_id, "client-b");
    assert!(rx_n1.try_recv().is_err());

    // 并发撤销与绑定竞争：先重新配对 client-a 并获取 grant，随后 tokio::join! 竞争 revoke 与 register
    app.device_approve(
        owner_admin,
        DeviceApproveParams {
            device_id: "client-a".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: k_client_a.spki_b64.clone(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let grant_ca_race = admit_ws(
        "client-a",
        ClientKind::RemoteSessionClient,
        &k_client_a,
        "jti-ca-race-00001",
    );
    let app_rev = Arc::clone(&app);
    let app_reg = Arc::clone(&app);
    let (_rev_res, _reg_res) = tokio::join!(
        app_rev.device_revoke(
            owner_admin,
            DeviceRevokeParams {
                device_id: "client-a".to_owned(),
            },
        ),
        app_reg.push_target_register(
            &grant_ca_race,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: k_hpke_1.clone(),
            },
        ),
    );
    // 无论谁先抢到 trust_write_lock，最终若 client-a 已撤销则绝不能有 client-a 残留绑定！
    let ca_final_pts: Vec<_> = store
        .list_push_target_records()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.client_device_id == "client-a")
        .collect();
    assert!(ca_final_pts.is_empty());

    // 将 notifier-1 重配对转为 Client -> 收到 Goodbye(RepairingInvalidated) 且不波及 notifier-2
    app.device_approve(
        owner_admin,
        DeviceApproveParams {
            device_id: "notifier-1".to_owned(),
            role: RemotePeerRole::Client,
            public_key_b64: k_notifier_1.spki_b64.clone(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let mut saw_n1_repaired = false;
    while let Ok(Some(frame)) = tokio::time::timeout(Duration::from_secs(2), rx_n1.recv()).await {
        if let ServerFrame::Goodbye { reason } = frame {
            assert_eq!(reason, DisconnectReason::RepairingInvalidated);
            saw_n1_repaired = true;
            break;
        }
    }
    assert!(saw_n1_repaired);
    assert!(rx_n2.try_recv().is_err());

    // 撤销 notifier-2 -> 擦除 client-b 绑定且 notifier-2 收到 Goodbye(DeviceRevoked)
    app.device_revoke(
        owner_admin,
        DeviceRevokeParams {
            device_id: "notifier-2".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        store
            .list_push_target_records()
            .unwrap_or_default()
            .is_empty()
    );
    let mut saw_n2_revoked = false;
    while let Ok(Some(frame)) = tokio::time::timeout(Duration::from_secs(2), rx_n2.recv()).await {
        if let ServerFrame::Goodbye { reason } = frame {
            assert_eq!(reason, DisconnectReason::DeviceRevoked);
            saw_n2_revoked = true;
            break;
        }
    }
    assert!(saw_n2_revoked);

    drop(tx_n1);
    drop(tx_n2);
    shutdown.cancel();
}

#[tokio::test]
#[allow(clippy::similar_names, clippy::too_many_lines)]
async fn trst_008_notifier_scope_isolation_silence_and_hpke_digest() {
    use auriga_protocol::{
        ApprovalDecideParams, AttentionUrgency, FEATURE_ATTENTION_DIGEST_HPKE_V1,
        FEATURE_PUSH_TARGET_BINDING_V1, PermissionDecisionInput, PushTargetRegisterParams,
        SessionArchiveParams, SessionCreateParams, SessionDeleteHardParams, SessionPromptParams,
        TimelineItemKind,
    };
    use hpke::{Kem as _, Serializable as _, kem::DhP256HkdfSha256};

    use crate::domain::hpke_digest::{
        ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS, open_attention_digest_envelope,
    };
    use crate::ports::harness::{
        HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
        HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession,
    };

    struct TestManualSession {
        events_tx: mpsc::Sender<HarnessStreamEvent>,
    }

    impl HarnessSessionHandle for TestManualSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn cancel(
            &self,
        ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "cancelled".to_owned(),
                    })
                    .await;
                Ok(())
            })
        }

        fn shutdown(
            &self,
        ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct TestManualHarness {
        senders: std::sync::Mutex<Vec<mpsc::Sender<HarnessStreamEvent>>>,
    }

    impl TestManualHarness {
        fn new() -> Self {
            Self {
                senders: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn latest_sender(&self) -> mpsc::Sender<HarnessStreamEvent> {
            self.senders
                .lock()
                .ok()
                .and_then(|g| g.last().cloned())
                .expect("harness session started")
        }
    }

    impl HarnessPort for TestManualHarness {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> crate::ports::harness::BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>
        {
            let (tx, rx) = mpsc::channel(256);
            if let Ok(mut g) = self.senders.lock() {
                g.push(tx.clone());
            }
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some("native-trst-008".to_owned()),
                    handle: Arc::new(TestManualSession { events_tx: tx }),
                    events: rx,
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> crate::ports::harness::BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>
        {
            let fut = self.start_session(spec);
            Box::pin(async move {
                let mut opened = fut.await?;
                opened.native_session_id = Some(native_session_id);
                Ok(opened)
            })
        }
    }

    async fn emit_permission_req(
        tx: &mpsc::Sender<HarnessStreamEvent>,
        approval_id: &str,
    ) -> tokio::sync::oneshot::Receiver<HarnessPermissionDecision> {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        let (committed_tx, committed_rx) = tokio::sync::oneshot::channel();
        let _ = committed_tx.send(true);
        tx.send(HarnessStreamEvent::PermissionRequested(
            HarnessPermissionRequest {
                approval_id: approval_id.to_owned(),
                subagent_session_id: None,
                tool_call_id: format!("tc-{approval_id}"),
                tool_name: "shell".to_owned(),
                options: vec![HarnessPermissionOption {
                    option_id: "allow".to_owned(),
                    option_id_raw_json: "\"allow\"".to_owned(),
                    label: Some("Allow".to_owned()),
                    kind: Some("allow_once".to_owned()),
                    raw_json: r#"{"optionId":"allow"}"#.to_owned(),
                }],
                responder: resp_tx,
                response_committed: committed_rx,
            },
        ))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        resp_rx
    }

    async fn recv_attention_update(
        rx: &mut mpsc::Receiver<ServerFrame>,
    ) -> Vec<auriga_protocol::AttentionDigestEnvelope> {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(ServerFrame::WatchUpdate {
                state: WatchState::AttentionDigest(envs),
                ..
            })) => envs,
            other => panic!("expected AttentionDigest WatchUpdate, got {other:?}"),
        }
    }

    let signer = node_signer(88);
    let now_sec = Arc::new(AtomicI64::new(1_796_600_000));
    let clock = {
        let now_sec = Arc::clone(&now_sec);
        Arc::new(move || now_sec.load(Ordering::Acquire))
    };
    let verifier =
        P256DeviceSignatureVerifier::new(signer.node_id(), signer.identity_fingerprint())
            .with_clock(clock);
    let trust = Arc::new(TrustGate::new(8, test_owner(), Box::new(verifier)));
    let store = Arc::new(InMemoryControlStore::new());
    let harness = Arc::new(TestManualHarness::new());
    let mut cfg = AppConfig::new(signer.node_id());
    cfg.node_key_signer = Some(Arc::clone(&signer) as Arc<dyn NodeKeySigner>);
    let app = Arc::new(ControlPlaneApp::new(
        cfg,
        Arc::clone(&trust),
        Arc::clone(&store) as Arc<dyn ControlStore>,
        Arc::new(NoopRecovery),
        Arc::new(NoopWriteSink),
        Arc::clone(&harness) as Arc<dyn HarnessPort>,
    ));
    let registry = ConnectionRegistry::new();
    let shutdown = CancellationToken::new();

    let local_owner = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let owner_admin = local_owner.admin_token().unwrap_or_else(|| unreachable!());
    let owner_write = local_owner.write_token().unwrap_or_else(|| unreachable!());

    let k_client_a = TestDeviceKey::from_byte(21);
    let k_client_b = TestDeviceKey::from_byte(22);
    let k_client_c = TestDeviceKey::from_byte(23);
    let k_notifier_1 = TestDeviceKey::from_byte(24);
    let k_notifier_2 = TestDeviceKey::from_byte(25);
    let k_notifier_empty = TestDeviceKey::from_byte(26);

    for (dev, role, pk) in [
        ("client-a", RemotePeerRole::Client, &k_client_a.spki_b64),
        ("client-b", RemotePeerRole::Client, &k_client_b.spki_b64),
        ("client-c", RemotePeerRole::Client, &k_client_c.spki_b64),
        (
            "notifier-1",
            RemotePeerRole::Notifier,
            &k_notifier_1.spki_b64,
        ),
        (
            "notifier-2",
            RemotePeerRole::Notifier,
            &k_notifier_2.spki_b64,
        ),
        (
            "notifier-empty",
            RemotePeerRole::Notifier,
            &k_notifier_empty.spki_b64,
        ),
    ] {
        app.device_approve(
            owner_admin,
            DeviceApproveParams {
                device_id: dev.to_owned(),
                role,
                public_key_b64: pk.clone(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    }

    let admit_ws = |dev: &str, kind: ClientKind, key: &TestDeviceKey, jti: &str| {
        let now = now_sec.load(Ordering::Acquire);
        let jws = key.sign_standard_jws(
            dev,
            signer.node_id(),
            signer.identity_fingerprint(),
            now,
            now + 60,
            jti,
            "ws",
        );
        trust
            .admit_remote_with_context(
                &HelloFrame::current(kind),
                &DeviceAssertion {
                    device_id: dev.to_owned(),
                    compact_jws: jws,
                },
                signer.identity_fingerprint(),
                "ws",
            )
            .unwrap_or_else(|e| panic!("{e:?}"))
    };

    let grant_client_a = admit_ws(
        "client-a",
        ClientKind::RemoteSessionClient,
        &k_client_a,
        "jti-008-client-a-1",
    );
    let grant_client_b = admit_ws(
        "client-b",
        ClientKind::RemoteSessionClient,
        &k_client_b,
        "jti-008-client-b-1",
    );
    let grant_client_c = admit_ws(
        "client-c",
        ClientKind::RemoteSessionClient,
        &k_client_c,
        "jti-008-client-c-1",
    );
    let grant_n1 = admit_ws(
        "notifier-1",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_1,
        "jti-008-notifier1-1",
    );
    let grant_n2 = admit_ws(
        "notifier-2",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_2,
        "jti-008-notifier2-1",
    );
    let grant_empty = admit_ws(
        "notifier-empty",
        ClientKind::RemoteNotifierRelay,
        &k_notifier_empty,
        "jti-008-notifier-e1",
    );

    let (sk_a, pk_a) = DhP256HkdfSha256::derive_keypair(&[0x31_u8; 32]);
    let (sk_b, pk_b) = DhP256HkdfSha256::derive_keypair(&[0x32_u8; 32]);
    let (sk_c, pk_c) = DhP256HkdfSha256::derive_keypair(&[0x33_u8; 32]);
    let pk_a_b64 = STANDARD.encode(pk_a.to_bytes());
    let pk_b_b64 = STANDARD.encode(pk_b.to_bytes());
    let pk_c_b64 = STANDARD.encode(pk_c.to_bytes());

    let reg_a = app
        .push_target_register(
            &grant_client_a,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: pk_a_b64,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let reg_b = app
        .push_target_register(
            &grant_client_b,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-2".to_owned(),
                hpke_public_key_b64: pk_b_b64,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));

    // 1. 特性协商交集 + 三中继建连首帧全空 []
    let (tx_n1, mut rx_n1) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_n1,
        shutdown.clone(),
    );
    let (tx_n2, mut rx_n2) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_n2,
        shutdown.clone(),
    );
    let (tx_empty, mut rx_empty) = open_pre_authorized_channel(
        Arc::clone(&app),
        Arc::clone(&registry),
        grant_empty,
        shutdown.clone(),
    );

    let mut hello_n1 = HelloFrame::current(ClientKind::RemoteNotifierRelay);
    hello_n1.features = vec![
        FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned(),
        FEATURE_PUSH_TARGET_BINDING_V1.to_owned(),
        "future_unknown_cap".to_owned(),
    ];
    let mut hello_n2 = HelloFrame::current(ClientKind::RemoteNotifierRelay);
    hello_n2.features = vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned()];
    let hello_empty = HelloFrame::current(ClientKind::RemoteNotifierRelay);

    for (tx, rx, hello, expected_feats, sub_id) in [
        (
            &tx_n1,
            &mut rx_n1,
            hello_n1,
            vec![
                FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned(),
                FEATURE_PUSH_TARGET_BINDING_V1.to_owned(),
            ],
            "sub-att-1",
        ),
        (
            &tx_n2,
            &mut rx_n2,
            hello_n2,
            vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned()],
            "sub-att-2",
        ),
        (
            &tx_empty,
            &mut rx_empty,
            hello_empty,
            Vec::new(),
            "sub-att-e",
        ),
    ] {
        tx.send(ClientFrame::Hello {
            hello,
            device_assertion: None,
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(ServerFrame::Welcome { welcome })) => {
                assert_eq!(welcome.accepted_features, expected_feats);
            }
            other => panic!("expected Welcome, got {other:?}"),
        }
        tx.send(ClientFrame::Subscribe {
            subscription_id: sub_id.to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::AttentionDigest,
            },
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(recv_attention_update(rx).await.is_empty());
    }

    // 2. 常规创建会话、含秘密提示词、20 次流式文本增量与列表刷新：三中继零帧静默抑制
    let ws_path = std::env::temp_dir().to_string_lossy().into_owned();
    let sess1 = app
        .session_create(
            owner_write,
            SessionCreateParams {
                workspace_path: ws_path.clone(),
                harness_id: "mock".to_owned(),
                title: Some("TRST-008 Session 1".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    app.session_prompt(
        &local_owner,
        owner_write,
        SessionPromptParams {
            session_id: sess1.session_id.clone(),
            text: "AURIGA_SECRET_PROMPT_DO_NOT_LEAK".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let h_tx1 = harness.latest_sender();
    for idx in 0..20 {
        h_tx1
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: "msg-1".to_owned(),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: idx == 19,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!("chunk-{idx} ")),
            })
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    h_tx1
        .send(HarnessStreamEvent::TurnFinished {
            stop_reason: "end_turn".to_owned(),
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = app
        .read_watch_snapshot(&local_owner, WatchTopic::SessionsSummary)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(rx_n1.try_recv().is_err());
    assert!(rx_n2.try_recv().is_err());
    assert!(rx_empty.try_recv().is_err());

    // 3. 审批 0 -> 1 -> 2 -> 1 -> 0、双中继隔离、真实 HPKE 解密与 4 类 AAD 篡改
    app.session_prompt(
        &local_owner,
        owner_write,
        SessionPromptParams {
            session_id: sess1.session_id.clone(),
            text: "trigger approvals".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let rx_resp1 = emit_permission_req(&h_tx1, "appr-008-1").await;
    let envs1_a = recv_attention_update(&mut rx_n1).await;
    let envs1_b = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs1_a.len(), 1);
    assert_eq!(envs1_a[0].push_target_id, reg_a.push_target_id);
    assert_eq!(envs1_a[0].revision, 1);
    assert_eq!(envs1_a[0].urgency, AttentionUrgency::Alert);
    assert_eq!(
        envs1_a[0].ciphertext.len(),
        ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
    );
    assert_eq!(envs1_b.len(), 1);
    assert_eq!(envs1_b[0].push_target_id, reg_b.push_target_id);
    assert_eq!(envs1_b[0].revision, 1);
    assert!(rx_empty.try_recv().is_err());

    let pt1_a = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs1_a[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt1_a.pending_approval_count, 1);
    assert_eq!(pt1_a.failed_run_count, 0);
    assert!(open_attention_digest_envelope(signer.node_id(), &sk_b, &envs1_a[0]).is_err());

    // AAD 4 类篡改
    let mut bad_urg = envs1_a[0].clone();
    bad_urg.urgency = AttentionUrgency::Silent;
    assert!(open_attention_digest_envelope(signer.node_id(), &sk_a, &bad_urg).is_err());
    let mut bad_rev = envs1_a[0].clone();
    bad_rev.revision = 999;
    assert!(open_attention_digest_envelope(signer.node_id(), &sk_a, &bad_rev).is_err());
    let mut bad_pt = envs1_a[0].clone();
    bad_pt.push_target_id = reg_b.push_target_id.clone();
    assert!(open_attention_digest_envelope(signer.node_id(), &sk_a, &bad_pt).is_err());
    assert!(open_attention_digest_envelope("wrong-node-id", &sk_a, &envs1_a[0]).is_err());

    let rx_resp2 = emit_permission_req(&h_tx1, "appr-008-2").await;
    let envs2_a = recv_attention_update(&mut rx_n1).await;
    let _envs2_b = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs2_a[0].revision, 2);
    assert_eq!(envs2_a[0].urgency, AttentionUrgency::Alert);
    let pt2_a = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs2_a[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt2_a.pending_approval_count, 2);

    // 2 -> 1 -> 0
    app.approval_decide(
        &local_owner,
        owner_write,
        ApprovalDecideParams {
            session_id: sess1.session_id.clone(),
            approval_id: "appr-008-1".to_owned(),
            decision: PermissionDecisionInput::Selected {
                option_id: "allow".to_owned(),
            },
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(rx_resp1.await.is_ok());
    let envs3_a = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs3_a[0].urgency, AttentionUrgency::Silent);
    let pt3_a = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs3_a[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt3_a.pending_approval_count, 1);

    app.approval_decide(
        &local_owner,
        owner_write,
        ApprovalDecideParams {
            session_id: sess1.session_id.clone(),
            approval_id: "appr-008-2".to_owned(),
            decision: PermissionDecisionInput::Selected {
                option_id: "allow".to_owned(),
            },
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(rx_resp2.await.is_ok());
    let envs4_a = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs4_a[0].urgency, AttentionUrgency::Silent);
    let pt4_a = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs4_a[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt4_a.pending_approval_count, 0);
    assert_eq!(pt4_a.failed_run_count, 0);

    // 4. 挂起审批会话触发 Failed -> 唯一一次 Alert，零 Silent 闪烁；再测硬删除/归档清零
    let _rx_resp3 = emit_permission_req(&h_tx1, "appr-008-3").await;
    let _ = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    h_tx1
        .send(HarnessStreamEvent::Failed {
            category: ContractErrorCategory::InternalUnavailable,
            message: "simulated crash".to_owned(),
        })
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let envs_fail = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs_fail[0].urgency, AttentionUrgency::Alert);
    let pt_fail = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs_fail[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt_fail.pending_approval_count, 0);
    assert_eq!(pt_fail.failed_run_count, 1);
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(rx_n1.try_recv().is_err());

    // 先归档测试再冷硬删除测试：创建 sess2 标记失败并归档清零；随后 sess1 先 TurnFinished 变闲然后 unload_session 再冷删清零
    let sess2 = app
        .session_create(
            owner_write,
            SessionCreateParams {
                workspace_path: ws_path,
                harness_id: "mock".to_owned(),
                title: Some("TRST-008 Session 2".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    app.attention_tracker()
        .transition_session_failed(&sess2.session_id);
    let _ = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    app.session_archive(
        owner_write,
        SessionArchiveParams {
            session_id: sess2.session_id.clone(),
            archived: true,
            cleanup_worktree: false,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let envs_arch = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs_arch[0].urgency, AttentionUrgency::Silent);
    let pt_arch = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs_arch[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt_arch.failed_run_count, 1); // sess1 仍失败

    // 将 sess1 卸载模拟冷会话，再调 session_delete_hard 清零 sess1 幽灵失败状态
    app.unload_session(&sess1.session_id).await;
    app.session_delete_hard(
        owner_write,
        SessionDeleteHardParams {
            session_id: sess1.session_id.clone(),
            cleanup_worktree: false,
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let envs_del = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    assert_eq!(envs_del[0].urgency, AttentionUrgency::Silent);
    let pt_del = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs_del[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt_del.failed_run_count, 0);
    assert_eq!(pt_del.pending_approval_count, 0);
    assert!(rx_empty.try_recv().is_err());

    // 5. 新绑定定向唤醒 + Lagged 发生于 2 -> 1 -> 0 不漏发最终 Silent
    app.attention_tracker()
        .record_pending_approval(&sess2.session_id, "appr-wake-1");
    let _ = recv_attention_update(&mut rx_n1).await;
    let _ = recv_attention_update(&mut rx_n2).await;
    let reg_c = app
        .push_target_register(
            &grant_client_c,
            PushTargetRegisterParams {
                notifier_device_id: "notifier-empty".to_owned(),
                hpke_public_key_b64: pk_c_b64,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let wake_empty = recv_attention_update(&mut rx_empty).await;
    assert_eq!(wake_empty.len(), 1);
    assert_eq!(wake_empty[0].push_target_id, reg_c.push_target_id);
    assert_eq!(wake_empty[0].urgency, AttentionUrgency::Alert);
    let pt_c = open_attention_digest_envelope(signer.node_id(), &sk_c, &wake_empty[0])
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(pt_c.pending_approval_count, 1);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(rx_n1.try_recv().is_err());
    assert!(rx_n2.try_recv().is_err());

    // 在同一同步片段灌入 >128 条状态变迁最后 clear_session_attention 归零，模拟 2 -> 1 -> 0 期间广播滞后
    {
        let tracker = app.attention_tracker();
        tracker.record_pending_approval(&sess2.session_id, "appr-wake-2");
        for i in 0..140_u32 {
            tracker.record_pending_approval("sess-lag", &format!("appr-lag-{i}"));
        }
        tracker.clear_session_attention("sess-lag");
        tracker.clear_session_attention(&sess2.session_id);
    }
    let mut saw_zero_silent = false;
    for _ in 0..8 {
        match tokio::time::timeout(Duration::from_millis(300), rx_n1.recv()).await {
            Ok(Some(ServerFrame::WatchUpdate {
                state: WatchState::AttentionDigest(envs),
                ..
            })) if !envs.is_empty() => {
                let last_pt = open_attention_digest_envelope(signer.node_id(), &sk_a, &envs[0])
                    .unwrap_or_else(|e| panic!("{e:?}"));
                if envs[0].urgency == AttentionUrgency::Silent
                    && last_pt.pending_approval_count == 0
                    && last_pt.failed_run_count == 0
                {
                    saw_zero_silent = true;
                    break;
                }
            }
            _ => break,
        }
    }
    assert!(saw_zero_silent);

    drop(tx_n1);
    drop(tx_n2);
    drop(tx_empty);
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
    ) -> Result<auriga_protocol::StorageStatsResult, ContractErrorCategory> {
        self.stats_calls.fetch_add(1, Ordering::SeqCst);
        Ok(auriga_protocol::StorageStatsResult {
            control_db_bytes: 2048,
            transcript_db_bytes: 8192,
            eligible_archived_sessions: u64::try_from(archived_session_ids.len()).unwrap_or(0),
            native_harness_dirs: vec![auriga_protocol::NativeHarnessStorageRef {
                harness_id: "codex".to_owned(),
                display_path: Some(r"C:\Users\secret\.codex".to_owned()),
                byte_len: 4096,
                file_count: 10,
                truncated: false,
            }],
            ..auriga_protocol::StorageStatsResult::default()
        })
    }

    fn compact_cold_history(
        &self,
        archived_session_ids: &[String],
        _params: auriga_protocol::StorageCompactColdParams,
    ) -> Result<auriga_protocol::StorageCompactColdResult, ContractErrorCategory> {
        self.compact_calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.last_compact_archived.lock() {
            *guard = archived_session_ids.to_vec();
        }
        Ok(auriga_protocol::StorageCompactColdResult {
            compacted_items: 4,
            compacted_sessions: u64::try_from(archived_session_ids.len()).unwrap_or(0),
            ..auriga_protocol::StorageCompactColdResult::default()
        })
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn cstr_storage_ops_four_role_rbac_path_redaction_and_ephemeral_durability() {
    use crate::domain::ops::{CommandDurability, command_durability};
    use auriga_protocol::{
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
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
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

    for unauthorized in [&admin_grant, &client_grant, &notifier_grant] {
        let command = CommandPayload::ReadOnlyExtension(auriga_protocol::ExtensionCommand {
            node_id: app.config().node_id.clone(),
            extension_id: "counter".into(),
            operation: auriga_protocol::ExtensionOp::Status,
            kind: None,
        });
        assert!(matches!(
            app.execute_idempotent_command(unauthorized, "ext-denied", command)
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
    }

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
