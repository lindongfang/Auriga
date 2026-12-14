//! `auriga-node` M2-2 主子会话树、非清脏历史恢复、`0ms` 子审批与 Pi 外部 ACP 端到端验收测试。
//!
//! 覆盖：`SESS-011`~`SESS-013`、`APPR-004`~`APPR-005`、`ACP-007`~`ACP-009`（`#[ignore]` L6 探针）。
#![allow(clippy::too_many_lines)]

mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_harness_protocol::{
    AcpLaunchConfig, AcpPromptResponse, SessionPromptParams as AcpPromptParams, connect_acp,
};
use auriga_node::test_support::HostSnapshotReadAdapter;
use auriga_node::test_support::control_port::{ControlStore, StoreReadiness};
use auriga_node::test_support::control_store::{
    CURRENT_CONTROL_SCHEMA_VERSION, ControlStoreConfig, SqliteControlStore,
};
use auriga_node::test_support::harness_adapter::HarnessRegistryConfig;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::snapshot::SnapshotReadSource;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_protocol::{
    AccessScope, ApprovalCardStatus, ApprovalDecidedResult, ClientKind, CommandPayload,
    CommandResponse, ContractErrorCategory, DeltaMergeMode, EmptyCommandParams,
    PermissionDecisionInput, ServerFrame, SessionCancelParams, SessionCreateParams,
    SessionHistoryPageParams, SessionPromptParams, SessionSubagentsListParams, StreamResumeCursor,
    SubagentDelegationPayload, SubagentStatus, SubscriptionCloseReason, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind, TurnPageDirectionWire,
};
use auriga_transcript_store::{TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig};
use rusqlite::{Connection, OpenFlags};
use serde_json::value::RawValue;

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, find_mock_acp_exe, mock_harness_registry,
    read_mock_counters,
};

fn start_e2e_host(
    data_dir: &Path,
    log_dir: &Path,
    registry: HarnessRegistryConfig,
) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = Duration::from_secs(15);
    cfg.bind_local_ipc = false;
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost")
}

fn mock_registry_with_counters(counters_file: &Path) -> HarnessRegistryConfig {
    let mut env_overrides = BTreeMap::new();
    env_overrides.insert(
        "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
        counters_file.to_string_lossy().into_owned(),
    );
    mock_harness_registry(env_overrides)
}

async fn create_session_and_sub(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    harness_id: &str,
    sub_id: &str,
) -> (String, TimelineGeneration) {
    let res = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: harness_id.to_owned(),
            title: Some(format!("e2e-{sub_id}")),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_create ok");
    let CommandResponse::SessionCreate(created) = res else {
        panic!("unexpected response");
    };
    let extra = client
        .subscribe_cursor(sub_id, &created.session_id, None)
        .await;
    assert!(extra.is_none(), "初次空流订阅不应收到意外帧: {extra:?}");
    (created.session_id, created.generation)
}

async fn send_prompt_ok(client: &mut InProcessProtocolClient, sid: &str, text: &str) {
    let res = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_prompt ok");
    assert!(matches!(res, CommandResponse::SessionPrompt(_)));
}

