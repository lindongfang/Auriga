//! 多协议下行驱动脱敏错误模型、风控分类提示与兼容别名。

use std::fmt;

/// 下行错误或 stderr 摘要中识别出的脱敏风控/鉴权信号分类（严禁保存原始自由文本）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpRiskSignal {
    /// 401 / 未认证 / 未登录语义。
    AuthRequired,
    /// 403 / Terms of Service / 账号受限语义。
    TosRestricted,
    /// 429 / 配额耗尽 / 速率限制语义。
    QuotaExhausted,
}

impl AcpRiskSignal {
    /// 返回仅含归一化安全语义的白名单描述文本（严禁携带任何自由文本或凭据）。
    #[must_use]
    pub const fn safe_label(self) -> &'static str {
        match self {
            Self::AuthRequired => "检测到未认证错误 (401)",
            Self::TosRestricted => "检测到条款或账号限制 (403/ToS)",
            Self::QuotaExhausted => "检测到配额或速率限制 (429)",
        }
    }

    /// 从归一化安全描述文本反推风控信号。
    #[must_use]
    pub fn from_safe_label(label: &str) -> Option<Self> {
        match label {
            "检测到未认证错误 (401)" => Some(Self::AuthRequired),
            "检测到条款或账号限制 (403/ToS)" => Some(Self::TosRestricted),
            "检测到配额或速率限制 (429)" => Some(Self::QuotaExhausted),
            _ => None,
        }
    }
}

/// 识别出的 Codex `activeTurnNotSteerable` 静态安全错误信息常量（零自由文本泄漏）。
pub const ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE: &str =
    "Codex App Server active turn is not steerable (activeTurnNotSteerable)";

/// 协议中立的下行驱动错误风险/鉴权分类提示（供上层单次风控/鉴权错误脱敏分类消费）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DriverErrorHint {
    /// 无特定风控或鉴权受限提示（常规传输、超时或协议故障）。
    #[default]
    None,
    /// 对端凭据失效、未认证或登录态拒绝（如 HTTP 401 / auth required）。
    AuthInvalid,
    /// 对端触发速率限制或并发过载（如 HTTP 429 / rate limit）。
    RateLimited,
    /// 对端配额或用量上限已耗尽（如 quota exceeded / insufficient quota）。
    QuotaExceeded,
    /// 对端触发账户、合规或策略封禁限制（如 policy / suspended / banned）。
    PolicyRestricted,
}

/// 多协议下行驱动脱敏错误（所有公开展示严禁暴露提示词正文、工具参数或环境变量密钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DriverError {
    /// 拉起受管 Harness 子进程失败。
    ProcessSpawnFailed {
        /// 脱敏失败原因。
        reason: String,
    },
    /// 对端 Harness 协议版本不兼容或拒绝握手。
    ProtocolIncompatible {
        /// 对端声明或冲突说明。
        detail: String,
    },
    /// 对端 Harness 表达不支持指定方法或能力（例如 JSON-RPC `-32601`）。
    CapabilityUnsupported {
        /// 不支持的方法或能力名称。
        capability: String,
    },
    /// 对端输出单行超出帧字节硬上限，为防止内存溢出已截断关闭。
    LineTooLarge {
        /// 单行字节硬上限。
        limit: usize,
    },
    /// 底层管道已断开、写入队列关闭或子进程意外退出。
    TransportClosed {
        /// 可选脱敏 `stderr` 末尾摘要。
        stderr_summary: Option<String>,
    },
    /// 协议请求或关闭等待超时。
    Timeout {
        /// 超时的操作阶段名称。
        operation: &'static str,
    },
    /// 对端返回 JSON-RPC 或方言标准业务/协议错误。
    JsonRpcError {
        /// 错误码。
        code: i64,
        /// 脱敏错误描述。
        message: String,
    },
    /// 报文格式或必要字段无效。
    InvalidPayload {
        /// 结构校验上下文描述。
        context: &'static str,
    },
    /// 受管进程树回收失败或超时。
    ShutdownFailed {
        /// 脱敏失败原因。
        reason: String,
    },
}

impl DriverError {
    /// 是否属于 Codex 服务端返回的“当前活跃回合不可插话”（`activeTurnNotSteerable`）业务拒绝错误。
    #[must_use]
    pub fn is_active_turn_not_steerable(&self) -> bool {
        matches!(
            self,
            Self::JsonRpcError { message, .. } if message == ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE
        )
    }

    /// 提取错误中归类后的白名单风控/鉴权信号（若有）。
    #[must_use]
    pub fn risk_signal(&self) -> Option<AcpRiskSignal> {
        match self {
            Self::JsonRpcError { message, .. } => AcpRiskSignal::from_safe_label(message),
            Self::TransportClosed {
                stderr_summary: Some(summary),
            } => AcpRiskSignal::from_safe_label(summary),
            _ => None,
        }
    }

