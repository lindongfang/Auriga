use serde::{Deserialize, Serialize};

/// 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ContractErrorCategory {
    /// 首帧 `Hello` 协议主版本与当前宿主不兼容。
    ProtocolIncompatible,
    /// 未认证、签名无效、设备已撤销或连接权限范围（`AccessScope`）不足。
    Unauthorized,
    /// 请求参数违反闭合结构契约（含同幂等键不同参数冲突）。
    InvalidRequest,
    /// 对端 Harness 按标准 ACP 表达不支持该能力。
    CapabilityUnsupported,
    /// 核心控制面存储或内部协调不可用。
    InternalUnavailable,
    /// 命令可能已执行，原结果不可安全重放，需核实后再操作。
    ReceiptUnavailable,
    /// 官方 Harness 凭证未登录或返回 401 未认证。
    HarnessAuthRequired,
    /// 官方 Harness 触发 403 / 服务条款（ToS）或账号限制。
    HarnessTosRestricted,
    /// 官方 Harness 触发 429 / 配额或速率耗尽。
    HarnessQuotaExhausted,
    /// 未知错误分类（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 宿主下发 `Goodbye` 主动断开连接时的闭合原因枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// 宿主正在按确定性顺序停机。
    HostShutdown,
    /// 对端设备已被撤销信任授权。
    DeviceRevoked,
    /// 设备重新配对推进了认证代际，旧连接授权失效。
    RepairingInvalidated,
    /// 首帧 `Hello` 协议主版本不兼容。
    ProtocolIncompatible,
    /// 身份认证失败、未授权或授权过期。
    Unauthorized,
    /// 远程连接心跳保活超时。
    HeartbeatTimeout,
    /// 未知断开原因（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 宿主下发 `SubscriptionClosed` 关闭单个响应订阅时的原因枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionCloseReason {
    /// 客户端主动退订。
    Unsubscribed,
    /// 目标会话已被手动彻底删除。
    SessionDeleted,
    /// 慢连接降级触发流关闭，需由快照分页补齐后重新订阅。
    Lagged,
    /// 目标增量流已正常终结。
    StreamEnded,
    /// 未知订阅关闭原因（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}