#[tokio::test]
async fn sess_011_subagent_tree_unforged_delegation_and_scoped_snapshot_queries() {
    let tmp = TempTestDir::new("m22-sess011");
    let counters = tmp.sub("counters.log");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");
    let host = start_e2e_host(
        &tmp.sub("data"),
        &tmp.sub("logs"),
        mock_registry_with_counters(&counters),
    );

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, gen_val) = create_session_and_sub(&mut owner, &ws, "mock", "s-tree").await;
    send_prompt_ok(&mut owner, &sid, "[SUBAGENT_TREE]").await;

    let mut saw_tree_done = false;
    let mut approval_id = None;
    let mut saw_forged_as_tool_call = false;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline && !saw_tree_done {
        let Some(frame) = owner.next_frame(Duration::from_millis(200)).await else {
            continue;
        };
        let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
        else {
            continue;
        };
        if subscription_id != "s-tree" {
            continue;
        }
        if frame.delta.kind == TimelineItemKind::ToolCall
            && frame.delta.text_delta.as_deref() == Some("Malformed Subagent")
        {
            assert_eq!(frame.delta.subagent_session_id, None);
            assert!(frame.delta.delegation.is_none());
            saw_forged_as_tool_call = true;
        }
        if let Some(card) = &frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
            && approval_id.is_none()
        {
            assert_eq!(card.subagent_session_id.as_deref(), Some("sub-alpha"));
            approval_id = Some(card.approval_id.clone());
            // 0ms 无等待立即通过子会话权限请求。
            let decided = owner
                .approval_decide(
                    &sid,
                    &card.approval_id,
                    PermissionDecisionInput::Selected {
                        option_id: "allow_once".to_owned(),
                    },
                )
                .await
                .expect("0ms subagent approval must succeed");
            assert_eq!(
                decided,
                ApprovalDecidedResult {
                    session_id: sid.clone(),
                    approval_id: card.approval_id.clone(),
                    applied: true,
                }
            );
        }
        if frame
            .delta
            .text_delta
            .as_deref()
            .is_some_and(|t| t.contains("tree-done:selected"))
        {
            saw_tree_done = true;
        }
    }
    assert!(saw_tree_done, "跨进程子树脚本未正常结束");
    assert!(
        saw_forged_as_tool_call,
        "缺 subagentSessionId 通知必须降级为 ToolCall"
    );
    assert!(approval_id.is_some(), "应收到子会话权限请求");

    // 校验根作用域、子作用域与嵌套子侧表。
    let root_subs = match owner
        .send_command(CommandPayload::SessionSubagentsList(
            SessionSubagentsListParams {
                session_id: sid.clone(),
                generation: Some(gen_val),
                parent_session_id: None,
            },
        ))
        .await
        .expect("list root subagents")
    {
        CommandResponse::SessionSubagentsList(r) => r,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(
        root_subs.subagents.len(),
        1,
        "缺失 subagentSessionId 不得写入侧表"
    );
    assert_eq!(root_subs.subagents[0].delegation_id, "del-alpha");
    assert_eq!(root_subs.subagents[0].parent_session_id, sid);
    assert_eq!(root_subs.subagents[0].status, SubagentStatus::Completed);
    assert!(root_subs.subagents[0].has_history);

    let nested_subs = match owner
        .send_command(CommandPayload::SessionSubagentsList(
            SessionSubagentsListParams {
                session_id: sid.clone(),
                generation: Some(gen_val),
                parent_session_id: Some("sub-alpha".to_owned()),
            },
        ))
        .await
        .expect("list nested subagents")
    {
        CommandResponse::SessionSubagentsList(r) => r,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(nested_subs.subagents.len(), 1);
    assert_eq!(nested_subs.subagents[0].subagent_session_id, "sub-beta");

    let alpha_page = match owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: Some(gen_val),
                subagent_session_id: Some("sub-alpha".to_owned()),
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("query sub-alpha history")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected {other:?}"),
    };
    assert!(
        alpha_page
            .items
            .iter()
            .all(|i| i.subagent_session_id.as_deref() == Some("sub-alpha"))
    );
    assert!(
        alpha_page
            .items
            .iter()
            .any(|i| i.text.contains("alpha-1 alpha-2"))
    );
    assert!(
        !alpha_page.items.iter().any(|i| i.text.contains("beta-1")),
        "sub-alpha 分页不得混入 sub-beta 文本"
    );

    drop(owner);
    host.shutdown().await;
}

