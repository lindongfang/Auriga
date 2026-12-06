//! 双轨下行结构化提问（`elicitation/create` 与 `item/tool/requestUserInput`）编解码、归一化与脱敏模型。
//!
//! 本模块保持零依赖 `auriga-contract`，所有包含题干、选项文案或用户回答正文的
//! 结构体均移除 `#[derive(Debug)]` 并显式实现脱敏 [`fmt::Debug`]。

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::engines::acp::protocol::JsonRpcId;
use crate::transport::router::RpcCorrelationId;

/// 归一化后的结构化提问单个候选项（自定义 `Debug` 隐匿 `label` 与 `description`）。
#[derive(Clone, Eq, PartialEq)]
pub struct DriverElicitationOption {
    /// 供控制面与前端匹配的稳定选项标识。
    pub id: String,
    /// 展示标签文本。
    pub label: String,
    /// 可选补充说明文本。
    pub description: Option<String>,
    /// 是否推荐默认选中。
    pub recommended: bool,
    /// 原始 JSON 字面量值（用于 ACP `requestedSchema` `const`/布尔回写）。
    pub raw_json_value: Option<String>,
    /// 原始标签文本（用于 Codex `RequestUserInputResponse` 回写精确选项文本）。
    pub raw_label: Option<String>,
}

impl fmt::Debug for DriverElicitationOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverElicitationOption")
            .field("id", &self.id)
            .field("label", &"[REDACTED]")
            .field(
                "description",
                &self.description.as_ref().map(|_| "[REDACTED]"),
            )
            .field("recommended", &self.recommended)
            .finish_non_exhaustive()
    }
}

/// 归一化后的单道结构化子问题（自定义 `Debug` 隐匿 `short_stem` 与 `prompt`）。
#[derive(Clone, Eq, PartialEq)]
pub struct DriverElicitationQuestion {
    /// 子题稳定标识。
    pub id: String,
    /// 可选短题干摘要。
    pub short_stem: Option<String>,
    /// 完整问题描述文本。
    pub prompt: String,
    /// 是否允许多选。
    pub multi_select: bool,
    /// 候选选项列表。
    pub options: Vec<DriverElicitationOption>,
    /// 是否由自由文本 Schema 或顶层消息推导出的纯自由文本题。
    pub is_free_text_only: bool,
    /// 原生题目是否声明了允许自由补充（如 Codex `isOther`）。
    pub is_other: bool,
}

impl fmt::Debug for DriverElicitationQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverElicitationQuestion")
            .field("id", &self.id)
            .field(
                "short_stem",
                &self.short_stem.as_ref().map(|_| "[REDACTED]"),
            )
            .field("prompt", &"[REDACTED]")
            .field("multi_select", &self.multi_select)
            .field("options", &self.options)
            .field("is_free_text_only", &self.is_free_text_only)
            .field("is_other", &self.is_other)
            .finish()
    }
}

/// 上层回传的单个子题选中项列表。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DriverElicitationAnswer {
    /// 目标子题标识。
    pub question_id: String,
    /// 选中的选项标识列表。
    pub selected_option_ids: Vec<String>,
}

/// 上层回传给下行驱动的提问裁决（自定义 `Debug` 隐匿 `custom_note`）。
#[derive(Clone, Eq, PartialEq)]
pub enum DriverElicitationDecision {
    /// 提交用户回答与可选卡片级补充说明。
    Submit {
        /// 各子题的选中项列表。
        answers: Vec<DriverElicitationAnswer>,
        /// 可选卡片级自由文本补充说明。
        custom_note: Option<String>,
    },
    /// 取消或跳过本次提问。
    Cancelled,
}

