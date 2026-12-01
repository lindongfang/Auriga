#![allow(
    clippy::too_many_lines,
    reason = "Comprehensive backup, restore, and Schema 17 activation tests"
)]
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};
use sqlx::{
    Row,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use crate::{
    adapters::{
        acp::{RawMessage, Version},
        product_requests,
    },
    config::{NodeConfig, TranscriptCacheConfig},
    data_dir::DataDirectory,
    domain::{
        EntityId,
        native::{NativeSessionKey, NativeSourceId, RequestEpoch},
        requests::{ProductAction, ProductTarget, ProductTargetKind, RequestClock, RequestIntent},
    },
    error::{IdentityError, PlatformError},
    identity,
    platform::SecretProtector,
    session_storage::schema,
    storage::{SCHEMA_VERSION, Storage},
    transcript_cache::{ManualRetentionClock, NoProtectedSessions, TranscriptCacheStore},
};

use super::{
    activate::{ActivationFault, activate_restored_target, inject_activation_fault_for_test},
    error::BackupError,
    model::{
        CompletionState, ComponentVerifyStatus, NativeBackupSpec, NativeComponentManifest,
        NativeScopeSpec, RestoreOverallStatus,
    },
    native::inject_concurrent_mutation_for_test,
    restore::verify_restore,
    snapshot::{BackupFault, create_backup, inject_fault_for_test},
    verify::verify_backup_dir,
};

static AREA_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct FakeProtector;

impl SecretProtector for FakeProtector {
    fn protect(&self, plaintext: &[u8], context: &[u8]) -> Result<Vec<u8>, PlatformError> {
        let len = u32::try_from(context.len())
            .map_err(|_| PlatformError::Protection("context too large".to_owned()))?;
        let mut out = b"FAKE-BACKUP".to_vec();
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(context);
        out.extend_from_slice(plaintext);
        Ok(out)
    }

    fn unprotect(&self, ciphertext: &[u8], context: &[u8]) -> Result<Vec<u8>, PlatformError> {
        let header_len = b"FAKE-BACKUP".len() + 4;
        if ciphertext.len() < header_len || !ciphertext.starts_with(b"FAKE-BACKUP") {
            return Err(PlatformError::Protection("bad fake header".to_owned()));
        }
        let len_bytes: [u8; 4] = ciphertext[b"FAKE-BACKUP".len()..header_len]
            .try_into()
            .map_err(|_| PlatformError::Protection("bad context length".to_owned()))?;
        let expected_len = usize::try_from(u32::from_be_bytes(len_bytes))
            .map_err(|_| PlatformError::Protection("context length overflow".to_owned()))?;
        let payload_start = header_len + expected_len;
        if ciphertext.len() < payload_start || &ciphertext[header_len..payload_start] != context {
            return Err(PlatformError::Protection("bad fake context".to_owned()));
        }
        Ok(ciphertext[payload_start..].to_vec())
    }
}

fn launch_profile_protection_context(
    node_id: &str,
    public_key: &[u8],
    request_id: &str,
) -> Vec<u8> {
    let mut result = b"acp-remote/node-catalog/protected-intent\0".to_vec();
    result.extend_from_slice(&1_u32.to_be_bytes());
    for bytes in [node_id.as_bytes(), public_key, request_id.as_bytes()] {
        let len = u64::try_from(bytes.len()).expect("len");
        result.extend_from_slice(&len.to_be_bytes());
        result.extend_from_slice(bytes);
    }
    result
}

#[cfg(windows)]
fn create_windows_junction(link: &Path, target: &Path) {
    let status = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .expect("run mklink /J");
    assert!(
        status.status.success(),
        "mklink /J failed: stdout={} stderr={}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
}

struct TestTempArea {
    root: PathBuf,
}

impl TestTempArea {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let seq = AREA_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acp-bkr-{tag}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create test root");
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TestTempArea {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn make_config_with_key(root: &Path) -> (NodeConfig, PathBuf, Vec<u8>) {
    let data_dir = root.join("data");
    fs::create_dir_all(&data_dir).expect("data_dir");
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
        .expect("generate self-signed cert");
    let cert_path = root.join("node.crt.pem");
    let key_path = root.join("node.key.pem");
    let key_bytes = cert.signing_key.serialize_pem().into_bytes();
    fs::write(&cert_path, cert.cert.pem()).expect("cert");
    fs::write(&key_path, &key_bytes).expect("tls key");
    let tc = TranscriptCacheConfig::new(14, 64 * 1024 * 1024).expect("tc config");
    let config = NodeConfig {
        data_dir: data_dir.clone(),
        listen: "127.0.0.1:24443".parse().expect("addr"),
        canonical_origin: "https://localhost:24443".to_owned(),
        tls_cert: cert_path,
        tls_key: key_path,
    }
    .with_transcript_cache(tc);
    (config, data_dir, key_bytes)
}

fn make_config(root: &Path) -> (NodeConfig, PathBuf) {
    let (config, data_dir, _) = make_config_with_key(root);
    (config, data_dir)
}

fn binary_scan_dir(dir: &Path, needle: &[u8]) -> usize {
    let mut hits = 0_usize;
    if !dir.exists() {
        return 0;
    }
    for entry in fs::read_dir(dir).expect("read_dir") {
        let entry = entry.expect("entry");
        let path = entry.path();
        if path.is_dir() {
            hits += binary_scan_dir(&path, needle);
        } else if path.is_file() {
            let bytes = fs::read(&path).expect("read file");
            if bytes.windows(needle.len()).any(|w| w == needle) {
                hits += 1;
            }
        }
    }
    hits
}

fn eid(byte: u8) -> String {
    EntityId::from_bytes([byte; 16]).encode()
}

#[allow(clippy::too_many_lines)]
async fn seed_full_schema17_state(db_path: &Path, node_id: &str, public_key: &[u8]) {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(false)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("open db");

    let client_a = eid(1);
    let client_b = eid(2);
    let source_id = eid(3);
    let harness_id = eid(4);
    let workspace_id = eid(5);
    let target_id = eid(6);
    let profile_id = eid(7);
    let cat_req_install = eid(8);
    let cat_req_bind = eid(9);
    let cat_req_pending = eid(10);
    let req_input_1 = eid(11);
    let op_input_1 = eid(12);
    let runtime_epoch = eid(13);
    let prod_cmd_1 = eid(14);
    let prod_req_1 = eid(15);
    let prod_epoch = eid(16);
    let prod_app_1 = eid(17);
    let prod_app_2 = eid(18);
    let prod_claim_1 = eid(19);
    let prod_claim_2 = eid(20);
    let prod_load = eid(21);
    let conn_epoch = eid(22);
    let instance_id = eid(23);
    let scope_bind_id = eid(24);
    let nat_app_id = eid(25);
    let nat_obl_id = eid(26);
    let nat_reg_id = eid(27);
    let nat_load_epoch = eid(28);
    let nat_owner_id = eid(29);
    let dispatch_id = eid(30);
    let planned_run_id = eid(31);
    let selection_id = eid(32);
    let attempt_id = eid(33);
    let del_op_1 = eid(34);
    let del_req_1 = eid(35);
    let rel_op_1 = eid(36);
    let rel_req_1 = eid(37);
    let src_op_1 = eid(38);
    let cfg_rev = vec![0, 0, 0, 0, 0, 0, 0, 1];
    let digest_32 = vec![0xAB_u8; 32];
    let hex_64 = "a".repeat(64);
    let seq_8 = vec![0, 0, 0, 0, 0, 0, 0, 1];

    sqlx::query(
        "UPDATE product_control SET request_epoch = ?, time_floor_ms = 123456789 WHERE singleton = 1",
    )
    .bind(&prod_epoch)
    .execute(&pool)
    .await
    .expect("product_control");

    sqlx::query(
        "INSERT INTO clients(client_id, public_key, display_name, status, auth_generation, created_at, revoked_at)
         VALUES (?, ?, 'TrustedWeb', 'trusted', 1, 1000, NULL),
                (?, ?, 'OldRevoked', 'revoked', 2, 900, 950)",
    )
    .bind(&client_a)
    .bind(vec![4_u8; 65])
    .bind(&client_b)
    .bind(vec![5_u8; 65])
    .execute(&pool)
    .await
    .expect("clients");

    sqlx::query("INSERT INTO harnesses(harness_id, name, executable, arguments_json, config_ref) VALUES (?, 'codex', 'codex.exe', '[]', NULL)")
        .bind(&harness_id)
        .execute(&pool)
        .await
        .expect("harnesses");
    sqlx::query(
        "INSERT INTO workspaces(workspace_id, canonical_path) VALUES (?, 'D:\\\\Work\\\\Proj')",
    )
    .bind(&workspace_id)
    .execute(&pool)
    .await
    .expect("workspaces");
    sqlx::query("INSERT INTO product_sources(source_id, name) VALUES (?, 'codex-default')")
        .bind(&source_id)
        .execute(&pool)
        .await
        .expect("product_sources");
    sqlx::query("INSERT INTO product_harness_sources(harness_id, source_id) VALUES (?, ?)")
        .bind(&harness_id)
        .bind(&source_id)
        .execute(&pool)
        .await
        .expect("product_harness_sources");
    sqlx::query("INSERT INTO product_targets(target_id, source_id, native_id, workspace_id) VALUES (?, ?, 'native-thread-xyz', ?)")
        .bind(&target_id)
        .bind(&source_id)
        .bind(&workspace_id)
        .execute(&pool)
        .await
        .expect("product_targets");

    let launch_ctx = launch_profile_protection_context(node_id, public_key, &cat_req_install);
    let payload_cipher = FakeProtector
        .protect(b"{\"executable\":\"codex\"}", &launch_ctx)
        .expect("protect launch profile");
    let payload_digest = Sha256::digest(&payload_cipher).to_vec();

    sqlx::query(
        "INSERT INTO node_catalog_commands(request_id, actor_id, register_auth_generation, action, state, registered_at_ms, intent_cipher, intent_digest, admission_auth_generation, result_kind, result_id, profile_id, profile_revision, result_at_ms)
         VALUES (?, ?, 1, 'profile.publish', 'registered', 2000, X'DEADBEEF', ?, NULL, NULL, NULL, NULL, NULL, NULL)",
    )
    .bind(&cat_req_pending)
    .bind(&client_a)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("pending catalog cmd");

    let mut conn = pool.acquire().await.expect("conn");
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *conn)
        .await
        .expect("defer");
    let mut tx = sqlx::Connection::begin(&mut *conn).await.expect("tx");
    sqlx::query(
        "INSERT INTO node_catalog_commands(request_id, actor_id, register_auth_generation, action, state, registered_at_ms, intent_cipher, intent_digest, admission_auth_generation, result_kind, result_id, profile_id, profile_revision, result_at_ms)
         VALUES (?, ?, 1, 'harness.install', 'committed', 1000, NULL, ?, 1, 'harness', ?, ?, ?, 1001),
                (?, ?, 1, 'target.bind', 'committed', 1002, NULL, ?, 1, 'target', ?, ?, ?, 1003)",
    )
    .bind(&cat_req_install)
    .bind(&client_a)
    .bind(&payload_digest)
    .bind(&harness_id)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&cat_req_bind)
    .bind(&client_a)
    .bind(&digest_32)
    .bind(&target_id)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .execute(&mut *tx)
    .await
    .expect("committed catalog cmds");
    sqlx::query(
        "INSERT INTO node_launch_profiles(profile_id, revision, harness_id, source_id, payload_format, protected_payload, payload_digest, created_by_request_id, created_at_ms)
         VALUES (?, ?, ?, ?, 1, ?, ?, ?, 1001)",
    )
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&harness_id)
    .bind(&source_id)
    .bind(&payload_cipher)
    .bind(&payload_digest)
    .bind(&cat_req_install)
    .execute(&mut *tx)
    .await
    .expect("launch profile");
    sqlx::query(
        "INSERT INTO node_target_launch_selection(target_id, profile_id, profile_revision, workspace_id, launch_path, observed_canonical_path, selected_by_request_id, selected_at_ms)
         VALUES (?, ?, ?, ?, 'codex.exe', 'D:\\\\Work\\\\Proj', ?, 1003)",
    )
    .bind(&target_id)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&workspace_id)
    .bind(&cat_req_bind)
    .execute(&mut *tx)
    .await
    .expect("selection");
    tx.commit().await.expect("commit profile");
    drop(conn);

    sqlx::query(
        "INSERT INTO node_request_registrations(request_id, intent_version, actor_id, register_auth_generation, action, target_id, item_id, expected_revision, body_digest, registered_at_ms, retired)
         VALUES (?, 1, ?, 1, 'input.submit', ?, NULL, NULL, ?, 3000, 0)",
    )
    .bind(&req_input_1)
    .bind(&client_a)
    .bind(&target_id)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("req reg");
    sqlx::query(
        "INSERT INTO node_request_operations(request_id, operation_id, runtime_epoch, admission_auth_generation, begun_at_ms, phase, resolved_at_ms, result_code, result_item_id, result_revision, restored_count, rejection_code)
         VALUES (?, ?, ?, 1, 3001, 'applying', NULL, NULL, NULL, NULL, NULL, NULL)",
    )
    .bind(&req_input_1)
    .bind(&op_input_1)
    .bind(&runtime_epoch)
    .execute(&pool)
    .await
    .expect("req op");

    sqlx::query(
        "INSERT INTO product_commands(command_id, actor_id, auth_generation, request_id, request_epoch, action, target_kind, target_id, payload_digest, issued_at, expires_at, status, claim_id)
         VALUES (?, ?, 1, ?, ?, 'session.input', 'session', ?, ?, 1000, 2000, 'dispatching', ?)",
    )
    .bind(&prod_cmd_1)
    .bind(&client_a)
    .bind(&prod_req_1)
    .bind(&prod_epoch)
    .bind(&target_id)
    .bind(&hex_64)
    .bind(&prod_claim_1)
    .execute(&pool)
    .await
    .expect("product_commands");

    sqlx::query(
        "INSERT INTO product_resources(load_epoch, target_id, runtime_epoch, connection_epoch, instance_id, state, revision)
         VALUES (?, ?, ?, ?, ?, 'loaded', 1)",
    )
    .bind(&prod_load)
    .bind(&target_id)
    .bind(&runtime_epoch)
    .bind(&conn_epoch)
    .bind(&instance_id)
    .execute(&pool)
    .await
    .expect("product_resources");

    sqlx::query(
        "INSERT INTO product_approvals(approval_id, target_id, load_epoch, native_request_digest, request_digest, run_id, protocol_version, state, decision_command_id, deciding_actor_id, choice_digest, decision_kind)
         VALUES (?, ?, ?, ?, ?, NULL, 2, 'pending', NULL, NULL, NULL, NULL),
                (?, ?, ?, ?, ?, NULL, 2, 'pending', NULL, NULL, NULL, NULL)",
    )
    .bind(&prod_app_1)
    .bind(&target_id)
    .bind(&prod_load)
    .bind(&hex_64)
    .bind(&hex_64)
    .bind(&prod_app_2)
    .bind(&target_id)
    .bind(&prod_load)
    .bind("b".repeat(64))
    .bind("b".repeat(64))
    .execute(&pool)
    .await
    .expect("product_approvals");

    sqlx::query(
        "INSERT INTO product_deliveries(approval_id, state, claim_id)
         VALUES (?, 'not_sent', NULL),
                (?, 'claimed', ?)",
    )
    .bind(&prod_app_1)
    .bind(&prod_app_2)
    .bind(&prod_claim_2)
    .execute(&pool)
    .await
    .expect("product_deliveries");

    sqlx::query(
        "INSERT INTO product_delivery_attempts(approval_id, claim_id, planned_response_kind, planned_option_digest, actual_response_kind, actual_option_digest, reason, transport_state, observed_at)
         VALUES (?, ?, 'selected', ?, NULL, NULL, 'user_choice', 'claimed', 3000)",
    )
    .bind(&prod_app_2)
    .bind(&prod_claim_2)
    .bind(&hex_64)
    .execute(&pool)
    .await
    .expect("product_delivery_attempts");

    sqlx::query(
        "INSERT INTO node_native_source_instances(instance_id, source_id, runtime_epoch, connection_epoch, config_identity, config_revision, owner_kind, lifecycle, scope_binding_id, scope_bound_at_ms, close_basis, close_stage, close_io_evidence, close_owner_evidence, close_job_active, close_evidence_fingerprint, protocol_version, initialize_rpc_kind, initialize_rpc_bytes, initialize_sequence, initialize_receipt, evidence_fingerprint, created_at_ms, updated_at_ms)
         VALUES (?, ?, ?, ?, ?, ?, 'windows_job', 'initialized', ?, 1000, NULL, NULL, NULL, NULL, NULL, NULL, 2, 'integer', ?, ?, ?, ?, 1000, 1000)",
    )
    .bind(&instance_id)
    .bind(&source_id)
    .bind(&runtime_epoch)
    .bind(&conn_epoch)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&scope_bind_id)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("node_native_source_instances");

    sqlx::query(
        "INSERT INTO node_native_resource_bindings(load_epoch, target_id, owner_id, instance_id, runtime_epoch, connection_epoch, config_identity, config_revision, lifecycle, scope_binding_id, release_basis, release_stage, release_evidence_fingerprint, protocol_version, load_rpc_kind, load_rpc_bytes, load_frame_length, load_transport_state, load_accepted_length, load_transport_reason, loaded_sequence, loaded_receipt, evidence_fingerprint, reserved_at_ms, updated_at_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'loaded', ?, NULL, NULL, NULL, 2, 'integer', ?, ?, 'written', ?, NULL, ?, ?, ?, 1000, 1000)",
    )
    .bind(&nat_load_epoch)
    .bind(&target_id)
    .bind(&nat_owner_id)
    .bind(&instance_id)
    .bind(&runtime_epoch)
    .bind(&conn_epoch)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&scope_bind_id)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&seq_8)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("node_native_resource_bindings");

    sqlx::query(
        "INSERT INTO node_native_dispatches(dispatch_id, planned_run_id, target_id, source_id, native_id, runtime_epoch, owner_id, instance_id, connection_epoch, load_epoch, item_id, content_revision, submit_request_id, content_request_id, content_digest, config_identity, config_revision, selection_kind, lifecycle, selection_id, selection_owner_order, selected_at_ms, close_reason, close_evidence_fingerprint, prepared_at_ms, closed_at_ms)
         VALUES (?, ?, ?, ?, 'native-thread-xyz', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'waiting', 'selected', ?, ?, 2000, NULL, NULL, 2000, NULL)",
    )
    .bind(&dispatch_id)
    .bind(&planned_run_id)
    .bind(&target_id)
    .bind(&source_id)
    .bind(&runtime_epoch)
    .bind(&nat_owner_id)
    .bind(&instance_id)
    .bind(&conn_epoch)
    .bind(&nat_load_epoch)
    .bind(&req_input_1)
    .bind(&cfg_rev)
    .bind(&req_input_1)
    .bind(&req_input_1)
    .bind(&digest_32)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&selection_id)
    .bind(&seq_8)
    .execute(&pool)
    .await
    .expect("node_native_dispatches");

    sqlx::query("INSERT INTO node_native_dispatch_slots(target_id, dispatch_id) VALUES (?, ?)")
        .bind(&target_id)
        .bind(&dispatch_id)
        .execute(&pool)
        .await
        .expect("dispatch slot");

    sqlx::query(
        "INSERT INTO node_native_write_attempts(attempt_id, dispatch_id, selection_id, item_id, content_revision, connection_epoch, protocol_version, rpc_id_kind, rpc_id_bytes, frame_length, accepted_length, transport_state, transport_reason, armed_at_ms, recorded_at_ms)
         VALUES (?, ?, ?, ?, ?, ?, 2, 'integer', ?, ?, X'0000000000000000', 'armed', NULL, 2500, NULL)",
    )
    .bind(&attempt_id)
    .bind(&dispatch_id)
    .bind(&selection_id)
    .bind(&req_input_1)
    .bind(&cfg_rev)
    .bind(&conn_epoch)
    .bind(&seq_8)
    .bind(&seq_8)
    .execute(&pool)
    .await
    .expect("write_attempt");

    sqlx::query(
        "INSERT INTO node_approval_requests(approval_id, obligation_id, source_id, runtime_epoch, instance_id, connection_epoch, scope_binding_id, rpc_kind, rpc_digest, native_session_digest, request_digest, protocol_version, observed_sequence, observed_receipt, observed_at_ms, dispatch_id, context_kind)
         VALUES (?, ?, ?, ?, ?, ?, ?, 'integer', ?, ?, ?, 2, ?, ?, 4000, NULL, 'session_request')",
    )
    .bind(&nat_app_id)
    .bind(&nat_obl_id)
    .bind(&source_id)
    .bind(&runtime_epoch)
    .bind(&instance_id)
    .bind(&conn_epoch)
    .bind(&scope_bind_id)
    .bind(&digest_32)
    .bind(&digest_32)
    .bind(&digest_32)
    .bind(&seq_8)
    .bind(&seq_8)
    .execute(&pool)
    .await
    .expect("node_approval_requests");

    sqlx::query(
        "INSERT INTO node_approval_associations(approval_id, target_id, association_kind, load_epoch, owner_id, association_fingerprint, associated_at_ms)
         VALUES (?, ?, 'registered_session', NULL, NULL, ?, 4001)",
    )
    .bind(&nat_app_id)
    .bind(&target_id)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("node_approval_associations");

    sqlx::query(
        "INSERT INTO node_approval_commands(registration_id, approval_id, target_id, actor_id, registration_auth_generation, option_digest, intent_fingerprint, runtime_epoch, registered_at_ms, state, operation_id, admission_auth_generation, admitted_at_ms, rejection_reason)
         VALUES (?, ?, ?, ?, 1, ?, ?, ?, 4002, 'registered', NULL, NULL, NULL, NULL)",
    )
    .bind(&nat_reg_id)
    .bind(&nat_app_id)
    .bind(&target_id)
    .bind(&client_a)
    .bind(&digest_32)
    .bind(&digest_32)
    .bind(&runtime_epoch)
    .execute(&pool)
    .await
    .expect("node_approval_commands");

    sqlx::query(
        "INSERT INTO node_session_delete_operations(operation_id, actor_id, actor_auth_generation, request_id, source_id, root_target_id, root_native_id, scope_targets_json, scope_digest, request_digest, phase, control_epoch_checked, native_outcome_code, snapshot_purge_state, audit_warning_code, accepted_at_ms, dispatched_at_ms, completed_at_ms, retired)
         VALUES (?, ?, 1, ?, ?, ?, 'native-thread-xyz', '[]', 'd1', 'r1', 'dispatching', 1, NULL, 'not_needed', NULL, 5000, 5001, NULL, 0)",
    )
    .bind(&del_op_1)
    .bind(&client_a)
    .bind(&del_req_1)
    .bind(&source_id)
    .bind(&target_id)
    .execute(&pool)
    .await
    .expect("delete op");

    sqlx::query(
        "INSERT INTO node_native_release_operations(operation_id, request_id, actor_id, actor_auth_generation, target_id, phase, error_code, registered_at_ms, updated_at_ms)
         VALUES (?, ?, ?, 1, ?, 'releasing', NULL, 6000, 6001)",
    )
    .bind(&rel_op_1)
    .bind(&rel_req_1)
    .bind(&client_a)
    .bind(&target_id)
    .execute(&pool)
    .await
    .expect("release op");

    sqlx::query(
        "INSERT INTO node_source_session_registrations(operation_id, action, actor_id, register_auth_generation, source_id, harness_id, profile_id, profile_revision, workspace_id, launch_path, cursor, intent_digest, registered_at_ms)
         VALUES (?, 'create', ?, 1, ?, ?, ?, ?, ?, 'codex.exe', NULL, ?, 7000)",
    )
    .bind(&src_op_1)
    .bind(&client_a)
    .bind(&source_id)
    .bind(&harness_id)
    .bind(&profile_id)
    .bind(&cfg_rev)
    .bind(&workspace_id)
    .bind(&digest_32)
    .execute(&pool)
    .await
    .expect("src reg");

    sqlx::query(
        "INSERT INTO node_source_session_operations(operation_id, action, runtime_epoch, admission_auth_generation, admitted_at_ms, operation_state, outcome, source_instance_id, connection_epoch, protocol_version, rpc_id_kind, rpc_id_bytes, frame_length, accepted_length, transport_state, transport_reason, transport_recorded_at_ms, response_kind, native_session_id, remote_error_code, response_sequence, response_receipt, response_evidence, result_bytes, ack_state, failure_class, updated_at_ms, terminal_at_ms)
         VALUES (?, 'create', ?, 1, 7001, 'owned', 'pending', ?, ?, 2, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 7001, NULL)",
    )
    .bind(&src_op_1)
    .bind(&runtime_epoch)
    .bind(&instance_id)
    .bind(&conn_epoch)
    .execute(&pool)
    .await
    .expect("src op");

    pool.close().await;
}

