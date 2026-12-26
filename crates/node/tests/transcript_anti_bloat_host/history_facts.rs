//! 主子同键多次执行。把分页返回值与写入前的独立期望比对，另核对索引中没有工具正文。
use super::*;
use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, DisplayFacts, ElicitationAnswerSnapshot,
    ElicitationCardPayload, ElicitationCardStatus, ElicitationMode, ElicitationQuestionWire,
    PermissionOptionWire, PlanChecklistItem, PlanChecklistItemStatus as Step, PlanChecklistPayload,
    ReasoningSource, TimelineHistoryItem,
};

fn tool(seq: u64, category: &str) -> DisplayFacts {
    let time = i64::try_from(seq).expect("small seq") * 100;
    let success = seq.is_multiple_of(2);
    DisplayFacts {
        call_id: Some(format!("call-{seq}")),
        category: Some(category.into()),
        target: Some(format!("target-{seq}")),
        status: Some(if success { "completed" } else { "failed" }.into()),
        exit_code: Some(i32::from(!success)),
        input: Some(format!("input-{seq}")),
        output: Some(format!("result-{seq}")),
        started_at_ms: Some(time),
        first_output_at_ms: Some(time + 5),
        ended_at_ms: Some(time + 11),
        size_decimal: Some(format!("9007199254741{seq:03}")),
        fingerprint: Some(format!("observed-{seq}")),
        model: Some(format!("reported-{seq}")),
        effort: Some(if success { "high" } else { "low" }.into()),
        test_count: (category == "test").then_some(9),
        failure_names: (!success).then(|| vec![format!("case-{seq}")]),
        files: Some(vec![format!("file-{seq}")]),
        ..Default::default()
    }
}

pub(super) fn approval(seq: u64, child: Option<&str>) -> ApprovalCardPayload {
    ApprovalCardPayload {
        approval_id: format!("approval-{seq}"),
        tool_call_id: format!("call-{}", seq - 2),
        tool_name: "build".into(),
        status: ApprovalCardStatus::Approved,
        selected_option_id: Some("42".into()),
        subagent_session_id: child.map(str::to_owned),
        options: vec![PermissionOptionWire {
            option_id: "42".into(),
            option_id_raw_json: "42".into(),
            label: None,
            kind: Some("allow_once".into()),
            raw_json: r#"{"optionId":42,"kind":"allow_once"}"#.into(),
        }],
    }
}

fn question(seq: u64, child: Option<&str>) -> ElicitationCardPayload {
    ElicitationCardPayload {
        elicitation_id: format!("question-{seq}"),
        mode: ElicitationMode::Form,
        status: ElicitationCardStatus::Submitted,
        allow_custom_input: true,
        subagent_session_id: child.map(str::to_owned),
        url_auth: None,
        questions: vec![ElicitationQuestionWire {
            id: format!("q-{seq}"),
            short_stem: None,
            prompt: format!("prompt-{seq}"),
            multi_select: false,
            options: vec![],
        }],
        submitted_answer: Some(ElicitationAnswerSnapshot {
            answers: vec![],
            custom_note: Some(format!("answer-{seq}")),
        }),
    }
}

fn rows(g: TimelineGeneration, base: u64, scope: Option<&str>) -> Vec<Entry> {
    let mut out = vec![];
    let categories = [
        "tool", "tool", "test", "test", "build", "build", "approval", "approval", "ask", "ask",
        "reason", "reason", "reason",
    ];
    for (i, category) in categories.into_iter().enumerate() {
        let seq = base + i as u64;
        let mut e = entry("r", g, seq, Kind::ToolCall, &format!("result-{seq}"));
        let d = &mut e.delta;
        category.clone_into(&mut d.item_key);
        d.subagent_session_id = scope.map(str::to_owned);
        d.created_at_ms = Some(i64::try_from(seq).expect("seq") * 100);
        match category {
            "approval" => {
                d.kind = Kind::ApprovalCard;
                d.approval_card = Some(approval(seq, d.subagent_session_id.as_deref()));
            }
            "ask" => {
                d.kind = Kind::ElicitationCard;
                d.elicitation_card = Some(question(seq, d.subagent_session_id.as_deref()));
            }
            "reason" => {
                d.kind = Kind::ReasoningBlock;
                d.display = Some(Box::new(DisplayFacts {
                    reasoning_source: Some(
                        [
                            ReasoningSource::Text,
                            ReasoningSource::Summary,
                            ReasoningSource::Unknown,
                        ][i - 10],
                    ),
                    block_index: Some(u32::try_from(i - 10).expect("index")),
                    format: Some("text".into()),
                    ..Default::default()
                }));
            }
            _ => d.display = Some(Box::new(tool(seq, category))),
        }
        out.push(e);
    }
    out
}