impl fmt::Debug for DriverElicitationDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Submit {
                answers,
                custom_note,
            } => f
                .debug_struct("Submit")
                .field("answers", answers)
                .field("custom_note", &custom_note.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// ACP 显式扩展选项线结构（自定义 `Debug` 隐匿 `label` 与 `description`）。
#[derive(Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpExplicitOptionWire {
    /// 选项标识。
    #[serde(default)]
    pub id: Option<String>,
    /// 选项展示文案。
    pub label: String,
    /// 可选补充说明。
    #[serde(default)]
    pub description: Option<String>,
    /// 是否默认推荐。
    #[serde(default)]
    pub recommended: bool,
    /// 可选原始值。
    #[serde(default)]
    pub value: Option<Value>,
}

impl fmt::Debug for AcpExplicitOptionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpExplicitOptionWire")
            .field("id", &self.id)
            .field("label", &"[REDACTED]")
            .field(
                "description",
                &self.description.as_ref().map(|_| "[REDACTED]"),
            )
            .field("recommended", &self.recommended)
            .finish_non_exhaustive()
    }
}

/// ACP 显式扩展子题线结构（自定义 `Debug` 隐匿 `short_stem` 与 `prompt`）。
#[derive(Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpExplicitQuestionWire {
    /// 子题标识。
    #[serde(default)]
    pub id: Option<String>,
    /// 可选短题干。
    #[serde(default)]
    pub short_stem: Option<String>,
    /// 完整问题描述。
    #[serde(default)]
    pub prompt: Option<String>,
    /// 兼容字段 `question`。
    #[serde(default)]
    pub question: Option<String>,
    /// 是否允许多选。
    #[serde(default)]
    pub multi_select: bool,
    /// 候选项集合。
    #[serde(default)]
    pub options: Vec<AcpExplicitOptionWire>,
}

impl fmt::Debug for AcpExplicitQuestionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpExplicitQuestionWire")
            .field("id", &self.id)
            .field(
                "short_stem",
                &self.short_stem.as_ref().map(|_| "[REDACTED]"),
            )
            .field("prompt", &"[REDACTED]")
            .field("multi_select", &self.multi_select)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// ACP `elicitation/create` 入站参数线模型（自定义 `Debug` 隐匿全部用户可见内容）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpElicitationParams {
    /// 目标原生 ACP 会话标识。
    #[serde(default)]
    pub session_id: String,
    /// 提问模式（省略或 `"form"` 时有效；`"url"` 等非表单模式将安全失败关闭）。
    #[serde(default)]
    pub mode: Option<String>,
    /// 顶层提示说明文案。
    #[serde(default)]
    pub message: Option<String>,
    /// 标准 ACP/MCP 扁平表单 JSON Schema。
    #[serde(default)]
    pub requested_schema: Option<Value>,
    /// 扩展多子题数组。
    #[serde(default)]
    pub questions: Option<Vec<AcpExplicitQuestionWire>>,
    /// 显式卡片级允许自定义补充输入开关。
    #[serde(default)]
    pub allow_custom_input: Option<bool>,
    /// 可选关联工具调用标识。
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// 其余扩展字段原样保真（使用 `Value` 避免与 `#[serde(flatten)]` 内部缓冲冲突）。
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Clone for AcpElicitationParams {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            mode: self.mode.clone(),
            message: self.message.clone(),
            requested_schema: self.requested_schema.clone(),
            questions: self.questions.clone(),
            allow_custom_input: self.allow_custom_input,
            tool_call_id: self.tool_call_id.clone(),
            extra: self.extra.clone(),
        }
    }
}

impl PartialEq for AcpElicitationParams {
    fn eq(&self, other: &Self) -> bool {
        self.session_id == other.session_id
            && self.mode == other.mode
            && self.message == other.message
            && self.requested_schema == other.requested_schema
            && self.questions == other.questions
            && self.allow_custom_input == other.allow_custom_input
            && self.tool_call_id == other.tool_call_id
            && self.extra == other.extra
    }
}

impl Eq for AcpElicitationParams {}

impl fmt::Debug for AcpElicitationParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpElicitationParams")
            .field("session_id", &self.session_id)
            .field("mode", &self.mode)
            .field("message", &self.message.as_ref().map(|_| "[REDACTED]"))
            .field(
                "has_requested_schema",
                &self.requested_schema.as_ref().map(|_| true),
            )
            .field(
                "questions_len",
                &self.questions.as_ref().map_or(0, Vec::len),
            )
            .field("allow_custom_input", &self.allow_custom_input)
            .field("tool_call_id", &self.tool_call_id)
            .finish_non_exhaustive()
    }
}