#[tokio::test]
async fn bkr_002_offline_platform_backup_excludes_transcript_cache_and_secrets() {
    let area = TestTempArea::new("002");
    let (config, data_dir, tls_key_bytes) = make_config_with_key(area.path());
    let protector = FakeProtector;

    let storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("storage");
    let orig_identity = identity::initialize(&data_dir, &storage, &protector)
        .await
        .expect("identity");
    seed_full_schema17_state(
        &data_dir.join("node.sqlite3"),
        orig_identity.node_id(),
        orig_identity.public_key(),
    )
    .await;
    storage.close().await;

    // Populate transcript-cache.sqlite3 with high-entropy sentinel string.
    let tc_store = TranscriptCacheStore::open_or_degrade(
        data_dir.join("transcript-cache.sqlite3"),
        TranscriptCacheConfig::default(),
        Arc::new(ManualRetentionClock::new(1_700_000_000_000)),
        Arc::new(NoProtectedSessions),
    )
    .await;
    let source = NativeSourceId(EntityId::from_bytes([3; 16]));
    let key = NativeSessionKey::from_config(Some(source.0), "native-thread-xyz").expect("key");
    let msg = RawMessage::parse(
        br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"native-thread-xyz","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"BKR_EXCLUDED_TRANSCRIPT_9F2A1C"}}}}"#
            .to_vec(),
    )
    .expect("raw message");
    let writer = tc_store.writer();
    assert!(writer.try_enqueue_frame(&key, Version::V2, 1, msg));
    writer.flush().await.expect("flush transcript frame");
    tc_store.shutdown().await.expect("shutdown tc store");

    let backup_dir = area.path().join("backup-offline");
    let manifest = create_backup(&config, &backup_dir, None, None)
        .await
        .expect("create offline backup");

    assert_eq!(manifest.completion_state, CompletionState::Complete);
    assert_eq!(manifest.source_node.node_id, orig_identity.node_id());
    assert_eq!(manifest.source_node.control_plane_schema_version, 17);
    assert!(manifest.recovery_promise.platform_management_included);
    assert!(!manifest.recovery_promise.native_sessions_included);
    assert!(manifest.recovery_promise.transcript_cache_excluded);
    assert!(manifest.recovery_promise.ephemeral_control_state_excluded);
    assert!(manifest.recovery_promise.identity_private_key_excluded);
    assert!(
        !manifest
            .recovery_promise
            .restores_chat_history_or_model_context
    );
    assert!(matches!(
        manifest.components.native,
        NativeComponentManifest::NotIncluded { .. }
    ));

    assert_eq!(
        binary_scan_dir(&backup_dir, b"BKR_EXCLUDED_TRANSCRIPT_9F2A1C"),
        0
    );
    assert_eq!(binary_scan_dir(&backup_dir, &tls_key_bytes), 0);
    assert!(!backup_dir.join("identity.key").exists());
    assert!(!backup_dir.join("transcript-cache.sqlite3").exists());

    let report = verify_backup_dir(&backup_dir).await.expect("verify");
    assert!(report.valid);
    assert_eq!(report.native, ComponentVerifyStatus::NotIncluded);
    assert!(!report.restores_chat_history_or_model_context);
}

