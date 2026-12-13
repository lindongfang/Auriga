/**
 * 桌面壳预握手传输适配器：
 * 严格执行 `1. onServerFrame + onHostDisconnected → 2. bootstrap() → 3. 校验 connected === true`，
 * 复用 Rust 侧已完成的 `WelcomeFrame` 授权而不重复发送 `ClientFrame::Hello`。
 */

import {
  FrameSessionTransport,
  type AccessScope,
  type RawFrameChannel,
  type ServerFrame,
  type WelcomeFrame,
} from "@auriga/contract-client";
import type { DesktopBootstrapState, DesktopBridgePort, RemoteNodeSnapshot } from "./platform-port.js";

function normalizeAccessScope(raw: string): AccessScope {
  switch (raw) {
    case "local_owner":
    case "local_admin":
    case "remote_client":
    case "remote_notifier":
      return raw;
    default:
      return "unknown";
  }
}

export function bootstrapStateToWelcome(state: DesktopBootstrapState): WelcomeFrame {
  return {
    nodeId: state.nodeId,
    protocolVersion: state.localHost?.protocolVersion ?? state.protocolVersion,
    productVersion: state.localHost?.productVersion ?? state.productVersion,
    grantedScope: normalizeAccessScope(state.grantedScope),
    acceptedFeatures: [...(state.localHost?.acceptedFeatures ?? state.acceptedFeatures)],
  };
}

export interface TauriTransportHandle {
  readonly transport: FrameSessionTransport;
  readonly getBootstrapState: () => DesktopBootstrapState | null;
  dispose(): void;
}

/**
 * 构造绑定到 `DesktopBridgePort` 的 `FrameSessionTransport`：
 * - 先注册 `onServerFrame` 与 `onHostDisconnected` 监听，防止在 `bootstrap()` 排空瞬间丢帧；
 * - 再调用 `bootstrap()` 触发 Rust 原子排空切直通并读取实时 `connected` 状态；
 * - 若 `connected === false`，立即拒绝握手并切至 `disconnected`（防假就绪）。
 */
export function createTauriFrameTransport(
  bridge: DesktopBridgePort,
): TauriTransportHandle {
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const disconnectListeners = new Set<(reason: string) => void>();
  let unlistenFrame: (() => void) | null = null;
  let unlistenDisc: (() => void) | null = null;
  let cachedBootstrap: DesktopBootstrapState | null = null;
  let disposed = false;

  const channel: RawFrameChannel = {
    async send(frame) {
      await bridge.sendFrame(frame);
    },
    onFrame(handler) {
      frameListeners.add(handler);
      return () => {
        frameListeners.delete(handler);
      };
    },
    onDisconnect(handler) {
      disconnectListeners.add(handler);
      return () => {
        disconnectListeners.delete(handler);
      };
    },
    preAuthorizedWelcome: async () => {
      // 1. 严格先完成事件监听挂载，避免 Rust bootstrap 排空时出现事件窗口丢失。
      if (!unlistenFrame) {
        unlistenFrame = await bridge.onServerFrame((frame) => {
          for (const listener of frameListeners) {
            listener(frame);
          }
        });
      }
      if (!unlistenDisc) {
        unlistenDisc = await bridge.onHostDisconnected((reason) => {
          for (const listener of disconnectListeners) {
            listener(reason);
          }
        });
      }
      if (disposed) {
        unlistenFrame?.();
        unlistenFrame = null;
        unlistenDisc?.();
        unlistenDisc = null;
        return null;
      }

      // 2. 触发桌面桥接引导并获取权威握手状态。
      const boot = await bridge.bootstrap();
      cachedBootstrap = boot;

      // 3. 仅当 connected === true 时才允许进入 ready，connected === false 时拒绝握手。
      if (!boot.connected) {
        return null;
      }
      return bootstrapStateToWelcome(boot);
    },
  };

  const transport = new FrameSessionTransport(channel);

  return {
    transport,
    getBootstrapState: () => cachedBootstrap,
    dispose() {
      if (disposed) {
        return;
      }
      disposed = true;
      unlistenFrame?.();
      unlistenFrame = null;
      unlistenDisc?.();
      unlistenDisc = null;
      transport.dispose("桌面工作台传输已释放");
    },
  };
}

/**
 * 为指定远程节点构造绑定到 `DesktopBridgePort` 进程内事件通道的 `RawFrameChannel`：
 * - 复用 Rust `RemoteNodePool` 完成后的预握手身份快照（`preAuthorizedWelcome`）；
 * - 上行经 `desktop_remote_send_frame` 定向路由至目标 `nodeId`；
 * - 下行按节点和代际过滤 `auriga://remote-server-frame` 并实时反映断线事件。
 */
export function createTauriRemoteNodeChannel(
  bridge: DesktopBridgePort,
  { nodeId, connectionGeneration }: Pick<RemoteNodeSnapshot, "nodeId" | "connectionGeneration">,
  preAuthorizedWelcome: WelcomeFrame,
): RawFrameChannel {
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const disconnectListeners = new Set<(reason: string) => void>();
  let unlistenFrame: (() => void) | null = null;
  let unlistenNodeState: (() => void) | null = null;
  let installation: Promise<void> | undefined;
  let disposed = false;

  const install = async () => {
    unlistenFrame = await bridge.onRemoteServerFrame((event) => {
      if (disposed || event.nodeId !== nodeId || event.connectionGeneration !== connectionGeneration) return;
      for (const listener of frameListeners) {
        listener(event.frame);
      }
    });
    if (disposed) return;
    unlistenNodeState = await bridge.onRemoteNodeState((snap) => {
      if (disposed || snap.nodeId !== nodeId || snap.connectionGeneration !== connectionGeneration) return;
      if (snap.status === "disconnected") {
        const prefix = snap.disconnectCategory ? `${snap.disconnectCategory}: ` : "";
        const msg = `${prefix}${snap.errorMessage ?? "远程节点连接已断开"}`;
        for (const listener of disconnectListeners) {
          listener(msg);
        }
      }
    });
  };

  const detachIfUnused = () => {
    if (frameListeners.size === 0 && disconnectListeners.size === 0) {
      unlistenFrame?.();
      unlistenFrame = null;
      unlistenNodeState?.();
      unlistenNodeState = null;
      disposed = true;
    }
  };

  const ensureSubscribed = async () => {
    installation ??= install().catch((error: unknown) => {
      unlistenFrame?.();
      unlistenFrame = null;
      throw error;
    });
    await installation;
    if (disposed) {
      detachIfUnused();
      throw new Error("远程节点传输已释放");
    }
  };

  return {
    async send(frame) {
      await ensureSubscribed();
      await bridge.sendRemoteFrame(nodeId, frame, connectionGeneration);
    },
    onFrame(handler) {
      frameListeners.add(handler);
      return () => {
        frameListeners.delete(handler);
        detachIfUnused();
      };
    },
    onDisconnect(handler) {
      disconnectListeners.add(handler);
      return () => {
        disconnectListeners.delete(handler);
        detachIfUnused();
      };
    },
    preAuthorizedWelcome: async () => {
      await ensureSubscribed();
      return preAuthorizedWelcome;
    },
  };
}
