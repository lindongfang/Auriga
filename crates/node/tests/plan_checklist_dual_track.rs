//! `ACP-042` & `TRNS-024`（`HostSnapshotReadAdapter` 回读）双轨 `PlanChecklist` 端到端集成测试。

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::{
    CommandPayload, CommandResponse, CursorStreamFrame, DeltaMergeMode, PlanChecklistItem,
    PlanChecklistItemStatus, PlanChecklistPayload, ServerFrame, SessionCreateParams,
    SessionHistoryPageParams, SessionPromptParams, TimelineDelta, TimelineItemKind,
    TurnIdleWarningPayload, TurnPageDirectionWire, WatchState, WatchTopic,
};
use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, find_mock_acp_exe,
    live_os_process_ids,
};

type Delta = CursorStreamFrame<TimelineDelta>;

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in std::fs::read_dir(deps_dir)
        .expect("read deps_dir")
        .flatten()
    {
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

    best.map(|(_, p)| p)
        .expect("未在 target deps 找到 mock_codex_app_server 可执行文件")
}

fn install_test_logger(tmp: &TempTestDir) -> tracing::subscriber::DefaultGuard {
    let subscriber = tracing_subscriber::fmt()
        .with_writer(RotatingLogWriter::new(
            RotatingLogConfig::for_dir(tmp.sub("logs")),
            false,
        ))
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_default(subscriber)
}

fn build_host_config(
    tmp: &TempTestDir,
    registry: HarnessRegistryConfig,
    turn_idle_timeout: Duration,
) -> (HeadlessHostConfig, PathBuf) {
    let workspace = tmp.sub("workspace");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = Duration::from_secs(5);
    cfg.harness_turn_idle_timeout = turn_idle_timeout;
    cfg.harness_approval_timeout = None;
    cfg.harness_soft_cancel_grace_timeout = Duration::from_secs(1);
    cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        ),
    ));
    (cfg, workspace)
}

