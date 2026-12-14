/**
 * Auriga 跨端通信契约与三原语（Command / Watch / CursorStream）客户端传输抽象内核。
 *
 * 本模块显式锁定 `ES2023` 纯标准库编译环境，保持零浏览器 DOM 与零 `@tauri-apps/*` 绑定，
 * 可在纯 Node 环境下执行完整状态流转单测，同时作为外部客户端项目的标准公开协议参考。
 *
 * 协议常量与线上数据结构全部由 Rust `crates/protocol` 单一真源自动生成（`./generated/contract.ts`），
 * 本文件只维护前端专属的传输与宿主能力端口，不得手写重复的协议类型。
 */

import type {
  CommandPayload,
  CommandResponse,
  CursorStreamFrame,
  HelloFrame,
  StreamLaggedNotice,
  SubscriptionCloseReason,
  TimelineGenerationToken,
  WatchState,
  WatchTopic,
  WelcomeFrame,
} from "./generated/contract.js";
import type { ContractSubscriptionError, WatchSubscribeOptions } from "./transport.js";

export * from "./generated/contract.js";
export * from "./transport.js";
export * from "./timeline.js";
export * from "./timeline-index.js";
export * from "./recovery.js";
export * from "./multinode.js";

/** 已定义的可执行强类型指令名称联合。 */
export type CommandAction = CommandPayload["action"];

/** 按指令 `action` 精确推导的指令载荷参数类型。 */
export type CommandPayloadByAction<A extends CommandAction> = Extract<
  CommandPayload,
  { readonly action: A }
>["payload"];

/** 按指令 `action` 精确推导的成功响应数据类型。 */
export type CommandResponseByAction<A extends CommandAction> = Extract<
  CommandResponse,
  { readonly action: A }
>["data"];

/** 排除未知兜底值 `"unknown"` 后的已知 `Watch` 订阅主题联合。 */
export type KnownWatchTopic = Exclude<WatchTopic, "unknown">;

/** 按 `Watch` 订阅主题精确推导的状态快照类型。 */
export type WatchStateByTopic<T extends KnownWatchTopic> = Extract<
  WatchState,
  { readonly topic: T }
>["snapshot"];

/** 传输无关的单节点共享通信客户端端口（桌面工作台按 `nodeId` 多路汇总多个节点实例，见 ADR-0006）。 */
export interface SessionTransportPort {
  /** 当前连接绑定的目标节点标识（与握手 `WelcomeFrame.nodeId` 对齐；会话标识与时间线游标均按节点隔离）。 */
  readonly nodeId: string;
  handshake(hello: HelloFrame): Promise<WelcomeFrame>;
  sendCommand<A extends CommandAction>(
    requestId: string,
    action: A,
    payload: CommandPayloadByAction<A>,
  ): Promise<CommandResponseByAction<A>>;
  subscribeWatch<T extends KnownWatchTopic>(
    topic: T,
    onUpdate: (frame: { readonly revision: number; readonly state: WatchStateByTopic<T> }) => void,
    options?: WatchSubscribeOptions,
  ): () => void;
  subscribeStream<TDelta>(
    streamId: string,
    options: {
      /** 续接游标：代际只做相等比较，不相等时宿主下发换代重置。 */
      readonly resumeCursor?: {
        readonly generation: TimelineGenerationToken;
        readonly lastEventSeq: number;
      };
      /** 仅报告订阅帧在当前通道的发送进度，协议没有订阅成功回执。 */
      readonly onSubscribeSend?: ((sent: Promise<void>) => void) | undefined;
      readonly onFrame: (frame: CursorStreamFrame<TDelta>) => void;
      /** 收到宿主时间线换代重置信号时回调（见 ADR-0011）。 */
      readonly onReset?: (newGeneration: TimelineGenerationToken) => void;
      readonly onLagged?: (notice: StreamLaggedNotice) => void;
      readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
      readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
    },
  ): () => void;
}

/** 宿主平台渐进增强能力接口（桌面壳按平台注入，彻底解耦自定义协议 URL 差异与系统对话框）。 */
export interface HostPlatformPort {
  /** 按节点与大载荷标识构造平台匹配的只读 `auriga-blob` URL（远程节点大载荷由桌面 Rust 侧代理）。 */
  readonly resolveBlobUrl: (nodeId: string, blobId: string) => string;
  readonly pickLocalDirectory?: () => Promise<string | null>;
  readonly notifyPendingApproval?: (summary: {
    readonly nodeId: string;
    readonly sessionId: string;
    readonly toolName: string;
  }) => void;
}
