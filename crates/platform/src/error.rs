//! `auriga-platform` 语义化错误定义（严禁向错误字符串暴露敏感环境变量或凭据原文）。

use std::fmt;
use std::io;

/// 跨平台系统原语统一错误类型。
pub enum PlatformError {
    Controlled(crate::fs::controlled::Fault),
    /// 输入路径为空、包含非法空字节或目标路径不存在/不可规范化。
    InvalidPath {
        /// 出错操作上下文描述。
        context: &'static str,
    },
    /// 路径字节数超出操作系统内核限制（例如 Unix Domain Socket 路径上限）。
    PathTooLong {
        /// 实际字节长度。
        actual_bytes: usize,
        /// 允许的最大字节长度。
        max_bytes: usize,
    },
    /// 拒绝以操作系统超级用户（`root`）或系统服务账户身份运行宿主。
    RootUserForbidden {
        /// 受限身份标识分类（不含敏感凭据）。
        identity: String,
    },
    /// 数据目录独占锁已被其他存活宿主持有。
    LockContention {
        /// 操作上下文描述。
        context: &'static str,
    },
    /// 拉起受管子进程失败。
    ProcessSpawnFailed {
        /// 失败阶段说明。
        reason: String,
    },
    /// 受管子进程组在超时窗口内未能完成排空回收。
    ProcessTerminationTimeout {
        /// 超时阶段说明。
        reason: String,
    },
    /// 登录环境采集超出配置超时上限。
    EnvCaptureTimeout,
    /// 登录环境采集失败（错误信息已脱敏，不含任何环境变量值）。
    EnvCaptureFailed {
        /// 脱敏失败原因。
        reason: String,
    },
    /// 本机通道对端身份核验未通过（跨用户或属于受管子进程树）。
    PeerRejected {
        /// 拒绝原因。
        reason: &'static str,
    },
    /// 系统密钥保管服务不可用且未授权安全降级。
    KeyVaultUnavailable {
        /// 脱敏不可用说明及修复引导。
        reason: String,
    },
    /// 密钥文件权限、属主或符号链接校验未通过。
    KeyVaultSecurityViolation {
        /// 脱敏安全违规说明。
        reason: String,
    },
    /// 密钥生成、加解密或签名操作失败（已脱敏，不含密钥材料）。
    KeyVaultOperationFailed {
        /// 脱敏操作失败说明。
        reason: String,
    },
    /// 底层系统或文件 I/O 错误。
    Io {
        /// 发生错误的操作描述。
        context: &'static str,
        /// 底层系统 I/O 错误。
        source: io::Error,
    },
}

impl PlatformError {
    /// 构造带上下文的底层 I/O 错误。
    #[must_use]
    pub const fn io(context: &'static str, source: io::Error) -> Self {
        Self::Io { context, source }
    }
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Controlled(fault) => write!(f, "受控操作失败 {fault:?}"),
            Self::InvalidPath { .. } => write!(f, "无效路径"),
            Self::PathTooLong {
                actual_bytes,
                max_bytes,
            } => write!(
                f,
                "路径长度（{actual_bytes} 字节）超过系统限制（最大 {max_bytes} 字节）"
            ),
            Self::RootUserForbidden { .. } => {
                write!(f, "禁止以特权或系统服务账户运行 Auriga 宿主")
            }
            Self::LockContention { .. } => {
                write!(f, "数据目录独占锁已被占用")
            }
            Self::ProcessSpawnFailed { .. } => write!(f, "拉起受管进程失败"),
            Self::ProcessTerminationTimeout { .. } => {
                write!(f, "回收受管进程组超时")
            }
            Self::EnvCaptureTimeout => write!(f, "采集登录环境快照超时"),
            Self::EnvCaptureFailed { .. } => write!(f, "采集登录环境快照失败"),
            Self::PeerRejected { .. } => write!(f, "本机通道拒绝接入"),
            Self::KeyVaultUnavailable { .. } => write!(f, "密钥保管不可用"),
            Self::KeyVaultSecurityViolation { .. } => {
                write!(f, "密钥文件安全策略拒绝")
            }
            Self::KeyVaultOperationFailed { .. } => write!(f, "密钥保管操作失败"),
            Self::Io { source, .. } => write!(
                f,
                "系统操作失败 ({:?}, {:?})",
                source.kind(),
                source.raw_os_error()
            ),
        }
    }
}

impl fmt::Debug for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

// 原始 I/O 错误仍可按类型匹配，诊断链不能访问未经审核的自由文本。
impl std::error::Error for PlatformError {}
