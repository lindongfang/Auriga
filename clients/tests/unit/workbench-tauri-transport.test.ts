import { describe, expect, it } from "vitest";
import {
  PROTOCOL_VERSION,
  type ClientFrame,
  type ServerFrame,
} from "@auriga/contract-client";
import {
  MAX_EPHEMERAL_BLOB_BYTES,
  assertEphemeralBlobWithinLimit,
  createDesktopBridgePort,
  type DesktopBootstrapState,
  type DesktopBridgePort,
} from "../../apps/desktop-workbench/src/workbench/platform-port.js";
import { createTauriFrameTransport } from "../../apps/desktop-workbench/src/workbench/tauri-transport.js";

function createTestBridge(options: {
  readonly connected: boolean;
  readonly callOrder: string[];
  readonly sentFrames: ClientFrame[];
}): {
  readonly bridge: DesktopBridgePort;
  emitFrame(frame: ServerFrame): void;
} {
  let frameHandler: ((frame: ServerFrame) => void) | null = null;

  const baseBridge = createDesktopBridgePort(() => "tauri-windows");
  const bridge: DesktopBridgePort = {
    ...baseBridge,
    isTauriRuntime: true,
    resolveBlobUrl: (_nodeId, blobId) => `http://auriga-blob.localhost/${blobId}`,
    async pickLocalDirectory() {
      return null;
    },
    async bootstrap(): Promise<DesktopBootstrapState> {
      options.callOrder.push("bootstrap");
      return {
        connected: options.connected,
        backing: "attached_owner_pipe",
        nodeId: "node-tauri-1",
        grantedScope: "local_owner",
        platform: "tauri-windows",
        protocolVersion: PROTOCOL_VERSION,
        productVersion: "0.1.0",
        acceptedFeatures: ["cursor_stream"],
      };
    },
    async queryCloseGuard() {
      return { activeRuns: 0, pendingApprovals: 0, shouldWarn: false };
    },
    async onCloseGuardActive() {
      return () => {};
    },
    async confirmCloseWindow() {},
    async reconnectHost(): Promise<DesktopBootstrapState> {
      return {
        connected: options.connected,
        backing: "attached_owner_pipe",
        nodeId: "node-tauri-1",
        grantedScope: "local_owner",
        platform: "tauri-windows",
        protocolVersion: PROTOCOL_VERSION,
        productVersion: "0.1.0",
        acceptedFeatures: ["cursor_stream"],
      };
    },
    async sendFrame(frame) {
      options.sentFrames.push(frame);
    },
    async onServerFrame(handler) {
      options.callOrder.push("onServerFrame");
      frameHandler = handler;
      return () => {
        frameHandler = null;
      };
    },
    async onHostDisconnected() {
      options.callOrder.push("onHostDisconnected");
      return () => {};
    },
    async stageEphemeralBlob(input) {
      assertEphemeralBlobWithinLimit(input.bytes.byteLength);
      return {
        blobId: input.blobId,
        ownerClientId: "local:owner",
        mediaType: input.mediaType,
        byteLen: input.bytes.byteLength,
        sha256Hex: "a".repeat(64),
        isEphemeral: true,
        expiresAtMs: null,
        rootSessionId: null,
      };
    },
    async loadBlobRange() {
      return { text: "", contentRange: null, status: 200 };
    },
  };

  return {
    bridge,
    emitFrame(frame) {
      frameHandler?.(frame);
    },
  };
}

