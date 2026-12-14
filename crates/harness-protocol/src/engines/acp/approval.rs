//! ACP 反向审批的原生字段。标识与整项始终借用原文，展示字段逐个读取。

use super::protocol::PermissionDecisionOutcome;
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolFields {
    tool_call_id: Option<String>,
    id: Option<String>,
    tool_name: Option<String>,
    tool: Option<String>,
    name: Option<String>,
    kind: Option<String>,
}

#[derive(Default)]
pub struct ToolMeta {
    pub id: Option<String>,
    pub name: Option<String>,
}

impl ToolMeta {
    #[must_use]
    pub fn parse(raw: &RawValue) -> Self {
        let Ok(fields) = serde_json::from_str::<ToolFields>(raw.get()) else {
            return Self::default();
        };
        let trimmed = |s: String| (!s.trim().is_empty()).then(|| s.trim().to_owned());
        Self {
            id: fields.tool_call_id.or(fields.id).and_then(trimmed),
            name: fields
                .tool_name
                .or(fields.tool)
                .or(fields.name)
                .or(fields.kind)
                .and_then(trimmed),
        }
    }
}

#[derive(Deserialize)]
struct OptionFields<'a> {
    #[serde(borrow, rename = "optionId")]
    id: &'a RawValue,
    #[serde(borrow)]
    label: Option<&'a RawValue>,
    #[serde(borrow)]
    name: Option<&'a RawValue>,
    #[serde(borrow)]
    kind: Option<&'a RawValue>,
}

pub struct PermissionOption<'a> {
    pub raw: &'a RawValue,
    pub id_raw: &'a RawValue,
    pub id: String,
    pub label: Option<String>,
    pub kind: Option<String>,
}

impl<'a> PermissionOption<'a> {
    /// 缺少或重复 `optionId` 时拒绝整组。可选展示字段异常不改变选择标识。
    #[must_use]
    pub fn parse(raw: &'a RawValue) -> Option<Self> {
        // 结构体反序列化也接受位置数组。选项必须显式提供命名的 optionId。
        if !raw.get().trim_start().starts_with('{') {
            return None;
        }
        let fields = serde_json::from_str::<OptionFields<'a>>(raw.get()).ok()?;
        let string = |value: &RawValue| serde_json::from_str::<String>(value.get()).ok();
        Some(Self {
            raw,
            id_raw: fields.id,
            id: string(fields.id).unwrap_or_else(|| fields.id.get().to_owned()),
            label: fields
                .label
                .and_then(string)
                .or_else(|| fields.name.and_then(string)),
            kind: fields.kind.and_then(string),
        })
    }
}

impl PermissionDecisionOutcome {
    /// 接收上层已匹配的原始标识。无选择或无法编码则取消。
    #[must_use]
    pub fn from_selection(selected: Option<String>) -> Self {
        match selected.and_then(|id| RawValue::from_string(id).ok()) {
            Some(option_id) => Self::Selected { option_id },
            None => Self::Cancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndc_007_permission_requires_an_object_with_one_named_identifier() {
        for invalid in [
            r#"[42,7,"name",null]"#,
            "[42,null,null,null]",
            r#"{"name":"missing"}"#,
            r#"{"optionId":42,"option\u0049d":"other"}"#,
        ] {
            let raw = RawValue::from_string(invalid.into()).unwrap();
            assert!(PermissionOption::parse(&raw).is_none());
        }
    }

    #[test]
    fn ndc_007_tool_precedence_and_option_lexemes() {
        for (fields, id, name) in [
            (
                r#"{"toolCallId":" tc ","id":"i","toolName":"a","tool":"b","name":"c","kind":"d"}"#,
                Some("tc"),
                Some("a"),
            ),
            (
                r#"{"id":"i","tool":"b","name":"c","kind":"d"}"#,
                Some("i"),
                Some("b"),
            ),
            (r#"{"name":"c","kind":"d"}"#, None, Some("c")),
            (r#"{"kind":"d"}"#, None, Some("d")),
            ("{}", None, None),
        ] {
            let tool = ToolMeta::parse(&RawValue::from_string(fields.into()).unwrap());
            assert!(tool.id.as_deref() == id && tool.name.as_deref() == name);
        }
        for (lexeme, id) in [
            (r#""\u0078""#, "x"),
            ("900719925474099312345", "900719925474099312345"),
        ] {
            let raw = RawValue::from_string(format!(
                r#"{{"optionId":{lexeme},"label":7,"name":"ok","kind":[],"more":{{"v":1.20e+03}}}}"#
            ))
            .unwrap();
            let opt = PermissionOption::parse(&raw).unwrap();
            assert!(
                std::ptr::eq(opt.raw, raw.as_ref()) && opt.id == id && opt.id_raw.get() == lexeme
            );
            assert!(opt.label.as_deref() == Some("ok") && opt.kind.is_none());
            let encoded = serde_json::to_string(&PermissionDecisionOutcome::from_selection(Some(
                opt.id_raw.get().to_owned(),
            )))
            .unwrap();
            assert!(encoded.contains(&format!(r#""optionId":{lexeme}"#)));
        }
        for invalid in ["{}", r#"{"optionId":2,"optionId":3}"#] {
            assert!(
                PermissionOption::parse(&RawValue::from_string(invalid.into()).unwrap()).is_none()
            );
        }
    }
}
