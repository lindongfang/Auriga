//! D1–D11 全链路跨进程端到端集成测试套件（Issue #428 / P3-QA1）。
//!
//! 严格遵守 `docs/architecture/backend/harness.md` 与 `AGENTS.md`：
//! - 零修改生产源码（纯测试与隔离夹具）；
//! - 覆盖 D1 插件选路/冷启动 `PATH` 自动发现/老用户迁移/声明式 ACP 参数透传与防注入；
//! - 覆盖 D2/D3 空模型冷态/自定义模型零白名单/新建与常规零覆写/`resume` 观测不回环；
//! - 覆盖 D4/D5/D7 `SharedServer` 热线程 `LRU(8)` + `7200s`/`1800s` 分级保活与守护休眠；
//! - 覆盖 D8 `600s` 静默软提示跨重订阅保活/中途新输出消退/`transcript.db` 零落库；
//! - 覆盖 D9 协议白名单平滑换代与 `harness_reload_env` 本机重采（拒绝远程端）；
//! - 覆盖 D11 双独立 `--data-dir` 实例启动持锁扫孤儿与并发隔离及全目录零泄漏扫描。

#[path = "support/extension_traffic.rs"]
mod extension_traffic;
#[path = "harness_governance_d1_d11_e2e/receipts.rs"]
mod receipts;
#[path = "harness_governance_d1_d11_e2e/extension_traffic.rs"]
mod shared;
mod support;
use auriga_protocol::ExtensionOp as Op;
use extension_traffic::{Ready, Traffic};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use auriga_node::test_support::LocalPeerEvidence;
use auriga_node::test_support::control_port::ControlStore;
use auriga_node::test_support::harness_adapter::{
    DEFAULT_TURN_IDLE_TIMEOUT, HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
    PluginHostOptions,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::login_env::LoginEnvProvider;
use auriga_node::test_support::session_hub::{
    DEFAULT_IDLE_RECLAIM_SECONDS, DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
    DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, SharedDaemonIdleSleepOverride};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DriverTrackWire, EmptyCommandParams, ExternalSessionsListParams, HarnessConfigListResult,
    HarnessConfigRemoveParams, HarnessConfigUpdateParams, HarnessIntegrationSource,
    HarnessReloadEnvParams, HarnessRuntimeConfigItem, HelloFrame, PermissionDecisionInput,
    ServerFrame, SessionConfigUpdateParams, SessionCreateParams, SessionListParams,
    SessionPromptParams, StreamResumeCursor, SubscriptionCloseReason, SubscriptionTarget,
    WatchState, WatchTopic,
};
use auriga_transcript_store::{TurnPageDirection, blob_file_path};
use serde_json::{Value, json};
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, ScopedTestLogger, TempTestDir,
    admit_remote_client_grant, assert_dir_zero_secret_occurrences, find_mock_acp_exe,
    live_os_process_ids,
};

const WAIT: Duration = Duration::from_secs(10);

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_codex_app_server-") {
            continue;
        }
        #[cfg(windows)]
        let valid_ext = path.extension().and_then(|e| e.to_str()) == Some("exe");
        #[cfg(not(windows))]
        let valid_ext = path.extension().is_none();
        if !valid_ext {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p).expect(
        "未在 target deps 找到 mock_codex_app_server 可执行文件（请用 cargo test -p auriga-node 运行）",
    )
}

fn build_env_snapshot(pairs: impl IntoIterator<Item = (&'static str, String)>) -> LoginEnvSnapshot {
    let mut map = BTreeMap::new();
    for (k, v) in pairs {
        map.insert(k.to_owned(), v);
    }
    LoginEnvSnapshot::from_filtered_map(map)
}

fn base_host_config(tmp: &TempTestDir, tag: &str) -> (HeadlessHostConfig, PathBuf, PathBuf) {
    let data_dir = tmp.sub(&format!("{tag}-data"));
    let log_dir = tmp.sub(&format!("{tag}-logs"));
    let workspace = tmp.sub(&format!("{tag}-ws"));
    fs::create_dir_all(&workspace).expect("create workspace");
    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    (cfg, workspace, log_dir)
}

async fn create_session(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    harness_id: &str,
    model: Option<&str>,
    permission_mode: Option<&str>,
) -> String {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: harness_id.to_owned(),
            title: None,
            model: model.map(str::to_owned),
            permission_mode: permission_mode.map(str::to_owned),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate response");
    };
    let sub = format!("sub-{}", created.session_id);
    assert!(
        client
            .subscribe_cursor(&sub, &created.session_id, None)
            .await
            .is_none()
    );
    created.session_id
}

async fn send_prompt_and_collect_text(
    client: &mut InProcessProtocolClient,
    sid: &str,
    text: &str,
) -> String {
    send_prompt_and_collect_with_cursor(client, sid, text)
        .await
        .0
}

async fn send_prompt_and_collect_with_cursor(
    client: &mut InProcessProtocolClient,
    sid: &str,
    text: &str,
) -> (String, StreamResumeCursor) {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("send prompt");

    let mut out = String::new();
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(3)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(t) = d.delta.text_delta {
                out.push_str(&t);
            }
            if d.delta.item_key.ends_with(":turn_end") {
                return (
                    out,
                    StreamResumeCursor {
                        generation: d.stamp.generation(),
                        last_event_seq: d.stamp.event_seq().get(),
                    },
                );
            }
        }
    }
    panic!("等待会话 {sid} 回合结束超时，当前已收集文本：{out:?}");
}

fn assert_dir_has_non_empty_logs_and_zero_secrets(log_dir: &Path, forbidden_secrets: &[&str]) {
    let has_non_empty_log = fs::read_dir(log_dir)
        .expect("read log_dir")
        .flatten()
        .any(|entry| {
            let path = entry.path();
            path.is_file() && fs::metadata(&path).is_ok_and(|m| m.len() > 0)
        });
    assert!(
        has_non_empty_log,
        "日志目录 {} 必须包含至少一个非空日志文件，禁止空目录假阳性",
        log_dir.display()
    );
    assert_dir_zero_secret_occurrences(log_dir, forbidden_secrets);
}

#[derive(Debug, Eq, PartialEq)]
struct InstanceLogAudit {
    file_count: usize,
    total_bytes: u64,
    started_events: usize,
    shutdown_events: usize,
    own_node_id_hits: usize,
    peer_node_id_hits: usize,
}

fn inspect_instance_logs_redacted(
    log_dir: &Path,
    own_node_id: &str,
    peer_node_id: &str,
) -> InstanceLogAudit {
    let mut audit = InstanceLogAudit {
        file_count: 0,
        total_bytes: 0,
        started_events: 0,
        shutdown_events: 0,
        own_node_id_hits: 0,
        peer_node_id_hits: 0,
    };
    for entry in fs::read_dir(log_dir).expect("read log_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(&path).expect("read log file");
        audit.file_count += 1;
        audit.total_bytes = audit
            .total_bytes
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        let text = String::from_utf8_lossy(&bytes);
        audit.started_events += text.matches("Auriga 无头守护宿主初始化完成").count();
        audit.shutdown_events += text
            .matches("Auriga 无头守护宿主已完成五步确定性停机")
            .count();
        audit.own_node_id_hits += text.matches(own_node_id).count();
        audit.peer_node_id_hits += text.matches(peer_node_id).count();
    }
    audit
}

fn assert_instance_logs_isolated_and_clean(
    label: &str,
    log_dir: &Path,
    own_node_id: &str,
    peer_node_id: &str,
    forbidden_secrets: &[&str],
) {
    assert_dir_has_non_empty_logs_and_zero_secrets(log_dir, forbidden_secrets);
    let audit = inspect_instance_logs_redacted(log_dir, own_node_id, peer_node_id);
    assert!(
        audit.started_events == 1
            && audit.shutdown_events == 1
            && audit.own_node_id_hits >= 1
            && audit.peer_node_id_hits == 0,
        "实例 {label} 业务日志归属或隔离不符合预期（脱敏计数）：{audit:?}"
    );
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|win| win == needle)
}

fn extract_swap_pid(text: &str) -> String {
    text.split("swap-pid=")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .unwrap_or_else(|| panic!("输出中缺少 swap-pid= 标记：{text:?}"))
        .to_owned()
}

async fn harness_config_list(client: &mut InProcessProtocolClient) -> HarnessConfigListResult {
    let CommandResponse::HarnessConfigList(res) = client
        .send_command(CommandPayload::HarnessConfigList(
            EmptyCommandParams::default(),
        ))
        .await
        .expect("harness_config_list")
    else {
        panic!("expected HarnessConfigList");
    };
    res
}

async fn active_session_count(client: &mut InProcessProtocolClient) -> u32 {
    let CommandResponse::HostStatus(status) = client
        .send_command(CommandPayload::HostStatus(EmptyCommandParams::default()))
        .await
        .expect("host_status")
    else {
        panic!("expected HostStatus");
    };
    status.active_sessions
}

