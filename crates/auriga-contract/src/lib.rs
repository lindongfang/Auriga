//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、通信三原语（`Command` / `Watch` / `CursorStream`）载荷骨架与错误分类，
//! 不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

/// 产品编译期语义版本号。
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 桌面端大体积二进制与长文本旁路只读协议 Scheme。
pub const BLOB_URI_SCHEME: &str = "auriga-blob";

/// 同源 Web 端大体积二进制与长文本旁路只读路径前缀。
pub const BLOB_HTTP_PREFIX: &str = "/api/access/v1/blobs";

/// 跨端共享通信层的三类核心原语类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveKind {
    /// 带幂等请求标识的一元强类型请求/响应指令。
    Command,
    /// 最新状态快照监听流（晚订阅获最新完整快照，中间过期状态自动覆盖）。
    Watch,
    /// 带可证明代际游标的有序增量流（用于对话时间线与子 Agent 展开）。
    CursorStream,
}

/// 服务端面向不同带宽通道的增量帧合并策略。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoalescePolicy {
    /// 本机高带宽通道（如 Tauri IPC Channel）：按帧率微批直推。
    MicroBatch16Ms,
    /// 远程网络通道（如 Tailscale / 移动蜂窝 WSS）：按发送水位自适应折叠同一条目增量。
    AdaptiveBackpressure,
}

/// 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContractErrorCategory {
    /// 未认证、签名无效或设备已撤销。
    Unauthorized,
    /// 当前客户端未持有目标主会话的写控制权或 `controlEpoch` 不匹配。
    ControlEpochMismatch,
    /// 请求参数违反闭合结构契约。
    InvalidRequest,
    /// 节点活跃主会话名额已满且无可安全回收候选。
    CapacityExhausted,
    /// 对端 Harness 按标准 ACP 表达不支持该能力。
    CapabilityUnsupported,
    /// 核心控制面存储或内部协调不可用。
    InternalUnavailable,
}

/// 返回产品当前版本号。
#[must_use]
pub const fn product_version() -> &'static str {
    PRODUCT_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_blob_constants_are_non_empty() {
        assert!(!product_version().is_empty());
        assert_eq!(BLOB_URI_SCHEME, "auriga-blob");
        assert!(BLOB_HTTP_PREFIX.starts_with('/'));
    }
}
