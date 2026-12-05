//! ACP 下行驱动脱敏错误类型与诊断摘要工具。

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

/// 标准 ACP 下行驱动错误（所有公开展示严禁暴露提示词正文、工具参数或环境变量密钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AcpDriverError {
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
    /// 对端 Harness 按标准 ACP 表达不支持指定方法或能力（例如 JSON-RPC `-32601`）。
    CapabilityUnsupported {
        /// 不支持的方法或能力名称。
        capability: String,
    },
    /// 对端输出单行超出 `MAX_ACP_LINE_BYTES` 硬上限，为防止内存溢出已截断关闭。
    LineTooLarge {
        /// 单行字节硬上限。
        limit: usize,
    },
    /// 底层管道已断开、写入队列关闭或子进程意外退出。
    TransportClosed {
        /// 可选脱敏 `stderr` 末尾摘要。
        stderr_summary: Option<String>,
    },
    /// ACP 请求或关闭等待超时。
    Timeout {
        /// 超时的操作阶段名称。
        operation: &'static str,
    },
    /// 对端返回 JSON-RPC 标准业务或协议错误。
    JsonRpcError {
        /// JSON-RPC 错误码。
        code: i64,
        /// 脱敏错误描述。
        message: String,
    },
    /// ACP 报文格式或必要字段无效。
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

impl AcpDriverError {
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

impl fmt::Display for AcpDriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProcessSpawnFailed { reason } => {
                write!(f, "拉起受管 Harness 进程失败：{reason}")
            }
            Self::ProtocolIncompatible { detail } => {
                write!(f, "ACP 协议版本不兼容：{detail}")
            }
            Self::CapabilityUnsupported { capability } => {
                write!(f, "对端 Harness 不支持能力：{capability}")
            }
            Self::LineTooLarge { limit } => {
                write!(f, "ACP 单行报文超过安全上限（{limit} 字节），已拒绝并断开")
            }
            Self::TransportClosed { stderr_summary } => {
                if let Some(summary) = stderr_summary
                    && !summary.is_empty()
                {
                    write!(f, "ACP 传输通道已关闭（诊断摘要：{summary}）")
                } else {
                    f.write_str("ACP 传输通道已关闭")
                }
            }
            Self::Timeout { operation } => write!(f, "ACP 操作超时：{operation}"),
            Self::JsonRpcError { code, message } => {
                write!(f, "ACP 对端返回错误（code={code}）：{message}")
            }
            Self::InvalidPayload { context } => write!(f, "ACP 载荷无效：{context}"),
            Self::ShutdownFailed { reason } => write!(f, "回收受管 Harness 进程树失败：{reason}"),
        }
    }
}

impl std::error::Error for AcpDriverError {}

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
}
