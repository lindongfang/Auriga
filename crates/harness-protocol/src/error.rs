//! 多协议下行驱动脱敏错误模型、结构化风控分类提示与兼容别名。

use std::fmt;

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

impl DriverErrorHint {
    /// 返回仅用于脱敏展示的归一化安全描述文本（单向输出，严禁反向解析语义）。
    #[must_use]
    pub const fn safe_label(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::AuthInvalid => Some("检测到未认证错误 (401)"),
            Self::PolicyRestricted => Some("检测到条款或账号限制 (403/ToS)"),
            Self::RateLimited => Some("检测到速率限制 (429)"),
            Self::QuotaExceeded => Some("检测到配额耗尽"),
        }
    }
}

/// 多协议下行驱动脱敏错误（所有公开展示严禁暴露提示词正文、工具参数或环境变量密钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DriverError {
    Launch(auriga_platform::process::LaunchFault),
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
        /// 结构化风控/鉴权分类提示（仅在扫描瞬态原始诊断文本时生成）。
        hint: DriverErrorHint,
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
        /// 结构化风控/鉴权分类提示（不依赖 `message` 文案反推）。
        hint: DriverErrorHint,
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
    /// 提取协议中立的风控、限流或鉴权分类提示（`JsonRpcError` / `TransportClosed` 直接消费结构化字段，不反推展示文本）。
    #[must_use]
    pub fn risk_hint(&self) -> DriverErrorHint {
        match self {
            Self::JsonRpcError { hint, .. } | Self::TransportClosed { hint, .. } => *hint,
            Self::ProcessSpawnFailed { reason } | Self::ProtocolIncompatible { detail: reason } => {
                Self::classify_text(reason)
            }
            _ => DriverErrorHint::None,
        }
    }

    /// 依据对端数字错误码与原始提示文本推导风控分类（原始文本用完即丢弃）。
    #[must_use]
    pub fn classify_code_and_text(code: i64, text: &str) -> DriverErrorHint {
        if code == -32601 {
            return DriverErrorHint::None;
        }
        if matches!(code, 401 | -32001) {
            return DriverErrorHint::AuthInvalid;
        }
        if matches!(code, 402 | -32002) {
            return DriverErrorHint::QuotaExceeded;
        }
        if matches!(code, 429 | -32029) {
            return if Self::classify_text(text) == DriverErrorHint::QuotaExceeded {
                DriverErrorHint::QuotaExceeded
            } else {
                DriverErrorHint::RateLimited
            };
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

    /// 依据瞬态诊断文本推导风控分类（大小写不敏感，并对状态码与短词强制词边界校验）。
    #[must_use]
    pub fn classify_text(text: &str) -> DriverErrorHint {
        let lower = text.to_ascii_lowercase();
        if contains_http_status_token(&lower, "403")
            || contains_ascii_token_boundary(&lower, "tos")
            || contains_any(
                &lower,
                &[
                    "policy",
                    "suspended",
                    "banned",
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
                "usage limit",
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
        if contains_http_status_token(&lower, "429")
            || contains_any(
                &lower,
                &[
                    "rate limit",
                    "rate_limit",
                    "ratelimit",
                    "too many requests",
                    "限流",
                ],
            )
        {
            return DriverErrorHint::RateLimited;
        }
        if contains_http_status_token(&lower, "401")
            || contains_any(
                &lower,
                &[
                    "unauthorized",
                    "unauthenticated",
                    "authentication required",
                    "authentication failed",
                    "auth required",
                    "auth_required",
                    "auth invalid",
                    "invalid_api_key",
                    "invalid api key",
                    "token expired",
                    "login required",
                    "not logged in",
                    "鉴权",
                    "未认证",
                ],
            )
        {
            return DriverErrorHint::AuthInvalid;
        }
        DriverErrorHint::None
    }
}

fn contains_http_status_token(lower: &str, code: &str) -> bool {
    contains_ascii_token_boundary(lower, code)
}

fn contains_ascii_token_boundary(lower: &str, token: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = token.as_bytes();
    if bytes.len() < needle.len() {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = lower[start..].find(token) {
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
            Self::Launch(fault) => write!(f, "受控启动失败 {fault:?}"),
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
            Self::TransportClosed { stderr_summary, .. } => {
                if let Some(summary) = stderr_summary
                    && !summary.is_empty()
                {
                    write!(f, "传输通道已关闭（诊断摘要：{summary}）")
                } else {
                    f.write_str("传输通道已关闭")
                }
            }
            Self::Timeout { operation } => write!(f, "操作超时：{operation}"),
            Self::JsonRpcError { code, message, .. } => {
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
    fn classify_code_and_text_distinguishes_variants_excludes_32601_and_prevents_false_positives() {
        assert_eq!(
            DriverError::classify_code_and_text(-32601, "Method not found: quota"),
            DriverErrorHint::None
        );
        assert_eq!(
            DriverError::classify_code_and_text(401, "unauthorized SYN_SECRET_ALPHA"),
            DriverErrorHint::AuthInvalid
        );
        assert_eq!(
            DriverError::classify_code_and_text(
                403,
                "403 Terms of Service restricted SYN_SECRET_BETA"
            ),
            DriverErrorHint::PolicyRestricted
        );
        assert_eq!(
            DriverError::classify_code_and_text(429, "too many requests"),
            DriverErrorHint::RateLimited
        );
        assert_eq!(
            DriverError::classify_code_and_text(429, "Quota exhausted SYN_SECRET_GAMMA"),
            DriverErrorHint::QuotaExceeded
        );
        assert_eq!(
            DriverError::classify_code_and_text(-32002, "billing"),
            DriverErrorHint::QuotaExceeded
        );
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
            DriverError::classify_text("ToS violation detected"),
            DriverErrorHint::PolicyRestricted
        );

        // 严格词边界防误报负例：含子串 auth / 401 / 429 / 403 / tos 的常规诊断绝不误判。
        for benign in [
            "author",
            "authority",
            "oauth",
            "port=14010 ok",
            "127.0.0.1:14010",
            "line 4290",
            "4290",
            "listening on port 1403",
            "centos photos protos",
            "/home/author/oauth-app/main.rs:4290",
        ] {
            assert_eq!(
                DriverError::classify_text(benign),
                DriverErrorHint::None,
                "常规诊断文本不应误触发风控分类：{benign:?}"
            );
        }
    }

    #[test]
    fn risk_hint_reads_structured_field_without_reverse_parsing_display_text() {
        let auth: AcpDriverError = DriverError::JsonRpcError {
            code: 401,
            hint: DriverErrorHint::AuthInvalid,
            message: "对端拒绝请求".to_owned(),
        };
        assert_eq!(auth.risk_hint(), DriverErrorHint::AuthInvalid);
        assert!(matches!(auth, AcpDriverError::JsonRpcError { .. }));

        let rate = DriverError::JsonRpcError {
            code: 429,
            hint: DriverErrorHint::RateLimited,
            message: "neutral display message".to_owned(),
        };
        assert_eq!(rate.risk_hint(), DriverErrorHint::RateLimited);

        let quota = DriverError::JsonRpcError {
            code: -32002,
            hint: DriverErrorHint::QuotaExceeded,
            message: "neutral quota message".to_owned(),
        };
        assert_eq!(quota.risk_hint(), DriverErrorHint::QuotaExceeded);

        let policy = DriverError::TransportClosed {
            hint: DriverErrorHint::PolicyRestricted,
            stderr_summary: Some("自定义安全展示文本".to_owned()),
        };
        assert_eq!(policy.risk_hint(), DriverErrorHint::PolicyRestricted);
        assert!(
            !policy.to_string().contains("SYN_SECRET"),
            "策略错误含敏感内容"
        );

        // 即使展示文本中包含关键词，当结构化 hint 为 None 时也绝不反推。
        let no_reverse_rpc = DriverError::JsonRpcError {
            code: 401,
            hint: DriverErrorHint::None,
            message: "unauthorized 429 quota".to_owned(),
        };
        assert_eq!(no_reverse_rpc.risk_hint(), DriverErrorHint::None);

        let no_reverse_closed = DriverError::TransportClosed {
            hint: DriverErrorHint::None,
            stderr_summary: Some("401 unauthorized 429 rate limit".to_owned()),
        };
        assert_eq!(no_reverse_closed.risk_hint(), DriverErrorHint::None);

        let plain = DriverError::Timeout {
            operation: "initialize",
        };
        assert_eq!(plain.risk_hint(), DriverErrorHint::None);
        assert!(!plain.to_string().contains("secret"), "超时错误含敏感内容");
    }
}
