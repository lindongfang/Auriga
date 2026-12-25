//! `auriga-node` M2-3 会话全生命周期自动卸载、外部原生会话只读浏览与自动登记、
//! 级联硬删除、一致性备份恢复及 Release 内存基线端到端集成验收测试。
//!
//! 覆盖：`SESS-014`~`SESS-018`、`DAEM-010`~`DAEM-011`、`DAEM-012`（`#[ignore]` Release 基线）。
#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use auriga_node::test_support::backup::{
    BACKUP_MAGIC, BackupManifest, RestoreIdentityMode, create_offline_backup,
    restore_backup_with_terminal, verify_backup,
};
use auriga_node::test_support::control_port::{ControlStore, PairedDeviceRecord};
use auriga_node::test_support::control_store::{
    CURRENT_CONTROL_SCHEMA_VERSION, ControlStoreConfig, SqliteControlStore,
};
use auriga_node::test_support::harness::MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::session_hub::SessionResourcePolicy;
use auriga_node::test_support::{
    ConnectionGrant, LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_platform::ipc::{LocalOwnerEndpoint, current_os_user_id};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::sample_process_metrics;
use auriga_protocol::{
    AccessScope, ApprovalDecideParams, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceAssertion, EmptyCommandParams, ExternalSessionPreviewParams,
    ExternalSessionPromptParams, ExternalSessionsListParams, HelloFrame, HostBackupCreateParams,
    MAX_CONTROL_FRAME_BYTES, PermissionDecisionInput, ServerFrame, SessionArchiveParams,
    SessionCreateParams, SessionDeleteHardParams, SessionForkParams, SessionListParams,
    SessionPromptParams, StreamResumeCursor, SubscriptionCloseReason, TimelineItemKind,
    codec::encode_frame_bytes,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use support::process_identity::{self, Launch, read_pid_log};

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, mock_harness_registry, read_mock_counters,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

fn remaining_processes(launches: &[Launch]) -> Vec<u32> {
    process_identity::Snapshot::read(launches)
        .expect("enumerate OS processes")
        .remaining(launches)
}

fn may_still_be_running(launch: Launch) -> bool {
    !remaining_processes(&[launch]).is_empty()
}

fn confirmed_running(launch: Launch) -> bool {
    process_identity::Snapshot::read(&[launch])
        .expect("enumerate OS processes")
        .confirms(launch)
}

fn reset_pid_log(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_added_extension("creation"));
}

#[test]
fn dbnd_011_external_checks_process_identity() {
    process_identity::assert_identity_controls();
    let tmp = TempTestDir::new("dbnd-011-external");
    let path = tmp.sub("pids.log");
    let pid = std::process::id();
    fs::write(&path, format!("{pid}\n")).unwrap();
    assert_eq!(remaining_processes(&read_pid_log(&path)), [pid]);
    assert!(!confirmed_running(read_pid_log(&path)[0]));
    let created = auriga_platform::process::test_current_process_creation().unwrap();
    let times = path.with_added_extension("creation");
    let prior = if created == 1 { 2 } else { 1 };
    fs::write(&times, format!("{pid} {prior}\n")).unwrap();
    assert!(!may_still_be_running(read_pid_log(&path)[0]));
    fs::write(&path, format!("{pid}\n{pid}\n")).unwrap();
    assert_eq!(remaining_processes(&read_pid_log(&path)), [pid, pid]);
    fs::write(&times, format!("{pid} {created}\n{pid} {prior}\n")).unwrap();
    assert_eq!(remaining_processes(&read_pid_log(&path)), [pid]);
    let records = read_pid_log(&path);
    assert!(confirmed_running(records[0]));
    assert!(!confirmed_running(records[1]));
}

async fn assert_all_logged_pids_dead(pid_log: &Path, context: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let pids = read_pid_log(pid_log);
        let alive = remaining_processes(&pids);
        if alive.is_empty() {
            process_identity::report(context, &pids);
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{context}: 仍有 Mock 子进程存活 PIDs={alive:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn sha256_file_hex(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let digest = Sha256::digest(&bytes);
    digest.iter().fold(String::with_capacity(64), |mut acc, b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{b:02x}");
        acc
    })
}

fn admit_remote_notifier_grant(host: &HeadlessHost, device_id: &str) -> ConnectionGrant {
    let trust = host.trust_gate();
    let local = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit local admin");
    let admin = local.admin_token().expect("admin token");
    trust
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: device_id.to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 77,
                },
                public_key: vec![9, 8, 7, 6],
            },
        )
        .expect("approve notifier");
    trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: device_id.to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("admit notifier")
}

fn admit_local_admin_grant(host: &HeadlessHost) -> ConnectionGrant {
    let raw_uid = current_os_user_id().expect("os user id");
    let uid = OsUserId::new(raw_uid).expect("valid os user id");
    host.trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(uid),
        )
        .expect("admit local admin")
}

#[derive(Clone, Copy)]
struct E2eHostOptions {
    policy: SessionResourcePolicy,
    idle_override: Option<Duration>,
    request_timeout: Duration,
    bind_local_ipc: bool,
}

fn start_e2e_host_with_options(
    data_dir: &Path,
    log_dir: &Path,
    registry: HarnessRegistryConfig,
    options: E2eHostOptions,
) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = registry;
    cfg.policy = options.policy;
    cfg.idle_reclaim_override = options.idle_override;
    cfg.harness_request_timeout = options.request_timeout;
    cfg.bind_local_ipc = options.bind_local_ipc;
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost")
}

fn start_e2e_host(
    data_dir: &Path,
    log_dir: &Path,
    registry: HarnessRegistryConfig,
    policy: SessionResourcePolicy,
    idle_override: Option<Duration>,
    bind_local_ipc: bool,
) -> HeadlessHost {
    start_e2e_host_with_options(
        data_dir,
        log_dir,
        registry,
        E2eHostOptions {
            policy,
            idle_override,
            request_timeout: Duration::from_secs(15),
            bind_local_ipc,
        },
    )
}

async fn query_host_active_sessions(client: &mut InProcessProtocolClient) -> u32 {
    let CommandResponse::HostStatus(snap) = client
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("host_status")
    else {
        panic!("unexpected host_status response");
    };
    snap.active_sessions
}