/// 反向结构化提问入站参数校验失败的语义错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidElicitationParams;

impl fmt::Display for InvalidElicitationParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid elicitation parameters")
    }
}

impl std::error::Error for InvalidElicitationParams {}

/// ACP 解析与归一化结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AcpElicitationParseOutcome {
    /// 合法表单提问，已归一化为 `1..N` 子题。
    Normalized {
        /// 归一化子题列表。
        questions: Vec<DriverElicitationQuestion>,
        /// 是否允许卡片级自定义补充说明。
        allow_custom_input: bool,
    },
    /// 非表单模式（如 `"url"`），必须立即安全回复 `{"action":"cancel"}` 且不污染看门狗。
    UnsupportedMode,
}

/// 解析并校验 ACP `elicitation/create` 原始 JSON 参数。
///
/// # Errors
///
/// 当缺少有效 `sessionId`、JSON 结构非法、或既无有效 `questions`/`requestedSchema` 又无非空 `message` 时返回 [`InvalidElicitationParams`]（驱动应回复 `-32602`）。
pub fn parse_acp_elicitation_params(
    raw: &RawValue,
) -> Result<(AcpElicitationParams, AcpElicitationParseOutcome), InvalidElicitationParams> {
    let params: AcpElicitationParams =
        serde_json::from_str(raw.get()).map_err(|_| InvalidElicitationParams)?;
    if params.session_id.trim().is_empty() {
        return Err(InvalidElicitationParams);
    }
    if let Some(mode) = params.mode.as_deref() {
        let norm_mode = mode.trim();
        if !norm_mode.is_empty() && norm_mode != "form" {
            return Ok((params, AcpElicitationParseOutcome::UnsupportedMode));
        }
    }

    if let Some(explicit_questions) = params
        .questions
        .as_ref()
        .filter(|questions| !questions.is_empty())
    {
        let mut out = Vec::with_capacity(explicit_questions.len());
        let mut used_q_ids = HashSet::new();
        for (idx, q) in explicit_questions.iter().enumerate() {
            let prompt = q
                .prompt
                .as_deref()
                .or(q.question.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(InvalidElicitationParams)?
                .to_owned();
            let base_id =
                q.id.as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| format!("q_{}", idx + 1), str::to_owned);
            let q_id = allocate_unique_id(&base_id, &mut used_q_ids);
            let options = normalize_explicit_options(&q.options);
            out.push(DriverElicitationQuestion {
                id: q_id,
                short_stem: q
                    .short_stem
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                prompt,
                multi_select: q.multi_select,
                is_free_text_only: options.is_empty(),
                options,
                is_other: false,
            });
        }
        let allow_custom_input = params
            .allow_custom_input
            .unwrap_or_else(|| out.iter().any(|q| q.options.is_empty()));
        return Ok((
            params,
            AcpElicitationParseOutcome::Normalized {
                questions: out,
                allow_custom_input,
            },
        ));
    }

    if let Some(schema) = params.requested_schema.as_ref()
        && let Some((questions, schema_allows_custom)) = normalize_requested_schema(schema)?
    {
        let allow_custom_input = params
            .allow_custom_input
            .map_or(schema_allows_custom, |flag| flag || schema_allows_custom);
        return Ok((
            params,
            AcpElicitationParseOutcome::Normalized {
                questions,
                allow_custom_input,
            },
        ));
    }

    if let Some(msg) = params
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let question = DriverElicitationQuestion {
            id: "response".to_owned(),
            short_stem: None,
            prompt: msg.to_owned(),
            multi_select: false,
            options: Vec::new(),
            is_free_text_only: true,
            is_other: true,
        };
        return Ok((
            params,
            AcpElicitationParseOutcome::Normalized {
                questions: vec![question],
                allow_custom_input: true,
            },
        ));
    }

    Err(InvalidElicitationParams)
}

