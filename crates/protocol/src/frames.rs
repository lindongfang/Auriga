use crate::{
    CommandOutcome, CommandPayload, ContractErrorCategory, CursorStreamFrame, DeviceAssertion,
    DisconnectReason, HelloFrame, StreamLaggedNotice, SubscriptionCloseReason, SubscriptionTarget,
    TimelineDelta, TimelineGeneration, WatchState, WelcomeFrame,
};
use serde::{Deserialize, Serialize};

/// 客户端 → 宿主 统一上行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ClientFrame {
    /// 首帧版本与能力握手（远程连接另附设备签名断言）。
    Hello {
        /// 握手声明载荷。
        hello: HelloFrame,
        /// 远程连接提交的设备签名断言（本机连接传 `None`）。
        device_assertion: Option<DeviceAssertion>,
    },
    /// 两级有界幂等强类型控制指令。
    Command {
        /// 客户端生成的幂等请求标识（同键异参返回 `InvalidRequest`）。
        request_id: String,
        /// 强类型指令载荷。
        command: CommandPayload,
    },
    /// 订阅 `Watch` 或 `CursorStream`。
    Subscribe {
        /// 连接内由客户端生成的唯一订阅标识。
        subscription_id: String,
        /// 订阅目标与可选游标。
        target: SubscriptionTarget,
    },
    /// 退订已有订阅。
    Unsubscribe {
        /// 要关闭的订阅标识。
        subscription_id: String,
    },
}

/// 宿主 → 客户端 统一下行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// `StreamDelta` 是高频实时增量主载体，直接内嵌以避免每帧堆分配并保持公开枚举模式匹配稳定。
#[allow(clippy::large_enum_variant)]
pub enum ServerFrame {
    /// 握手准入确认帧。
    Welcome {
        /// 确认详情与授予权限范围。
        welcome: WelcomeFrame,
    },
    /// 与 `Command.requestId` 一一对应的结果帧。
    CommandResult {
        /// 关联请求的幂等标识。
        request_id: String,
        /// 强类型执行结果。
        outcome: CommandOutcome,
    },
    /// `Watch` 状态最新快照覆盖更新帧。
    WatchUpdate {
        /// 关联订阅标识。
        subscription_id: String,
        /// 主题内单调修订号。
        revision: u64,
        /// 最新状态快照。
        state: WatchState,
    },
    /// `CursorStream` 有序时间线增量帧。
    StreamDelta {
        /// 关联订阅标识。
        subscription_id: String,
        /// 增量帧载荷。
        frame: CursorStreamFrame<TimelineDelta>,
    },
    /// 时间线换代重置通知帧。
    StreamReset {
        /// 关联订阅标识。
        subscription_id: String,
        /// 新的不透明时间线代际令牌。
        #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
        generation: TimelineGeneration,
    },
    /// 慢连接待发缓冲触顶降级通知帧。
    StreamLagged {
        /// 关联订阅标识。
        subscription_id: String,
        /// 滞后水位通知。
        notice: StreamLaggedNotice,
    },
    /// 单个订阅请求被拒绝（权限不足或超出单连接并发上限），不影响同连接既有订阅。
    SubscriptionRejected {
        /// 关联订阅标识。
        subscription_id: String,
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含内部路径与敏感正文的公开拒绝说明。
        message: String,
    },
    /// 单个订阅关闭通知帧。
    SubscriptionClosed {
        /// 关联订阅标识。
        subscription_id: String,
        /// 关闭原因。
        reason: SubscriptionCloseReason,
    },
    /// 带明确原因主动断开连接通知帧。
    Goodbye {
        /// 断连原因。
        reason: DisconnectReason,
    },
}