#[tokio::test]
async fn bkr_003_interrupted_and_tampered_backups_are_rejected() {
    let area = TestTempArea::new("003");
    let (config, data_dir) = make_config(area.path());
    let storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("storage");
    identity::initialize(&data_dir, &storage, &FakeProtector)
        .await
        .expect("identity");
    storage.close().await;

    let overlap_err = create_backup(&config, &data_dir.join("nested-backup"), None, None)
        .await
        .expect_err("overlap with data_dir must fail");
    assert!(matches!(overlap_err, BackupError::IsolationViolation(_)));

    let non_empty = area.path().join("non-empty");
    fs::create_dir_all(&non_empty).expect("mkdir");
    fs::write(non_empty.join("existing.txt"), b"keep").expect("write");
    let non_empty_err = create_backup(&config, &non_empty, None, None)
        .await
        .expect_err("non-empty target must fail");
    assert!(matches!(non_empty_err, BackupError::IsolationViolation(_)));

    let interrupted_dir = area.path().join("interrupted-backup");
    {
        let _fault = inject_fault_for_test(&interrupted_dir, BackupFault::AbortBeforeFinalize);
        let err = create_backup(&config, &interrupted_dir, None, None)
            .await
            .expect_err("interrupted backup must fail");
        assert!(matches!(err, BackupError::InvalidManifest(_)));
    }
    let verify_interrupted = verify_backup_dir(&interrupted_dir)
        .await
        .expect("verify interrupted");
    assert!(!verify_interrupted.valid);
    assert_eq!(verify_interrupted.completion_state, CompletionState::Failed);

    let iso_target = area.path().join("iso-interrupted");
    let restore_err = verify_restore(&interrupted_dir, &iso_target, &[&data_dir])
        .await
        .expect_err("restore verify must reject incomplete backup");
    assert!(matches!(restore_err, BackupError::InvalidManifest(_)));

    let clean_dir = area.path().join("clean-backup");
    create_backup(&config, &clean_dir, None, None)
        .await
        .expect("clean backup");

    fs::write(clean_dir.join("identity.key"), b"forged").expect("write key");
    let key_report = verify_backup_dir(&clean_dir).await.expect("verify");
    assert!(!key_report.valid);
    fs::remove_file(clean_dir.join("identity.key")).expect("rm key");

    fs::write(clean_dir.join("transcript-cache.sqlite3"), b"forged-tc").expect("write tc");
    let tc_report = verify_backup_dir(&clean_dir).await.expect("verify tc");
    assert!(!tc_report.valid);
    let tc_restore_err = verify_restore(&clean_dir, &area.path().join("iso-tc"), &[&data_dir])
        .await
        .expect_err("prohibited transcript-cache.sqlite3 must reject restore");
    assert!(matches!(tc_restore_err, BackupError::ProhibitedArtifact(_)));
    fs::remove_file(clean_dir.join("transcript-cache.sqlite3")).expect("rm tc");

    #[cfg(windows)]
    {
        let junction_target = area.path().join("junction-target");
        fs::create_dir_all(&junction_target).expect("mkdir jtarget");
        let junction_out = area.path().join("junction-out");
        create_windows_junction(&junction_out, &junction_target);
        let junction_backup_err = create_backup(&config, &junction_out, None, None)
            .await
            .expect_err("junction output dir must reject backup create");
        assert!(matches!(
            junction_backup_err,
            BackupError::UnsafePath(_) | BackupError::IsolationViolation(_)
        ));
        let _ = fs::remove_dir(&junction_out);

        let junction_inside = clean_dir.join("reparse-dir");
        create_windows_junction(&junction_inside, &junction_target);
        let j_report = verify_backup_dir(&clean_dir)
            .await
            .expect("verify junction");
        assert!(!j_report.valid);
        let j_restore_err =
            verify_restore(&clean_dir, &area.path().join("iso-reparse"), &[&data_dir])
                .await
                .expect_err("reparse point inside backup must reject restore");
        assert!(matches!(j_restore_err, BackupError::UnsafePath(_)));
        fs::remove_dir(&junction_inside).expect("rm inner junction");
    }

    let orig_cfg = fs::read(clean_dir.join("platform/config-snapshot.json")).expect("read cfg");
    fs::write(clean_dir.join("platform/config-snapshot.json"), b"{}").expect("tamper cfg");
    let cfg_report = verify_backup_dir(&clean_dir).await.expect("verify");
    assert!(!cfg_report.valid);
    assert_eq!(cfg_report.platform_config, ComponentVerifyStatus::Failed);
    assert_eq!(
        cfg_report.platform_management,
        ComponentVerifyStatus::Verified
    );
    fs::write(clean_dir.join("platform/config-snapshot.json"), orig_cfg).expect("restore cfg");

    // Tampered manifest recovery_promise or exclusions must be rejected
    let orig_manifest_bytes = fs::read(clean_dir.join("manifest.json")).expect("read manifest");
    let mut bad_manifest: super::model::BackupManifest =
        serde_json::from_slice(&orig_manifest_bytes).expect("parse manifest");
    bad_manifest.recovery_promise.transcript_cache_excluded = false;
    fs::write(
        clean_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&bad_manifest).expect("encode bad manifest"),
    )
    .expect("write bad manifest");
    let bad_promise_report = verify_backup_dir(&clean_dir)
        .await
        .expect("verify bad promise");
    assert!(!bad_promise_report.valid);
    let bad_promise_restore = verify_restore(
        &clean_dir,
        &area.path().join("iso-bad-promise"),
        &[&data_dir],
    )
    .await
    .expect_err("manifest violating exclusion flags must reject restore");
    assert!(matches!(
        bad_promise_restore,
        BackupError::ProhibitedArtifact(_)
    ));

    let mut missing_excl_manifest: super::model::BackupManifest =
        serde_json::from_slice(&orig_manifest_bytes).expect("parse manifest");
    missing_excl_manifest.exclusions.pop();
    fs::write(
        clean_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&missing_excl_manifest).expect("encode missing excl"),
    )
    .expect("write missing excl");
    let missing_excl_report = verify_backup_dir(&clean_dir)
        .await
        .expect("verify missing excl");
    assert!(!missing_excl_report.valid);
    fs::write(clean_dir.join("manifest.json"), orig_manifest_bytes).expect("restore manifest");

    fs::remove_file(clean_dir.join("platform/node.sqlite3")).expect("rm db");
    let db_report = verify_backup_dir(&clean_dir).await.expect("verify");
    assert!(!db_report.valid);
    assert_eq!(db_report.platform_config, ComponentVerifyStatus::Verified);
    assert_eq!(db_report.platform_management, ComponentVerifyStatus::Failed);
}