async fn wait_active_sessions_eq(client: &mut InProcessProtocolClient, expected: u32) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if active_session_count(client).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let actual = active_session_count(client).await;
    panic!("等待 active_sessions == {expected} 超时，实际为 {actual}");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d1_plugin_routing_declarative_acp_and_anti_injection_e2e() {
    let tmp = TempTestDir::new("d1-plugin-routing");
    let codex_wire = tmp.sub("codex-wire.jsonl");
    let codex_meta = tmp.sub("codex-meta.log");
    let dump_file = tmp.sub("custom-acp-env-dump.json");

    let (mut cfg, ws, log_dir) = base_host_config(&tmp, "main");
    let control_db_path = cfg.paths.control_db.clone();
    let harness_cfg_path = cfg.paths.data_dir.join("harness-config.json");
    let logger = ScopedTestLogger::for_dir(&log_dir);
    let log_guard = logger.enter();
    let mock_codex_exe = find_mock_codex_exe().to_string_lossy().into_owned();
    let missing_acp_exe = tmp.sub("missing-codex-acp").to_string_lossy().into_owned();
    cfg.harness_registry = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_CODEX_APP_SERVER_CMD" => Some(mock_codex_exe.clone()),
        "AURIGA_CODEX_DRIVER" => Some("acp".to_owned()),
        "AURIGA_CODEX_ACP_CMD" => Some(missing_acp_exe.clone()),
        _ => None,
    })
    .expect("driver catalog");
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("AURIGA_HOST_TEST_MOCK_CODEX", "1".to_owned()),
        ("AURIGA_MOCK_CODEX_MODE", "normal".to_owned()),
        (
            "AURIGA_MOCK_CODEX_LOG",
            codex_wire.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_META_LOG",
            codex_meta.to_string_lossy().into_owned(),
        ),
        ("AURIGA_CODEX_DRIVER", "acp".to_owned()),
        ("AURIGA_CODEX_ACP_CMD", missing_acp_exe),
        (
            "AURIGA_MOCK_ENV_DUMP_FILE",
            dump_file.to_string_lossy().into_owned(),
        ),
        ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
    ]))));

    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1) 命中内置 Codex 插件 100% 走原生，废弃 AURIGA_CODEX_DRIVER / AURIGA_CODEX_ACP_CMD 完全忽略。
    let codex_sid = create_session(&mut owner, &ws, "codex", None, None).await;
    let codex_reply = send_prompt_and_collect_text(&mut owner, &codex_sid, "d1 codex native").await;
    assert!(!codex_reply.is_empty());

    let meta_text = fs::read_to_string(&codex_meta).expect("read codex meta");
    let codex_args: Vec<String> = serde_json::from_str(
        meta_text
            .lines()
            .find_map(|l| l.strip_prefix("ARGS="))
            .expect("ARGS line"),
    )
    .expect("parse codex ARGS");
    assert_eq!(codex_args, vec!["app-server", "--stdio"]);

    // 2) 添加自定义声明式 ACP（含带空格的参数），校验无 Shell 精确透传 argv 并正常跑通回合。
    let custom_program = find_mock_acp_exe().to_string_lossy().into_owned();
    let custom_args = vec![
        "acp".to_owned(),
        "--flag-a".to_owned(),
        "val with spaces CUSTOM_ARG_SENTINEL".to_owned(),
    ];
    let CommandResponse::HarnessConfigUpdate(added_item) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "custom-acp".to_owned(),
                enabled: true,
                custom_program: Some(custom_program.clone()),
                default_permission_mode: None,
                display_name: Some("Custom ACP".to_owned()),
                custom_args: Some(custom_args.clone()),
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
            },
        ))
        .await
        .expect("add declarative acp")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert!(added_item.removable);
    assert_eq!(
        added_item.source,
        Some(HarnessIntegrationSource::DeclarativeAcp)
    );
    assert_eq!(added_item.custom_args, custom_args);

    let acp_sid = create_session(&mut owner, &ws, "custom-acp", None, None).await;
    let acp_reply = send_prompt_and_collect_text(&mut owner, &acp_sid, "d1 custom acp").await;
    assert!(!acp_reply.is_empty());

    let dump_val: Value =
        serde_json::from_slice(&fs::read(&dump_file).expect("read dump file")).expect("dump json");
    let dumped_args: Vec<String> = dump_val["args"]
        .as_array()
        .expect("args array")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    assert_eq!(dumped_args, custom_args);

    // 3) 防注入负向校验：非法 harnessId、控制字符参数、Windows .cmd/.bat、禁止用 DeclarativeAcp 覆写内置 codex。
    for bad_id in ["../escape", "BadUpper", "has space", "a;b"] {
        let err = owner
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: bad_id.to_owned(),
                    enabled: true,
                    custom_program: Some(custom_program.clone()),
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: None,
                    source: Some(HarnessIntegrationSource::DeclarativeAcp),
                },
            ))
            .await
            .expect_err("must reject invalid harness_id");
        assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    }

    for bad_arg in ["ok\nSECRET_ARG_INJECT", "ok\0nul"] {
        let err = owner
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "custom-acp".to_owned(),
                    enabled: true,
                    custom_program: Some(custom_program.clone()),
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: Some(vec!["acp".to_owned(), bad_arg.to_owned()]),
                    source: Some(HarnessIntegrationSource::DeclarativeAcp),
                },
            ))
            .await
            .expect_err("must reject control char in custom_args");
        assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    }

    #[cfg(windows)]
    {
        let err = owner
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "win-bat".to_owned(),
                    enabled: true,
                    custom_program: Some("C:\\tools\\evil.cmd".to_owned()),
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: None,
                    source: Some(HarnessIntegrationSource::DeclarativeAcp),
                },
            ))
            .await
            .expect_err("must reject .cmd on Windows");
        assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    }

    let overwrite_err = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: Some(custom_program.clone()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
            },
        ))
        .await
        .expect_err("must forbid overwriting builtin plugin with DeclarativeAcp");
    assert_eq!(overwrite_err.0, ContractErrorCategory::InvalidRequest);

    // 4) RemoteClient 读取 HarnessConfigList 必须脱敏清空本地路径与 custom_args。
    let remote_grant = admit_remote_client_grant(&host, "d1-remote-client");
    let mut remote = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let remote_list = harness_config_list(&mut remote).await;
    let remote_custom = remote_list
        .harnesses
        .iter()
        .find(|item| item.harness_id == "custom-acp")
        .expect("remote sees custom-acp");
    assert!(remote_custom.custom_program.is_none());
    assert!(remote_custom.detected_program.is_none());
    assert!(remote_custom.custom_args.is_empty());

    // 5) HarnessConfigRemove 契约校验：空白返 InvalidRequest；内置 codex 返 removed=false 且保留；声明式项可正常移除。
    let blank_remove = owner
        .send_command(CommandPayload::HarnessConfigRemove(
            HarnessConfigRemoveParams {
                harness_id: "   ".to_owned(),
            },
        ))
        .await
        .expect_err("blank remove must fail");
    assert_eq!(blank_remove.0, ContractErrorCategory::InvalidRequest);

    let CommandResponse::HarnessConfigRemove(codex_remove) = owner
        .send_command(CommandPayload::HarnessConfigRemove(
            HarnessConfigRemoveParams {
                harness_id: "codex".to_owned(),
            },
        ))
        .await
        .expect("remove codex must succeed with removed=false")
    else {
        panic!("expected HarnessConfigRemove");
    };
    assert!(!codex_remove.removed);

    let CommandResponse::HarnessConfigRemove(custom_remove) = owner
        .send_command(CommandPayload::HarnessConfigRemove(
            HarnessConfigRemoveParams {
                harness_id: "custom-acp".to_owned(),
            },
        ))
        .await
        .expect("remove custom-acp")
    else {
        panic!("expected HarnessConfigRemove");
    };
    assert!(custom_remove.removed);
    let after_list = harness_config_list(&mut owner).await;
    assert!(
        after_list
            .harnesses
            .iter()
            .all(|h| h.harness_id != "custom-acp")
    );
    assert!(after_list.harnesses.iter().any(|h| h.harness_id == "codex"));

    drop(remote);
    drop(owner);
    host.shutdown().await;
    drop(log_guard);
    logger.close_and_disable();
    assert_dir_has_non_empty_logs_and_zero_secrets(
        &log_dir,
        &["CUSTOM_ARG_SENTINEL", "SECRET_ARG_INJECT"],
    );
    let persisted_cfg = fs::read_to_string(&harness_cfg_path).unwrap_or_default();
    assert!(!persisted_cfg.contains("custom-acp"));
    assert!(!persisted_cfg.contains("SECRET_ARG_INJECT"));
    let db_bytes = fs::read(&control_db_path).expect("read control.db");
    assert!(!contains_subslice(&db_bytes, b"SECRET_ARG_INJECT"));

    // 6) 缺失 codex 二进制时绝不滑轨至 ACP，即使环境中注入废弃的 AURIGA_CODEX_ACP_CMD。
    let tmp_miss = TempTestDir::new("d1-missing-codex");
    let (mut cfg_miss, ws_miss, _) = base_host_config(&tmp_miss, "miss");
    cfg_miss.harness_registry = HarnessRegistryConfig::from_lookup(|k| {
        if k == "AURIGA_CODEX_ACP_CMD" {
            Some(find_mock_acp_exe().to_string_lossy().into_owned())
        } else {
            None
        }
    })
    .expect("driver catalog");
    cfg_miss.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        (
            "PATH",
            tmp_miss.sub("empty-path").to_string_lossy().into_owned(),
        ),
        ("AURIGA_CODEX_DRIVER", "acp".to_owned()),
    ]))));
    let host_miss = HeadlessHost::start(cfg_miss).expect("start missing codex host");
    let mut owner_miss = InProcessProtocolClient::connect_local_owner(&host_miss).await;
    let sid_miss = create_session(&mut owner_miss, &ws_miss, "codex", None, None).await;
    let prompt_err = owner_miss
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_miss,
            text: "must fail without sliding to acp".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("missing codex binary must fail without sliding to ACP");
    assert_eq!(prompt_err.0, ContractErrorCategory::CapabilityUnsupported);

    drop(owner_miss);
    host_miss.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d1_cold_start_path_auto_discovery_and_legacy_migration_e2e() {
    // 1) 全新冷启动（空 data_dir 无 harness-config.json）：仅自动接入 PATH 中实际已安装项。
    let tmp_cold = TempTestDir::new("d1-cold-start");
    let bin_dir = tmp_cold.sub("bin");
    fs::create_dir_all(&bin_dir).expect("mkdir bin");
    #[cfg(windows)]
    let pi_stub = bin_dir.join("pi.exe");
    #[cfg(not(windows))]
    let pi_stub = bin_dir.join("pi");
    fs::write(&pi_stub, b"stub").expect("write pi stub");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&pi_stub).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&pi_stub, perms).expect("chmod");
    }

    let (mut cfg_cold, _ws_cold, _) = base_host_config(&tmp_cold, "cold");
    cfg_cold.harness_registry = HarnessRegistryConfig::new();
    cfg_cold.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([(
        "PATH",
        bin_dir.to_string_lossy().into_owned(),
    )]))));
    let host_cold = HeadlessHost::start(cfg_cold).expect("start cold host");
    let mut client_cold = InProcessProtocolClient::connect_local_owner(&host_cold).await;

    let cold_list = harness_config_list(&mut client_cold).await;
    let integrated_ids: Vec<&str> = cold_list
        .harnesses
        .iter()
        .map(|h| h.harness_id.as_str())
        .collect();
    assert_eq!(
        integrated_ids,
        vec!["pi"],
        "冷启动仅可自动接入 PATH 已装的 pi"
    );

    let codex_cat = cold_list
        .available_catalog
        .iter()
        .find(|c| c.harness_id == "codex")
        .expect("catalog contains codex");
    assert!(!codex_cat.installed);
    assert!(!codex_cat.integrated);
    assert_eq!(codex_cat.driver_track, DriverTrackWire::Native);

    let agy_cat = cold_list
        .available_catalog
        .iter()
        .find(|c| c.harness_id == "agy")
        .expect("catalog contains agy");
    assert!(!agy_cat.installed);
    assert!(!agy_cat.integrated);
    assert_eq!(agy_cat.driver_track, DriverTrackWire::StandardAcp);

    let pi_cat = cold_list
        .available_catalog
        .iter()
        .find(|c| c.harness_id == "pi")
        .expect("catalog contains pi");
    assert!(pi_cat.installed);
    assert!(pi_cat.integrated);
    let pi_item = cold_list
        .harnesses
        .iter()
        .find(|item| item.harness_id == "pi")
        .expect("integrated Pi");
    assert_eq!(
        pi_item.source,
        Some(HarnessIntegrationSource::BuiltinPlugin)
    );
    assert_eq!(
        pi_item.capabilities.driver_track,
        DriverTrackWire::StandardAcp
    );
    assert!(!pi_item.removable);

    drop(client_cold);
    host_cold.shutdown().await;

    // 2) 老用户存量配置迁移：预先存在 harness-config.json（含旧版字段）时保留原条目，不被冷启动覆盖。
    let tmp_legacy = TempTestDir::new("d1-legacy-migration");
    let (mut cfg_legacy, _ws_legacy, _) = base_host_config(&tmp_legacy, "legacy");
    fs::create_dir_all(&cfg_legacy.paths.data_dir).expect("mkdir legacy data_dir");
    let legacy_json = serde_json::json!({
        "version": 1,
        "entries": {
            "agy": {
                "enabled": false,
                "customProgram": "/legacy/bin/agy",
                "source": "declarative_acp",
                "globalMaxConcurrentProcesses": 8
            },
            "custom-acp": { "enabled": false, "source": "builtin_plugin" }
        }
    });
    fs::write(
        cfg_legacy.paths.data_dir.join("harness-config.json"),
        serde_json::to_vec_pretty(&legacy_json).expect("serialize legacy"),
    )
    .expect("write legacy harness-config.json");

    cfg_legacy.harness_registry = HarnessRegistryConfig::new();
    cfg_legacy.login_env_provider =
        Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([(
            "PATH",
            bin_dir.to_string_lossy().into_owned(),
        )]))));

    let host_legacy = HeadlessHost::start(cfg_legacy).expect("start legacy host");
    let mut client_legacy = InProcessProtocolClient::connect_local_owner(&host_legacy).await;
    let legacy_list = harness_config_list(&mut client_legacy).await;
    let legacy_ids: Vec<&str> = legacy_list
        .harnesses
        .iter()
        .map(|h| h.harness_id.as_str())
        .collect();
    assert_eq!(
        legacy_ids,
        vec!["agy", "custom-acp"],
        "老用户存量配置不得被 PATH 自动发现强行追加或覆盖"
    );
    let agy_item: &HarnessRuntimeConfigItem = &legacy_list.harnesses[0];
    assert!(!agy_item.enabled);
    assert_eq!(agy_item.custom_program.as_deref(), Some("/legacy/bin/agy"));
    assert_eq!(
        agy_item.source,
        Some(HarnessIntegrationSource::BuiltinPlugin)
    );
    assert!(!agy_item.removable);
    let custom_item = &legacy_list.harnesses[1];
    assert_eq!(
        custom_item.source,
        Some(HarnessIntegrationSource::DeclarativeAcp)
    );
    assert!(custom_item.removable);
    assert_eq!(
        agy_item.capabilities.driver_track,
        custom_item.capabilities.driver_track
    );

    drop(client_legacy);
    host_legacy.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d1_plugin_legacy_catalog_add_preserves_builtin_settings_and_argv() {
    let tmp = TempTestDir::new("d1-legacy-catalog-add");
    let (mut cfg, ws, _) = base_host_config(&tmp, "main");
    let args_dump = tmp.sub("argv.json");
    let config_file = cfg.paths.data_dir.join("harness-config.json");
    cfg.harness_registry = HarnessRegistryConfig::from_lookup(|key| match key {
        "AURIGA_AGY_ACP_CMD" => Some(find_mock_acp_exe().to_string_lossy().into_owned()),
        "AURIGA_AGY_ACP_ARGS" => Some("acp --configured".to_owned()),
        _ => None,
    })
    .expect("driver registry");
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
        (
            "AURIGA_MOCK_ENV_DUMP_FILE",
            args_dump.to_string_lossy().into_owned(),
        ),
    ]))));
    let host = HeadlessHost::start(cfg).expect("host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let catalog = harness_config_list(&mut owner).await;
    let agy = catalog
        .available_catalog
        .iter()
        .find(|entry| entry.harness_id == "agy")
        .expect("agy catalog");
    assert!(agy.installed && agy.integrated);
    assert!(!config_file.exists(), "automatic discovery is memory-only");
    let legacy_add = HarnessConfigUpdateParams {
        harness_id: agy.harness_id.clone(),
        enabled: true,
        custom_program: None,
        default_permission_mode: None,
        display_name: Some(agy.display_name.clone()),
        custom_args: Some(agy.default_args.clone()),
        source: Some(HarnessIntegrationSource::DeclarativeAcp),
    };
    let CommandResponse::HarnessConfigUpdate(item) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(legacy_add.clone()))
        .await
        .expect("legacy add")
    else {
        panic!("expected builtin config")
    };
    assert_eq!(item.source, Some(HarnessIntegrationSource::BuiltinPlugin));
    assert!(!item.removable);
    assert!(item.custom_args.is_empty());
    let persisted: Value =
        serde_json::from_slice(&fs::read(&config_file).expect("explicit add persisted"))
            .expect("persisted settings JSON");
    assert_eq!(persisted["entries"]["agy"]["source"], "builtin_plugin");
    assert!(persisted["entries"]["agy"].get("customArgs").is_none());
    let session = create_session(&mut owner, &ws, "agy", None, None).await;
    assert!(
        !send_prompt_and_collect_text(&mut owner, &session, "verify configured entry")
            .await
            .is_empty()
    );
    let dump: Value =
        serde_json::from_slice(&fs::read(args_dump).expect("actual argv")).expect("argv JSON");
    assert_eq!(dump["args"], serde_json::json!(["acp", "--configured"]));

    let explicit = HarnessConfigUpdateParams {
        enabled: false,
        display_name: Some("Owner agy".to_owned()),
        custom_args: Some(vec!["acp".to_owned(), "--owner".to_owned()]),
        source: None,
        ..legacy_add.clone()
    };
    owner
        .send_command(CommandPayload::HarnessConfigUpdate(explicit))
        .await
        .expect("explicit settings");
    let before = fs::read(&config_file).expect("config before retry");
    let CommandResponse::HarnessConfigUpdate(retried) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(legacy_add.clone()))
        .await
        .expect("legacy retry")
    else {
        panic!("expected existing builtin config")
    };
    assert!(!retried.enabled);
    assert_eq!(retried.display_name.as_deref(), Some("Owner agy"));
    assert_eq!(retried.custom_args, ["acp", "--owner"]);
    let forged = HarnessConfigUpdateParams {
        display_name: Some("Spoof".to_owned()),
        ..legacy_add.clone()
    };
    let err = owner
        .send_command(CommandPayload::HarnessConfigUpdate(forged))
        .await
        .expect_err("declarative replacement");
    assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    let CommandResponse::HarnessConfigRemove(removed) = owner
        .send_command(CommandPayload::HarnessConfigRemove(
            HarnessConfigRemoveParams {
                harness_id: "agy".to_owned(),
            },
        ))
        .await
        .expect("protected builtin remove")
    else {
        panic!("expected remove response")
    };
    assert!(!removed.removed);
    assert_eq!(fs::read(&config_file).expect("config after retry"), before);

    // ACP-083：显式 Unknown 来源及逐一篡改 legacy_add 的 custom_args、custom_program、
    // default_permission_mode、enabled=false 均返回 InvalidRequest 且配置文件字节不变。
    for bad_update in [
        HarnessConfigUpdateParams {
            source: Some(HarnessIntegrationSource::Unknown),
            ..legacy_add.clone()
        },
        HarnessConfigUpdateParams {
            custom_args: Some(vec!["acp".to_owned(), "--tampered".to_owned()]),
            ..legacy_add.clone()
        },
        HarnessConfigUpdateParams {
            custom_program: Some(tmp.sub("tampered-bin").to_string_lossy().into_owned()),
            ..legacy_add.clone()
        },
        HarnessConfigUpdateParams {
            default_permission_mode: Some("plan".to_owned()),
            ..legacy_add.clone()
        },
        HarnessConfigUpdateParams {
            enabled: false,
            ..legacy_add.clone()
        },
    ] {
        let bad_err = owner
            .send_command(CommandPayload::HarnessConfigUpdate(bad_update))
            .await
            .expect_err("ACP-083 非法来源或篡改 legacy_add 字段必须返回 InvalidRequest");
        assert_eq!(bad_err.0, ContractErrorCategory::InvalidRequest);
    }
    assert_eq!(
        fs::read(&config_file).expect("config unchanged after invalid updates"),
        before,
        "全部非法更新被拒后 harness-config.json 字节必须原封不动"
    );

    drop(owner);
    host.shutdown().await;

    // ACP-083：落盘后使用无对应可执行程序的空 PATH/空 registry 快照重开同一数据目录，
    // available_catalog 中 agy 仍保持 integrated=true 且运行配置值一致。
    let (mut cfg_reopen, _, _) = base_host_config(&tmp, "main");
    cfg_reopen.harness_registry = HarnessRegistryConfig::new();
    cfg_reopen.login_env_provider =
        Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([(
            "PATH",
            tmp.sub("empty-path-acp083").to_string_lossy().into_owned(),
        )]))));
    let host_reopen = HeadlessHost::start(cfg_reopen).expect("reopen with empty PATH");
    let mut owner_reopen = InProcessProtocolClient::connect_local_owner(&host_reopen).await;
    let reopen_list = harness_config_list(&mut owner_reopen).await;
    let agy_cat = reopen_list
        .available_catalog
        .iter()
        .find(|c| c.harness_id == "agy")
        .expect("agy in catalog after reopen");
    assert!(
        agy_cat.integrated,
        "落盘后即使空 PATH 重开，agy 在 available_catalog 仍必须保持 integrated=true"
    );
    let agy_item = reopen_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy in harnesses after reopen");
    assert!(!agy_item.enabled);
    assert_eq!(agy_item.display_name.as_deref(), Some("Owner agy"));
    assert_eq!(agy_item.custom_args, ["acp", "--owner"]);
    drop(owner_reopen);
    host_reopen.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d2_d3_empty_model_catalog_custom_model_passthrough_and_zero_override_e2e() {
    let tmp = TempTestDir::new("d2-d3-e2e");
    let codex_wire = tmp.sub("codex-wire.jsonl");
    let acp_wire = tmp.sub("acp-wire.jsonl");

    let empty_home = tmp.sub("empty-home");
    fs::create_dir_all(&empty_home).expect("mkdir empty_home");
    let (mut cfg, ws, _) = base_host_config(&tmp, "d2d3");
    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODE".to_owned(),
                    "model_list_unsupported".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    codex_wire.to_string_lossy().into_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG".to_owned(),
                    "1".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL".to_owned(),
                    "resumed-observed-only".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX".to_owned(),
                    "readOnly".to_owned(),
                ),
                (
                    "CODEX_HOME".to_owned(),
                    empty_home.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    reg.register(
        "pi",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_ACP_B03_PROFILE".to_owned(), "agy".to_owned()),
                (
                    "AURIGA_MOCK_ACP_WIRE_LOG".to_owned(),
                    acp_wire.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    cfg.harness_registry = reg;
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("CODEX_HOME", empty_home.to_string_lossy().into_owned()),
        ("USERPROFILE", empty_home.to_string_lossy().into_owned()),
        ("HOME", empty_home.to_string_lossy().into_owned()),
    ]))));
    cfg.idle_reclaim_override = Some(Duration::from_millis(1200));
    cfg.shared_server_idle_reclaim_override = Some(Duration::from_millis(1200));

    let host = HeadlessHost::start(cfg).expect("start d2d3 host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1) D3：冷态空模型名单，绝无静态假名单（models == []）。
    let list_res = harness_config_list(&mut client).await;
    let codex_cfg = list_res
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item");
    assert!(
        codex_cfg.capabilities.models.is_empty(),
        "冷态未拉取到真实模型列表前必须保持为空列表"
    );

    // 2) D2：默认全 None 创建并跑第一轮，thread/start 与 turn/start 未改项全 null/省略。
    let sid_zero = create_session(&mut client, &ws, "codex", None, None).await;
    let (_, sid_zero_resume_cursor) =
        send_prompt_and_collect_with_cursor(&mut client, &sid_zero, "turn-zero-override").await;

    // 3) D3：使用任意合法自定义模型名创建并运行（零本地白名单阻断），同时拦截非法控制字符模型名。
    let bad_model_err = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: Some("bad\nmodel".to_owned()),
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("control char in model must fail");
    assert_eq!(bad_model_err.0, ContractErrorCategory::InvalidRequest);

    let sid_custom = create_session(
        &mut client,
        &ws,
        "codex",
        Some("custom/my-model-2026"),
        None,
    )
    .await;
    let _ = send_prompt_and_collect_text(&mut client, &sid_custom, "turn-custom-create").await;

    // 4) 运行期通过 SessionConfigUpdate 切换至另一任意自定义模型名并执行一轮（Codex 与 ACP 均放行）。
    let CommandResponse::SessionConfigUpdate(updated_summary) = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid_custom.clone(),
                model: Some("custom/switched-2026".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("update custom model")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(updated_summary.session_id, sid_custom);
    assert_eq!(
        client.read_summary(&sid_custom).await.model.as_deref(),
        Some("custom/switched-2026")
    );
    let _ = send_prompt_and_collect_text(&mut client, &sid_custom, "turn-custom-updated").await;

    // 标准 ACP 同样放行任意自定义模型名并发送 session/set_model。
    let sid_acp = create_session(&mut client, &ws, "pi", None, None).await;
    let _ = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid_acp.clone(),
                model: Some("custom/acp-model-2026".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("acp custom model update");
    let _ = send_prompt_and_collect_text(&mut client, &sid_acp, "acp-turn").await;

    // 5) D2：sid_zero 空闲卸载后恢复（thread/resume 返回新观测态），次轮 turn/start 必须零回环覆写。
    wait_active_sessions_eq(&mut client, 0).await;
    assert!(
        client
            .subscribe_cursor(
                &format!("sub-resumed-{sid_zero}"),
                &sid_zero,
                Some(sid_zero_resume_cursor),
            )
            .await
            .is_none()
    );
    let _ = send_prompt_and_collect_text(&mut client, &sid_zero, "turn-after-resume").await;

    let wire_text = fs::read_to_string(&codex_wire).expect("read codex wire");
    let thread_obs: Vec<Value> = wire_text
        .lines()
        .filter_map(|l| l.strip_prefix("OBSERVED_THREAD_START_CONFIG="))
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .collect();
    assert_eq!(thread_obs.len(), 2);
    // 核对真实线缆顺序和线程身份，防止丢失绑定后另起线程也通过零覆写断言。
    let calls: Vec<Value> = wire_text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|call| {
            matches!(
                call["method"].as_str(),
                Some("thread/resume" | "turn/start")
            )
        })
        .collect();
    let [first, .., resume, last] = calls.as_slice() else {
        panic!("missing initial turn, resume or final turn");
    };
    assert_eq!(first["method"], "turn/start");
    let original = first["params"]["threadId"]
        .as_str()
        .expect("first turn thread");
    assert_eq!(resume["method"], "thread/resume");
    assert_eq!(resume["params"]["threadId"], original);
    assert_eq!(last["method"], "turn/start");
    assert_eq!(last["params"]["threadId"], original);
    assert!(thread_obs[0]["model"].is_null());
    assert!(thread_obs[0]["sandbox"].is_null());
    assert!(thread_obs[0]["approvalPolicy"].is_null());
    assert_eq!(
        thread_obs[1]["model"].as_str(),
        Some("custom/my-model-2026")
    );

    let turn_obs: Vec<Value> = wire_text
        .lines()
        .filter_map(|l| l.strip_prefix("OBSERVED_TURN_CONFIG="))
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .collect();
    assert_eq!(turn_obs.len(), 4);
    // sid_zero 首轮：全零覆写
    assert!(turn_obs[0]["model"].is_null());
    assert!(turn_obs[0]["approvalPolicy"].is_null());
    // sid_custom 首轮（创建期已随 thread/start 透传）：常规 turn/start 保持零覆写
    assert!(turn_obs[1]["model"].is_null());
    // sid_custom 切换自定义模型后的回合：仅携带改动后的自定义 model，不触碰 approvalPolicy
    assert_eq!(turn_obs[2]["model"].as_str(), Some("custom/switched-2026"));
    assert!(turn_obs[2]["approvalPolicy"].is_null());
    // sid_zero 经 thread/resume 同步观测值后的次轮：绝不回环覆写
    assert!(turn_obs[3]["model"].is_null());
    assert!(turn_obs[3]["sandboxPolicy"].is_null());
    assert!(turn_obs[3]["approvalPolicy"].is_null());

    let acp_wire_text = fs::read_to_string(&acp_wire).expect("read acp wire");
    assert!(acp_wire_text.contains("custom/acp-model-2026"));

    drop(client);
    host.shutdown().await;
}

// 生产宿主和驱动，受管协议替身。实收参数、请求和进程身份仅证明本地交互。
fn register_tiered_codex(cfg: &mut HeadlessHostConfig, wire: &Path, meta: &Path, delayed: bool) {
    // 只指定可执行文件，走生产默认入口参数解析。
    cfg.harness_registry = HarnessRegistryConfig::from_lookup(|key| {
        (key == "AURIGA_CODEX_APP_SERVER_CMD").then(|| find_mock_codex_exe().display().to_string())
    })
    .expect("Codex registry");
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("AURIGA_HOST_TEST_MOCK_CODEX", "1".to_owned()),
        ("AURIGA_MOCK_CODEX_MODE", "shared_draining_swap".to_owned()),
        ("AURIGA_MOCK_CODEX_LOG", wire.display().to_string()),
        ("AURIGA_MOCK_CODEX_META_LOG", meta.display().to_string()),
        (
            "AURIGA_MOCK_CODEX_STDIN_LOG",
            wire.with_extension("raw").display().to_string(),
        ),
        ("AURIGA_TEST_PASSTHROUGH", "hdz透传".to_owned()),
        ("AURIGA_TEST_OVERRIDE", "hdzoverride".to_owned()),
        ("AURIGA_LOCAL_IPC_ENDPOINT", "hdzinternal".to_owned()),
        (
            "AURIGA_MOCK_UNSUBSCRIBE_MODE",
            if delayed { "hang" } else { "ok" }.to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL",
            "observed-after-resume".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX",
            "readOnly".to_owned(),
        ),
    ]))));
}

