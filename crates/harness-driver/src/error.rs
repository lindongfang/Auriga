//! 多协议下行驱动脱敏错误模型、风控分类提示与兼容别名。

use std::fmt;

/// 协议中立的下行驱动错误风险/鉴权分类提示（供上层熔断器与配额守卫消费）。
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
        if contains_any(
            &lower,
            &[
                "policy",
                "suspended",
                "banned",
                "tos",
                "terms of service",
                "account disabled",
                "策略",
                "封禁",
            ],
        ) {
            return DriverErrorHint::PolicyRestricted;
        }
        if contains_any(
            &lower,
            &[
                "quota",
                "insufficient_quota",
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
    }
}