    /// 提取协议中立的风控、限流或鉴权分类提示（不破坏原有错误变体与脱敏展示）。
    #[must_use]
    pub fn risk_hint(&self) -> DriverErrorHint {
        match self {
            Self::JsonRpcError { code, message } => Self::classify_code_and_text(*code, message),
            Self::TransportClosed {
                stderr_summary: Some(summary),
            } => Self::classify_text(summary),
            Self::ProcessSpawnFailed { reason } | Self::ProtocolIncompatible { detail: reason } => {
                Self::classify_text(reason)
            }
            _ => DriverErrorHint::None,
        }
    }

    /// 依据对端数字错误码与脱敏提示文本推导风控分类。
    #[must_use]
    pub fn classify_code_and_text(code: i64, text: &str) -> DriverErrorHint {
        if matches!(code, 401 | -32001) {
            return DriverErrorHint::AuthInvalid;
        }
        if matches!(code, 429 | -32029) {
            return DriverErrorHint::RateLimited;
        }
        if matches!(code, 402 | -32002) {
            return DriverErrorHint::QuotaExceeded;
        }
        if code == 403 {
            let text_hint = Self::classify_text(text);
            return if text_hint == DriverErrorHint::None {
                DriverErrorHint::PolicyRestricted
            } else {
                text_hint
            };
        }
        Self::classify_text(text)
    }

    /// 依据脱敏诊断文本推导风控分类（大小写不敏感）。
    #[must_use]
    pub fn classify_text(text: &str) -> DriverErrorHint {
        let lower = text.to_ascii_lowercase();
        if contains_http_status_token(&lower, "403")
            || contains_any(
                &lower,
                &[
                    "policy",
                    "suspended",
                    "banned",
                    "tos",
                    "terms of service",
                    "account disabled",
                    "forbidden",
                    "restricted",
                    "策略",
                    "封禁",
                ],
            )
        {
            return DriverErrorHint::PolicyRestricted;
        }
        if contains_any(
            &lower,
            &[
                "quota",
                "insufficient_quota",
                "usage_limit",
                "usagelimit",
                "resource_exhausted",
                "billing",
                "credit",
                "配额",
                "额度",
            ],
        ) {
            return DriverErrorHint::QuotaExceeded;
        }
        if contains_any(
            &lower,
            &[
                "rate limit",
                "rate_limit",
                "ratelimit",
                "too many requests",
                "429",
                "限流",
            ],
        ) {
            return DriverErrorHint::RateLimited;
        }
        if contains_any(
            &lower,
            &[
                "unauthorized",
                "unauthenticated",
                "invalid_api_key",
                "auth",
                "token expired",
                "login required",
                "not logged in",
                "authentication required",
                "401",
                "鉴权",
                "未认证",
            ],
        ) {
            return DriverErrorHint::AuthInvalid;
        }
        DriverErrorHint::None
    }
}

/// 对下行错误码与瞬时原始文本进行内存态风控/鉴权信号分类，原始文本用完即丢弃。
#[must_use]
pub(crate) fn classify_acp_risk_signal(code: Option<i64>, raw_text: &str) -> Option<AcpRiskSignal> {
    if code == Some(-32601) {
        return None;
    }
    if code == Some(401) {
        return Some(AcpRiskSignal::AuthRequired);
    }
    if code == Some(403) {
        return Some(AcpRiskSignal::TosRestricted);
    }
    if code == Some(429) {
        return Some(AcpRiskSignal::QuotaExhausted);
    }

    let lower = raw_text.to_ascii_lowercase();
    if contains_http_status_token(&lower, "403")
        || lower.contains("terms of service")
        || lower.contains("tos restricted")
        || lower.contains("tos_restricted")
        || lower.contains("account suspended")
        || lower.contains("account disabled")
        || lower.contains("restricted")
        || lower.contains("suspended")
        || lower.contains("forbidden")
    {
        return Some(AcpRiskSignal::TosRestricted);
    }
    if contains_http_status_token(&lower, "401")
        || lower.contains("unauthorized")
        || lower.contains("unauthenticated")
        || lower.contains("not logged in")
        || lower.contains("auth required")
        || lower.contains("authentication required")
    {
        return Some(AcpRiskSignal::AuthRequired);
    }
    if contains_http_status_token(&lower, "429")
        || lower.contains("quota")
        || lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("too many requests")
        || lower.contains("resource_exhausted")
        || lower.contains("exhausted")
    {
        return Some(AcpRiskSignal::QuotaExhausted);
    }
    None
}