fn codex_launches(meta: &Path) -> Vec<u32> {
    let log = fs::read_to_string(meta).expect("Codex launch log");
    let pids: Vec<_> = log
        .lines()
        .filter_map(|line| line.strip_prefix("PID="))
        .map(|pid| pid.parse().expect("Codex PID"))
        .collect();
    let args = log
        .lines()
        .filter_map(|line| line.strip_prefix("ARGS="))
        .map(|raw| serde_json::from_str::<Value>(raw).expect("Codex argv"))
        .collect::<Vec<_>>();
    assert_eq!(args, vec![json!(["app-server", "--stdio"]); pids.len()]);
    pids
}

fn thread_id(host: &HeadlessHost, sid: &str) -> String {
    let native = host
        .control_store()
        .get_session(sid)
        .expect("session lookup")
        .and_then(|record| record.native_session_id)
        .expect("bound native thread");
    native
        .strip_prefix("codex-thread:")
        .expect("Codex native ID")
        .to_owned()
}

fn codex_requests(wire: &Path) -> Vec<Value> {
    let raw = fs::read_to_string(wire).expect("Codex wire");
    support::parse_mock_codex_wire_log_strict(&raw, &wire.display().to_string())
        .expect("strict parse Codex wire")
        .protocol_frames
}

async fn wait_unsubscribed(wire: &Path, expected: &str) {
    let marker = format!("UNSUBSCRIBED={expected}");
    tokio::time::timeout(WAIT, async {
        while !fs::read_to_string(wire)
            .expect("wire")
            .lines()
            .any(|line| line == marker)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("expected native unsubscribe");
}

async fn wait_for_process_release(host: &HeadlessHost, pid: u32) {
    tokio::time::timeout(WAIT, async {
        while host.process_registry().is_pid_managed(pid) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("managed process did not exit");
}

// 同一次成功建连后，启动回合与注销另一根的相对顺序不固定。两者都必须在建连之后。
fn assert_codex_turn(
    calls: &[Value],
    open: Option<(&str, Value)>,
    thread: &str,
    text: &str,
    evicted: Option<&str>,
) {
    let mut requests = calls.iter().filter(|rpc| {
        !matches!(
            rpc["method"].as_str(),
            Some("initialize" | "initialized" | "model/list")
        )
    });
    let check = |rpc: &Value, method: &str, expected: &Value| {
        assert_eq!(rpc["method"], method);
        let mut body = rpc["params"].clone();
        body.as_object_mut()
            .expect("params object")
            .retain(|_, value| !value.is_null());
        assert!(
            &body == expected,
            "{method} 的线程、工作目录、输入或覆写项不符合预期"
        );
    };
    if let Some((method, body)) = open {
        check(requests.next().expect("native open"), method, &body);
    }
    let mut turn = Some(json!({"threadId": thread, "input": [{"type": "text", "text": text}]}));
    let mut target = evicted;
    for rpc in requests {
        if rpc["method"] == "thread/unsubscribe" {
            let id = target.take().expect("unexpected or duplicate eviction");
            assert_eq!(rpc["params"], json!({"threadId": id}));
        } else {
            check(
                rpc,
                "turn/start",
                &turn.take().expect("unexpected additional RPC"),
            );
        }
    }
    assert!(
        turn.is_none() && target.is_none(),
        "missing turn or eviction"
    );
}

async fn browse(
    client: &mut InProcessProtocolClient,
    subscription: &str,
    sid: &str,
    cursor: Option<StreamResumeCursor>,
    wire: &Path,
    expected_calls: usize,
) {
    client
        .send_raw(ClientFrame::Subscribe {
            subscription_id: subscription.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.to_owned(),
                resume_cursor: cursor,
            },
        })
        .await;
    // 同连接的状态请求在游标安装后处理。不能把短窗口内没收到帧当作已挂接。
    active_session_count(client).await;
    assert_eq!(codex_requests(wire).len(), expected_calls, "browse");
}

async fn leave(client: &mut InProcessProtocolClient, subscription: &str) {
    client
        .send_raw(ClientFrame::Unsubscribe {
            subscription_id: subscription.to_owned(),
        })
        .await;
    assert!(
        matches!(client.next_frame(WAIT).await, Some(ServerFrame::SubscriptionClosed {
        subscription_id, reason: SubscriptionCloseReason::Unsubscribed,
    }) if subscription_id == subscription)
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d4_d5_d7_tiered_idle_reclaim_shared_lru8_and_session_process_1800s_e2e() {
    // 1) 静态验证生产默认值常量对齐 D4 / D5 / D7。
    let tmp_def = TempTestDir::new("d4-d7-defaults");
    let (cfg_def, _, _) = base_host_config(&tmp_def, "defaults");
    assert_eq!(DEFAULT_IDLE_RECLAIM_SECONDS, 1800);
    assert_eq!(DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS, 7200);
    assert_eq!(DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY, 8);
    assert_eq!(cfg_def.policy.idle_reclaim_seconds, 1800);
    assert_eq!(
        cfg_def.shared_daemon_idle_sleep_timeout,
        SharedDaemonIdleSleepOverride::Inherit
    );
    if std::env::var_os("AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS").is_none() {
        let probe_adapter =
            HostHarnessAdapter::new(ManagedProcessRegistry::new(), HarnessRegistryConfig::new())
                .expect("driver catalog")
                .with_plugin_host_options(PluginHostOptions {
                    shared_daemon_idle_sleep_timeout: cfg_def.shared_daemon_idle_sleep_timeout,
                });
        assert_eq!(
            probe_adapter.shared_daemon_idle_sleep_timeout("codex"),
            Some(Duration::from_mins(30))
        );
    }

    let work = tmp_def.sub("shared");
    fs::create_dir(&work).unwrap();
    let control = capacity(&work, false).await;
    let managed = capacity(&work, true).await;
    assert!(control.eq(&managed), "subscription changed shared requests");
    tiered_idle().await;
}

// 同一真实工作目录，两个独立节点，不复用身份、配置或进程。
#[allow(clippy::too_many_lines)]
async fn capacity(ws_lru: &Path, managed: bool) -> Vec<(usize, Value)> {
    // 2) D4：SharedServer 热线程 LRU(8) 实测（1 个在途挂起会话 + 9 条顺序完成空闲会话，淘汰最老空闲且不误删活跃会话）。
    let tmp_lru = TempTestDir::new("d4-lru8");
    let lru_wire = tmp_lru.sub("lru-wire.jsonl");
    let lru_meta = tmp_lru.sub("lru-meta.log");
    let (mut cfg_lru, _, _) = base_host_config(&tmp_lru, "lru");
    register_tiered_codex(&mut cfg_lru, &lru_wire, &lru_meta, true);
    cfg_lru.harness_request_timeout = Duration::from_secs(2);
    let operation_timeout = cfg_lru.harness_request_timeout;
    cfg_lru.shared_server_idle_reclaim_override = Some(Duration::from_secs(60));
    cfg_lru.shared_daemon_idle_sleep_timeout =
        SharedDaemonIdleSleepOverride::After(Duration::from_secs(60));

    let ready = Ready::observe();
    let host_lru = HeadlessHost::start(cfg_lru).expect("start lru host");
    assert_eq!(
        host_lru.harness_adapter().inspect_native_lifecycle("codex"),
        auriga_harness_api::NativeLifecycle::SharedServer
    );
    let mut traffic = Traffic::start(&host_lru, &tmp_lru, managed, &ready).await;
    let mut client_lru = InProcessProtocolClient::connect_local_owner(&host_lru).await;

    // 先起 1 个保持在途运行态（带待决审批）的会话 s_busy，确保绝不被 LRU 淘汰。
    let sid_busy = create_session(&mut client_lru, ws_lru, "codex", None, None).await;
    assert!(!lru_meta.exists() && !lru_wire.exists());
    client_lru
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_busy.clone(),
            text: "hold_in_flight".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("send hold_in_flight");
    let busy_appr_id = loop {
        let frame = client_lru
            .next_frame(WAIT)
            .await
            .expect("expected busy approval card");
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_busy
            && let Some(card) = d.delta.approval_card
        {
            break card.approval_id;
        }
    };

    let cwd = canonicalize_workspace_path(ws_lru).expect("workspace");
    let start = || Some(("thread/start", json!({"cwd": cwd})));
    let busy_thread = thread_id(&host_lru, &sid_busy);
    let initial = codex_requests(&lru_wire);
    assert_codex_turn(&initial, start(), &busy_thread, "hold_in_flight", None);
    let launches = codex_launches(&lru_meta);
    let &[pid] = launches.as_slice() else {
        panic!("expected one shared process")
    };
    let child = shared::launches(&lru_meta)[0];
    shared::live(&host_lru, child);
    let mut processed = initial.len();
    let mut idle: Vec<(String, String, StreamResumeCursor)> = Vec::with_capacity(9);
    for idx in 0..9 {
        if idx == 7 {
            wait_active_sessions_eq(&mut client_lru, 8).await;
            let mut viewer = InProcessProtocolClient::connect_local_owner(&host_lru).await;
            browse(
                &mut viewer,
                "oldest",
                &idle[0].0,
                Some(idle[0].2),
                &lru_wire,
                processed,
            )
            .await;
            leave(&mut viewer, "oldest").await;
            traffic.change(&host_lru, &tmp_lru, Op::Revoke).await;
        } else if idx == 8 {
            traffic.change(&host_lru, &tmp_lru, Op::Disable).await;
        }
        let model = (idx == 3).then_some("custom/shared-test");
        let sid = create_session(&mut client_lru, ws_lru, "codex", model, None).await;
        active_session_count(&mut client_lru).await;
        assert_eq!(
            codex_requests(&lru_wire).len(),
            processed,
            "create s{}",
            idx + 1
        );
        let text = format!("lru-idle-{idx}");
        let began = Instant::now();
        let (out, cursor) = send_prompt_and_collect_with_cursor(&mut client_lru, &sid, &text).await;
        assert_eq!(extract_swap_pid(&out), pid.to_string());
        let thread = thread_id(&host_lru, &sid);
        assert!(thread != busy_thread && idle.iter().all(|(_, id, _)| *id != thread));
        let evicted = (idx >= 7).then(|| idle[idx - 7].1.as_str());
        if let Some(old) = evicted {
            wait_unsubscribed(&lru_wire, old).await;
        }
        let calls = codex_requests(&lru_wire);
        let open = if let Some(m) = model {
            Some(("thread/start", json!({"cwd":cwd,"model":m})))
        } else {
            start()
        };
        assert_codex_turn(&calls[processed..], open, &thread, &text, evicted);
        processed = calls.len();
        if idx == 7 {
            // 替身已收到 s1 的注销，延迟 10 秒回复。在生产注销租约到期前完成一次短查询。
            client_lru
                .send_command(CommandPayload::ExternalSessionsList(
                    ExternalSessionsListParams {
                        harness_id: "codex".to_owned(),
                        workspace_path: ws_lru.display().to_string(),
                        cursor: None,
                    },
                ))
                .await
                .expect("list while unsubscribe is pending");
            assert!(began.elapsed() < operation_timeout, "查询未与注销租约重叠");
            let calls = codex_requests(&lru_wire);
            assert_eq!(calls.len(), processed + 1);
            assert_eq!(calls[processed]["method"], "thread/list");
            processed = calls.len();
        }
        traffic.completed(&host_lru, &tmp_lru).await;
        eprintln!(
            "DREG-006 managed={managed} session={} evicted={} confirmed={} elapsed_ms={}",
            idx + 1,
            idx.saturating_sub(6),
            traffic.count(),
            began.elapsed().as_millis()
        );
        idle.push((sid, thread, cursor));
    }
    for op in [Op::Enable, Op::Grant] {
        traffic.change(&host_lru, &tmp_lru, op).await;
    }
    wait_active_sessions_eq(&mut client_lru, 8).await;
    assert!(live_os_process_ids().expect("live pids").contains(&pid));
    // 查看 s1 和仍热的 s3，逐次退订。再通过断连释放一次纯只读执行体。
    let mut reader = InProcessProtocolClient::connect_local_owner(&host_lru).await;
    let (s1, first_thread, first_cursor) = &idle[0];
    let (s3, oldest_thread, oldest_cursor) = &idle[2];
    browse(&mut reader, "cold", s1, None, &lru_wire, processed).await;
    browse(
        &mut reader,
        "hot",
        s3,
        Some(*oldest_cursor),
        &lru_wire,
        processed,
    )
    .await;
    for sub in ["hot", "cold"] {
        leave(&mut reader, sub).await;
        assert_eq!(
            codex_requests(&lru_wire).len(),
            processed,
            "unsubscribe {sub}"
        );
    }
    wait_active_sessions_eq(&mut client_lru, 8).await;
    browse(
        &mut reader,
        "disconnect",
        s1,
        Some(*first_cursor),
        &lru_wire,
        processed,
    )
    .await;
    assert_eq!(active_session_count(&mut reader).await, 9);
    drop(reader);
    wait_active_sessions_eq(&mut client_lru, 8).await;
    assert_eq!(codex_requests(&lru_wire).len(), processed, "disconnect");

    browse(
        &mut client_lru,
        "wake",
        s1,
        Some(*first_cursor),
        &lru_wire,
        processed,
    )
    .await;
    let (out, next) =
        send_prompt_and_collect_with_cursor(&mut client_lru, s1, "wake-after-lru").await;
    assert_eq!(next.generation, first_cursor.generation);
    assert!(next.last_event_seq > first_cursor.last_event_seq);
    assert_eq!(extract_swap_pid(&out), pid.to_string());
    wait_unsubscribed(&lru_wire, oldest_thread).await;
    let calls = codex_requests(&lru_wire);
    assert_codex_turn(
        &calls[processed..],
        Some((
            "thread/resume",
            json!({"threadId": first_thread, "cwd": cwd}),
        )),
        first_thread,
        "wake-after-lru",
        Some(oldest_thread),
    );
    let CommandResponse::SessionList(list) = client_lru
        .send_command(CommandPayload::SessionList(SessionListParams::default()))
        .await
        .expect("session list")
    else {
        panic!("expected session list")
    };
    traffic.completed(&host_lru, &tmp_lru).await;
    let resumed = list
        .sessions
        .iter()
        .find(|s| s.session_id == *s1)
        .expect("s1");
    assert_eq!(resumed.model.as_deref(), Some("observed-after-resume"));
    assert_eq!(resumed.permission_mode.as_deref(), Some("read-only"));

    let (s4, healthy, _) = &idle[3];
    let out = send_prompt_and_collect_text(&mut client_lru, s4, "healthy").await;
    assert_eq!(extract_swap_pid(&out), pid.to_string());
    assert_codex_turn(
        &codex_requests(&lru_wire)[calls.len()..],
        None,
        healthy,
        "healthy",
        None,
    );

    traffic.completed(&host_lru, &tmp_lru).await;
    // 释放 s_busy 审批并正常完结。
    let decided = client_lru
        .approval_decide(
            &sid_busy,
            &busy_appr_id,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("decide busy");
    assert!(decided.applied);
    loop {
        let frame = client_lru.next_frame(WAIT).await.expect("busy turn end");
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_busy
            && d.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }
    traffic.completed(&host_lru, &tmp_lru).await;
    assert_eq!(traffic.count(), if managed { 10 } else { 0 });
    assert_eq!(codex_launches(&lru_meta), [pid]);
    shared::live(&host_lru, child);
    let requests = shared::checked_calls(&lru_meta, &lru_wire, true);
    drop((traffic, client_lru));
    host_lru.shutdown().await;
    assert!(
        !live_os_process_ids()
            .expect("after LRU shutdown")
            .contains(&pid)
    );

    shared::reaped(&host_lru, &[child]);
    requests
}

#[allow(clippy::too_many_lines)]
async fn tiered_idle() {
    // 3) D7 + D5：同宿主内 SessionProcess 先卸载（250ms），SharedServer 延后卸载（2500ms），全空置后守护休眠（350ms）。
    let tmp_diff = TempTestDir::new("d7-tiered-diff");
    let diff_wire = tmp_diff.sub("diff-wire.jsonl");
    let diff_meta = tmp_diff.sub("diff-meta.log");
    let acp_dump = tmp_diff.sub("acp-argv.json");
    let (mut cfg_diff, ws_diff, _) = base_host_config(&tmp_diff, "diff");
    register_tiered_codex(&mut cfg_diff, &diff_wire, &diff_meta, false);
    cfg_diff.harness_registry.register(
        "mock",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_ENV_DUMP_FILE".to_owned(),
                    acp_dump.display().to_string(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    cfg_diff.idle_reclaim_override = Some(Duration::from_millis(250));
    cfg_diff.shared_server_idle_reclaim_override = Some(Duration::from_millis(2500));
    cfg_diff.shared_daemon_idle_sleep_timeout =
        SharedDaemonIdleSleepOverride::After(Duration::from_millis(350));

    let host_diff = HeadlessHost::start(cfg_diff).expect("start diff host");
    let mut client_diff = InProcessProtocolClient::connect_local_owner(&host_diff).await;
    let sid_codex = create_session(&mut client_diff, &ws_diff, "codex", None, None).await;
    let started = Instant::now();
    let (reply, codex_diff_cursor) =
        send_prompt_and_collect_with_cursor(&mut client_diff, &sid_codex, "codex-diff").await;
    let original = thread_id(&host_diff, &sid_codex);
    let old_pid = extract_swap_pid(&reply)
        .parse::<u32>()
        .expect("original PID");
    assert_eq!(codex_launches(&diff_meta), [old_pid]);
    let cwd = canonicalize_workspace_path(&ws_diff).expect("workspace");
    let first_turn = codex_requests(&diff_wire);
    assert_codex_turn(
        &first_turn,
        Some(("thread/start", json!({"cwd": cwd}))),
        &original,
        "codex-diff",
        None,
    );
    let sid_acp = create_session(&mut client_diff, &ws_diff, "mock", None, None).await;
    let _ = send_prompt_and_collect_text(&mut client_diff, &sid_acp, "acp-diff").await;
    let acp: Value =
        serde_json::from_slice(&fs::read(acp_dump).expect("ACP launch")).expect("ACP argv");
    assert_eq!(acp["args"], json!([]));
    let acp_pid = u32::try_from(acp["pid"].as_u64().expect("ACP PID")).expect("valid pid");

    // 先验证独立进程已退出，而共享线程仍在。
    wait_active_sessions_eq(&mut client_diff, 1).await;
    wait_for_process_release(&host_diff, acp_pid).await;
    assert!(host_diff.process_registry().is_pid_managed(old_pid));
    assert_eq!(codex_requests(&diff_wire).len(), first_turn.len());

    // 共享线程只注销一次，随后才进入守护空置期。
    wait_unsubscribed(&diff_wire, &original).await;
    assert!(host_diff.process_registry().is_pid_managed(old_pid));
    wait_active_sessions_eq(&mut client_diff, 0).await;
    wait_for_process_release(&host_diff, old_pid).await;
    assert!(started.elapsed() >= Duration::from_millis(2500 + 350));
    let live = live_os_process_ids().expect("after idle sleep");
    assert!(!live.contains(&old_pid) && !live.contains(&acp_pid));
    assert!(
        !live
            .iter()
            .any(|&id| host_diff.process_registry().is_pid_managed(id))
    );
    let asleep = codex_requests(&diff_wire);
    assert_eq!(asleep.len(), first_turn.len() + 1);
    assert_eq!(asleep[first_turn.len()]["method"], "thread/unsubscribe");
    assert_eq!(
        asleep[first_turn.len()]["params"],
        json!({"threadId": original})
    );

    browse(
        &mut client_diff,
        "sleep-wake",
        &sid_codex,
        Some(codex_diff_cursor),
        &diff_wire,
        asleep.len(),
    )
    .await;
    assert_eq!(codex_launches(&diff_meta), [old_pid]);
    let (reply, resumed) =
        send_prompt_and_collect_with_cursor(&mut client_diff, &sid_codex, "after-sleep-resume")
            .await;
    assert_eq!(resumed.generation, codex_diff_cursor.generation);
    assert!(resumed.last_event_seq > codex_diff_cursor.last_event_seq);
    let new_pid = extract_swap_pid(&reply)
        .parse::<u32>()
        .expect("resumed PID");
    assert_eq!(codex_launches(&diff_meta), [old_pid, new_pid]);
    assert!(host_diff.process_registry().is_pid_managed(new_pid));
    assert_codex_turn(
        &codex_requests(&diff_wire)[asleep.len()..],
        Some(("thread/resume", json!({"threadId": original, "cwd": cwd}))),
        &original,
        "after-sleep-resume",
        None,
    );
    drop(client_diff);
    host_diff.shutdown().await;
    assert!(
        !live_os_process_ids()
            .expect("after tiered shutdown")
            .contains(&new_pid)
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d8_idle_soft_warning_resubscribe_mid_turn_clear_and_zero_transcript_e2e() {
    let tmp_def = TempTestDir::new("d8-default");
    let (cfg_def, _, _) = base_host_config(&tmp_def, "def");
    assert_eq!(cfg_def.harness_turn_idle_timeout, Duration::from_secs(600));
    assert_eq!(DEFAULT_TURN_IDLE_TIMEOUT, Duration::from_secs(600));

    let tmp = TempTestDir::new("d8-soft-warning");
    let gate_dir = tmp.sub("gates");
    fs::create_dir_all(&gate_dir).expect("mkdir gate_dir");
    let (mut cfg, ws, _) = base_host_config(&tmp, "d8");
    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "mock",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_ACP_GATE_DIR".to_owned(),
                    gate_dir.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    receipts::register(&mut reg, &tmp);
    cfg.harness_registry = reg;
    cfg.harness_turn_idle_timeout = Duration::from_millis(200);

    let control_path = cfg.paths.control_db.clone();
    let host = HeadlessHost::start(cfg.clone()).expect("start d8 host");
    let mut client_a = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_session(&mut client_a, &ws, "mock", None, None).await;
    assert!(matches!(
        client_a
            .subscribe_watch("watch-a", WatchTopic::SessionsSummary)
            .await,
        Some(ServerFrame::WatchUpdate { .. })
    ));
    client_a
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "d8-mid-turn-resume-gate".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("send d8-mid-turn-resume-gate");

    // 1) 等待超过 200ms 静默，确认客户端 A 收到 idle_warning: Some(...)，同时收存首段 StreamDelta 文本。
    let mut collected = String::new();
    let deadline = Instant::now() + WAIT;
    let mut warned = false;
    while Instant::now() < deadline {
        let Some(frame) = client_a.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        match frame {
            ServerFrame::StreamDelta { frame: d, .. } if d.stream_id == sid => {
                if let Some(t) = d.delta.text_delta {
                    collected.push_str(&t);
                }
            }
            ServerFrame::WatchUpdate {
                state: WatchState::SessionsSummary(sessions),
                ..
            } if sessions
                .iter()
                .any(|s| s.session_id == sid && s.idle_warning.is_some()) =>
            {
                warned = true;
                break;
            }
            _ => {}
        }
    }
    assert!(warned, "静默超期后必须发射内存态 idle_warning");

    // 2) 新连接客户端 B 订阅 WatchTopic::SessionsSummary，必须立即可见保活的 idle_warning（且受管进程仍存活）。
    let mut client_b = InProcessProtocolClient::connect_local_owner(&host).await;
    let first_b = client_b
        .subscribe_watch("watch-b", WatchTopic::SessionsSummary)
        .await
        .expect("initial watch snapshot for client_b");
    let ServerFrame::WatchUpdate {
        state: WatchState::SessionsSummary(sessions),
        revision,
        subscription_id,
    } = first_b
    else {
        panic!("expected SessionsSummary for client_b");
    };
    assert_eq!(subscription_id, "watch-b");
    eprintln!("DREG-007 watch initial_revision={revision}");
    let row_b = sessions
        .iter()
        .find(|s| s.session_id == sid)
        .expect("client_b sees session");
    assert!(
        row_b.idle_warning.is_some(),
        "新订阅/重连必须即时保留内存态 idle_warning"
    );
    let live_pids = live_os_process_ids().expect("live pids");
    assert!(
        live_pids
            .iter()
            .any(|&pid| host.process_registry().is_pid_managed(pid)),
        "静默软提示期间绝不可强杀健康 ACP 子进程"
    );

    assert_ne!(row_b.title.as_deref(), Some("receipt-title-b"));
    let first = receipts::rename_while_idle(&host, &sid, &mut client_b, revision).await;
    let rename = |t: &str| receipts::rename(&sid, t);

    // 3) 校验 transcript.db 零软提示落库。
    let ts = host.transcript_store().expect("transcript store");
    let snap = ts.recovery_snapshot(&sid).expect("recovery snapshot");
    assert!(snap.is_dirty);

    // 4) 放行第二段流式输出（回合尚未结束），验证 idle_warning 立即清退。
    fs::write(gate_dir.join("emit-second-chunk"), b"1").expect("release emit-second-chunk");
    let clear_deadline = Instant::now() + WAIT;
    let mut cleared = false;
    while Instant::now() < clear_deadline {
        let Some(frame) = client_b.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(sessions),
            ..
        } = frame
            && let Some(row) = sessions.iter().find(|s| s.session_id == sid)
            && row.idle_warning.is_none()
        {
            assert!(row.is_running);
            cleared = true;
            break;
        }
    }
    assert!(cleared, "中途恢复新流式输出必须立即清退 idle_warning");

    // 5) 放行结束回合，校验收齐两段输出且 transcript.db 全文无任何软提示字样。
    fs::write(gate_dir.join("finish-turn"), b"1").expect("release finish-turn");
    let end_deadline = Instant::now() + WAIT;
    while Instant::now() < end_deadline {
        let Some(frame) = client_a.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(t) = d.delta.text_delta {
                collected.push_str(&t);
            }
            if d.delta.item_key.ends_with(":turn_end") {
                break;
            }
        }
    }
    assert!(collected.contains("d8-first-chunk|"));
    assert!(collected.contains("d8-second-chunk"));

    let history = ts
        .query_turns_page_scoped(
            &sid,
            snap.watermark.expect("watermark").generation,
            None,
            TurnPageDirection::BackwardFromLatest,
            None,
            20,
        )
        .expect("query history");
    let history_dbg = format!("{history:?}");
    assert!(!history_dbg.contains("idleWarning"));
    assert!(!history_dbg.contains("idle_warning"));

    let configs = receipts::configure_twice(&host, &ws, &sid).await;
    drop(client_b);
    drop(client_a);
    host.shutdown().await;
    let config_wire = fs::read(tmp.sub("config-wire")).unwrap();
    let commands = std::str::from_utf8(&config_wire).unwrap();
    assert_eq!(commands.matches("RPC:session/set_mode:").count(), 2);
    {
        let db = rusqlite::Connection::open_with_flags(
            &control_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let (total, polluted): (i64, i64) = db.query_row(
            "SELECT count(*), sum(payload LIKE '%idleWarning%' OR payload LIKE '%triggeredAtMs%' OR payload LIKE '%receipt-title-%') FROM command_idempotency",
            [], |row| Ok((row.get(0)?,row.get(1)?))).unwrap();
        assert!(total >= 4);
        receipts::rows(&db, &sid, &configs);
        assert_eq!(polluted, 0, "real-time state leaked into command receipts");
    }
    {
        let db = rusqlite::Connection::open(&control_path).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE command_idempotency SET payload=?1 WHERE request_id='corrupt-rename'",
                [r#"{"SessionRename":{"session_id":"PRIVATE-other"}}"#]
            )
            .unwrap(),
            1
        );
    }
    let host = HeadlessHost::start(cfg).expect("restart d8 host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    assert_eq!(
        first,
        client
            .send_command_with_id("idle-rename", rename("receipt-title-b"))
            .await
            .unwrap()
    );
    for (title, expected) in [
        (
            "receipt-title-c",
            auriga_protocol::ContractErrorCategory::ReceiptUnavailable,
        ),
        (
            "changed",
            auriga_protocol::ContractErrorCategory::InvalidRequest,
        ),
    ] {
        let (category, message) = client
            .send_command_with_id("corrupt-rename", rename(title))
            .await
            .unwrap_err();
        assert_eq!(category, expected);
        assert!(!message.contains("PRIVATE-other"));
    }
    receipts::repeated(&mut client, &sid, &configs).await;
    let snapshot = client
        .subscribe_watch("after-restart", WatchTopic::SessionsSummary)
        .await
        .unwrap();
    assert!(
        matches!(snapshot, ServerFrame::WatchUpdate {state: WatchState::SessionsSummary(rows),..}
        if rows.iter().any(|row| row.session_id == sid && row.title.as_deref() == Some("receipt-title-c") && row.idle_warning.is_none()))
    );
    receipts::verify_native(&mut client, &tmp, &configs, &config_wire).await;
    drop(client);
    host.shutdown().await;
}

async fn assert_saved_driver(client: &mut InProcessProtocolClient, expected: &Path) {
    let list = harness_config_list(client).await;
    let codex = list
        .harnesses
        .iter()
        .find(|entry| entry.harness_id == "codex")
        .expect("codex");
    assert_eq!(
        codex.custom_program.as_deref().map(Path::new),
        Some(expected)
    );
}

#[tokio::test]
async fn daem_040_failed_launch_preserves_new_config_and_inflight_turn() {
    verify_generation_swap(true).await;
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct SwapPidWireStats {
    file_count: usize,
    total_lines: usize,
    protocol_frames: usize,
    diagnostics: usize,
    thread_start: usize,
    turn_start: usize,
}

fn verify_swap_wire_dir(swap_wire_dir: &Path) -> BTreeMap<String, SwapPidWireStats> {
    let mut wire_files: Vec<PathBuf> = fs::read_dir(swap_wire_dir)
        .expect("read swap-wire-logs dir")
        .map(|entry| entry.expect("wire dir entry").path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jsonl"))
        .collect();
    wire_files.sort();

    let mut per_pid: BTreeMap<String, SwapPidWireStats> = BTreeMap::new();
    for wire_file in &wire_files {
        let file_name = wire_file
            .file_name()
            .and_then(|name| name.to_str())
            .expect("wire file name");
        let file_pid = file_name
            .strip_prefix("wire-pid-")
            .and_then(|rest| rest.split('-').next())
            .expect("wire file pid prefix")
            .to_owned();

        let swap_wire_text = fs::read_to_string(wire_file).expect("read swap-wire");
        let parsed = support::parse_mock_codex_wire_log_strict(&swap_wire_text, file_name)
            .unwrap_or_else(|err| panic!("换代线缆日志严格校验失败：{err}"));
        assert!(
            !parsed.protocol_frames.is_empty(),
            "单进程独占线缆日志 {file_name} 必须包含合法 JSON 协议帧"
        );

        let mut file_thread_start = 0usize;
        let mut file_turn_start = 0usize;
        for frame in &parsed.protocol_frames {
            match frame["method"].as_str() {
                Some("thread/start") => {
                    file_thread_start += 1;
                    let params = &frame["params"];
                    assert!(
                        params.get("model").is_none_or(Value::is_null),
                        "常规 thread/start 不可隐式覆写 model：{params}"
                    );
                    assert!(
                        params.get("approvalPolicy").is_none_or(Value::is_null),
                        "常规 thread/start 不可隐式覆写 approvalPolicy：{params}"
                    );
                    assert!(
                        params.get("sandbox").is_none_or(Value::is_null),
                        "常规 thread/start 不可隐式覆写 sandbox：{params}"
                    );
                }
                Some("turn/start") => {
                    file_turn_start += 1;
                    let params = &frame["params"];
                    assert!(
                        params.get("model").is_none_or(Value::is_null),
                        "常规 turn/start 不可隐式覆写 model：{params}"
                    );
                    assert!(
                        params.get("effort").is_none_or(Value::is_null),
                        "常规 turn/start 不可隐式覆写 effort：{params}"
                    );
                    assert!(
                        params.get("approvalPolicy").is_none_or(Value::is_null),
                        "常规 turn/start 不可隐式覆写 approvalPolicy：{params}"
                    );
                    assert!(
                        params.get("sandboxPolicy").is_none_or(Value::is_null),
                        "常规 turn/start 不可隐式覆写 sandboxPolicy：{params}"
                    );
                }
                _ => {}
            }
        }

        let entry = per_pid.entry(file_pid).or_default();
        entry.file_count += 1;
        entry.total_lines += parsed.total_lines;
        entry.protocol_frames += parsed.protocol_frames.len();
        entry.diagnostics += parsed.diagnostics.len();
        entry.thread_start += file_thread_start;
        entry.turn_start += file_turn_start;
    }
    per_pid
}

#[allow(clippy::too_many_lines)]
async fn verify_generation_swap(reject_start: bool) {
    // 1) 白名单平滑换代：改 displayName / defaultPermissionMode 零重启，改 custom_program 触发 Draining 换代。
    // 两代共享守护进程并存期间，各自向按进程独占的 `AURIGA_MOCK_CODEX_LOG_DIR` 写独立 JSONL 文件，
    // 物理消除跨进程追加同一日志的行粘连并完整保留两代驱动全部线缆证据。
    let tmp_swap = TempTestDir::new("d9-whitelist-swap");
    let swap_wire_dir = tmp_swap.sub("swap-wire-logs");
    fs::create_dir_all(&swap_wire_dir).expect("create swap-wire-logs dir");
    let gen2_exe = tmp_swap.sub(if cfg!(windows) {
        "mock-codex-gen2.exe"
    } else {
        "mock-codex-gen2"
    });
    fs::copy(find_mock_codex_exe(), &gen2_exe).expect("copy mock_codex_app_server for gen2");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&gen2_exe).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&gen2_exe, perms).expect("chmod");
    }

    let (mut cfg_swap, ws_swap, _) = base_host_config(&tmp_swap, "swap");
    let mut reg_swap = HarnessRegistryConfig::new();
    reg_swap.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODE".to_owned(),
                    "shared_draining_swap".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_LOG_DIR".to_owned(),
                    swap_wire_dir.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    cfg_swap.harness_registry = reg_swap.clone();
    let config_file = cfg_swap.paths.data_dir.join("harness-config.json");
    let marker = gen2_exe.with_extension("reject-start");
    let host_swap = HeadlessHost::start(cfg_swap).expect("start swap host");
    let mut client_swap = InProcessProtocolClient::connect_local_owner(&host_swap).await;

    let sid_1 = create_session(&mut client_swap, &ws_swap, "codex", None, None).await;
    let out_1 = send_prompt_and_collect_text(&mut client_swap, &sid_1, "turn-gen1").await;
    let pid_1 = extract_swap_pid(&out_1);

    // 非白名单变更：仅改 display_name 与 default_permission_mode，绝不重启共享守护。
    client_swap
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("read-only".to_owned()),
                display_name: Some("Codex Renamed".to_owned()),
                custom_args: None,
                source: Some(HarnessIntegrationSource::BuiltinPlugin),
            },
        ))
        .await
        .expect("non-whitelist update");
    let sid_same = create_session(&mut client_swap, &ws_swap, "codex", None, None).await;
    let out_same = send_prompt_and_collect_text(&mut client_swap, &sid_same, "turn-same").await;
    let pid_same = extract_swap_pid(&out_same);
    assert_eq!(pid_same, pid_1, "非白名单变更绝不可踢掉共享守护");

    // 挂起一个旧代在途回合，随后通过白名单字段 custom_program 触发 Draining 换代。
    client_swap
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_1.clone(),
            text: "hold_in_flight".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("hold gen1");
    let hold_appr_id = loop {
        let frame = client_swap.next_frame(WAIT).await.expect("hold appr");
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_1
            && let Some(card) = d.delta.approval_card
        {
            break card.approval_id;
        }
    };

    client_swap
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: Some(gen2_exe.to_string_lossy().into_owned()),
                default_permission_mode: Some("read-only".to_owned()),
                display_name: Some("Codex Renamed".to_owned()),
                custom_args: None,
                source: Some(HarnessIntegrationSource::BuiltinPlugin),
            },
        ))
        .await
        .expect("whitelist custom_program update");

    let persisted = fs::read(&config_file).expect("saved config");
    if reject_start {
        fs::write(&marker, b"pending").expect("arm failure");
    }

    // 新会话（独立工作区）应立即切入新代 PID；旧代在途审批释放后正常完成。
    let ws_swap_gen2 = tmp_swap.sub("swap-ws-gen2");
    fs::create_dir_all(&ws_swap_gen2).expect("mkdir ws_swap_gen2");
    let mut pid_2_opt: Option<String> = None;
    if reject_start {
        use auriga_node::test_support::harness::{HarnessLaunchSpec, HarnessPort};
        let failed = host_swap
            .harness_adapter()
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".into(),
                workspace_path: ws_swap_gen2.display().to_string(),
                root_session_id: None,
            })
            .await;
        assert!(failed.is_err(), "new instance must report failed handshake");
        let args: Vec<String> = serde_json::from_slice(&fs::read(&marker).expect("observed"))
            .expect("new executable launched");
        assert_eq!(args, ["app-server", "--stdio"]);
        assert_eq!(
            fs::read(&config_file).expect("read after failure"),
            persisted
        );
        assert_saved_driver(&mut client_swap, &gen2_exe).await;
    } else {
        let sid_2 = create_session(&mut client_swap, &ws_swap_gen2, "codex", None, None).await;
        let out_2 = send_prompt_and_collect_text(&mut client_swap, &sid_2, "turn-gen2").await;
        let pid_2 = extract_swap_pid(&out_2);
        assert_ne!(pid_2, pid_1, "白名单换代后新会话必须切入新代共享守护 PID");
        pid_2_opt = Some(pid_2);
    }
    let decided = client_swap
        .approval_decide(
            &sid_1,
            &hold_appr_id,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("finish gen1 inflight");
    assert!(decided.applied);
    loop {
        let frame = client_swap.next_frame(WAIT).await.expect("gen1 turn_end");
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_1
            && d.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }

    drop(client_swap);
    host_swap.shutdown().await;

    // DAEM-040 / EX-26 核对：逐个读取按进程隔离的线缆日志，严禁筛选跳过任何行，
    // 严格区分协议记录与合法诊断记录并拒绝坏前缀、ERROR_* 与 JSON 粘行；
    // 核实常规 thread/start 与 turn/start 未改字段均为 null/省略（零隐式覆写）。
    let per_pid_stats = verify_swap_wire_dir(&swap_wire_dir);
    let gen1 = per_pid_stats
        .get(&pid_1)
        .copied()
        .unwrap_or_else(|| panic!("必须保留旧代 PID={pid_1} 线缆日志，实际：{per_pid_stats:?}"));
    assert!(
        gen1.thread_start >= 1 && gen1.turn_start >= 2,
        "旧代 PID={pid_1} 必须保留完整 thread/start 与 turn/start，实际：{gen1:?}"
    );
    let total_thread_start: usize = per_pid_stats.values().map(|s| s.thread_start).sum();
    let total_turn_start: usize = per_pid_stats.values().map(|s| s.turn_start).sum();

    if let Some(pid_2) = pid_2_opt.as_deref() {
        assert!(
            per_pid_stats.len() >= 2,
            "平滑换代目录应保留至少两代按进程隔离的完整线缆日志，实际：{per_pid_stats:?}"
        );
        let gen2 = per_pid_stats.get(pid_2).copied().unwrap_or_else(|| {
            panic!("必须保留新代 PID={pid_2} 线缆日志，实际：{per_pid_stats:?}")
        });
        assert!(
            gen2.thread_start >= 1 && gen2.turn_start >= 1,
            "新代 PID={pid_2} 必须保留完整 thread/start 与 turn/start，实际：{gen2:?}"
        );
        assert!(
            total_thread_start >= 2,
            "两代合计应记录至少两次 thread/start"
        );
        assert!(total_turn_start >= 3, "两代合计应记录至少三次 turn/start");
    } else {
        // 新代驱动拒绝启动时的明确负向断言：除旧代 pid_1 外，严禁产生任何新代协议日志文件或协议帧。
        let observed_pids: Vec<&str> = per_pid_stats.keys().map(String::as_str).collect();
        assert_eq!(
            observed_pids,
            vec![pid_1.as_str()],
            "新代驱动拒绝启动时不得产生任何新代协议日志，实际 PID 集合：{per_pid_stats:?}"
        );
        let other_pid_protocol_frames: usize = per_pid_stats
            .iter()
            .filter(|(pid, _)| pid.as_str() != pid_1.as_str())
            .map(|(_, stats)| stats.protocol_frames)
            .sum();
        assert_eq!(
            other_pid_protocol_frames, 0,
            "新代驱动拒绝启动时新代协议记录条数必须为 0"
        );
        assert_eq!(gen1.file_count, 1, "拒启阶段应仅存在旧代 1 份独占线缆文件");
        assert!(
            total_thread_start >= 1,
            "应记录至少一次旧代 Codex thread/start"
        );
        assert!(total_turn_start >= 2, "应记录至少两次旧代 Codex turn/start");
    }

    if reject_start {
        let started = gen2_exe.with_extension("started");
        assert!(!started.exists());
        fs::remove_file(marker).expect("repair driver");
        let (mut cfg, _, _) = base_host_config(&tmp_swap, "swap");
        cfg.harness_registry = reg_swap;
        let host = HeadlessHost::start(cfg).expect("restart");
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        assert_saved_driver(&mut client, &gen2_exe).await;
        assert_eq!(
            fs::read(&config_file).expect("read after restart"),
            persisted
        );
        // 替身按进程从 1 分配线程 ID，换工作区避免与旧代首条记录冲突。
        let sid = create_session(&mut client, &ws_swap_gen2, "codex", None, None).await;
        let text = send_prompt_and_collect_text(&mut client, &sid, "turn-after-restart").await;
        let args: Vec<String> =
            serde_json::from_slice(&fs::read(started).expect("gen2 started")).expect("actual argv");
        assert_eq!(args, ["app-server", "--stdio"]);
        let pid_after_restart = extract_swap_pid(&text);
        assert_ne!(pid_after_restart, pid_1);
        drop(client);
        host.shutdown().await;

        // 修复并重启后，再次严格校验目录全部日志：确认新代 PID 产出合法协议帧且零隐式覆写。
        let post_restart_stats = verify_swap_wire_dir(&swap_wire_dir);
        let gen2_after = post_restart_stats
            .get(&pid_after_restart)
            .copied()
            .unwrap_or_else(|| {
                panic!(
                    "移除拒启标记重启后必须产生新代 PID={pid_after_restart} 协议日志，实际：{post_restart_stats:?}"
                )
            });
        assert!(
            gen2_after.thread_start >= 1 && gen2_after.turn_start >= 1,
            "修复重启后新代 PID={pid_after_restart} 必须包含完整 thread/start 与 turn/start，实际：{gen2_after:?}"
        );

        // DAEM-040 核对：声明式内置 agy 仅收 ["acp"]、常规 session/new 与 session/prompt 零覆写，
        // 且服务端返回的观察值（非默认 model/mode）绝不回写到后续请求。
        verify_daem_040_agy_entry_and_zero_override(&tmp_swap).await;
    }
}