#[tokio::test]
async fn sess_012_subagent_turn_finish_isolates_sibling_and_cancel_closes_tree() {
    let tmp = TempTestDir::new("m22-sess012");
    let counters = tmp.sub("counters.log");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");
    let host = start_e2e_host(
        &tmp.sub("data"),
        &tmp.sub("logs"),
        mock_registry_with_counters(&counters),
    );

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, _gen_val) = create_session_and_sub(&mut owner, &ws, "mock", "s-iso").await;
    send_prompt_ok(&mut owner, &sid, "[SUBAGENT_FINISH_ISOLATION]").await;

    let mut alpha_cancelled_card = false;
    let mut decided_beta = false;
    let mut iso_summary = None;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline && iso_summary.is_none() {
        let Some(frame) = owner.next_frame(Duration::from_millis(200)).await else {
            continue;
        };
        let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
        else {
            continue;
        };
        if subscription_id != "s-iso" {
            continue;
        }
        if let Some(card) = &frame.delta.approval_card {
            if card.subagent_session_id.as_deref() == Some("sub-alpha")
                && card.status == ApprovalCardStatus::Cancelled
            {
                alpha_cancelled_card = true;
            }
            if card.subagent_session_id.as_deref() == Some("sub-beta")
                && card.status == ApprovalCardStatus::Pending
                && !decided_beta
            {
                // 等待 sub-alpha 被孤立关闭之后再裁决 sub-beta，证明兄弟不受波及。
                if !alpha_cancelled_card {
                    tokio::time::sleep(Duration::from_millis(90)).await;
                }
                let res = owner
                    .approval_decide(
                        &sid,
                        &card.approval_id,
                        PermissionDecisionInput::Selected {
                            option_id: "allow_once".to_owned(),
                        },
                    )
                    .await
                    .expect("sub-beta approval decide must still succeed");
                assert!(res.applied);
                decided_beta = true;
            }
        }
        if let Some(t) = &frame.delta.text_delta
            && t.contains("iso:")
        {
            iso_summary = Some(t.clone());
        }
    }
    assert!(
        alpha_cancelled_card,
        "sub-alpha 审批必须收到自动 Cancelled 卡片"
    );
    assert!(decided_beta, "sub-beta 必须能够继续完成裁决");
    assert!(
        iso_summary
            .as_deref()
            .is_some_and(|s| s.contains("iso:cancelled:selected")),
        "mock 回传必须严格确认 alpha cancelled 且 beta selected: {iso_summary:?}"
    );

    // 2. 启动 SLOW_CANCEL 并验证主取消关闭。
    send_prompt_ok(&mut owner, &sid, "[SLOW_CANCEL] wait").await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let cancel_res = owner
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await
        .expect("cancel ok");
    assert!(matches!(cancel_res, CommandResponse::SessionCancel(_)));

    drop(owner);
    host.shutdown().await;
}

