/**
 * 多节点纯协议协调连接管理器（`ES2023` 纯标准库）。
 *
 * 严守零 DOM、零 `@tauri-apps/*` 及零宿主全局对象假设：
 * - 为每个节点独立创建并持有各自 `FrameSessionTransport` 实例；
 * - 单节点断线、重连或错误处理仅清理该节点自身在途指令与订阅，绝不波及其他已连接节点；
 * - 公开精确的断线/拒绝分类（`network_unreachable` / `tls_spki_mismatch` / `auth_rejected` / `self_loopback` 等）。
 */

import type {
  AccessScope,
  CursorStreamFrame,
  DeviceAssertion,
  HelloFrame,
  StreamLaggedNotice,
  SubscriptionCloseReason,
  TimelineGenerationToken,
  WelcomeFrame,
} from "./generated/contract.js";
import type {
  CommandAction,
  CommandPayloadByAction,
  CommandResponseByAction,
  KnownWatchTopic,
  WatchStateByTopic,
} from "./index.js";
import {
  createStreamWithRecovery,
  type ManagedStreamSubscription,
  type StreamWithRecoveryOptions,
} from "./recovery.js";
import {
  ContractCommandError,
  FrameSessionTransport,
  type ContractSubscriptionError,
  type RawFrameChannel,
  type WatchSubscribeOptions,
} from "./transport.js";

/** 多节点连接的节点类别。 */
export type NodeKind = "local" | "remote";

/** 单节点在协调管理器中的当前连接生命周期状态。 */
export type NodeConnectionStatus = "connecting" | "ready" | "disconnected";

/** 公开的远程/多节点断线与接入拒绝分类（对齐 ADR-0009）。 */
export type RemoteDisconnectCategory =
  | "network_unreachable"
  | "tls_spki_mismatch"
  | "auth_rejected"
  | "self_loopback"
  | "protocol_incompatible"
  | "user_disconnected"
  | "unknown";

/** 单个受管节点的只读连接状态快照。 */
export interface NodeConnectionSnapshot {
  readonly nodeId: string;
  readonly label: string;
  readonly kind: NodeKind;
  readonly status: NodeConnectionStatus;
  readonly disconnectCategory: RemoteDisconnectCategory | null;
  readonly errorMessage: string | null;
  readonly grantedScope: AccessScope;
  readonly acceptedFeatures: readonly string[];
}

/** 接入或重连单个节点所需的工厂配置。 */
export interface ManagedNodeConfig {
  readonly nodeId: string;
  readonly label: string;
  readonly kind: NodeKind;
  readonly hello: HelloFrame;
  readonly channelFactory: () => RawFrameChannel | Promise<RawFrameChannel>;
  readonly deviceAssertion?: DeviceAssertion | null | undefined;
}

/** 从连接错误或断线原因文本归类标准 [`RemoteDisconnectCategory`]。 */
export function classifyDisconnectReason(reason: string): RemoteDisconnectCategory {
  const lower = reason.toLowerCase();
  if (
    lower.includes("tls_spki_mismatch") ||
    lower.includes("spki") ||
    lower.includes("证书指纹") ||
    lower.includes("certificate")
  ) {
    return "tls_spki_mismatch";
  }
  if (
    lower.includes("self_loopback") ||
    lower.includes("loopback") ||
    lower.includes("自连")
  ) {
    return "self_loopback";
  }
  if (
    lower.includes("auth_rejected") ||
    lower.includes("device_revoked") ||
    lower.includes("repairing_invalidated") ||
    lower.includes("unauthorized") ||
    lower.includes("设备授权已被撤销") ||
    lower.includes("配对代际已失效") ||
    lower.includes("未通过控制面准入") ||
    lower.includes("401") ||
    lower.includes("403")
  ) {
    return "auth_rejected";
  }
  if (
    lower.includes("protocol_incompatible") ||
    lower.includes("协议版本不兼容")
  ) {
    return "protocol_incompatible";
  }
  if (
    lower.includes("user_disconnected") ||
    lower.includes("主动断开")
  ) {
    return "user_disconnected";
  }
  if (
    lower.includes("network_unreachable") ||
    lower.includes("心跳超时") ||
    lower.includes("timeout") ||
    lower.includes("eof") ||
    lower.includes("unreachable") ||
    lower.includes("connection refused") ||
    lower.includes("reset") ||
    lower.includes("断开")
  ) {
    return "network_unreachable";
  }
  return "unknown";
}

interface ManagedNodeEntry {
  config: ManagedNodeConfig;
  snapshot: NodeConnectionSnapshot;
  transport: FrameSessionTransport | null;
  unlistenDisconnect: (() => void) | null;
  pendingDisconnectCategory: RemoteDisconnectCategory | null;
  generation: number;
}

/**
 * 传输无关的多节点纯协议会话管理器：
 * 每节点独立维护 `FrameSessionTransport`，支持并发 `Command`/`Watch`/`CursorStream` 与独立断线重连。
 */
