/**
 * 传输无关的纯协议响应式状态机与并发控制内核（`ES2023` 纯标准库）。
 *
 * 严守零 DOM、零 `@tauri-apps/*` 及零宿主定时器/URL 全局对象假设。
 */

import type {
  ClientFrame,
  CommandPayload,
  CommandResponse,
  ContractErrorCategory,
  CursorStreamFrame,
  DeviceAssertion,
  DisconnectReason,
  ExtensionKind,
  HelloFrame,
  ServerFrame,
  StreamLaggedNotice,
  SubscriptionCloseReason,
  TimelineGenerationToken,
  WatchState,
  WelcomeFrame,
} from "./generated/contract.js";
import type {
  CommandAction,
  CommandPayloadByAction,
  CommandResponseByAction,
  KnownWatchTopic,
  SessionTransportPort,
  WatchStateByTopic,
} from "./index.js";

/** 传输层连接生命周期状态。 */
export type TransportConnectionState = "idle" | "handshaking" | "ready" | "disconnected";

const extensionKinds = {
  turn_completed: true,
  turn_failed: true,
  approval_pending: true,
  unknown: true,
} satisfies Record<ExtensionKind, true>;

// 直连端可能收到尚未经过 Rust 反序列化的未来事件。
function normalizeExtensionKinds(values: unknown): ExtensionKind[] | null {
  if (!Array.isArray(values)) return null;
  const result: ExtensionKind[] = [];
  for (const value of values) {
    if (typeof value !== "string") return null;
    result.push(Object.hasOwn(extensionKinds, value) ? value as ExtensionKind : "unknown");
  }
  return result;
}

/** 强类型命令执行失败公开错误。 */
export class ContractCommandError extends Error {
  readonly category: ContractErrorCategory;
  readonly requestId: string;
  readonly action: CommandAction;
  readonly publicMessage: string;

  constructor(
    category: ContractErrorCategory,
    requestId: string,
    action: CommandAction,
    publicMessage: string,
  ) {
    super(`[${category}] ${action} (${requestId}): ${publicMessage}`);
    this.name = "ContractCommandError";
    this.category = category;
    this.requestId = requestId;
    this.action = action;
    this.publicMessage = publicMessage;
  }
}

/** 订阅被拒绝时回传的公开错误对象。 */
export class ContractSubscriptionError extends Error {
  readonly category: ContractErrorCategory;
  readonly subscriptionId: string;
  readonly publicMessage: string;

  constructor(
    category: ContractErrorCategory,
    subscriptionId: string,
    publicMessage: string,
  ) {
    super(`[${category}] subscription ${subscriptionId}: ${publicMessage}`);
    this.name = "ContractSubscriptionError";
    this.category = category;
    this.subscriptionId = subscriptionId;
    this.publicMessage = publicMessage;
  }
}

/** `Watch` 订阅可选回调。 */
export interface WatchSubscribeOptions {
  readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
  readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
}

/** 底层控制帧双工抽象通道（与 Tauri IPC、WSS 或内存 Mock 解耦）。 */
export interface RawFrameChannel {
  /** 共享窗口事件通道时，由页面提供独立前缀，隔离跨重载的迟到帧。 */
  readonly subscriptionPrefix?: string;
  send(frame: ClientFrame): Promise<void>;
  onFrame(handler: (frame: ServerFrame) => void): () => void;
  onDisconnect?(handler: (reason: string) => void): () => void;
  /** 若底层通道（如桌面附着管道）已完成握手，可提供预授权 `WelcomeFrame` 以免重复 `Hello`。 */
  readonly preAuthorizedWelcome?: (() => Promise<WelcomeFrame | null>) | undefined;
}

/** `FrameSessionTransport` 构造参数。 */
export interface FrameSessionTransportOptions {
  readonly deviceAssertion?: DeviceAssertion | null | undefined;
  readonly initialNodeId?: string | undefined;
}

interface PendingCommandEntry {
  readonly action: CommandAction;
  readonly resolve: (response: CommandResponse) => void;
  readonly reject: (err: Error) => void;
}

interface WatchSubscriptionEntry {
  readonly topic: KnownWatchTopic;
  lastRevision: number | null;
  readonly onUpdate: (frame: {
    readonly revision: number;
    readonly state: WatchState["snapshot"];
  }) => void;
  readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
  readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
}

