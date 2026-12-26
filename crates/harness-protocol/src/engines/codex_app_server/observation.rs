//! 原生线程的历史内容与只读观测。无本地配置读取或设置回写。

use super::protocol::CodexSandboxPolicy;
use serde_json::{Value, value::RawValue};

impl CodexSandboxPolicy {
    /// 兼容字符串及对象两种响应。只有 `type` 不是字符串时才读取 `mode`。
    #[must_use]
    pub fn observed(raw: &RawValue) -> Option<Self> {
        let value: Value = serde_json::from_str(raw.get()).ok()?;
        let mode = value
            .as_str()
            .or_else(|| value.get("type")?.as_str())
            .or_else(|| value.get("mode")?.as_str())?;
        match mode.trim() {
            "read-only" | "readOnly" => Some(Self::ReadOnly),
            "workspace-write" | "workspaceWrite" => Some(Self::WorkspaceWrite),
            "danger-full-access" | "dangerFullAccess" => Some(Self::DangerFullAccess),
            _ => None,
        }
    }
}

/// 用户历史中可用于预览的内容。图片只交付类别，不解出本地路径或数据 URL。
pub enum UserContent {
    Text(String),
    Image,
}

impl UserContent {
    #[must_use]
    pub fn for_preview(raw: &RawValue) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Part<'a> {
            #[serde(rename = "type")]
            kind: &'a str,
            #[serde(default)]
            text: Option<String>,
        }
        let part = serde_json::from_str::<Part<'_>>(raw.get()).ok()?;
        match part.kind {
            "text" => part.text.filter(|text| !text.is_empty()).map(Self::Text),
            "image" | "localImage" => Some(Self::Image),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndc_006_unknown_type_is_distinct_from_absent_or_mistyped_type() {
        for (raw, expected) in [
            (r#"{"type":"unknown","mode":"readOnly"}"#, None),
            (
                r#"{"type":false,"mode":"readOnly"}"#,
                Some(CodexSandboxPolicy::ReadOnly),
            ),
            (
                r#"{"type":"workspaceWrite","mode":"readOnly"}"#,
                Some(CodexSandboxPolicy::WorkspaceWrite),
            ),
            (
                r#"" danger-full-access ""#,
                Some(CodexSandboxPolicy::DangerFullAccess),
            ),
            ("null", None),
        ] {
            let wire = RawValue::from_string(raw.into()).unwrap();
            assert_eq!(CodexSandboxPolicy::observed(&wire), expected);
        }
    }
}