fn allocate_unique_id(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut seq = 2_usize;
    loop {
        let candidate = format!("{base}#{seq}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        seq = seq.saturating_add(1);
    }
}

fn normalize_explicit_options(options: &[AcpExplicitOptionWire]) -> Vec<DriverElicitationOption> {
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(options.len());
    for (idx, opt) in options.iter().enumerate() {
        let base_id = opt
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("opt_{}", idx + 1), str::to_owned);
        let id = allocate_unique_id(&base_id, &mut used);
        let raw_json_value = opt
            .value
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok())
            .or_else(|| serde_json::to_string(&id).ok());
        out.push(DriverElicitationOption {
            id,
            label: opt.label.clone(),
            description: opt.description.clone(),
            recommended: opt.recommended,
            raw_json_value,
            raw_label: Some(opt.label.clone()),
        });
    }
    out
}

fn normalize_requested_schema(
    schema: &Value,
) -> Result<Option<(Vec<DriverElicitationQuestion>, bool)>, InvalidElicitationParams> {
    let Some(obj) = schema.as_object() else {
        return Err(InvalidElicitationParams);
    };
    if let Some(ty) = obj.get("type").and_then(Value::as_str)
        && ty != "object"
    {
        return Err(InvalidElicitationParams);
    }
    let Some(props) = obj.get("properties").and_then(Value::as_object) else {
        return Ok(None);
    };
    if props.is_empty() {
        return Ok(None);
    }

    let mut questions = Vec::with_capacity(props.len());
    let mut allows_custom = false;
    for (prop_key, prop_val) in props {
        let Some(prop_obj) = prop_val.as_object() else {
            continue;
        };
        let (question, q_allows_custom) = normalize_schema_property(prop_key, prop_obj);
        if q_allows_custom {
            allows_custom = true;
        }
        questions.push(question);
    }

    if questions.is_empty() {
        Ok(None)
    } else {
        Ok(Some((questions, allows_custom)))
    }
}

fn normalize_schema_property(
    prop_key: &str,
    prop_obj: &serde_json::Map<String, Value>,
) -> (DriverElicitationQuestion, bool) {
    let short_stem = prop_obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let prompt = prop_obj
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| short_stem.clone())
        .unwrap_or_else(|| prop_key.to_owned());

    let prop_type = prop_obj.get("type").and_then(Value::as_str);
    if prop_type == Some("array") {
        let options = prop_obj
            .get("items")
            .and_then(Value::as_object)
            .map(extract_schema_options)
            .unwrap_or_default();
        let is_free = options.is_empty();
        return (
            DriverElicitationQuestion {
                id: prop_key.to_owned(),
                short_stem,
                prompt,
                multi_select: true,
                is_free_text_only: is_free,
                options,
                is_other: false,
            },
            is_free,
        );
    }

    let explicit_opts = extract_schema_options(prop_obj);
    if !explicit_opts.is_empty() {
        return (
            DriverElicitationQuestion {
                id: prop_key.to_owned(),
                short_stem,
                prompt,
                multi_select: false,
                options: explicit_opts,
                is_free_text_only: false,
                is_other: false,
            },
            false,
        );
    }

    if prop_type == Some("boolean") {
        let default_bool = prop_obj.get("default").and_then(Value::as_bool);
        let options = vec![
            DriverElicitationOption {
                id: "true".to_owned(),
                label: "是".to_owned(),
                description: None,
                recommended: default_bool == Some(true),
                raw_json_value: Some("true".to_owned()),
                raw_label: Some("true".to_owned()),
            },
            DriverElicitationOption {
                id: "false".to_owned(),
                label: "否".to_owned(),
                description: None,
                recommended: default_bool == Some(false),
                raw_json_value: Some("false".to_owned()),
                raw_label: Some("false".to_owned()),
            },
        ];
        return (
            DriverElicitationQuestion {
                id: prop_key.to_owned(),
                short_stem,
                prompt,
                multi_select: false,
                options,
                is_free_text_only: false,
                is_other: false,
            },
            false,
        );
    }

    (
        DriverElicitationQuestion {
            id: prop_key.to_owned(),
            short_stem,
            prompt,
            multi_select: false,
            options: Vec::new(),
            is_free_text_only: true,
            is_other: true,
        },
        true,
    )
}