describe("DESK-007 前端 TauriFrameTransport 预握手复用与原始字节附件前置上限", () => {
  it("严格先注册事件监听再调用 bootstrap()，connected=true 时复用 WelcomeFrame 且零重发 Hello", async () => {
    const callOrder: string[] = [];
    const sentFrames: ClientFrame[] = [];
    const { bridge, emitFrame } = createTestBridge({
      connected: true,
      callOrder,
      sentFrames,
    });

    const handle = createTauriFrameTransport(bridge);
    const welcome = await handle.transport.handshake({
      protocolVersion: PROTOCOL_VERSION,
      productVersion: "0.1.0",
      clientKind: "local_workbench",
      features: [],
    });

    expect(callOrder).toEqual(["onServerFrame", "onHostDisconnected", "bootstrap"]);
    expect(welcome.nodeId).toBe("node-tauri-1");
    expect(welcome.grantedScope).toBe("local_owner");
    expect(sentFrames.filter((f) => f.type === "hello")).toHaveLength(0);
    expect(handle.transport.connectionState).toBe("ready");

    // 确认可以正常通过 bridge 接收异步响应。
    const cmdPromise = handle.transport.sendCommand("req-t1", "host_status", {});
    expect(sentFrames).toHaveLength(1);
    emitFrame({
      type: "command_result",
      requestId: "req-t1",
      outcome: {
        status: "ok",
        response: {
          action: "host_status",
          data: {
            nodeId: "node-tauri-1",
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0",
            activeSessions: 1,
            remoteGatewayEnabled: false,
            keyProtection: "os_protected_user_store",
            trustTamperedCount: 0,
            effectiveLogLevel: "info",
            logLevelElevated: false,
          },
        },
      },
    });
    await expect(cmdPromise).resolves.toMatchObject({ activeSessions: 1 });
    handle.dispose();
  });

  it("bootstrap() 排空瞬间同步派发早期帧（WatchUpdate）到已注册 onServerFrame 监听", async () => {
    let serverFrameCb: ((frame: ServerFrame) => void) | null = null;
    const callOrder: string[] = [];

    const baseBridge = createDesktopBridgePort(() => "tauri-windows");
    const bridge: DesktopBridgePort = {
      ...baseBridge,
      isTauriRuntime: true,
      resolveBlobUrl: (_nodeId, blobId) => `http://auriga-blob.localhost/${blobId}`,
      async pickLocalDirectory() {
        return null;
      },
      async bootstrap(): Promise<DesktopBootstrapState> {
        callOrder.push("bootstrap");
        // 模拟 Rust 在 desktop_bootstrap_state 原子排空瞬间同步转发早期 WatchUpdate
        serverFrameCb?.({
          type: "watch_update",
          subscriptionId: "watch-early",
          revision: 1,
          state: {
            topic: "host_status",
            snapshot: {
              nodeId: "node-tauri-1",
              protocolVersion: PROTOCOL_VERSION,
              productVersion: "0.1.0",
              activeSessions: 0,
              remoteGatewayEnabled: false,
              keyProtection: "os_protected_user_store",
              trustTamperedCount: 0,
              effectiveLogLevel: "info",
              logLevelElevated: false,
            },
          },
        });
        return {
          connected: true,
          backing: "attached_owner_pipe",
          nodeId: "node-tauri-1",
          grantedScope: "local_owner",
          platform: "tauri-windows",
          protocolVersion: PROTOCOL_VERSION,
          productVersion: "0.1.0",
          acceptedFeatures: [],
        };
      },
      async queryCloseGuard() {
        return { activeRuns: 0, pendingApprovals: 0, shouldWarn: false };
      },
      async sendFrame() {},
      async onServerFrame(handler) {
        callOrder.push("onServerFrame");
        serverFrameCb = handler;
        return () => {
          serverFrameCb = null;
        };
      },
      async onHostDisconnected() {
        callOrder.push("onHostDisconnected");
        return () => {};
      },
      async stageEphemeralBlob(input) {
        return {
          blobId: input.blobId,
          ownerClientId: "local:owner",
          mediaType: input.mediaType,
          byteLen: input.bytes.byteLength,
          sha256Hex: "a".repeat(64),
          isEphemeral: true,
          expiresAtMs: null,
          rootSessionId: null,
        };
      },
      async loadBlobRange() {
        return { text: "", contentRange: null, status: 200 };
      },
    };

    const handle = createTauriFrameTransport(bridge);
    await handle.transport.handshake({
      protocolVersion: PROTOCOL_VERSION,
      productVersion: "0.1.0",
      clientKind: "local_workbench",
      features: [],
    });
    expect(callOrder).toEqual(["onServerFrame", "onHostDisconnected", "bootstrap"]);
    expect(handle.transport.connectionState).toBe("ready");
    handle.dispose();
  });

  it("connected=false 时立即拒绝进入 ready 并置 disconnected，同时拦截超 16 MiB 附件", async () => {
    const { bridge } = createTestBridge({
      connected: false,
      callOrder: [],
      sentFrames: [],
    });

    const handle = createTauriFrameTransport(bridge);
    await expect(
      handle.transport.handshake({
        protocolVersion: PROTOCOL_VERSION,
        productVersion: "0.1.0",
        clientKind: "local_workbench",
        features: [],
      }),
    ).rejects.toThrow();
    expect(handle.transport.connectionState).toBe("disconnected");

    expect(() => assertEphemeralBlobWithinLimit(MAX_EPHEMERAL_BLOB_BYTES)).not.toThrow();
    expect(() => assertEphemeralBlobWithinLimit(MAX_EPHEMERAL_BLOB_BYTES + 1)).toThrow();
  });
});
