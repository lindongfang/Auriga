//! `TRNS-024` 集成验收测试：`PlanChecklist` v5 持久化、同批/跨批 `Replace` 原位覆写、
//! `is_complete` 可逆更新、单帧抗膨胀预算、L1 冷态压缩豁免与 `revert_session_turns` 换代分页还原。

#![allow(missing_docs)]

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use auriga_protocol::{
    DeltaMergeMode, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
    TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    CURRENT_TRANSCRIPT_SCHEMA_VERSION, ColdCompactionRequest, MAX_PLAN_CHECKLIST_ITEM_ID_BYTES,
    MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES, MAX_PLAN_CHECKLIST_ITEMS, MAX_PLAN_CHECKLIST_PAYLOAD_BYTES,
    MAX_PLAN_CHECKLIST_TITLE_BYTES, TranscriptDeltaEntry, TranscriptError, TranscriptStore,
    TranscriptStoreConfig, TurnPageDirection,
};
use rusqlite::{Connection, OpenFlags};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

fn checklist_delta(
    item_key: &str,
    turn_index: u32,
    is_complete: bool,
    subagent_session_id: Option<&str>,
    payload: PlanChecklistPayload,
) -> TimelineDelta {
    TimelineDelta {
        display: None,
        item_key: item_key.to_owned(),
        kind: TimelineItemKind::PlanChecklist,
        turn_index,
        is_complete,
        text_delta: None,
        subagent_session_id: subagent_session_id.map(str::to_owned),
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: Some(payload),
        elicitation_card: None,
        diagnostic_notice: None,
        created_at_ms: None,
    }
}

fn query_raw_event_state(
    db_path: &Path,
    sid: &str,
    gen_tok: &str,
    anchor_seq: u64,
) -> (usize, i64, String) {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|e| panic!("只读打开 transcript.db 失败：{e}"));
    let count_i64: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transcript_events WHERE root_session_id = ?1 AND generation = ?2 AND anchor_seq = ?3",
            rusqlite::params![sid, gen_tok, i64::try_from(anchor_seq).unwrap_or(i64::MAX)],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("查询锚点行数失败：{e}"));
    let count = usize::try_from(count_i64).unwrap_or(0);
    let (is_complete, payload_json): (i64, String) = conn
        .query_row(
            "SELECT is_complete, payload_json FROM transcript_events WHERE root_session_id = ?1 AND generation = ?2 AND anchor_seq = ?3",
            rusqlite::params![sid, gen_tok, i64::try_from(anchor_seq).unwrap_or(i64::MAX)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|e| panic!("查询锚点状态失败：{e}"));
    (count, is_complete, payload_json)
}