async fn verify_daem_040_agy_entry_and_zero_override(tmp: &TempTestDir) {
    let agy_dump = tmp.sub("daem040-agy-env.json");
    let agy_wire = tmp.sub("daem040-agy-wire.jsonl");
    let agy_extra = tmp.sub("daem040-agy-extra.json");
    fs::write(
        &agy_extra,
        r#"{"models":{"availableModels":["obs-model-1"],"currentModelId":"obs-model-1"},"modes":{"availableModes":[{"id":"plan","name":"Plan"}],"currentModeId":"plan"}}"#,
    )
    .expect("write agy extra");
    let (mut cfg_agy, ws_agy, _) = base_host_config(tmp, "agy-daem040");
    let mock_acp_str = find_mock_acp_exe().to_string_lossy().into_owned();
    cfg_agy.harness_registry = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some(mock_acp_str.clone()),
        _ => None,
    })
    .expect("agy catalog");
    cfg_agy.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
        (
            "AURIGA_MOCK_ENV_DUMP_FILE",
            agy_dump.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ACP_WIRE_LOG",
            agy_wire.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ACP_NEW_EXTRA_FILE",
            agy_extra.to_string_lossy().into_owned(),
        ),
    ]))));
    let host_agy = HeadlessHost::start(cfg_agy).expect("start agy host");
    let mut client_agy = InProcessProtocolClient::connect_local_owner(&host_agy).await;
    let sid = create_session(&mut client_agy, &ws_agy, "agy", None, None).await;
    let reply1 = send_prompt_and_collect_text(&mut client_agy, &sid, "agy-turn-1").await;
    assert!(!reply1.is_empty());
    let reply2 = send_prompt_and_collect_text(&mut client_agy, &sid, "agy-turn-2").await;
    assert!(!reply2.is_empty());
    drop(client_agy);
    host_agy.shutdown().await;

    let dump_val: Value =
        serde_json::from_slice(&fs::read(&agy_dump).expect("read agy dump")).expect("parse dump");
    let argv: Vec<String> = dump_val["args"]
        .as_array()
        .expect("agy args array")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    assert_eq!(argv, vec!["acp"], "内置 agy 实收参数必须严格仅为 [\"acp\"]");

    let wire_text = fs::read_to_string(&agy_wire).expect("read agy wire");
    let mut saw_new = false;
    let mut prompt_count = 0usize;
    for line in wire_text.lines().filter(|l| !l.trim().is_empty()) {
        let Some(rest) = line.strip_prefix("RPC:") else {
            continue;
        };
        let Some((method, params_raw)) = rest.split_once(':') else {
            continue;
        };
        let params: Value = serde_json::from_str(params_raw).expect("parse agy wire params");
        assert_ne!(
            method, "session/set_model",
            "常规会话不得因观察值回写 session/set_model"
        );
        assert_ne!(
            method, "session/set_mode",
            "常规会话不得因观察值回写 session/set_mode"
        );
        if method == "session/new" {
            saw_new = true;
            assert!(
                params.get("model").is_none_or(Value::is_null)
                    && params.get("mode").is_none_or(Value::is_null),
                "常规 session/new 不可注入 model/mode 覆写：{params}"
            );
        } else if method == "session/prompt" {
            prompt_count += 1;
            assert!(
                params.get("model").is_none_or(Value::is_null)
                    && params.get("mode").is_none_or(Value::is_null),
                "常规 session/prompt 不可回写观察值：{params}"
            );
        }
    }
    assert!(saw_new, "agy 必须记录 session/new");
    assert!(prompt_count >= 2, "agy 必须记录两次常规 session/prompt");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_103_concurrent_config_updates_and_three_column_matrix_e2e() {
    // ACP-103 并发提交 A、B 两个不同更新，验证三列结果（文件保存、运行库应用、实例启动）
    // 及后提交的 B 不被 A 的迟到通知或完成顺序覆盖，重启后仍读回 B。
    let tmp = TempTestDir::new("acp103-concurrent-ab");
    let exe_a = tmp.sub(if cfg!(windows) {
        "mock-acp-a.exe"
    } else {
        "mock-acp-a"
    });
    let exe_b = tmp.sub(if cfg!(windows) {
        "mock-acp-b.exe"
    } else {
        "mock-acp-b"
    });
    fs::copy(find_mock_acp_exe(), &exe_a).expect("copy exe_a");
    fs::copy(find_mock_acp_exe(), &exe_b).expect("copy exe_b");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for exe in [&exe_a, &exe_b] {
            let mut perms = fs::metadata(exe).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(exe, perms).expect("chmod");
        }
    }

    let (mut cfg, ws, _) = base_host_config(&tmp, "acp103");
    let env_dump = tmp.sub("acp103-env.json");
    cfg.harness_registry = HarnessRegistryConfig::new();
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
        ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
        (
            "AURIGA_MOCK_ENV_DUMP_FILE",
            env_dump.to_string_lossy().into_owned(),
        ),
    ]))));
    let config_file = cfg.paths.data_dir.join("harness-config.json");
    let host = HeadlessHost::start(cfg).expect("start acp103 host");

    // 先建立两条独立本机所有者连接，依次/并发提交 A 与 B，明确记录三列状态。
    let mut owner_a = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut owner_b = InProcessProtocolClient::connect_local_owner(&host).await;

    let req_a = CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
        harness_id: "custom-ab".to_owned(),
        enabled: true,
        custom_program: Some(exe_a.to_string_lossy().into_owned()),
        default_permission_mode: None,
        display_name: Some("Config A".to_owned()),
        custom_args: Some(vec!["acp".to_owned(), "--ver=a".to_owned()]),
        source: Some(HarnessIntegrationSource::DeclarativeAcp),
    });
    let req_b = CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
        harness_id: "custom-ab".to_owned(),
        enabled: true,
        custom_program: Some(exe_b.to_string_lossy().into_owned()),
        default_permission_mode: None,
        display_name: Some("Config B".to_owned()),
        custom_args: Some(vec!["acp".to_owned(), "--ver=b".to_owned()]),
        source: Some(HarnessIntegrationSource::DeclarativeAcp),
    });

    // 请求 A 提交后暂不消费通知，立刻由另一连接提交 B，验证最终持久化文件、运行库生效值与实例启动三列一致为 B。
    let first_reply = owner_a.send_command(req_a).await.expect("save+apply A");
    assert!(matches!(
        first_reply,
        CommandResponse::HarnessConfigUpdate(_)
    ));
    let second_reply = owner_b.send_command(req_b).await.expect("save+apply B");
    assert!(matches!(
        second_reply,
        CommandResponse::HarnessConfigUpdate(_)
    ));

    let listed = harness_config_list(&mut owner_b).await;
    let item = listed
        .harnesses
        .iter()
        .find(|h| h.harness_id == "custom-ab")
        .expect("custom-ab present");
    assert_eq!(item.display_name.as_deref(), Some("Config B"));
    assert_eq!(
        item.custom_program.as_deref().map(Path::new),
        Some(exe_b.as_path())
    );
    assert_eq!(item.custom_args, vec!["acp", "--ver=b"]);

    let saved_text = fs::read_to_string(&config_file).expect("read config file");
    assert!(saved_text.contains("--ver=b") && !saved_text.contains("--ver=a"));

    // 实例启动列：真正按生效配置 B 启动新会话并核实实收参数。
    let sid = create_session(&mut owner_b, &ws, "custom-ab", None, None).await;
    let reply = send_prompt_and_collect_text(&mut owner_b, &sid, "acp103-turn-b").await;
    assert!(!reply.is_empty());
    let dump_val: Value =
        serde_json::from_slice(&fs::read(&env_dump).expect("read env dump")).expect("json");
    let argv: Vec<String> = dump_val["args"]
        .as_array()
        .expect("args")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    assert_eq!(argv, vec!["acp", "--ver=b"]);

    drop(owner_a);
    drop(owner_b);
    host.shutdown().await;

    // 重启后仍必须读回配置 B。
    let (mut cfg2, _, _) = base_host_config(&tmp, "acp103");
    cfg2.harness_registry = HarnessRegistryConfig::new();
    let host2 = HeadlessHost::start(cfg2).expect("restart acp103 host");
    let mut owner2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let listed2 = harness_config_list(&mut owner2).await;
    let item2 = listed2
        .harnesses
        .iter()
        .find(|h| h.harness_id == "custom-ab")
        .expect("custom-ab persisted");
    assert_eq!(item2.display_name.as_deref(), Some("Config B"));
    assert_eq!(
        item2.custom_program.as_deref().map(Path::new),
        Some(exe_b.as_path())
    );
    assert_eq!(item2.custom_args, vec!["acp", "--ver=b"]);
    drop(owner2);
    host2.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d9_whitelist_generation_swap_and_reload_env_local_only_e2e() {
    verify_generation_swap(false).await;
    // 2) HarnessReloadEnv：拒绝远程端、本机调用刷新环境变量并使子进程继承新快照。
    let tmp_rel = TempTestDir::new("d9-reload-env");
    let dump_file = tmp_rel.sub("reload-dump.json");
    let (mut cfg_rel, ws_rel, log_rel) = base_host_config(&tmp_rel, "reload");
    let logger_rel = ScopedTestLogger::for_dir(&log_rel);
    let log_guard = logger_rel.enter();
    let capture_calls = Arc::new(AtomicUsize::new(0));
    let capture_calls_ref = Arc::clone(&capture_calls);
    let dump_path_str = dump_file.to_string_lossy().into_owned();
    let provider = Arc::new(LoginEnvProvider::with_custom_capture(
        ManagedProcessRegistry::new(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        Duration::from_secs(2),
        Arc::new(move |_, _| {
            let n = capture_calls_ref.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(build_env_snapshot([
                ("AURIGA_TEST_LOGIN_MARKER", format!("rev-{n}")),
                (
                    "AURIGA_TEST_SECRET_SENTINEL",
                    "TOP_SECRET_ENV_VAL_999".to_owned(),
                ),
                ("AURIGA_MOCK_ENV_DUMP_FILE", dump_path_str.clone()),
                ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
            ]))
        }),
    ));
    let mut reg_rel = HarnessRegistryConfig::new();
    reg_rel.register(
        "pi",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::new(),
            ..HarnessCommandSpec::default()
        },
    );
    cfg_rel.harness_registry = reg_rel;
    cfg_rel.login_env_provider = Some(provider);

    let host_rel =
        HeadlessHost::start_with_device_verifier(cfg_rel, Box::new(AcceptMatchingTestJws))
            .expect("start reload host");
    let mut owner_rel = InProcessProtocolClient::connect_local_owner(&host_rel).await;
    let remote_grant = admit_remote_client_grant(&host_rel, "d9-remote-client");
    let mut remote_rel = InProcessProtocolClient::connect_pre_authorized(
        &host_rel,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 远程端调用 HarnessReloadEnv 必须返回 Unauthorized。
    let remote_err = remote_rel
        .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
            harness_id: None,
        }))
        .await
        .expect_err("remote reload env must be denied");
    assert_eq!(remote_err.0, ContractErrorCategory::Unauthorized);

    // 首次用 rev-1 启动会话。
    let sid_rev1 = create_session(&mut owner_rel, &ws_rel, "pi", None, None).await;
    let _ = send_prompt_and_collect_text(&mut owner_rel, &sid_rev1, "rev1-turn").await;
    let d1: Value = serde_json::from_slice(&fs::read(&dump_file).expect("dump1")).expect("json1");
    assert_eq!(d1["marker"].as_str(), Some("rev-1"));

    // 本机调用 HarnessReloadEnv，env_revision 递增并触发换代，后续新会话继承 rev-2。
    let CommandResponse::HarnessReloadEnv(reload_res) = owner_rel
        .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
            harness_id: None,
        }))
        .await
        .expect("local reload env")
    else {
        panic!("expected HarnessReloadEnv");
    };
    assert!(reload_res.env_revision >= 2);
    assert!(reload_res.reloaded_harness_ids.iter().any(|id| id == "pi"));

    let sid_rev2 = create_session(&mut owner_rel, &ws_rel, "pi", None, None).await;
    let _ = send_prompt_and_collect_text(&mut owner_rel, &sid_rev2, "rev2-turn").await;
    let d2: Value = serde_json::from_slice(&fs::read(&dump_file).expect("dump2")).expect("json2");
    assert_eq!(d2["marker"].as_str(), Some("rev-2"));

    drop(remote_rel);
    drop(owner_rel);
    host_rel.shutdown().await;
    drop(log_guard);
    logger_rel.close_and_disable();
    assert_dir_has_non_empty_logs_and_zero_secrets(&log_rel, &["TOP_SECRET_ENV_VAL_999"]);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d11_startup_orphan_sweep_and_multi_instance_isolation_e2e() {
    let tmp = TempTestDir::new("d11-multi-instance");
    let (mut cfg_b, ws_b, log_b) = base_host_config(&tmp, "inst-b");
    let wire_b = tmp.sub("inst-b-wire.jsonl");
    let mut reg_b = HarnessRegistryConfig::new();
    reg_b.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_b.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    cfg_b.harness_registry = reg_b;
    let data_dir_b = cfg_b.paths.data_dir.clone();
    let blobs_dir_b = cfg_b.paths.blobs_dir.clone();

    let logger_b = ScopedTestLogger::for_dir(&log_b);
    let log_guard_b = logger_b.enter();
    let host_b = HeadlessHost::start(cfg_b).expect("start host B");
    // 保留较长清理延迟（30s 默认），确保在实例 A 启动扫孤儿时，实例 B 的临时 localImage 处于真实活跃期。
    host_b
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_secs(30));

    let grant_b = host_b
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit owner B");
    let mut client_b = InProcessProtocolClient::connect_local_owner(&host_b).await;
    let sid_b = create_session(&mut client_b, &ws_b, "codex", None, None).await;

    let mut big_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png.resize(2 * 1024 * 1024 + 64, 0x45);
    let big_id = "00d11b0000000001".to_owned();
    host_b
        .stage_ephemeral_blob_for_grant(
            &grant_b,
            big_id.clone(),
            "image/png".to_owned(),
            big_png.clone(),
            i64::MAX / 2,
        )
        .await
        .expect("stage big png B");
    let blob_orig_b = blob_file_path(&blobs_dir_b, &big_id).expect("orig blob B");
    assert!(blob_orig_b.is_file());

    client_b
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b.clone(),
            text: "SECRET_PROMPT_D11_B".to_owned(),
            attachment_blob_ids: vec![big_id],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt B");
    let deadline_b = Instant::now() + WAIT;
    while Instant::now() < deadline_b {
        let frame = client_b.next_frame(Duration::from_secs(2)).await;
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) = frame
            && d.stream_id == sid_b
            && d.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }
    let wire_b_text = fs::read_to_string(&wire_b).expect("read wire B");
    let turn_line_b = wire_b_text
        .lines()
        .find(|l| l.contains("\"method\":\"turn/start\""))
        .expect("turn/start B");
    let turn_val_b: Value = serde_json::from_str(turn_line_b).expect("parse turn/start B");
    let staged_b = PathBuf::from(
        turn_val_b["params"]["input"][1]["path"]
            .as_str()
            .expect("staged localImage path B"),
    );
    assert!(
        staged_b.starts_with(
            canonicalize_workspace_path(&data_dir_b)
                .expect("physical host B root")
                .join("runtime")
                .join("staged-attachments")
                .join("codex")
        )
    );
    assert!(staged_b.is_file(), "实例 B 的活跃 localImage 应已落盘");
    assert_eq!(
        fs::read(&staged_b).expect("read staged_b before A start"),
        big_png,
        "实例 B 活跃 localImage 副本初始内容必须与原图逐字节一致"
    );
    drop(log_guard_b);

    // 工作区原件（实例 A 与实例 B 工作区内的用户源文件）
    let ws_orig_b = ws_b.join("workspace-origin-b.png");
    let peer_b_ws_bytes = b"\x89PNG\r\n\x1a\nstage004-workspace-origin-b".to_vec();
    fs::write(&ws_orig_b, &peer_b_ws_bytes).expect("write ws_orig_b");

    // 在实例 A 的新版 staged-attachments/codex 与旧版 runtime/codex-attachments 下预置只读孤儿残渣、
    // 命中清扫规则的符号链接诱饵、配对真实目录正对照与 blobs 正本。
    let (cfg_a, ws_a, log_a) = base_host_config(&tmp, "inst-a");
    let ws_orig_a = ws_a.join("workspace-origin-a.png");
    let owner_a_ws_bytes = b"\x89PNG\r\n\x1a\nstage004-workspace-origin-a".to_vec();
    fs::write(&ws_orig_a, &owner_a_ws_bytes).expect("write ws_orig_a");

    let attach_dir_a = cfg_a
        .paths
        .data_dir
        .join("runtime")
        .join("staged-attachments")
        .join("codex");
    let orphan_sub = attach_dir_a.join("s-123-1-456");
    fs::create_dir_all(&orphan_sub).expect("mkdir orphan A");
    let orphan_file = orphan_sub.join("1-orphan.png");
    fs::write(&orphan_file, b"stale-png").expect("write orphan file");
    let mut ro_perms = fs::metadata(&orphan_file)
        .expect("meta orphan")
        .permissions();
    ro_perms.set_readonly(true);
    fs::set_permissions(&orphan_file, ro_perms).expect("set readonly orphan");

    // 新版目录配对正对照（与符号链接诱饵 s-9001-1-9002 及外部文件 1-outside-target.png 同命名规则）
    let pos_ctrl_sub = attach_dir_a.join("s-9001-2-9002");
    fs::create_dir_all(&pos_ctrl_sub).expect("mkdir pos ctrl A");
    let pos_ctrl_file = pos_ctrl_sub.join("1-outside-target.png");
    fs::write(&pos_ctrl_file, b"positive-control-modern").expect("write pos ctrl file");
    let mut pos_ro = fs::metadata(&pos_ctrl_file)
        .expect("meta pos ctrl")
        .permissions();
    pos_ro.set_readonly(true);
    fs::set_permissions(&pos_ctrl_file, pos_ro).expect("set readonly pos ctrl");

    let legacy_attach_dir_a = cfg_a
        .paths
        .data_dir
        .join("runtime")
        .join("codex-attachments");
    let legacy_orphan_sub = legacy_attach_dir_a.join("s-123-2-456");
    fs::create_dir_all(&legacy_orphan_sub).expect("mkdir legacy orphan A");
    let legacy_orphan_file = legacy_orphan_sub.join("1-legacy.png");
    fs::write(&legacy_orphan_file, b"stale-legacy-png").expect("write legacy orphan file");
    let mut legacy_ro_perms = fs::metadata(&legacy_orphan_file)
        .expect("meta legacy orphan")
        .permissions();
    legacy_ro_perms.set_readonly(true);
    fs::set_permissions(&legacy_orphan_file, legacy_ro_perms).expect("set readonly legacy orphan");

    // 旧版目录配对正对照（与旧版符号链接诱饵 s-9003-1-9004 及外部文件 1-outside-legacy.png 同命名规则）
    let legacy_pos_ctrl_sub = legacy_attach_dir_a.join("s-9003-2-9004");
    fs::create_dir_all(&legacy_pos_ctrl_sub).expect("mkdir legacy pos ctrl A");
    let legacy_pos_ctrl_file = legacy_pos_ctrl_sub.join("1-outside-legacy.png");
    fs::write(&legacy_pos_ctrl_file, b"positive-control-legacy")
        .expect("write legacy pos ctrl file");
    let mut legacy_pos_ro = fs::metadata(&legacy_pos_ctrl_file)
        .expect("meta legacy pos ctrl")
        .permissions();
    legacy_pos_ro.set_readonly(true);
    fs::set_permissions(&legacy_pos_ctrl_file, legacy_pos_ro)
        .expect("set readonly legacy pos ctrl");

    // 外部受保护链接目标（新版与旧版各自指向独立受控外目录，目录内文件采用命中清扫规则的 `<seq>-<token>.png` 命名）
    let outside_dir = tmp.sub("outside-target");
    fs::create_dir_all(&outside_dir).expect("mkdir outside_dir");
    let outside_file = outside_dir.join("1-outside-target.png");
    let outside_bytes = b"\x89PNG\r\n\x1a\nstage004-outside-modern-intact".to_vec();
    fs::write(&outside_file, &outside_bytes).expect("write outside_file");

    let outside_legacy_dir = tmp.sub("outside-legacy-target");
    fs::create_dir_all(&outside_legacy_dir).expect("mkdir outside_legacy_dir");
    let outside_legacy_file = outside_legacy_dir.join("1-outside-legacy.png");
    let outside_legacy_bytes = b"\x89PNG\r\n\x1a\nstage004-outside-legacy-intact".to_vec();
    fs::write(&outside_legacy_file, &outside_legacy_bytes).expect("write outside_legacy_file");

    // 符号链接诱饵名 `s-9001-1-9002` 与 `s-9003-1-9004` 均严格命中真实清扫规则
    let decoy_link = attach_dir_a.join("s-9001-1-9002");
    let legacy_decoy_link = legacy_attach_dir_a.join("s-9003-1-9004");
    #[cfg(unix)]
    let decoy_link_res = std::os::unix::fs::symlink(&outside_dir, &decoy_link)
        .and_then(|()| std::os::unix::fs::symlink(&outside_legacy_dir, &legacy_decoy_link));
    #[cfg(windows)]
    let decoy_link_res = std::os::windows::fs::symlink_dir(&outside_dir, &decoy_link)
        .and_then(|()| std::os::windows::fs::symlink_dir(&outside_legacy_dir, &legacy_decoy_link));
    let decoy_symlink_created = match decoy_link_res {
        Ok(()) => {
            assert!(
                fs::symlink_metadata(&decoy_link)
                    .expect("decoy link metadata")
                    .file_type()
                    .is_symlink()
                    && fs::symlink_metadata(&legacy_decoy_link)
                        .expect("legacy decoy link metadata")
                        .file_type()
                        .is_symlink(),
                "STAGE-004 节点端建链成功后新旧两处诱饵均必须为真实符号链接"
            );
            true
        }
        Err(err) => {
            assert!(
                std::env::var_os("AURIGA_REQUIRE_SYMLINK").is_none(),
                "STAGE-004 强制符号链接模式（AURIGA_REQUIRE_SYMLINK=1）下节点端建链失败：{err}"
            );
            eprintln!(
                "STAGE-004 d11_node_symlink_subcheck=not-run-privilege-required kind={:?} raw_os_error={:?}",
                err.kind(),
                err.raw_os_error()
            );
            false
        }
    };

    let blob_orig_a = blob_file_path(&cfg_a.paths.blobs_dir, "00d11a0000000001").expect("blob A");
    let blob_a_bytes = b"\x89PNG\r\n\x1a\nstage004-authentic-blob-a".to_vec();
    fs::create_dir_all(blob_orig_a.parent().expect("parent")).expect("mkdir blob A");
    fs::write(&blob_orig_a, &blob_a_bytes).expect("write blob A");

    let logger_a = ScopedTestLogger::for_dir(&log_a);
    let log_guard_a = logger_a.enter();

    // 启动实例 A（持 host.lock），必须清空自身新旧孤儿与配对正对照，不跟随诱饵误删外部目标，
    // 同时完好保留工作区原件、链接目标、A/B 永久附件正本与实例 B 活跃临时图（全部逐字节核验）。
    let host_a = HeadlessHost::start(cfg_a).expect("start host A");
    assert!(
        !orphan_file.exists() && !orphan_sub.exists(),
        "实例 A 启动持锁后必须清空自身 staged-attachments 孤儿残渣"
    );
    assert!(
        !pos_ctrl_file.exists() && !pos_ctrl_sub.exists(),
        "STAGE-004 新版配对正对照 s-9001-2-9002/1-outside-target.png 必须命中规则并被清扫"
    );
    assert!(
        !legacy_orphan_file.exists() && !legacy_orphan_sub.exists(),
        "实例 A 启动持锁后必须兼容清空自身旧版 codex-attachments 孤儿残渣"
    );
    assert!(
        !legacy_pos_ctrl_file.exists() && !legacy_pos_ctrl_sub.exists(),
        "STAGE-004 旧版配对正对照 s-9003-2-9004/1-outside-legacy.png 必须命中规则并被清扫"
    );
    assert_eq!(
        fs::read(&ws_orig_a).expect("read ws_orig_a"),
        owner_a_ws_bytes,
        "实例 A 工作区原件必须逐字节保持不变"
    );
    assert_eq!(
        fs::read(&ws_orig_b).expect("read ws_orig_b"),
        peer_b_ws_bytes,
        "实例 B 工作区原件必须逐字节保持不变"
    );
    assert_eq!(
        fs::read(&outside_file).expect("read outside_file"),
        outside_bytes,
        "启动清扫绝不可跟随新版符号链接误删或改写外部目标"
    );
    assert_eq!(
        fs::read(&outside_legacy_file).expect("read outside_legacy_file"),
        outside_legacy_bytes,
        "启动清扫绝不可跟随旧版符号链接误删或改写外部目标"
    );
    assert!(
        outside_dir.is_dir() && outside_legacy_dir.is_dir(),
        "STAGE-004 外部目标目录绝不可被删除"
    );
    if decoy_symlink_created {
        eprintln!("STAGE-004 d11_node_symlink_subcheck=passed positive_controls_swept=true");
    }
    assert_eq!(
        fs::read(&blob_orig_a).expect("read blob_orig_a"),
        blob_a_bytes,
        "实例 A 永久附件正本必须逐字节保持不变"
    );
    assert_eq!(
        fs::read(&blob_orig_b).expect("read blob_orig_b"),
        big_png,
        "实例 B 永久附件正本必须逐字节保持不变"
    );
    assert_eq!(
        fs::read(&staged_b).expect("read staged_b after A start"),
        big_png,
        "并发实例 B 活跃 localImage 临时副本必须逐字节保持不变"
    );
    drop(log_guard_a);

    // 切换实例 B 为短延迟清理窗口并运行第 2 轮大图回合，实测回合终结后延迟异步删除 temp 文件并保留 blobs 正本。
    let turn2_guard_b = logger_b.enter();
    host_b
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_millis(80));
    let sid_b2 = create_session(&mut client_b, &ws_b, "codex", None, None).await;
    let big_id_2 = "00d11b0000000002".to_owned();
    host_b
        .stage_ephemeral_blob_for_grant(
            &grant_b,
            big_id_2.clone(),
            "image/png".to_owned(),
            big_png.clone(),
            i64::MAX / 2,
        )
        .await
        .expect("stage big png B2");
    let blob_orig_b2 = blob_file_path(&blobs_dir_b, &big_id_2).expect("orig blob B2");
    client_b
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b2.clone(),
            text: "SECRET_PROMPT_D11_B".to_owned(),
            attachment_blob_ids: vec![big_id_2],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt B2");
    let deadline_b2 = Instant::now() + WAIT;
    while Instant::now() < deadline_b2 {
        let frame = client_b.next_frame(Duration::from_secs(2)).await;
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) = frame
            && d.stream_id == sid_b2
            && d.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }
    let wire_b_text_2 = fs::read_to_string(&wire_b).expect("read wire B2");
    let turn_line_b2 = wire_b_text_2
        .lines()
        .rfind(|l| l.contains("\"method\":\"turn/start\""))
        .expect("turn/start B2");
    let turn_val_b2: Value = serde_json::from_str(turn_line_b2).expect("parse turn/start B2");
    let staged_b2 = PathBuf::from(
        turn_val_b2["params"]["input"][1]["path"]
            .as_str()
            .expect("staged localImage path B2"),
    );
    let clean_dl = Instant::now() + WAIT;
    while Instant::now() < clean_dl && staged_b2.exists() {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(
        !staged_b2.exists(),
        "回合终结超过延迟窗口后受控临时 localImage 副本必须自动删除"
    );
    assert_eq!(
        fs::read(&blob_orig_b2).expect("read blob_orig_b2"),
        big_png,
        "延迟清理绝不可误删或改写 blobs 正本 B2"
    );
    assert_eq!(
        fs::read(&blob_orig_b).expect("read blob_orig_b final"),
        big_png,
        "延迟清理后实例 B 永久附件正本必须仍逐字节不变"
    );
    assert_eq!(
        fs::read(&blob_orig_a).expect("read blob_orig_a final"),
        blob_a_bytes,
        "延迟清理后实例 A 永久附件正本必须仍逐字节不变"
    );
    assert_eq!(
        fs::read(&ws_orig_a).expect("read ws_orig_a final"),
        owner_a_ws_bytes,
        "最终实例 A 工作区原件必须仍逐字节不变"
    );
    assert_eq!(
        fs::read(&ws_orig_b).expect("read ws_orig_b final"),
        peer_b_ws_bytes,
        "最终实例 B 工作区原件必须仍逐字节不变"
    );

    drop(client_b);
    host_b.shutdown().await;
    drop(turn2_guard_b);
    logger_b.close_and_disable();

    let shutdown_guard_a = logger_a.enter();
    host_a.shutdown().await;
    drop(shutdown_guard_a);
    logger_a.close_and_disable();

    assert_ne!(host_a.node_id(), host_b.node_id());
    assert_instance_logs_isolated_and_clean(
        "A",
        &log_a,
        host_a.node_id(),
        host_b.node_id(),
        &["SECRET_PROMPT_D11_B"],
    );
    assert_instance_logs_isolated_and_clean(
        "B",
        &log_b,
        host_b.node_id(),
        host_a.node_id(),
        &["SECRET_PROMPT_D11_B"],
    );
}

