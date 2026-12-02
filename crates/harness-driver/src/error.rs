//! ACP 下行驱动脱敏错误类型与诊断摘要工具。

use std::fmt;

/// 诊断文本保留的最大字节数（防日志膨胀）。
const MAX_DIAGNOSTIC_BYTES: usize = 256;

/// 将原始诊断字符串做长度截断并清除控制字符，避免破坏单行结构化日志。
#[must_use]
pub(crate) fn sanitize_diagnostic_text(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        let safe = if ch.is_control() { ' ' } else { ch };
        if out.len() + safe.len_utf8() > MAX_DIAGNOSTIC_BYTES {
            out.push_str("...");
            break;
        }
        out.push(safe);
    }
    out.trim().to_owned()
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
        /// 经过长度截断与控制字符清理的错误描述。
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