#[tokio::test]
async fn bkr_004_native_quiescence_impostor_and_drift_guards() {
    let area = TestTempArea::new("004");
    let (config, data_dir) = make_config(area.path());
    let storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("storage");
    identity::initialize(&data_dir, &storage, &FakeProtector)
        .await
        .expect("identity");
    storage.close().await;

    // 1. Impostor SQLite with transcript-cache tables
    let impostor_dir = area.path().join("impostor-native");
    fs::create_dir_all(&impostor_dir).expect("mkdir");
    let tc_store = TranscriptCacheStore::open_or_degrade(
        impostor_dir.join("renamed-native.sqlite3"),
        TranscriptCacheConfig::default(),
        Arc::new(ManualRetentionClock::new(1_700_000_000_000)),
        Arc::new(NoProtectedSessions),
    )
    .await;
    tc_store.shutdown().await.expect("shutdown impostor store");

    let impostor_spec = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-fake".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: impostor_dir.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: true,
            source_lock_dir: None,
        }],
    };
    let err = create_backup(
        &config,
        &area.path().join("out-impostor"),
        Some(&impostor_spec),
        None,
    )
    .await
    .expect_err("transcript-cache impostor must be rejected");
    assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));

    // 2. Unattested quiescence, unsupported mode, and busy source lock
    let valid_native_src = area.path().join("native-src");
    fs::create_dir_all(&valid_native_src).expect("mkdir");
    fs::write(valid_native_src.join("session-1.json"), b"{\"id\":\"s1\"}").expect("write");

    let unattested = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-s1".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: valid_native_src.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: false,
            source_lock_dir: None,
        }],
    };
    let err = create_backup(
        &config,
        &area.path().join("out-unattested"),
        Some(&unattested),
        None,
    )
    .await
    .expect_err("unattested quiescence must fail");
    assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));

    let unsupported = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-s1".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: valid_native_src.display().to_string(),
            consistency_mode: "unsupported".to_owned(),
            quiescence_attested: true,
            source_lock_dir: None,
        }],
    };
    let err = create_backup(
        &config,
        &area.path().join("out-unsupported"),
        Some(&unsupported),
        None,
    )
    .await
    .expect_err("unsupported consistency mode must fail");
    assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));

    let busy_lock_dir = area.path().join("busy-lock");
    let busy_guard = DataDirectory::acquire(&busy_lock_dir).expect("acquire busy lock");
    let busy_spec = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-s1".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: valid_native_src.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: true,
            source_lock_dir: Some(busy_lock_dir.display().to_string()),
        }],
    };
    let err = create_backup(
        &config,
        &area.path().join("out-busy"),
        Some(&busy_spec),
        None,
    )
    .await
    .expect_err("busy source lock must reject native backup");
    assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));
    drop(busy_guard);

    // 3. Concurrent drift detected between pass 1 and pass 2
    let drift_spec = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-s1".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: valid_native_src.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: true,
            source_lock_dir: None,
        }],
    };
    {
        let _hook = inject_concurrent_mutation_for_test(&valid_native_src, |src| {
            fs::write(
                src.join("session-1.json"),
                b"{\"id\":\"s1\",\"mutated\":true}",
            )
            .expect("mutate during backup");
        });
        let drift_out = area.path().join("out-drift");
        let err = create_backup(&config, &drift_out, Some(&drift_spec), None)
            .await
            .expect_err("concurrent write drift must fail");
        assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));
        let verify_drift = verify_backup_dir(&drift_out).await.expect("verify drift");
        assert!(!verify_drift.valid);
    }
    {
        fs::write(valid_native_src.join("session-1.json"), b"{\"id\":\"s1\"}").expect("reset");
        let _hook = inject_concurrent_mutation_for_test(&valid_native_src, |src| {
            fs::write(src.join("session-new.json"), b"{\"id\":\"new\"}")
                .expect("add file during backup");
        });
        let err = create_backup(
            &config,
            &area.path().join("out-drift-add"),
            Some(&drift_spec),
            None,
        )
        .await
        .expect_err("concurrent file addition must fail");
        assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));
        let _ = fs::remove_file(valid_native_src.join("session-new.json"));
    }
    {
        let _hook = inject_concurrent_mutation_for_test(&valid_native_src, |src| {
            fs::remove_file(src.join("session-1.json")).expect("delete file during backup");
        });
        let err = create_backup(
            &config,
            &area.path().join("out-drift-del"),
            Some(&drift_spec),
            None,
        )
        .await
        .expect_err("concurrent file deletion must fail");
        assert!(matches!(err, BackupError::NativeQuiescenceFailed(_)));
    }

    // 4. Valid quiescent native backup succeeds
    fs::write(valid_native_src.join("session-1.json"), b"{\"id\":\"s1\"}").expect("reset");
    let native_backup_dir = area.path().join("out-native-ok");
    let manifest = create_backup(&config, &native_backup_dir, Some(&drift_spec), None)
        .await
        .expect("quiescent native backup succeeds");
    assert!(manifest.recovery_promise.native_sessions_included);
    assert!(
        manifest
            .recovery_promise
            .restores_chat_history_or_model_context
    );
    assert!(
        native_backup_dir
            .join("native/codex-s1/session-1.json")
            .is_file()
    );
}