#[test]
fn d11_scoped_logger_survives_concurrent_unsubscribed_callsite_registration() {
    use std::sync::Barrier;

    fn emit_isolated_probe_event(instance_tag: &str, phase: &str) {
        tracing::info!(
            instance = instance_tag,
            phase,
            "d11_concurrent_callsite_probe"
        );
    }

    let tmp = TempTestDir::new("d11-callsite-race");
    let log_b = tmp.sub("inst-b-logs");
    let log_a = tmp.sub("inst-a-logs");
    fs::create_dir_all(&log_b).expect("mkdir log_b");
    fs::create_dir_all(&log_a).expect("mkdir log_a");

    let ready_to_register = Arc::new(Barrier::new(2));
    let registered_by_peer = Arc::new(Barrier::new(2));
    let peer_ready = Arc::clone(&ready_to_register);
    let peer_done = Arc::clone(&registered_by_peer);

    let unsubscribed_peer = std::thread::spawn(move || {
        peer_ready.wait();
        emit_isolated_probe_event("peer-unsubscribed", "unsubscribed");
        peer_done.wait();
    });

    // 先仅创建单个实例 B 的局部日志器，验证无订阅并发线程抢先注册新 callsite 不会毒化兴趣缓存。
    let logger_b = ScopedTestLogger::for_dir(&log_b);
    let guard_b1 = logger_b.enter();
    ready_to_register.wait();
    registered_by_peer.wait();
    emit_isolated_probe_event("inst-b", "phase-1");
    drop(guard_b1);
    unsubscribed_peer.join().expect("join unsubscribed peer");

    // 再创建实例 A 局部日志器并演练 B -> A -> B 切换、单写入器复用及 close_and_disable 防迟到串写。
    let logger_a = ScopedTestLogger::for_dir(&log_a);
    let guard_a = logger_a.enter();
    emit_isolated_probe_event("inst-a", "phase-a");
    drop(guard_a);
    logger_a.close_and_disable();

    let guard_b2 = logger_b.enter();
    emit_isolated_probe_event("inst-b", "phase-2");
    drop(guard_b2);
    logger_b.close_and_disable();

    let late_guard_a = logger_a.enter();
    emit_isolated_probe_event("inst-a-late", "after-close");
    drop(late_guard_a);

    assert_dir_has_non_empty_logs_and_zero_secrets(
        &log_a,
        &["peer-unsubscribed", "inst-b", "inst-a-late"],
    );
    assert_dir_has_non_empty_logs_and_zero_secrets(
        &log_b,
        &["peer-unsubscribed", "inst-a", "inst-a-late"],
    );
    let alpha_log = fs::read_to_string(log_a.join("auriga.log")).expect("read log_a");
    let beta_log = fs::read_to_string(log_b.join("auriga.log")).expect("read log_b");
    assert!(alpha_log.contains("phase-a"));
    assert!(beta_log.contains("phase-1") && beta_log.contains("phase-2"));
}
#[cfg(windows)]
#[ignore = "仅在隔离的 ea934a25 升级样本上执行"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upgrade_legacy_sample() {
    use auriga_harness_runtime::harness_adapter::kernel::attachments::StagedAttachmentManager;
    let root = PathBuf::from(std::env::var_os("AURI_SAMPLE").unwrap());
    assert!(root.ends_with("legacy-ea934a25/sample"));
    for name in ["data", "data", "clean"] {
        let old = name == "data";
        let data = root.join(name);
        let mut cfg = HeadlessHostConfig::for_paths(
            HostPaths::from_data_dir(data.clone(), root.join("logs")).unwrap(),
        )
        .unwrap();
        cfg.keyvault_prefer_hardware = false;
        cfg.harness_registry = HarnessRegistryConfig::from_lookup(|k| match k {
            "AURIGA_CODEX_APP_SERVER_CMD" => {
                Some(find_mock_codex_exe().to_string_lossy().into_owned())
            }
            "AURIGA_AGY_ACP_CMD" => Some(find_mock_acp_exe().to_string_lossy().into_owned()),
            _ => None,
        })
        .unwrap();
        cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(build_env_snapshot([
            ("AURIGA_HOST_TEST_MOCK_CODEX", "1".to_owned()),
            ("AURIGA_HOST_TEST_MOCK_ACP", "1".to_owned()),
            ("AURIGA_MOCK_CODEX_MODE", "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG",
                root.join("wire").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_META_LOG",
                root.join("meta").to_string_lossy().into_owned(),
            ),
        ]))));
        let host = HeadlessHost::start(cfg).unwrap();
        verify_upgrade_drivers(&host, &root, old).await;
        if old {
            assert_eq!(
                fs::read_dir(data.join("runtime/staged-attachments/codex"))
                    .unwrap()
                    .count(),
                0
            );
        }
        let src = root.join("source");
        assert_eq!(fs::read(&src).unwrap(), vec![42u8; 1024 * 1024]);
        let mgr = StagedAttachmentManager::for_data_dir(&data, "codex");
        let staged = mgr.stage_file(&mut fs::File::open(src).unwrap(), "legacy", "png");
        if old {
            assert!(
                matches!(staged,Err(auriga_harness_api::DriverError::Staging(f)) if f.kind==auriga_harness_api::Kind::Permission)
            );
            for dir in ["acp-probe-cwd", "codex-empty-cwd"] {
                assert!(
                    matches!(auriga_platform::fs::controlled::Directory::neutral(Some(&data),dir,&std::sync::OnceLock::new()),Err(f) if f.kind==auriga_platform::operation::Kind::Permission)
                );
            }
            assert!(data.join("runtime/codex-attachments/unknown").exists());
        } else {
            assert_eq!(fs::read(staged.unwrap()).unwrap(), vec![42u8; 1024 * 1024]);
        }
        drop(mgr);
        host.shutdown().await;
        drop(host);
        let _lock =
            auriga_platform::lock::DirectoryLock::try_acquire(&data.join("host.lock"), None)
                .unwrap();
        for name in [
            "acp-probe-cwd",
            "codex-empty-cwd",
            "staged-attachments/codex",
        ] {
            assert!(data.join("runtime").join(name).exists(), "{name}");
        }
    }
}
#[cfg(windows)]
async fn verify_upgrade_drivers(host: &HeadlessHost, root: &Path, old: bool) {
    use auriga_node::test_support::harness::{HarnessLaunchSpec, HarnessPort};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let adapter = host.harness_adapter();
    let counter = Arc::new(AtomicUsize::new(0));
    assert!(
        host.process_registry()
            .observe_creations(Arc::new(()), counter.clone())
    );
    let acp = adapter.probe_single_acp_handshake_for_doctor("agy").await;
    assert_eq!(acp.is_err(), old);
    assert_eq!(counter.load(Ordering::Acquire), usize::from(!old));
    let session = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".into(),
            workspace_path: root.display().to_string(),
            root_session_id: None,
        })
        .await;
    assert_eq!(session.is_err(), old);
    assert_eq!(counter.load(Ordering::Acquire), if old { 0 } else { 2 });
    if let Ok(s) = session {
        s.handle.shutdown().await.unwrap();
    }
}

