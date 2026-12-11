//! Codex App Server（`item/tool/requestUserInput`）协议方言提问线模型、编解码与归一化。
//!
//! 本模块仅归属于 Codex App Server 引擎方言，通过 [`crate::elicitation`] 输出协议中立的
//! 归一化结构；所有含用户输入/文案字段的线结构均显式脱敏 `Debug`。

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::elicitation::{
    DriverElicitationDecision, DriverElicitationOption, DriverElicitationQuestion,
    InvalidElicitationParams, allocate_unique_id,
};
use crate::transport::router::RpcCorrelationId;

/// Codex `item/tool/requestUserInput` 单个候选项线结构（自定义 `Debug` 隐匿 `label` 与 `description`）。
#[derive(Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUserInputOptionWire {
    /// 可选选项标识。
    #[serde(default)]
    pub id: Option<String>,
    /// 选项主标签文本。
    pub label: String,
    /// 可选选项描述文本。
    #[serde(default)]
    pub description: Option<String>,
}

impl fmt::Debug for CodexUserInputOptionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexUserInputOptionWire")
            .field("id", &self.id)
            .field("label", &"[REDACTED]")
            .field(
                "description",
                &self.description.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// Codex `item/tool/requestUserInput` 单道子题线结构（自定义 `Debug` 隐匿题干与选项）。
#[derive(Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUserInputQuestionWire {
    /// 子题标识。
    pub id: String,
    /// 可选短题干标题。
    #[serde(default)]
    pub header: Option<String>,
    /// 完整问题文案。
    pub question: String,
    /// 是否允许其他自定义文本回答。
    #[serde(default)]
    pub is_other: bool,
    /// 是否为密钥类输入。
    #[serde(default)]
    pub is_secret: bool,
    /// 是否允许多选。
    #[serde(default)]
    pub multi_select: bool,
    /// 候选选项列表（部分工具题允许省略或为空，表示纯自由输入）。
    #[serde(default)]
    pub options: Option<Vec<CodexUserInputOptionWire>>,
}

impl fmt::Debug for CodexUserInputQuestionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexUserInputQuestionWire")
            .field("id", &self.id)
            .field("header", &self.header.as_ref().map(|_| "[REDACTED]"))
            .field("question", &"[REDACTED]")
            .field("is_other", &self.is_other)
            .field("is_secret", &self.is_secret)
            .field("multi_select", &self.multi_select)
            .field("options_len", &self.options.as_ref().map_or(0, Vec::len))
            .finish()
    }
}

/// Codex `item/tool/requestUserInput` 入站参数线模型（自定义 `Debug` 隐匿 `questions`）。
#[derive(Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUserInputParamsWire {
    /// 发起请求的原生线程标识。
    pub thread_id: String,
    /// 关联回合标识。
    #[serde(default)]
    pub turn_id: Option<String>,
    /// 关联条目标识。
    #[serde(default)]
    pub item_id: Option<String>,
    /// 子问题列表。
    pub questions: Vec<CodexUserInputQuestionWire>,
}

impl fmt::Debug for CodexUserInputParamsWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexUserInputParamsWire")
            .field("thread_id", &self.thread_id)
            .field("turn_id", &self.turn_id)
            .field("item_id", &self.item_id)
            .field("questions_len", &self.questions.len())
            .finish()
    }
}

/// 解析并归一化 Codex `item/tool/requestUserInput` 请求参数。
///
/// # Errors
///
/// 当缺少有效 `threadId`、`questions` 为空或子题缺少非空 `id`/`question` 时返回 [`InvalidElicitationParams`]。
pub fn parse_codex_user_input_params(
    raw: &RawValue,
) -> Result<
    (
        CodexUserInputParamsWire,
        Vec<DriverElicitationQuestion>,
        bool,
    ),
    InvalidElicitationParams,
