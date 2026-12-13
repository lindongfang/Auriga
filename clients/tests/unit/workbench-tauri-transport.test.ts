import { describe, expect, it } from "vitest";
import {
  FrameSessionTransport,
  PROTOCOL_VERSION,
  type ClientFrame,
  type ServerFrame,
} from "@auriga/contract-client";
import {
  MAX_EPHEMERAL_BLOB_BYTES,
  assertEphemeralBlobWithinLimit,
  createDesktopBridgePort,
  extractBootstrapVersionMeta,
  type DesktopBootstrapState,
  type DesktopBridgePort,
  type RemoteServerFrameEvent,
  type RemoteNodeSnapshot,
  type LocalHostBootstrapSummary,
} from "../../apps/desktop-workbench/src/workbench/platform-port.js";
import {
  bootstrapStateToWelcome,
  createTauriFrameTransport,
  createTauriRemoteNodeChannel,
} from "../../apps/desktop-workbench/src/workbench/tauri-transport.js";
import { createWorkbenchStore } from "../../apps/desktop-workbench/src/workbench/workbench-store.js";

function createTestBridge(options: {
  readonly connected: boolean;
  readonly callOrder: string[];
  readonly sentFrames: ClientFrame[];
  readonly desktopProductVersion?: string | undefined;
  readonly desktopProtocolVersion?: number | undefined;
  readonly localHostProductVersion?: string | undefined;
  readonly localHostProtocolVersion?: number | undefined;
  readonly includeLocalHost?: boolean | undefined;
}): {
  readonly bridge: DesktopBridgePort;
  emitFrame(frame: ServerFrame): void;
} {
  let frameHandler: ((frame: ServerFrame) => void) | null = null;
  const desktopProductVersion = options.desktopProductVersion ?? "0.1.0";
  const desktopProtocolVersion = options.desktopProtocolVersion ?? PROTOCOL_VERSION;
  const hostProductVersion = options.localHostProductVersion ?? "0.1.0";
  const hostProtocolVersion = options.localHostProtocolVersion ?? PROTOCOL_VERSION;
  const includeLocalHost = options.includeLocalHost ?? options.connected;

  const makeBootSnapshot = (): DesktopBootstrapState => {
    const localHost: LocalHostBootstrapSummary | undefined = includeLocalHost
      ? {
          connected: true,
          nodeId: "node-tauri-1",
          grantedScope: "local_owner",
          protocolVersion: hostProtocolVersion,
          productVersion: hostProductVersion,
          acceptedFeatures: ["cursor_stream"],
        }
      : undefined;
    return {
      connected: options.connected,
      backing: "attached_owner_pipe",
      nodeId: "node-tauri-1",
      grantedScope: "local_owner",
      platform: "tauri-windows",
      desktopProductVersion,
      desktopProtocolVersion,
      protocolVersion: hostProtocolVersion,
      productVersion: hostProductVersion,
      acceptedFeatures: ["cursor_stream"],
      localHost,
    };
  };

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
      return makeBootSnapshot();
    },
    async queryCloseGuard() {
      return { activeRuns: 0, pendingApprovals: 0, shouldWarn: false };
    },
    async onCloseGuardActive() {
      return () => {};
    },
    async confirmCloseWindow() {},
    async reconnectHost(): Promise<DesktopBootstrapState> {
      return makeBootSnapshot();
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
          desktopProductVersion: "0.1.0",
          desktopProtocolVersion: PROTOCOL_VERSION,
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

  it("分离暴露桌面壳编译期版本与本机宿主版本，并在宿主断连/重连时准确保留桌面壳版本", async () => {
    const { bridge } = createTestBridge({
      connected: true,
      callOrder: [],
      sentFrames: [],
      desktopProductVersion: "0.2.0",
      desktopProtocolVersion: PROTOCOL_VERSION,
      localHostProductVersion: "0.1.5",
      localHostProtocolVersion: PROTOCOL_VERSION,
    });

    const boot = await bridge.bootstrap();
    const meta = extractBootstrapVersionMeta(boot);
    expect(meta).toEqual({
      desktopProductVersion: "0.2.0",
      desktopProtocolVersion: PROTOCOL_VERSION,
      localHostProductVersion: "0.1.5",
      localHostProtocolVersion: PROTOCOL_VERSION,
    });

    const welcome = bootstrapStateToWelcome(boot);
    expect(welcome.productVersion).toBe("0.1.5");
    expect(welcome.protocolVersion).toBe(PROTOCOL_VERSION);

    const store = createWorkbenchStore();
    store.setStartupMeta(meta);
    store.setConnected("node-tauri-1", "local_owner");
    expect(store.state.desktopProductVersion).toBe("0.2.0");
    expect(store.state.desktopProtocolVersion).toBe(PROTOCOL_VERSION);
    expect(store.state.localHostProductVersion).toBe("0.1.5");
    expect(store.state.localHostProtocolVersion).toBe(PROTOCOL_VERSION);

    // 远程节点断连不得误清本机宿主版本。
    store.upsertRemoteNodeSnapshot({
      nodeId: "remote-1",
      label: "Remote 1",
      url: "https://10.0.0.2:8443",
      spkiSha256: "a".repeat(64),
      spkiGroupedFingerprint: "AAAA",
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      acceptedFeatures: ["cursor_stream"],
      addedAtMs: 1_700_000_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    store.setDisconnected("timeout", "remote-1");
    expect(store.state.localHostProductVersion).toBe("0.1.5");

    // 本机宿主断连或重连复位时清空宿主版本，但保留桌面壳自身编译期版本。
    store.setDisconnected("eof", "node-tauri-1");
    expect(store.state.localHostProductVersion).toBeNull();
    expect(store.state.localHostProtocolVersion).toBeNull();
    expect(store.state.desktopProductVersion).toBe("0.2.0");
    expect(store.state.desktopProtocolVersion).toBe(PROTOCOL_VERSION);

    // 收到新本机 HostStatusSnapshot 时刷新本机宿主版本，桌面壳版本保持独立。
    store.setHostStatus(
      {
        nodeId: "node-tauri-1",
        protocolVersion: PROTOCOL_VERSION,
        productVersion: "0.1.8",
        activeSessions: 0,
        remoteGatewayEnabled: false,
        keyProtection: "os_protected_user_store",
        trustTamperedCount: 0,
      },
      "node-tauri-1",
    );
    expect(store.state.localHostProductVersion).toBe("0.1.8");
    expect(store.state.desktopProductVersion).toBe("0.2.0");

    store.resetForReconnect();
    expect(store.state.localHostProductVersion).toBeNull();
    expect(store.state.localHostProtocolVersion).toBeNull();
    expect(store.state.desktopProductVersion).toBe("0.2.0");
    expect(store.state.desktopProtocolVersion).toBe(PROTOCOL_VERSION);

    // 断连态 bootstrap 快照（connected=false 且无 localHost）仍准确返回桌面壳自身版本。
    const { bridge: disconnectedBridge } = createTestBridge({
      connected: false,
      callOrder: [],
      sentFrames: [],
      desktopProductVersion: "0.2.0",
      desktopProtocolVersion: PROTOCOL_VERSION,
      includeLocalHost: false,
    });
    const discBoot = await disconnectedBridge.bootstrap();
    expect(discBoot.localHost).toBeUndefined();
    expect(extractBootstrapVersionMeta(discBoot)).toEqual({
      desktopProductVersion: "0.2.0",
      desktopProtocolVersion: PROTOCOL_VERSION,
      localHostProductVersion: null,
      localHostProtocolVersion: null,
    });
  });
});

it("DCN-008/009 监听安装后才允许请求，隔离同号回包与旧代断线", async () => {
  const localFrames: ClientFrame[] = [];
  const { bridge, emitFrame } = createTestBridge({ connected: true, callOrder: [], sentFrames: localFrames });
  const local = createTauriFrameTransport(bridge);
  const hello = { protocolVersion: PROTOCOL_VERSION, productVersion: "0.1.0", clientKind: "local_workbench" as const, features: [] };
  await local.transport.handshake(hello);
  let release!: () => void;
  const installed = new Promise<void>((resolve) => { release = resolve; });
  const sent: ClientFrame[] = [];
  let receive!: (event: RemoteServerFrameEvent) => void;
  let state!: (snap: RemoteNodeSnapshot) => void;
  let removed = 0;
  const remoteBridge: DesktopBridgePort = {
    ...bridge,
    async onRemoteServerFrame(handler) {
      await installed;
      receive = handler;
      return () => { removed++; };
    },
    async onRemoteNodeState(handler) {
      state = handler;
      return () => { removed++; };
    },
    async sendRemoteFrame(_id, frame) { sent.push(frame); },
  };
  const snap: RemoteNodeSnapshot = {
    nodeId: "b",
    connectionGeneration: 2,
    label: "B",
    url: "",
    spkiSha256: "",
    spkiGroupedFingerprint: "",
    status: "disconnected",
    grantedScope: "remote_client",
    acceptedFeatures: [],
    addedAtMs: 0,
    autoReconnectAttempts: 0,
    pingSentCount: 0,
  };
  const connect = (connectionGeneration: number) => new FrameSessionTransport(
    createTauriRemoteNodeChannel(remoteBridge, { ...snap, connectionGeneration }, {
      nodeId: "b",
      protocolVersion: PROTOCOL_VERSION,
      productVersion: "0.1.0",
      grantedScope: "remote_client",
      acceptedFeatures: []
    }),
  );
  const old = connect(1);
  const remoteHello = { ...hello, clientKind: "remote_session_client" as const };
  const ready = old.handshake(remoteHello);
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(old.connectionState).not.toBe("ready");
  release();
  await ready;
  const lost = old.sendCommand("pending", "session_list", { includeArchived: false });
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(sent).toHaveLength(1);
  state({ ...snap, connectionGeneration: 1 });
  await expect(lost).rejects.toThrow("执行结果未知");
  old.dispose();
  expect(removed).toBe(2);
  const current = connect(2);
  await current.handshake(remoteHello);
  const a = local.transport.sendCommand("same", "session_list", { includeArchived: false });
  const b = current.sendCommand("same", "session_list", { includeArchived: false });
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(localFrames).toHaveLength(1);
  expect(sent).toHaveLength(2);
  const ok: ServerFrame = {
    type: "command_result",
    requestId: "same",
    outcome: { status: "ok", response: { action: "session_list", data: { sessions: [] } } },
  };
  const late: ServerFrame = { type: "goodbye", reason: "protocol_incompatible" };
  state({ ...snap, connectionGeneration: 1 });
  receive({ nodeId: "b", connectionGeneration: 1, frame: late });
  receive({ nodeId: "a", connectionGeneration: 2, frame: late });
  expect(current.connectionState).toBe("ready");
  receive({ nodeId: "b", connectionGeneration: 2, frame: ok });
  await expect(b).resolves.toEqual({ sessions: [] });
  emitFrame(ok);
  await expect(a).resolves.toEqual({ sessions: [] });
  state(snap);
  expect(current.connectionState).toBe("disconnected");
  expect(local.transport.connectionState).toBe("ready");
  current.dispose();
  local.dispose();
});
