/**
 * Auriga 跨端通信契约与三原语（Command / Watch / CursorStream）客户端传输抽象端口。
 *
 * 本模块保持零 DOM 与零宿主容器绑定，可在纯 Node 环境下执行完整状态流转单元测试；
 * 桌面端通过 Tauri IPC Channel 实现本接口，同源 Web 端通过 WSS 实现本接口。
 */

/** 服务端与客户端共享的三大通信原语标识。 */
export type PrimitiveKind = "command" | "watch" | "cursor_stream";

/** 大体积二进制与长文本旁路读取协议前缀常量。 */
export const BLOB_URI_SCHEME = "auriga-blob" as const;
export const BLOB_HTTP_PREFIX = "/api/access/v1/blobs" as const;

/** 幂等单次指令信封结构。 */
export interface CommandEnvelope<TPayload = unknown> {
  readonly requestId: string;
  readonly action: string;
  readonly controlEpoch?: number;
  readonly payload: TPayload;
}

/** 最新状态覆盖监听帧（中间过期状态自动丢弃，订阅即获最新快照）。 */
export interface WatchFrame<TState = unknown> {
  readonly topic: string;
  readonly revision: number;
  readonly state: TState;
}

/** 带可证明代际游标的有序增量帧（用于会话时间线与子 Agent 展开）。 */
export interface CursorStreamFrame<TDelta = unknown> {
  readonly streamId: string;
  readonly generation: number;
  readonly cursor: string;
  readonly coalesced: boolean;
  readonly delta: TDelta;
}

/** 传输无关的对等客户端会话通道接口。 */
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