#[tokio::test]
async fn sess_013_mid_turn_lagged_flush_keeps_dirty_and_cold_snapshot_zero_spawn() {
    let tmp = TempTestDir::new("m22-sess013");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let counters = tmp.sub("counters.log");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");

    let host = start_e2e_host(&data_dir, &log_dir, mock_registry_with_counters(&counters));
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, gen1) = create_session_and_sub(&mut owner, &ws, "mock", "s-lag").await;

    // 1. BURST:600 溢出 512 帧回放环并等待结束。
    send_prompt_ok(&mut owner, &sid, "[BURST:600]").await;
    let mut turn1_done = false;
    let d1 = Instant::now() + Duration::from_secs(10);
    while Instant::now() < d1 && !turn1_done {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            owner.next_frame(Duration::from_millis(150)).await
            && frame.delta.item_key.ends_with(":turn_end")
        {
            turn1_done = true;
        }
    }
    assert!(turn1_done, "BURST:600 应完整收尾");

    // 2. 开启 [SUBAGENT_TREE] 使主/子会话进入活跃脏写入并停在审批等待态（active_dirty_sessions 保留）。
    send_prompt_ok(&mut owner, &sid, "[SUBAGENT_TREE]").await;
    let mut pending_appr_id = None;
    let d2 = Instant::now() + Duration::from_secs(10);
    while Instant::now() < d2 && pending_appr_id.is_none() {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_millis(150)).await
            && subscription_id == "s-lag"
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            pending_appr_id = Some(card.approval_id);
        }
    }
    let pending_aid = pending_appr_id.expect("Turn 2 应挂起在子审批节点");

    // 用过期游标订阅，必然触发 StreamLagged 与 SubscriptionClosed(Lagged)。
    let mut first_opt = owner
        .subscribe_cursor(
            "s-stale",
            &sid,
            Some(StreamResumeCursor {
                generation: gen1,
                last_event_seq: 1,
            }),
        )
        .await;
    let mut watermark = None;
    let mut saw_closed_lagged = false;
    let lag_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < lag_deadline && (watermark.is_none() || !saw_closed_lagged) {
        let frame = match first_opt.take() {
            Some(f) => Some(f),
            None => owner.next_frame(Duration::from_millis(150)).await,
        };
        let Some(f) = frame else {
            continue;
        };
        match f {
            ServerFrame::StreamLagged {
                subscription_id,
                notice,
            } if subscription_id == "s-stale" => {
                watermark = Some(notice.watermark_event_seq);
            }
            ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: SubscriptionCloseReason::Lagged,
            } if subscription_id == "s-stale" => {
                saw_closed_lagged = true;
            }
            _ => {}
        }
    }
    let watermark = watermark.expect("过期游标必须收到 StreamLagged");
    assert!(
        saw_closed_lagged,
        "StreamLagged 后必须伴随 SubscriptionClosed(Lagged)"
    );

    // 立即只读查询主/子 SessionHistoryPage（触发 HostSnapshotWriteAdapter::flush_pending_keep_dirty）。
    let root_page = match owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: Some(gen1),
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(50),
            },
        ))
        .await
        .expect("mid-turn root SessionHistoryPage ok")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected {other:?}"),
    };
    let sub_page = match owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: Some(gen1),
                subagent_session_id: Some("sub-alpha".to_owned()),
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: Some(50),
            },
        ))
        .await
        .expect("mid-turn sub SessionHistoryPage ok")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected {other:?}"),
    };
    assert!(
        root_page.persisted_watermark_seq >= watermark,
        "非清脏预刷后 persisted_watermark_seq ({}) 应覆盖 lagged 水位 ({watermark})",
        root_page.persisted_watermark_seq
    );
    assert!(!root_page.items.is_empty());
    assert!(
        sub_page
            .items
            .iter()
            .any(|i| i.text.contains("alpha-1 alpha-2")),
        "mid-turn 子会话快照补齐应完整含 sub-alpha 在途正文"
    );

    // 直接只读核对 transcript.db：active_dirty_sessions 脏标记必须完整保留！
    let ro_ts = Connection::open_with_flags(
        data_dir.join("transcript.db"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("open transcript.db ro");
    let dirty_cnt: i64 = ro_ts
        .query_row(
            "SELECT COUNT(*) FROM active_dirty_sessions WHERE root_session_id = ?1",
            rusqlite::params![sid],
            |r| r.get(0),
        )
        .expect("query dirty");
    assert_eq!(dirty_cnt, 1, "运行中 SessionHistoryPage 绝不能清除脏标记");
    drop(ro_ts);

    // 按 persisted_watermark_seq 重连订阅不再触发 StreamLagged，然后批准子审批直至回合完整结束。
    let resume_res = owner
        .subscribe_cursor(
            "s-ok-resume",
            &sid,
            Some(StreamResumeCursor {
                generation: gen1,
                last_event_seq: root_page.persisted_watermark_seq,
            }),
        )
        .await;
    assert!(
        !matches!(resume_res, Some(ServerFrame::StreamLagged { .. })),
        "基于 persistedWatermarkSeq 续接不得再触发 StreamLagged"
    );
    assert!(
        owner
            .approval_decide(
                &sid,
                &pending_aid,
                PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            )
            .await
            .is_ok()
    );

    // 收集 s-ok-resume 直到根回合 turn_end，验证所有续接实时增量紧随快照水位严格递增、零重复且完结回合。
    let mut resumed_seqs = Vec::new();
    let mut saw_resumed_tree_done = false;
    let mut saw_resumed_turn_end = false;
    let d3 = Instant::now() + Duration::from_secs(10);
    while Instant::now() < d3 && !saw_resumed_turn_end {
        let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_millis(150)).await
        else {
            continue;
        };
        if subscription_id != "s-ok-resume" {
            continue;
        }
        let seq = frame.stamp.event_seq().get();
        assert!(
            seq > root_page.persisted_watermark_seq,
            "重续实时帧 seq={seq} 不得重复回放 <= persisted_watermark_seq ({})",
            root_page.persisted_watermark_seq
        );
        if let Some(&last) = resumed_seqs.last() {
            assert!(seq > last, "重续事件序号必须严格单调递增: {last} -> {seq}");
        }
        resumed_seqs.push(seq);
        if frame
            .delta
            .text_delta
            .as_deref()
            .is_some_and(|t| t.contains("tree-done:selected"))
        {
            saw_resumed_tree_done = true;
        }
        if frame.delta.subagent_session_id.is_none() && frame.delta.item_key.ends_with(":turn_end")
        {
            saw_resumed_turn_end = true;
        }
    }
    assert!(
        saw_resumed_tree_done && saw_resumed_turn_end,
        "重续期间应收到 tree-done:selected 与根回合 turn_end (tree_done={saw_resumed_tree_done}, turn_end={saw_resumed_turn_end})"
    );
    // 验证快照水印与重续末尾序号紧邻连续衔接：[persisted_watermark_seq + 1 ..= final_seq]。
    let final_seq = *resumed_seqs.last().expect("at least one resumed frame");
    assert_eq!(
        resumed_seqs.first().copied(),
        Some(root_page.persisted_watermark_seq + 1),
        "重续首帧应紧接快照已落盘水位，零丢帧"
    );
    assert_eq!(
        resumed_seqs.len(),
        usize::try_from(final_seq - root_page.persisted_watermark_seq).unwrap_or(0),
        "重续后尾段序列 [{}..={final_seq}] 必须完全连续无缺口",
        root_page.persisted_watermark_seq + 1
    );

    drop(owner);
    host.shutdown().await;

    // 3. 冷重启新宿主（传入空注册表验证绝不派生任何子进程），零进程直查历史分页与侧表！
    let _ = fs::remove_file(&counters);
    let cold_reopened = start_e2e_host(&data_dir, &log_dir, HarnessRegistryConfig::new());
    let mut cold_owner = InProcessProtocolClient::connect_local_owner(&cold_reopened).await;
    let cold_page = match cold_owner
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
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .expect("cold history query ok")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected {other:?}"),
    };
    assert!(!cold_page.items.is_empty());
    assert!(read_mock_counters(&counters).is_empty());

    drop(cold_owner);
    cold_reopened.shutdown().await;
}

