//! 多子题结构化提问单次裁决屏障与答案校验模块。
//!
//! 职责边界：
//! - 承载 `PendingElicitation`、`ElicitationTracker`（活跃待决表 + 有界已决防重放记录）
//!   及 `validate_and_normalize_decision` 纯校验逻辑；
//! - `SessionActor` 通过本模块完成登记、单次消费裁决、按子会话或全量失败关闭，
//!   使 `session_hub.rs` 保持薄委托；
//! - 严禁将任何题干、选项文案或用户 `custom_note` 原文写入 `tracing` 日志或 `Debug` 输出。

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;

use auriga_contract::{
    ContractErrorCategory, ElicitationAnswerSnapshot, ElicitationCardPayload,
    ElicitationCardStatus, ElicitationDecisionInput, ElicitationQuestionAnswerWire,
    ElicitationQuestionWire, TimelineDelta, TimelineItemKind,
};
use tokio::sync::oneshot;

use crate::ports::harness::HarnessElicitationDecision;

/// 卡片级受控自定义补充说明最大允许 UTF-8 字节数（`16 KiB`）。
pub const MAX_ELICITATION_CUSTOM_NOTE_BYTES: usize = 16 * 1024;
/// 单会话保留的已决提问卡防重放标识上限。
const MAX_RESOLVED_ELICITATION_IDS: usize = 256;

/// 挂起等待授权客户端裁决的单条结构化提问记录（自定义 `Debug` 隐匿 `questions` 正文）。
pub struct PendingElicitation {
    /// 宿主生成的提问卡标识。
    pub elicitation_id: String,
    /// 可选归属子 Agent 会话标识（根主会话请求为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 1..N 子问题定义。
    pub questions: Vec<ElicitationQuestionWire>,
    /// 是否允许卡片级受控补充文本。
    pub allow_custom_input: bool,
    /// 一次性驱动回传通道。
    pub responder: oneshot::Sender<HarnessElicitationDecision>,
    /// 驱动提交响应回执接收端。
    pub response_committed: oneshot::Receiver<bool>,
    /// 提问发起时所处的逻辑回合序号。
    pub turn_index: u32,
}

impl fmt::Debug for PendingElicitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingElicitation")
            .field("elicitation_id", &self.elicitation_id)
            .field("subagent_session_id", &self.subagent_session_id)
            .field("questions_len", &self.questions.len())
            .field("allow_custom_input", &self.allow_custom_input)
            .field("turn_index", &self.turn_index)
            .finish_non_exhaustive()
    }
}

/// 通过校验后的规范化裁决计划（尚未消费待决条目）。
pub struct ValidatedElicitationDecision {
    /// 下行驱动要回写的决策载荷。
    pub harness_decision: HarnessElicitationDecision,
    /// 若写入成功，冻结在时间线卡片上的终态。
    pub target_status: ElicitationCardStatus,
    /// 若为提交裁决，规范化后的回答快照（供冻结卡片回显）。
    pub submitted_answer: Option<ElicitationAnswerSnapshot>,
}