#[tokio::test]
async fn bkr_005_006_isolated_restore_platform_only_and_sr005_declared_native_failure() {
    let area = TestTempArea::new("005-006");
    let (config, data_dir) = make_config(area.path());
    let storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("storage");
    let orig_id = identity::initialize(&data_dir, &storage, &FakeProtector)
        .await
        .expect("identity");
    seed_full_schema17_state(
        &data_dir.join("node.sqlite3"),
        orig_id.node_id(),
        orig_id.public_key(),
    )
    .await;
    storage.close().await;

    let plat_backup = area.path().join("plat-backup");
    create_backup(&config, &plat_backup, None, None)
        .await
        .expect("plat backup");

    // Non-empty / overlapping target guards
    let non_empty_target = area.path().join("non-empty-target");
    fs::create_dir_all(&non_empty_target).expect("mkdir");
    fs::write(non_empty_target.join("sentinel.txt"), b"x").expect("write");
    let err = verify_restore(&plat_backup, &non_empty_target, &[&data_dir])
        .await
        .expect_err("non-empty target must fail");
    assert!(matches!(err, BackupError::IsolationViolation(_)));

    let overlap_err = verify_restore(&plat_backup, &data_dir.join("sub"), &[&data_dir])
        .await
        .expect_err("overlapping protected data_dir must fail");
    assert!(matches!(overlap_err, BackupError::IsolationViolation(_)));

    #[cfg(windows)]
    {
        let j_target = area.path().join("restore-j-target");
        fs::create_dir_all(&j_target).expect("mkdir rj");
        let j_link = area.path().join("restore-j-link");
        create_windows_junction(&j_link, &j_target);
        let j_err = verify_restore(&plat_backup, &j_link, &[&data_dir])
            .await
            .expect_err("junction restore target must be rejected");
        assert!(matches!(
            j_err,
            BackupError::UnsafePath(_) | BackupError::IsolationViolation(_)
        ));
        let _ = fs::remove_dir(&j_link);
    }

    let iso_plat = area.path().join("iso-plat");
    let report = verify_restore(&plat_backup, &iso_plat, &[&data_dir])
        .await
        .expect("platform-only restore succeeds");
    assert_eq!(
        report.overall_status,
        RestoreOverallStatus::PlatformOnlyVerified
    );
    assert!(report.activatable);
    assert!(!report.restores_chat_history_or_model_context);
    assert_eq!(report.native, ComponentVerifyStatus::NotIncluded);
    assert!(!iso_plat.join("identity.key").exists());

    // Starting unactivated restore directory fails closed with IdentityError::KeyMissing
    let unactivated_storage = Storage::open(&iso_plat.join("node.sqlite3"))
        .await
        .expect("open unactivated storage");
    let init_err = identity::initialize(&iso_plat, &unactivated_storage, &FakeProtector)
        .await
        .expect_err("unactivated target must fail closed with KeyMissing");
    assert!(matches!(init_err, IdentityError::KeyMissing));
    unactivated_storage.close().await;

    // Native-included backup + SR-005 failure when native component is missing/corrupt
    let native_src = area.path().join("native-src");
    fs::create_dir_all(&native_src).expect("mkdir");
    fs::write(native_src.join("thread.jsonl"), b"{\"turn\":1}\n").expect("write");
    let spec = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "codex-main".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: native_src.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: true,
            source_lock_dir: None,
        }],
    };
    let full_backup = area.path().join("full-backup");
    create_backup(&config, &full_backup, Some(&spec), None)
        .await
        .expect("full backup");

    let iso_full = area.path().join("iso-full");
    let full_report = verify_restore(&full_backup, &iso_full, &[&data_dir])
        .await
        .expect("full restore succeeds");
    assert_eq!(
        full_report.overall_status,
        RestoreOverallStatus::FullVerified
    );
    assert_eq!(full_report.native, ComponentVerifyStatus::Verified);
    assert!(
        iso_full
            .join("native-restored/codex-main/thread.jsonl")
            .is_file()
    );

    let manifest_before = fs::read(full_backup.join("manifest.json")).expect("manifest before");
    fs::remove_file(full_backup.join("native/codex-main/thread.jsonl"))
        .expect("delete native file");
    let iso_broken = area.path().join("iso-broken");
    let broken_err = verify_restore(&full_backup, &iso_broken, &[&data_dir])
        .await
        .expect_err("missing declared native component must fail overall restore");
    assert!(matches!(broken_err, BackupError::NativeComponentFailed(_)));
    let manifest_after = fs::read(full_backup.join("manifest.json")).expect("manifest after");
    assert_eq!(
        manifest_before, manifest_after,
        "manifest must not be downgraded"
    );

    let saved_report: super::model::RestoreVerificationReport = serde_json::from_slice(
        &fs::read(iso_broken.join("restore-verification.json")).expect("read report"),
    )
    .expect("parse report");
    assert_eq!(
        saved_report.platform_management,
        ComponentVerifyStatus::Verified
    );
    assert_eq!(saved_report.native, ComponentVerifyStatus::Failed);
    assert_eq!(saved_report.overall_status, RestoreOverallStatus::Failed);
    assert!(!saved_report.activatable);

    let non_activatable_err = activate_restored_target(&iso_broken, true, &FakeProtector)
        .await
        .expect_err("non-activatable restore target must refuse activation");
    assert!(matches!(
        non_activatable_err,
        BackupError::ActivationRejected(_)
    ));

    // Tampered manifest scope_id traversal / duplicate must be rejected before writing outside target
    let escape_backup = area.path().join("escape-backup");
    create_backup(&config, &escape_backup, Some(&spec), None)
        .await
        .expect("escape base backup");
    let escape_manifest_bytes =
        fs::read(escape_backup.join("manifest.json")).expect("read escape manifest");
    let mut escape_manifest: super::model::BackupManifest =
        serde_json::from_slice(&escape_manifest_bytes).expect("parse escape manifest");
    if let super::model::NativeComponentManifest::Included { ref mut scopes, .. } =
        escape_manifest.components.native
    {
        scopes[0].scope_id = "../../escaped".to_owned();
    }
    fs::write(
        escape_backup.join("manifest.json"),
        serde_json::to_vec_pretty(&escape_manifest).expect("encode escape manifest"),
    )
    .expect("write escape manifest");
    let escape_verify = verify_backup_dir(&escape_backup)
        .await
        .expect("verify escape backup");
    assert!(!escape_verify.valid);
    let iso_escape = area.path().join("iso-escape-wrap/target");
    fs::create_dir_all(iso_escape.parent().expect("parent")).expect("create wrap dir");
    let escape_err = verify_restore(&escape_backup, &iso_escape, &[&data_dir])
        .await
        .expect_err("scope_id traversal must be rejected");
    assert!(matches!(escape_err, BackupError::UnsafePath(_)));
    assert!(!area.path().join("escaped").exists());

    // Duplicate scope_id must also be rejected
    let mut dup_manifest: super::model::BackupManifest =
        serde_json::from_slice(&escape_manifest_bytes).expect("parse orig manifest");
    if let super::model::NativeComponentManifest::Included { ref mut scopes, .. } =
        dup_manifest.components.native
    {
        let cloned = scopes[0].clone();
        scopes.push(cloned);
    }
    fs::write(
        escape_backup.join("manifest.json"),
        serde_json::to_vec_pretty(&dup_manifest).expect("encode dup manifest"),
    )
    .expect("write dup manifest");
    let dup_verify = verify_backup_dir(&escape_backup)
        .await
        .expect("verify dup backup");
    assert!(!dup_verify.valid);
    let dup_err = verify_restore(&escape_backup, &area.path().join("iso-dup"), &[&data_dir])
        .await
        .expect_err("duplicate scope_id must be rejected");
    assert!(matches!(dup_err, BackupError::InvalidManifest(_)));
}