fn extract_schema_options(
    schema_obj: &serde_json::Map<String, Value>,
) -> Vec<DriverElicitationOption> {
    let mut used = HashSet::new();
    let default_val = schema_obj.get("default");
    if let Some(enum_vals) = schema_obj.get("enum").and_then(Value::as_array) {
        let enum_names = schema_obj.get("enumNames").and_then(Value::as_array);
        let mut out = Vec::with_capacity(enum_vals.len());
        for (idx, val) in enum_vals.iter().enumerate() {
            let base_id = scalar_value_id(val, idx);
            let id = allocate_unique_id(&base_id, &mut used);
            let label = enum_names
                .and_then(|names| names.get(idx))
                .and_then(Value::as_str)
                .map_or_else(|| scalar_value_display(val), str::to_owned);
            let raw_json_value = serde_json::to_string(val).ok();
            let recommended = default_val.is_some_and(|def| def == val);
            out.push(DriverElicitationOption {
                id,
                label: label.clone(),
                description: None,
                recommended,
                raw_json_value,
                raw_label: Some(label),
            });
        }
        return out;
    }

    let variants = schema_obj
        .get("oneOf")
        .and_then(Value::as_array)
        .or_else(|| schema_obj.get("anyOf").and_then(Value::as_array));
    if let Some(variants) = variants {
        let mut out = Vec::with_capacity(variants.len());
        for (idx, entry) in variants.iter().enumerate() {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let const_val = obj.get("const");
            let title = obj
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let base_id = const_val
                .map(|v| scalar_value_id(v, idx))
                .or_else(|| title.clone())
                .unwrap_or_else(|| format!("opt_{}", idx + 1));
            let id = allocate_unique_id(&base_id, &mut used);
            let label =
                title.unwrap_or_else(|| const_val.map_or_else(|| id.clone(), scalar_value_display));
            let description = obj
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let raw_json_value = const_val
                .and_then(|v| serde_json::to_string(v).ok())
                .or_else(|| serde_json::to_string(&label).ok());
            let recommended = const_val.is_some_and(|v| default_val.is_some_and(|def| def == v));
            out.push(DriverElicitationOption {
                id,
                label: label.clone(),
                description,
                recommended,
                raw_json_value,
                raw_label: Some(label),
            });
        }
        return out;
    }

    Vec::new()
}

fn scalar_value_id(val: &Value, idx: usize) -> String {
    match val {
        Value::String(s) if !s.trim().is_empty() => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => format!("opt_{}", idx + 1),
    }
}

