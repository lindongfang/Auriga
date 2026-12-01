/**
 * Auriga 跨端通信契约与三原语（Command / Watch / CursorStream）客户端传输抽象端口。
 *
 * 本模块保持零 DOM 与零宿主容器绑定，可在纯 Node 环境下执行完整状态流转单元测试；
 * 桌面端（进程内 IPC 或附着模式本机管道）、CLI 与同源 Web 端均通过同一通信协议模型接入，
 * 区别仅体现在连接握手时授予的权限范围（AccessScope）与帧合并策略（CoalescePolicy）。
 */

/** 服务端与客户端共享的三大通信原语标识。 */
export type PrimitiveKind = "command" | "watch" | "cursor_stream";

/** 共享通信连接在握手认证时被授予的权限范围。 */
export type AccessScope = "local_owner" | "remote_client";

/** 服务端面向不同带宽通道的增量帧合并策略。 */
export type CoalescePolicy = "micro_batch16_ms" | "adaptive_backpressure";

/** 跨端公开错误分类基线。 */
export type ContractErrorCategory =
  | "unauthorized"
  | "control_epoch_mismatch"
  | "invalid_request"
  | "capacity_exhausted"
  | "capability_unsupported"
  | "internal_unavailable";

/** 大体积二进制与长文本旁路读取协议前缀常量。 */
export const BLOB_URI_SCHEME = "auriga-blob" as const;
export const BLOB_HTTP_PREFIX = "/api/access/v1/blobs" as const;

/**
 * 单主会话写控制代际（`controlEpoch`）的线上表示。
 *
 * 服务端由“宿主启动代际 + 宿主单次运行内全局单调计数”编码为不透明字符串；
 * 客户端只能原样回传与做相等比较，不得解析、排序或比较大小。
 */
export type ControlEpochToken = string & { readonly __brand: "ControlEpochToken" };

/**
 * 会话接入层统一签发的时间线事件定序戳（实时推送与历史快照共用）。
 */
export interface TimelineEventStamp {
  /** 时间线代际（从 1 开始；外部历史改写经标准重放重建快照或快照缺口恢复时递增）。 */
  readonly generation: number;
  /** 当前代际内严格单调递增的事件序号（从 1 开始，推进流游标与快照水位）。 */
  readonly eventSeq: number;
  /** 条目首次出现的位置锚点序号（满足 1 <= anchorSeq <= eventSeq；工具晚完成原位更新保持首次 anchorSeq 不变）。 */
  readonly anchorSeq: number;
}

/** 幂等单次指令信封结构。 */
export interface CommandEnvelope<TPayload = unknown> {
  readonly requestId: string;
  readonly action: string;
  readonly controlEpoch?: ControlEpochToken;
  readonly payload: TPayload;
}

/** 最新状态覆盖监听帧（中间过期状态自动丢弃，订阅即获最新快照）。 */
export interface WatchFrame<TState = unknown> {
  readonly topic: string;
  readonly revision: number;
  readonly state: TState;
}

/** 带统一事件编号游标的有序增量帧（用于会话时间线与子 Agent 展开）。 */
export interface CursorStreamFrame<TDelta = unknown> {
  readonly streamId: string;
  readonly stamp: TimelineEventStamp;
  readonly coalesced: boolean;
  readonly delta: TDelta;
}

/** 传输无关的统一共享通信客户端端口。 */
export interface SessionTransportPort {
  sendCommand<TReq, TRes>(envelope: CommandEnvelope<TReq>): Promise<TRes>;
  subscribeWatch<TState>(topic: string, onFrame: (frame: WatchFrame<TState>) => void): () => void;
  subscribeStream<TDelta>(
    streamId: string,
    onFrame: (frame: CursorStreamFrame<TDelta>) => void,
  ): () => void;
}

/** 可选的宿主平台渐进增强能力接口（桌面壳按需注入，同源 Web 保持缺省）。 */
export interface HostPlatformPort {
  readonly pickLocalDirectory?: () => Promise<string | null>;
  readonly notifyPendingApproval?: (summary: {
    readonly sessionId: string;
    readonly toolName: string;
  }) => void;
}