async fn collect_until_root_turns_finished(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    expected_ends: usize,
) -> Vec<Delta> {
    let mut frames = Vec::new();
    let mut ends = 0_usize;
    let deadline = Instant::now() + Duration::from_secs(8);
    while ends < expected_ends && Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_millis(200)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == sub_id
        {
            if frame.delta.kind == TimelineItemKind::AssistantMessage
                && frame.delta.is_complete
                && frame.delta.subagent_session_id.is_none()
                && frame.delta.item_key.ends_with(":turn_end")
            {
                ends += 1;
            }
            frames.push(frame);
        }
    }
    assert_eq!(
        ends, expected_ends,
        "超时未收齐 {expected_ends} 个根回合结束标记"
    );
    frames
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_042_codex_native_plan_checklist_end_to_end_subagent_and_redaction() {
    let tmp = TempTestDir::new("acp042-codex");
    let _log_guard = install_test_logger(&tmp);
    let pid_file = tmp.sub("mock_codex.pid");

    let mut env_overrides = BTreeMap::new();
    env_overrides.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    env_overrides.insert(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "plan_checklist_e2e".to_owned(),
    );
    env_overrides.insert(
        "AURIGA_MOCK_CODEX_PID_FILE".to_owned(),
        pid_file.to_string_lossy().into_owned(),
    );

    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides,
            ..HarnessCommandSpec::default()
        },
    );
    let (cfg, workspace) = build_host_config(&tmp, registry, Duration::from_secs(8));
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let Ok(CommandResponse::SessionCreate(created)) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("codex-plan".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    let sub_id = "sub-codex-plan";
    let _ = client.subscribe_cursor(sub_id, &sid, None).await;

    for prompt in ["turn-1-plan", "turn-2-plan"] {
        let Ok(_) = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: prompt.to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
        else {
            panic!("prompt {prompt} failed");
        };
    }

    let deltas = collect_until_root_turns_finished(&mut client, sub_id, 2).await;
    let plan_deltas: Vec<&Delta> = deltas
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::PlanChecklist)
        .collect();
    // 预期：turn 0 根 2 次 + turn 0 子 1 次 + turn 1 根 1 次 = 4 次（未绑定噪声被丢弃）
    assert_eq!(plan_deltas.len(), 4);

    // 验证根第 0 回合两次更新共享同一 anchor_seq 且递增 event_seq、Replace 覆写与空白过滤
    assert_eq!(plan_deltas[0].delta.item_key, "t0:plan");
    assert_eq!(plan_deltas[1].delta.item_key, "t0:plan");
    assert_eq!(
        plan_deltas[0].stamp.anchor_seq(),
        plan_deltas[1].stamp.anchor_seq()
    );
    assert!(plan_deltas[0].stamp.event_seq() < plan_deltas[1].stamp.event_seq());
    assert_eq!(plan_deltas[0].merge_mode, DeltaMergeMode::Replace);
    assert_eq!(plan_deltas[1].merge_mode, DeltaMergeMode::Replace);
    let p0_first = plan_deltas[0]
        .delta
        .plan_checklist
        .as_ref()
        .expect("p0_first");
    assert_eq!(p0_first.items.len(), 2, "空白步骤必须被过滤");
    assert_eq!(
        p0_first.items[0].status,
        PlanChecklistItemStatus::InProgress
    );
    let p0_second = plan_deltas[1]
        .delta
        .plan_checklist
        .as_ref()
        .expect("p0_second");
    assert_eq!(
        p0_second.items[0].status,
        PlanChecklistItemStatus::Completed
    );
    assert_eq!(p0_second.items[1].status, PlanChecklistItemStatus::Unknown);
    assert!(!plan_deltas[1].delta.is_complete);

    // 验证子会话独立作用域与第 1 回合新锚点
    assert_eq!(
        plan_deltas[2].delta.item_key,
        "sub:codex-sub-plan-1:t0:plan"
    );
    assert_eq!(
        plan_deltas[2].delta.subagent_session_id.as_deref(),
        Some("codex-sub-plan-1")
    );
    assert!(plan_deltas[2].delta.is_complete);
    assert_eq!(plan_deltas[3].delta.item_key, "t1:plan");
    assert_ne!(
        plan_deltas[3].stamp.anchor_seq(),
        plan_deltas[0].stamp.anchor_seq()
    );
    assert!(plan_deltas[3].delta.is_complete);

    // 验证原有 CodexThreadItem::Plan 仍保持 ToolCall 兼容
    assert!(
        deltas.iter().any(|d| {
            d.delta.kind == TimelineItemKind::ToolCall
                && d.delta.text_delta.as_deref() == Some("compat-item-plan-text")
        }),
        "CodexThreadItem::Plan 原有 ToolCall 映射不得退化"
    );

    // 卸载会话排空快照后经 HostSnapshotReadAdapter::query_history_page 分页回读（主与子）
    host.app().unload_session(&sid).await;
    let Ok(CommandResponse::SessionHistoryPage(root_hist)) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
    else {
        panic!("expected SessionHistoryPage root");
    };
    let root_plans: Vec<_> = root_hist
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::PlanChecklist)
        .collect();
    assert_eq!(root_plans.len(), 2, "同回合两次更新落盘后仅留单条");
    assert_eq!(root_plans[0].plan_checklist.as_ref(), Some(p0_second));
    assert_eq!(
        root_plans[1].plan_checklist,
        Some(PlanChecklistPayload {
            title: Some("CODEX_PLAN_TITLE_SENTINEL_R2".to_owned()),
            items: vec![PlanChecklistItem {
                id: "step-1".to_owned(),
                text: "CODEX_R2_STEP_SENTINEL".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            }],
        })
    );

    let Ok(CommandResponse::SessionHistoryPage(sub_hist)) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: None,
                subagent_session_id: Some("codex-sub-plan-1".to_owned()),
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
    else {
        panic!("expected SessionHistoryPage sub");
    };
    let sub_plans: Vec<_> = sub_hist
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::PlanChecklist)
        .collect();
    assert_eq!(sub_plans.len(), 1);
    assert_eq!(
        sub_plans[0]
            .plan_checklist
            .as_ref()
            .map(|p| (p.title.as_deref(), p.items[0].text.as_str())),
        Some((None, "CODEX_SUB_STEP_SENTINEL"))
    );

    let child_pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("read pid_file")
        .trim()
        .parse()
        .expect("parse pid");
    host.shutdown().await;
    assert!(
        !live_os_process_ids()
            .expect("live_os_process_ids")
            .contains(&child_pid),
        "停机后 mock_codex_app_server 必须彻底退出"
    );

    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            "CODEX_PLAN_TITLE_SENTINEL_R1",
            "CODEX_PLAN_TITLE_SENTINEL_R2",
            "CODEX_STEP_1_SENTINEL",
            "CODEX_STEP_2_SENTINEL",
            "CODEX_SUB_STEP_SENTINEL",
            "CODEX_R2_STEP_SENTINEL",
            "ROGUE_TITLE_MUST_DROP",
            "ROGUE_STEP_MUST_DROP",
        ],
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_042_codex_unbound_turn_plan_updated_never_resets_watchdog() {
    let tmp = TempTestDir::new("acp042-codex-watchdog");
    let _log_guard = install_test_logger(&tmp);

    let mut env_overrides = BTreeMap::new();
    env_overrides.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    env_overrides.insert(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "plan_checklist_unbound_watchdog".to_owned(),
    );
    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides,
            ..HarnessCommandSpec::default()
        },
    );
    let (cfg, workspace) = build_host_config(&tmp, registry, Duration::from_millis(250));
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let mut watch_client = InProcessProtocolClient::connect_local_owner(&host).await;
    let _ = watch_client
        .subscribe_watch("watch-wd-plan", WatchTopic::SessionsSummary)
        .await
        .expect("subscribe SessionsSummary");

    let Ok(CommandResponse::SessionCreate(created)) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    let _ = client.subscribe_cursor("sub-wd", &sid, None).await;
    let Ok(_) = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "trigger-unbound-watchdog".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
    else {
        panic!("prompt failed");
    };

    let mut warning: Option<TurnIdleWarningPayload> = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && warning.is_none() {
        let Some(frame) = watch_client.next_frame(Duration::from_millis(100)).await else {
            continue;
        };
        if let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(summary),
            ..
        } = frame
            && let Some(item) = summary.into_iter().find(|s| s.session_id == sid)
        {
            warning = item.idle_warning;
        }
    }
    assert!(
        warning.is_some(),
        "未绑定外部 turn/plan/updated 不得重设看门狗，满阈值必须触发内存态 TurnIdleWarning"
    );

    let mut saw_error = false;
    let mut saw_plan = false;
    let check_dl = Instant::now() + Duration::from_millis(250);
    while Instant::now() < check_dl {
        let Some(frame) = client.next_frame(Duration::from_millis(50)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == "sub-wd"
        {
            if frame.delta.kind == TimelineItemKind::PlanChecklist {
                saw_plan = true;
            }
            if frame.delta.item_key.ends_with(":error") {
                saw_error = true;
            }
        }
    }
    assert!(!saw_error, "静默软提示不得自动强杀或报超时错误");
    assert!(
        !saw_plan,
        "未绑定外部 turn/plan/updated 不得产生任何 PlanChecklist"
    );

    host.shutdown().await;
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &["ROGUE_WATCHDOG_SENTINEL", "ROGUE_STEP_0"],
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_042_standard_acp_plan_and_plan_update_end_to_end_and_fallback() {
    let tmp = TempTestDir::new("acp042-acp");
    let _log_guard = install_test_logger(&tmp);

    let pid_file = tmp.sub("mock_acp.pid");
    let mut env_overrides = BTreeMap::new();
    env_overrides.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    env_overrides.insert("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned());
    env_overrides.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_file.to_string_lossy().into_owned(),
    );
    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "mock",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides,
            ..HarnessCommandSpec::default()
        },
    );
    let (cfg, workspace) = build_host_config(&tmp, registry, Duration::from_secs(8));
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let Ok(CommandResponse::SessionCreate(created)) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("acp-plan".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    let sub_id = "sub-acp-plan";
    let _ = client.subscribe_cursor(sub_id, &sid, None).await;

    for prompt in ["b05-plan-checklist-r1", "b05-plan-checklist-r2"] {
        let Ok(_) = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: prompt.to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
        else {
            panic!("prompt {prompt} failed");
        };
    }

    let deltas = collect_until_root_turns_finished(&mut client, sub_id, 2).await;
    let plan_deltas: Vec<&Delta> = deltas
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::PlanChecklist)
        .collect();
    // turn 0：v1 扁平 + v2 嵌套全完成 + 空数组清空 + Markdown checklist = 4 次；turn 1：1 次；共 5 次
    assert_eq!(plan_deltas.len(), 5);

    // 验证 turn 0 全部 4 次共享 t0:plan 与相同 anchor_seq
    for d in &plan_deltas[0..4] {
        assert_eq!(d.delta.item_key, "t0:plan");
        assert_eq!(d.stamp.anchor_seq(), plan_deltas[0].stamp.anchor_seq());
        assert_eq!(d.merge_mode, DeltaMergeMode::Replace);
    }
    let p_v1 = plan_deltas[0].delta.plan_checklist.as_ref().expect("v1");
    assert_eq!(p_v1.title.as_deref(), Some("ACP_PLAN_TITLE_SENTINEL_R1"));
    assert_eq!(p_v1.items[0].status, PlanChecklistItemStatus::Pending);
    assert_eq!(p_v1.items[1].status, PlanChecklistItemStatus::InProgress);
    assert_eq!(p_v1.items[2].status, PlanChecklistItemStatus::Unknown);
    assert!(!plan_deltas[0].delta.is_complete);

    assert!(plan_deltas[1].delta.is_complete);
    assert!(
        plan_deltas[2]
            .delta
            .plan_checklist
            .as_ref()
            .is_some_and(|p| p.items.is_empty())
    );
    assert!(!plan_deltas[2].delta.is_complete);

    let p_md = plan_deltas[3].delta.plan_checklist.as_ref().expect("md");
    assert_eq!(p_md.title.as_deref(), Some("ACP_MD_TITLE_SENTINEL"));
    assert_eq!(p_md.items.len(), 2);
    assert_eq!(p_md.items[0].status, PlanChecklistItemStatus::Completed);
    assert_eq!(p_md.items[1].status, PlanChecklistItemStatus::Pending);
    assert!(!plan_deltas[3].delta.is_complete);

    // 验证无条目非 checklist 纯文本 plan 安全回退 ReasoningBlock
    assert!(
        deltas.iter().any(|d| {
            d.delta.kind == TimelineItemKind::ReasoningBlock
                && d.delta.text_delta.as_deref() == Some("legacy-plain-plan-text")
        }),
        "无结构化条目的纯文本 plan 必须安全回退为 ReasoningBlock"
    );

    // 验证第 2 回合生成新锚点与 is_complete = true
    assert_eq!(plan_deltas[4].delta.item_key, "t1:plan");
    assert_ne!(
        plan_deltas[4].stamp.anchor_seq(),
        plan_deltas[0].stamp.anchor_seq()
    );
    assert!(plan_deltas[4].delta.is_complete);

    // 卸载会话并通过 SessionHistoryPage 核对仅落盘 2 条且为最新快照
    host.app().unload_session(&sid).await;
    let Ok(CommandResponse::SessionHistoryPage(history_page)) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
    else {
        panic!("expected SessionHistoryPage");
    };
    let hist_plans: Vec<_> = history_page
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::PlanChecklist)
        .collect();
    assert_eq!(hist_plans.len(), 2);
    assert_eq!(hist_plans[0].plan_checklist.as_ref(), Some(p_md));
    assert!(!hist_plans[0].is_complete);
    assert_eq!(
        hist_plans[1].plan_checklist,
        plan_deltas[4].delta.plan_checklist
    );
    assert!(hist_plans[1].is_complete);

    let acp_pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("read acp pid")
        .lines()
        .next()
        .expect("pid line")
        .trim()
        .parse()
        .expect("parse acp pid");
    host.shutdown().await;
    assert!(
        !live_os_process_ids()
            .expect("live_os_process_ids")
            .contains(&acp_pid),
        "停机后 mock_acp_harness 必须彻底退出"
    );
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            "ACP_PLAN_TITLE_SENTINEL_R1",
            "ACP_PLAN_TITLE_SENTINEL_R2",
            "ACP_STEP_1_SENTINEL",
            "ACP_STEP_2_SENTINEL",
            "ACP_STEP_3_SENTINEL",
            "ACP_MD_TITLE_SENTINEL",
            "ACP_MD_DONE_SENTINEL",
            "ACP_MD_TODO_SENTINEL",
            "ACP_R2_STEP_SENTINEL",
            "FOREIGN_ACP_MUST_DROP",
            "FOREIGN_ACP_STEP_DROP",
        ],
    );
}
