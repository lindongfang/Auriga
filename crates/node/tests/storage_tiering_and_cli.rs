//! `auriga-node` 存储拆解账单、L1 自动冷态折叠、`auri` CLI 与四角色脱敏准入端到端测试（`DAEM-021`、`DAEM-022`、`DAEM-023`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::control_port::{ControlStore as _, SessionRecord, WorkspaceRecord};
use auriga_node::test_support::control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::storage_ops::{
    MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES, ONE_GIB_BYTES, StorageOpsConfig, compute_soft_warnings,
    load_storage_ops_config, parse_auriga_toml_storage_config, scan_dir_bounded,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_node::test_support::{LocalPeerEvidence, PairedDevice, PairedDeviceKind};
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{
    AccessScope, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeltaMergeMode, DeviceAssertion, EmptyCommandParams, HelloFrame, HostBackupCreateParams,
    SessionArchiveParams, SessionCreateParams, SessionHistoryPageParams, SessionPromptParams,
    StorageCompactColdParams, StorageCompactColdResult, StorageSoftWarningKind, StorageStatsResult,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig, TurnPageDirection,
};
use serde_json::Value;

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    live_os_process_ids, mock_harness_registry,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn build_test_config(paths: HostPaths, ns: &str) -> HeadlessHostConfig {
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(ns.to_owned());
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg
}

#[allow(clippy::too_many_arguments)]
fn write_heavy_tool_call(
    store: &TranscriptStore,
    root_sid: &str,
    gen_val: TimelineGeneration,
    seq: u64,
    turn_index: u32,
    item_key: &str,
    subagent_session_id: Option<&str>,
    byte_len: usize,
) {
    let payload = format!("tool-output-{}", "X".repeat(byte_len));
    store
        .append_delta(TranscriptDeltaEntry {
            root_session_id: root_sid.to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_val, NonZeroU64::new(seq).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: item_key.to_owned(),
                kind: TimelineItemKind::ToolCall,
                turn_index,
                is_complete: true,
                text_delta: Some(payload),
                subagent_session_id: subagent_session_id.map(str::to_owned),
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
        })
        .expect("append tool_call");
}

fn create_loop_symlink_or_junction(link_path: &Path, target_dir: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target_dir, link_path).is_ok()
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target_dir, link_path).is_ok() {
            return true;
        }
        // Windows 非管理员/未开开发者模式时使用 NTFS 目录联接点（同样由 symlink_metadata::is_symlink 拦截）。
        Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &link_path.to_string_lossy(),
                &target_dir.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|out| out.status.success())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daem_021_auri_doctor_online_offline_storage_stats_redaction_and_rejects_session_cmds() {
    let tmp = TempTestDir::new("daem021");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    let codex_home = tmp.sub("codex-home");
    let pi_dir = tmp.sub("pi-dir");
    fs::create_dir_all(&data_dir).expect("create data_dir");
    fs::create_dir_all(&log_dir).expect("create log_dir");
    fs::create_dir_all(&ws).expect("create ws");
    fs::create_dir_all(&codex_home).expect("create codex_home");
    fs::create_dir_all(&pi_dir).expect("create pi_dir");
    fs::write(codex_home.join("history.jsonl"), b"codex-sample-data").expect("write codex sample");

    let auri = auri_bin_path();
    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("from_data_dir");
    let env_secret = "AURIGA_STORAGE_ENV_SECRET_5566";
    let prompt_secret = "AURIGA_DOCTOR_PROMPT_SECRET_8899";

    // 1. 离线缺失快照库零建库探测
    let auri_1 = auri.clone();
    let data_1 = data_dir.clone();
    let log_1 = log_dir.clone();
    let codex_1 = codex_home.clone();
    let pi_1 = pi_dir.clone();
    let out_missing = tokio::task::spawn_blocking(move || {
        Command::new(&auri_1)
            .args([
                "doctor",
                "--data-dir",
                data_1.to_string_lossy().as_ref(),
                "--log-dir",
                log_1.to_string_lossy().as_ref(),
                "--json",
            ])
            .env("AURIGA_TEST_SECRET_KEY", env_secret)
            .env("CODEX_HOME", &codex_1)
            .env("PI_CODING_AGENT_DIR", &pi_1)
            .output()
            .expect("run offline doctor")
    })
    .await
    .expect("join blocking");
    assert!(
        out_missing.status.success(),
        "离线缺失库 doctor 必须退出码 0，stderr={}",
        String::from_utf8_lossy(&out_missing.stderr)
    );
    let text_missing = String::from_utf8_lossy(&out_missing.stdout);
    assert!(
        !text_missing.contains(env_secret),
        "doctor 不得输出环境变量秘文"
    );
    let doc_missing: Value =
        serde_json::from_str(&text_missing).expect("parse offline doctor json");
    assert_eq!(doc_missing["lockActive"], Value::Bool(false));
    assert_eq!(doc_missing["storage"]["transcriptDbBytes"], Value::from(0));
    assert_eq!(doc_missing["storage"]["transcriptWalBytes"], Value::from(0));
    assert_eq!(
        doc_missing["storage"]["aurigaManagedTotalBytes"],
        Value::from(0)
    );
    assert!(
        doc_missing["storage"]["diskAvailableBytes"]
            .as_u64()
            .is_some(),
        "应返回所在卷可用空间"
    );
    assert!(
        !paths.transcript_db.exists(),
        "离线 doctor 绝不能新建 transcript.db"
    );
    assert!(
        !data_dir.join("transcript.db-wal").exists(),
        "离线 doctor 绝不能新建 transcript.db-wal"
    );
    assert!(
        !data_dir.join("transcript.db-shm").exists(),
        "离线 doctor 绝不能新建 transcript.db-shm"
    );
    assert!(
        !paths.control_db.exists(),
        "离线 doctor 绝不能新建 control.db"
    );

    // 2. 写入确定性触发 DiskLowSpace 的 auriga.toml 并启动真实宿主写入数据与提示词秘文
    fs::write(
        data_dir.join("auriga.toml"),
        "[storage]\nlow_disk_gib = 1000000\nsoft_limit_gib = 10\n",
    )
    .expect("write auriga.toml");

    let mut cfg = build_test_config(paths.clone(), "auriga-daem021");
    cfg.storage_policy = load_storage_ops_config(&paths.data_dir);
    let missing_dir = tmp.sub("missing-unreadable-native");
    cfg.native_harness_dir_overrides = Some(vec![
        ("codex".to_owned(), codex_home.clone()),
        ("pi".to_owned(), pi_dir.clone()),
        ("agy".to_owned(), missing_dir),
    ]);
    let host = Arc::new(HeadlessHost::start(cfg).expect("start host"));
    let host_runner = Arc::clone(&host);
    let runner_handle = tokio::spawn(async move {
        host_runner.run_until_shutdown(std::future::pending()).await;
    });

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("doctor-secret-session".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: format!("请处理秘文 {prompt_secret}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt session");

    // 先卸载活跃会话并等待异步快照写队列排空，避免与 SessionActor 并发写或偏离真实水位
    host.app().unload_session(&sid).await;
    assert!(
        host.wait_for_snapshot_writer(Duration::from_secs(5)),
        "等待快照写队列排空超时"
    );

    // 复用该会话已落盘的真实代际与递增序号补充子代理记录与 Blob，遵循 D-18 跨代拒写保护
    let ts = host.transcript_store().expect("transcript store");
    ts.put_blob(
        "ab0123456789abcdef",
        Some(&sid),
        "text/plain",
        b"blob-data-payload",
        None,
    )
    .expect("put_blob");
    let snap = ts.recovery_snapshot(&sid).expect("recovery snapshot");
    assert!(!snap.is_dirty, "卸载并排空后会话不应残留活跃脏标记");
    let watermark = snap.watermark.expect("prompt session watermark");
    assert!(!watermark.has_write_gap, "真实提示词落盘后不应存在写入缺口");
    let next_seq = watermark
        .last_event_seq
        .checked_add(1)
        .expect("next event seq");
    write_heavy_tool_call(
        ts,
        &sid,
        watermark.generation,
        next_seq,
        0,
        "sub-tc-1",
        Some("sub-1"),
        2048,
    );
    ts.flush_session_clean(&sid).expect("flush clean");

    // 验证 auri status 在线成功
    let auri_status = auri.clone();
    let data_status = data_dir.clone();
    let out_status = tokio::task::spawn_blocking(move || {
        Command::new(&auri_status)
            .args([
                "status",
                "--data-dir",
                data_status.to_string_lossy().as_ref(),
            ])
            .output()
            .expect("run auri status")
    })
    .await
    .expect("join status");
    assert!(out_status.status.success(), "在线 auri status 必须成功");

    // 在线 auri doctor --json 与文本模式
    let auri_2 = auri.clone();
    let data_2 = data_dir.clone();
    let log_2 = log_dir.clone();
    let codex_2 = codex_home.clone();
    let pi_2 = pi_dir.clone();
    let out_online_json = tokio::task::spawn_blocking(move || {
        Command::new(&auri_2)
            .args([
                "doctor",
                "--data-dir",
                data_2.to_string_lossy().as_ref(),
                "--log-dir",
                log_2.to_string_lossy().as_ref(),
                "--json",
            ])
            .env("AURIGA_TEST_SECRET_KEY", env_secret)
            .env("CODEX_HOME", &codex_2)
            .env("PI_CODING_AGENT_DIR", &pi_2)
            .output()
            .expect("run online doctor json")
    })
    .await
    .expect("join blocking");
    assert!(out_online_json.status.success());
    let online_json_text = String::from_utf8_lossy(&out_online_json.stdout);
    assert!(!online_json_text.contains(env_secret));
    assert!(!online_json_text.contains(prompt_secret));
    let doc_online: Value =
        serde_json::from_str(&online_json_text).expect("parse online doctor json");
    assert_eq!(doc_online["lockActive"], Value::Bool(true));
    assert!(
        doc_online["storage"]["transcriptDbBytes"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert!(
        doc_online["storage"]["blobsTotalBytes"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    let warnings_online = doc_online["storage"]["softWarnings"]
        .as_array()
        .expect("softWarnings array");
    assert!(
        warnings_online
            .iter()
            .any(|w| w["kind"] == Value::String("disk_low_space".to_owned())),
        "应确定性触发 DiskLowSpace 告警：{warnings_online:?}"
    );

    let auri_3 = auri.clone();
    let data_3 = data_dir.clone();
    let log_3 = log_dir.clone();
    let codex_3 = codex_home.clone();
    let pi_3 = pi_dir.clone();
    let out_online_txt = tokio::task::spawn_blocking(move || {
        Command::new(&auri_3)
            .args([
                "doctor",
                "--data-dir",
                data_3.to_string_lossy().as_ref(),
                "--log-dir",
                log_3.to_string_lossy().as_ref(),
            ])
            .env("AURIGA_TEST_SECRET_KEY", env_secret)
            .env("CODEX_HOME", &codex_3)
            .env("PI_CODING_AGENT_DIR", &pi_3)
            .output()
            .expect("run online doctor text")
    })
    .await
    .expect("join blocking");
    assert!(out_online_txt.status.success());
    let online_txt = String::from_utf8_lossy(&out_online_txt.stdout);
    assert!(!online_txt.contains(env_secret));
    assert!(!online_txt.contains(prompt_secret));
    assert!(online_txt.contains("DiskLowSpace"));

    // 优雅停机（auri stop）
    let auri_stop = auri.clone();
    let data_stop = data_dir.clone();
    let out_stop = tokio::task::spawn_blocking(move || {
        Command::new(&auri_stop)
            .args(["stop", "--data-dir", data_stop.to_string_lossy().as_ref()])
            .output()
            .expect("run auri stop")
    })
    .await
    .expect("join stop");
    assert!(out_stop.status.success(), "auri stop 必须成功");
    runner_handle.await.expect("host runner shutdown");

    // 停机后离线 auri doctor --json
    let auri_4 = auri.clone();
    let data_4 = data_dir.clone();
    let log_4 = log_dir.clone();
    let codex_4 = codex_home.clone();
    let pi_4 = pi_dir.clone();
    let out_offline_real = tokio::task::spawn_blocking(move || {
        Command::new(&auri_4)
            .args([
                "doctor",
                "--data-dir",
                data_4.to_string_lossy().as_ref(),
                "--log-dir",
                log_4.to_string_lossy().as_ref(),
                "--json",
            ])
            .env("AURIGA_TEST_SECRET_KEY", env_secret)
            .env("CODEX_HOME", &codex_4)
            .env("PI_CODING_AGENT_DIR", &pi_4)
            .output()
            .expect("run offline doctor with real db")
    })
    .await
    .expect("join blocking");
    assert!(out_offline_real.status.success());
    let offline_real_text = String::from_utf8_lossy(&out_offline_real.stdout);
    assert!(!offline_real_text.contains(env_secret));
    assert!(!offline_real_text.contains(prompt_secret));
    let doc_offline_real: Value =
        serde_json::from_str(&offline_real_text).expect("parse offline doctor real json");
    assert_eq!(doc_offline_real["lockActive"], Value::Bool(false));
    assert!(
        doc_offline_real["storage"]["transcriptDbBytes"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert!(
        doc_offline_real["storage"]["softWarnings"]
            .as_array()
            .expect("softWarnings")
            .iter()
            .any(|w| w["kind"] == Value::String("disk_low_space".to_owned()))
    );

    // 3. 纯函数单测覆盖 SnapshotExceedsSoftLimit 边界
    let limit_10_gib = 10_u64 * ONE_GIB_BYTES;
    assert!(compute_soft_warnings(limit_10_gib, None, 10, 0).is_empty());
    let exceed_warnings = compute_soft_warnings(limit_10_gib + 1, None, 10, 0);
    assert_eq!(exceed_warnings.len(), 1);
    assert_eq!(
        exceed_warnings[0].kind,
        StorageSoftWarningKind::SnapshotExceedsSoftLimit
    );

    // 4. 伪造会话交互子命令必须以退出码 2 拒绝
    for bad in ["session", "prompt", "approve"] {
        let auri_bad = auri.clone();
        let bad_owned = bad.to_owned();
        let out_bad = tokio::task::spawn_blocking(move || {
            Command::new(&auri_bad)
                .arg(&bad_owned)
                .output()
                .expect("run bad cmd")
        })
        .await
        .expect("join bad");
        assert_eq!(
            out_bad.status.code(),
            Some(2),
            "禁止暴露的会话子命令 {bad} 必须退出码 2"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_022_storage_toml_auto_compact_disabled_by_default_and_idle_only_when_enabled() {
    // 1. TOML 解析与边界钳制验证
    let clamped = parse_auriga_toml_storage_config(
        "[security]\nauto_compact_enabled = true\n[storage]\nauto_compact_interval_seconds = 5\nauto_compact_max_vacuum_pages = 999999\ncold_compact_min_inline_bytes = 10\nauto_compact_archived_after_days = 99999\nsoft_limit_gib = 0\nlow_disk_gib = 0\n",
    );
    assert_eq!(
        clamped,
        StorageOpsConfig {
            auto_compact_enabled: false,
            auto_compact_archived_after_days: 3650,
            auto_compact_subagent_after_days: 7,
            auto_compact_interval_seconds: 60,
            auto_compact_max_vacuum_pages: 4096,
            cold_compact_min_inline_bytes: 256,
            soft_limit_gib: 0,
            low_disk_gib: 0,
        }
    );

    // 2. 默认关闭配置：空闲等待 >= 4 个周期绝不改写历史
    {
        let tmp_off = TempTestDir::new("daem022-off");
        let paths_off =
            HostPaths::from_data_dir(tmp_off.sub("data"), tmp_off.sub("logs")).expect("paths off");
        let ws_off = tmp_off.sub("ws");
        fs::create_dir_all(&ws_off).expect("ws off");
        paths_off.prepare_storage_dirs().expect("prepare dirs");

        let now_ms = current_unix_ms();
        let old_ms = now_ms - 40 * 86_400_000;
        let cs = SqliteControlStore::open(&paths_off.control_db, ControlStoreConfig::default())
            .expect("open control");
        cs.register_workspace(WorkspaceRecord {
            workspace_id: "ws-off".to_owned(),
            canonical_path: ws_off.to_string_lossy().into_owned(),
            display_name: "ws-off".to_owned(),
            created_at_ms: old_ms,
        })
        .expect("reg ws");
        cs.create_session(SessionRecord {
            session_id: "arch-off".to_owned(),
            workspace_id: "ws-off".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: None,
            title: Some("arch-off".to_owned()),
            archived: true,
            created_at_ms: old_ms,
            updated_at_ms: old_ms,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        })
        .expect("create arch-off");
        cs.create_session(SessionRecord {
            session_id: "sub-host-off".to_owned(),
            workspace_id: "ws-off".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: None,
            title: Some("sub-host-off".to_owned()),
            archived: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        })
        .expect("create sub-host-off");
        cs.shutdown().expect("shutdown cs");

        let ts = TranscriptStore::open(
            &paths_off.transcript_db,
            &paths_off.blobs_dir,
            TranscriptStoreConfig::default(),
        )
        .expect("open ts");
        let gen_off = TimelineGeneration::new(0x2201, 1);
        write_heavy_tool_call(&ts, "arch-off", gen_off, 1, 0, "tc-off", None, 2048);
        ts.flush_session_clean("arch-off").expect("flush off");
        // DAEM-022 默认关闭对照同步植入同条件超期已完结子代理。
        ts.append_delta(TranscriptDeltaEntry {
            root_session_id: "sub-host-off".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_off, NonZeroU64::new(1).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "del-sub-off".to_owned(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: 0,
                is_complete: true,
                text_delta: None,
                subagent_session_id: None,
                delegation: Some(SubagentDelegationPayload {
                    delegation_id: "del-off-1".to_owned(),
                    subagent_session_id: "sub-off-expired".to_owned(),
                    parent_session_id: "sub-host-off".to_owned(),
                    parent_tool_call_id: None,
                    title: "sub-off-expired".to_owned(),
                    status: SubagentStatus::Completed,
                }),
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        })
        .expect("append sub-off delegation");
        write_heavy_tool_call(
            &ts,
            "sub-host-off",
            gen_off,
            2,
            0,
            "tc-sub-off",
            Some("sub-off-expired"),
            2048,
        );
        ts.flush_session_clean("sub-host-off")
            .expect("flush sub-host-off");
        ts.shutdown().expect("shutdown ts");
        let conn_off = rusqlite::Connection::open(&paths_off.transcript_db).expect("open ts off");
        conn_off
            .execute(
                "UPDATE session_subagents SET updated_at_ms = ?1 WHERE subagent_session_id = 'sub-off-expired'",
                rusqlite::params![old_ms],
            )
            .expect("backdate sub-off-expired");

        let mut cfg_off = build_test_config(paths_off.clone(), "auriga-daem022-off");
        assert!(!cfg_off.storage_policy.auto_compact_enabled);
        cfg_off.auto_compact_interval_override = Some(Duration::from_millis(40));
        let host_off = HeadlessHost::start(cfg_off).expect("start host off");
        assert_eq!(host_off.app().active_session_count().await, 0);

        tokio::time::sleep(Duration::from_millis(240)).await;
        let page_off = host_off
            .transcript_store()
            .expect("ts")
            .query_turns_page(
                "arch-off",
                gen_off,
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query off");
        assert_eq!(page_off.items.len(), 1);
        assert!(
            page_off.items[0].compacted_at_ms.is_none(),
            "默认关闭自动折叠时绝不能改写历史条目"
        );
        let sub_page_off = host_off
            .transcript_store()
            .expect("ts")
            .query_turns_page_scoped(
                "sub-host-off",
                gen_off,
                Some("sub-off-expired"),
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query sub off");
        assert_eq!(sub_page_off.items.len(), 1);
        assert!(
            sub_page_off.items[0].compacted_at_ms.is_none(),
            "默认关闭自动折叠时超期已完结子代理同样绝不能被改写"
        );
        host_off.shutdown().await;
    }

    // 3. 显式开启后：活跃期跳过，空闲归零按超期阈值折叠，且停机确定性取消回收
    let tmp = TempTestDir::new("daem022-on");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    let ws_live = tmp.sub("ws-live");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");
    fs::create_dir_all(&ws_live).expect("ws-live");
    fs::write(
        data_dir.join("auriga.toml"),
        "[storage]\nauto_compact_enabled = true\nauto_compact_archived_after_days = 10\nauto_compact_subagent_after_days = 5\n",
    )
    .expect("write auriga.toml");

    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
    paths.prepare_storage_dirs().expect("prepare");

    let now_ms = current_unix_ms();
    let expired_archived_ms = now_ms - 15 * 86_400_000;
    let recent_archived_ms = now_ms - 2 * 86_400_000;
    let expired_subagent_ms = now_ms - 8 * 86_400_000;

    let cs = SqliteControlStore::open(&paths.control_db, ControlStoreConfig::default())
        .expect("open cs");
    cs.register_workspace(WorkspaceRecord {
        workspace_id: "ws-on".to_owned(),
        canonical_path: ws.to_string_lossy().into_owned(),
        display_name: "ws-on".to_owned(),
        created_at_ms: expired_archived_ms,
    })
    .expect("reg ws");
    for (sid, archived, updated) in [
        ("arch-expired", true, expired_archived_ms),
        ("arch-recent", true, recent_archived_ms),
        ("sess-sub-host", false, now_ms),
    ] {
        cs.create_session(SessionRecord {
            session_id: sid.to_owned(),
            workspace_id: "ws-on".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: None,
            title: Some(sid.to_owned()),
            archived,
            created_at_ms: updated,
            updated_at_ms: updated,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        })
        .expect("create seeded session");
    }
    cs.shutdown().expect("shutdown cs");

    let gen_seed = TimelineGeneration::new(0x2202, 1);
    {
        let ts = TranscriptStore::open(
            &paths.transcript_db,
            &paths.blobs_dir,
            TranscriptStoreConfig::default(),
        )
        .expect("open ts");

        // (a) arch-expired: 超 1024 B 的 L0 对话 + 重型 ToolCall
        ts.append_delta(TranscriptDeltaEntry {
            root_session_id: "arch-expired".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_seed, NonZeroU64::new(1).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "l0-user".to_owned(),
                kind: TimelineItemKind::UserPrompt,
                turn_index: 0,
                is_complete: true,
                text_delta: Some("U".repeat(1600)),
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
        })
        .expect("append user");
        ts.append_delta(TranscriptDeltaEntry {
            root_session_id: "arch-expired".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_seed, NonZeroU64::new(2).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "l0-assistant".to_owned(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index: 0,
                is_complete: true,
                text_delta: Some("A".repeat(1600)),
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
        })
        .expect("append assistant");
        ts.flush_session_clean("arch-expired").expect("flush");

        // (b) arch-recent: 超阈值 ToolCall，但归档时间在 10 天内
        write_heavy_tool_call(&ts, "arch-recent", gen_seed, 1, 0, "tc-recent", None, 2400);
        ts.flush_session_clean("arch-recent").expect("flush");

        // (c) sub-expired: 未归档主会话下的超 5 天完结子代理委派条目（重型 ToolCall 待活跃会话就绪后再写入）
        ts.append_delta(TranscriptDeltaEntry {
            root_session_id: "sess-sub-host".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_seed, NonZeroU64::new(1).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "del-sub".to_owned(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: 0,
                is_complete: true,
                text_delta: None,
                subagent_session_id: None,
                delegation: Some(SubagentDelegationPayload {
                    delegation_id: "del-1".to_owned(),
                    subagent_session_id: "sub-expired".to_owned(),
                    parent_session_id: "sess-sub-host".to_owned(),
                    parent_tool_call_id: None,
                    title: "sub-expired".to_owned(),
                    status: SubagentStatus::Completed,
                }),
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        })
        .expect("append delegation");
        ts.flush_session_clean("sess-sub-host").expect("flush");
        ts.shutdown().expect("shutdown ts");

        // 回拨 sub-expired 的 updated_at_ms 使其超过 5 天
        let conn = rusqlite::Connection::open(&paths.transcript_db).expect("open raw ts");
        conn.execute(
            "UPDATE session_subagents SET updated_at_ms = ?1 WHERE subagent_session_id = 'sub-expired'",
            rusqlite::params![expired_subagent_ms],
        )
        .expect("backdate subagent");
    }

    let mut cfg = build_test_config(paths.clone(), "auriga-daem022-on");
    assert!(cfg.storage_policy.auto_compact_enabled);
    assert_eq!(cfg.storage_policy.auto_compact_archived_after_days, 10);
    assert_eq!(cfg.storage_policy.auto_compact_subagent_after_days, 5);
    cfg.auto_compact_interval_override = Some(Duration::from_millis(50));

    let host = HeadlessHost::start(cfg).expect("start host on");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    // (d) 保持活跃会话 sess-live 令 active_sessions > 0
    let CommandResponse::SessionCreate(live_created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_live.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("live".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create live")
    else {
        panic!("expected SessionCreate");
    };
    let live_sid = live_created.session_id;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: live_sid.clone(),
            text: "keep active".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt live");
    assert!(host.app().active_session_count().await > 0);

    // 仅在活跃会话已经挂载并确认 active_session_count > 0 后再写入两条超期可折叠重型工具调用，
    // 消除启动拉起 mock_acp 期间（>50ms）因 active_session_count 暂为 0 触发的抢先折叠竞态。
    let ts_live = host.transcript_store().expect("ts live");
    write_heavy_tool_call(
        ts_live,
        "arch-expired",
        gen_seed,
        3,
        0,
        "tc-expired",
        None,
        2400,
    );
    ts_live
        .flush_session_clean("arch-expired")
        .expect("flush arch-expired");
    write_heavy_tool_call(
        ts_live,
        "sess-sub-host",
        gen_seed,
        2,
        0,
        "tc-sub-expired",
        Some("sub-expired"),
        2400,
    );
    ts_live
        .flush_session_clean("sess-sub-host")
        .expect("flush sess-sub-host");

    // 活跃期内等待 > 4 个调度周期，必须严格跳过折叠
    tokio::time::sleep(Duration::from_millis(260)).await;
    let page_while_active = ts_live
        .query_turns_page(
            "arch-expired",
            gen_seed,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .expect("query while active");
    assert!(
        page_while_active
            .items
            .iter()
            .any(|i| i.item_key == "tc-expired")
            && page_while_active
                .items
                .iter()
                .all(|i| i.compacted_at_ms.is_none()),
        "活跃会话存在期间后台自动折叠必须跳过"
    );
    let sub_while_active = ts_live
        .query_turns_page_scoped(
            "sess-sub-host",
            gen_seed,
            Some("sub-expired"),
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .expect("query sub while active");
    assert!(
        sub_while_active
            .items
            .iter()
            .any(|i| i.item_key == "tc-sub-expired")
            && sub_while_active
                .items
                .iter()
                .all(|i| i.compacted_at_ms.is_none()),
        "活跃会话存在期间超期子代理后台自动折叠同样必须跳过"
    );

    // 卸载活跃会话使 active_sessions == 0
    host.app().unload_session(&live_sid).await;
    assert_eq!(host.app().active_session_count().await, 0);

    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let p_arch = ts_live
            .query_turns_page(
                "arch-expired",
                gen_seed,
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query arch-expired");
        let p_sub = ts_live
            .query_turns_page_scoped(
                "sess-sub-host",
                gen_seed,
                Some("sub-expired"),
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query sub-expired");
        let arch_tc_done = p_arch
            .items
            .iter()
            .find(|i| i.item_key == "tc-expired")
            .is_some_and(|i| i.compacted_at_ms.is_some());
        let sub_tc_done = p_sub
            .items
            .iter()
            .find(|i| i.item_key == "tc-sub-expired")
            .is_some_and(|i| i.compacted_at_ms.is_some());
        if arch_tc_done && sub_tc_done {
            // 验证 L0 核心对话与超期内 arch-recent 均完整保留
            for item in &p_arch.items {
                if item.kind == TimelineItemKind::UserPrompt
                    || item.kind == TimelineItemKind::AssistantMessage
                {
                    assert!(
                        item.compacted_at_ms.is_none(),
                        "L0 核心对话绝不可被冷态折叠：{:?}",
                        item.kind
                    );
                }
            }
            let p_recent = ts_live
                .query_turns_page(
                    "arch-recent",
                    gen_seed,
                    TurnPageDirection::ForwardFromFirst,
                    None,
                    10,
                )
                .expect("query arch-recent");
            assert!(
                p_recent.items[0].compacted_at_ms.is_none(),
                "未超期的 arch-recent 不得被自动折叠"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "空闲归零后未在预期窗口内完成自动冷态折叠"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    // 确认无自动淘汰删会话
    let sessions_after = host
        .control_store()
        .list_sessions(true)
        .expect("list sessions");
    assert!(
        sessions_after
            .iter()
            .any(|s| s.session_id == "arch-expired")
    );
    assert!(sessions_after.iter().any(|s| s.session_id == "arch-recent"));

    // 停机确定性取消与锁/进程回收（须严格在 4s 停机取消上限内完成）。
    let shut_t0 = Instant::now();
    host.shutdown().await;
    assert!(
        shut_t0.elapsed() < Duration::from_secs(4),
        "停机取消后台调度耗时必须严格低于 4s 上限，实际：{:?}",
        shut_t0.elapsed()
    );
    let relock = DirectoryLock::try_acquire(&paths.lock_file, None).expect("host.lock 必须已释放");
    drop(relock);

    let live_pids = live_os_process_ids().expect("live pids");
    let surviving: Vec<_> = live_pids
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect();
    assert!(
        surviving.is_empty(),
        "停机后受管子进程必须归零：{surviving:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daem_023_rbac_redaction_symlink_loop_protection_and_auri_storage_lock_boundaries() {
    let tmp = TempTestDir::new("daem023");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    let codex_home = tmp.sub("codex-native");
    let pi_dir = tmp.sub("pi-native");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");
    fs::create_dir_all(&codex_home).expect("codex_home");
    fs::create_dir_all(&pi_dir).expect("pi_dir");

    // 1. 构造超 16 层嵌套与指向父目录的真实符号链接/联接环路
    let mut deep_cursor = codex_home.clone();
    for level in 1..=18 {
        deep_cursor = deep_cursor.join(format!("lvl-{level}"));
    }
    fs::create_dir_all(&deep_cursor).expect("create deep dir");
    fs::write(deep_cursor.join("ignored-deep.txt"), b"deep-bytes").expect("write deep file");
    fs::write(codex_home.join("top.jsonl"), b"top-codex-data").expect("write top");

    let loop_link = codex_home.join("loop-to-parent");
    let created_symlink = create_loop_symlink_or_junction(&loop_link, &codex_home);

    let (scanned_bytes, scanned_files, scanned_truncated) =
        scan_dir_bounded(&codex_home, MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES);
    assert!(scanned_truncated, "超 16 层深度目录必须触发 truncated=true");
    assert_eq!(scanned_bytes, 14);
    assert_eq!(scanned_files, 1);
    if created_symlink {
        // 验证符号链接环路不产生无限递归且不重复计入文件
        assert_eq!(scanned_files, 1);
    }

    // 构造 10_005 个文件测试 MAX_SCAN_ENTRIES = 10_000 截断
    for idx in 0..10_005 {
        fs::write(pi_dir.join(format!("p-{idx:05}.txt")), b"a").expect("write pi file");
    }
    let (_, pi_files, pi_truncated) = scan_dir_bounded(&pi_dir, MAX_SCAN_DEPTH, MAX_SCAN_ENTRIES);
    assert!(pi_truncated, "超过 MAX_SCAN_ENTRIES 必须置 truncated=true");
    assert!(pi_files <= u64::try_from(MAX_SCAN_ENTRIES).unwrap_or(10_000));

    // 写入软水位测试配置
    fs::write(
        data_dir.join("auriga.toml"),
        "[storage]\nlow_disk_gib = 1000000\n",
    )
    .expect("write toml");

    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
    let mut cfg = build_test_config(paths.clone(), "auriga-daem023");
    cfg.storage_policy = load_storage_ops_config(&paths.data_dir);
    let missing_dir = tmp.sub("missing-unreadable-native");
    cfg.native_harness_dir_overrides = Some(vec![
        ("codex".to_owned(), codex_home.clone()),
        ("pi".to_owned(), pi_dir.clone()),
        ("agy".to_owned(), missing_dir),
    ]);

    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    // 写入并归档一条带有重型 ToolCall 与 cm-* 图像的会话
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("daem023-arch".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let arch_sid = created.session_id;
    let CommandResponse::SessionArchive(_) = owner
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: arch_sid.clone(),
            archived: true,
            cleanup_worktree: false,
        }))
        .await
        .expect("archive session")
    else {
        panic!("expected SessionArchive");
    };
    host.app().unload_session(&arch_sid).await;

    let ts = host.transcript_store().expect("ts");
    let gen_val = TimelineGeneration::new(0x2301, 1);
    write_heavy_tool_call(ts, &arch_sid, gen_val, 1, 0, "tc-23-heavy", None, 2500);
    ts.flush_session_clean(&arch_sid).expect("flush");

    // 2. 四角色准入与 RemoteClient 路径脱敏验证
    let remote_client_grant = admit_remote_client_grant(&host, "remote-client-23");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_client_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 注册 RemoteNotifier 设备并准入
    let trust = host.trust_gate();
    let local_admin_grant = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit local");
    let admin_tok = local_admin_grant.admin_token().expect("admin tok");
    trust
        .approve_pairing(
            admin_tok,
            PairedDevice {
                device_id: "remote-notifier-23".to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 23,
                },
                public_key: vec![9, 8, 7, 6],
            },
        )
        .expect("approve notifier");
    let notifier_grant = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "remote-notifier-23".to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("admit notifier");
    let mut remote_notifier = InProcessProtocolClient::connect_pre_authorized(
        &host,
        notifier_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;

    // 2.1 RemoteNotifier 两项请求均返回 Unauthorized
    let notifier_stats = remote_notifier
        .send_command(CommandPayload::StorageStats(EmptyCommandParams {}))
        .await;
    assert!(
        matches!(
            notifier_stats,
            Err((ContractErrorCategory::Unauthorized, _))
        ),
        "RemoteNotifier 不得查询 storage_stats: {notifier_stats:?}"
    );
    let notifier_compact = remote_notifier
        .send_command(CommandPayload::StorageCompactCold(
            StorageCompactColdParams::default(),
        ))
        .await;
    assert!(
        matches!(
            notifier_compact,
            Err((ContractErrorCategory::Unauthorized, _))
        ),
        "RemoteNotifier 不得触发 storage_compact_cold: {notifier_compact:?}"
    );
    // DAEM-023：拒绝 RemoteNotifier 折叠操作后直连只读 SQLite 逐表核账零修改。
    {
        let ro_ts = rusqlite::Connection::open_with_flags(
            &paths.transcript_db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("open readonly transcript.db after notifier deny");
        let compacted_cnt: i64 = ro_ts
            .query_row(
                "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = ?1 AND compacted_at_ms IS NOT NULL;",
                rusqlite::params![arch_sid],
                |r| r.get(0),
            )
            .expect("query compacted count");
        let total_cnt: i64 = ro_ts
            .query_row(
                "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = ?1;",
                rusqlite::params![arch_sid],
                |r| r.get(0),
            )
            .expect("query total events count");
        assert_eq!(compacted_cnt, 0, "被拒折叠后不得改写任何 compacted_at_ms");
        assert_eq!(total_cnt, 1, "被拒折叠后事件行数不得变化");
    }

    // 2.2 LocalOwner 与 LocalAdmin 正常返回含展示路径的账单（且缺失/不可读独立目录条目不中断账单）
    let owner_stats = match owner
        .send_command(CommandPayload::StorageStats(EmptyCommandParams {}))
        .await
        .expect("owner storage_stats")
    {
        CommandResponse::StorageStats(s) => s,
        other => panic!("unexpected owner stats: {other:?}"),
    };
    assert!(
        owner_stats
            .native_harness_dirs
            .iter()
            .any(|d| d.harness_id == "codex")
            && owner_stats
                .native_harness_dirs
                .iter()
                .any(|d| d.harness_id == "pi")
            && owner_stats
                .native_harness_dirs
                .iter()
                .any(|d| d.harness_id == "agy" && d.byte_len == 0),
        "独立目录缺失/不可访问条目绝不得中断整体账单返回：{:?}",
        owner_stats.native_harness_dirs
    );
    assert!(
        owner_stats
            .native_harness_dirs
            .iter()
            .all(|d| d.display_path.is_some()),
        "LocalOwner 应获取原生目录展示路径"
    );
    let endpoint = host.endpoint().clone();
    let admin_stats_resp = tokio::task::spawn_blocking(move || {
        execute_local_admin_rpc(
            &endpoint,
            CommandPayload::StorageStats(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
    })
    .await
    .expect("join admin rpc")
    .expect("LocalAdmin storage_stats");
    assert!(matches!(
        admin_stats_resp,
        CommandResponse::StorageStats(ref s) if s.native_harness_dirs.iter().all(|d| d.display_path.is_some())
    ));

    // 2.3 RemoteClient 收到的账单强制脱敏 displayPath = None 且保留软水位告警，仍拒绝本机专属操作
    let remote_stats = match remote_client
        .send_command(CommandPayload::StorageStats(EmptyCommandParams {}))
        .await
        .expect("remote storage_stats")
    {
        CommandResponse::StorageStats(s) => s,
        other => panic!("unexpected remote stats: {other:?}"),
    };
    assert!(
        remote_stats
            .native_harness_dirs
            .iter()
            .all(|d| d.display_path.is_none()),
        "RemoteClient 账单必须强制隐藏 displayPath"
    );
    assert!(
        remote_stats
            .soft_warnings
            .iter()
            .any(|w| w.kind == StorageSoftWarningKind::DiskLowSpace),
        "RemoteClient 账单应携带 DiskLowSpace 软水位提示"
    );
    let remote_stats_json = serde_json::to_string(&remote_stats).expect("serialize remote stats");
    assert!(!remote_stats_json.contains(&data_dir.to_string_lossy().to_string()));
    assert!(!remote_stats_json.contains(&codex_home.to_string_lossy().to_string()));

    for forbidden_cmd in [
        CommandPayload::HostDoctor(EmptyCommandParams {}),
        CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: tmp.sub("bad.bak").to_string_lossy().into_owned(),
        }),
        CommandPayload::HostShutdown(EmptyCommandParams {}),
    ] {
        let res = remote_client.send_command(forbidden_cmd).await;
        assert!(
            matches!(res, Err((ContractErrorCategory::Unauthorized, _))),
            "RemoteClient 禁止执行本机专属操作: {res:?}"
        );
    }

    // 3. auri storage 在线 IPC 与离线锁边界
    let auri = auri_bin_path();

    // 3a. 在线 IPC 执行 auri storage stats & auri storage compact
    let auri_s1 = auri.clone();
    let d_s1 = data_dir.clone();
    let c_s1 = codex_home.clone();
    let p_s1 = pi_dir.clone();
    let out_online_stats = tokio::task::spawn_blocking(move || {
        Command::new(&auri_s1)
            .args([
                "storage",
                "stats",
                "--data-dir",
                d_s1.to_string_lossy().as_ref(),
                "--json",
            ])
            .env("CODEX_HOME", &c_s1)
            .env("PI_CODING_AGENT_DIR", &p_s1)
            .output()
            .expect("online storage stats")
    })
    .await
    .expect("join stats");
    assert!(
        out_online_stats.status.success(),
        "在线 auri storage stats 失败：{}",
        String::from_utf8_lossy(&out_online_stats.stderr)
    );
    let online_stats_parsed: StorageStatsResult =
        serde_json::from_slice(&out_online_stats.stdout).expect("parse online storage stats");
    assert_eq!(online_stats_parsed.eligible_archived_sessions, 1);
    assert!(
        online_stats_parsed
            .native_harness_dirs
            .iter()
            .any(|d| d.harness_id == "codex" && d.truncated)
    );
    assert!(
        online_stats_parsed
            .native_harness_dirs
            .iter()
            .any(|d| d.harness_id == "pi" && d.truncated)
    );

    let auri_c1 = auri.clone();
    let d_c1 = data_dir.clone();
    let out_online_compact = tokio::task::spawn_blocking(move || {
        Command::new(&auri_c1)
            .args([
                "storage",
                "compact",
                "--data-dir",
                d_c1.to_string_lossy().as_ref(),
                "--archived-days",
                "0",
                "--subagent-days",
                "0",
                "--json",
            ])
            .output()
            .expect("online storage compact")
    })
    .await
    .expect("join compact");
    assert!(
        out_online_compact.status.success(),
        "在线 auri storage compact 失败：{}",
        String::from_utf8_lossy(&out_online_compact.stderr)
    );
    let online_compact_parsed: StorageCompactColdResult =
        serde_json::from_slice(&out_online_compact.stdout).expect("parse online compact");
    assert_eq!(online_compact_parsed.compacted_items, 1);
    assert_eq!(online_compact_parsed.compacted_sessions, 1);

    // 验证 HostSnapshotReadAdapter 映射并返回已折叠条目的 compacted_at_ms 与 payload_raw_bytes
    let page_after_compact = match owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: arch_sid.clone(),
                generation: Some(gen_val),
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .expect("query history page after compact")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected SessionHistoryPage: {other:?}"),
    };
    let compacted_item = page_after_compact
        .items
        .iter()
        .find(|i| i.item_key == "tc-23-heavy")
        .expect("find compacted tc-23-heavy");
    assert!(compacted_item.compacted_at_ms.is_some());
    assert!(compacted_item.payload_raw_bytes.is_some_and(|n| n >= 2500));

    // 停机宿主进入离线测试阶段
    host.shutdown().await;

    // 3b. 第三方已持有 host.lock 时离线 auri storage compact 必须立即拒绝并退出非零
    let third_party_lock = DirectoryLock::try_acquire(&paths.lock_file, Some("third-party-holder"))
        .expect("acquire third-party lock");
    let auri_locked = auri.clone();
    let d_locked = data_dir.clone();
    let out_locked_compact = tokio::task::spawn_blocking(move || {
        Command::new(&auri_locked)
            .args([
                "storage",
                "compact",
                "--data-dir",
                d_locked.to_string_lossy().as_ref(),
            ])
            .output()
            .expect("locked compact")
    })
    .await
    .expect("join locked compact");
    assert!(
        !out_locked_compact.status.success(),
        "第三方持有 host.lock 时离线 compact 必须报错非零退出"
    );
    drop(third_party_lock);

    // 3c. 缺失快照库的空目录离线 auri storage stats 必须纯只读零建库
    let empty_data = tmp.sub("empty-data");
    fs::create_dir_all(&empty_data).expect("create empty-data");
    let auri_empty = auri.clone();
    let d_empty = empty_data.clone();
    let c_empty = codex_home.clone();
    let p_empty = pi_dir.clone();
    let out_empty_stats = tokio::task::spawn_blocking(move || {
        Command::new(&auri_empty)
            .args([
                "storage",
                "stats",
                "--data-dir",
                d_empty.to_string_lossy().as_ref(),
                "--json",
            ])
            .env("CODEX_HOME", &c_empty)
            .env("PI_CODING_AGENT_DIR", &p_empty)
            .output()
            .expect("empty offline storage stats")
    })
    .await
    .expect("join empty stats");
    assert!(out_empty_stats.status.success());
    let empty_stats: StorageStatsResult =
        serde_json::from_slice(&out_empty_stats.stdout).expect("parse empty stats");
    assert_eq!(empty_stats.auriga_managed_total_bytes, 0);
    assert!(!empty_data.join("transcript.db").exists());
    assert!(!empty_data.join("control.db").exists());

    // 3d. 离线无锁写入新归档重型条目后执行离线 auri storage compact，完成后确认 host.lock 彻底释放
    {
        let ts_reopen = TranscriptStore::open(
            &paths.transcript_db,
            &paths.blobs_dir,
            TranscriptStoreConfig::default(),
        )
        .expect("reopen ts");
        write_heavy_tool_call(
            &ts_reopen,
            &arch_sid,
            gen_val,
            2,
            1,
            "tc-23-offline",
            None,
            2600,
        );
        ts_reopen.flush_session_clean(&arch_sid).expect("flush");
        ts_reopen.shutdown().expect("shutdown ts");
    }

    let auri_off = auri.clone();
    let d_off = data_dir.clone();
    let out_offline_compact = tokio::task::spawn_blocking(move || {
        Command::new(&auri_off)
            .args([
                "storage",
                "compact",
                "--data-dir",
                d_off.to_string_lossy().as_ref(),
                "--archived-days",
                "0",
                "--subagent-days",
                "0",
                "--json",
            ])
            .output()
            .expect("offline storage compact")
    })
    .await
    .expect("join offline compact");
    assert!(
        out_offline_compact.status.success(),
        "离线无锁 compact 必须成功：{}",
        String::from_utf8_lossy(&out_offline_compact.stderr)
    );
    let offline_compact: StorageCompactColdResult =
        serde_json::from_slice(&out_offline_compact.stdout).expect("parse offline compact");
    assert_eq!(offline_compact.compacted_items, 1);
    assert_eq!(offline_compact.compacted_sessions, 1);

    // 确认离线 compact 完成后 host.lock 已释放
    let relock = DirectoryLock::try_acquire(&paths.lock_file, None)
        .expect("离线 compact 后必须释放 host.lock");
    drop(relock);
}

#[test]
fn xcs_007_offline_stats_only_include_readable_archived_sessions() {
    use auriga_node::test_support::storage_ops::collect_storage_stats_readonly;
    let tmp = TempTestDir::new("xcs007");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("workspace");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    paths.prepare_storage_dirs().expect("prepare");
    let now_ms = current_unix_ms();
    let expired_archived_ms = now_ms - 15 * 86_400_000;
    let cs = SqliteControlStore::open(&paths.control_db, ControlStoreConfig::default())
        .expect("open cs");
    cs.register_workspace(WorkspaceRecord {
        workspace_id: "ws-on".to_owned(),
        canonical_path: ws.to_string_lossy().into_owned(),
        display_name: "ws-on".to_owned(),
        created_at_ms: expired_archived_ms,
    })
    .expect("reg ws");
    for (sid, archived, updated) in [
        ("arch-expired", true, expired_archived_ms),
        ("sess-sub-host", false, now_ms),
    ] {
        cs.create_session(SessionRecord {
            session_id: sid.to_owned(),
            workspace_id: "ws-on".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: None,
            title: Some(sid.to_owned()),
            archived,
            created_at_ms: updated,
            updated_at_ms: updated,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        })
        .expect("create seeded session");
    }
    cs.shutdown().expect("shutdown cs");

    let ts = TranscriptStore::open(
        &paths.transcript_db,
        &paths.blobs_dir,
        TranscriptStoreConfig::default(),
    )
    .expect("open");
    for sid in ["arch-expired", "sess-sub-host"] {
        write_heavy_tool_call(
            &ts,
            sid,
            TimelineGeneration::new(0x7001, 1),
            1,
            0,
            "tool",
            None,
            2500,
        );
        ts.flush_session_clean(sid).expect("flush");
    }
    ts.shutdown().expect("shutdown");
    let count = || {
        collect_storage_stats_readonly(&paths, &StorageOpsConfig::default())
            .expect("read-only stats")
            .eligible_archived_sessions
    };
    assert_eq!(count(), 1);
    let locked =
        SqliteControlStore::open(&paths.control_db, ControlStoreConfig::default()).expect("lock");
    assert_eq!(count(), 0);
    locked.shutdown().expect("unlock");
    fs::remove_file(&paths.control_db).expect("remove fixture");
    assert_eq!(count(), 0);
    assert!(!paths.control_db.exists());
    for bytes in [b"".as_slice(), b"invalid fixture"] {
        fs::write(&paths.control_db, bytes).expect("fixture");
        assert_eq!(count(), 0);
        assert_eq!(fs::read(&paths.control_db).expect("unchanged"), bytes);
    }
}