fn assert_codex_cross_proc_logs(shared_log: &Path, dir_logs: &Path, per_worker: usize) {
    let raw = fs::read_to_string(shared_log).expect("read shared log");
    let parsed_shared = support::parse_mock_codex_wire_log_strict(&raw, "shared-swap-wire.jsonl")
        .unwrap_or_else(|err| panic!("跨进程共享日志严格解析失败：{err}"));
    assert!(
        parsed_shared.diagnostics.is_empty(),
        "并发压测共享日志不应混入非预期诊断行：{:?}",
        parsed_shared.diagnostics
    );
    let mut per_worker_counts = [0usize; 2];
    for frame in &parsed_shared.protocol_frames {
        if frame["method"].as_str() == Some("thread/list")
            && let Some(w) = frame["params"]["worker"].as_u64()
        {
            per_worker_counts[usize::try_from(w).expect("worker idx")] += 1;
        }
    }
    assert_eq!(
        parsed_shared.protocol_frames.len(),
        2 * (per_worker + 2),
        "跨进程并发追加不得丢失或合并任何一行"
    );
    assert_eq!(per_worker_counts, [per_worker, per_worker]);

    // 同步核对按进程分片目录模式：两进程分别产出独立文件，各自包含完整 per_worker + 2 行且零串线。
    let mut per_proc_files: Vec<PathBuf> = fs::read_dir(dir_logs)
        .expect("read per-proc-wire-logs")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jsonl"))
        .collect();
    per_proc_files.sort();
    assert_eq!(per_proc_files.len(), 2, "双进程应各自产出独立线缆日志文件");
    let mut dir_worker_counts = [0usize; 2];
    for file in per_proc_files {
        let content = fs::read_to_string(&file).expect("read per-proc wire file");
        let parsed =
            support::parse_mock_codex_wire_log_strict(&content, &file.display().to_string())
                .unwrap_or_else(|err| panic!("单进程独占日志严格解析失败：{err}"));
        assert!(parsed.diagnostics.is_empty());
        assert_eq!(parsed.protocol_frames.len(), per_worker + 2);
        let mut seen_workers = std::collections::BTreeSet::new();
        for frame in &parsed.protocol_frames {
            if frame["method"].as_str() == Some("thread/list")
                && let Some(w) = frame["params"]["worker"].as_u64()
            {
                let idx = usize::try_from(w).expect("worker idx");
                seen_workers.insert(idx);
                dir_worker_counts[idx] += 1;
            }
        }
        assert_eq!(seen_workers.len(), 1, "单进程独占日志不得混入另一进程帧");
    }
    assert_eq!(dir_worker_counts, [per_worker, per_worker]);
}