export class MultiNodeSessionManager {
  private readonly nodes = new Map<string, ManagedNodeEntry>();
  private readonly stateListeners = new Set<(snapshot: NodeConnectionSnapshot) => void>();

  /** 订阅任意节点连接状态变化。 */
  onNodeStateChange(listener: (snapshot: NodeConnectionSnapshot) => void): () => void {
    this.stateListeners.add(listener);
    return () => {
      this.stateListeners.delete(listener);
    };
  }

  /** 返回当前已知全部节点的快照列表。 */
  listNodes(): NodeConnectionSnapshot[] {
    return [...this.nodes.values()].map((entry) => entry.snapshot);
  }

  /** 查询单个节点快照。 */
  getNode(nodeId: string): NodeConnectionSnapshot | null {
    return this.nodes.get(nodeId)?.snapshot ?? null;
  }

  /** 获取单个节点当前就绪的底层 `FrameSessionTransport`。 */
  getTransport(nodeId: string): FrameSessionTransport | null {
    const entry = this.nodes.get(nodeId);
    if (!entry || entry.snapshot.status !== "ready") {
      return null;
    }
    return entry.transport;
  }

  /** 接入或替换指定节点的连接配置，并完成首帧 `Hello`/`Welcome` 握手。 */
  async connectNode(config: ManagedNodeConfig): Promise<WelcomeFrame> {
    const existing = this.nodes.get(config.nodeId);
    const generation = (existing?.generation ?? 0) + 1;
    if (existing) {
      this.teardownTransport(existing, "节点正在重新建立连接");
      existing.config = config;
      existing.generation = generation;
      existing.pendingDisconnectCategory = null;
      this.updateSnapshot(existing, {
        nodeId: config.nodeId,
        label: config.label,
        kind: config.kind,
        status: "connecting",
        disconnectCategory: null,
        errorMessage: null,
        grantedScope: "unknown",
        acceptedFeatures: [],
      });
    } else {
      const entry: ManagedNodeEntry = {
        config,
        snapshot: {
          nodeId: config.nodeId,
          label: config.label,
          kind: config.kind,
          status: "connecting",
          disconnectCategory: null,
          errorMessage: null,
          grantedScope: "unknown",
          acceptedFeatures: [],
        },
        transport: null,
        unlistenDisconnect: null,
        pendingDisconnectCategory: null,
        generation,
      };
      this.nodes.set(config.nodeId, entry);
      this.emitState(entry.snapshot);
    }

    const entry = this.nodes.get(config.nodeId);
    if (!entry || entry.generation !== generation) {
      throw new Error(`节点 ${config.nodeId} 在建连过程中已被移除`);
    }

    try {
      const channel = await config.channelFactory();
      if (entry.generation !== generation || !this.nodes.has(config.nodeId)) {
        throw new Error(`节点 ${config.nodeId} 连接已被取代或移除`);
      }

      const transport = new FrameSessionTransport(channel, {
        initialNodeId: config.nodeId,
        deviceAssertion: config.deviceAssertion ?? null,
      });
      entry.transport = transport;
      entry.unlistenDisconnect = transport.onDisconnected((reason) => {
        if (entry.generation !== generation) {
          return;
        }
        const category = entry.pendingDisconnectCategory ?? classifyDisconnectReason(reason);
        entry.pendingDisconnectCategory = null;
        this.updateSnapshot(entry, {
          ...entry.snapshot,
          status: "disconnected",
          disconnectCategory: category,
          errorMessage: reason,
        });
      });

      const welcome = await transport.handshake(config.hello);
      if (entry.generation !== generation || !this.nodes.has(config.nodeId)) {
        transport.dispose("节点连接已被取代");
        throw new Error(`节点 ${config.nodeId} 握手完成前已被取消`);
      }

      if (welcome.nodeId && welcome.nodeId !== config.nodeId) {
        const mismatchReason = `self_loopback_or_mismatch: 期望节点 ${config.nodeId}，实际收到 ${welcome.nodeId}`;
        entry.pendingDisconnectCategory = "auth_rejected";
        transport.dispose(mismatchReason);
        throw new Error(mismatchReason);
      }

      this.updateSnapshot(entry, {
        nodeId: config.nodeId,
        label: config.label,
        kind: config.kind,
        status: "ready",
        disconnectCategory: null,
        errorMessage: null,
        grantedScope: welcome.grantedScope,
        acceptedFeatures: [...welcome.acceptedFeatures],
      });
      return welcome;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      if (entry.generation === generation && this.nodes.has(config.nodeId)) {
        const category = entry.pendingDisconnectCategory ?? classifyDisconnectReason(message);
        entry.pendingDisconnectCategory = null;
        this.updateSnapshot(entry, {
          ...entry.snapshot,
          status: "disconnected",
          disconnectCategory: category,
          errorMessage: message,
        });
      }
      throw err;
    }
  }