#[tokio::test]
async fn appr_004_005_v3_migration_and_redacted_subagent_audit() {
    let tmp = TempTestDir::new("m22-appr005");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let counters = tmp.sub("counters.log");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&ws).expect("ws");

    // 1. 预先构造 v2 control.db 并植入一条旧版审批审计记录。
    let db_path = data_dir.join("control.db");
    {
        let conn = Connection::open(&db_path).expect("seed v2 db");
        conn.execute_batch(
            "CREATE TABLE workspaces (workspace_id TEXT PRIMARY KEY, canonical_path TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, created_at_ms INTEGER NOT NULL);
             CREATE TABLE sessions (session_id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, harness_id TEXT NOT NULL, native_session_id TEXT, title TEXT, archived INTEGER NOT NULL DEFAULT 0, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL);
             CREATE TABLE command_idempotency (client_id TEXT NOT NULL, request_id TEXT NOT NULL, fingerprint TEXT NOT NULL, outcome_json TEXT NOT NULL, created_at_ms INTEGER NOT NULL, PRIMARY KEY (client_id, request_id));
             CREATE TABLE approval_audit (audit_id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, approval_id TEXT NOT NULL, decision TEXT NOT NULL, selected_option_id TEXT, source_channel TEXT NOT NULL, source_actor TEXT NOT NULL, decided_at_ms INTEGER NOT NULL, UNIQUE (session_id, approval_id));
             INSERT INTO approval_audit (session_id, approval_id, decision, selected_option_id, source_channel, source_actor, decided_at_ms)
             VALUES ('legacy-s2', 'legacy-appr', 'selected', 'allow_once', 'in_process', 'local:owner', 123456);
             PRAGMA user_version = 2;",
        )
        .expect("seed v2 schema & row");
    }

    let host = start_e2e_host(&data_dir, &log_dir, mock_registry_with_counters(&counters));
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-m22-sub");
    let mut remote = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let (sid, _) = create_session_and_sub(&mut owner, &ws, "mock", "s-appr5").await;
    let prompt_secret = "AURIGA_E2E_SUB_PROMPT_SECRET_8822";
    send_prompt_ok(
        &mut owner,
        &sid,
        &format!("[SUBAGENT_TREE] {prompt_secret}"),
    )
    .await;

    let mut appr_id = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && appr_id.is_none() {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_millis(150)).await
            && subscription_id == "s-appr5"
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            assert_eq!(card.subagent_session_id.as_deref(), Some("sub-alpha"));
            appr_id = Some(card.approval_id);
        }
    }
    let aid = appr_id.expect("应收到子会话权限卡");
    let res = remote
        .approval_decide(
            &sid,
            &aid,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        )
        .await
        .expect("remote subagent 0ms approval ok");
    assert!(res.applied);

    tokio::time::sleep(Duration::from_millis(150)).await;
    drop(owner);
    drop(remote);
    host.shutdown().await;

    // 校验 control.db 已升级至 v3、旧记录保留且 subagent_session_id 已审计落盘。
    let store =
        SqliteControlStore::open(&db_path, ControlStoreConfig::default()).expect("reopen v3");
    assert_eq!(
        store.readiness(),
        Ok(StoreReadiness {
            schema_version: CURRENT_CONTROL_SCHEMA_VERSION
        })
    );
    let legacy = store
        .list_approval_audits("legacy-s2")
        .expect("legacy audit");
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].subagent_session_id, None);

    let sub_audits = store.list_approval_audits(&sid).expect("new audit");
    assert_eq!(sub_audits.len(), 1);
    assert_eq!(
        sub_audits[0].subagent_session_id.as_deref(),
        Some("sub-alpha")
    );
    assert_eq!(sub_audits[0].source_actor, "device:dev-m22-sub");
    store.shutdown().expect("shutdown store");

    assert_dir_zero_secret_occurrences(&data_dir, &["AURIGA_E2E_SUB_SECRET_7733"]);
    assert_dir_zero_secret_occurrences(&log_dir, &[prompt_secret, "AURIGA_E2E_SUB_SECRET_7733"]);
}