fn compare(item: &TimelineHistoryItem, e: &Entry) {
    let d = &e.delta;
    assert_eq!(item.stamp, e.stamp);
    assert_eq!(
        (item.turn_index, item.created_at_ms),
        (d.turn_index, d.created_at_ms)
    );
    assert_eq!(
        (item.kind, item.is_complete, item.merge_mode),
        (d.kind, d.is_complete, e.merge_mode)
    );
    assert!(item.subagent_session_id == d.subagent_session_id && item.item_key == d.item_key);
    assert!(Some(&item.text).eq(&d.text_delta.as_ref()));
    assert!(item.approval_card == d.approval_card && item.elicitation_card == d.elicitation_card);
    assert_eq!(item.display, d.display);
    assert!(item.details.is_none() && item.compacted_at_ms.is_none());
}

fn verify(store: &Arc<TranscriptStore>, g: TimelineGeneration) -> Check {
    let c = db(store.db_path());
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM execution_records WHERE kind='tool_call'"
        ),
        12
    );
    for (scope, base) in [(None, 2), (Some("child"), 15)] {
        let p = page(store, "r", g, scope);
        let expected = rows(g, base, scope);
        let offset = usize::from(scope.is_none());
        assert_eq!(p.items.len(), expected.len() + offset + 1);
        for (item, e) in p.items[offset..].iter().zip(&expected) {
            compare(item, e);
            if e.delta.kind == Kind::ToolCall {
                let mut indexed = e.delta.display.as_deref().expect("display").clone();
                indexed.input = None;
                indexed.output = None;
                let (anchor,scope_id,key,json):(u32,String,String,String)=c.query_row(
                    "SELECT event_seq,subagent_session_id,item_key,facts_json FROM execution_records
                     WHERE root_session_id='r' AND generation=?1 AND anchor_seq=?2",
                    rusqlite::params![g.encode_token(),i64::try_from(e.stamp.anchor_seq().get())?],
                    |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
                assert_eq!(u64::from(anchor), e.stamp.event_seq().get());
                assert!(scope_id == scope.unwrap_or_default() && key == e.delta.item_key);
                assert!(
                    serde_json::from_str::<serde_json::Value>(&json)?
                        .eq(&serde_json::to_value(indexed)?)
                );
            }
        }
        let plan = p.items.last().expect("plan");
        assert_eq!(plan.kind, Kind::PlanChecklist);
        assert_eq!(
            plan.stamp.anchor_seq().get(),
            if scope.is_some() { 29 } else { 28 }
        );
        assert_eq!(
            plan.stamp.event_seq().get(),
            if scope.is_some() { 31 } else { 30 }
        );
        assert!(!plan.is_complete && plan.compacted_at_ms.is_none());
        let checklist = plan.plan_checklist.as_ref().expect("latest plan");
        assert_eq!(checklist.items.len(), 1);
        assert_eq!(checklist.items[0].status, Step::Pending);
        assert!(checklist.items[0].text.eq(&format!("latest-{base}")));
    }
    Ok(())
}

#[test]
fn imb_024_repeated_facts_survive_compaction_and_generation_change() -> Check {
    let tmp = TempTestDir::new_private("imb024");
    let store = Arc::new(open(&tmp.path));
    let g = TimelineGeneration::new(24, 1);
    append(
        &store,
        delegation("r", g, 1, "child", SubagentStatus::Completed),
    );
    for e in rows(g, 2, None)
        .into_iter()
        .chain(rows(g, 15, Some("child")))
    {
        append(&store, e);
    }
    let mut plans = vec![];
    for (seq, scope) in [(28, None), (29, Some("child"))] {
        let mut e = entry("r", g, seq, Kind::PlanChecklist, "");
        e.merge_mode = DeltaMergeMode::Replace;
        e.delta.subagent_session_id = scope.map(str::to_owned);
        e.delta.plan_checklist = Some(PlanChecklistPayload {
            title: None,
            items: vec![PlanChecklistItem {
                id: "step".into(),
                text: "done".into(),
                status: Step::Completed,
            }],
        });
        append(&store, e.clone());
        plans.push(e);
    }
    store.flush_session_clean("r")?;
    for (mut e, (seq, base)) in plans.into_iter().zip([(30, 2), (31, 15)]) {
        update(&mut e, seq, DeltaMergeMode::Replace);
        e.delta.is_complete = false;
        let step = &mut e.delta.plan_checklist.as_mut().expect("steps").items[0];
        step.text = format!("latest-{base}");
        step.status = Step::Pending;
        append(&store, e);
    }
    store.flush_session_clean("r")?;
    verify(&store, g)?;
    let mut removed = entry("r", g, 32, Kind::Unknown, &"过程".repeat(450));
    removed.delta.turn_index = 1;
    append(&store, removed);
    store.flush_session_clean("r")?;
    assert_eq!(store.compact_cold_history(cold("r"))?.compacted_items, 1);
    let next = TimelineGeneration::new(24, 2);
    store.revert_session_turns("r", next, 1)?;
    store.shutdown()?;
    drop(store);
    let reopened = Arc::new(open(&tmp.path));
    verify(&reopened, next)?;
    reopened.shutdown()?;
    Ok(())
}