#[tokio::test]
async fn bkr_007_008_activation_converges_schema17_and_rejects_old_trust_requests() {
    let area = TestTempArea::new("007-008");
    let (config, data_dir) = make_config(area.path());
    let protector = FakeProtector;

    let storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("storage");
    let orig_identity = identity::initialize(&data_dir, &storage, &protector)
        .await
        .expect("identity");
    let orig_node_id = orig_identity.node_id().to_owned();
    seed_full_schema17_state(
        &data_dir.join("node.sqlite3"),
        &orig_node_id,
        orig_identity.public_key(),
    )
    .await;

    // Issue a signed product request from original node before backup
    let old_intent = RequestIntent {
        actor: EntityId::from_bytes([1; 16]),
        action: ProductAction::SessionInput,
        target: ProductTarget {
            kind: ProductTargetKind::Session,
            id: EntityId::from_bytes([6; 16]),
        },
        payload_digest: [0xAB_u8; 32],
    };
    let old_epoch = RequestEpoch(EntityId::from_bytes([16; 16]));
    let mut old_clock = RequestClock::new(0, 1_000).expect("clock");
    let old_time = old_clock
        .observe(Some(1_000), Some(std::time::Duration::ZERO))
        .expect("time");
    let old_signed = product_requests::issue(
        &orig_identity,
        old_epoch,
        EntityId::from_bytes([15; 16]),
        &old_intent,
        old_time,
    )
    .expect("issue signed request");
    storage.close().await;

    let backup_dir = area.path().join("backup");
    create_backup(&config, &backup_dir, None, None)
        .await
        .expect("backup");
    let iso_dir = area.path().join("iso-activate");
    verify_restore(&backup_dir, &iso_dir, &[&data_dir])
        .await
        .expect("verify restore");

    let no_confirm = activate_restored_target(&iso_dir, false, &protector)
        .await
        .expect_err("activation without confirm must fail");
    assert!(matches!(no_confirm, BackupError::ActivationRejected(_)));

    {
        let _fault =
            inject_activation_fault_for_test(&iso_dir, ActivationFault::BeforeTransactionCommit);
        let rollback_err = activate_restored_target(&iso_dir, true, &protector)
            .await
            .expect_err("injected fault must roll back");
        assert!(matches!(rollback_err, BackupError::ActivationRejected(_)));
        assert!(!iso_dir.join("identity.key").exists());
    }

    let act_report = activate_restored_target(&iso_dir, true, &protector)
        .await
        .expect("activate target");
    assert_eq!(act_report.previous_node_id, orig_node_id);
    assert_ne!(act_report.new_node_id, act_report.previous_node_id);
    assert_eq!(act_report.revoked_client_count, 1);
    assert_eq!(act_report.retired_input_count, 1);
    assert_eq!(act_report.expired_command_count, 1);
    assert_eq!(act_report.invalidated_approval_count, 1);
    assert!(act_report.session_control_state_reset);
    assert!(iso_dir.join("identity.key").is_file());

    let activated_storage = Storage::open(&iso_dir.join("node.sqlite3"))
        .await
        .expect("open activated storage");
    let loaded_identity = identity::initialize(&iso_dir, &activated_storage, &protector)
        .await
        .expect("initialize new identity");
    assert_eq!(loaded_identity.node_id(), act_report.new_node_id);

    // Old signed product request fails verification against new node identity & epoch
    let new_epoch = RequestEpoch(EntityId::decode(&act_report.new_request_epoch).expect("epoch"));
    let mut new_clock = RequestClock::new(0, 2_000).expect("clock");
    let new_time = new_clock
        .observe(Some(2_000), Some(std::time::Duration::ZERO))
        .expect("time");
    let verify_old_req = product_requests::verify(
        old_signed.compact(),
        loaded_identity.public_key(),
        new_epoch,
        &old_intent,
        new_time,
    );
    assert!(verify_old_req.is_err());

    // SessionControlCoordinator starts zeroed
    let source = NativeSourceId(EntityId::from_bytes([3; 16]));
    let session_key =
        NativeSessionKey::from_config(Some(source.0), "native-thread-xyz").expect("key");
    assert_eq!(
        activated_storage
            .session_control()
            .inspect(&session_key, EntityId::from_bytes([6; 16]), None)
            .controller_client_id,
        None
    );

    let pool = activated_storage.pool_for_test();
    let trusted_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM clients WHERE status = 'trusted'")
            .fetch_one(pool)
            .await
            .expect("trusted count");
    assert_eq!(trusted_count, 0);

    let row =
        sqlx::query("SELECT request_epoch, time_floor_ms FROM product_control WHERE singleton = 1")
            .fetch_one(pool)
            .await
            .expect("product_control");
    let epoch: String = row.try_get("request_epoch").expect("epoch");
    let floor: i64 = row.try_get("time_floor_ms").expect("floor");
    assert_eq!(epoch, act_report.new_request_epoch);
    assert_eq!(floor, 0);

    let tombstones: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM node_retired_request_identities")
            .fetch_one(pool)
            .await
            .expect("tombstones");
    assert_eq!(tombstones, 3);

    // Retired input identity is rejected by data_lifecycle::is_identity_retired
    let mut conn = pool.acquire().await.expect("conn");
    let is_retired = crate::session_storage::data_lifecycle_cleanup::is_identity_retired(
        &mut conn,
        "input",
        EntityId::from_bytes([1; 16]),
        1,
        EntityId::from_bytes([11; 16]),
    )
    .await
    .expect("retired check");
    assert!(is_retired);

    let slot_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM node_native_dispatch_slots")
        .fetch_one(&mut *conn)
        .await
        .expect("slots");
    assert_eq!(slot_count, 0);
    let open_dispatches: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_dispatches WHERE lifecycle != 'closed'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("dispatches");
    assert_eq!(open_dispatches, 0);

    // Exhaustive Schema 17 convergence verification across every converged table
    let req_ops_applying: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM node_request_operations WHERE phase = 'applying'")
            .fetch_one(&mut *conn)
            .await
            .expect("node_request_operations");
    assert_eq!(req_ops_applying, 0);
    let active_cmds: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM product_commands WHERE status IN ('accepted', 'dispatching')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("product_commands");
    assert_eq!(active_cmds, 0);
    let pending_approvals: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM product_approvals WHERE state = 'pending'")
            .fetch_one(&mut *conn)
            .await
            .expect("product_approvals");
    assert_eq!(pending_approvals, 0);
    let pending_deliveries: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM product_deliveries WHERE state IN ('not_sent', 'claimed')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("product_deliveries");
    assert_eq!(pending_deliveries, 0);
    let active_attempts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM product_delivery_attempts WHERE transport_state = 'claimed'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("product_delivery_attempts");
    assert_eq!(active_attempts, 0);
    let approval_inv_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM node_approval_invalidations")
            .fetch_one(&mut *conn)
            .await
            .expect("node_approval_invalidations");
    assert!(approval_inv_count >= 1);
    let approval_cmds_open: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_approval_commands WHERE state = 'registered'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_approval_commands");
    assert_eq!(approval_cmds_open, 0);
    let delete_ops_open: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_session_delete_operations WHERE retired = 0 OR phase IN ('accepted', 'coordinating', 'dispatching')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_session_delete_operations");
    assert_eq!(delete_ops_open, 0);
    let release_ops_open: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_release_operations WHERE phase IN ('registered', 'releasing')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_native_release_operations");
    assert_eq!(release_ops_open, 0);
    let source_ops_open: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_source_session_operations WHERE operation_state = 'owned'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_source_session_operations");
    assert_eq!(source_ops_open, 0);
    let catalog_open: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_catalog_commands WHERE state = 'registered' OR intent_cipher IS NOT NULL",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_catalog_commands");
    assert_eq!(catalog_open, 0);
    let live_instances: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_source_instances WHERE lifecycle NOT IN ('closed', 'unknown')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_native_source_instances");
    assert_eq!(live_instances, 0);
    let unclosed_bindings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_resource_bindings WHERE lifecycle NOT IN ('released', 'unknown')",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_native_resource_bindings");
    assert_eq!(unclosed_bindings, 0);
    let armed_writes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM node_native_write_attempts WHERE transport_state = 'armed'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("node_native_write_attempts");
    assert_eq!(armed_writes, 0);
    let activation_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM security_audit WHERE action = 'backup.restore.activated'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("security_audit");
    assert_eq!(activation_audit, 1);

    // Legacy node_launch_profiles.protected_payload must fail-closed under newly activated identity
    let profile_row = sqlx::query(
        "SELECT protected_payload, created_by_request_id FROM node_launch_profiles LIMIT 1",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("launch profile row");
    let stored_cipher: Vec<u8> = profile_row
        .try_get("protected_payload")
        .expect("protected_payload");
    let created_req_id: String = profile_row
        .try_get("created_by_request_id")
        .expect("created_by_request_id");
    let new_launch_ctx = launch_profile_protection_context(
        loaded_identity.node_id(),
        loaded_identity.public_key(),
        &created_req_id,
    );
    assert!(
        protector
            .unprotect(&stored_cipher, &new_launch_ctx)
            .is_err(),
        "legacy protected_payload must fail-closed under newly activated node identity"
    );
    let old_launch_ctx = launch_profile_protection_context(
        &orig_node_id,
        orig_identity.public_key(),
        &created_req_id,
    );
    assert_eq!(
        protector
            .unprotect(&stored_cipher, &old_launch_ctx)
            .expect("legacy payload preserved under orig context"),
        b"{\"executable\":\"codex\"}"
    );

    schema::validate_connection(&mut conn, SCHEMA_VERSION)
        .await
        .expect("schema validate");
    assert!(
        sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(&mut *conn)
            .await
            .expect("fk check")
            .is_empty()
    );
    drop(conn);
    activated_storage.close().await;

    // Re-activating an already-activated target (existing identity.key) must be rejected
    let repeat_activate_err = activate_restored_target(&iso_dir, true, &protector)
        .await
        .expect_err("re-activating target with existing identity.key must fail");
    assert!(matches!(
        repeat_activate_err,
        BackupError::ActivationRejected(_)
    ));

    // Control comparison: original node restarts preserving original identity, trusted client, and time_floor_ms
    let orig_storage = Storage::open(&data_dir.join("node.sqlite3"))
        .await
        .expect("open orig storage");
    let orig_restarted = identity::initialize(&data_dir, &orig_storage, &protector)
        .await
        .expect("orig identity");
    assert_eq!(orig_restarted.node_id(), orig_node_id);
    let orig_trusted: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM clients WHERE status = 'trusted'")
            .fetch_one(orig_storage.pool_for_test())
            .await
            .expect("orig trusted");
    assert_eq!(orig_trusted, 1);
    let orig_floor: i64 =
        sqlx::query_scalar("SELECT time_floor_ms FROM product_control WHERE singleton = 1")
            .fetch_one(orig_storage.pool_for_test())
            .await
            .expect("orig floor");
    assert_eq!(orig_floor, 123_456_789);
    orig_storage.close().await;
}
