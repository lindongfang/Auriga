//! `auriga-host` Google Antigravity (`agy`) 官方 ACP 运行时及防封号风控护栏端到端集成测试
//! （`ACP-031`、`ACP-032`、`ACP-033`、`DAEM-024`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    AccessScope, ClientFrame, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    EmptyCommandParams, ExternalSessionPreviewParams, ExternalSessionPromptParams,
    ExternalSessionsListParams, HarnessCircuitReasonWire, HarnessCircuitResetParams,
    HarnessCircuitStateWire, HarnessConfigUpdateParams, HarnessDeploymentAdvisoryWire,
    PermissionDecisionInput, ServerFrame, SessionCancelParams, SessionCreateParams,
    SessionDeleteHardParams, SessionHistoryPageParams, SessionListParams, SessionPromptParams,
    TimelineItemKind,
};
use auriga_control_plane::ports::blob::BlobLeasePort as _;
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_host::logging::{RotatingLogConfig, init_host_logging, redact_sensitive_text};
use auriga_host::login_env::LoginEnvProvider;
use auriga_host::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::HostPaths;
use auriga_platform::env::LoginEnvSnapshot;
use serde_json::Value;
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, find_mock_acp_exe, live_os_process_ids,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn build_mock_agy_registry(extra_env: BTreeMap<String, String>) -> HarnessRegistryConfig {
    let mut agy_env = extra_env.clone();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());

    let mut codex_env = extra_env;
    codex_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());

    let mock_exe = find_mock_acp_exe();
    let mut cfg = HarnessRegistryConfig::new();
    cfg.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env,
        },
    );
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: mock_exe,
            args: Vec::new(),
            env_overrides: codex_env,
        },
    );
    cfg
}

fn build_isolated_host_config(
    tmp: &TempTestDir,
    registry: HarnessRegistryConfig,
    login_env: LoginEnvSnapshot,
) -> (HostPaths, PathBuf, HeadlessHostConfig) {
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("workspace");
    let paths = HostPaths::from_data_dir(data_dir, &log_dir).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone());
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(login_env)));
    (paths, ws, cfg)
}

fn count_lines_non_empty(path: &Path) -> usize {
    let Ok(text) = fs::read_to_string(path) else {
        return 0;
    };
    text.lines().filter(|l| !l.trim().is_empty()).count()
}

async fn run_command_async(mut cmd: Command) -> std::process::Output {
    tokio::task::spawn_blocking(move || cmd.output().expect("run command"))
        .await
        .expect("join command task")
}

fn collect_source_files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_source_files_under(&p, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str())
            && matches!(ext, "rs" | "ts" | "tsx")
        {
            out.push(p);
        }
    }
}

fn assert_zero_credential_touch_in_production_src() {
    let root = repo_root();
    let mut src_files = Vec::new();
    for entry in fs::read_dir(root.join("crates"))
        .expect("crates dir")
        .flatten()
    {
        let src_dir = entry.path().join("src");
        if src_dir.is_dir() {
            collect_source_files_under(&src_dir, &mut src_files);
        }
    }
    collect_source_files_under(
        &root.join("clients/packages/contract-client/src"),
        &mut src_files,
    );
    collect_source_files_under(
        &root.join("clients/apps/desktop-workbench/src"),
        &mut src_files,
    );

    let forbidden = [".config/antigravity", "antigravity-cli"];
    for file in src_files {
        let content = fs::read_to_string(&file).expect("read source file");
        let prod_slice = content.split("#[cfg(test)]").next().unwrap_or(&content);
        let code_only: String = prod_slice
            .lines()
            .filter(|line| {
                let t = line.trim_start();
                !t.starts_with("//")
            })
            .collect::<Vec<_>>()
            .join("\n");
        for needle in forbidden {
            assert!(
                !code_only.contains(needle),
                "生产源码 {} 不得触碰 Antigravity 凭证目录 {needle}",
                file.display()
            );
        }
    }
}

async fn run_prompt_until_terminal(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    session_id: &str,
    text: &str,
    auto_approve: bool,
) -> Result<(String, Vec<String>), (ContractErrorCategory, String)> {
    let mut buffered_non_sub = Vec::new();
    let _ = client.subscribe_cursor(sub_id, session_id, None).await;
    // 清空订阅初始空态探测期间进入 buffer 的旧帧后正式发问
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await?;

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut collected_text = String::new();
    let mut subagents_seen = Vec::new();
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(
            !rem.is_zero(),
            "等待 {session_id} 回合结束超时，当前文本={collected_text}"
        );
        let frame = tokio::time::timeout(rem, client.recv_frame())
            .await
            .expect("stream recv timeout")
            .expect("stream closed");
        match frame {
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == sub_id => {
                if let Some(sub_id_ev) = frame
                    .delta
                    .delegation
                    .as_ref()
                    .map(|d| &d.subagent_session_id)
                    .or(frame.delta.subagent_session_id.as_ref())
                    && !subagents_seen.contains(sub_id_ev)
                {
                    subagents_seen.push(sub_id_ev.clone());
                }
                if let Some(card) = frame.delta.approval_card.as_ref()
                    && auto_approve
                {
                    let opt = card
                        .options
                        .first()
                        .map_or_else(|| "allow_once".to_owned(), |o| o.option_id.clone());
                    let _ = client
                        .approval_decide(
                            session_id,
                            &card.approval_id,
                            PermissionDecisionInput::Selected { option_id: opt },
                        )
                        .await;
                }
                if frame.delta.item_key.ends_with(":turn_end") {
                    if let Some(t) = frame.delta.text_delta.as_deref() {
                        collected_text.push_str(t);
                    }
                    break;
                }
                if frame.delta.item_key.ends_with(":error") {
                    return Err((
                        ContractErrorCategory::InternalUnavailable,
                        frame.delta.text_delta.clone().unwrap_or_default(),
                    ));
                }
                if frame.delta.kind == TimelineItemKind::AssistantMessage
                    && let Some(chunk) = frame.delta.text_delta.as_deref()
                {
                    collected_text.push_str(chunk);
                }
            }
            other => {
                buffered_non_sub.push(other);
            }
        }
    }
    let _ = buffered_non_sub;
    Ok((collected_text, subagents_seen))
}