/// 校验并规范化客户端提交的 [`ElicitationDecisionInput`]。
///
/// # Errors
///
/// 当待决问题为空、答案不满足必答与单/多选约束、`custom_note` 超过限额或在 `allow_custom_input == false` 下携带非空补充说明时返回 [`ContractErrorCategory::InvalidRequest`] 且绝不消费待决提问。
pub fn validate_and_normalize_decision(
    pending: &PendingElicitation,
    decision: ElicitationDecisionInput,
) -> Result<ValidatedElicitationDecision, ContractErrorCategory> {
    let ElicitationDecisionInput::Submit {
        answers,
        custom_note,
    } = decision
    else {
        return Ok(ValidatedElicitationDecision {
            harness_decision: HarnessElicitationDecision::Cancelled,
            target_status: ElicitationCardStatus::Cancelled,
            submitted_answer: None,
        });
    };

    if pending.questions.is_empty() {
        return Err(ContractErrorCategory::InvalidRequest);
    }

    let normalized_note = custom_note.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    });

    if let Some(ref note) = normalized_note {
        if !pending.allow_custom_input {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if note.len() > MAX_ELICITATION_CUSTOM_NOTE_BYTES {
            return Err(ContractErrorCategory::InvalidRequest);
        }
    }

    let question_map: HashMap<&str, &ElicitationQuestionWire> = pending
        .questions
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();

    let mut seen_questions = HashSet::with_capacity(answers.len());
    let mut normalized_by_qid: HashMap<String, Vec<String>> = HashMap::with_capacity(answers.len());

    for ans in answers {
        let qid = ans.question_id.trim();
        let Some(q_def) = question_map.get(qid).copied() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        if !seen_questions.insert(qid.to_owned()) {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let valid_option_ids: HashSet<&str> =
            q_def.options.iter().map(|opt| opt.id.as_str()).collect();
        let mut seen_opts = HashSet::with_capacity(ans.selected_option_ids.len());
        let mut norm_opts = Vec::with_capacity(ans.selected_option_ids.len());
        for opt_id in ans.selected_option_ids {
            let trimmed_opt = opt_id.trim();
            if trimmed_opt.is_empty() || !valid_option_ids.contains(trimmed_opt) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            if !seen_opts.insert(trimmed_opt.to_owned()) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            norm_opts.push(trimmed_opt.to_owned());
        }

        if !q_def.multi_select && norm_opts.len() > 1 {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        normalized_by_qid.insert(qid.to_owned(), norm_opts);
    }

    let has_custom_note = normalized_note.is_some();
    let mut canonical_answers = Vec::with_capacity(pending.questions.len());
    for q in &pending.questions {
        let selected = normalized_by_qid.remove(&q.id).unwrap_or_default();
        if selected.is_empty() && !(pending.allow_custom_input && has_custom_note) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        canonical_answers.push(ElicitationQuestionAnswerWire {
            question_id: q.id.clone(),
            selected_option_ids: selected,
        });
    }

    let snapshot = ElicitationAnswerSnapshot {
        answers: canonical_answers.clone(),
        custom_note: normalized_note.clone(),
    };
    Ok(ValidatedElicitationDecision {
        harness_decision: HarnessElicitationDecision::Submit {
            answers: canonical_answers,
            custom_note: normalized_note,
        },
        target_status: ElicitationCardStatus::Submitted,
        submitted_answer: Some(snapshot),
    })
}

/// 构建对应 `TimelineItemKind::ElicitationCard` 的规范化时间线增量及稳定条目键。
#[must_use]
pub fn build_elicitation_timeline_delta(
    elicitation_id: &str,
    subagent_session_id: Option<String>,
    questions: Vec<ElicitationQuestionWire>,
    allow_custom_input: bool,
    status: ElicitationCardStatus,
    submitted_answer: Option<ElicitationAnswerSnapshot>,
    turn_index: u32,
) -> (String, TimelineDelta) {
    let item_key = format!("elicitation:{elicitation_id}");
    let is_complete = status != ElicitationCardStatus::Pending;
    let card = ElicitationCardPayload {
        elicitation_id: elicitation_id.to_owned(),
        status,
        questions,
        allow_custom_input,
        subagent_session_id: subagent_session_id.clone(),
        submitted_answer,
    };
    let delta = TimelineDelta {
        item_key: item_key.clone(),
        kind: TimelineItemKind::ElicitationCard,
        turn_index,
        is_complete,
        text_delta: None,
        subagent_session_id,
        delegation: None,
        approval_card: None,
        file_diff: None,
        turn_usage: None,
        prompt_status: None,
        plan_checklist: None,
        elicitation_card: Some(card),
        created_at_ms: None,
    };
    (item_key, delta)
}

/// 会话级在途结构化提问追踪器与单次裁决防重放屏障。
#[derive(Default)]
pub struct ElicitationTracker {
    pending: BTreeMap<String, PendingElicitation>,
    resolved_order: VecDeque<String>,
    resolved_set: HashSet<String>,
}

impl ElicitationTracker {
    /// 创建空白提问追踪器。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前待决提问数量。
    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// 是否不存在任何待决提问。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// 登记一条新的在途待决提问。
    pub fn insert(&mut self, pending: PendingElicitation) {
        self.pending.insert(pending.elicitation_id.clone(), pending);
    }

    /// 在消费前先校验提问处于待决态、通道未关闭且用户输入合法。
    ///
    /// 若校验失败，待决提问完好保留（不消费）。
    ///
    /// # Errors
    ///
    /// 当 `elicitation_id` 无效、已消费、通道已关闭或用户输入未通过校验时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn prepare_decision(
        &self,
        elicitation_id: &str,
        decision: ElicitationDecisionInput,
    ) -> Result<ValidatedElicitationDecision, ContractErrorCategory> {
        let trimmed = elicitation_id.trim();
        if trimmed.is_empty() || self.resolved_set.contains(trimmed) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let Some(pending) = self
            .pending
            .get(trimmed)
            .filter(|entry| !entry.responder.is_closed())
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        validate_and_normalize_decision(pending, decision)
    }

    /// 从待决表中单次消费并移出目标提问记录，同时写入有界已决防冲突集合。
    pub fn take_for_resolution(&mut self, elicitation_id: &str) -> Option<PendingElicitation> {
        let trimmed = elicitation_id.trim();
        let entry = self.pending.remove(trimmed)?;
        self.mark_resolved(entry.elicitation_id.clone());
        Some(entry)
    }

    /// 对端撤回或单条取消时从待决表中移除。
    pub fn take_pending(&mut self, elicitation_id: &str) -> Option<PendingElicitation> {
        let entry = self.pending.remove(elicitation_id)?;
        self.mark_resolved(entry.elicitation_id.clone());
        Some(entry)
    }

    /// 排空全部待决提问并返回列表（供取消、失败、删除或停机 fail-close 使用）。
    pub fn drain_all(&mut self) -> Vec<PendingElicitation> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        let drained = std::mem::take(&mut self.pending);
        let mut out = Vec::with_capacity(drained.len());
        for (_, entry) in drained {
            self.mark_resolved(entry.elicitation_id.clone());
            out.push(entry);
        }
        out
    }

    /// 仅排空归属于指定 `subagent_session_id` 的待决提问（不影响根或其他子会话提问）。
    pub fn drain_subagent(&mut self, subagent_session_id: &str) -> Vec<PendingElicitation> {
        let matching_ids: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, p)| p.subagent_session_id.as_deref() == Some(subagent_session_id))
            .map(|(id, _)| id.clone())
            .collect();
        let mut out = Vec::with_capacity(matching_ids.len());
        for id in matching_ids {
            if let Some(entry) = self.pending.remove(&id) {
                self.mark_resolved(entry.elicitation_id.clone());
                out.push(entry);
            }
        }
        out
    }

    fn mark_resolved(&mut self, elicitation_id: String) {
        if self.resolved_set.insert(elicitation_id.clone()) {
            self.resolved_order.push_back(elicitation_id);
            while self.resolved_order.len() > MAX_RESOLVED_ELICITATION_IDS {
                if let Some(oldest) = self.resolved_order.pop_front() {
                    self.resolved_set.remove(&oldest);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_contract::ElicitationOptionWire;

    fn sample_questions() -> Vec<ElicitationQuestionWire> {
        vec![
            ElicitationQuestionWire {
                id: "q1".to_owned(),
                short_stem: Some("ELICIT_STEM_SENTINEL".to_owned()),
                prompt: "ELICIT_PROMPT_SENTINEL_1".to_owned(),
                multi_select: false,
                options: vec![
                    ElicitationOptionWire {
                        id: "opt1".to_owned(),
                        label: "ELICIT_OPT_SENTINEL_1".to_owned(),
                        description: None,
                        recommended: true,
                    },
                    ElicitationOptionWire {
                        id: "opt2".to_owned(),
                        label: "ELICIT_OPT_SENTINEL_2".to_owned(),
                        description: None,
                        recommended: false,
                    },
                ],
            },
            ElicitationQuestionWire {
                id: "q2".to_owned(),
                short_stem: None,
                prompt: "ELICIT_PROMPT_SENTINEL_2".to_owned(),
                multi_select: true,
                options: vec![
                    ElicitationOptionWire {
                        id: "a".to_owned(),
                        label: "Opt A".to_owned(),
                        description: None,
                        recommended: false,
                    },
                    ElicitationOptionWire {
                        id: "b".to_owned(),
                        label: "Opt B".to_owned(),
                        description: None,
                        recommended: false,
                    },
                ],
            },
        ]
    }

    fn make_pending(
        id: &str,
        allow_custom_input: bool,
        subagent_session_id: Option<&str>,
    ) -> (
        PendingElicitation,
        oneshot::Receiver<HarnessElicitationDecision>,
        oneshot::Sender<bool>,
    ) {
        let (tx, rx) = oneshot::channel();
        let (ctx, crx) = oneshot::channel();
        let pending = PendingElicitation {
            elicitation_id: id.to_owned(),
            subagent_session_id: subagent_session_id.map(str::to_owned),
            questions: sample_questions(),
            allow_custom_input,
            responder: tx,
            response_committed: crx,
            turn_index: 1,
        };
        (pending, rx, ctx)
    }

    #[test]
    fn validation_rejects_invalid_inputs_without_consuming_pending() {
        let mut tracker = ElicitationTracker::new();
        let (pending, _rx, _ctx) = make_pending("el-1", false, None);
        let dbg = format!("{pending:?}");
        assert!(!dbg.contains("ELICIT_STEM_SENTINEL"));
        assert!(!dbg.contains("ELICIT_PROMPT_SENTINEL_1"));
        assert!(!dbg.contains("ELICIT_OPT_SENTINEL_1"));
        tracker.insert(pending);

        // 不允许 custom_note 时提交非空补充文本及缺失必答题均被拒且不消费
        for (answers, note) in [
            (
                vec![
                    ElicitationQuestionAnswerWire {
                        question_id: "q1".to_owned(),
                        selected_option_ids: vec!["opt1".to_owned()],
                    },
                    ElicitationQuestionAnswerWire {
                        question_id: "q2".to_owned(),
                        selected_option_ids: vec!["a".to_owned()],
                    },
                ],
                Some("not allowed".to_owned()),
            ),
            (
                vec![ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["opt1".to_owned()],
                }],
                None,
            ),
        ] {
            assert_eq!(
                tracker
                    .prepare_decision(
                        "el-1",
                        ElicitationDecisionInput::Submit {
                            answers,
                            custom_note: note,
                        },
                    )
                    .err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
        }
        assert_eq!(tracker.len(), 1);
    }

    #[test]
    fn validation_rejects_bad_option_cases_then_accepts_valid_submit() {
        let mut tracker = ElicitationTracker::new();
        let (pending, _rx, _ctx) = make_pending("el-1", false, None);
        tracker.insert(pending);

        // 单选提交 2 项、未知 question_id、未知 option_id、重复 option_id 均被拒
        for bad_ans in [
            vec![
                ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["opt1".to_owned(), "opt2".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "q2".to_owned(),
                    selected_option_ids: vec!["a".to_owned()],
                },
            ],
            vec![
                ElicitationQuestionAnswerWire {
                    question_id: "unknown_q".to_owned(),
                    selected_option_ids: vec!["opt1".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "q2".to_owned(),
                    selected_option_ids: vec!["a".to_owned()],
                },
            ],
            vec![
                ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["bad_opt".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "q2".to_owned(),
                    selected_option_ids: vec!["a".to_owned()],
                },
            ],
            vec![
                ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["opt1".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "q2".to_owned(),
                    selected_option_ids: vec!["a".to_owned(), "a".to_owned()],
                },
            ],
        ] {
            assert_eq!(
                tracker
                    .prepare_decision(
                        "el-1",
                        ElicitationDecisionInput::Submit {
                            answers: bad_ans,
                            custom_note: None,
                        },
                    )
                    .err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
        }
        // 非法提交绝不消费待决提问，合法提交仍可通过
        let valid = tracker
            .prepare_decision(
                "el-1",
                ElicitationDecisionInput::Submit {
                    answers: vec![
                        ElicitationQuestionAnswerWire {
                            question_id: "q1".to_owned(),
                            selected_option_ids: vec!["opt1".to_owned()],
                        },
                        ElicitationQuestionAnswerWire {
                            question_id: "q2".to_owned(),
                            selected_option_ids: vec!["a".to_owned(), "b".to_owned()],
                        },
                    ],
                    custom_note: Some("   \t ".to_owned()),
                },
            )
            .expect("valid after whitespace note normalized to None");
        assert_eq!(valid.target_status, ElicitationCardStatus::Submitted);
        assert_eq!(
            valid
                .submitted_answer
                .as_ref()
                .and_then(|s| s.custom_note.as_ref()),
            None
        );
    }

    #[test]
    fn validation_allows_custom_note_within_limit_and_normalizes_whitespace() {
        let mut tracker = ElicitationTracker::new();
        let (pending_custom, _rx2, _ctx2) = make_pending("el-2", true, None);
        tracker.insert(pending_custom);
        assert_eq!(
            tracker
                .prepare_decision(
                    "el-2",
                    ElicitationDecisionInput::Submit {
                        answers: Vec::new(),
                        custom_note: Some("x".repeat(MAX_ELICITATION_CUSTOM_NOTE_BYTES + 1)),
                    },
                )
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        let note_only = tracker
            .prepare_decision(
                "el-2",
                ElicitationDecisionInput::Submit {
                    answers: Vec::new(),
                    custom_note: Some("  custom fallback  ".to_owned()),
                },
            )
            .expect("note only valid");
        assert_eq!(
            note_only
                .submitted_answer
                .as_ref()
                .and_then(|s| s.custom_note.as_deref()),
            Some("custom fallback")
        );
    }

    #[test]
    fn tracker_supports_single_consume_and_scoped_subagent_drain() {
        let mut tracker = ElicitationTracker::new();
        let (p_root, _rx_root, _ctx_root) = make_pending("el-root", false, None);
        let (p_sub, _rx_sub, _ctx_sub) = make_pending("el-sub", false, Some("sub-1"));
        tracker.insert(p_root);
        tracker.insert(p_sub);

        let drained_sub = tracker.drain_subagent("sub-1");
        assert_eq!(drained_sub.len(), 1);
        assert_eq!(drained_sub[0].elicitation_id, "el-sub");
        assert_eq!(tracker.len(), 1);

        assert!(tracker.take_for_resolution("el-root").is_some());
        assert!(tracker.is_empty());
        assert_eq!(
            tracker
                .prepare_decision("el-root", ElicitationDecisionInput::Cancelled)
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
    }
}