> {
    let parsed: CodexUserInputParamsWire =
        serde_json::from_str(raw.get()).map_err(|_| InvalidElicitationParams)?;
    if parsed.thread_id.trim().is_empty() || parsed.questions.is_empty() {
        return Err(InvalidElicitationParams);
    }

    let mut out = Vec::with_capacity(parsed.questions.len());
    let mut used_q_ids = HashSet::new();
    let mut allow_custom_input = false;

    for q in &parsed.questions {
        let raw_q_id = q.id.trim();
        let prompt = q.question.trim();
        if raw_q_id.is_empty() || prompt.is_empty() {
            return Err(InvalidElicitationParams);
        }
        let q_id = allocate_unique_id(raw_q_id, &mut used_q_ids);
        let raw_opts = q.options.as_deref().unwrap_or(&[]);
        let mut used_opt_ids = HashSet::new();
        let mut norm_opts = Vec::with_capacity(raw_opts.len());
        for (idx, opt) in raw_opts.iter().enumerate() {
            let base_id = opt
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("opt_{}", idx + 1), str::to_owned);
            let id = allocate_unique_id(&base_id, &mut used_opt_ids);
            norm_opts.push(DriverElicitationOption {
                id,
                label: opt.label.clone(),
                description: opt.description.clone(),
                recommended: false,
                raw_json_value: serde_json::to_string(&opt.label).ok(),
                raw_label: Some(opt.label.clone()),
            });
        }
        if q.is_other || norm_opts.is_empty() {
            allow_custom_input = true;
        }
        out.push(DriverElicitationQuestion {
            id: q_id,
            short_stem: q
                .header
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            prompt: prompt.to_owned(),
            multi_select: q.multi_select,
            is_free_text_only: norm_opts.is_empty(),
            options: norm_opts,
            is_other: q.is_other,
        });
    }

    Ok((parsed, out, allow_custom_input))
}

/// 将 [`DriverElicitationDecision`] 编码为 Codex `RequestUserInputResponse` JSON 体（`{"answers":{...}}`）。
#[must_use]
pub fn build_codex_user_input_response_value(
    questions: &[DriverElicitationQuestion],
    decision: &DriverElicitationDecision,
) -> Value {
    let DriverElicitationDecision::Submit {
        answers,
        custom_note,
    } = decision
    else {
        return json!({ "answers": {} });
    };

    let trimmed_note = custom_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut per_question: Vec<(&DriverElicitationQuestion, Vec<String>)> =
        Vec::with_capacity(questions.len());
    for q in questions {
        let selected_ids = answers
            .iter()
            .find(|a| a.question_id == q.id)
            .map_or(&[][..], |a| a.selected_option_ids.as_slice());
        let labels: Vec<String> = selected_ids
            .iter()
            .map(|sel_id| resolve_codex_option_label(q, sel_id))
            .collect();
        per_question.push((q, labels));
    }

    if let Some(note) = trimmed_note {
        let mut injected_empty = false;
        for (_, labels) in &mut per_question {
            if labels.is_empty() {
                labels.push(note.to_owned());
                injected_empty = true;
            }
        }
        if !injected_empty && !per_question.is_empty() {
            let target_idx = per_question
                .iter()
                .position(|(q, _)| q.is_other)
                .unwrap_or(per_question.len() - 1);
            per_question[target_idx].1.push(note.to_owned());
        }
    }

    let mut map = serde_json::Map::with_capacity(per_question.len());
    for (q, labels) in per_question {
        map.insert(q.id.clone(), json!({ "answers": labels }));
    }
    json!({ "answers": Value::Object(map) })
}

fn resolve_codex_option_label(question: &DriverElicitationQuestion, selected_id: &str) -> String {
    if let Some(opt) = question.options.iter().find(|o| o.id == selected_id) {
        return opt.raw_label.clone().unwrap_or_else(|| opt.label.clone());
    }
    selected_id.to_owned()
}