#[tokio::test]
async fn acp_007_008_pi_compat_versionless_and_method_not_found_isolation() {
    let exe = find_mock_acp_exe();
    let cfg_json = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_PI_ACP_CMD" => Some(exe.to_string_lossy().into_owned()),
        "AURIGA_PI_ACP_ARGS" => Some(r#"["--role=pi-mock"]"#.to_owned()),
        _ => None,
    })
    .expect("driver catalog");
    let pi_spec = cfg_json.get("pi").expect("pi registered via json args");
    assert_eq!(pi_spec.args, vec![OsString::from("--role=pi-mock")]);

    let cfg_ws = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_PI_ACP_CMD" => Some(exe.to_string_lossy().into_owned()),
        "AURIGA_PI_ACP_ARGS" => Some("--role=pi-mock --extra".to_owned()),
        _ => None,
    })
    .expect("driver catalog");
    assert_eq!(cfg_ws.get("pi").expect("ws args").args.len(), 2);

    let tmp = TempTestDir::new("m22-pi");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let host = start_e2e_host(&tmp.sub("data"), &tmp.sub("logs"), cfg_json);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, _) = create_session_and_sub(&mut owner, &ws, "pi", "s-pi").await;
    send_prompt_ok(&mut owner, &sid, "[PI_PLAN_CHECK]").await;

    let mut saw_reasoning = false;
    let mut saw_ok = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !saw_ok {
        let Some(frame) = owner.next_frame(Duration::from_millis(150)).await else {
            continue;
        };
        let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
        else {
            continue;
        };
        if subscription_id != "s-pi" {
            continue;
        }
        assert_ne!(
            frame.delta.kind,
            TimelineItemKind::ApprovalCard,
            "plan 更新绝不能映射为 ApprovalCard"
        );
        if frame.delta.kind == TimelineItemKind::ReasoningBlock
            && frame.delta.text_delta.as_deref() == Some("step-1 inspect")
        {
            saw_reasoning = true;
        }
        if frame
            .delta
            .text_delta
            .as_deref()
            .is_some_and(|t| t.contains("pi-compat-ok:isolated-32601"))
        {
            saw_ok = true;
        }
    }
    assert!(saw_reasoning, "plan 应映射为 ReasoningBlock");
    assert!(
        saw_ok,
        "无 version 的标准 Pi ACP 与未声明反向委托 -32601 隔离应正常完成"
    );

    drop(owner);
    host.shutdown().await;

    // 驱动层直接核验 Pi 协商结果 agentInfo.version == None 且可正常创建与完成回合。
    let reg = ManagedProcessRegistry::new();
    let mut proc_spec = ManagedProcessSpec::new(&exe);
    proc_spec.args.push(OsString::from("--role=pi-mock"));
    proc_spec.cwd = Some(ws.clone());
    let (conn, _rx) = connect_acp(reg, AcpLaunchConfig::new(proc_spec))
        .await
        .expect("connect pi-mock");
    assert_eq!(
        conn.negotiated_info()
            .agent_info
            .as_ref()
            .and_then(|a| a.version.as_deref()),
        None
    );
    let created = conn
        .session_new(&auriga_harness_protocol::SessionNewParams {
            cwd: ws.to_string_lossy().into_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("session_new must work");
    let raw_blk =
        RawValue::from_string(r#"{"type":"text","text":"ping"}"#.to_owned()).expect("raw");
    let prompt_out = conn
        .session_prompt(&AcpPromptParams {
            session_id: created.session_id,
            prompt: vec![raw_blk],
            extra: BTreeMap::new(),
        })
        .await
        .expect("prompt must succeed");
    let AcpPromptResponse::Finished(finished) = prompt_out else {
        panic!("expected a completed ACP v1 prompt");
    };
    assert_eq!(finished.stop_reason, "end_turn");
    conn.shutdown().await.expect("shutdown pi-mock conn");
}

#[tokio::test]
#[ignore = "PV6 Release 首屏性能门禁（cargo test --release -p auriga-node -- --ignored sess_013_ --test-threads=1 --nocapture）"]
async fn sess_013_cold_snapshot_first_screen_under_200ms() {
    let tmp = TempTestDir::new("m22-pv6");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let counters = tmp.sub("counters.log");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");

    let host = start_e2e_host(&data_dir, &log_dir, mock_registry_with_counters(&counters));
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, gen1) = create_session_and_sub(&mut owner, &ws, "mock", "s-pv6-seed").await;
    drop(owner);
    host.shutdown().await;

    {
        let store = TranscriptStore::open(
            data_dir.join("transcript.db"),
            data_dir.join("blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("open transcript for seeding");
        let mut seq = 1_u64;
        for turn in 0..55_u32 {
            for (kind, text) in [
                (TimelineItemKind::UserPrompt, format!("user turn {turn}")),
                (
                    TimelineItemKind::AssistantMessage,
                    format!("assistant turn {turn}"),
                ),
            ] {
                let nz = NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN);
                let _ = store.append_delta(TranscriptDeltaEntry {
                    root_session_id: sid.clone(),
                    stamp: TimelineEventStamp::try_new_anchor(gen1, nz).expect("stamp"),
                    merge_mode: DeltaMergeMode::Append,
                    delta: TimelineDelta {
                        display: None,
                        item_key: format!("k-{seq}"),
                        kind,
                        turn_index: turn,
                        is_complete: true,
                        text_delta: Some(text),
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
                });
                seq += 1;
            }
        }
        let nz_del = NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN);
        let _ = store.append_delta(TranscriptDeltaEntry {
            root_session_id: sid.clone(),
            stamp: TimelineEventStamp::try_new_anchor(gen1, nz_del).expect("stamp del"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "del-pv6".to_owned(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: 54,
                is_complete: true,
                text_delta: None,
                subagent_session_id: None,
                delegation: Some(SubagentDelegationPayload {
                    delegation_id: "del-pv6".to_owned(),
                    subagent_session_id: "sub-pv6".to_owned(),
                    parent_session_id: sid.clone(),
                    parent_tool_call_id: None,
                    title: "pv6-sub".to_owned(),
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
        });
        seq += 1;
        let nz_sub = NonZeroU64::new(seq).unwrap_or(NonZeroU64::MIN);
        let _ = store.append_delta(TranscriptDeltaEntry {
            root_session_id: sid.clone(),
            stamp: TimelineEventStamp::try_new_anchor(gen1, nz_sub).expect("stamp sub"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "k-sub-pv6".to_owned(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index: 0,
                is_complete: true,
                text_delta: Some("sub pv6 out".to_owned()),
                subagent_session_id: Some("sub-pv6".to_owned()),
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
        });
        store.flush_session_clean(&sid).expect("flush clean");
        store.shutdown().expect("shutdown store");
    }

    let _ = fs::remove_file(&counters);
    let cold_host = start_e2e_host(&data_dir, &log_dir, HarnessRegistryConfig::new());
    let mut cold_owner = InProcessProtocolClient::connect_local_owner(&cold_host).await;

    let t0 = Instant::now();
    let page = match cold_owner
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
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("pv6 history page")
    {
        CommandResponse::SessionHistoryPage(p) => p,
        other => panic!("unexpected {other:?}"),
    };
    let subs = match cold_owner
        .send_command(CommandPayload::SessionSubagentsList(
            SessionSubagentsListParams {
                session_id: sid,
                generation: None,
                parent_session_id: None,
            },
        ))
        .await
        .expect("pv6 subagents list")
    {
        CommandResponse::SessionSubagentsList(l) => l,
        other => panic!("unexpected {other:?}"),
    };
    let status = match cold_owner
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("pv6 host status")
    {
        CommandResponse::HostStatus(s) => s,
        other => panic!("unexpected {other:?}"),
    };
    let elapsed_ms = t0.elapsed().as_millis();
    eprintln!("PV6_COLD_FIRST_SCREEN_MS={elapsed_ms}");

    assert_eq!(page.items.len(), 41);
    assert_eq!(subs.subagents.len(), 1);
    assert_eq!(subs.subagents[0].subagent_session_id, "sub-pv6");
    assert!(subs.subagents[0].has_history);
    assert_eq!(status.active_sessions, 0);
    assert!(
        elapsed_ms <= 200,
        "PV6 冷重启首屏查询耗时 {elapsed_ms} ms 超过 200 ms 红线"
    );
    assert!(read_mock_counters(&counters).is_empty());

    drop(cold_owner);
    cold_host.shutdown().await;
}

#[test]
fn trns_host_read_adapter_unavailable_fails_closed() {
    let adapter = HostSnapshotReadAdapter::unavailable();
    let page_err = adapter
        .query_history_page(
            "s-unavail",
            None,
            None,
            TurnPageDirectionWire::BackwardFromLatest,
            None,
            10,
        )
        .expect_err("unavailable read adapter must fail closed on query_history_page");
    assert_eq!(page_err, ContractErrorCategory::InternalUnavailable);

    let sub_err = adapter
        .list_subagents("s-unavail", None, None)
        .expect_err("unavailable read adapter must fail closed on list_subagents");
    assert_eq!(sub_err, ContractErrorCategory::InternalUnavailable);
}

#[tokio::test]
#[ignore = "L6 真实外部探针：需设置 AURIGA_CODEX_APP_SERVER_CMD 后手工执行"]
async fn acp_009_real_codex_app_server_probe() {
    let cmd = std::env::var("AURIGA_CODEX_APP_SERVER_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| panic!("未配置 AURIGA_CODEX_APP_SERVER_CMD，拒绝假绿通过"));
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map_or_else(
            || panic!("未找到 USERPROFILE/HOME，无法验证 ~/.codex/auth.json"),
            std::path::PathBuf::from,
        );
    let auth_path = home.join(".codex").join("auth.json");
    assert!(
        auth_path.is_file(),
        "未发现 {}，拒绝在未鉴权状态下假绿通过",
        auth_path.display()
    );

    let tmp = TempTestDir::new("m22-acp009-codex");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("ws");
    let registry = HarnessRegistryConfig::from_lookup(|k| {
        if k == "AURIGA_CODEX_APP_SERVER_CMD" {
            Some(cmd.clone())
        } else {
            None
        }
    })
    .expect("driver catalog");
    let host = start_e2e_host(&tmp.sub("data"), &log_dir, registry);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (sid, _) = create_session_and_sub(&mut owner, &ws, "codex", "s-real-codex").await;
    send_prompt_ok(&mut owner, &sid, "Reply with OK only.").await;
    let frame = owner
        .next_frame(Duration::from_secs(30))
        .await
        .expect("codex real prompt should emit at least one frame");
    assert!(matches!(frame, ServerFrame::StreamDelta { .. }));
    drop(owner);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&log_dir, &["sk-", "Bearer "]);
}

#[tokio::test]
#[ignore = "L6 真实外部探针：需设置 AURIGA_PI_ACP_CMD 后手工执行"]
async fn acp_009_real_pi_acp_probe() {
    let cmd = std::env::var("AURIGA_PI_ACP_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| panic!("未配置 AURIGA_PI_ACP_CMD，拒绝假绿通过"));
    let mut proc_spec = ManagedProcessSpec::new(cmd);
    for a in HarnessRegistryConfig::from_env()
        .expect("driver catalog")
        .get("pi")
        .map_or(&[][..], |s| s.args.as_slice())
    {
        proc_spec.args.push(a.clone());
    }
    proc_spec.cwd = Some(std::env::current_dir().expect("cwd"));
    let reg = ManagedProcessRegistry::new();
    let (conn, _rx) = connect_acp(Arc::clone(&reg), AcpLaunchConfig::new(proc_spec))
        .await
        .expect("connect real pi acp");
    conn.shutdown().await.expect("shutdown real pi");
}