#[test]
#[allow(clippy::too_many_lines)]
fn trns_024_plan_checklist_in_place_replace_anti_bloat_cold_exempt_and_revert() {
    let root = unique_temp_dir("trns024");
    fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
    let db_path = root.join("transcript.db");
    let blobs_dir = root.join("blobs");

    assert_eq!(CURRENT_TRANSCRIPT_SCHEMA_VERSION, 7);
    let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
        .unwrap_or_else(|e| panic!("open store 失败：{e}"));

    let g1 = TimelineGeneration::new(0x2401, 1);
    let g2 = TimelineGeneration::new(0x2401, 2);
    let sid = "sess-plan-b05";
    let g1_tok = g1.encode_token();

    let anchor_plan = NonZeroU64::new(1).unwrap_or_else(|| unreachable!());
    let anchor_tool = NonZeroU64::new(2).unwrap_or_else(|| unreachable!());
    let anchor_turn1_plan = NonZeroU64::new(3).unwrap_or_else(|| unreachable!());

    // 1. 同批内多次 Replace 更新同一 anchor_seq（先未完成，再全部完成 -> is_complete = true）
    let snap_v1 = PlanChecklistPayload {
        title: Some("第一轮计划".to_owned()),
        items: vec![
            PlanChecklistItem {
                id: "step-1".to_owned(),
                text: "分析代码".to_owned(),
                status: PlanChecklistItemStatus::InProgress,
            },
            PlanChecklistItem {
                id: "step-2".to_owned(),
                text: "编写测试".to_owned(),
                status: PlanChecklistItemStatus::Pending,
            },
        ],
    };
    let snap_v2_done = PlanChecklistPayload {
        title: Some("第一轮计划".to_owned()),
        items: vec![
            PlanChecklistItem {
                id: "step-1".to_owned(),
                text: "分析代码".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            },
            PlanChecklistItem {
                id: "step-2".to_owned(),
                text: "编写测试".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            },
        ],
    };

    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(1).unwrap_or_else(|| unreachable!()),
            anchor_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t0:plan", 0, false, None, snap_v1),
    });
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(2).unwrap_or_else(|| unreachable!()),
            anchor_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t0:plan", 0, true, None, snap_v2_done.clone()),
    });
    store
        .flush_pending_keep_dirty(sid)
        .unwrap_or_else(|e| panic!("{e}"));

    let (count1, complete1, _) = query_raw_event_state(&db_path, sid, &g1_tok, 1);
    assert_eq!(count1, 1, "同批多次 Replace 仅能保留单行记录");
    assert_eq!(complete1, 1);

    // 2. 跨批在全完成态后新增未完成项，验证 is_complete 可逆回落为 false（不被旧 MAX 锁死）
    let snap_v3_reopened = PlanChecklistPayload {
        title: Some("第一轮计划（扩展）".to_owned()),
        items: vec![
            PlanChecklistItem {
                id: "step-1".to_owned(),
                text: "分析代码".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            },
            PlanChecklistItem {
                id: "step-2".to_owned(),
                text: "编写测试".to_owned(),
                status: PlanChecklistItemStatus::Completed,
            },
            PlanChecklistItem {
                id: "step-3".to_owned(),
                text: "补充回归验证".to_owned(),
                status: PlanChecklistItemStatus::InProgress,
            },
        ],
    };
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(3).unwrap_or_else(|| unreachable!()),
            anchor_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t0:plan", 0, false, None, snap_v3_reopened.clone()),
    });
    store
        .flush_pending_keep_dirty(sid)
        .unwrap_or_else(|e| panic!("{e}"));

    let (count2, complete2, _) = query_raw_event_state(&db_path, sid, &g1_tok, 1);
    assert_eq!(count2, 1, "跨批 Replace 仍仅能保留单行记录");
    assert_eq!(
        complete2, 0,
        "新增未完成项后 is_complete 必须随最新快照回落为 0"
    );

    // 显式清空 items: [] 时也必须立即落盘覆写旧快照且 is_complete = 0
    let snap_cleared = PlanChecklistPayload {
        title: None,
        items: Vec::new(),
    };
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(4).unwrap_or_else(|| unreachable!()),
            anchor_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t0:plan", 0, false, None, snap_cleared.clone()),
    });
    store
        .flush_pending_keep_dirty(sid)
        .unwrap_or_else(|e| panic!("{e}"));
    let (count_cleared, complete_cleared, json_cleared) =
        query_raw_event_state(&db_path, sid, &g1_tok, 1);
    assert_eq!(count_cleared, 1);
    assert_eq!(complete_cleared, 0);
    let decoded_cleared: TimelineDelta =
        serde_json::from_str(&json_cleared).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded_cleared.plan_checklist, Some(snap_cleared));

    // 随后写回最终版 snap_v3_reopened，并对照验证常规 AssistantMessage 仍保持 MAX(is_complete) 粘滞语义
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(5).unwrap_or_else(|| unreachable!()),
            anchor_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t0:plan", 0, false, None, snap_v3_reopened.clone()),
    });
    let anchor_msg = NonZeroU64::new(10).unwrap_or_else(|| unreachable!());
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(10).unwrap_or_else(|| unreachable!()),
            anchor_msg,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t0:msg-sticky".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("done".to_owned()),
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
    store
        .flush_pending_keep_dirty(sid)
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(11).unwrap_or_else(|| unreachable!()),
            anchor_msg,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t0:msg-sticky".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: false,
            text_delta: Some("updated".to_owned()),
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
    store
        .flush_pending_keep_dirty(sid)
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, msg_complete, _) = query_raw_event_state(&db_path, sid, &g1_tok, 10);
    assert_eq!(
        msg_complete, 1,
        "非 PlanChecklist 条目必须维持既有 MAX(is_complete) 粘滞语义"
    );

    // 3. 写入同回合长 ToolCall 作为 L1 冷态折叠对照组 + 轮次 1 超大 PlanChecklist 抗膨胀测试
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(12).unwrap_or_else(|| unreachable!()),
            anchor_tool,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: TimelineDelta {
            display: None,
            item_key: "t0:tool-1".to_owned(),
            kind: TimelineItemKind::ToolCall,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("TOOL_OUTPUT_".repeat(200)),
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

    let huge_payload = PlanChecklistPayload {
        title: Some("超大标题🦀".repeat(200)),
        items: (0..100)
            .map(|i| PlanChecklistItem {
                id: format!("id-{i}-{}", "z".repeat(80)),
                text: format!("步骤{i}-{}", "多字节🦀文本".repeat(150)),
                status: PlanChecklistItemStatus::Pending,
            })
            .collect(),
    };
    let _ = store.append_delta(TranscriptDeltaEntry {
        root_session_id: sid.to_owned(),
        stamp: TimelineEventStamp::try_in_place_update(
            g1,
            NonZeroU64::new(13).unwrap_or_else(|| unreachable!()),
            anchor_turn1_plan,
        )
        .unwrap_or_else(|e| panic!("{e}")),
        merge_mode: DeltaMergeMode::Replace,
        delta: checklist_delta("t1:plan", 1, false, None, huge_payload),
    });

    store
        .flush_session_clean(sid)
        .unwrap_or_else(|e| panic!("flush_session_clean 失败：{e}"));

    // 校验超大清单抗膨胀落盘体积
    let (_, _, raw_turn1_json) = query_raw_event_state(&db_path, sid, &g1_tok, 3);
    let stored_turn1_delta: TimelineDelta =
        serde_json::from_str(&raw_turn1_json).unwrap_or_else(|e| panic!("{e}"));
    let stored_turn1_plan = stored_turn1_delta
        .plan_checklist
        .unwrap_or_else(|| panic!("轮次 1 PlanChecklist 不得为空"));
    assert!(
        stored_turn1_plan
            .title
            .as_ref()
            .is_some_and(|t| t.len() <= MAX_PLAN_CHECKLIST_TITLE_BYTES)
    );
    assert!(stored_turn1_plan.items.len() <= MAX_PLAN_CHECKLIST_ITEMS);
    for item in &stored_turn1_plan.items {
        assert!(item.id.len() <= MAX_PLAN_CHECKLIST_ITEM_ID_BYTES);
        assert!(item.text.len() <= MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES);
    }
    assert!(
        serde_json::to_vec(&stored_turn1_plan)
            .unwrap_or_default()
            .len()
            <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES
    );

    // 4. L1 冷态折叠必须真实折叠 ToolCall 且豁免 PlanChecklist
    let report = store
        .compact_cold_history(ColdCompactionRequest {
            archived_session_ids: vec![sid.to_owned()],
            subagent_cutoff_ms: None,
            min_inline_bytes: 256,
            max_vacuum_pages: 16,
            now_ms: 1_700_000_000_000,
        })
        .unwrap_or_else(|e| panic!("compact_cold_history 失败：{e}"));
    assert_eq!(report.compacted_items, 1, "仅 ToolCall 应被折叠");

    let page_after_compact = store
        .query_turns_page(sid, g1, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_after_compact.items.len(), 4);
    assert_eq!(
        page_after_compact.items[0].plan_checklist,
        Some(snap_v3_reopened.clone())
    );
    assert_eq!(page_after_compact.items[0].compacted_at_ms, None);
    assert!(page_after_compact.items[1].compacted_at_ms.is_some());
    assert_eq!(
        page_after_compact.items[2].plan_checklist,
        Some(stored_turn1_plan.clone())
    );
    assert_eq!(page_after_compact.items[2].compacted_at_ms, None);

    // 倒序分页同样完整还原轮次 1 与轮次 0 的 PlanChecklist
    let page_bwd = store
        .query_turns_page(sid, g1, TurnPageDirection::BackwardFromLatest, None, 1)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_bwd.items.len(), 1);
    assert_eq!(page_bwd.items[0].plan_checklist, Some(stored_turn1_plan));
    assert_eq!(page_bwd.next_cursor_turn, Some(0));

    // 5. revert_session_turns 保留 turn 0 迁移至 g2 后分页仍能无损还原 PlanChecklist
    let _ = store
        .revert_session_turns(sid, g2, 1)
        .unwrap_or_else(|e| panic!("revert_session_turns 失败：{e}"));
    let page_g2 = store
        .query_turns_page(sid, g2, TurnPageDirection::ForwardFromFirst, None, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page_g2.items.len(), 3);
    assert_eq!(page_g2.items[0].kind, TimelineItemKind::PlanChecklist);
    assert_eq!(page_g2.items[0].plan_checklist, Some(snap_v3_reopened));
    assert!(!page_g2.items[0].is_complete);
    store.shutdown().unwrap_or_else(|e| panic!("{e}"));

    // 6. 校验与 user_version = 8 未来库只读拒启规则仍保持兼容
    let future_dir = root.join("future_v7");
    fs::create_dir_all(&future_dir).unwrap_or_else(|e| panic!("{e}"));
    let future_db = future_dir.join("transcript.db");
    {
        let c = Connection::open(&future_db).unwrap_or_else(|e| panic!("{e}"));
        c.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY); PRAGMA user_version = 8;")
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(matches!(
        TranscriptStore::open(
            &future_db,
            future_dir.join("blobs"),
            TranscriptStoreConfig::default()
        ),
        Err(TranscriptError::IncompatibleNewerSchema {
            found: 8,
            supported: 7
        })
    ));

    let _ = fs::remove_dir_all(&root);
}