interface StreamSubscriptionEntry<TDelta> {
  readonly streamId: string;
  readonly onFrame: (frame: CursorStreamFrame<TDelta>) => void;
  readonly onReset?: ((newGeneration: TimelineGenerationToken) => void) | undefined;
  readonly onLagged?: ((notice: StreamLaggedNotice) => void) | undefined;
  readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
  readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
}

function disconnectReasonText(reason: DisconnectReason): string {
  switch (reason) {
    case "host_shutdown":
      return "宿主正在停机并关闭连接";
    case "device_revoked":
      return "当前设备授权已被撤销";
    case "repairing_invalidated":
      return "配对代际已失效";
    case "protocol_incompatible":
      return "通信协议版本不兼容";
    case "unauthorized":
      return "未通过控制面准入鉴权";
    case "heartbeat_timeout":
      return "控制通道心跳超时";
    case "unknown":
    default:
      return "连接已由宿主关闭";
  }
}

/**
 * 纯协议 `SessionTransportPort` 标准实现：
 * 严格管理握手、`requestId` 并发命令匹配、单调 `Watch` 快照与有序 `CursorStream` 订阅生命周期。
 */
export class FrameSessionTransport implements SessionTransportPort {
  private readonly channel: RawFrameChannel;
  private readonly deviceAssertion: DeviceAssertion | null;
  private _nodeId: string;
  private _state: TransportConnectionState = "idle";
  private _welcome: WelcomeFrame | null = null;
  private _disconnectReason: string | null = null;

  private subscriptionSeq = 0;
  private handshakePromise: Promise<WelcomeFrame> | null = null;
  private handshakeResolve: ((welcome: WelcomeFrame) => void) | null = null;
  private handshakeReject: ((err: Error) => void) | null = null;

  private readonly pendingCommands = new Map<string, PendingCommandEntry>();
  private readonly watchSubs = new Map<string, WatchSubscriptionEntry>();
  private readonly streamSubs = new Map<string, StreamSubscriptionEntry<unknown>>();
  private readonly watchCache = new Map<
    KnownWatchTopic,
    { readonly revision: number; readonly state: WatchState["snapshot"] }
  >();
  private readonly disconnectListeners = new Set<(reason: string) => void>();

  private readonly unlistenFrame: () => void;
  private readonly unlistenDisconnect: (() => void) | null;
  private disposed = false;

  constructor(channel: RawFrameChannel, options?: FrameSessionTransportOptions) {
    this.channel = channel;
    this.deviceAssertion = options?.deviceAssertion ?? null;
    this._nodeId = options?.initialNodeId ?? "";
    this.unlistenFrame = this.channel.onFrame((frame) => {
      this.handleServerFrame(frame);
    });
    this.unlistenDisconnect = this.channel.onDisconnect
      ? this.channel.onDisconnect((reason) => {
          this.transitionToDisconnected(reason || "底层传输通道已断开");
        })
      : null;
  }

  get nodeId(): string {
    return this._nodeId;
  }

  get connectionState(): TransportConnectionState {
    return this._state;
  }

  get welcome(): WelcomeFrame | null {
    return this._welcome;
  }

  get disconnectReason(): string | null {
    return this._disconnectReason;
  }

  onDisconnected(listener: (reason: string) => void): () => void {
    this.disconnectListeners.add(listener);
    if (this._state === "disconnected" && this._disconnectReason !== null) {
      listener(this._disconnectReason);
    }
    return () => {
      this.disconnectListeners.delete(listener);
    };
  }

  getCachedWatchState<T extends KnownWatchTopic>(
    topic: T,
  ): { readonly revision: number; readonly state: WatchStateByTopic<T> } | null {
    const cached = this.watchCache.get(topic);
    if (!cached) {
      return null;
    }
    return cached as { readonly revision: number; readonly state: WatchStateByTopic<T> };
  }

  async handshake(hello: HelloFrame): Promise<WelcomeFrame> {
    if (this._state === "ready" && this._welcome) {
      return this._welcome;
    }
    if (this._state === "disconnected") {
      throw new Error(this._disconnectReason ?? "传输连接已断开，无法执行握手");
    }
    if (this.handshakePromise) {
      return this.handshakePromise;
    }

    this._state = "handshaking";
    this.handshakePromise = this.performHandshake(hello);
    return this.handshakePromise;
  }

