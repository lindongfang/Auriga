//! 协议中立的下行结构化提问归一化模型、脱敏 `Debug` 契约与共用校验原语。
//!
//! 本模块保持零依赖 `auriga-protocol` 与具体协议方言线结构，所有包含题干、选项文案或用户回答正文的
//! 结构体均移除 `#[derive(Debug)]` 并显式实现脱敏 [`fmt::Debug`]。
//! 具体方言的线格式编解码分别归位于 `engines::acp::elicitation` 与
//! `engines::codex_app_server::elicitation`。

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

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
    /// 原始标签文本（用于回写原生精确选项文本）。
    pub raw_label: Option<String>,
}

impl fmt::Debug for DriverElicitationOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverElicitationOption")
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
    /// 原生题目是否声明了允许自由补充（如 `isOther`）。
    pub is_other: bool,
}

impl fmt::Debug for DriverElicitationQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverElicitationQuestion")
            .field(
                "short_stem",
                &self.short_stem.as_ref().map(|_| "[REDACTED]"),
            )
            .field("prompt", &"[REDACTED]")
            .field("multi_select", &self.multi_select)
            .field("option_count", &self.options.len())
            .field("is_free_text_only", &self.is_free_text_only)
            .field("is_other", &self.is_other)
            .finish_non_exhaustive()
    }
}

/// 上层回传的单个子题选中项列表。
#[derive(Clone, Eq, PartialEq)]
pub struct DriverElicitationAnswer {
    /// 目标子题标识。
    pub question_id: String,
    /// 选中的选项标识列表。
    pub selected_option_ids: Vec<String>,
}

impl fmt::Debug for DriverElicitationAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverElicitationAnswer")
            .field("selected_count", &self.selected_option_ids.len())
            .finish_non_exhaustive()
    }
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
    /// 确认已完成本机浏览器外部网页授权。
    UrlAuthCompleted,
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
                .field("answer_count", &answers.len())
                .field("custom_note", &custom_note.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::UrlAuthCompleted => f.write_str("UrlAuthCompleted"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// 净化反向 `ServerRequest` 方法名（仅保留安全可打印 ASCII 非空白字符并限制 128 字节）。
#[must_use]
pub fn sanitize_reverse_method_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(128));
    for ch in raw.trim().chars() {
        if ch.is_ascii() && (0x21..=0x7E).contains(&(ch as u32)) {
            if out.len() >= 128 {
                break;
            }
            out.push(ch);
        }
    }
    if out.is_empty() {
        "unknown".to_owned()
    } else {
        out
    }
}

/// 双轨未知反向 `ServerRequest`（已回复 `-32601`）的脱敏诊断通知。
#[derive(Clone, Eq, PartialEq)]
pub struct UnknownReverseRequestNotice {
    /// 净化后的请求方法名（不含参数载荷）。
    pub method: String,
    /// 可选来源原生会话或线程标识（用于精准路由到所属会话时间线）。
    pub native_session_id: Option<String>,
}

impl fmt::Debug for UnknownReverseRequestNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnknownReverseRequestNotice")
            .field("has_native_session", &self.native_session_id.is_some())
            .finish_non_exhaustive()
    }
}

/// 读线程观察到未知反向请求（已立即回复 `-32601`）的同步回调（必须迅速返回）。
pub type UnknownReverseRequestObserver = Arc<dyn Fn(UnknownReverseRequestNotice) + Send + Sync>;

/// 反向结构化提问入站参数校验失败的语义错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidElicitationParams;

impl fmt::Display for InvalidElicitationParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid elicitation parameters")
    }
}

impl std::error::Error for InvalidElicitationParams {}

/// 为去重集合分配确定性的唯一标识符（重复时依次附加 `#2`、`#3`... 后缀）。
pub(crate) fn allocate_unique_id(base: &str, used: &mut HashSet<String>) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_unique_id_generates_deterministic_suffixes() {
        let mut used = HashSet::new();
        assert_eq!(allocate_unique_id("opt", &mut used), "opt");
        assert_eq!(allocate_unique_id("opt", &mut used), "opt#2");
        assert_eq!(allocate_unique_id("opt", &mut used), "opt#3");
    }

    #[test]
    fn neutral_elicitation_models_redact_sensitive_text_in_debug() {
        let q = DriverElicitationQuestion {
            id: "q1".to_owned(),
            short_stem: Some("SECRET_STEM".to_owned()),
            prompt: "SECRET_PROMPT".to_owned(),
            multi_select: false,
            options: vec![DriverElicitationOption {
                id: "opt1".to_owned(),
                label: "SECRET_LABEL".to_owned(),
                description: Some("SECRET_DESC".to_owned()),
                recommended: true,
                raw_json_value: None,
                raw_label: None,
            }],
            is_free_text_only: false,
            is_other: false,
        };
        let decision = DriverElicitationDecision::Submit {
            answers: vec![DriverElicitationAnswer {
                question_id: "q1".to_owned(),
                selected_option_ids: vec!["opt1".to_owned()],
            }],
            custom_note: Some("SECRET_NOTE".to_owned()),
        };

        let dbg = format!("{q:?} {decision:?}");
        for secret in [
            "SECRET_STEM",
            "SECRET_PROMPT",
            "SECRET_LABEL",
            "SECRET_DESC",
            "SECRET_NOTE",
        ] {
            assert!(!dbg.contains(secret), "提问调试输出含敏感内容");
        }
    }

    #[test]
    fn sanitize_reverse_method_name_filters_control_chars_and_falls_back() {
        assert_eq!(
            sanitize_reverse_method_name("  experimental/future\nPrompt\t"),
            "experimental/futurePrompt"
        );
        assert_eq!(sanitize_reverse_method_name("\u{0007}\n "), "unknown");
    }
}