  /** 按原节点配置重新建立连接。 */
  async reconnectNode(nodeId: string): Promise<WelcomeFrame> {
    const entry = this.nodes.get(nodeId);
    if (!entry) {
      throw new Error(`未知节点 ${nodeId}，无法重连`);
    }
    return this.connectNode(entry.config);
  }

  /** 显式断开指定节点并记录明确断线分类（不波及任何其他节点）。 */
  disconnectNode(
    nodeId: string,
    category: RemoteDisconnectCategory = "user_disconnected",
    reason = "客户端主动断开节点连接",
  ): void {
    const entry = this.nodes.get(nodeId);
    if (!entry) {
      return;
    }
    entry.generation += 1;
    entry.pendingDisconnectCategory = category;
    this.teardownTransport(entry, reason);
    this.updateSnapshot(entry, {
      ...entry.snapshot,
      status: "disconnected",
      disconnectCategory: category,
      errorMessage: reason,
    });
  }

  /** 更新已注册节点的展示标签。 */
  updateNodeLabel(nodeId: string, label: string): void {
    const entry = this.nodes.get(nodeId);
    if (!entry || entry.snapshot.label === label) {
      return;
    }
    entry.config = { ...entry.config, label };
    this.updateSnapshot(entry, {
      ...entry.snapshot,
      label,
    });
  }

  /** 彻底移除指定节点并释放其独占传输实例。 */
  removeNode(nodeId: string): void {
    const entry = this.nodes.get(nodeId);
    if (!entry) {
      return;
    }
    entry.generation += 1;
    this.teardownTransport(entry, "节点已被移除");
    this.nodes.delete(nodeId);
  }

  /** 向指定节点发送强类型控制指令。 */
  sendCommand<A extends CommandAction>(
    nodeId: string,
    requestId: string,
    action: A,
    payload: CommandPayloadByAction<A>,
  ): Promise<CommandResponseByAction<A>> {
    const transport = this.getTransport(nodeId);
    if (!transport) {
      const existing = this.nodes.get(nodeId);
      const reason =
        existing?.snapshot.errorMessage ?? `节点 ${nodeId} 当前未就绪，禁止发送指令`;
      return Promise.reject(
        new ContractCommandError("internal_unavailable", requestId, action, reason),
      );
    }
    return transport.sendCommand(requestId, action, payload);
  }

  /** 在指定节点上订阅单调 `Watch` 状态快照。 */
  subscribeWatch<T extends KnownWatchTopic>(
    nodeId: string,
    topic: T,
    onUpdate: (frame: { readonly revision: number; readonly state: WatchStateByTopic<T> }) => void,
    options?: WatchSubscribeOptions,
  ): () => void {
    const transport = this.getTransport(nodeId);
    if (!transport) {
      return () => {};
    }
    return transport.subscribeWatch(topic, onUpdate, options);
  }

  /** 在指定节点上直接订阅 `CursorStream`。 */
  subscribeStream<TDelta>(
    nodeId: string,
    streamId: string,
    options: {
      readonly resumeCursor?: {
        readonly generation: TimelineGenerationToken;
        readonly lastEventSeq: number;
      };
      readonly onFrame: (frame: CursorStreamFrame<TDelta>) => void;
      readonly onReset?: (newGeneration: TimelineGenerationToken) => void;
      readonly onLagged?: (notice: StreamLaggedNotice) => void;
      readonly onError?: ((err: ContractSubscriptionError) => void) | undefined;
      readonly onClose?: ((reason: SubscriptionCloseReason) => void) | undefined;
    },
  ): () => void {
    const transport = this.getTransport(nodeId);
    if (!transport) {
      return () => {};
    }
    return transport.subscribeStream(streamId, options);
  }

  /** 在指定节点上挂载带慢流滞后自动恢复能力的 `CursorStream`。 */
  subscribeStreamWithRecovery(
    nodeId: string,
    params: Omit<StreamWithRecoveryOptions, "transport">,
  ): ManagedStreamSubscription | null {
    const transport = this.getTransport(nodeId);
    if (!transport) {
      return null;
    }
    return createStreamWithRecovery({
      ...params,
      transport,
    });
  }

  /** 释放管理器中全部节点连接。 */
  disposeAll(): void {
    for (const entry of this.nodes.values()) {
      entry.generation += 1;
      this.teardownTransport(entry, "多节点会话管理器已销毁");
    }
    this.nodes.clear();
  }

  private teardownTransport(entry: ManagedNodeEntry, reason: string): void {
    entry.unlistenDisconnect?.();
    entry.unlistenDisconnect = null;
    if (entry.transport) {
      const old = entry.transport;
      entry.transport = null;
      old.dispose(reason);
    }
  }

  private updateSnapshot(entry: ManagedNodeEntry, next: NodeConnectionSnapshot): void {
    entry.snapshot = next;
    this.emitState(next);
  }

  private emitState(snapshot: NodeConnectionSnapshot): void {
    for (const listener of this.stateListeners) {
      listener(snapshot);
    }
  }
}