/// EX-26 / A2 换代日志严格逐行解析正反例矩阵：
/// 覆盖合法协议帧与 4 类显式诊断记录的完整分类计数，以及坏前缀、ERROR_* 错误标志、
/// JSON 粘行、诊断行后粘连 JSON、非对象 JSON、未知前缀与空行的严格拒绝。
#[test]
fn qa94_test_002_ex26_wire_log_strict_parser_matrix() {
    use support::MockCodexDiagnosticRecord;

    // 1) 正例：协议帧 + 全部 4 类合法诊断记录混合，确保 100% 逐行处理无遗漏。
    let valid_log = concat!(
        "{\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        "{\"id\":2,\"method\":\"thread/start\",\"params\":{\"model\":null}}\n",
        "OBSERVED_THREAD_START_CONFIG={\"model\":null,\"approvalPolicy\":null,\"sandbox\":null}\n",
        "{\"id\":3,\"method\":\"turn/start\",\"params\":{\"effort\":\"high\"}}\n",
        "OBSERVED_EFFORT=high\n",
        "OBSERVED_TURN_CONFIG={\"turnSeq\":1,\"model\":null}\n",
        "UNSUBSCRIBED=codex-raw-root-1\n"
    );
    let parsed = support::parse_mock_codex_wire_log_strict(valid_log, "valid.jsonl")
        .expect("全部合法协议帧与已知诊断记录必须通过严格校验");
    assert_eq!(parsed.total_lines, 7);
    assert_eq!(parsed.protocol_frames.len(), 3);
    assert_eq!(parsed.diagnostics.len(), 4);
    assert_eq!(
        parsed.diagnostics[0],
        MockCodexDiagnosticRecord::ObservedThreadStartConfig(json!({
            "model": null,
            "approvalPolicy": null,
            "sandbox": null
        }))
    );
    assert_eq!(
        parsed.diagnostics[1],
        MockCodexDiagnosticRecord::ObservedEffort("high".to_owned())
    );
    assert_eq!(
        parsed.diagnostics[2],
        MockCodexDiagnosticRecord::ObservedTurnConfig(json!({
            "turnSeq": 1,
            "model": null
        }))
    );
    assert_eq!(
        parsed.diagnostics[3],
        MockCodexDiagnosticRecord::Unsubscribed("codex-raw-root-1".to_owned())
    );

    // 2) 反例：主会话原样 5 行隔离输入（含 broken-prefix{} 与 ERROR_UNEXPECTED_JSONRPC_FIELD）。
    let main_probe_input = concat!(
        "{\"method\":\"thread/start\"}\n",
        "broken-prefix{}\n",
        "ERROR_UNEXPECTED_JSONRPC_FIELD\n",
        "{\"method\":\"turn/start\"}\n",
        "{\"method\":\"turn/start\"}\n"
    );
    let err = support::parse_mock_codex_wire_log_strict(main_probe_input, "main-probe.jsonl")
        .expect_err("坏前缀与错误标志严禁被筛选跳过");
    assert!(err.contains("第 2 行") && err.contains("broken-prefix{}"));

    // 3) 反例：两类模拟驱动协议错误标志均必须被严格拒绝。
    for flag in [
        "ERROR_UNEXPECTED_JSONRPC_FIELD",
        "ERROR_INITIALIZED_BEFORE_INITIALIZE",
        "ERROR:synthetic_protocol_violation",
    ] {
        let input = format!("{{\"method\":\"thread/start\"}}\n{flag}\n");
        let err = support::parse_mock_codex_wire_log_strict(&input, "err-flag.jsonl")
            .expect_err("ERROR 标志必须被严格拒绝");
        assert!(
            err.contains("错误标志") && err.contains(flag),
            "实际：{err}"
        );
    }

    // 4) 反例：JSON 对象粘行（trailing characters）。
    let glued_json = "{\"method\":\"thread/start\"}{\"method\":\"turn/start\"}\n";
    let err = support::parse_mock_codex_wire_log_strict(glued_json, "glued.jsonl")
        .expect_err("JSON 粘行必须被严格拒绝");
    assert!(err.contains("trailing characters"), "实际：{err}");

    // 5) 反例：诊断行后粘连 JSON 或诊断 JSON 损坏。
    for bad_diag in [
        "UNSUBSCRIBED=thread-1{\"method\":\"turn/start\"}\n",
        "OBSERVED_EFFORT=high{\"method\":\"turn/start\"}\n",
        "OBSERVED_TURN_CONFIG={\"turnSeq\":1}{\"extra\":2}\n",
        "OBSERVED_THREAD_START_CONFIG=[1,2,3]\n",
    ] {
        assert!(
            support::parse_mock_codex_wire_log_strict(bad_diag, "bad-diag.jsonl").is_err(),
            "损坏或粘连的诊断行必须被拒绝：{bad_diag:?}"
        );
    }

    // 6) 反例：未知记录、非对象 JSON 数组、坏前缀、意外空行。
    for bad_line in [
        "UNKNOWN_DIAGNOSTIC=1\n",
        "[1,2,3]\n",
        "junk{\"method\":\"turn/start\"}\n",
        "{\"method\":\"thread/start\"}\n\n{\"method\":\"turn/start\"}\n",
    ] {
        assert!(
            support::parse_mock_codex_wire_log_strict(bad_line, "bad-misc.jsonl").is_err(),
            "异常或空行输入必须被拒绝：{bad_line:?}"
        );
    }
}

/// 可取消、有界等待的跨进程并发起跑同步点。
///
/// 相比标准库 `std::sync::Barrier`，任一工作线程在启动失败、异常或超时时调用 [`Self::abort`]，
/// 都会立即广播唤醒其余阻塞中的线程，杜绝单边失败导致测试永久挂死。
struct GateState {
    arrived: usize,
    aborted: bool,
    abort_reason: Option<String>,
}

struct CancelableStartGate {
    expected: usize,
    state: std::sync::Mutex<GateState>,
    cvar: std::sync::Condvar,
}

impl CancelableStartGate {
    fn new(expected: usize) -> Arc<Self> {
        Arc::new(Self {
            expected,
            state: std::sync::Mutex::new(GateState {
                arrived: 0,
                aborted: false,
                abort_reason: None,
            }),
            cvar: std::sync::Condvar::new(),
        })
    }

    fn abort(&self, reason: impl Into<String>) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.aborted {
            guard.aborted = true;
            guard.abort_reason = Some(reason.into());
        }
        self.cvar.notify_all();
    }

    fn wait_arrived_at_least(&self, count: usize, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if guard.aborted {
                return Err(guard
                    .abort_reason
                    .clone()
                    .unwrap_or_else(|| "并发起跑同步点已中止".to_owned()));
            }
            if guard.arrived >= count {
                return Ok(());
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err(format!("等待前序工作线程到达同步点超时（{timeout:?}）"));
            };
            let (next, _) = self
                .cvar
                .wait_timeout(guard, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard = next;
        }
    }

    fn arrive_and_wait(&self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.aborted {
            return Err(guard
                .abort_reason
                .clone()
                .unwrap_or_else(|| "并发起跑同步点已中止".to_owned()));
        }
        guard.arrived += 1;
        self.cvar.notify_all();
        loop {
            if guard.aborted {
                return Err(guard
                    .abort_reason
                    .clone()
                    .unwrap_or_else(|| "并发起跑同步点已中止".to_owned()));
            }
            if guard.arrived >= self.expected {
                return Ok(());
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                guard.aborted = true;
                let msg = format!(
                    "并发起跑同步超时（{timeout:?}，已到达 {}/{}）",
                    guard.arrived, self.expected
                );
                guard.abort_reason = Some(msg.clone());
                self.cvar.notify_all();
                return Err(msg);
            };
            let (next, _) = self
                .cvar
                .wait_timeout(guard, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard = next;
        }
    }
}

/// 保证工作线程在通过起跑点前无论因错误返回还是 `panic` 退出，都自动中止同步点以唤醒对端线程。
struct GateAbortOnDrop {
    gate: Arc<CancelableStartGate>,
    reason: String,
    armed: bool,
}

impl GateAbortOnDrop {
    fn new(gate: Arc<CancelableStartGate>, reason: String) -> Self {
        Self {
            gate,
            reason,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for GateAbortOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.gate.abort(self.reason.clone());
        }
    }
}

/// 跨进程测试子进程 RAII 守卫：有界等待退出，异常或析构时强制终止并回收子进程。
struct ChildProcessGuard {
    child: std::process::Child,
    launch: support::process_identity::Launch,
    reaped: bool,
}

impl ChildProcessGuard {
    fn spawn(cmd: &mut std::process::Command, label: &str) -> Result<Self, String> {
        let child = cmd
            .spawn()
            .map_err(|err| format!("启动 {label} 失败：{err}"))?;
        let pid = child.id();
        let created = auriga_platform::process::test_process_creation(pid);
        Ok(Self {
            child,
            launch: support::process_identity::Launch::new(pid, created),
            reaped: false,
        })
    }

    fn take_stdin(&mut self) -> Result<std::process::ChildStdin, String> {
        self.child
            .stdin
            .take()
            .ok_or_else(|| format!("子进程 PID={} 缺少 stdin 管道", self.launch.pid))
    }

    fn wait_bounded(&mut self, timeout: Duration) -> Result<std::process::ExitStatus, String> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.reaped = true;
                    return Ok(status);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        self.force_reap();
                        return Err(format!(
                            "等待子进程 PID={} 退出超时（{timeout:?}），已强杀回收",
                            self.launch.pid
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    self.force_reap();
                    return Err(format!(
                        "轮询子进程 PID={} 状态失败：{err}，已尝试回收",
                        self.launch.pid
                    ));
                }
            }
        }
    }

    fn force_reap(&mut self) {
        if self.reaped {
            return;
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.reaped = true;
    }
}

impl Drop for ChildProcessGuard {
    fn drop(&mut self) {
        self.force_reap();
    }
}

struct CrossProcRunOutcome {
    launched: Vec<support::process_identity::Launch>,
    result: Result<(), String>,
}

struct CrossProcWorkerSpec<'a> {
    exes: [&'a Path; 2],
    extra_args: [&'a [&'a str]; 2],
    stagger_worker_idx: Option<usize>,
    per_worker: usize,
    gate_timeout: Duration,
    wait_timeout: Duration,
}

fn finish_cross_proc_child(
    guard: &mut ChildProcessGuard,
    write_err: Option<String>,
    wait_timeout: Duration,
    label: &str,
) -> Result<(), String> {
    match guard.wait_bounded(wait_timeout) {
        Ok(status) if status.success() => match write_err {
            Some(err) => Err(err),
            None => Ok(()),
        },
        Ok(status) => {
            let exit_msg = format!("{label} PID={} 异常退出：{status}", guard.launch.pid);
            Err(match write_err {
                Some(err) => format!("{exit_msg}（写入错误：{err}）"),
                None => exit_msg,
            })
        }
        Err(wait_err) => Err(match write_err {
            Some(err) => format!("{wait_err}（写入错误：{err}）"),
            None => wait_err,
        }),
    }
}

fn collect_worker_handles(
    handles: Vec<std::thread::JoinHandle<Result<(), String>>>,
    launched: &Arc<std::sync::Mutex<Vec<support::process_identity::Launch>>>,
) -> CrossProcRunOutcome {
    let mut errors = Vec::new();
    for (idx, handle) in handles.into_iter().enumerate() {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => errors.push(format!("worker[{idx}]: {err}")),
            Err(_) => errors.push(format!("worker[{idx}]: 工作线程 panic")),
        }
    }
    let launched = launched
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let result = if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" | "))
    };
    CrossProcRunOutcome { launched, result }
}

fn assert_all_launches_reaped(launched: &[support::process_identity::Launch], context: &str) {
    if launched.is_empty() {
        return;
    }
    let snapshot = support::process_identity::Snapshot::read(launched)
        .unwrap_or_else(|err| panic!("{context} 读取进程快照失败：{err}"));
    let remaining = snapshot.remaining(launched);
    assert!(
        remaining.is_empty(),
        "{context} 存在未回收残留子进程：{remaining:?}"
    );
}