fn receipt_create_command(ws: &Path, harness: &str) -> CommandPayload {
    CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: ws.to_string_lossy().into_owned(),
        harness_id: harness.to_owned(),
        title: None,
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: BTreeMap::new(),
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_072_cross_window_and_host_restart() {
    let tmp = TempTestDir::new("sess072");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let launch = || {
        start_e2e_host(
            &tmp.sub("data"),
            &tmp.sub("logs"),
            mock_harness_registry(BTreeMap::new()),
            SessionResourcePolicy::standard(),
            None,
            false,
        )
    };
    let create = || receipt_create_command(&ws, "mock");
    let query = || CommandPayload::HostStatus(EmptyCommandParams {});
    let host = launch();
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let original = owner.send_command_with_id("wb-1", create()).await.unwrap();
    owner.send_command_with_id("wb-2", query()).await.unwrap();
    for (key, payload) in [("wb-1", query()), ("wb-2", create())] {
        assert_eq!(
            owner
                .send_command_with_id(key, payload)
                .await
                .unwrap_err()
                .0,
            ContractErrorCategory::InvalidRequest
        );
    }
    assert_eq!(host.control_store().list_sessions(false).unwrap().len(), 1);
    let mut admin = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admit_local_admin_grant(&host),
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await;
    admin.send_command_with_id("wb-1", query()).await.unwrap();
    assert_eq!(
        admin
            .send_command_with_id("wb-1", create())
            .await
            .unwrap_err()
            .0,
        ContractErrorCategory::Unauthorized
    );
    drop(admin);
    drop(owner);
    host.shutdown().await;
    let restarted = launch();
    let mut owner = InProcessProtocolClient::connect_local_owner(&restarted).await;
    assert_eq!(
        owner
            .send_command_with_id("wb-1", query())
            .await
            .unwrap_err()
            .0,
        ContractErrorCategory::InvalidRequest
    );
    assert_eq!(
        owner.send_command_with_id("wb-1", create()).await.unwrap(),
        original
    );
    let fresh = owner.send_command_with_id("wb-2", create()).await.unwrap();
    assert_ne!(fresh, original);
    assert_eq!(
        restarted
            .control_store()
            .list_sessions(false)
            .unwrap()
            .len(),
        2
    );
    drop(owner);
    restarted.shutdown().await;
}

async fn create_with_receipt(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    harness: &str,
) -> String {
    let CommandResponse::SessionCreate(created) = client
        .send_command_with_id("receipt-create", receipt_create_command(ws, harness))
        .await
        .expect("create with receipt")
    else {
        panic!("expected create")
    };
    created.session_id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cstr_015_016_two_nodes_delete_either_end_and_replay() {
    let tmp = TempTestDir::new("cstr015");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let mut source_ids = std::collections::HashSet::new();
    let launch = |node: &str| {
        let data = tmp.sub(node);
        let mut registry = HarnessRegistryConfig::new();
        registry.register(
            "codex",
            HarnessCommandSpec {
                program: support::find_mock_codex_exe(),
                env_overrides: BTreeMap::from([
                    ("AURIGA_HOST_TEST_MOCK_CODEX".into(), "1".into()),
                    (
                        "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
                        tmp.sub(&format!("wire-{node}")).display().to_string(),
                    ),
                ]),
                ..HarnessCommandSpec::default()
            },
        );
        start_e2e_host(
            &data,
            &tmp.sub(&format!("logs-{node}")),
            registry,
            SessionResourcePolicy::standard(),
            None,
            false,
        )
    };
    let mut pairs = Vec::new();
    for node in ["source", "child"] {
        let host = launch(node);
        let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
        let create = receipt_create_command(&ws, "codex");
        let CommandResponse::SessionCreate(created) = owner
            .send_command_with_id("receipt-create", create.clone())
            .await
            .unwrap()
        else {
            panic!("create")
        };
        let source = created.session_id.clone();
        assert!(source_ids.insert(source.clone()));
        assert!(owner.subscribe_cursor("sub", &source, None).await.is_none());
        owner
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: source.clone(),
                text: "fork fixture".into(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
            .expect("turn");
        wait_turn_done_with_seq(&mut owner, "sub").await;
        let fork = CommandPayload::SessionFork(SessionForkParams {
            session_id: source.clone(),
            use_worktree: Some(false),
            base_branch: None,
            new_branch: None,
        });
        let CommandResponse::SessionFork(child) = owner
            .send_command_with_id("fork", fork.clone())
            .await
            .expect("fork")
        else {
            panic!("expected fork")
        };
        assert_eq!(host.control_store().list_sessions(true).unwrap().len(), 2);
        pairs.push((node, host, owner, create, created, fork, child));
    }
    // 每一轮删除和重放均保留另一节点在线，逐行比较其关联会话。
    let mut previous: Option<HeadlessHost> = None;
    while let Some((node, host, mut owner, create, created, fork, child)) = pairs.pop() {
        let other = pairs.first().map(|p| &p.1).or(previous.as_ref()).unwrap();
        assert_ne!(host.node_id(), other.node_id());
        let peer = other.control_store().list_sessions(true).unwrap();
        let source = created.session_id.clone();
        let target = if node == "source" {
            &source
        } else {
            &child.forked_session_id
        };
        let delete = CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: target.clone(),
            cleanup_worktree: false,
        });
        let deleted = owner
            .send_command_with_id("delete", delete.clone())
            .await
            .expect("delete");
        let survivor = host.control_store().list_sessions(true).unwrap();
        assert_eq!(survivor.len(), 1);
        assert_ne!(&survivor[0].session_id, target);
        drop(owner);
        host.shutdown().await;
        let path = tmp.sub(&format!("wire-{node}"));
        let before = fs::read(&path).unwrap();
        assert!(!before.is_empty());
        let restarted = launch(node);
        let mut client = InProcessProtocolClient::connect_local_owner(&restarted).await;
        assert_eq!(
            client
                .send_command_with_id("receipt-create", create)
                .await
                .unwrap(),
            CommandResponse::SessionCreate(created)
        );
        assert_eq!(
            client
                .send_command_with_id("fork", fork)
                .await
                .expect("replay fork"),
            CommandResponse::SessionFork(child.clone())
        );
        assert_eq!(
            client
                .send_command_with_id("delete", delete)
                .await
                .expect("replay delete"),
            deleted
        );
        for id in [&source, &child.forked_session_id] {
            assert_eq!(
                restarted
                    .control_store()
                    .get_session(id)
                    .expect("session")
                    .is_some(),
                id != target
            );
        }
        assert!(
            survivor.eq(&restarted.control_store().list_sessions(true).unwrap()),
            "unexpected stored state"
        );
        assert!(
            peer.eq(&other.control_store().list_sessions(true).unwrap()),
            "unexpected stored state"
        );
        assert!(
            fs::read(&path).unwrap().eq(&before),
            "replay sent a driver command"
        );
        drop(client);
        if let Some(prior) = previous.replace(restarted) {
            prior.shutdown().await;
        }
        eprintln!("DREG-010 node={node} replay=3 new_frames=0 peer_unchanged=true");
    }
    previous.unwrap().shutdown().await;
}

async fn create_session_and_sub(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    sub_id: &str,
) -> (String, auriga_protocol::TimelineGeneration) {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some(format!("title-{sub_id}")),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_create")
    else {
        panic!("unexpected session_create");
    };
    let extra = client
        .subscribe_cursor(sub_id, &created.session_id, None)
        .await;
    assert!(extra.is_none());
    (created.session_id, created.generation)
}

async fn wait_turn_done_with_seq(client: &mut InProcessProtocolClient, sub_id: &str) -> (u64, u32) {
    wait_turn_done_with_initial(client, sub_id, None).await
}

async fn wait_turn_done_with_initial(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    initial_frame: Option<ServerFrame>,
) -> (u64, u32) {
    let mut max_seq = 0_u64;
    let mut max_turn = 0_u32;
    if let Some(frame) = initial_frame {
        match frame {
            ServerFrame::StreamReset { .. } | ServerFrame::StreamLagged { .. } => {
                panic!("干净唤醒不得收 Reset 或 Lagged: {frame:?}");
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame: df,
            } if subscription_id == sub_id => {
                max_seq = max_seq.max(df.stamp.event_seq().get());
                max_turn = max_turn.max(df.delta.turn_index);
                if df.delta.item_key.ends_with(":turn_end") {
                    return (max_seq, max_turn);
                }
            }
            _ => {}
        }
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "等待 {sub_id} 轮次结束超时");
        if let Some(frame) = client.next_frame(rem).await {
            match frame {
                ServerFrame::StreamReset {
                    subscription_id, ..
                }
                | ServerFrame::StreamLagged {
                    subscription_id, ..
                } if subscription_id == sub_id => {
                    panic!("干净唤醒不得收 Reset 或 Lagged");
                }
                ServerFrame::StreamDelta {
                    subscription_id,
                    frame: df,
                } if subscription_id == sub_id => {
                    max_seq = max_seq.max(df.stamp.event_seq().get());
                    max_turn = max_turn.max(df.delta.turn_index);
                    if df.delta.item_key.ends_with(":turn_end") {
                        return (max_seq, max_turn);
                    }
                }
                _ => {}
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_014_default_policy_disabled_and_active_protection_e2e() {
    assert_eq!(SessionResourcePolicy::standard().idle_reclaim_seconds, 1800);

    let tmp = TempTestDir::new("sess014");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");

    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );

    // 1. 设 idle_reclaim_seconds = 0 禁用自动卸载：完成后等待 180ms 仍保持活跃。
    let disabled_policy = SessionResourcePolicy {
        idle_reclaim_seconds: 0,
        max_queued_inputs_per_session: 3,
    };
    let host_dis = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs.clone()),
        disabled_policy,
        None,
        false,
    );
    let mut client = InProcessProtocolClient::connect_local_owner(&host_dis).await;
    let (sid_dis, _) = create_session_and_sub(&mut client, &ws, "sub-dis").await;
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_dis,
            text: "quick".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");
    let _ = wait_turn_done_with_seq(&mut client, "sub-dis").await;
    tokio::time::sleep(Duration::from_millis(180)).await;
    assert_eq!(query_host_active_sessions(&mut client).await, 1);
    drop(client);
    host_dis.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "sess_014 disabled host shutdown").await;

    // 2. 缩时空闲覆写 120ms，但发起 [SLOW_HOLD] 保持活跃运行：超过 280ms 绝不可卸载！
    reset_pid_log(&pid_log);
    let tmp2 = TempTestDir::new("sess014-hold");
    let data2 = tmp2.sub("data");
    let log2 = tmp2.sub("logs");
    let host_hold = start_e2e_host(
        &data2,
        &log2,
        mock_harness_registry(envs),
        SessionResourcePolicy::standard(),
        Some(Duration::from_millis(120)),
        false,
    );
    let mut client2 = InProcessProtocolClient::connect_local_owner(&host_hold).await;
    let (sid_hold, _) = create_session_and_sub(&mut client2, &ws, "sub-hold").await;
    let _ = client2
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_hold,
            text: "[SLOW_HOLD] keep alive".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("hold prompt");
    tokio::time::sleep(Duration::from_millis(280)).await;
    assert_eq!(
        query_host_active_sessions(&mut client2).await,
        1,
        "活跃运行期绝不能触发空闲卸载"
    );
    let pids = read_pid_log(&pid_log);
    assert_eq!(pids.len(), 1);
    assert!(confirmed_running(pids[0]), "活跃底层 ACP 子进程必须存活");
    assert!(host_hold.process_registry().is_pid_managed(pids[0].pid));

    drop(client2);
    host_hold.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "sess_014 hold host shutdown").await;
    assert!(host_hold.process_registry().snapshot().drained());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_015_idle_reclaim_transparent_resume_continuous_turns_e2e() {
    // 同一连接分阶段复用，旧流结束必须归属旧标识，不能充当下一次干净唤醒的首帧。
    async fn expect_idle_end(client: &mut InProcessProtocolClient, id: &str) {
        assert!(matches!(
            client.next_frame(Duration::from_secs(4)).await,
            Some(ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: SubscriptionCloseReason::StreamEnded,
            }) if subscription_id == id
        ));
    }

    let tmp = TempTestDir::new("sess015");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");
    let counters_file = tmp.sub("counters.log");
    let resume_log = tmp.sub("resume.log");

    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    envs.insert(
        "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
        counters_file.to_string_lossy().into_owned(),
    );
    envs.insert(
        "AURIGA_MOCK_RESUME_LOG".to_owned(),
        resume_log.to_string_lossy().into_owned(),
    );

    let host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs.clone()),
        SessionResourcePolicy::standard(),
        Some(Duration::from_millis(300)),
        false,
    );
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 会话 1：完成 turn 0 后等自动卸载，然后【先 Prompt 后 Subscribe(resume_cursor)】
    let (sid1, gen1) = create_session_and_sub(&mut client, &ws, "s1").await;
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid1.clone(),
            text: "s1-turn0".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s1 turn 0");
    let (last_seq_1, turn_done_1) = wait_turn_done_with_seq(&mut client, "s1").await;
    assert_eq!(turn_done_1, 0);

    let deadline = Instant::now() + Duration::from_secs(4);
    while query_host_active_sessions(&mut client).await > 0 {
        assert!(Instant::now() < deadline, "等待 s1 自动空闲卸载超时");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    expect_idle_end(&mut client, "s1").await;
    assert_all_logged_pids_dead(&pid_log, "sess_015 after s1 idle reclaim").await;
    let snap1 = host
        .transcript_store()
        .expect("ts")
        .recovery_snapshot(&sid1)
        .expect("snap");
    assert!(!snap1.is_dirty);
    assert_eq!(snap1.watermark.expect("wm").next_turn_index, 1);

    // 路径 1 唤醒：先发送第 2 轮 SessionPrompt，再带游标订阅。
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid1.clone(),
            text: "s1-turn1".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s1 turn 1");
    let initial_1 = client
        .subscribe_cursor(
            "s1-resumed",
            &sid1,
            Some(StreamResumeCursor {
                generation: gen1,
                last_event_seq: last_seq_1,
            }),
        )
        .await;
    let (_, resumed_turn_1) =
        wait_turn_done_with_initial(&mut client, "s1-resumed", initial_1).await;
    assert_eq!(resumed_turn_1, 1);
    expect_idle_end(&mut client, "s1-resumed").await;

    // 会话 2：完成 turn 0 后等自动卸载，然后【先 Subscribe(resume_cursor) 后 Prompt】
    let (sid2, gen2) = create_session_and_sub(&mut client, &ws, "s2").await;
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid2.clone(),
            text: "s2-turn0".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s2 turn 0");
    let (last_seq_2, _) = wait_turn_done_with_seq(&mut client, "s2").await;

    let deadline2 = Instant::now() + Duration::from_secs(4);
    while query_host_active_sessions(&mut client).await > 0 {
        assert!(Instant::now() < deadline2, "等待 s2 自动空闲卸载超时");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    expect_idle_end(&mut client, "s2").await;
    let initial_2 = client
        .subscribe_cursor(
            "s2-resumed",
            &sid2,
            Some(StreamResumeCursor {
                generation: gen2,
                last_event_seq: last_seq_2,
            }),
        )
        .await;
    assert!(
        initial_2.is_none(),
        "s2 干净唤醒不应收到首帧: {initial_2:?}"
    );
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid2,
            text: "s2-turn1".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s2 turn 1");
    let (_, resumed_turn_2) =
        wait_turn_done_with_initial(&mut client, "s2-resumed", initial_2).await;
    assert_eq!(resumed_turn_2, 1);

    let counters = read_mock_counters(&counters_file);
    let new_cnt = counters.iter().filter(|c| *c == "session_new").count();
    let resume_cnt = counters.iter().filter(|c| *c == "session_resume").count();
    assert_eq!(
        new_cnt, 2,
        "两会话各只应创建一次原生会话，不得重建: {counters:?}"
    );
    assert_eq!(
        resume_cnt, 2,
        "两次唤醒必须均走 session/resume: {counters:?}"
    );

    let deadline_s2_end = Instant::now() + Duration::from_secs(4);
    while query_host_active_sessions(&mut client).await > 0 {
        assert!(Instant::now() < deadline_s2_end, "等待 s2 结束卸载超时");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    expect_idle_end(&mut client, "s2-resumed").await;

    // 会话 3：验证 session/resume 返回 -32601 回退 session/load 且重放 270 条更新时不死锁、保代际与续轮次（P1-2）。
    let (sid3, gen3) = create_session_and_sub(&mut client, &ws, "s3").await;
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid3.clone(),
            text: "s3-turn0".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s3 turn 0");
    let (last_seq_3, _) = wait_turn_done_with_seq(&mut client, "s3").await;

    let deadline3 = Instant::now() + Duration::from_secs(4);
    while query_host_active_sessions(&mut client).await > 0 {
        assert!(Instant::now() < deadline3, "等待 s3 自动空闲卸载超时");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    expect_idle_end(&mut client, "s3").await;
    let mut fallback_envs = envs;
    fallback_envs.insert("AURIGA_MOCK_UNSUPPORTED_RESUME".to_owned(), "1".to_owned());
    fallback_envs.insert("AURIGA_MOCK_LOAD_UPDATE_COUNT".to_owned(), "270".to_owned());
    host.harness_adapter().set_command(
        "mock",
        mock_harness_registry(fallback_envs)
            .get("mock")
            .expect("mock")
            .clone(),
    );

    let initial_3 = client
        .subscribe_cursor(
            "s3-resumed",
            &sid3,
            Some(StreamResumeCursor {
                generation: gen3,
                last_event_seq: last_seq_3,
            }),
        )
        .await;
    assert!(
        initial_3.is_none(),
        "s3 干净唤醒不应收到首帧: {initial_3:?}"
    );
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid3.clone(),
            text: "s3-turn1".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("s3 turn 1");
    let (latest, resumed_turn_3) =
        wait_turn_done_with_initial(&mut client, "s3-resumed", initial_3).await;
    assert_eq!(resumed_turn_3, 1);

    // 同一连接紧接着发起新订阅。旧订阅的关闭通知既不能冒充新首帧，也不能丢弃。
    client
        .send_raw(auriga_protocol::ClientFrame::Unsubscribe {
            subscription_id: "s3-resumed".into(),
        })
        .await;
    let next = client
        .subscribe_cursor(
            "s3-latest",
            &sid3,
            Some(StreamResumeCursor {
                generation: gen3,
                last_event_seq: latest,
            }),
        )
        .await;
    assert!(next.is_none(), "新订阅没有待回放帧");
    assert!(matches!(
        client.next_frame(Duration::from_secs(4)).await,
        Some(ServerFrame::SubscriptionClosed {
            subscription_id,
            reason: SubscriptionCloseReason::Unsubscribed,
        }) if subscription_id == "s3-resumed"
    ));

    let counters_after = read_mock_counters(&counters_file);
    let load_cnt = counters_after
        .iter()
        .filter(|c| *c == "session_load")
        .count();
    assert_eq!(
        load_cnt, 1,
        "270 条重放更新回退 session/load 必须一次性唤醒成功不死锁: {counters_after:?}"
    );

    drop(client);
    host.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "sess_015 end").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_016_external_sessions_zero_side_effect_270_preview_and_unsupported_e2e() {
    let tmp = TempTestDir::new("sess016");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");

    let mut base_envs = BTreeMap::new();
    base_envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    base_envs.insert("AURIGA_MOCK_LOAD_UPDATE_COUNT".to_owned(), "270".to_owned());

    // === 阶段 A：ttl = Duration::ZERO 禁用模式（每次调用新建并立即退出，pid_log.len() == 3）+ RBAC + 零落库 ===
    let host_zero = start_e2e_host_with_options(
        &data_dir,
        &log_dir,
        mock_harness_registry(base_envs.clone()),
        E2eHostOptions {
            policy: SessionResourcePolicy::standard(),
            idle_override: None,
            request_timeout: Duration::from_secs(15),
            bind_local_ipc: false,
        },
    );

    let admin_grant = admit_local_admin_grant(&host_zero);
    let notif_grant = admit_remote_notifier_grant(&host_zero, "notif-016");
    let mut admin_client = InProcessProtocolClient::connect_pre_authorized(
        &host_zero,
        admin_grant,
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await;
    let mut notif_client = InProcessProtocolClient::connect_pre_authorized(
        &host_zero,
        notif_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;
    let mut owner_client = InProcessProtocolClient::connect_local_owner(&host_zero).await;

    let ws_str = ws.to_string_lossy().into_owned();
    let ws_alt_str = ws.join(".").to_string_lossy().into_owned();
    for cli in [&mut admin_client, &mut notif_client] {
        let err1 = cli
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(err1.0, ContractErrorCategory::Unauthorized);
        let err2 = cli
            .send_command(CommandPayload::ExternalSessionPreview(
                ExternalSessionPreviewParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "ext-nat-1".to_owned(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(err2.0, ContractErrorCategory::Unauthorized);
    }

    let CommandResponse::ExternalSessionsList(page1) = owner_client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("page 1")
    else {
        panic!("expected ExternalSessionsList");
    };
    assert_eq!(page1.sessions.len(), 2);
    assert_eq!(page1.next_cursor.as_deref(), Some("ext-page-2"));
    assert_eq!(page1.sessions[0].registered_session_id, None);

    let CommandResponse::ExternalSessionsList(page2) = owner_client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_alt_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: page1.next_cursor,
            },
        ))
        .await
        .expect("page 2")
    else {
        panic!("expected page 2");
    };
    assert_eq!(page2.sessions.len(), 1);
    assert_eq!(page2.sessions[0].native_session_id, "ext-nat-3");
    assert_eq!(page2.next_cursor, None);

    let CommandResponse::ExternalSessionPreview(preview_zero) = owner_client
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
        .await
        .expect("preview 270 updates")
    else {
        panic!("expected ExternalSessionPreview");
    };
    assert_eq!(preview_zero.items.len(), 270);
    assert_eq!(preview_zero.items[0].kind, TimelineItemKind::UserPrompt);
    assert_eq!(
        preview_zero.items[1].kind,
        TimelineItemKind::AssistantMessage
    );

    assert_eq!(read_pid_log(&pid_log).len(), 3);
    assert_all_logged_pids_dead(&pid_log, "sess_016 ttl=0 immediate exit").await;
    assert!(
        host_zero
            .control_store()
            .list_workspaces()
            .expect("ws")
            .is_empty()
    );
    assert!(
        host_zero
            .control_store()
            .list_sessions(true)
            .expect("sess")
            .is_empty()
    );
    assert_eq!(query_host_active_sessions(&mut owner_client).await, 0);

    drop(admin_client);
    drop(notif_client);
    drop(owner_client);
    host_zero.shutdown().await;

    // 校验阶段 A 只读浏览零写入双库：
    {
        let ctrl_ro = Connection::open(data_dir.join("control.db")).expect("ctrl ro");
        let idem_cnt: i64 = ctrl_ro
            .query_row("SELECT COUNT(*) FROM command_idempotency", [], |r| r.get(0))
            .expect("idem cnt");
        assert_eq!(idem_cnt, 0, "外部只读浏览绝不得写入 command_idempotency");
        let ts_ro = Connection::open(data_dir.join("transcript.db")).expect("ts ro");
        for tbl in [
            "transcript_events",
            "session_subagents",
            "blobs",
            "active_dirty_sessions",
        ] {
            let cnt: i64 = ts_ro
                .query_row(&format!("SELECT COUNT(*) FROM {tbl}"), [], |r| r.get(0))
                .expect("ts tbl cnt");
            assert_eq!(cnt, 0, "外部只读浏览绝不得写入 {tbl}");
        }
    }

    // === 阶段 B：单次即用即关、并发等效路径 Singleflight 去重、PreviewScopeTracker、set_command 隔离与错误销毁 ===
    let tmp_pool = TempTestDir::new("sess016-pool");
    let data_pool = tmp_pool.sub("data");
    let log_pool = tmp_pool.sub("logs");
    let pid_pool = tmp_pool.sub("pids_pool.log");
    let mut pool_envs = base_envs.clone();
    pool_envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_pool.to_string_lossy().into_owned(),
    );
    let host_pool = start_e2e_host_with_options(
        &data_pool,
        &log_pool,
        mock_harness_registry(pool_envs.clone()),
        E2eHostOptions {
            policy: SessionResourcePolicy::standard(),
            idle_override: None,
            request_timeout: Duration::from_millis(800),
            bind_local_ipc: false,
        },
    );
    let mut owner_p1 = InProcessProtocolClient::connect_local_owner(&host_pool).await;
    let mut owner_p2 = InProcessProtocolClient::connect_local_owner(&host_pool).await;

    // 1) 单次列表查询冷启 1 个短命进程，完成后立即退出回收，不驻留后台只读池。
    let _ = owner_p1
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("single list 1");
    assert_eq!(
        read_pid_log(&pid_pool).len(),
        1,
        "单次列表应只启动 1 个短命只读子进程"
    );
    assert_all_logged_pids_dead(&pid_pool, "sess_016 single list exits immediately").await;

    // 2) 并发同键等效路径（ws_alt_str vs ws_str）预览：通过 Singleflight 去重仅新增 1 个短命进程，返回后即关闭。
    let (res_a, res_b) = tokio::join!(
        owner_p1.send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_alt_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        )),
        owner_p2.send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
    );
    assert!(res_a.is_ok() && res_b.is_ok());
    let pids_after_sf = read_pid_log(&pid_pool);
    assert_eq!(
        pids_after_sf.len(),
        2,
        "等效工作区路径的并发预览必须经 Singleflight 去重为 1 次冷启"
    );
    assert_all_logged_pids_dead(&pid_pool, "sess_016 singleflight preview exits immediately").await;

    // 3) 热更 set_command 启用跨会话/自环噪声校验：单次预览启动第 3 个短命进程并严格过滤跨会话污染。
    let mut iso_envs = pool_envs.clone();
    iso_envs.insert(
        "AURIGA_MOCK_LOAD_CROSS_SCOPE_NOISE".to_owned(),
        "1".to_owned(),
    );
    host_pool.harness_adapter().set_command(
        "mock",
        mock_harness_registry(iso_envs)
            .get("mock")
            .expect("mock")
            .clone(),
    );

    let CommandResponse::ExternalSessionPreview(preview_b) = owner_p1
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
            },
        ))
        .await
        .expect("preview B with cross-scope isolation")
    else {
        panic!("expected ExternalSessionPreview");
    };
    let pids_after_iso = read_pid_log(&pid_pool);
    assert_eq!(
        pids_after_iso.len(),
        3,
        "set_command 热更后单次预览应使用新命令冷启第 3 个短命进程并立即退出"
    );
    assert_all_logged_pids_dead(&pid_pool, "sess_016 preview_b exits immediately").await;
    let combined_texts: Vec<&str> = preview_b.items.iter().map(|i| i.text.as_str()).collect();
    assert!(
        !combined_texts.iter().any(|t| t.contains("LEAK_FROM_")
            || t.contains("SELF_LOOP_ROOT")
            || t.contains("FORGED_PARENT")),
        "PreviewScopeTracker 必须丢弃 A 会话、未声明第三方、空白与自环/伪造父节点事件"
    );
    assert!(
        combined_texts.contains(&"valid-child-output"),
        "合法已委派子会话消息必须保留"
    );
    assert!(
        preview_b.items.len() >= 272,
        "超过 256 条通知必须完整收齐不阻塞：actual={}",
        preview_b.items.len()
    );

    // 验证 set_command 切换 -32601、RPC 错误与超时立即销毁不回池：
    for (env_key, env_val, expected_cat) in [
        (
            "AURIGA_MOCK_UNSUPPORTED_EXTERNAL",
            "1",
            ContractErrorCategory::CapabilityUnsupported,
        ),
        (
            "AURIGA_MOCK_EXTERNAL_RPC_ERROR",
            "1",
            ContractErrorCategory::InternalUnavailable,
        ),
        (
            "AURIGA_MOCK_EXTERNAL_TIMEOUT_MS",
            "2000",
            ContractErrorCategory::InternalUnavailable,
        ),
    ] {
        // 健康命令与失败命令分别只启动一次，两次启动都必须纳入累计退出检查。
        let before = read_pid_log(&pid_pool).len();
        host_pool.harness_adapter().set_command(
            "mock",
            mock_harness_registry(pool_envs.clone())
                .get("mock")
                .expect("mock")
                .clone(),
        );
        let _ = owner_p1
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                },
            ))
            .await
            .expect("healthy list before error check");
        assert_eq!(read_pid_log(&pid_pool).len(), before + 1);

        let mut bad_envs = pool_envs.clone();
        bad_envs.insert(env_key.to_owned(), env_val.to_owned());
        host_pool.harness_adapter().set_command(
            "mock",
            mock_harness_registry(bad_envs)
                .get("mock")
                .expect("mock")
                .clone(),
        );
        let err = owner_p1
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(err.0, expected_cat, "env={env_key}");
        assert_eq!(read_pid_log(&pid_pool).len(), before + 2, "env={env_key}");
        assert_all_logged_pids_dead(&pid_pool, env_key).await;
    }

    // 切回健康桩验证单次列表即用即关，无需等待任何读池 TTL：
    host_pool.harness_adapter().set_command(
        "mock",
        mock_harness_registry(pool_envs.clone())
            .get("mock")
            .expect("mock")
            .clone(),
    );
    let _ = owner_p1
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("healthy list exits immediately without TTL retention");
    assert_eq!(read_pid_log(&pid_pool).len(), 10);
    assert_all_logged_pids_dead(&pid_pool, "sess_016 healthy list immediate reclaim").await;

    drop(owner_p1);
    drop(owner_p2);
    host_pool.shutdown().await;

    // === 阶段 C：写接管（external_session_prompt / start_session / delete_native_session）主动驱逐与五步停机归零 ===
    let tmp_evict = TempTestDir::new("sess016-evict");
    let data_ev = tmp_evict.sub("data");
    let log_ev = tmp_evict.sub("logs");
    let pid_ev = tmp_evict.sub("pids_evict.log");
    let mut ev_envs = base_envs;
    ev_envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_ev.to_string_lossy().into_owned(),
    );
    let host_ev = start_e2e_host_with_options(
        &data_ev,
        &log_ev,
        mock_harness_registry(ev_envs),
        E2eHostOptions {
            policy: SessionResourcePolicy::standard(),
            idle_override: None,
            request_timeout: Duration::from_secs(15),
            bind_local_ipc: false,
        },
    );
    let mut owner_ev = InProcessProtocolClient::connect_local_owner(&host_ev).await;

    // 1) 执行只读列表后立即退出无常驻连接，再调用 external_session_prompt 正常接管：
    let _ = owner_ev
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("ephemeral read conn 1");
    let ro_pid_1 = *read_pid_log(&pid_ev).last().expect("ro pid 1");
    let dl1 = Instant::now() + Duration::from_secs(3);
    while may_still_be_running(ro_pid_1) && Instant::now() < dl1 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !may_still_be_running(ro_pid_1),
        "ephemeral list 1 只读子进程完成即退出"
    );

    let CommandResponse::ExternalSessionPrompt(ext_p1) = owner_ev
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
                title: Some("Takeover".to_owned()),
                text: Some("hello takeover".to_owned()),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("external_session_prompt first")
    else {
        panic!("expected ExternalSessionPrompt");
    };
    assert!(ext_p1.newly_registered);

    // 不同原始路径写法重复调用 external_session_prompt 命中同一逻辑 session_id：
    let CommandResponse::ExternalSessionPrompt(ext_p2) = owner_ev
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_alt_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
                title: None,
                text: Some("second takeover".to_owned()),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("external_session_prompt second")
    else {
        panic!("expected second ExternalSessionPrompt");
    };
    assert!(!ext_p2.newly_registered);
    assert_eq!(ext_p2.session_id, ext_p1.session_id);

    // 2) 只读列表完成后进程即关，再执行 start_session (经 session_prompt) 不受残留阻滞：
    let _ = owner_ev
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("ephemeral read conn 2");
    let ro_pid_2 = *read_pid_log(&pid_ev).last().expect("ro pid 2");
    let dl2 = Instant::now() + Duration::from_secs(3);
    while may_still_be_running(ro_pid_2) && Instant::now() < dl2 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !may_still_be_running(ro_pid_2),
        "ephemeral list 2 只读子进程完成即退出"
    );
    let (new_sid, _) = create_session_and_sub(&mut owner_ev, &ws, "sub-ev").await;
    let _ = owner_ev
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: new_sid.clone(),
            text: "trigger start_session".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt triggers start_session");

    // 3) 只读列表完成后进程即关，再执行 delete_native_session (经 session_delete_hard)：
    let _ = owner_ev
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("ephemeral read conn 3");
    let ro_pid_3 = *read_pid_log(&pid_ev).last().expect("ro pid 3");
    let dl3 = Instant::now() + Duration::from_secs(3);
    while may_still_be_running(ro_pid_3) && Instant::now() < dl3 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !may_still_be_running(ro_pid_3),
        "ephemeral list 3 只读子进程完成即退出"
    );
    let _ = owner_ev
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: new_sid,
            cleanup_worktree: false,
        }))
        .await
        .expect("hard delete triggers delete_native_session");

    // 4) 再做一次只读列表后直接执行 HeadlessHost::shutdown() 五步停机，检查全 PID 归零：
    let _ = owner_ev
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str,
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("ephemeral read conn before shutdown");
    let ro_pid_4 = *read_pid_log(&pid_ev).last().expect("ro pid 4");
    let dl4 = Instant::now() + Duration::from_secs(3);
    while may_still_be_running(ro_pid_4) && Instant::now() < dl4 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !may_still_be_running(ro_pid_4),
        "ephemeral list 4 只读子进程完成即退出"
    );

    drop(owner_ev);
    host_ev.shutdown().await;
    assert_all_logged_pids_dead(&pid_ev, "sess_016 five-step shutdown drains read processes").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_external_preview_frame_budget_truncation_and_warmer_reuse_e2e() {
    let tmp = TempTestDir::new("sess-ext-preview-budget");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");

    // 280 条 × 5 KiB ≈ 1.4 MiB（远超 512 KiB 与 256 KiB 控制帧硬上限，且超 256 槽有界通道容量，含多字节 UTF-8）。
    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    envs.insert("AURIGA_MOCK_LOAD_UPDATE_COUNT".to_owned(), "280".to_owned());
    envs.insert("AURIGA_MOCK_LOAD_ITEM_BYTES".to_owned(), "5120".to_owned());

    let host = start_e2e_host_with_options(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs),
        E2eHostOptions {
            policy: SessionResourcePolicy::standard(),
            idle_override: None,
            request_timeout: Duration::from_secs(15),
            bind_local_ipc: false,
        },
    );

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let ws_str = ws.to_string_lossy().into_owned();

    // 1. 预览超大会话：稳定成功返回、truncated == true、单条 <= 4 KiB、完整响应帧严格 < 256 KiB。
    let CommandResponse::ExternalSessionPreview(preview_1) = owner
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
        .await
        .expect("oversized external_session_preview must succeed with truncation")
    else {
        panic!("expected ExternalSessionPreview");
    };
    assert!(preview_1.truncated, "超体积预览必须标记 truncated == true");
    assert!(!preview_1.items.is_empty());
    assert!(preview_1.items.len() < 280);
    for item in &preview_1.items {
        assert!(
            item.text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            "单条预览文本字节数不得超过 4 KiB，实际：{}",
            item.text.len()
        );
    }
    let wire_frame_1 = ServerFrame::CommandResult {
        request_id: "req-oversized-preview-1".to_owned(),
        outcome: CommandOutcome::Ok {
            response: CommandResponse::ExternalSessionPreview(preview_1),
        },
    };
    let encoded_1 = encode_frame_bytes(&wire_frame_1).expect("encode_frame_bytes must succeed");
    assert!(
        encoded_1.len() < MAX_CONTROL_FRAME_BYTES,
        "预览响应帧长度必须严格小于 256 KiB，实际：{}",
        encoded_1.len()
    );
    assert_eq!(
        read_pid_log(&pid_log).len(),
        1,
        "首次预览应只启动 1 个短命只读子进程"
    );
    assert_all_logged_pids_dead(&pid_log, "first oversized preview exits immediately").await;

    // 2. 验证后续顺序 list + 另一会话 preview 各自即用即关并独立完成，无污染无残留进程。
    let CommandResponse::ExternalSessionsList(page) = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("subsequent external_sessions_list runs independently")
    else {
        panic!("expected ExternalSessionsList");
    };
    assert_eq!(page.sessions.len(), 2);

    let CommandResponse::ExternalSessionPreview(preview_2) = owner
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                workspace_path: ws_str,
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
            },
        ))
        .await
        .expect("second oversized preview completes cleanly")
    else {
        panic!("expected ExternalSessionPreview");
    };
    assert!(preview_2.truncated);
    assert!(!preview_2.items.is_empty());
    assert_eq!(
        read_pid_log(&pid_log).len(),
        3,
        "每次顺序只读查询必须独立启动短命进程并立即关闭（总计 3 次）"
    );
    assert_all_logged_pids_dead(&pid_log, "sequential read commands exit immediately").await;

    // 3. 优雅停机回收受管进程后校验双库零写入。
    assert!(
        host.control_store()
            .list_workspaces()
            .expect("ws")
            .is_empty()
    );
    assert!(
        host.control_store()
            .list_sessions(true)
            .expect("sess")
            .is_empty()
    );
    drop(owner);
    host.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "external preview budget truncation shutdown").await;

    {
        let ctrl_ro = Connection::open(data_dir.join("control.db")).expect("ctrl ro");
        let idem_cnt: i64 = ctrl_ro
            .query_row("SELECT COUNT(*) FROM command_idempotency", [], |r| r.get(0))
            .expect("idem cnt");
        assert_eq!(idem_cnt, 0);
        let ts_ro = Connection::open(data_dir.join("transcript.db")).expect("ts ro");
        let ev_cnt: i64 = ts_ro
            .query_row("SELECT COUNT(*) FROM transcript_events", [], |r| r.get(0))
            .expect("ev cnt");
        assert_eq!(ev_cnt, 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_017_external_prompt_auto_register_rollback_and_canonical_dedup_e2e() {
    let tmp = TempTestDir::new("sess017");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws-ext");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");
    let resume_log = tmp.sub("resume.log");

    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    envs.insert(
        "AURIGA_MOCK_RESUME_LOG".to_owned(),
        resume_log.to_string_lossy().into_owned(),
    );

    let host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs.clone()),
        SessionResourcePolicy::standard(),
        None,
        false,
    );
    let mut admin_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admit_local_admin_grant(&host),
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await;
    let mut notif_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admit_remote_notifier_grant(&host, "notif-017"),
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let ws_str = ws.to_string_lossy().into_owned();

    // 1. 权限与无效参数拦截：
    for cli in [&mut admin_client, &mut notif_client] {
        let e = cli
            .send_command(CommandPayload::ExternalSessionPrompt(
                ExternalSessionPromptParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "ext-a".to_owned(),
                    title: None,
                    text: None,
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(e.0, ContractErrorCategory::Unauthorized);
    }

    for (text, blobs) in [
        (Some(String::new()), vec![]),
        (Some("   ".to_owned()), vec![]),
        (None, vec!["blob-orphan".to_owned()]),
    ] {
        let e = owner
            .send_command(CommandPayload::ExternalSessionPrompt(
                ExternalSessionPromptParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "ext-a".to_owned(),
                    title: None,
                    text,
                    attachment_blob_ids: blobs,
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(e.0, ContractErrorCategory::InvalidRequest);
    }
    assert!(
        host.control_store()
            .list_sessions(true)
            .expect("s")
            .is_empty()
    );

    // 2. text: None 仅自动登记并 session/resume：
    let CommandResponse::ExternalSessionPrompt(res_none) = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
                title: Some("Only Resume".to_owned()),
                text: None,
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("resume only")
    else {
        panic!("expected ExternalSessionPrompt");
    };
    assert!(res_none.newly_registered);
    assert_eq!(res_none.run_id, None);
    let resume_txt = fs::read_to_string(&resume_log).expect("resume log");
    assert!(resume_txt.contains("resume:ext-nat-1"));

    // 3. 首次对未登记会话 ext-nat-2 传非法 blob 报错且回滚不留孤儿会话：
    let bad_blob_err = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
                title: None,
                text: Some("fail blob".to_owned()),
                attachment_blob_ids: vec!["non-existent-blob".to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_blob_err.0, ContractErrorCategory::InvalidRequest);
    assert!(
        host.control_store()
            .list_sessions(true)
            .expect("s")
            .iter()
            .all(|s| s.native_session_id.as_deref() != Some("ext-nat-2"))
    );

    // 4. 暂存合法 blob-ext-sess-b-0001 并在首次发提示词自动转正登记，再以非规范写法复用同一 session_id 与幂等重放：
    let owner_grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("owner grant");
    host.stage_ephemeral_blob_for_grant(
        &owner_grant,
        "blob-ext-sess-b-0001".to_owned(),
        "text/plain".to_owned(),
        b"payload-bytes".to_vec(),
        i64::MAX / 2,
    )
    .await
    .expect("stage blob");

    let CommandResponse::ExternalSessionPrompt(res_b1) = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
                title: Some("Ext B".to_owned()),
                text: Some("continue here".to_owned()),
                attachment_blob_ids: vec!["blob-ext-sess-b-0001".to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("ext prompt B1")
    else {
        panic!("expected ExternalSessionPrompt");
    };
    assert!(res_b1.newly_registered);
    assert!(res_b1.run_id.is_some());

    // 不同原始路径书写（加 "/." 尾缀经规范化对齐到同一物理路径）必须复用同一 session_id！
    let alt_ws_str = format!("{ws_str}{}..", std::path::MAIN_SEPARATOR).replace("..", ".");
    let idem_key = "ext-b2-idem";
    let CommandResponse::ExternalSessionPrompt(res_b2) = owner
        .send_command_with_id(
            idem_key,
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: alt_ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
                title: None,
                text: Some("second msg".to_owned()),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        )
        .await
        .expect("ext prompt B2")
    else {
        panic!("expected B2");
    };
    assert!(!res_b2.newly_registered);
    assert_eq!(res_b2.session_id, res_b1.session_id);
    let CommandResponse::ExternalSessionPrompt(res_b2_replay) = owner
        .send_command_with_id(
            idem_key,
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: alt_ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
                title: None,
                text: Some("second msg".to_owned()),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        )
        .await
        .expect("idem replay")
    else {
        panic!("expected replay");
    };
    assert_eq!(res_b2_replay.run_id, res_b2.run_id);

    // 验证 external_sessions_list 回填已登记 session_id：
    let CommandResponse::ExternalSessionsList(listed) = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("listed")
    else {
        panic!("expected list");
    };
    assert_eq!(
        listed.sessions[0].registered_session_id.as_deref(),
        Some(res_none.session_id.as_str())
    );
    assert_eq!(
        listed.sessions[1].registered_session_id.as_deref(),
        Some(res_b1.session_id.as_str())
    );

    // 验证首次自动登记在 ensure_harness_ready 失败时的双库与 Blob 回滚零残留（P1-1）：
    let owner_grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("owner grant 17");
    host.stage_ephemeral_blob_for_grant(
        &owner_grant,
        "blob-ext-rollback-01".to_owned(),
        "text/plain".to_owned(),
        b"temp rollback attachment".to_vec(),
        i64::MAX / 2,
    )
    .await
    .expect("stage rollback blob");

    let mut fail_envs = envs.clone();
    fail_envs.insert(
        "AURIGA_MOCK_FAIL_RESUME_AND_LOAD".to_owned(),
        "1".to_owned(),
    );
    host.harness_adapter().set_command(
        "mock",
        mock_harness_registry(fail_envs)
            .get("mock")
            .expect("mock")
            .clone(),
    );
    let fail_err = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-3".to_owned(),
                title: Some("Should Rollback".to_owned()),
                text: Some("fail-rollback-msg".to_owned()),
                attachment_blob_ids: vec!["blob-ext-rollback-01".to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .unwrap_err();
    assert_eq!(fail_err.0, ContractErrorCategory::CapabilityUnsupported);

    let ws_id = auriga_node::test_support::session_hub::SessionHub::workspace_id_for_canonical(
        &auriga_platform::paths::canonicalize_workspace_path(&ws)
            .expect("canon ws")
            .to_string_lossy(),
    );
    assert!(
        host.control_store()
            .find_session_by_native_id(&ws_id, "mock", "ext-nat-3")
            .expect("find rolled back")
            .is_none()
    );
    {
        let ts_ro = Connection::open(data_dir.join("transcript.db")).expect("ts ro 17");
        let dirty_cnt: i64 = ts_ro
            .query_row("SELECT COUNT(*) FROM active_dirty_sessions", [], |r| {
                r.get(0)
            })
            .expect("dirty cnt");
        let ref_cnt: i64 = ts_ro
            .query_row(
                "SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = 'blob-ext-rollback-01'",
                [],
                |r| r.get(0),
            )
            .expect("ref cnt");
        let eph_flag: i64 = ts_ro
            .query_row(
                "SELECT is_ephemeral FROM blobs WHERE blob_id = 'blob-ext-rollback-01'",
                [],
                |r| r.get(0),
            )
            .expect("ephemeral flag");
        assert_eq!(dirty_cnt, 0, "回滚后不得遗留 active_dirty_sessions");
        assert_eq!(
            ref_cnt, 0,
            "唤醒失败不得产生 session_blob_refs 永久孤儿绑定"
        );
        assert_eq!(
            eph_flag, 1,
            "唤醒失败附件应保持未转正临时态，支持后续显式释放或重传"
        );
    }
    owner
        .blob_lease_release("blob-ext-rollback-01")
        .await
        .expect("未转正临时 Blob 应可显式释放");
    assert!(
        !data_dir
            .join("blobs")
            .join("bl")
            .join("blob-ext-rollback-01")
            .exists(),
        "显式释放后临时 Blob 磁盘文件必须被清理"
    );
    {
        let ts_ro =
            Connection::open(data_dir.join("transcript.db")).expect("ts ro 17 after release");
        let blob_cnt: i64 = ts_ro
            .query_row(
                "SELECT COUNT(*) FROM blobs WHERE blob_id = 'blob-ext-rollback-01'",
                [],
                |r| r.get(0),
            )
            .expect("blob cnt after release");
        assert_eq!(blob_cnt, 0, "释放后 blobs 表记录应彻底归零");
    }

    let count_before_restart = host
        .control_store()
        .list_sessions(true)
        .expect("list before restart")
        .len();
    drop(admin_client);
    drop(notif_client);
    drop(owner);
    host.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "sess_017 before restart").await;

    // 重启 HeadlessHost 后使用相同幂等键重放 ExternalSessionPrompt，必须命中 control.db 持久化幂等表：
    let host_re = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs),
        SessionResourcePolicy::standard(),
        None,
        false,
    );
    let mut owner_re = InProcessProtocolClient::connect_local_owner(&host_re).await;
    let CommandResponse::ExternalSessionPrompt(res_restart_replay) = owner_re
        .send_command_with_id(
            idem_key,
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: alt_ws_str,
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-2".to_owned(),
                title: None,
                text: Some("second msg".to_owned()),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        )
        .await
        .expect("cross-restart idem replay")
    else {
        panic!("expected cross-restart replay");
    };
    assert_eq!(res_restart_replay.run_id, res_b2.run_id);
    assert_eq!(
        host_re
            .control_store()
            .list_sessions(true)
            .expect("list after restart")
            .len(),
        count_before_restart
    );
    drop(owner_re);
    host_re.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "sess_017 end").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sess_018_archive_hard_delete_fifo_drain_vacuum_and_stream_isolation_e2e() {
    let tmp = TempTestDir::new("sess018");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let pid_log = tmp.sub("pids.log");
    let delete_log = tmp.sub("delete.log");

    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    envs.insert(
        "AURIGA_MOCK_DELETE_LOG".to_owned(),
        delete_log.to_string_lossy().into_owned(),
    );

    let host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(envs.clone()),
        SessionResourcePolicy::standard(),
        None,
        false,
    );
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid_a, _) = create_session_and_sub(&mut owner, &ws, "sub-a").await;
    let (sid_b, _) = create_session_and_sub(&mut owner, &ws, "sub-b").await;

    // 1. 写入较大体积突发事件与转正 Blob（使 transcript.db 页数真实增长）以及一条 approval_audit 审计。
    let owner_grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("owner grant");
    host.stage_ephemeral_blob_for_grant(
        &owner_grant,
        "blob-del-sess-a-0001".to_owned(),
        "application/octet-stream".to_owned(),
        vec![0xAB; 4096],
        i64::MAX / 2,
    )
    .await
    .expect("stage blob A");

    // 发送多轮不可压缩伪随机负载，确保 transcript.db 真实分配大量数据页，供后续硬删验证 incremental_vacuum。
    let mut prng: u64 = 0x9E37_79B9_7F4A_7C15;
    for round in 0..4 {
        let mut payload = String::with_capacity(16 * 1024 + 32);
        let _ = write!(payload, "fill-round-{round}:");
        for _ in 0..(16 * 1024 / 16) {
            prng ^= prng << 13;
            prng ^= prng >> 7;
            prng ^= prng << 17;
            let _ = write!(payload, "{prng:016x}");
        }
        let blobs = if round == 0 {
            vec!["blob-del-sess-a-0001".to_owned()]
        } else {
            vec![]
        };
        let _ = owner
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid_a.clone(),
                text: payload,
                attachment_blob_ids: blobs,
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("fill prompt A");
        let _ = wait_turn_done_with_seq(&mut owner, "sub-a").await;
    }

    // 触发真实权限审批并裁决写入 approval_audit 最小审计：
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "[PERM_ASK] run write".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("perm prompt A");
    let appr_id = loop {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_secs(5)).await
            && subscription_id == "sub-a"
            && let Some(card) = frame.delta.approval_card
        {
            break card.approval_id;
        }
    };
    let _ = owner
        .send_command(CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: sid_a.clone(),
            approval_id: appr_id,
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }))
        .await
        .expect("decide A");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-a").await;

    // 写入子 Agent 委派记录到 session_subagents 侧表，裁决其权限请求，并精准记录会话 A 的 OS PID：
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "[SUBAGENT_TREE] spawn child".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("subagent tree A");
    let sub_appr_id = loop {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_secs(5)).await
            && subscription_id == "sub-a"
            && let Some(card) = frame.delta.approval_card
        {
            break card.approval_id;
        }
    };
    let _ = owner
        .send_command(CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: sid_a.clone(),
            approval_id: sub_appr_id,
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }))
        .await
        .expect("decide subagent A");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-a").await;
    let pids_after_a = read_pid_log(&pid_log);
    assert_eq!(pids_after_a.len(), 1);
    let pid_a = pids_after_a[0];

    // 同样给对照会话 B 写入一条记录，确认不受硬删波及，并记录会话 B 的 OS PID：
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b.clone(),
            text: "keep session B".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt B");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-b").await;
    let pids_after_b = read_pid_log(&pid_log);
    assert_eq!(pids_after_b.len(), 2);
    let pid_b = pids_after_b[1];

    // 对齐落盘后记录 page_count_before：
    host.transcript_store()
        .expect("ts")
        .flush_pending_keep_dirty(&sid_a)
        .expect("flush A");
    let ts_path = data_dir.join("transcript.db");
    let page_count_before: i64 = {
        let rw = Connection::open(&ts_path).expect("open ts rw");
        let _ = rw.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        rw.query_row("PRAGMA page_count;", [], |r| r.get(0))
            .expect("page_count_before")
    };
    assert!(
        page_count_before > 25,
        "填充大载荷后页数 ({page_count_before}) 应高于空库"
    );

    // 2. 切换归档状态（零新进程，SessionList 精确筛选）：
    let CommandResponse::SessionArchive(arch) = owner
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: sid_a.clone(),
            archived: true,
            cleanup_worktree: false,
        }))
        .await
        .expect("archive A")
    else {
        panic!("expected SessionArchive");
    };
    assert!(arch.archived);
    let CommandResponse::SessionList(list_no_arch) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list false")
    else {
        panic!("expected list false");
    };
    assert_eq!(list_no_arch.sessions.len(), 1);
    assert_eq!(list_no_arch.sessions[0].session_id, sid_b);

    let CommandResponse::SessionList(list_all) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("list true")
    else {
        panic!("expected list true");
    };
    assert_eq!(list_all.sessions.len(), 2);
    assert!(
        list_all
            .sessions
            .iter()
            .any(|s| s.session_id == sid_a && s.archived)
    );

    // 3. 在【活跃运行 + 未决审批 + 排队输入】并发竞态下执行 SessionDeleteHard(A)，核查关闭订阅、PID 精准回收与 FIFO 排空！
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "[PERM_ASK] race pending approval".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("race perm prompt A");
    loop {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_secs(5)).await
            && subscription_id == "sub-a"
            && frame.delta.approval_card.is_some()
        {
            break;
        }
    }
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "queued-before-delete".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("queued prompt A");

    let del_key = "del-a-e2e";
    let CommandResponse::SessionDeleteHard(del_res) = owner
        .send_command_with_id(
            del_key,
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid_a.clone(),
                cleanup_worktree: false,
            }),
        )
        .await
        .expect("delete A")
    else {
        panic!("expected SessionDeleteHard");
    };
    assert!(del_res.deleted);
    assert!(del_res.native_delete_attempted);
    assert!(del_res.native_delete_succeeded);
    assert!(
        fs::read_to_string(&delete_log)
            .unwrap_or_default()
            .contains("delete:")
    );

    // 删 A 后立即校验 A 的受管 ACP 进程退出且 B 进程仍存活：
    let pid_deadline = Instant::now() + Duration::from_secs(3);
    while may_still_be_running(pid_a) && Instant::now() < pid_deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        !may_still_be_running(pid_a),
        "会话 A 的 ACP 进程必须在硬删除后退出"
    );
    assert!(
        confirmed_running(pid_b),
        "对照会话 B 的 ACP 进程必须保持存活"
    );

    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b.clone(),
            text: "after-delete-B".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt B after delete");

    let mut saw_a_deleted = false;
    let mut saw_b_turn_done = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while (!saw_a_deleted || !saw_b_turn_done) && Instant::now() < deadline {
        if let Some(frame) = owner.next_frame(Duration::from_millis(200)).await {
            match frame {
                ServerFrame::SubscriptionClosed {
                    subscription_id,
                    reason: SubscriptionCloseReason::SessionDeleted,
                } if subscription_id == "sub-a" => {
                    saw_a_deleted = true;
                }
                ServerFrame::SubscriptionClosed {
                    subscription_id, ..
                } if subscription_id == "sub-b" => {
                    panic!("会话 B 订阅在删除会话 A 时绝不得断开");
                }
                ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } if subscription_id == "sub-b" && frame.delta.item_key.ends_with(":turn_end") => {
                    saw_b_turn_done = true;
                }
                _ => {}
            }
        }
    }
    assert!(saw_a_deleted);
    assert!(saw_b_turn_done);

    // 验证重复非幂等硬删被拒绝、幂等重放成功：
    let second_del_err = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_a.clone(),
            cleanup_worktree: false,
        }))
        .await
        .unwrap_err();
    assert_eq!(second_del_err.0, ContractErrorCategory::InvalidRequest);
    let CommandResponse::SessionDeleteHard(replay_res) = owner
        .send_command_with_id(
            del_key,
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid_a.clone(),
                cleanup_worktree: false,
            }),
        )
        .await
        .expect("idem replay del A")
    else {
        panic!("expected replay del");
    };
    assert!(replay_res.deleted);

    // 验证 control.db 删 A 保留 approval_audit、transcript.db 彻底清空 A（含子 Agent 侧表）并实际回收磁盘页面：
    assert!(
        host.control_store()
            .get_session(&sid_a)
            .expect("gs")
            .is_none()
    );
    let audits = host.control_store().list_approval_audits(&sid_a).unwrap();
    {
        use auriga_node::test_support::control_port::{
            ApprovalAuditDecision, ApprovalSourceChannel,
        };
        assert_eq!(audits.len(), 2);
        assert_eq!(
            audits
                .iter()
                .filter(|a| a.subagent_session_id.is_some())
                .count(),
            1
        );
        assert!(audits.iter().all(|a| a.session_id == sid_a
            && a.source_actor == "local:owner"
            && a.source_channel == ApprovalSourceChannel::InProcess
            && a.decision == ApprovalAuditDecision::Selected
            && a.selected_option_id.as_deref() == Some("allow_once")
            && a.decided_at_ms > 0));
    }
    assert!(
        !data_dir
            .join("blobs")
            .join("bl")
            .join("blob-del-sess-a-0001")
            .exists()
    );

    let ts = host.transcript_store().expect("ts");
    let snap_a = ts.recovery_snapshot(&sid_a).expect("snap a");
    assert!(!snap_a.is_dirty);
    assert!(snap_a.watermark.is_none());

    let (freelist_after, page_count_after, a_rows, b_rows): (i64, i64, i64, i64) = {
        let rw = Connection::open(&ts_path).expect("open ts rw");
        let _ = rw.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let free: i64 = rw
            .query_row("PRAGMA freelist_count;", [], |r| r.get(0))
            .expect("free");
        let pages: i64 = rw
            .query_row("PRAGMA page_count;", [], |r| r.get(0))
            .expect("pages");
        let ac: i64 = rw
            .query_row(
                "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = ?1",
                rusqlite::params![sid_a],
                |r| r.get(0),
            )
            .expect("a rows");
        for side_tbl in [
            "session_subagents",
            "transcript_sessions",
            "active_dirty_sessions",
        ] {
            let cnt: i64 = rw
                .query_row(
                    &format!("SELECT COUNT(*) FROM {side_tbl} WHERE root_session_id = ?1"),
                    rusqlite::params![sid_a],
                    |r| r.get(0),
                )
                .expect("side tbl zero");
            assert_eq!(cnt, 0, "硬删除后 {side_tbl} 对会话 A 必须归零");
        }
        let bc: i64 = rw
            .query_row(
                "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = ?1",
                rusqlite::params![sid_b],
                |r| r.get(0),
            )
            .expect("b rows");
        (free, pages, ac, bc)
    };
    assert_eq!(a_rows, 0);
    assert!(b_rows > 0);
    assert_eq!(freelist_after, 0, "incremental_vacuum 后空闲页应归零");
    assert!(
        page_count_after < page_count_before,
        "page_count ({page_count_after}) 必须严格小于删前 ({page_count_before})"
    );

    // 4. 再测试原生 session/delete 返回 -32601 时不阻断本地硬删并准确回传 nativeDeleteAttempted=true, nativeDeleteSucceeded=false：
    let mut unsup_del_envs = BTreeMap::new();
    unsup_del_envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    unsup_del_envs.insert("AURIGA_MOCK_UNSUPPORTED_DELETE".to_owned(), "1".to_owned());
    host.harness_adapter().set_command(
        "mock",
        mock_harness_registry(unsup_del_envs)
            .get("mock")
            .expect("mock")
            .clone(),
    );
    let (sid_c, _) = create_session_and_sub(&mut owner, &ws, "sub-c").await;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_c.clone(),
            text: "bind-native-c".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt c");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-c").await;
    let CommandResponse::SessionDeleteHard(del_c) = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_c.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete c unsupported native")
    else {
        panic!("expected SessionDeleteHard C");
    };
    assert!(del_c.deleted);
    assert!(del_c.native_delete_attempted);
    assert!(!del_c.native_delete_succeeded);
    assert!(
        host.control_store()
            .get_session(&sid_c)
            .expect("gs c")
            .is_none()
    );

    drop(owner);
    host.shutdown().await;
    let reopened =
        SqliteControlStore::open(data_dir.join("control.db"), ControlStoreConfig::default())
            .unwrap();
    assert!(reopened.get_session(&sid_a).unwrap().is_none());
    assert!(
        reopened.list_approval_audits(&sid_a).unwrap().eq(&audits),
        "unexpected stored state"
    );
    reopened.shutdown().unwrap();
    assert_all_logged_pids_dead(&pid_log, "sess_018 end").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_010_auri_backup_create_verify_online_offline_and_tamper_e2e() {
    let tmp = TempTestDir::new("daem010");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let auri = auri_bin_path();

    let host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(BTreeMap::new()),
        SessionResourcePolicy::standard(),
        None,
        true,
    );

    // 1. 写数据与配对记录：
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, _) = create_session_and_sub(&mut owner, &ws, "sub-bak").await;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid,
            text: "[BURST:15] transcript must be excluded".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-bak").await;
    host.control_store()
        .upsert_paired_device_record(PairedDeviceRecord {
            device_id: "paired-1".to_owned(),
            role: "client".to_owned(),
            public_key_b64: "cGs=".to_owned(),
            auth_generation: 1,
            revoked: false,
            push_target_id: None,
            record_signature: Some("sig".to_owned()),
            updated_at_ms: 1000,
        })
        .expect("upsert paired device");

    // 2. 鉴权矩阵：RemoteClient 与 RemoteNotifier 必须 Unauthorized；LocalAdmin 与 LocalOwner 均允许。
    let mut rem_cli = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admit_remote_client_grant(&host, "rem-10"),
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let mut rem_notif = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admit_remote_notifier_grant(&host, "notif-10"),
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;
    let ipc_bak_path = tmp.sub("ipc_online.aurigabk");
    for rcli in [&mut rem_cli, &mut rem_notif] {
        let e = rcli
            .send_command(CommandPayload::HostBackupCreate(HostBackupCreateParams {
                output_path: ipc_bak_path.to_string_lossy().into_owned(),
            }))
            .await
            .unwrap_err();
        assert_eq!(e.0, ContractErrorCategory::Unauthorized);
    }

    // 自覆写保护（IPC 与 CLI）：
    let self_err = owner
        .send_command(CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: data_dir.join("control.db").to_string_lossy().into_owned(),
        }))
        .await
        .unwrap_err();
    assert_eq!(self_err.0, ContractErrorCategory::InvalidRequest);

    let out_self_cli = Command::new(&auri)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--output",
            data_dir.join("control.db").to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run self overwrite cli");
    assert!(!out_self_cli.status.success());

    // 3. 在线热备（真实 CLI 通过 LocalAdmin RPC）与白盒校验：
    let online_bak = tmp.sub("cli_online.aurigabk");
    let out_online = Command::new(&auri)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
            "--output",
            online_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("online backup create");
    assert!(
        out_online.status.success(),
        "在线 backup create 失败: {}",
        String::from_utf8_lossy(&out_online.stderr)
    );

    let out_verify_on = Command::new(&auri)
        .args([
            "backup",
            "verify",
            "--input",
            online_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("verify online");
    assert!(out_verify_on.status.success());

    // 白盒解析魔数、Manifest JSON 及确认排除 transcript.db（不含 transcript_events 表及正文）：
    let raw_bytes = fs::read(&online_bak).expect("read online bak");
    assert_eq!(&raw_bytes[..10], BACKUP_MAGIC);
    let m_len =
        u32::from_be_bytes([raw_bytes[10], raw_bytes[11], raw_bytes[12], raw_bytes[13]]) as usize;
    let manifest: BackupManifest =
        serde_json::from_slice(&raw_bytes[14..14 + m_len]).expect("manifest json");
    assert!(manifest.excludes_transcript_db);
    assert_eq!(
        manifest.control_schema_version,
        CURRENT_CONTROL_SCHEMA_VERSION
    );
    assert!(!manifest.product_version.is_empty());
    assert_eq!(
        manifest.control_db_bytes,
        u64::try_from(raw_bytes.len() - 14 - m_len).expect("len")
    );
    assert!(!manifest.node_id.is_empty());
    assert!(!manifest.identity_fingerprint.is_empty());
    let payload_slice = &raw_bytes[14 + m_len..];
    assert!(
        !String::from_utf8_lossy(payload_slice).contains("transcript must be excluded"),
        "备份载荷字节绝不能泄露 transcript.db 内容"
    );
    let unpack_check = tmp.sub("unpacked_check.sqlite");
    fs::write(&unpack_check, payload_slice).expect("write unpack check");
    {
        let u_conn = Connection::open(&unpack_check).expect("open unpacked sqlite");
        let ts_tbl_cnt: i64 = u_conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'transcript_events'",
                [],
                |r| r.get(0),
            )
            .expect("check no transcript_events");
        assert_eq!(ts_tbl_cnt, 0);
    }

    // 与 data_dir/blobs 同前缀的非 blobs 目录文件（例如 <data_dir>/blobs-backup.aurigabk）不得被误拒：
    let sibling_prefix_bak = data_dir.join("blobs-backup.aurigabk");
    let res_sibling = owner
        .send_command(CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: sibling_prefix_bak.to_string_lossy().into_owned(),
        }))
        .await;
    assert!(res_sibling.is_ok(), "同级前缀合法备份文件名不得被误拒");
    assert!(sibling_prefix_bak.exists());

    // 控制面入口强制拦截相对路径、~ 开头未展开路径与控制字符：
    let bad_abs_nul = format!("{}\0bad.aurigabk", tmp.sub("ctrl").display());
    let bad_abs_nl = format!("{}\nbad.aurigabk", tmp.sub("ctrl").display());
    for invalid_rpc_path in [
        "./rel.auribak".to_owned(),
        "out.bak".to_owned(),
        "~/a.auribak".to_owned(),
        "~\\a.auribak".to_owned(),
        "C:foo.auribak".to_owned(),
        bad_abs_nul,
        bad_abs_nl,
    ] {
        let rpc_err = owner
            .send_command(CommandPayload::HostBackupCreate(HostBackupCreateParams {
                output_path: invalid_rpc_path.clone(),
            }))
            .await
            .unwrap_err();
        assert_eq!(
            rpc_err.0,
            ContractErrorCategory::InvalidRequest,
            "控制面必须拦截非法路径: {invalid_rpc_path:?}"
        );
    }

    // CLI 在线调用相对路径时按 CLI 当前工作目录归一化为物理绝对路径；~ 开头路径仍被拒绝且不建字面 `~` 目录：
    let cli_cwd = tmp.sub("cli_cwd");
    fs::create_dir_all(&cli_cwd).expect("cli cwd");
    let out_online_rel = Command::new(&auri)
        .current_dir(&cli_cwd)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
            "--output",
            "./rel_online.aurigabk",
        ])
        .output()
        .expect("online relative backup create");
    assert!(
        out_online_rel.status.success(),
        "在线 CLI 相对路径备份应兼容成功: {}",
        String::from_utf8_lossy(&out_online_rel.stderr)
    );
    let online_rel_bak = cli_cwd.join("rel_online.aurigabk");
    assert!(online_rel_bak.is_file());
    let verified_online_rel = auriga_node::test_support::backup::verify_backup(&online_rel_bak)
        .expect("verify online rel backup");
    assert!(verified_online_rel.manifest.excludes_transcript_db);

    let out_online_tilde = Command::new(&auri)
        .current_dir(&cli_cwd)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
            "--output",
            "~/tilde_online.aurigabk",
        ])
        .output()
        .expect("online tilde backup create");
    assert!(
        !out_online_tilde.status.success(),
        "在线 CLI 传入 ~/... 必须被拒绝"
    );
    assert!(
        !cli_cwd.join("~").exists(),
        "绝不可在当前目录创建字面 `~` 目录"
    );

    // 优雅停机后验证离线备份（含空目录拒绝隐式建库）：
    drop(rem_cli);
    drop(rem_notif);
    drop(owner);
    host.shutdown().await;

    let offline_bak = tmp.sub("cli_offline.aurigabk");
    let out_offline = Command::new(&auri)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--output",
            offline_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("offline backup create");
    assert!(out_offline.status.success());
    let out_verify_off = Command::new(&auri)
        .args([
            "backup",
            "verify",
            "--input",
            offline_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("verify offline");
    assert!(out_verify_off.status.success());

    // 离线模式下 CLI 相对路径同样基于 CLI 当前工作目录正常导出并验包通过：
    let out_offline_rel = Command::new(&auri)
        .current_dir(&cli_cwd)
        .args([
            "backup",
            "create",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--output",
            "./rel_offline.aurigabk",
        ])
        .output()
        .expect("offline relative backup create");
    assert!(
        out_offline_rel.status.success(),
        "离线 CLI 相对路径备份应兼容成功: {}",
        String::from_utf8_lossy(&out_offline_rel.stderr)
    );
    let offline_rel_bak = cli_cwd.join("rel_offline.aurigabk");
    assert!(offline_rel_bak.is_file());
    let verified_offline_rel = auriga_node::test_support::backup::verify_backup(&offline_rel_bak)
        .expect("verify offline rel backup");
    assert!(verified_offline_rel.manifest.excludes_transcript_db);

    let empty_dir = tmp.sub("empty-data");
    fs::create_dir_all(&empty_dir).expect("empty dir");
    let empty_bak = tmp.sub("should-not-exist.aurigabk");
    let out_empty = Command::new(&auri)
        .args([
            "backup",
            "create",
            "--data-dir",
            empty_dir.to_string_lossy().as_ref(),
            "--output",
            empty_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("empty dir backup");
    assert!(!out_empty.status.success());
    assert!(!empty_dir.join("control.db").exists(), "空目录严禁隐式建库");

    // 4. 构造全部 5 类非法/篡改包并验证 `auri backup verify` 精确报错拦截：
    // ① 篡改载荷 1 字节
    let tamper_payload = tmp.sub("tamper_payload.aurigabk");
    let mut b1 = raw_bytes.clone();
    let last_idx = b1.len() - 1;
    b1[last_idx] ^= 0xFF;
    fs::write(&tamper_payload, &b1).expect("write b1");

    // ② 修改魔数头
    let tamper_magic = tmp.sub("tamper_magic.aurigabk");
    let mut b2 = raw_bytes.clone();
    b2[0] = b'X';
    fs::write(&tamper_magic, &b2).expect("write b2");

    // ③ 篡改 Manifest 长度头为 65537 防 OOM
    let oom_manifest = tmp.sub("tamper_oom.aurigabk");
    let mut b3 = raw_bytes.clone();
    b3[10..14].copy_from_slice(&(65_537_u32).to_be_bytes());
    fs::write(&oom_manifest, &b3).expect("write b3");

    // ④ Manifest 置 excludes_transcript_db = false（重打包）
    let mut m4 = manifest.clone();
    m4.excludes_transcript_db = false;
    let m4_bytes = serde_json::to_vec(&m4).expect("m4");
    let mut b4 = Vec::new();
    b4.extend_from_slice(BACKUP_MAGIC);
    b4.extend_from_slice(&(u32::try_from(m4_bytes.len()).expect("len")).to_be_bytes());
    b4.extend_from_slice(&m4_bytes);
    b4.extend_from_slice(&raw_bytes[14 + m_len..]);
    let bad_flag_bak = tmp.sub("tamper_excl.aurigabk");
    fs::write(&bad_flag_bak, &b4).expect("write b4");

    // ⑤ 将 Payload user_version 设为 99 且同步重算合法 Manifest 长度与 control_db_sha256，穿过摘要校验命中版本不兼容！
    let v99_sqlite = tmp.sub("v99.sqlite");
    fs::write(&v99_sqlite, &raw_bytes[14 + m_len..]).expect("write v99 sqlite");
    {
        let conn = Connection::open(&v99_sqlite).expect("open v99 sqlite");
        conn.execute_batch("PRAGMA user_version = 99;")
            .expect("set v99");
    }
    let v99_bytes = fs::read(&v99_sqlite).expect("read v99 sqlite");
    let mut m5 = manifest;
    m5.control_schema_version = 99;
    m5.control_db_bytes = u64::try_from(v99_bytes.len()).expect("v99 len");
    m5.control_db_sha256 = sha256_file_hex(&v99_sqlite);
    let m5_bytes = serde_json::to_vec(&m5).expect("m5");
    let mut b5 = Vec::new();
    b5.extend_from_slice(BACKUP_MAGIC);
    b5.extend_from_slice(&(u32::try_from(m5_bytes.len()).expect("len")).to_be_bytes());
    b5.extend_from_slice(&m5_bytes);
    b5.extend_from_slice(&v99_bytes);
    let v99_bak = tmp.sub("tamper_v99.aurigabk");
    fs::write(&v99_bak, &b5).expect("write b5");

    for (idx, bad_path) in [
        tamper_payload,
        tamper_magic,
        oom_manifest,
        bad_flag_bak,
        v99_bak,
    ]
    .iter()
    .enumerate()
    {
        let out = Command::new(&auri)
            .args([
                "backup",
                "verify",
                "--input",
                bad_path.to_string_lossy().as_ref(),
            ])
            .output()
            .expect("verify bad");
        assert!(
            !out.status.success(),
            "第 {} 类非法备份封包必须校验失败",
            idx + 1
        );
        if idx == 4 {
            let err_txt = String::from_utf8_lossy(&out.stderr);
            assert!(
                err_txt.contains("不兼容") || err_txt.contains("99"),
                "第 5 类跨版本封包报错必须明确提示版本不兼容: {err_txt}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_011_auri_backup_restore_tty_lock_same_cross_v3_and_redaction_e2e() {
    const BLOB_MARKER: &[u8] = b"nsa005-synthetic-display-only-body";
    let tmp = TempTestDir::new("daem011");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let auri = auri_bin_path();

    // 1. 准备包含会话、paired_devices 与外部 transcript.db 的基准宿主并生成 bak_v4：
    let host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(BTreeMap::new()),
        SessionResourcePolicy::standard(),
        None,
        true,
    );
    let orig_node_id = host
        .control_store()
        .get_or_init_node_identity("ignored", "ignored", 1)
        .expect("id")
        .node_id;
    host.control_store()
        .upsert_paired_device_record(PairedDeviceRecord {
            device_id: "paired-keep-11".to_owned(),
            role: "client".to_owned(),
            public_key_b64: "cGs=".to_owned(),
            auth_generation: 3,
            revoked: false,
            push_target_id: None,
            record_signature: Some("sig-11".to_owned()),
            updated_at_ms: 2000,
        })
        .expect("upsert");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let receipt_id = create_with_receipt(&mut owner, &ws, "mock").await;
    let (saved_sid, _) = create_session_and_sub(&mut owner, &ws, "sub-11").await;
    let store = host.transcript_store().expect("transcript");
    store
        .put_blob(
            "nsa005-1234567890",
            Some(&saved_sid),
            "application/octet-stream",
            BLOB_MARKER,
            None,
        )
        .expect("display blob");
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: saved_sid.clone(),
            text: "persist me".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");
    let _ = wait_turn_done_with_seq(&mut owner, "sub-11").await;
    drop(owner);
    host.shutdown().await;

    let bak_v4 = tmp.sub("bak_v4.aurigabk");
    create_offline_backup(&data_dir, &bak_v4).expect("create offline bak_v4");
    assert!(
        !fs::read(&bak_v4)
            .expect("backup")
            .windows(BLOB_MARKER.len())
            .any(|part| part == BLOB_MARKER)
    );
    assert!(verify_backup(&bak_v4).is_ok());

    // 同样构造一份真实旧版 v3 备份包 bak_v3（无 node_identity / paired_devices）：
    let v3_dir = tmp.sub("v3-src");
    fs::create_dir_all(&v3_dir).expect("v3 dir");
    let v3_sqlite = v3_dir.join("control.db");
    {
        let conn = Connection::open(&v3_sqlite).expect("v3 db");
        conn.execute_batch(
            "CREATE TABLE workspaces (workspace_id TEXT PRIMARY KEY, canonical_path TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, created_at_ms INTEGER NOT NULL);
             CREATE TABLE sessions (session_id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT, harness_id TEXT NOT NULL, native_session_id TEXT, title TEXT, archived INTEGER NOT NULL DEFAULT 0, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL);
             CREATE TABLE command_idempotency (client_id TEXT NOT NULL, request_id TEXT NOT NULL, fingerprint TEXT NOT NULL, outcome_json TEXT NOT NULL, created_at_ms INTEGER NOT NULL, PRIMARY KEY (client_id, request_id));
             CREATE TABLE approval_audit (audit_id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, subagent_session_id TEXT, approval_id TEXT NOT NULL, decision TEXT NOT NULL, selected_option_id TEXT, source_channel TEXT NOT NULL, source_actor TEXT NOT NULL, decided_at_ms INTEGER NOT NULL, UNIQUE (session_id, approval_id));
             INSERT INTO workspaces VALUES ('ws-v3', 'D:/v3', 'V3', 100);
             INSERT INTO sessions VALUES ('sess-v3-legacy', 'ws-v3', 'mock', NULL, 'V3 Saved', 0, 100, 100);
             PRAGMA user_version = 3;",
        )
        .expect("init v3");
    }
    let bak_v3 = tmp.sub("bak_v3.aurigabk");
    {
        let v3_bytes = fs::read(&v3_sqlite).expect("read v3");
        let v3_sha = sha256_file_hex(&v3_sqlite);
        let m = BackupManifest {
            format_version: 1,
            product_version: env!("CARGO_PKG_VERSION").to_owned(),
            created_at_ms: 1000,
            node_id: "node-v3-legacy".to_owned(),
            identity_fingerprint: String::new(),
            control_schema_version: 3,
            control_db_sha256: v3_sha,
            control_db_bytes: u64::try_from(v3_bytes.len()).expect("v3 len"),
            excludes_transcript_db: true,
        };
        let mb = serde_json::to_vec(&m).expect("mb");
        let mut raw = Vec::new();
        raw.extend_from_slice(BACKUP_MAGIC);
        raw.extend_from_slice(&(u32::try_from(mb.len()).expect("len")).to_be_bytes());
        raw.extend_from_slice(&mb);
        raw.extend_from_slice(&v3_bytes);
        fs::write(&bak_v3, &raw).expect("write bak_v3");
    }

    // 2. 真实 CLI 防绕过参数与非交互管道（含空 Stdio::null 与喂入 RESTORE）拒绝验证（校验字节级零改写）：
    let ctrl_sha_before = sha256_file_hex(&data_dir.join("control.db"));
    let allow_fallback =
        auriga_node::test_support::keyvault_adapter::resolve_allow_linux_keyfile_fallback(
            &data_dir, false,
        );
    let kv_policy = auriga_node::test_support::keyvault_adapter::build_keyvault_policy(
        &data_dir,
        false,
        allow_fallback,
        None,
    );
    let node_key_fp_before = auriga_platform::keyvault::load_node_key_if_exists(&kv_policy)
        .expect("load node key")
        .expect("node key must exist")
        .metadata()
        .fingerprint_sha256
        .clone();
    let unchanged = || {
        assert!(
            sha256_file_hex(&data_dir.join("control.db")).eq(&ctrl_sha_before),
            "control bytes changed"
        );
        let current = auriga_platform::keyvault::load_node_key_if_exists(&kv_policy)
            .unwrap()
            .unwrap();
        assert!(
            current
                .metadata()
                .fingerprint_sha256
                .eq(&node_key_fp_before),
            "test key changed"
        );
    };
    for bad_flag in ["--yes", "--force"] {
        let out = Command::new(&auri)
            .args([
                "backup",
                "restore",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--input",
                bak_v4.to_string_lossy().as_ref(),
                bad_flag,
            ])
            .output()
            .expect("flag test");
        assert_eq!(out.status.code(), Some(2));
        unchanged();
    }

    let null_out = Command::new(&auri)
        .args([
            "backup",
            "restore",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--input",
            bak_v4.to_string_lossy().as_ref(),
        ])
        .stdin(Stdio::null())
        .output()
        .expect("null stdin");
    assert!(!null_out.status.success(), "空 stdin 非 TTY 必须拒绝恢复");
    unchanged();

    let mut piped = Command::new(&auri)
        .args([
            "backup",
            "restore",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--input",
            bak_v4.to_string_lossy().as_ref(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn non-tty");
    if let Some(mut stdin) = piped.stdin.take() {
        use std::io::Write as _;
        let _ = stdin.write_all(b"RESTORE\n");
    }
    let piped_out = piped.wait_with_output().expect("wait non-tty");
    assert!(
        !piped_out.status.success(),
        "非 TTY 即使喂入 RESTORE 也绝不可恢复"
    );
    unchanged();

    // 3. 运行期宿主占用锁冲突拒绝 + 错误确认口令拒绝：
    let running_host = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(BTreeMap::new()),
        SessionResourcePolicy::standard(),
        None,
        false,
    );
    let mut r_in = Cursor::new(b"RESTORE\n");
    let mut r_out = Vec::new();
    let lock_err =
        restore_backup_with_terminal(&data_dir, &bak_v4, true, &mut r_in, &mut r_out).unwrap_err();
    assert!(lock_err.contains("锁定") || lock_err.contains("锁"));
    running_host.shutdown().await;

    for wrong in [b"yes\n".as_slice(), b"\n".as_slice()] {
        let mut w_in = Cursor::new(wrong);
        let mut w_out = Vec::new();
        assert!(
            restore_backup_with_terminal(&data_dir, &bak_v4, true, &mut w_in, &mut w_out).is_err()
        );
        let prompt_txt = String::from_utf8_lossy(&w_out);
        assert!(
            prompt_txt.contains(&orig_node_id),
            "确认提示必须先解包回显来源 nodeId: {prompt_txt}"
        );
    }

    // 4. 离线删除原库 saved_sid 并写入模拟陈旧 WAL/SHM 后执行同机恢复：
    {
        let st =
            SqliteControlStore::open(data_dir.join("control.db"), ControlStoreConfig::default())
                .expect("open");
        assert_eq!(st.delete_session_hard(&saved_sid), Ok(true));
        st.shutdown().expect("shut");
    }
    let stale_wal = data_dir.join("control.db-wal");
    let stale_shm = data_dir.join("control.db-shm");
    fs::write(&stale_wal, b"STALE-WAL-GARBAGE").expect("write stale wal");
    fs::write(&stale_shm, b"STALE-SHM-GARBAGE").expect("write stale shm");

    let mut same_in = Cursor::new(b"RESTORE\n");
    let mut same_out = Vec::new();
    let same_res =
        restore_backup_with_terminal(&data_dir, &bak_v4, true, &mut same_in, &mut same_out)
            .expect("same machine restore");
    let same_prompt = String::from_utf8_lossy(&same_out);
    assert!(same_prompt.contains(&orig_node_id));
    assert!(same_prompt.contains("同机恢复"));
    assert_eq!(same_res.mode, RestoreIdentityMode::SameMachinePreserved);
    assert_eq!(same_res.node_id, orig_node_id);
    assert_eq!(same_res.paired_devices_count, 1);
    assert!(same_res.pre_restore_backup_path.is_some());
    assert!(!stale_wal.exists(), "恢复后陈旧 control.db-wal 必须已清除");
    assert!(!stale_shm.exists(), "恢复后陈旧 control.db-shm 必须已清除");
    assert!(
        data_dir.join("transcript.db").exists(),
        "既有 transcript.db 必须完好保留"
    );

    let host_after_same = start_e2e_host(
        &data_dir,
        &log_dir,
        mock_harness_registry(BTreeMap::new()),
        SessionResourcePolicy::standard(),
        None,
        false,
    );
    assert!(
        host_after_same
            .control_store()
            .get_session(&saved_sid)
            .expect("gs")
            .is_some()
    );
    let mut same = InProcessProtocolClient::connect_local_owner(&host_after_same).await;
    assert_eq!(
        create_with_receipt(&mut same, &ws, "mock").await,
        receipt_id
    );
    drop(same);
    host_after_same.shutdown().await;

    // 5. 跨机/丢锚点恢复：分别对 bak_v4 与 bak_v3 执行跨机恢复并检查重启后 WelcomeFrame.nodeId 与 HostStatus.nodeId 对齐新权威 node_id！
    for (tag, bak_file, expected_sid) in [
        ("cross-v4", &bak_v4, saved_sid.as_str()),
        ("cross-v3", &bak_v3, "sess-v3-legacy"),
    ] {
        let cross_data = tmp.sub(&format!("{tag}-data"));
        let cross_log = tmp.sub(&format!("{tag}-logs"));
        fs::create_dir_all(&cross_data).expect("cross data");
        let mut c_in = Cursor::new(b"RESTORE\n");
        let mut c_out = Vec::new();
        let res = restore_backup_with_terminal(&cross_data, bak_file, true, &mut c_in, &mut c_out)
            .unwrap_or_else(|e| panic!("{tag} restore failed: {e}"));
        let c_prompt = String::from_utf8_lossy(&c_out);
        assert!(c_prompt.contains("跨机"));
        assert_eq!(res.mode, RestoreIdentityMode::CrossMachineRotated);
        assert_ne!(res.node_id, orig_node_id);
        assert_eq!(
            res.paired_devices_count, 0,
            "{tag} 必须将原 paired_devices 真实清空至 0 行"
        );

        // NSA-005 在启动新宿主创建空展示库前，核对恢复目录。
        assert!(!cross_data.join("transcript.db").exists());
        let blobs = cross_data.join("blobs");
        assert!(!blobs.exists() || fs::read_dir(blobs).expect("blobs").next().is_none());
        let re_host = start_e2e_host(
            &cross_data,
            &cross_log,
            mock_harness_registry(BTreeMap::new()),
            SessionResourcePolicy::standard(),
            None,
            true,
        );
        let welcome_client = InProcessProtocolClient::connect_local_owner(&re_host).await;
        assert_eq!(welcome_client.welcome_node_id, res.node_id);
        drop(welcome_client);
        let endpoint = LocalOwnerEndpoint::for_data_dir(&cross_data).expect("ep");
        // 用本地管理 RPC 查 HostStatus.nodeId 与恢复后的新 node_id 一致！
        let CommandResponse::HostStatus(snap) = execute_local_admin_rpc(
            &endpoint,
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("rpc status") else {
            panic!("expected HostStatus");
        };
        assert_eq!(snap.node_id, res.node_id);
        assert_eq!(
            re_host
                .control_store()
                .readiness()
                .expect("ready")
                .schema_version,
            CURRENT_CONTROL_SCHEMA_VERSION
        );
        assert!(
            re_host
                .control_store()
                .get_session(expected_sid)
                .expect("gs")
                .is_some()
        );
        assert!(
            re_host
                .control_store()
                .list_paired_device_records()
                .expect("pd")
                .is_empty()
        );
        if tag == "cross-v4" {
            let mut cross = InProcessProtocolClient::connect_local_owner(&re_host).await;
            assert_ne!(
                create_with_receipt(&mut cross, &ws, "mock").await,
                receipt_id
            );
        }
        re_host.shutdown().await;
    }

    // 6. 测试校验坏包错误路径注入敏感样本并核验脱敏与 CLI 零泄露：
    let canary = "sk-secret-canary-daem011";
    let bad_canary_bak = tmp.sub("canary-bad.aurigabk");
    fs::write(&bad_canary_bak, format!("bad-header-{canary}")).expect("write canary bad");
    let out_canary_verify = Command::new(&auri)
        .args([
            "backup",
            "verify",
            "--input",
            bad_canary_bak.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("verify canary");
    assert!(!out_canary_verify.status.success());
    let stderr_canary = String::from_utf8_lossy(&out_canary_verify.stderr);
    assert!(
        !stderr_canary.contains(canary),
        "CLI 错误输出绝对不能回显敏感前缀样本: {stderr_canary}"
    );

    assert_dir_zero_secret_occurrences(&log_dir, &[canary]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "DAEM-012: M2-3 Release per-session memory & idle reclaim baseline"]
async fn m2_3_baseline_memory_and_idle_reclaim() {
    let tmp = TempTestDir::new("daem012");
    let pid_log = tmp.sub("pids.log");
    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );

    // 阶段 A：禁用自动卸载，测量 5 个活跃主会话的宿主进程增量内存（每会话均值 <= 5 MiB）。
    let data_a = tmp.sub("data-a");
    let log_a = tmp.sub("log-a");
    let ws_a = tmp.sub("ws-a");
    fs::create_dir_all(&ws_a).expect("ws a");
    let host_a = start_e2e_host(
        &data_a,
        &log_a,
        mock_harness_registry(envs.clone()),
        SessionResourcePolicy {
            idle_reclaim_seconds: 0,
            max_queued_inputs_per_session: 3,
        },
        None,
        false,
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    let host_pid = std::process::id();
    let mut base_samples = Vec::new();
    for _ in 0..5 {
        base_samples.push(
            sample_process_metrics(host_pid)
                .expect("sample base rss")
                .rss_bytes,
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    base_samples.sort_unstable();
    let base_median = base_samples[base_samples.len() / 2];

    let mut client_a = InProcessProtocolClient::connect_local_owner(&host_a).await;
    for idx in 0..5_usize {
        let sub_id = format!("base-sub-{idx}");
        let (sid, _) = create_session_and_sub(&mut client_a, &ws_a, &sub_id).await;
        let _ = client_a
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: format!("baseline-turn-{idx}"),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("baseline prompt");
        let _ = wait_turn_done_with_seq(&mut client_a, &sub_id).await;
    }
    assert_eq!(query_host_active_sessions(&mut client_a).await, 5);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut active_samples = Vec::new();
    for _ in 0..5 {
        active_samples.push(
            sample_process_metrics(host_pid)
                .expect("sample active rss")
                .rss_bytes,
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    active_samples.sort_unstable();
    let active_median = active_samples[active_samples.len() / 2];
    let delta_total = active_median.saturating_sub(base_median);
    let per_session_delta = delta_total / 5;
    let five_mib: u64 = 5 * 1024 * 1024;
    assert!(
        per_session_delta <= five_mib,
        "每活跃主会话额外宿主内存超出 5 MiB 基线: per_session_delta={per_session_delta} bytes"
    );

    drop(client_a);
    host_a.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "DAEM-012 stage A").await;
    assert_eq!(read_pid_log(&pid_log).len(), 5);
    assert!(host_a.process_registry().snapshot().drained());
    drop(
        DirectoryLock::try_acquire(&host_a.paths().lock_file, None).expect("stage A released lock"),
    );

    // 阶段 B：5 会话缩时空闲卸载 + session/resume 原代际续轮次无感唤醒：
    reset_pid_log(&pid_log);
    assert!(!pid_log.exists());
    assert!(!pid_log.with_added_extension("creation").exists());
    let data_b = tmp.sub("data-b");
    let log_b = tmp.sub("log-b");
    let ws_b = tmp.sub("ws-b");
    fs::create_dir_all(&ws_b).expect("ws b");
    let host_b = start_e2e_host(
        &data_b,
        &log_b,
        mock_harness_registry(envs),
        SessionResourcePolicy::standard(),
        Some(Duration::from_millis(250)),
        false,
    );
    let mut client_b = InProcessProtocolClient::connect_local_owner(&host_b).await;
    let mut sess_cursors = Vec::new();
    for idx in 0..5_usize {
        let sub_id = format!("reclaim-sub-{idx}");
        let (sid, generation) = create_session_and_sub(&mut client_b, &ws_b, &sub_id).await;
        let _ = client_b
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: format!("b-turn0-{idx}"),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("b prompt 0");
        let (last_seq, _) = wait_turn_done_with_seq(&mut client_b, &sub_id).await;
        sess_cursors.push((sid, generation, last_seq));
    }

    let t_wait_start = Instant::now();
    let deadline = t_wait_start + Duration::from_secs(6);
    while query_host_active_sessions(&mut client_b).await > 0 {
        assert!(Instant::now() < deadline, "等待 5 会话全部空闲卸载超时");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let reclaim_elapsed_ms = t_wait_start.elapsed().as_millis();
    assert_all_logged_pids_dead(&pid_log, "DAEM-012 stage B reclaim").await;
    let reclaimed = read_pid_log(&pid_log);
    assert_eq!(reclaimed.len(), 5);

    for (idx, (sid, generation, last_seq)) in sess_cursors.into_iter().enumerate() {
        let _ = client_b
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: format!("b-turn1-{idx}"),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("b prompt 1");
        let sub_id = format!("resumed-b-{idx}");
        let initial = client_b
            .subscribe_cursor(
                &sub_id,
                &sid,
                Some(StreamResumeCursor {
                    generation,
                    last_event_seq: last_seq,
                }),
            )
            .await;
        let (_, turn_after) = wait_turn_done_with_initial(&mut client_b, &sub_id, initial).await;
        assert_eq!(turn_after, 1);
    }

    // 写出原始采样归档至 testing/runs/m2-lifecycle-external-backup/（被 .gitignore 忽略）：
    let runs_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("testing")
        .join("runs")
        .join("m2-lifecycle-external-backup");
    fs::create_dir_all(&runs_dir).expect("create runs dir");
    let report_json = serde_json::json!({
        "phase": "DAEM-012",
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "base_rss_samples_bytes": base_samples,
        "active_rss_samples_bytes": active_samples,
        "base_median_bytes": base_median,
        "active_median_bytes": active_median,
        "per_session_delta_bytes": per_session_delta,
        "limit_bytes": five_mib,
        "idle_reclaim_5_sessions_ms": reclaim_elapsed_ms,
    });
    fs::write(
        runs_dir.join("daem-012-release-baseline.json"),
        serde_json::to_string_pretty(&report_json).expect("json"),
    )
    .expect("write baseline report");
    println!("DAEM-012 baseline report: {report_json}");

    drop(client_b);
    host_b.shutdown().await;
    assert_all_logged_pids_dead(&pid_log, "DAEM-012 end").await;
    let all = read_pid_log(&pid_log);
    assert_eq!(all.len(), 10);
    assert!(all.starts_with(&reclaimed));
    assert!(host_b.process_registry().snapshot().drained());
    let _lock = DirectoryLock::try_acquire(&host_b.paths().lock_file, Some("post-verify"))
        .expect("stage B released lock");
    eprintln!("DAEM-012 locked_after_a=true locked_after_b=true drained=true");
}
