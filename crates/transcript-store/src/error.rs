//! `auriga-transcript-store` 语义化错误定义。

use std::fmt;
use std::io;

use auriga_platform::PlatformError;

/// 展示快照库与 `Blob` 存储统一错误类型。
#[derive(Debug)]
pub enum TranscriptError {
    /// 打开了高于当前程序支持版本的展示快照库（零修改拒启，绝不抹除用户历史）。
    IncompatibleNewerSchema {
        /// 库文件中记录的 `user_version`。
        found: u32,
        /// 当前程序最高支持版本。
        supported: u32,
    },
    /// 快照库文件物理损坏或非合法 SQLite 文件。
    CorruptDatabase {
        /// 脱敏损坏说明。
        reason: String,
    },
    /// `blob_id` 包含路径穿越或非法字符。
    InvalidBlobId,
    /// 请求读取的 `Blob` 不存在。
    BlobNotFound,
    /// 上传临时 `Blob` 字节长度超出配置的硬上限。
    PayloadTooLarge {
        /// 实际提交字节长度。
        byte_len: usize,
        /// 允许的最大字节上限。
        limit_bytes: usize,
    },
    /// 目标 `blob_id` 已被占用或已转正，禁止覆盖写入。
    BlobConflict {
        /// 冲突的 `Blob` 标识。
        blob_id: String,
    },
    /// 临时 `Blob` 租约校验、归属或状态转换错误。
    BlobLeaseError {
        /// 校验失败上下文。
        context: &'static str,
    },
    /// 磁盘 `Blob` 校验和或完整性校验失败。
    BlobIntegrityFailed,
    /// 调用参数不合法。
    InvalidArgument {
        /// 校验失败上下文。
        context: &'static str,
    },
    /// 快照存储写线程已关闭或不可用。
    StoreClosed,
    /// 已接收的增量没有获得提交确认。
    DrainIncomplete { first_seq: u64, last_seq: u64 },
    /// 底层 SQLite 操作失败。
    Sqlite {
        /// 操作上下文。
        context: &'static str,
        /// SQLite 原始错误。
        source: rusqlite::Error,
    },
    /// 文件系统 I/O 错误。
    Io {
        /// 操作上下文。
        context: &'static str,
        /// I/O 错误。
        source: io::Error,
    },
    /// 底层平台目录或云同步排除错误。
    Platform {
        /// 平台错误。
        source: PlatformError,
    },
}

impl TranscriptError {
    pub(crate) const fn sqlite(context: &'static str, source: rusqlite::Error) -> Self {
        Self::Sqlite { context, source }
    }

    pub(crate) const fn io(context: &'static str, source: io::Error) -> Self {
        Self::Io { context, source }
    }
}

impl From<PlatformError> for TranscriptError {
    fn from(source: PlatformError) -> Self {
        Self::Platform { source }
    }
}

impl fmt::Display for TranscriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleNewerSchema { found, supported } => write!(
                f,
                "transcript.db 版本（{found}）高于当前程序支持版本（{supported}），已拒绝打开以保护历史数据"
            ),
            Self::CorruptDatabase { reason } => write!(f, "transcript.db 已损坏：{reason}"),
            Self::InvalidBlobId => f.write_str("blob_id 格式非法或包含不允许的路径字符"),
            Self::BlobNotFound => f.write_str("目标 Blob 不存在"),
            Self::PayloadTooLarge {
                byte_len,
                limit_bytes,
            } => write!(
                f,
                "临时 Blob 字节长度（{byte_len}）超出单附件硬上限（{limit_bytes}）"
            ),
            Self::BlobConflict { blob_id } => {
                write!(f, "目标 Blob（{blob_id}）已存在或已转正，禁止覆写")
            }
            Self::BlobLeaseError { context } => write!(f, "临时 Blob 租约操作被拒绝：{context}"),
            Self::BlobIntegrityFailed => f.write_str("Blob 完整性校验失败"),
            Self::InvalidArgument { context } => write!(f, "参数无效：{context}"),
            Self::DrainIncomplete {
                first_seq,
                last_seq,
            } => write!(f, "展示写入未完成，序号 {first_seq} 至 {last_seq}"),
            Self::StoreClosed => f.write_str("展示快照存储已关闭"),
            Self::Sqlite { context, source } => {
                write!(f, "transcript SQLite {context}失败：{source}")
            }
            Self::Io { context, source } => write!(f, "transcript 文件 {context}失败：{source}"),
            Self::Platform { source } => write!(f, "transcript 平台目录初始化失败：{source}"),
        }
    }
}

impl std::error::Error for TranscriptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite { source, .. } => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::Platform { source } => Some(source),
            _ => None,
        }
    }
}