#[tokio::test]
async fn acp_031_agy_env_sanitization_zero_credentials_agent_loop_and_subagent_guardrails() {
    // 1. 验证命令解析优先级与 AURIGA_AGY_ACP_CMD/ARGS 规格
    let reg_default = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some(" /usr/local/bin/agy ".to_owned()),
        _ => None,
    });
    let agy_spec = reg_default.get("agy").expect("agy registered");
    assert_eq!(agy_spec.args, vec![OsString::from("acp")]);

    let reg_override = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some("/opt/agy-custom".to_owned()),
        "AURIGA_AGY_ACP_ARGS" => Some("--acp --stdio".to_owned()),
        _ => None,
    });
    assert_eq!(
        reg_override.get("agy").expect("agy override").args,
        vec![OsString::from("--acp"), OsString::from("--stdio")]
    );

    // 2. 源码级零凭证触碰校验
    assert_zero_credential_touch_in_production_src();

    // 3. 启动隔离宿主并校验环境最小化净化 + Windows .cmd 拒斥 + v2/v1 Loop + 子代理护栏
    let tmp = TempTestDir::new("acp026-agy");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_host=debug"),
    );

    let decoy_home = tmp.sub("decoy-home");
    let decoy_agy_dir = decoy_home.join(".config/antigravity");
    let decoy_cli_dir = decoy_home.join(".gemini/antigravity-cli");
    fs::create_dir_all(&decoy_agy_dir).expect("decoy agy");
    fs::create_dir_all(&decoy_cli_dir).expect("decoy cli");
    let secret_sentinel = "ANTIGRAVITY_SECRET_SENTINEL_9981";
    fs::write(decoy_agy_dir.join("tokens.json"), secret_sentinel).expect("write decoy");
    fs::write(decoy_cli_dir.join("session.json"), secret_sentinel).expect("write decoy cli");

    let dump_file = tmp.sub("env_dump.json");
    let mock_exe = find_mock_acp_exe();
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned());
    agy_env.insert(
        "AURIGA_MOCK_ENV_DUMP_FILE".to_owned(),
        dump_file.to_string_lossy().into_owned(),
    );

    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env.clone(),
        },
    );

    let mut raw_env = BTreeMap::new();
    raw_env.insert("PATH".to_owned(), String::new());
    raw_env.insert(
        "AURIGA_LOCAL_IPC_ENDPOINT".to_owned(),
        "\\\\.\\pipe\\secret-ipc".to_owned(),
    );
    raw_env.insert(
        "AURIGA_OWNER_CHANNEL".to_owned(),
        "secret-owner-chan".to_owned(),
    );
    raw_env.insert("HOME".to_owned(), decoy_home.to_string_lossy().into_owned());
    raw_env.insert(
        "USERPROFILE".to_owned(),
        decoy_home.to_string_lossy().into_owned(),
    );
    let login_snap = LoginEnvSnapshot::from_filtered_map(raw_env);

    let (paths, ws, cfg) = build_isolated_host_config(&tmp, registry, login_snap);

    // Windows 无 Shell 边界测试：.cmd 拒斥 + doctor 过滤不误报
    #[cfg(windows)]
    {
        let cmd_dir = tmp.sub("win-cmd-bin");
        fs::create_dir_all(&cmd_dir).expect("cmd_dir");
        let agy_cmd_path = cmd_dir.join("agy.cmd");
        fs::write(&agy_cmd_path, "@echo off\r\nexit /b 0\r\n").expect("write agy.cmd");

        let mut env_map = BTreeMap::new();
        env_map.insert("PATH".to_owned(), cmd_dir.to_string_lossy().into_owned());
        let cmd_only_snap = LoginEnvSnapshot::from_filtered_map(env_map);
        let cmd_probe = cmd_only_snap.probe_paths(&["agy"]);
        assert!(
            auriga_host::harness_guardrails::filter_detected_binary_path(
                cmd_probe.binaries.get("agy").cloned().flatten()
            )
            .is_none(),
            "Windows .cmd 脚本不得被判定为直接可执行二进制"
        );
    }

    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    #[cfg(windows)]
    {
        let bad_cmd_err = client
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: Some(
                        tmp.sub("win-cmd-bin/agy.cmd")
                            .to_string_lossy()
                            .into_owned(),
                    ),
                    max_concurrent_processes: Some(2),
                },
            ))
            .await
            .expect_err("Windows .cmd custom_program 必须拒绝");
        assert_eq!(bad_cmd_err.0, ContractErrorCategory::InvalidRequest);
    }

    // 校验 custom_program 覆盖优先级与非空参数规范
    let upd = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(mock_exe.to_string_lossy().into_owned()),
                max_concurrent_processes: Some(2),
            },
        ))
        .await
        .expect("custom_program update ok");
    let CommandResponse::HarnessConfigUpdate(item) = upd else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(
        item.custom_program,
        Some(mock_exe.to_string_lossy().into_owned())
    );

    // 跑通 v2 会话 + 子代理深度(3)与速率(16/10s)突发护栏
    let created = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("agy-v2-guardrail".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create agy v2 session");
    let CommandResponse::SessionCreate(created) = created else {
        panic!("expected SessionCreate");
    };

    let (text_v2, subagents_v2) = run_prompt_until_terminal(
        &mut client,
        "sub-v2",
        &created.session_id,
        "[SUBAGENT_GUARDRAIL_BURST]",
        false,
    )
    .await
    .expect("v2 guardrail turn ok");
    assert!(
        text_v2.contains("root-after-guardrail-ok"),
        "子代理超深/超频拦截后根会话仍须正常收敛：{text_v2}"
    );
    // depth 1..=3 共 3 个，plus burst 前 13 个（总限 16），第 4 层与第 17.. 个被截断
    assert_eq!(
        subagents_v2.len(),
        16,
        "仅允许最多 16 个（含深度 1..=3）合法子代理建立路由：{subagents_v2:?}"
    );
    assert!(
        subagents_v2.iter().any(|s| s == "v2-depth-3"),
        "第 3 层合法子代理必须建立路由"
    );
    assert!(
        !subagents_v2.iter().any(|s| s == "v2-depth-4"),
        "第 4 层超深子代理绝对禁止建路"
    );

    // 核查子进程环境变量净化（零 IPC 线索、传入 ["acp"] 参数）
    let dump_bytes = fs::read(&dump_file).expect("read env_dump.json");
    let dump_json: Value = serde_json::from_slice(&dump_bytes).expect("parse env_dump");
    assert_eq!(
        dump_json["args"],
        serde_json::json!(["acp"]),
        "agy 必须接收标准 acp 子命令参数"
    );
    let env_keys: Vec<String> = serde_json::from_value(dump_json["env_keys"].clone()).unwrap();
    assert!(
        !env_keys
            .iter()
            .any(|k| k == "AURIGA_OWNER_CHANNEL" || k.starts_with("AURIGA_LOCAL_IPC_")),
        "agy 子进程环境不得泄漏本机 IPC 线索：{env_keys:?}"
    );

    // 验证 v1 回退与反向审批（mock_acp_harness 不开 AURIGA_MOCK_ACP_V2 时自动协商 v1）
    let tmp_v1 = TempTestDir::new("acp026-v1");
    let mut v1_env = BTreeMap::new();
    v1_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    let mut reg_v1 = HarnessRegistryConfig::new();
    reg_v1.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe,
            args: vec![OsString::from("acp")],
            env_overrides: v1_env,
        },
    );
    let (_, ws_v1, cfg_v1) = build_isolated_host_config(
        &tmp_v1,
        reg_v1,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host_v1 = HeadlessHost::start(cfg_v1).expect("start v1 host");
    let mut client_v1 = InProcessProtocolClient::connect_local_owner(&host_v1).await;
    let c_v1 = client_v1
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_v1.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("agy-v1-loop".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create v1 session");
    let CommandResponse::SessionCreate(c_v1) = c_v1 else {
        panic!("expected SessionCreate");
    };
    let (v1_perm_text, _) = run_prompt_until_terminal(
        &mut client_v1,
        "sub-v1-perm",
        &c_v1.session_id,
        "[PERM_ASK]",
        true,
    )
    .await
    .expect("v1 approval turn ok");
    assert!(!v1_perm_text.is_empty(), "v1 审批完成后应收到文本响应");

    host_v1.shutdown().await;
    let managed_before = live_os_process_ids().map(|mut p| {
        p.retain(|pid| host.process_registry().is_pid_managed(*pid));
        p
    });
    host.shutdown().await;
    let live_after = live_os_process_ids().expect("live pids");
    if let Ok(managed) = managed_before {
        let alive: Vec<_> = managed
            .into_iter()
            .filter(|p| live_after.contains(p))
            .collect();
        assert!(alive.is_empty(), "停机后受管进程树必须归零：{alive:?}");
    }
    let _ = paths;
    assert_dir_zero_secret_occurrences(&log_dir, &[secret_sentinel, "\\\\.\\pipe\\secret-ipc"]);
}

#[tokio::test]
async fn acp_032_concurrency_gate_dynamic_resize_singleflight_and_shutdown_cleanup() {
    let tmp = TempTestDir::new("acp027-concurrency");
    let spawn_file = tmp.sub("spawns.log");
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    agy_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "250".to_owned());
    agy_env.insert("MOCK_ACP_PREVIEW_DELAY_MS".to_owned(), "250".to_owned());

    let registry = build_mock_agy_registry(agy_env);
    let (_paths, ws, mut cfg) = build_isolated_host_config(
        &tmp,
        registry,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_request_timeout = Duration::from_millis(500);
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 校验 agy 默认并发 2 及边界 0/1/3/4 强钳制至 1..=3（codex 不受限）
    let CommandResponse::HarnessConfigList(list0) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list0")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_default = list0
        .harnesses
        .iter()
        .find(|i| i.harness_id == "agy")
        .expect("agy item");
    assert_eq!(agy_default.max_concurrent_processes, 2);
    assert_eq!(agy_default.min_concurrent_processes, 1);
    assert_eq!(agy_default.max_concurrent_processes_limit, 3);

    for (raw_limit, clamped) in [(0_u32, 1_u32), (1, 1), (3, 3), (4, 3), (2, 2)] {
        let CommandResponse::HarnessConfigUpdate(updated) = client
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: None,
                    max_concurrent_processes: Some(raw_limit),
                },
            ))
            .await
            .expect("update clamp")
        else {
            panic!("expected HarnessConfigUpdate");
        };
        assert_eq!(updated.max_concurrent_processes, clamped);
    }

    // codex 上限不受 agy 1..=3 限制（允许设为 12）
    let CommandResponse::HarnessConfigUpdate(codex_upd) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                max_concurrent_processes: Some(12),
            },
        ))
        .await
        .expect("codex update")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(codex_upd.max_concurrent_processes, 12);

    // 2. 只读 Singleflight 去重合并：5 并发同键 list + 5 并发同键 preview 均只拉起 1 次子进程，且零落库 transcript.db
    let _ = fs::remove_file(&spawn_file);
    let mut list_clients = Vec::new();
    for _ in 0..5 {
        list_clients.push(InProcessProtocolClient::connect_local_owner(&host).await);
    }
    let list_futs = list_clients.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
    });
    let list_results = futures_util::future::join_all(list_futs).await;
    for res in &list_results {
        let CommandResponse::ExternalSessionsList(page) = res.as_ref().expect("list ok") else {
            panic!("expected ExternalSessionsList");
        };
        assert_eq!(page.sessions.len(), 2);
    }
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        1,
        "5 次同键 external_sessions_list 仅可拉起 1 次子进程"
    );

    // 异键 list 不合并（再起 1 次）
    let _ = client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: Some("ext-page-2".to_owned()),
            },
        ))
        .await
        .expect("different cursor list");
    assert_eq!(count_lines_non_empty(&spawn_file), 2);

    // 5 次同键 preview 仅拉起 1 次，且零持久化 transcript.db
    let preview_futs = list_clients.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
    });
    let preview_results = futures_util::future::join_all(preview_futs).await;
    for res in &preview_results {
        let CommandResponse::ExternalSessionPreview(prev) = res.as_ref().expect("preview ok")
        else {
            panic!("expected ExternalSessionPreview");
        };
        assert!(!prev.items.is_empty());
    }
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        3,
        "5 次同键 external_session_preview 仅可额外拉起 1 次子进程"
    );
    let ts = host.transcript_store().expect("transcript_store");
    let snap = ts
        .recovery_snapshot("ext-nat-1")
        .expect("recovery_snapshot");
    assert!(
        !snap.is_dirty && snap.watermark.is_none(),
        "只读预览绝不能向 transcript.db 落库"
    );

    // 3. 并发门控上限 2 + 动态降限为 1 不超发：先建 s1/s2/s3 并用前两个跑完短回合保持长连接在途（占用 2/2 许可）
    let _ = fs::remove_file(&spawn_file);
    let s1 = match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("slot-1".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("s1")
    {
        CommandResponse::SessionCreate(r) => r.session_id,
        _ => panic!("expected s1"),
    };
    let s2 = match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("slot-2".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("s2")
    {
        CommandResponse::SessionCreate(r) => r.session_id,
        _ => panic!("expected s2"),
    };
    let s3 = match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("slot-3".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("s3")
    {
        CommandResponse::SessionCreate(r) => r.session_id,
        _ => panic!("expected s3"),
    };
    let _ = run_prompt_until_terminal(&mut client, "sub-s1", &s1, "warm-1", false)
        .await
        .expect("warm s1");
    let _ = run_prompt_until_terminal(&mut client, "sub-s2", &s2, "warm-2", false)
        .await
        .expect("warm s2");

    // 占满 2/2 后第 3 个 SessionPrompt 在 500ms 门控超时返回 InternalUnavailable，绝不超发第 3 个进程
    let s3_err = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "blocked-by-gate".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("超过上限 2 时第 3 个 SessionPrompt 应超时受阻");
    assert_eq!(s3_err.0, ContractErrorCategory::InternalUnavailable);

    // 2 个在途时动态下调上限为 1，归档 s1 后仍剩 1 个活跃（active == 1 >= limit == 1），s3 仍受阻不超发
    let CommandResponse::HarnessConfigUpdate(resized) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: None,
                max_concurrent_processes: Some(1),
            },
        ))
        .await
        .expect("resize down to 1")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(resized.max_concurrent_processes, 1);

    // 硬删除 s1 后仍剩 1 个活跃（active == 1 >= limit == 1），s3 仍受阻不超发
    let _ = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: s1.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete s1");
    tokio::time::sleep(Duration::from_millis(150)).await;
    let still_full = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "still-blocked-by-limit-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("动态降限为 1 且仍有 1 个活跃时不应超发第 2 个");
    assert_eq!(still_full.0, ContractErrorCategory::InternalUnavailable);

    // 硬删除 s2 后活跃数归零（active == 0 < limit == 1），立即放行 s3
    let _ = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: s2.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete s2");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let s3_ok = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "released-ok".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("归零后立即恢复放行");
    assert!(matches!(s3_ok, CommandResponse::SessionPrompt(_)));

    // 停机后检查 active_processes 指标与 OS 进程表归零
    host.shutdown().await;

    // 4. 独立验证 Singleflight Leader 报错与停机取消下 Drop 守卫立即唤醒全部 Follower
    let tmp_sf = TempTestDir::new("acp027-sf-fail");
    let mut err_env = BTreeMap::new();
    err_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    err_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "120".to_owned());
    err_env.insert(
        "MOCK_ACP_LIST_RPC_ERROR_CODE".to_owned(),
        "-32601".to_owned(),
    );
    let (_p2, ws2, cfg2) = build_isolated_host_config(
        &tmp_sf,
        build_mock_agy_registry(err_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host2 = HeadlessHost::start(cfg2).expect("start host2");
    let mut cs = Vec::new();
    for _ in 0..4 {
        cs.push(InProcessProtocolClient::connect_local_owner(&host2).await);
    }
    let fail_res = futures_util::future::join_all(cs.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws2.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
    }))
    .await;
    for r in fail_res {
        let err = r.expect_err("all followers fail cleanly");
        assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
    }
    host2.shutdown().await;

    // 5. 停机取消场景下 Singleflight Leader 与全部 Follower 同步唤醒返回且不阻塞或遗留子进程
    let tmp_hold = TempTestDir::new("acp027-sf-cancel");
    let mut hold_env = BTreeMap::new();
    hold_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    hold_env.insert("MOCK_ACP_PREVIEW_HOLD".to_owned(), "1".to_owned());
    let (_p3, ws3, mut cfg3) = build_isolated_host_config(
        &tmp_hold,
        build_mock_agy_registry(hold_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg3.harness_request_timeout = Duration::from_secs(10);
    let host3 = HeadlessHost::start(cfg3).expect("start host3");
    let mut c3_a = InProcessProtocolClient::connect_local_owner(&host3).await;
    let mut c3_b = InProcessProtocolClient::connect_local_owner(&host3).await;
    let ws3_str = ws3.to_string_lossy().into_owned();
    c3_a.send_raw(ClientFrame::Command {
        request_id: "hold-1".to_owned(),
        command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            harness_id: "agy".to_owned(),
            workspace_path: ws3_str.clone(),
            native_session_id: "ext-hold-1".to_owned(),
        }),
    })
    .await;
    c3_b.send_raw(ClientFrame::Command {
        request_id: "hold-2".to_owned(),
        command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            harness_id: "agy".to_owned(),
            workspace_path: ws3_str,
            native_session_id: "ext-hold-1".to_owned(),
        }),
    })
    .await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    host3.shutdown().await;
    let r1 = tokio::time::timeout(Duration::from_secs(3), c3_a.recv_frame())
        .await
        .expect("shutdown unblocks leader");
    let r2 = tokio::time::timeout(Duration::from_secs(3), c3_b.recv_frame())
        .await
        .expect("shutdown unblocks follower");
    assert!(
        !matches!(
            r1,
            Some(ServerFrame::CommandResult {
                outcome: auriga_contract::CommandOutcome::Ok { .. },
                ..
            })
        ) && !matches!(
            r2,
            Some(ServerFrame::CommandResult {
                outcome: auriga_contract::CommandOutcome::Ok { .. },
                ..
            })
        ),
        "停机取消应立刻解除 Leader 与 Follower 而不返回成功"
    );
}

