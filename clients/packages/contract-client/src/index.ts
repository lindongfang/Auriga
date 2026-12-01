/**
 * Auriga 跨端通信契约与三原语（Command / Watch / CursorStream）客户端传输抽象内核。
 *
 * 本模块显式锁定 `ES2023` 纯标准库编译环境，保持零浏览器 DOM 与零 `@tauri-apps/*` 绑定，
 * 可在纯 Node 环境下执行完整状态流转单测，同时作为外部客户端项目的标准公开协议参考。
 */

/** 客户端—宿主共享通信协议主版本号（首帧 Hello 强校验）。 */
export const PROTOCOL_VERSION = 1 as const;

/** 跨语言（Rust u64 ↔ JS Number.MAX_SAFE_INTEGER）安全时间线序号上限（2^53 - 1）。 */
export const MAX_SAFE_TIMELINE_SEQ = 9007199254740991 as const;

/** 大体积二进制与长文本旁路读取协议前缀常量。 */
export const BLOB_URI_SCHEME = "auriga-blob" as const;
export const BLOB_HTTP_PREFIX = "/api/access/v1/blobs" as const;

/** 服务端与客户端共享的三大通信原语标识。 */
export type PrimitiveKind = "command" | "watch" | "cursor_stream";

/** 共享通信连接在握手认证时被授予的权限范围。 */
export type AccessScope = "local_owner" | "remote_client" | "remote_notifier";

/** 首帧 Hello 握手中声明的接入客户端形态。 */
export type ClientKind =
  | "desktop_workbench"
  | "local_cli"
  | "external_client"
  | "notifier_relay";

/** CursorStream 在待发缓冲积压时对同一 anchorSeq 条目的跨交错帧合并语义。 */
export type DeltaMergeMode = "append" | "replace";

/** Command 幂等去重记录的存储持久性分级。 */
export type CommandDurability = "persistent" | "ephemeral";

/** 面向 RemoteNotifier 外层暴露的推送投递紧急度提示。 */
export type AttentionUrgency = "alert" | "silent";

/** 跨端公开错误分类基线。 */
export type ContractErrorCategory =
  | "protocol_incompatible"
  | "unauthorized"
  | "control_epoch_mismatch"
  | "invalid_request"
  | "capacity_exhausted"
  | "capability_unsupported"
  | "internal_unavailable";

/**
 * 单主会话写控制代际（`controlEpoch`）的线上表示。
 *
 * 服务端由“宿主启动代际 + 宿主单次运行内全局单调计数”编码为不透明字符串；
 * 客户端只能原样回传与做相等比较，不得解析、排序或比较大小。
 */
export type ControlEpochToken = string & { readonly __brand: "ControlEpochToken" };

/** 连接首帧强制执行的协议版本与客户端身份能力握手帧。 */
export interface HelloFrame {
  readonly protocolVersion: number;
  readonly productVersion: string;
  readonly clientKind: ClientKind;
}

/** 会话接入层统一签发的时间线事件定序戳（实时推送与历史快照共用，上限 2^53 - 1）。 */
export interface TimelineEventStamp {
  /** 时间线代际（从 1 开始；启用前先落 control.db 预写租约，重放换代或崩溃缺口恢复时递增）。 */
  readonly generation: number;
  /** 当前代际内严格单调递增的事件序号（从 1 开始，推进流游标与快照水位）。 */
  readonly eventSeq: number;
  /** 条目首次出现的位置锚点序号（满足 1 <= anchorSeq <= eventSeq；原位更新保持首次 anchorSeq 不变）。 */
  readonly anchorSeq: number;
}

/** 慢连接待发缓冲触及字节硬上限时下发的流滞后降级通知。 */
export interface StreamLaggedNotice {
  readonly generation: number;
  readonly watermarkEventSeq: number;
}

/** 面向 RemoteNotifier 按中继作用域下发的端到端 HPKE 加密提醒信封。 */
export interface AttentionDigestEnvelope {
  readonly pushTargetId: string;
  readonly notificationId: string;
  readonly urgency: AttentionUrgency;
  readonly ciphertext: string;
}

/** 两级幂等单次指令信封结构。 */
export interface CommandEnvelope<TPayload = unknown> {
  readonly requestId: string;
  readonly action: string;
  readonly durability: CommandDurability;
  readonly controlEpoch?: ControlEpochToken;
  readonly payload: TPayload;
}

/** 最新状态覆盖监听帧（中间过期状态自动丢弃，订阅即获最新快照）。 */
export interface WatchFrame<TState = unknown> {
  readonly topic: string;
  readonly revision: number;
  readonly state: TState;
}

/** 带统一事件编号游标与合并标记的有序增量帧（用于会话时间线与子 Agent 展开）。 */
export interface CursorStreamFrame<TDelta = unknown> {
  readonly streamId: string;
  readonly stamp: TimelineEventStamp;
  readonly mergeMode: DeltaMergeMode;
  readonly coalesced: boolean;
  readonly delta: TDelta;
}

/** 传输无关的统一共享通信客户端端口。 */
export interface SessionTransportPort {
  handshake(hello: HelloFrame): Promise<AccessScope>;
  sendCommand<TReq, TRes>(envelope: CommandEnvelope<TReq>): Promise<TRes>;
  subscribeWatch<TState>(topic: string, onFrame: (frame: WatchFrame<TState>) => void): () => void;
  subscribeStream<TDelta>(
    streamId: string,
    options: {
      readonly resumeCursor?: { readonly generation: number; readonly lastEventSeq: number };
      readonly onFrame: (frame: CursorStreamFrame<TDelta>) => void;
      readonly onLagged?: (notice: StreamLaggedNotice) => void;
    },
  ): () => void;
}

/** 宿主平台渐进增强能力接口（桌面壳按平台注入，彻底解耦自定义协议 URL 差异与系统对话框）。 */
export interface HostPlatformPort {
  readonly resolveBlobUrl: (blobId: string) => string;
  readonly pickLocalDirectory?: () => Promise<string | null>;
  readonly notifyPendingApproval?: (summary: {
    readonly sessionId: string;
    readonly toolName: string;
  }) => void;
}