fn scalar_value_display(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// 将上层提交的 [`DriverElicitationDecision`] 构造为标准 ACP `elicitation/create` 响应 JSON。
#[must_use]
pub fn build_acp_elicitation_response_value(
    questions: &[DriverElicitationQuestion],
    decision: &DriverElicitationDecision,
) -> Value {
    let DriverElicitationDecision::Submit {
        answers,
        custom_note,
    } = decision
    else {
        return json!({ "action": "cancel" });
    };

    let mut content = serde_json::Map::new();
    let trimmed_note = custom_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut note_consumed_by_free_text = false;

    for q in questions {
        let selected_ids = answers
            .iter()
            .find(|a| a.question_id == q.id)
            .map_or(&[][..], |a| a.selected_option_ids.as_slice());

        if q.is_free_text_only && q.options.is_empty() {
            if let Some(note) = trimmed_note {
                content.insert(q.id.clone(), Value::String(note.to_owned()));
                note_consumed_by_free_text = true;
            }
            continue;
        }

        if q.multi_select {
            let arr: Vec<Value> = selected_ids
                .iter()
                .map(|sel_id| resolve_acp_option_value(q, sel_id))
                .collect();
            content.insert(q.id.clone(), Value::Array(arr));
        } else if let Some(first_id) = selected_ids.first() {
            content.insert(q.id.clone(), resolve_acp_option_value(q, first_id));
        }
    }

    if let Some(note) = trimmed_note
        && !note_consumed_by_free_text
        && !content.contains_key("customNote")
    {
        content.insert("customNote".to_owned(), Value::String(note.to_owned()));
    }

    json!({
        "action": "accept",
        "content": Value::Object(content),
    })
}

fn resolve_acp_option_value(question: &DriverElicitationQuestion, selected_id: &str) -> Value {
    if let Some(opt) = question.options.iter().find(|o| o.id == selected_id)
        && let Some(raw) = opt.raw_json_value.as_deref()
        && let Ok(parsed) = serde_json::from_str::<Value>(raw)
    {
        return parsed;
    }
    Value::String(selected_id.to_owned())
}

/// 向上层回调提交的 ACP `elicitation/create` 反向请求。
pub struct AcpElicitationRequest {
    /// 对端 JSON-RPC 请求 ID。
    pub request_id: JsonRpcId,
    /// 原始请求参数（脱敏 `Debug`）。
    pub params: AcpElicitationParams,
    /// 归一化后的 `1..N` 子问题列表。
    pub questions: Vec<DriverElicitationQuestion>,
    /// 卡片级受控自定义补充文本开关。
    pub allow_custom_input: bool,
    /// 观察当前反向请求的取消信号（对端 `$/cancel_request` 或连接停机触发）。
    pub cancellation: CancellationToken,
    /// 当编码响应成功写入 `stdin` 发送队列后回传 `true`，取消或写失败回传 `false`。
    pub response_committed: oneshot::Receiver<bool>,
}

impl fmt::Debug for AcpElicitationRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpElicitationRequest")
            .finish_non_exhaustive()
    }
}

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