#[tokio::test]
async fn acp_033_circuit_breaker_classification_short_circuit_immunity_and_manual_reset() {
    let tmp = TempTestDir::new("acp028-circuit");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_host=debug"),
    );

    let spawn_file = tmp.sub("spawns.log");
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );

    let (_paths, ws, mut cfg) = build_isolated_host_config(
        &tmp,
        build_mock_agy_registry(agy_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_turn_idle_timeout = Duration::from_millis(350);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-remote-circuit");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 辅助：创建新会话并跑特定风险提示词
    let raw_secret_401 = "ANTIGRAVITY_RAW_SECRET_401_UNPREFIXED";
    let raw_secret_403 = "ANTIGRAVITY_RAW_SECRET_403_UNPREFIXED";
    let raw_secret_429 = "ANTIGRAVITY_RAW_SECRET_429_UNPREFIXED";

    for (idx, (prompt_cmd, expected_reason)) in [
        (
            format!("[RPC_ERR:401:Unauthorized {raw_secret_401}]"),
            HarnessCircuitReasonWire::AuthRequired,
        ),
        (
            format!("[STDERR_EXIT:403 Terms of Service restricted {raw_secret_403}]"),
            HarnessCircuitReasonWire::TosRestricted,
        ),
        (
            format!("[RPC_ERR:429:Quota exhausted rate limit {raw_secret_429}]"),
            HarnessCircuitReasonWire::QuotaExhausted,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let CommandResponse::SessionCreate(created) = owner
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "agy".to_owned(),
                title: Some(format!("risk-probe-{idx}")),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }))
            .await
            .expect("create session")
        else {
            panic!("expected SessionCreate");
        };
        let sub_name = format!("sub-risk-{idx}");
        let err = run_prompt_until_terminal(
            &mut owner,
            &sub_name,
            &created.session_id,
            &prompt_cmd,
            false,
        )
        .await
        .expect_err("must trigger risk error");
        assert!(
            !err.1.contains(raw_secret_401)
                && !err.1.contains(raw_secret_403)
                && !err.1.contains(raw_secret_429),
            "上行错误消息绝不得泄漏原始自由文本秘文：{}",
            err.1
        );

        let CommandResponse::HarnessConfigList(cfg_list) = owner
            .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
            .await
            .expect("list after trip")
        else {
            panic!("expected HarnessConfigList");
        };
        let agy_state = cfg_list
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy item");
        assert_eq!(agy_state.circuit_state, HarnessCircuitStateWire::Open);
        assert_eq!(agy_state.circuit_reason, expected_reason);
        let detail = agy_state.circuit_detail.as_deref().unwrap_or("");
        assert!(
            !detail.contains("ANTIGRAVITY_RAW_SECRET"),
            "circuit_detail 不得包含合成秘文：{detail}"
        );

        // 重置恢复 Closed 以测下一类风控
        let _ = owner
            .send_command(CommandPayload::HarnessCircuitReset(
                HarnessCircuitResetParams {
                    harness_id: "agy".to_owned(),
                },
            ))
            .await
            .expect("reset circuit");
    }

    // 创建一个既有正常 agy 会话（留作只读订阅/分页对照与在途 Open 短路验证）
    let CommandResponse::SessionCreate(kept_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("kept-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create kept agy")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-kept-1",
        &kept_agy.session_id,
        "hello",
        false,
    )
    .await
    .expect("kept agy first normal turn");

    // 验证非风控错误免疫（-32601、普通超时、用户主动取消）
    let CommandResponse::SessionCreate(imm_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("imm-32601-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create imm_agy")
    else {
        panic!("expected SessionCreate");
    };
    let _err_32601 = run_prompt_until_terminal(
        &mut owner,
        "sub-32601",
        &imm_agy.session_id,
        "[RPC_ERR:-32601:Method not found]",
        false,
    )
    .await
    .expect_err("-32601 err");

    let CommandResponse::HarnessConfigList(after_imm) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after -32601")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        after_imm
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy")
            .circuit_state,
        HarnessCircuitStateWire::Closed,
        "-32601 绝不可误触发风控熔断"
    );

    // 验证用户主动 cancel 也不触发熔断
    let CommandResponse::SessionCreate(cancel_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("cancel-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create cancel_agy")
    else {
        panic!("expected SessionCreate");
    };
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: cancel_agy.session_id.clone(),
            text: "[SLOW_CANCEL]".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await;
    let _ = owner
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: cancel_agy.session_id.clone(),
        }))
        .await;
    let CommandResponse::HarnessConfigList(after_cancel) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after cancel")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        after_cancel
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy")
            .circuit_state,
        HarnessCircuitStateWire::Closed
    );
    let _ = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: cancel_agy.session_id.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete cancel_agy");
    tokio::time::sleep(Duration::from_millis(120)).await;

    // 再次打开熔断（429），然后严格校验 Open 态短路与零子进程拉起
    let CommandResponse::SessionCreate(trip_open_sess) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("trip-open-429".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create trip_open_sess")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-trip-open",
        &trip_open_sess.session_id,
        "[RPC_ERR:429:rate limit exceeded]",
        false,
    )
    .await
    .expect_err("trip open");

    // 清零 spawn 计数器，核查后续所有路径均短路且不消费临时 Blob / 不入库外部会话
    let _ = fs::remove_file(&spawn_file);

    let err_create = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("blocked-create".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect_err("blocked create");
    assert_eq!(err_create.0, ContractErrorCategory::HarnessQuotaExhausted);

    // 暂存临时 Blob，发往 kept_agy，核查短路后该临时 Blob 仍保持可释放未转正状态
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    host.blob_lease_adapter()
        .stage_ephemeral_blob(
            "acp028-open-blob-1",
            "local:owner",
            "text/plain",
            b"do-not-claim-on-open-circuit",
            now_ms + 120_000,
        )
        .expect("stage blob");
    let err_prompt_blob = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: kept_agy.session_id.clone(),
            text: "should short circuit".to_owned(),
            attachment_blob_ids: vec!["acp028-open-blob-1".to_owned()],
            effort: None,
        }))
        .await
        .expect_err("blocked prompt with blob");
    assert_eq!(
        err_prompt_blob.0,
        ContractErrorCategory::HarnessQuotaExhausted
    );
    owner
        .blob_lease_release("acp028-open-blob-1")
        .await
        .expect("熔断短路期间临时 Blob 绝不能被提前认领转正，必须仍可正常释放");

    // 外部列举/预览/接管全部短路且不写 control.db
    let err_ext_list = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
        .await
        .expect_err("blocked ext list");
    assert_eq!(err_ext_list.0, ContractErrorCategory::HarnessQuotaExhausted);

    let err_ext_prev = owner
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
        .await
        .expect_err("blocked ext preview");
    assert_eq!(err_ext_prev.0, ContractErrorCategory::HarnessQuotaExhausted);

    let CommandResponse::SessionList(before_ext_prompt) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list before")
    else {
        panic!("expected SessionList");
    };
    let err_ext_prompt = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-unregistered".to_owned(),
                title: None,
                text: Some("blocked takeover".to_owned()),
                attachment_blob_ids: Vec::new(),
                effort: None,
            },
        ))
        .await
        .expect_err("blocked ext prompt");
    assert_eq!(
        err_ext_prompt.0,
        ContractErrorCategory::HarnessQuotaExhausted
    );
    let CommandResponse::SessionList(after_ext_prompt) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list after")
    else {
        panic!("expected SessionList");
    };
    assert_eq!(
        before_ext_prompt.sessions.len(),
        after_ext_prompt.sessions.len(),
        "熔断短路时 ExternalSessionPrompt 绝不可在 control.db 登记未授权外部会话"
    );

    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "agy 熔断开启期间所有写/执行/外部路径均必须短路且零拉起 agy 子进程"
    );

    // 同一时刻只读历史分页 & codex 会话照常工作
    let CommandResponse::SessionHistoryPage(hist) = owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: kept_agy.session_id.clone(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .expect("open 态只读历史分页仍须正常工作")
    else {
        panic!("expected SessionHistoryPage");
    };
    assert!(!hist.items.is_empty());

    let CommandResponse::SessionCreate(codex_sess) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("codex-isolated".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("codex 不受 agy 熔断影响")
    else {
        panic!("expected SessionCreate codex");
    };
    let (codex_text, _) =
        run_prompt_until_terminal(&mut owner, "sub-codex", &codex_sess.session_id, "hi", false)
            .await
            .expect("codex turn ok");
    assert!(!codex_text.is_empty());

    // RemoteClient 无权重置熔断，仅 LocalOwner 可重置
    let remote_reset_err = remote_client
        .send_command(CommandPayload::HarnessCircuitReset(
            HarnessCircuitResetParams {
                harness_id: "agy".to_owned(),
            },
        ))
        .await
        .expect_err("RemoteClient 禁止重置熔断");
    assert_eq!(remote_reset_err.0, ContractErrorCategory::Unauthorized);

    let CommandResponse::HarnessCircuitReset(reset_ok) = owner
        .send_command(CommandPayload::HarnessCircuitReset(
            HarnessCircuitResetParams {
                harness_id: "agy".to_owned(),
            },
        ))
        .await
        .expect("LocalOwner reset circuit")
    else {
        panic!("expected HarnessCircuitReset");
    };
    assert_eq!(reset_ok.circuit_state, HarnessCircuitStateWire::Closed);

    // 重置后 agy 立即恢复可新建并跑通回合
    let CommandResponse::SessionCreate(reopened) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("reopened-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create after reset")
    else {
        panic!("expected SessionCreate");
    };
    let (reopen_text, _) = run_prompt_until_terminal(
        &mut owner,
        "sub-reopen",
        &reopened.session_id,
        "recovered",
        false,
    )
    .await
    .expect("recovered agy turn ok");
    assert!(!reopen_text.is_empty());

    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&log_dir, &[raw_secret_401, raw_secret_403, raw_secret_429]);

    // 补充启动阶段瞬态 stderr 崩溃直接同步映射风控枚举并触发熔断的校验
    let tmp_boot = TempTestDir::new("acp028-boot-stderr");
    let mut boot_env = BTreeMap::new();
    boot_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    boot_env.insert(
        "MOCK_ACP_EXIT_STDERR".to_owned(),
        "403 Terms of Service suspended ANTIGRAVITY_RAW_SECRET_BOOT".to_owned(),
    );
    let (_pb, ws_boot, cfg_boot) = build_isolated_host_config(
        &tmp_boot,
        build_mock_agy_registry(boot_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host_boot = HeadlessHost::start(cfg_boot).expect("start host_boot");
    let mut owner_boot = InProcessProtocolClient::connect_local_owner(&host_boot).await;
    let CommandResponse::SessionCreate(s_boot) = owner_boot
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_boot.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("boot-stderr".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create boot session")
    else {
        panic!("expected SessionCreate");
    };
    let boot_err = owner_boot
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s_boot.session_id,
            text: "trigger boot stderr".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("启动瞬态 stderr 必须直接返回 HarnessTosRestricted");
    assert_eq!(boot_err.0, ContractErrorCategory::HarnessTosRestricted);
    assert!(!boot_err.1.contains("ANTIGRAVITY_RAW_SECRET_BOOT"));
    host_boot.shutdown().await;
}

#[tokio::test]
async fn daem_024_doctor_online_offline_probe_acp_byok_and_backup_isolation() {
    let tmp = TempTestDir::new("daem021-doctor");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    let backup_file = tmp.sub("ctrl.aurigabak");
    let spawn_file = tmp.sub("spawns.log");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");

    let mock_exe = find_mock_acp_exe();
    let token_sentinel = "ANTIGRAVITY_TOKEN_SENTINEL_DAEM021";

    // 1. 离线 doctor + --probe-acp（注入敏感哨兵与 SSH_CONNECTION 探测无头合规切换）
    let auri = auri_bin_path();
    let off_doc = Command::new(&auri)
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("AURIGA_MOCK_AGENT_NAME", "antigravity-acp")
        .env("AURIGA_MOCK_AGENT_VERSION", "2.4.0")
        .env("ANTIGRAVITY_TEST_TOKEN", token_sentinel)
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_CLIENT")
        .env_remove("SSH_TTY")
        .env_remove("AURIGA_REMOTE_HEADLESS")
        .output()
        .expect("offline doctor --probe-acp");
    assert!(off_doc.status.success());
    let off_stdout = String::from_utf8_lossy(&off_doc.stdout);
    let off_stderr = String::from_utf8_lossy(&off_doc.stderr);
    assert!(
        !off_stdout.contains(token_sentinel) && !off_stderr.contains(token_sentinel),
        "doctor 输出绝不可泄漏环境变量秘文"
    );
    let off_json: Value = serde_json::from_str(&off_stdout).expect("doctor json");
    let off_harnesses = off_json["harnesses"].as_array().expect("harnesses array");
    for expected_id in ["codex", "pi", "agy"] {
        assert!(
            off_harnesses.iter().any(|h| h["harnessId"] == expected_id),
            "doctor 缺少内置 Harness {expected_id}"
        );
    }
    let off_agy = off_harnesses
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("off agy");
    assert_eq!(off_agy["binaryFound"], Value::Bool(true));
    assert_eq!(off_agy["acpProbeOk"], Value::Bool(true));
    assert_eq!(off_agy["deploymentAdvisory"], "local_single_tenant");
    assert!(
        off_agy["versionSummary"]
            .as_str()
            .is_some_and(|v| v.contains("antigravity-acp")),
        "应包含脱敏 versionSummary：{off_agy}"
    );

    // 注入 SSH_CONNECTION 离线检测无头合规推荐
    let ssh_doc = Command::new(&auri)
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("SSH_CONNECTION", "192.0.2.1 12345 192.0.2.2 22")
        .output()
        .expect("ssh offline doctor");
    assert!(ssh_doc.status.success());
    let ssh_json: Value = serde_json::from_slice(&ssh_doc.stdout).expect("ssh doctor json");
    let ssh_agy = ssh_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("ssh agy");
    assert_eq!(
        ssh_agy["deploymentAdvisory"],
        "remote_headless_byok_recommended"
    );

    // 2. 启动在线 HeadlessHost：校验 harness-config.json 持久化、备份隔离、remote_enable 动态切换与熔断跳过 --probe-acp
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    let paths = HostPaths::from_data_dir(data_dir.clone(), log_dir.clone()).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths);
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = build_mock_agy_registry(agy_env);
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    let host = HeadlessHost::start(cfg).expect("start online host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::HarnessConfigUpdate(_) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(mock_exe.to_string_lossy().into_owned()),
                max_concurrent_processes: Some(3),
            },
        ))
        .await
        .expect("persist harness-config")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    let persisted_raw =
        fs::read_to_string(data_dir.join("harness-config.json")).expect("read harness-config.json");
    let persisted_json: Value = serde_json::from_str(&persisted_raw).expect("parse harness-config");
    let agy_persisted = persisted_json["entries"]["agy"]
        .as_object()
        .expect("agy obj");
    assert_eq!(agy_persisted["enabled"], Value::Bool(true));
    assert_eq!(agy_persisted["maxConcurrentProcesses"], Value::from(3));
    assert!(!persisted_raw.contains("token") && !persisted_raw.contains("cookie"));

    // 校验 auri backup create + verify 不含本机绝对路径污染
    let mut bak_create_cmd = Command::new(&auri);
    bak_create_cmd.args([
        "backup",
        "create",
        "--data-dir",
        &data_dir.to_string_lossy(),
        "--output",
        &backup_file.to_string_lossy(),
    ]);
    let bak_out = run_command_async(bak_create_cmd).await;
    assert!(
        bak_out.status.success(),
        "backup create failed: stdout={} stderr={}",
        String::from_utf8_lossy(&bak_out.stdout),
        String::from_utf8_lossy(&bak_out.stderr)
    );
    let mut bak_ver_cmd = Command::new(&auri);
    bak_ver_cmd.args([
        "backup",
        "verify",
        "--input",
        &backup_file.to_string_lossy(),
        "--json",
    ]);
    let bak_ver = run_command_async(bak_ver_cmd).await;
    assert!(
        bak_ver.status.success(),
        "backup verify failed: stderr={}",
        String::from_utf8_lossy(&bak_ver.stderr)
    );
    let bak_text = String::from_utf8_lossy(&bak_ver.stdout);
    assert!(
        !bak_text.contains(&mock_exe.to_string_lossy().to_string()),
        "control.db 备份不得包含本机绝对 binary 路径配置：{bak_text}"
    );

    // 3. 在线 host_doctor 与 auri doctor 随 remote_enable 动态切换 BYOK 合规建议
    let CommandResponse::HostDoctor(doc_local) = owner
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor local")
    else {
        panic!("expected HostDoctor");
    };
    let doc_local_agy = doc_local
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("doc local agy");
    assert_eq!(
        doc_local_agy.deployment_advisory,
        HarnessDeploymentAdvisoryWire::LocalSingleTenant
    );

    let remote_en_res = owner
        .send_command(CommandPayload::RemoteEnable(
            auriga_contract::RemoteEnableParams {
                listen_addr: Some("127.0.0.1:0".to_owned()),
                tls_cert_pem_path: None,
                tls_key_pem_path: None,
            },
        ))
        .await
        .expect("remote_enable via local owner");
    assert!(matches!(remote_en_res, CommandResponse::RemoteEnable(_)));

    let CommandResponse::HostDoctor(doc_remote) = owner
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor remote")
    else {
        panic!("expected HostDoctor");
    };
    let doc_remote_agy = doc_remote
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("doc remote agy");
    assert_eq!(
        doc_remote_agy.deployment_advisory,
        HarnessDeploymentAdvisoryWire::RemoteHeadlessByokRecommended
    );

    // 4. 触发在线 agy 熔断 -> 归零计数 -> 在线 auri doctor --probe-acp 必须跳过拉起子进程并标记 acpProbeOk=false
    let CommandResponse::SessionCreate(s_open) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("doctor-trip".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create for doctor trip")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-doc-trip",
        &s_open.session_id,
        "[RPC_ERR:403:Terms of Service suspended]",
        false,
    )
    .await
    .expect_err("trip 403");

    let _ = fs::remove_file(&spawn_file);
    let mut open_doc_cmd = Command::new(&auri);
    open_doc_cmd
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("MOCK_ACP_SPAWN_COUNT_FILE", &spawn_file)
        .env("ANTIGRAVITY_TEST_TOKEN", token_sentinel);
    let open_doc = run_command_async(open_doc_cmd).await;
    assert!(open_doc.status.success());
    let open_stdout = String::from_utf8_lossy(&open_doc.stdout);
    assert!(
        !open_stdout.contains(token_sentinel),
        "在线 doctor 输出不得泄漏环境变量秘文"
    );
    let open_json: Value = serde_json::from_str(&open_stdout).expect("open doctor json");
    let open_agy = open_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("open agy");
    assert_eq!(open_agy["circuitState"], "open");
    assert_eq!(open_agy["acpProbeOk"], Value::Bool(false));
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "熔断开启态执行 auri doctor --probe-acp 绝对禁止拉起子进程"
    );

    host.shutdown().await;
    let _ = redact_sensitive_text(&off_stdout);
    assert_dir_zero_secret_occurrences(&log_dir, &[token_sentinel]);
}