/// 向上层回调提交的 Codex `item/tool/requestUserInput` 反向请求（仅路由字段非敏）。
pub struct CodexUserInputRequest {
    /// 原始 JSON `id` 字面量。
    pub raw_id: Box<RawValue>,
    /// 关联键。
    pub correlation_id: RpcCorrelationId,
    /// 发起请求的原生线程标识。
    pub thread_id: String,
    /// 关联回合标识。
    pub turn_id: Option<String>,
    /// 关联条目标识。
    pub item_id: Option<String>,
    /// 归一化后的 `1..N` 子问题列表。
    pub questions: Vec<DriverElicitationQuestion>,
    /// 卡片级受控自定义补充文本开关。
    pub allow_custom_input: bool,
    /// 观察当前反向请求的取消信号（`serverRequest/resolved` 或连接停机触发）。
    pub cancellation: CancellationToken,
    /// 当编码响应成功写入 `stdin` 发送队列后回传 `true`，取消或写失败回传 `false`。
    pub response_committed: oneshot::Receiver<bool>,
}

impl fmt::Debug for CodexUserInputRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexUserInputRequest")
            .field("thread_id", &self.thread_id)
            .field("turn_id", &self.turn_id)
            .field("item_id", &self.item_id)
            .field("questions_len", &self.questions.len())
            .field("allow_custom_input", &self.allow_custom_input)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elicitation::DriverElicitationAnswer;

    #[test]
    fn codex_user_input_normalizes_duplicate_labels_maps_answers_and_redacts_debug() {
        let raw = RawValue::from_string(
            json!({
                "threadId": "thr-1",
                "turnId": "turn-1",
                "itemId": "item-1",
                "questions": [
                    {
                        "id": "q_env",
                        "header": "ELICIT_STEM_SENTINEL",
                        "question": "ELICIT_PROMPT_SENTINEL",
                        "isOther": true,
                        "options": [
                            { "label": "ELICIT_LABEL_SENTINEL", "description": "ELICIT_DESC_SENTINEL" },
                            { "label": "ELICIT_LABEL_SENTINEL", "description": "Second" }
                        ]
                    },
                    {
                        "id": "q_free",
                        "question": "附加步骤"
                    }
                ]
            })
            .to_string(),
        )
        .expect("raw");

        let (wire, questions, allow_custom) =
            parse_codex_user_input_params(&raw).expect("parse codex");
        assert!(allow_custom);
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].options[0].id, "opt_1");
        assert_eq!(questions[0].options[1].id, "opt_2");

        // 显式重复 id 时确定性生成 `#2` 后缀
        let dup_id_raw = RawValue::from_string(
            json!({
                "threadId": "thr-dup",
                "questions": [{
                    "id": "q_dup",
                    "question": "dup id",
                    "options": [
                        { "id": "same_id", "label": "One" },
                        { "id": "same_id", "label": "Two" }
                    ]
                }]
            })
            .to_string(),
        )
        .expect("raw dup");
        let (_, dup_q, _) = parse_codex_user_input_params(&dup_id_raw).expect("parse dup");
        assert_eq!(dup_q[0].options[0].id, "same_id");
        assert_eq!(dup_q[0].options[1].id, "same_id#2");

        let decision = DriverElicitationDecision::Submit {
            answers: vec![DriverElicitationAnswer {
                question_id: "q_env".to_owned(),
                selected_option_ids: vec!["opt_2".to_owned()],
            }],
            custom_note: Some("ELICIT_NOTE_SENTINEL".to_owned()),
        };
        let encoded = build_codex_user_input_response_value(&questions, &decision);
        assert_eq!(
            encoded,
            json!({
                "answers": {
                    "q_env": { "answers": ["ELICIT_LABEL_SENTINEL"] },
                    "q_free": { "answers": ["ELICIT_NOTE_SENTINEL"] }
                }
            })
        );

        let dbg = format!("{wire:?} {questions:?} {decision:?}");
        for sentinel in [
            "ELICIT_STEM_SENTINEL",
            "ELICIT_PROMPT_SENTINEL",
            "ELICIT_LABEL_SENTINEL",
            "ELICIT_DESC_SENTINEL",
            "ELICIT_NOTE_SENTINEL",
        ] {
            assert!(
                !dbg.contains(sentinel),
                "Codex Debug 泄漏哨兵 {sentinel}: {dbg}"
            );
        }
    }
}