fn contains_http_status_token(lower: &str, code: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = code.as_bytes();
    if bytes.len() < needle.len() {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = lower[start..].find(code) {
        let idx = start + rel;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_idx = idx + needle.len();
        let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProcessSpawnFailed { reason } => {
                write!(f, "拉起受管 Harness 进程失败：{reason}")
            }
            Self::ProtocolIncompatible { detail } => {
                write!(f, "协议版本不兼容：{detail}")
            }
            Self::CapabilityUnsupported { capability } => {
                write!(f, "对端 Harness 不支持能力：{capability}")
            }
            Self::LineTooLarge { limit } => {
                write!(f, "单行报文超过安全上限（{limit} 字节），已拒绝并断开")
            }
            Self::TransportClosed { stderr_summary } => {
                if let Some(summary) = stderr_summary
                    && !summary.is_empty()
                {
                    write!(f, "传输通道已关闭（诊断摘要：{summary}）")
                } else {
                    f.write_str("传输通道已关闭")
                }
            }
            Self::Timeout { operation } => write!(f, "操作超时：{operation}"),
            Self::JsonRpcError { code, message } => {
                write!(f, "对端返回错误（code={code}）：{message}")
            }
            Self::InvalidPayload { context } => write!(f, "报文载荷无效：{context}"),
            Self::ShutdownFailed { reason } => write!(f, "回收受管 Harness 进程树失败：{reason}"),
        }
    }
}

impl std::error::Error for DriverError {}

/// 向后兼容标准 ACP 错误别名。
pub type AcpDriverError = DriverError;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_signal_classification_excludes_32601_and_leaks_zero_secret_text() {
        assert_eq!(
            classify_acp_risk_signal(None, "401 Unauthorized SYN_SECRET_ALPHA"),
            Some(AcpRiskSignal::AuthRequired)
        );
        assert_eq!(
            classify_acp_risk_signal(None, "403 Terms of Service restricted SYN_SECRET_BETA"),
            Some(AcpRiskSignal::TosRestricted)
        );
        assert_eq!(
            classify_acp_risk_signal(Some(429), "Quota exhausted SYN_SECRET_GAMMA"),
            Some(AcpRiskSignal::QuotaExhausted)
        );
        assert_eq!(
            classify_acp_risk_signal(Some(-32601), "Method not found: quota"),
            None
        );
        // 避免子串 401/403/429 误匹配普通数字。
        assert_eq!(classify_acp_risk_signal(None, "port=14010 ok"), None);

        let err = AcpDriverError::TransportClosed {
            stderr_summary: Some(AcpRiskSignal::TosRestricted.safe_label().to_owned()),
        };
        assert_eq!(err.risk_signal(), Some(AcpRiskSignal::TosRestricted));
        let disp = err.to_string();
        assert!(!disp.contains("SYN_SECRET"));
    }

    #[test]
    fn risk_hint_classifies_auth_rate_quota_policy_and_preserves_alias() {
        let auth: AcpDriverError = DriverError::JsonRpcError {
            code: 401,
            message: "对端拒绝请求".to_owned(),
        };
        assert_eq!(auth.risk_hint(), DriverErrorHint::AuthInvalid);
        assert!(matches!(auth, AcpDriverError::JsonRpcError { .. }));

        let rate = DriverError::JsonRpcError {
            code: 429,
            message: "too many requests".to_owned(),
        };
        assert_eq!(rate.risk_hint(), DriverErrorHint::RateLimited);

        let quota = DriverError::JsonRpcError {
            code: -32002,
            message: "quota".to_owned(),
        };
        assert_eq!(quota.risk_hint(), DriverErrorHint::QuotaExceeded);

        let policy = DriverError::JsonRpcError {
            code: 403,
            message: "policy suspended".to_owned(),
        };
        assert_eq!(policy.risk_hint(), DriverErrorHint::PolicyRestricted);

        let plain = DriverError::Timeout {
            operation: "initialize",
        };
        assert_eq!(plain.risk_hint(), DriverErrorHint::None);
        assert!(!plain.to_string().contains("secret"));

        // 补充 403 / usageLimit / not logged in 文本归类与非状态码数字防误判断言。
        assert_eq!(
            DriverError::classify_text("HTTP 403 Forbidden sk-secret"),
            DriverErrorHint::PolicyRestricted
        );
        assert_eq!(
            DriverError::classify_text("usageLimitExceeded for workspace"),
            DriverErrorHint::QuotaExceeded
        );
        assert_eq!(
            DriverError::classify_text("User is not logged in"),
            DriverErrorHint::AuthInvalid
        );
        assert_eq!(
            DriverError::classify_text("listening on port 1403"),
            DriverErrorHint::None
        );
    }
}