/// 在 ACP `PendingPermissionRegistry` 中区分在途反向请求类别，供 `$/cancel_request` 回写精确取消响应。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PendingReverseKind {
    Permission,
    Elicitation,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acp_elicitation_parses_explicit_questions_and_requested_schema_and_redacts_debug() {
        let explicit_raw = RawValue::from_string(
            json!({
                "sessionId": "sess-1",
                "mode": "form",
                "questions": [{
                    "id": "q1",
                    "shortStem": "ELICIT_STEM_SENTINEL",
                    "prompt": "ELICIT_PROMPT_SENTINEL",
                    "multiSelect": true,
                    "options": [
                        { "id": "opt_a", "label": "ELICIT_LABEL_SENTINEL", "description": "ELICIT_DESC_SENTINEL", "recommended": true, "value": "alpha" },
                        { "id": "opt_b", "label": "Beta", "value": 42 }
                    ]
                }],
                "allowCustomInput": true
            })
            .to_string(),
        )
        .expect("raw");

        let (params, outcome) =
            parse_acp_elicitation_params(&explicit_raw).expect("parse explicit");
        let AcpElicitationParseOutcome::Normalized {
            questions,
            allow_custom_input,
        } = outcome
        else {
            panic!("expected normalized");
        };
        assert!(allow_custom_input);
        assert_eq!(questions.len(), 1);
        assert!(questions[0].multi_select);

        let decision = DriverElicitationDecision::Submit {
            answers: vec![DriverElicitationAnswer {
                question_id: "q1".to_owned(),
                selected_option_ids: vec!["opt_a".to_owned(), "opt_b".to_owned()],
            }],
            custom_note: Some("ELICIT_NOTE_SENTINEL".to_owned()),
        };
        let encoded = build_acp_elicitation_response_value(&questions, &decision);
        assert_eq!(
            encoded,
            json!({
                "action": "accept",
                "content": {
                    "q1": ["alpha", 42],
                    "customNote": "ELICIT_NOTE_SENTINEL"
                }
            })
        );

        let dbg = format!("{params:?} {questions:?} {decision:?}");
        for sentinel in [
            "ELICIT_STEM_SENTINEL",
            "ELICIT_PROMPT_SENTINEL",
            "ELICIT_LABEL_SENTINEL",
            "ELICIT_DESC_SENTINEL",
            "ELICIT_NOTE_SENTINEL",
        ] {
            assert!(!dbg.contains(sentinel), "Debug 泄漏哨兵 {sentinel}: {dbg}");
        }
    }

    #[test]
    fn acp_requested_schema_normalizes_and_encodes_response() {
        let schema_raw = RawValue::from_string(
            json!({
                "sessionId": "sess-schema",
                "requestedSchema": {
                    "type": "object",
                    "properties": {
                        "modeChoice": {
                            "type": "string",
                            "title": "模式",
                            "description": "选择执行模式",
                            "oneOf": [
                                { "const": "fast", "title": "快速", "description": "低延迟" },
                                { "const": "safe", "title": "稳妥" }
                            ],
                            "default": "safe"
                        },
                        "confirmFlag": {
                            "type": "boolean",
                            "description": "是否继续",
                            "default": true
                        },
                        "targets": {
                            "type": "array",
                            "description": "选择目标",
                            "items": {
                                "type": "string",
                                "enum": ["api", "web"]
                            }
                        },
                        "note": {
                            "type": "string",
                            "description": "补充说明"
                        }
                    }
                }
            })
            .to_string(),
        )
        .expect("raw");

        let (_, outcome) = parse_acp_elicitation_params(&schema_raw).expect("parse schema");
        let AcpElicitationParseOutcome::Normalized {
            questions,
            allow_custom_input,
        } = outcome
        else {
            panic!("expected normalized");
        };
        assert!(allow_custom_input);
        assert_eq!(questions.len(), 4);

        let resp = build_acp_elicitation_response_value(
            &questions,
            &DriverElicitationDecision::Submit {
                answers: vec![
                    DriverElicitationAnswer {
                        question_id: "confirmFlag".to_owned(),
                        selected_option_ids: vec!["true".to_owned()],
                    },
                    DriverElicitationAnswer {
                        question_id: "modeChoice".to_owned(),
                        selected_option_ids: vec!["fast".to_owned()],
                    },
                    DriverElicitationAnswer {
                        question_id: "targets".to_owned(),
                        selected_option_ids: vec!["api".to_owned(), "web".to_owned()],
                    },
                ],
                custom_note: Some("保留约束".to_owned()),
            },
        );
        assert_eq!(
            resp,
            json!({
                "action": "accept",
                "content": {
                    "confirmFlag": true,
                    "modeChoice": "fast",
                    "targets": ["api", "web"],
                    "note": "保留约束"
                }
            })
        );
    }

    #[test]
    fn acp_url_empty_and_message_only_fallback() {
        let url_raw = RawValue::from_string(
            json!({
                "sessionId": "sess-url",
                "mode": "url",
                "url": "https://example.com/auth"
            })
            .to_string(),
        )
        .expect("raw");
        let (_, url_outcome) = parse_acp_elicitation_params(&url_raw).expect("parse url");
        assert_eq!(url_outcome, AcpElicitationParseOutcome::UnsupportedMode);

        let empty_raw = RawValue::from_string(
            json!({
                "sessionId": "sess-empty",
                "requestedSchema": { "type": "object", "properties": {} }
            })
            .to_string(),
        )
        .expect("raw");
        assert!(parse_acp_elicitation_params(&empty_raw).is_err());

        let msg_only_raw = RawValue::from_string(
            json!({
                "sessionId": "sess-msg",
                "message": "请补充发布说明"
            })
            .to_string(),
        )
        .expect("raw");
        let (_, msg_outcome) = parse_acp_elicitation_params(&msg_only_raw).expect("msg fallback");
        assert!(matches!(
            msg_outcome,
            AcpElicitationParseOutcome::Normalized { allow_custom_input: true, ref questions }
            if questions.len() == 1 && questions[0].is_free_text_only
        ));
    }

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