fn write_codex_worker_frames(
    stdin: &mut std::process::ChildStdin,
    worker_idx: usize,
    per_worker: usize,
    pad: &str,
) -> Result<(), String> {
    use std::io::Write as _;
    writeln!(
        stdin,
        "{}",
        json!({
            "id": 1,
            "method": "initialize",
            "params": { "worker": worker_idx, "pad": pad }
        })
    )
    .map_err(|err| format!("write init: {err}"))?;
    writeln!(
        stdin,
        "{}",
        json!({ "method": "initialized", "params": {} })
    )
    .map_err(|err| format!("write initialized: {err}"))?;
    for seq in 0..per_worker {
        writeln!(
            stdin,
            "{}",
            json!({
                "id": seq + 2,
                "method": "thread/list",
                "params": { "worker": worker_idx, "seq": seq, "pad": pad }
            })
        )
        .map_err(|err| format!("write req {seq}: {err}"))?;
    }
    Ok(())
}

fn run_concurrent_codex_workers(
    spec: &CrossProcWorkerSpec<'_>,
    shared_log: &Path,
    dir_logs: &Path,
) -> CrossProcRunOutcome {
    use std::process::{Command, Stdio};

    let gate = CancelableStartGate::new(2);
    let launched = Arc::new(std::sync::Mutex::new(Vec::new()));
    let payload_pad = "p".repeat(120);
    let mut handles = Vec::with_capacity(2);

    for worker_idx in 0..2usize {
        let exe = spec.exes[worker_idx].to_path_buf();
        let extra_args: Vec<String> = spec.extra_args[worker_idx]
            .iter()
            .map(|arg| (*arg).to_owned())
            .collect();
        let stagger = spec.stagger_worker_idx == Some(worker_idx);
        let log_path = shared_log.to_path_buf();
        let dir_path = dir_logs.to_path_buf();
        let gate = Arc::clone(&gate);
        let launched = Arc::clone(&launched);
        let pad = payload_pad.clone();
        let per_worker = spec.per_worker;
        let gate_timeout = spec.gate_timeout;
        let wait_timeout = spec.wait_timeout;

        handles.push(std::thread::spawn(move || {
            let mut abort_guard = GateAbortOnDrop::new(
                Arc::clone(&gate),
                format!("codex worker {worker_idx} 未通过并发起跑点即退出"),
            );
            if stagger {
                gate.wait_arrived_at_least(1, gate_timeout)?;
            }
            let mut cmd = Command::new(&exe);
            cmd.args(&extra_args)
                .env("AURIGA_HOST_TEST_MOCK_CODEX", "1")
                .env("AURIGA_MOCK_CODEX_MODE", "normal")
                .env("AURIGA_MOCK_CODEX_LOG", &log_path)
                .env("AURIGA_MOCK_CODEX_LOG_DIR", &dir_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut guard = match ChildProcessGuard::spawn(&mut cmd, "mock_codex_app_server") {
                Ok(child) => child,
                Err(err) => {
                    gate.abort(err.clone());
                    return Err(err);
                }
            };
            launched
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(guard.launch);
            let mut stdin = guard.take_stdin()?;
            if let Err(err) = gate.arrive_and_wait(gate_timeout) {
                drop(stdin);
                guard.force_reap();
                return Err(err);
            }
            abort_guard.disarm();
            let write_err =
                write_codex_worker_frames(&mut stdin, worker_idx, per_worker, &pad).err();
            drop(stdin);
            finish_cross_proc_child(&mut guard, write_err, wait_timeout, "mock_codex_app_server")
        }));
    }

    collect_worker_handles(handles, &launched)
}

/// QA94-TEST-002 跨进程日志完整性确定性反例与回归：
/// 并发拉起两个真实 `mock_codex_app_server` 子进程向同一 `AURIGA_MOCK_CODEX_LOG` 追加大量 JSON 帧，
/// 严格按逐行完整 JSON 校验（不跳过坏行、不放宽解析），修前必现 `trailing characters` 粘行或丢行。
#[test]
fn qa94_test_002_cross_process_concurrent_codex_log_integrity() {
    let tmp = TempTestDir::new("qa94-test002-cross-proc");
    let shared_log = tmp.sub("shared-swap-wire.jsonl");
    let dir_logs = tmp.sub("per-proc-wire-logs");
    let exe = find_mock_codex_exe();
    let per_worker = 300usize;

    let outcome = run_concurrent_codex_workers(
        &CrossProcWorkerSpec {
            exes: [&exe, &exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: None,
            per_worker,
            gate_timeout: Duration::from_secs(10),
            wait_timeout: Duration::from_secs(20),
        },
        &shared_log,
        &dir_logs,
    );
    assert_all_launches_reaped(&outcome.launched, "codex 正例并发回归");
    outcome
        .result
        .unwrap_or_else(|err| panic!("codex 跨进程并发执行失败：{err}"));
    assert_eq!(outcome.launched.len(), 2);

    assert_codex_cross_proc_logs(&shared_log, &dir_logs, per_worker);
}

/// A1 失败路径回归（Codex）：验证单边启动失败（第 2 / 第 1 进程）、子进程挂起超时与非零异常退出均在有界时间内明确失败并可靠回收已启动子进程。
#[test]
fn qa94_test_002_cross_process_codex_failure_paths_fail_bounded_and_reap() {
    let tmp = TempTestDir::new("qa94-a1-codex-fail-paths");
    let real_exe = find_mock_codex_exe();
    let missing_exe = tmp.sub("missing-codex-worker.exe");

    // 1) 第二个进程启动失败（显式让第一个进程先启动并抵达起跑点，确定性复现单边阻塞反例场景）。
    let started = Instant::now();
    let second_fail = run_concurrent_codex_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &missing_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: Some(1),
            per_worker: 10,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &tmp.sub("second-fail.jsonl"),
        &tmp.sub("second-fail-dir"),
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "第二个进程启动失败必须在有界时间内迅速退出，耗时 {:?}",
        started.elapsed()
    );
    let err = second_fail.result.expect_err("第二个进程缺失必须明确失败");
    assert!(
        err.contains("启动 mock_codex_app_server 失败"),
        "应报告明确启动失败原因，实际：{err}"
    );
    assert_eq!(
        second_fail.launched.len(),
        1,
        "第一个真实子进程应已启动后再被可靠回收"
    );
    assert_all_launches_reaped(&second_fail.launched, "codex 第二进程启动失败");

    // 2) 第一个进程启动失败，对称验证第二个成功启动的子进程被可靠回收。
    let started = Instant::now();
    let first_fail = run_concurrent_codex_workers(
        &CrossProcWorkerSpec {
            exes: [&missing_exe, &real_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: Some(0),
            per_worker: 10,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &tmp.sub("first-fail.jsonl"),
        &tmp.sub("first-fail-dir"),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(first_fail.result.is_err());
    assert_eq!(first_fail.launched.len(), 1);
    assert_all_launches_reaped(&first_fail.launched, "codex 第一进程启动失败");

    // 3) 子进程挂起不退出（`--role=grandchild-sleep`）在短超时内强杀回收并明确失败。
    let started = Instant::now();
    let hang_fail = run_concurrent_codex_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &real_exe],
            extra_args: [&[], &["--role=grandchild-sleep"]],
            stagger_worker_idx: None,
            per_worker: 1,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_millis(400),
        },
        &tmp.sub("hang-fail.jsonl"),
        &tmp.sub("hang-fail-dir"),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    let hang_err = hang_fail
        .result
        .expect_err("挂起子进程必须触发有界超时失败");
    assert!(
        hang_err.contains("超时") && hang_err.contains("强杀回收"),
        "挂起超时错误应说明已强杀回收，实际：{hang_err}"
    );
    assert_eq!(hang_fail.launched.len(), 2);
    assert_all_launches_reaped(&hang_fail.launched, "codex 子进程挂起超时");

    // 4) 子进程异常非零退出（共享日志路径指向已存在目录导致写入失败 panic 退出）。
    let bad_log_dir = tmp.sub("not-a-regular-file");
    fs::create_dir_all(&bad_log_dir).expect("mkdir bad log path");
    let started = Instant::now();
    let crash_fail = run_concurrent_codex_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &real_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: None,
            per_worker: 4,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &bad_log_dir,
        &tmp.sub("crash-fail-dir"),
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    let crash_err = crash_fail.result.expect_err("子进程异常退出必须明确失败");
    assert!(
        crash_err.contains("异常退出"),
        "应报告子进程非零异常退出，实际：{crash_err}"
    );
    assert_eq!(crash_fail.launched.len(), 2);
    assert_all_launches_reaped(&crash_fail.launched, "codex 子进程非零异常退出");
}

fn assert_acp_cross_proc_logs(shared_wire: &Path, shared_counters: &Path, per_worker: usize) {
    let raw_wire = fs::read_to_string(shared_wire).expect("read shared acp wire log");
    let mut parsed_count = 0usize;
    let mut per_worker_counts = [0usize; 2];
    for (idx, line) in raw_wire.lines().enumerate() {
        let rest = line.strip_prefix("RPC:").unwrap_or_else(|| {
            panic!(
                "ACP 跨进程共享日志第 {} 行缺少 RPC: 前缀：{line:?}",
                idx + 1
            )
        });
        let (method, json_body) = rest
            .split_once(':')
            .unwrap_or_else(|| panic!("ACP 跨进程共享日志第 {} 行格式损坏：{line:?}", idx + 1));
        let params: Value = serde_json::from_str(json_body).unwrap_or_else(|err| {
            panic!(
                "ACP 跨进程共享日志第 {} 行严格 JSON 解析失败：{err}；原始行={line:?}",
                idx + 1
            )
        });
        parsed_count += 1;
        if method == "session/list"
            && let Some(w) = params["worker"].as_u64()
        {
            per_worker_counts[usize::try_from(w).expect("worker idx")] += 1;
        }
    }
    assert_eq!(parsed_count, 2 * (per_worker + 1));
    assert_eq!(per_worker_counts, [per_worker, per_worker]);

    let counters = fs::read_to_string(shared_counters).expect("read shared acp counters");
    let mut init_cnt = 0usize;
    let mut list_cnt = 0usize;
    for (idx, line) in counters.lines().enumerate() {
        match line {
            "initialize" => init_cnt += 1,
            "session_list" => list_cnt += 1,
            other => panic!("ACP 跨进程共享计数器第 {} 行粘行或损坏：{other:?}", idx + 1),
        }
    }
    assert_eq!(init_cnt, 2);
    assert_eq!(list_cnt, 2 * per_worker);
}

fn write_acp_worker_frames(
    stdin: &mut std::process::ChildStdin,
    worker_idx: usize,
    per_worker: usize,
    pad: &str,
) -> Result<(), String> {
    use std::io::Write as _;
    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 2,
                "clientCapabilities": {},
                "worker": worker_idx,
                "pad": pad
            }
        })
    )
    .map_err(|err| format!("write init: {err}"))?;
    for seq in 0..per_worker {
        writeln!(
            stdin,
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": seq + 2,
                "method": "session/list",
                "params": { "cwd": "/tmp", "worker": worker_idx, "seq": seq, "pad": pad }
            })
        )
        .map_err(|err| format!("write session/list {seq}: {err}"))?;
    }
    Ok(())
}

fn run_concurrent_acp_workers(
    spec: &CrossProcWorkerSpec<'_>,
    shared_wire: &Path,
    shared_counters: &Path,
) -> CrossProcRunOutcome {
    use std::process::{Command, Stdio};

    let gate = CancelableStartGate::new(2);
    let launched = Arc::new(std::sync::Mutex::new(Vec::new()));
    let payload_pad = "a".repeat(120);
    let mut handles = Vec::with_capacity(2);

    for worker_idx in 0..2usize {
        let exe = spec.exes[worker_idx].to_path_buf();
        let extra_args: Vec<String> = spec.extra_args[worker_idx]
            .iter()
            .map(|arg| (*arg).to_owned())
            .collect();
        let stagger = spec.stagger_worker_idx == Some(worker_idx);
        let wire_path = shared_wire.to_path_buf();
        let counter_path = shared_counters.to_path_buf();
        let gate = Arc::clone(&gate);
        let launched = Arc::clone(&launched);
        let pad = payload_pad.clone();
        let per_worker = spec.per_worker;
        let gate_timeout = spec.gate_timeout;
        let wait_timeout = spec.wait_timeout;

        handles.push(std::thread::spawn(move || {
            let mut abort_guard = GateAbortOnDrop::new(
                Arc::clone(&gate),
                format!("acp worker {worker_idx} 未通过并发起跑点即退出"),
            );
            if stagger {
                gate.wait_arrived_at_least(1, gate_timeout)?;
            }
            let mut cmd = Command::new(&exe);
            cmd.args(&extra_args)
                .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
                .env("AURIGA_MOCK_ACP_WIRE_LOG", &wire_path)
                .env("AURIGA_MOCK_COUNTERS_FILE", &counter_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut guard = match ChildProcessGuard::spawn(&mut cmd, "mock_acp_harness") {
                Ok(child) => child,
                Err(err) => {
                    gate.abort(err.clone());
                    return Err(err);
                }
            };
            launched
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(guard.launch);
            let mut stdin = guard.take_stdin()?;
            if let Err(err) = gate.arrive_and_wait(gate_timeout) {
                drop(stdin);
                guard.force_reap();
                return Err(err);
            }
            abort_guard.disarm();
            let write_err = write_acp_worker_frames(&mut stdin, worker_idx, per_worker, &pad).err();
            drop(stdin);
            finish_cross_proc_child(&mut guard, write_err, wait_timeout, "mock_acp_harness")
        }));
    }

    collect_worker_handles(handles, &launched)
}

/// QA94-TEST-002 同构模拟驱动（`mock_acp_harness`）跨进程日志与计数完整性反例与回归：
/// 并发拉起两个真实 `mock_acp_harness` 子进程向同一 `AURIGA_MOCK_ACP_WIRE_LOG` 与
/// `AURIGA_MOCK_COUNTERS_FILE` 写入，验证严格逐行 `RPC:<method>:<json>` 解析与计数零粘连、零丢失。
#[test]
fn qa94_test_002_cross_process_concurrent_acp_wire_log_integrity() {
    let tmp = TempTestDir::new("qa94-test002-acp-cross-proc");
    let shared_wire = tmp.sub("shared-acp-wire.log");
    let shared_counters = tmp.sub("shared-acp-counters.log");
    let exe = find_mock_acp_exe();
    let per_worker = 300usize;

    let outcome = run_concurrent_acp_workers(
        &CrossProcWorkerSpec {
            exes: [&exe, &exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: None,
            per_worker,
            gate_timeout: Duration::from_secs(10),
            wait_timeout: Duration::from_secs(20),
        },
        &shared_wire,
        &shared_counters,
    );
    assert_all_launches_reaped(&outcome.launched, "acp 正例并发回归");
    outcome
        .result
        .unwrap_or_else(|err| panic!("acp 跨进程并发执行失败：{err}"));
    assert_eq!(outcome.launched.len(), 2);

    assert_acp_cross_proc_logs(&shared_wire, &shared_counters, per_worker);
}

/// A1 失败路径回归（ACP）：验证单边启动失败（第 2 / 第 1 进程）、子进程挂起超时与非零异常退出均在有界时间内明确失败并可靠回收已启动子进程。
#[test]
fn qa94_test_002_cross_process_acp_failure_paths_fail_bounded_and_reap() {
    let tmp = TempTestDir::new("qa94-a1-acp-fail-paths");
    let real_exe = find_mock_acp_exe();
    let missing_exe = tmp.sub("missing-acp-worker.exe");

    // 1) 第二个 ACP 进程启动失败（显式让第一个进程先启动并抵达起跑点）。
    let started = Instant::now();
    let second_fail = run_concurrent_acp_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &missing_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: Some(1),
            per_worker: 10,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &tmp.sub("second-fail-wire.log"),
        &tmp.sub("second-fail-counters.log"),
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "第二个 ACP 进程启动失败必须在有界时间内退出，耗时 {:?}",
        started.elapsed()
    );
    let err = second_fail
        .result
        .expect_err("第二个 ACP 进程缺失必须明确失败");
    assert!(
        err.contains("启动 mock_acp_harness 失败"),
        "应报告明确启动失败原因，实际：{err}"
    );
    assert_eq!(second_fail.launched.len(), 1);
    assert_all_launches_reaped(&second_fail.launched, "acp 第二进程启动失败");

    // 2) 第一个 ACP 进程启动失败，对称验证第二个成功启动的子进程被可靠回收。
    let started = Instant::now();
    let first_fail = run_concurrent_acp_workers(
        &CrossProcWorkerSpec {
            exes: [&missing_exe, &real_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: Some(0),
            per_worker: 10,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &tmp.sub("first-fail-wire.log"),
        &tmp.sub("first-fail-counters.log"),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(first_fail.result.is_err());
    assert_eq!(first_fail.launched.len(), 1);
    assert_all_launches_reaped(&first_fail.launched, "acp 第一进程启动失败");

    // 3) ACP 子进程挂起不退出（`--role=grandchild-sleep`）在短超时内强杀回收并明确失败。
    let started = Instant::now();
    let hang_fail = run_concurrent_acp_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &real_exe],
            extra_args: [&[], &["--role=grandchild-sleep"]],
            stagger_worker_idx: None,
            per_worker: 1,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_millis(400),
        },
        &tmp.sub("hang-fail-wire.log"),
        &tmp.sub("hang-fail-counters.log"),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    let hang_err = hang_fail.result.expect_err("挂起 ACP 子进程必须超时失败");
    assert!(
        hang_err.contains("超时") && hang_err.contains("强杀回收"),
        "挂起超时错误应说明已强杀回收，实际：{hang_err}"
    );
    assert_eq!(hang_fail.launched.len(), 2);
    assert_all_launches_reaped(&hang_fail.launched, "acp 子进程挂起超时");

    // 4) ACP 子进程异常非零退出（线缆日志路径指向已存在目录触发写入失败 panic 退出）。
    let bad_wire_dir = tmp.sub("not-a-regular-acp-wire-file");
    fs::create_dir_all(&bad_wire_dir).expect("mkdir bad acp wire path");
    let started = Instant::now();
    let crash_fail = run_concurrent_acp_workers(
        &CrossProcWorkerSpec {
            exes: [&real_exe, &real_exe],
            extra_args: [&[], &[]],
            stagger_worker_idx: None,
            per_worker: 4,
            gate_timeout: Duration::from_secs(5),
            wait_timeout: Duration::from_secs(5),
        },
        &bad_wire_dir,
        &tmp.sub("crash-fail-counters.log"),
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    let crash_err = crash_fail
        .result
        .expect_err("ACP 子进程异常退出必须明确失败");
    assert!(
        crash_err.contains("异常退出"),
        "应报告 ACP 子进程非零异常退出，实际：{crash_err}"
    );
    assert_eq!(crash_fail.launched.len(), 2);
    assert_all_launches_reaped(&crash_fail.launched, "acp 子进程非零异常退出");
}