  private async performHandshake(hello: HelloFrame): Promise<WelcomeFrame> {
    if (this.channel.preAuthorizedWelcome) {
      let preWelcome: WelcomeFrame | null = null;
      try {
        preWelcome = await this.channel.preAuthorizedWelcome();
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        this.transitionToDisconnected(msg);
        throw new Error(msg);
      }
      if (!preWelcome) {
        const msg = "预握手宿主连接不可用（未就绪或已断开）";
        this.transitionToDisconnected(msg);
        throw new Error(msg);
      }
      if (this._state === "disconnected") {
        throw new Error(this._disconnectReason ?? "传输连接已断开");
      }
      this._welcome = preWelcome;
      this._nodeId = preWelcome.nodeId;
      this._state = "ready";
      this.handshakePromise = null;
      return preWelcome;
    }

    return new Promise<WelcomeFrame>((resolve, reject) => {
      this.handshakeResolve = resolve;
      this.handshakeReject = reject;
      void this.channel
        .send({
          type: "hello",
          hello,
          deviceAssertion: this.deviceAssertion,
        })
        .catch((err: unknown) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.transitionToDisconnected(`发送 Hello 握手帧失败：${msg}`);
        });
    });
  }

  sendCommand<A extends CommandAction>(
    requestId: string,
    action: A,
    payload: CommandPayloadByAction<A>,
  ): Promise<CommandResponseByAction<A>> {
    if (this._state !== "ready") {
      return Promise.reject(
        new ContractCommandError(
          "internal_unavailable",
          requestId,
          action,
          this._state === "disconnected"
            ? (this._disconnectReason ?? "宿主连接已断开")
            : "尚未完成首帧握手，禁止发送指令",
        ),
      );
    }
    if (this.pendingCommands.has(requestId)) {
      return Promise.reject(
        new ContractCommandError(
          "invalid_request",
          requestId,
          action,
          `请求标识 ${requestId} 仍在执行中，禁止重复并发提交`,
        ),
      );
    }

    const command = { action, payload } as CommandPayload;
    return new Promise<CommandResponseByAction<A>>((resolve, reject) => {
      const typedResolve: (value: CommandResponse) => void = (response) => {
        (resolve as (value: unknown) => void)(response.data);
      };
      this.pendingCommands.set(requestId, {
        action,
        resolve: typedResolve,
        reject,
      });

      void this.channel
        .send({
          type: "command",
          requestId,
          command,
        })
        .catch((err: unknown) => {
          const entry = this.pendingCommands.get(requestId);
          if (!entry) {
            return;
          }
          this.pendingCommands.delete(requestId);
          const msg = err instanceof Error ? err.message : String(err);
          entry.reject(
            new ContractCommandError("internal_unavailable", requestId, action, msg),
          );
        });
    });
  }

  subscribeWatch<T extends KnownWatchTopic>(
    topic: T,
    onUpdate: (frame: { readonly revision: number; readonly state: WatchStateByTopic<T> }) => void,
    options?: WatchSubscribeOptions,
  ): () => void {
    const subscriptionId = this.nextSubscriptionId("watch");
    if (this._state !== "ready") {
      options?.onError?.(
        new ContractSubscriptionError(
          "internal_unavailable",
          subscriptionId,
          "未完成握手或连接已断开，无法订阅 Watch",
        ),
      );
      return () => {};
    }

    this.watchSubs.set(subscriptionId, {
      topic,
      lastRevision: null,
      onUpdate: (frame) => {
        onUpdate(frame as { readonly revision: number; readonly state: WatchStateByTopic<T> });
      },
      onError: options?.onError,
      onClose: options?.onClose,
    });

    void this.channel
      .send({
        type: "subscribe",
        subscriptionId,
        target: { kind: "watch", topic },
      })
      .catch((err: unknown) => {
        const sub = this.watchSubs.get(subscriptionId);
        if (!sub) {
          return;
        }
        this.watchSubs.delete(subscriptionId);
        const msg = err instanceof Error ? err.message : String(err);
        sub.onError?.(
          new ContractSubscriptionError("internal_unavailable", subscriptionId, msg),
        );
      });

    let unsubscribed = false;
    return () => {
      if (unsubscribed) {
        return;
      }
      unsubscribed = true;
      const existed = this.watchSubs.delete(subscriptionId);
      if (existed && this._state === "ready") {
        void this.channel.send({ type: "unsubscribe", subscriptionId }).catch(() => {});
      }
    };
  }

  subscribeStream<TDelta>(
    streamId: string,
    options: {
      readonly resumeCursor?: {
        readonly generation: TimelineGenerationToken;
        readonly lastEventSeq: number;
      };
      /** 仅报告订阅帧在当前通道的发送进度，协议没有订阅成功回执。 */
      readonly onSubscribeSend?: ((sent: Promise<void>) => void) | undefined;
      readonly onFrame: (frame: CursorStreamFrame<TDelta>) => void;
      readonly onReset?: (newGeneration: TimelineGenerationToken) => void;
      readonly onLagged?: (notice: StreamLaggedNotice) => void;
      readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
      readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
    },
  ): () => void {
    const subscriptionId = this.nextSubscriptionId("stream");
    if (this._state !== "ready") {
      options.onError?.(
        new ContractSubscriptionError(
          "internal_unavailable",
          subscriptionId,
          "未完成握手或连接已断开，无法订阅 CursorStream",
        ),
      );
      return () => {};
    }

    this.streamSubs.set(subscriptionId, {
      streamId,
      onFrame: options.onFrame as (frame: CursorStreamFrame<unknown>) => void,
      onReset: options.onReset,
      onLagged: options.onLagged,
      onError: options.onError,
      onClose: options.onClose,
    });

    const sent = this.channel.send({
      type: "subscribe",
      subscriptionId,
      target: {
        kind: "cursor_stream",
        streamId,
        resumeCursor: options.resumeCursor
          ? {
              generation: options.resumeCursor.generation,
              lastEventSeq: options.resumeCursor.lastEventSeq,
            }
          : null,
      },
    });
    options.onSubscribeSend?.(sent);
    void sent.catch((err: unknown) => {
      const sub = this.streamSubs.get(subscriptionId);
      if (!sub) {
        return;
      }
      this.streamSubs.delete(subscriptionId);
      const msg = err instanceof Error ? err.message : String(err);
      sub.onError?.(
        new ContractSubscriptionError("internal_unavailable", subscriptionId, msg),
      );
    });

    let unsubscribed = false;
    return () => {
      if (unsubscribed) {
        return;
      }
      unsubscribed = true;
      const existed = this.streamSubs.delete(subscriptionId);
      if (existed && this._state === "ready") {
        void this.channel.send({ type: "unsubscribe", subscriptionId }).catch(() => {});
      }
    };
  }

  dispose(reason = "客户端主动释放传输连接"): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    this.unlistenFrame();
    if (this.unlistenDisconnect) {
      this.unlistenDisconnect();
    }
    this.transitionToDisconnected(reason);
  }

  private nextSubscriptionId(prefix: "watch" | "stream"): string {
    this.subscriptionSeq += 1;
    return `${this.channel.subscriptionPrefix ?? ""}${prefix}-${this.subscriptionSeq}`;
  }

  private handleServerFrame(frame: ServerFrame): void {
    if (this._state === "disconnected") {
      return;
    }

    if (this._state === "handshaking" && !this.channel.preAuthorizedWelcome) {
      if (frame.type === "welcome") {
        this._welcome = frame.welcome;
        this._nodeId = frame.welcome.nodeId;
        this._state = "ready";
        const resolve = this.handshakeResolve;
        this.handshakeResolve = null;
        this.handshakeReject = null;
        this.handshakePromise = null;
        resolve?.(frame.welcome);
        return;
      }
      if (frame.type === "goodbye") {
        this.transitionToDisconnected(disconnectReasonText(frame.reason));
        return;
      }
      this.transitionToDisconnected(`首帧握手协议异常：收到非 Welcome 帧 (${frame.type})`);
      return;
    }

    switch (frame.type) {
      case "welcome":
        return;

      case "command_result": {
        const pending = this.pendingCommands.get(frame.requestId);
        if (!pending) {
          return;
        }
        this.pendingCommands.delete(frame.requestId);
        if (frame.outcome.status === "ok") {
          if (frame.outcome.response.action !== pending.action) {
            pending.reject(
              new ContractCommandError(
                "protocol_incompatible",
                frame.requestId,
                pending.action,
                `响应 action 错配：期望 ${pending.action}，实际 ${frame.outcome.response.action}`,
              ),
            );
            return;
          }
          const { response } = frame.outcome;
          if (
            response.action === "workspace_files_list" &&
            (!response.data || (Object.prototype.hasOwnProperty.call(response.data, "changesAvailable") &&
              typeof response.data.changesAvailable !== "boolean"))
          ) {
            pending.reject(new ContractCommandError(
              "protocol_incompatible", frame.requestId, pending.action, "文件变更清单可用性格式无效",
            ));
            return;
          }
          if (response.action === "read_only_extension") {
            const subscriptions = normalizeExtensionKinds(response.data?.subscriptions);
            const grants = normalizeExtensionKinds(response.data?.grants);
            if (!subscriptions || !grants) {
              pending.reject(new ContractCommandError(
                "protocol_incompatible", frame.requestId, pending.action, "扩展事件列表格式无效",
              ));
              return;
            }
            pending.resolve({ ...response, data: { ...response.data, subscriptions, grants } });
          } else {
            pending.resolve(response);
          }
        } else {
          pending.reject(
            new ContractCommandError(
              frame.outcome.category,
              frame.requestId,
              pending.action,
              frame.outcome.message,
            ),
          );
        }
        return;
      }

      case "watch_update": {
        const sub = this.watchSubs.get(frame.subscriptionId);
        if (!sub || frame.state.topic !== sub.topic) {
          return;
        }
        if (sub.lastRevision !== null && frame.revision <= sub.lastRevision) {
          return;
        }
        sub.lastRevision = frame.revision;
        const snapshot = frame.state.snapshot;
        this.watchCache.set(sub.topic, {
          revision: frame.revision,
          state: snapshot,
        });
        sub.onUpdate({
          revision: frame.revision,
          state: snapshot,
        });
        return;
      }

      case "stream_delta": {
        const sub = this.streamSubs.get(frame.subscriptionId);
        if (!sub || frame.frame.streamId !== sub.streamId) {
          return;
        }
        sub.onFrame(frame.frame as CursorStreamFrame<unknown>);
        return;
      }

      case "stream_reset": {
        const sub = this.streamSubs.get(frame.subscriptionId);
        if (!sub) {
          return;
        }
        sub.onReset?.(frame.generation);
        return;
      }

      case "stream_lagged": {
        const sub = this.streamSubs.get(frame.subscriptionId);
        if (!sub) {
          return;
        }
        sub.onLagged?.(frame.notice);
        return;
      }

      case "subscription_rejected": {
        const err = new ContractSubscriptionError(
          frame.category,
          frame.subscriptionId,
          frame.message,
        );
        const watchSub = this.watchSubs.get(frame.subscriptionId);
        if (watchSub) {
          this.watchSubs.delete(frame.subscriptionId);
          watchSub.onError?.(err);
          return;
        }
        const streamSub = this.streamSubs.get(frame.subscriptionId);
        if (streamSub) {
          this.streamSubs.delete(frame.subscriptionId);
          streamSub.onError?.(err);
        }
        return;
      }

      case "subscription_closed": {
        const watchSub = this.watchSubs.get(frame.subscriptionId);
        if (watchSub) {
          this.watchSubs.delete(frame.subscriptionId);
          watchSub.onClose?.(frame.reason);
          return;
        }
        const streamSub = this.streamSubs.get(frame.subscriptionId);
        if (streamSub) {
          this.streamSubs.delete(frame.subscriptionId);
          streamSub.onClose?.(frame.reason);
        }
        return;
      }

      case "goodbye": {
        this.transitionToDisconnected(disconnectReasonText(frame.reason));
      }
    }
  }

  private transitionToDisconnected(reason: string): void {
    if (this._state === "disconnected") {
      return;
    }
    this._state = "disconnected";
    this._disconnectReason = reason;

    const hsReject = this.handshakeReject;
    this.handshakeResolve = null;
    this.handshakeReject = null;
    this.handshakePromise = null;
    hsReject?.(new Error(reason));

    const pending = [...this.pendingCommands.entries()];
    this.pendingCommands.clear();
    for (const [requestId, entry] of pending) {
      entry.reject(
        new ContractCommandError(
          "internal_unavailable",
          requestId,
          entry.action,
          `命令未收到确认，执行结果未知。${reason}`,
        ),
      );
    }

    const watches = [...this.watchSubs.values()];
    this.watchSubs.clear();
    for (const sub of watches) {
      sub.onClose?.("stream_ended");
    }

    const streams = [...this.streamSubs.values()];
    this.streamSubs.clear();
    for (const sub of streams) {
      sub.onClose?.("stream_ended");
    }

    for (const listener of this.disconnectListeners) {
      listener(reason);
    }
  }
}
