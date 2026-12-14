/**
 * L2-3 桌面壳宿主平台端口与 Tauri IPC 桥接适配器。
 *
 * 全前端仅在此文件按需接入 `@tauri-apps/api`，其余组件一律消费 `HostPlatformPort` / `SessionTransportPort`。
 */

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  BLOB_URI_SCHEME,
  PROTOCOL_VERSION,
  type AccessScope,
  type ClientFrame,
  type HostPlatformPort,
  type PairingRequestStatusWire,
  type RemoteDisconnectCategory,
  type ServerFrame,
} from "@auriga/contract-client";
import type { BlobRangeChunk } from "../components/timeline/helpers.js";
import type { DesktopPlatformTag } from "../styles/theme.js";

/** 临时上行附件单文件硬上限（16 MiB，与 `auriga-transcript-store` 对齐）。 */
export const MAX_EPHEMERAL_BLOB_BYTES = 16 * 1024 * 1024;

export type RemoteNodeConnectionStatus = "disconnected" | "connecting" | "connected";

export interface LocalHostBootstrapSummary {
  readonly connected: boolean;
  readonly nodeId: string;
  readonly grantedScope: string;
  readonly protocolVersion: number;
  readonly productVersion: string;
  readonly acceptedFeatures: readonly string[];
  readonly backing?: string | undefined;
}

export interface RemoteNodeSnapshot {
  readonly nodeId: string;
  readonly label: string;
  readonly url: string;
  readonly spkiSha256: string;
  readonly spkiGroupedFingerprint: string;
  readonly status: RemoteNodeConnectionStatus;
  readonly disconnectCategory?: RemoteDisconnectCategory | null | undefined;
  readonly errorMessage?: string | null | undefined;
  readonly grantedScope: string | null;
  readonly acceptedFeatures: readonly string[];
  readonly addedAtMs: number;
  readonly autoReconnectAttempts: number;
  readonly connectionGeneration: number;
  readonly pingSentCount: number;
}

export interface PairingCodePreview {
  readonly nodeId: string;
  readonly url: string;
  readonly spkiSha256: string;
  readonly spkiGroupedFingerprint: string;
  readonly expiresAtMs: number;
}

export interface PairingSubmitView {
  readonly pairingSessionId: string;
  readonly nodeId: string;
  readonly requestId: string;
  readonly status: PairingRequestStatusWire;
  readonly expiresAtMs: number;
}

export interface PairingPollView {
  readonly pairingSessionId: string;
  readonly nodeId: string;
  readonly requestId: string;
  readonly status: PairingRequestStatusWire;
  readonly expiresAtMs: number;
  readonly node?: RemoteNodeSnapshot | null | undefined;
}

export interface TlsCertInspectResult {
  readonly mode: string;
  readonly spkiFingerprintHex: string;
  readonly spkiGroupedFingerprint: string;
}

export interface RemoteServerFrameEvent {
  readonly connectionGeneration: number;
  readonly nodeId: string;
  readonly frame: ServerFrame;
}

export interface DesktopBootstrapState {
  readonly connected: boolean;
  readonly backing:
    | "attached_owner_pipe"
    | "in_process_host"
    | "standalone_preview";
  readonly nodeId: string;
  readonly grantedScope: AccessScope | string;
  readonly platform: DesktopPlatformTag;
  /** 桌面壳二进制自身的编译期产品语义版本号（本机宿主断连或版本不同时仍恒定准确）。 */
  readonly desktopProductVersion: string;
  /** 桌面壳二进制自身的编译期共享通信协议主版本号（本机宿主断连时仍恒定准确）。 */
  readonly desktopProtocolVersion: number;
  readonly protocolVersion: number;
  readonly productVersion: string;
  readonly acceptedFeatures: readonly string[];
  readonly localHost?: LocalHostBootstrapSummary | undefined;
  readonly desktopDeviceId?: string | null | undefined;
  readonly desktopDevicePublicKeyB64?: string | null | undefined;
  readonly desktopKeyProtectionLevel?: string | null | undefined;
  readonly desktopKeyError?: string | null | undefined;
  readonly remoteNodes?: readonly RemoteNodeSnapshot[] | undefined;
}

/** 桌面壳自身版本与已连接本机宿主版本的分离视图（断连时本机宿主版本为空，桌面壳版本恒定保留）。 */
export interface DesktopVersionMeta {
  readonly desktopProductVersion: string;
  readonly desktopProtocolVersion: number;
  readonly localHostProductVersion: string | null;
  readonly localHostProtocolVersion: number | null;
}

/** 从 `DesktopBootstrapState` 中分离提取桌面壳编译期版本与已连接本机宿主版本。 */
export function extractBootstrapVersionMeta(
  boot: DesktopBootstrapState,
): DesktopVersionMeta {
  const connectedLocalHost = boot.connected ? boot.localHost : undefined;
  return {
    desktopProductVersion: boot.desktopProductVersion,
    desktopProtocolVersion: boot.desktopProtocolVersion,
    localHostProductVersion: boot.connected
      ? (connectedLocalHost?.productVersion ?? boot.productVersion)
      : null,
    localHostProtocolVersion: boot.connected
      ? (connectedLocalHost?.protocolVersion ?? boot.protocolVersion)
      : null,
  };
}

export interface CloseGuardSummary {
  readonly activeRuns: number;
  readonly pendingApprovals: number;
  readonly shouldWarn: boolean;
}

export interface StagedBlobSummary {
  readonly blobId: string;
  readonly ownerClientId: string;
  readonly mediaType: string;
  readonly byteLen: number;
  readonly sha256Hex: string;
  readonly isEphemeral: boolean;
  readonly expiresAtMs: number | null;
  readonly rootSessionId: string | null;
}

export interface StageEphemeralBlobInput {
  readonly blobId: string;
  readonly mediaType: string;
  readonly bytes: Uint8Array;
  readonly ttlSeconds?: number | undefined;
  readonly nodeId?: string | undefined;
}

export interface NonTauriBridgeTestControl {
  readonly onBootstrap?: (() => Promise<DesktopBootstrapState> | DesktopBootstrapState) | undefined;
  readonly subscribeCloseGuard?:
    | ((handler: (summary: CloseGuardSummary) => void) => () => void)
    | undefined;
  readonly subscribeHostDisconnected?:
    | ((handler: (reason: string) => void) => () => void)
    | undefined;
  readonly onConfirmCloseWindow?: (() => void | Promise<void>) | undefined;
  readonly onReconnectHost?: (() => Promise<DesktopBootstrapState>) | undefined;
  readonly onSendRemoteFrame?: ((nodeId: string, frame: ClientFrame) => Promise<void>) | undefined;
  readonly subscribeRemoteServerFrame?:
    | ((handler: (event: RemoteServerFrameEvent) => void) => () => void)
    | undefined;
  readonly subscribeRemoteNodeState?:
    | ((handler: (snapshot: RemoteNodeSnapshot) => void) => () => void)
    | undefined;
  readonly onListRemoteNodes?: (() => Promise<readonly RemoteNodeSnapshot[]>) | undefined;
  readonly onPreviewPairingCode?: ((rawCode: string) => Promise<PairingCodePreview>) | undefined;
  readonly onSubmitPairing?:
    | ((rawCode: string, label: string | null) => Promise<PairingSubmitView>)
    | undefined;
  readonly onPollPairing?: ((pairingSessionId: string) => Promise<PairingPollView>) | undefined;
  readonly onConnectRemoteNode?: ((nodeId: string) => Promise<RemoteNodeSnapshot>) | undefined;
  readonly onDisconnectRemoteNode?: ((nodeId: string) => Promise<void>) | undefined;
  readonly onRemoveRemoteNode?: ((nodeId: string) => Promise<void>) | undefined;
  readonly onProbeRemoteConnections?: (() => Promise<void>) | undefined;
  readonly onInspectTlsCert?:
    | ((certPemPath: string, keyPemPath: string) => Promise<TlsCertInspectResult>)
    | undefined;
  readonly onLoadBlobRange?:
    | ((
        nodeId: string,
        blobId: string,
        start: number,
        endInclusive: number,
      ) => Promise<BlobRangeChunk | null>)
    | undefined;
  readonly onIsWindowMaximized?: (() => boolean | Promise<boolean>) | undefined;
  readonly onMinimizeWindow?: (() => void | Promise<void>) | undefined;
  readonly onToggleMaximizeWindow?: (() => void | Promise<void>) | undefined;
  readonly onRequestCloseWindow?: (() => void | Promise<void>) | undefined;
  readonly subscribeWindowResized?: ((handler: () => void) => () => void) | undefined;
}

export interface DesktopBridgePort extends HostPlatformPort {
  readonly isTauriRuntime: boolean;
  bootstrap(): Promise<DesktopBootstrapState>;
  queryCloseGuard(): Promise<CloseGuardSummary>;
  onCloseGuardActive(handler: (summary: CloseGuardSummary) => void): Promise<() => void>;
  confirmCloseWindow(): Promise<void>;
  isWindowMaximized(): Promise<boolean>;
  minimizeWindow(): Promise<void>;
  toggleMaximizeWindow(): Promise<void>;
  requestCloseWindow(): Promise<void>;
  onWindowResized(handler: () => void): Promise<() => void>;
  reconnectHost(): Promise<DesktopBootstrapState>;
  sendFrame(frame: ClientFrame): Promise<void>;
  onServerFrame(handler: (frame: ServerFrame) => void): Promise<() => void>;
  onHostDisconnected(handler: (reason: string) => void): Promise<() => void>;
  sendRemoteFrame(nodeId: string, frame: ClientFrame, connectionGeneration: number): Promise<void>;
  onRemoteServerFrame(handler: (event: RemoteServerFrameEvent) => void): Promise<() => void>;
  onRemoteNodeState(handler: (snapshot: RemoteNodeSnapshot) => void): Promise<() => void>;
  listRemoteNodes(): Promise<readonly RemoteNodeSnapshot[]>;
  previewPairingCode(rawCode: string): Promise<PairingCodePreview>;
  submitPairing(rawCode: string, label?: string | null): Promise<PairingSubmitView>;
  pollPairing(pairingSessionId: string): Promise<PairingPollView>;
  connectRemoteNode(nodeId: string): Promise<RemoteNodeSnapshot>;
  disconnectRemoteNode(nodeId: string): Promise<void>;
  removeRemoteNode(nodeId: string): Promise<void>;
  probeRemoteConnections(): Promise<void>;
  inspectTlsCert(certPemPath: string, keyPemPath: string): Promise<TlsCertInspectResult>;
  stageEphemeralBlob(input: StageEphemeralBlobInput): Promise<StagedBlobSummary>;
  loadBlobRange(
    nodeId: string,
    blobId: string,
    start: number,
    endInclusive: number,
  ): Promise<BlobRangeChunk>;
}

/** 暴露当前是否处于 Tauri 原生桌面运行时（仅 `platform-port.ts` 直接调用 `@tauri-apps/api`）。 */
export function isDesktopTauriRuntime(): boolean {
  return isTauri();
}

/** 按目标平台生成与 `auriga-blob` 协议一致的只读资源 URL（多节点带 `/nodes/<nodeId>/<blobId>` 前缀）。 */
export function buildPlatformBlobUrl(
  platform: DesktopPlatformTag,
  blobId: string,
  nodeId?: string,
): string {
  const cleanId = encodeURIComponent(blobId);
  const path = nodeId
    ? `nodes/${encodeURIComponent(nodeId)}/${cleanId}`
    : cleanId;
  if (platform === "tauri-windows") {
    return `http://${BLOB_URI_SCHEME}.localhost/${path}`;
  }
  return `${BLOB_URI_SCHEME}://localhost/${path}`;
}

export function detectBrowserDefaultPlatform(): DesktopPlatformTag {
  if (typeof navigator === "undefined") {
    return "tauri-windows";
  }
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("mac")) {
    return "tauri-macos";
  }
  if (ua.includes("linux")) {
    return "tauri-linux";
  }
  return "tauri-windows";
}

/** 校验临时附件字节大小不超过 `16 MiB` 硬上限。 */
export function assertEphemeralBlobWithinLimit(byteLength: number): void {
  if (!Number.isFinite(byteLength) || byteLength < 0 || byteLength > MAX_EPHEMERAL_BLOB_BYTES) {
    throw new Error(
      `临时附件大小 ${byteLength} 字节超出上限 ${MAX_EPHEMERAL_BLOB_BYTES} 字节（16 MiB）`,
    );
  }
}

export function createDesktopBridgePort(
  getPlatform: () => DesktopPlatformTag,
  testControl?: NonTauriBridgeTestControl,
): DesktopBridgePort {
  const tauriRuntime = isTauri();

  return {
    isTauriRuntime: tauriRuntime,
    resolveBlobUrl(nodeId: string, blobId: string): string {
      return buildPlatformBlobUrl(getPlatform(), blobId, nodeId || undefined);
    },
    async pickLocalDirectory(): Promise<string | null> {
      if (!tauriRuntime) {
        return null;
      }
      return invoke<string | null>("desktop_pick_directory");
    },
    async bootstrap(): Promise<DesktopBootstrapState> {
      if (!tauriRuntime) {
        if (testControl?.onBootstrap) {
          return testControl.onBootstrap();
        }
        return {
          connected: true,
          backing: "standalone_preview",
          nodeId: "auriga-preview",
          grantedScope: "local_owner",
          platform: getPlatform(),
          desktopProductVersion: "0.1.0-preview",
          desktopProtocolVersion: PROTOCOL_VERSION,
          protocolVersion: PROTOCOL_VERSION,
          productVersion: "0.1.0-preview",
          acceptedFeatures: [],
        };
      }
      return invoke<DesktopBootstrapState>("desktop_bootstrap_state");
    },
    async queryCloseGuard(): Promise<CloseGuardSummary> {
      if (!tauriRuntime) {
        return {
          activeRuns: 0,
          pendingApprovals: 0,
          shouldWarn: false,
        };
      }
      return invoke<CloseGuardSummary>("desktop_query_close_guard");
    },
    async onCloseGuardActive(handler: (summary: CloseGuardSummary) => void): Promise<() => void> {
      if (!tauriRuntime) {
        return testControl?.subscribeCloseGuard?.(handler) ?? (() => {});
      }
      return listen<CloseGuardSummary>("auriga://close-guard-active", (event) => {
        handler(event.payload);
      });
    },
    async confirmCloseWindow(): Promise<void> {
      if (!tauriRuntime) {
        await testControl?.onConfirmCloseWindow?.();
        return;
      }
      await invoke<void>("desktop_confirm_close_window");
    },
    async isWindowMaximized(): Promise<boolean> {
      if (!tauriRuntime) {
        return Boolean(await testControl?.onIsWindowMaximized?.());
      }
      return getCurrentWindow().isMaximized();
    },
    async minimizeWindow(): Promise<void> {
      if (!tauriRuntime) {
        await testControl?.onMinimizeWindow?.();
        return;
      }
      await getCurrentWindow().minimize();
    },
    async toggleMaximizeWindow(): Promise<void> {
      if (!tauriRuntime) {
        await testControl?.onToggleMaximizeWindow?.();
        return;
      }
      await getCurrentWindow().toggleMaximize();
    },
    async requestCloseWindow(): Promise<void> {
      if (!tauriRuntime) {
        await testControl?.onRequestCloseWindow?.();
        return;
      }
      // 严禁调用 destroy()，确保经由原生 CloseRequested 走完 CloseGuard 关窗守卫
      await getCurrentWindow().close();
    },
    async onWindowResized(handler: () => void): Promise<() => void> {
      if (!tauriRuntime) {
        return testControl?.subscribeWindowResized?.(handler) ?? (() => {});
      }
      return getCurrentWindow().onResized(() => {
        handler();
      });
    },
    async reconnectHost(): Promise<DesktopBootstrapState> {
      if (!tauriRuntime) {
        if (testControl?.onReconnectHost) {
          return testControl.onReconnectHost();
        }
        return {
          connected: true,
          backing: "standalone_preview",
          nodeId: "auriga-preview",
          grantedScope: "local_owner",
          platform: getPlatform(),
          desktopProductVersion: "0.1.0-preview",
          desktopProtocolVersion: PROTOCOL_VERSION,
          protocolVersion: PROTOCOL_VERSION,
          productVersion: "0.1.0-preview",
          acceptedFeatures: [],
        };
      }
      return invoke<DesktopBootstrapState>("desktop_reconnect_host");
    },
    async sendFrame(frame: ClientFrame): Promise<void> {
      if (!tauriRuntime) {
        throw new Error("非 Tauri 运行时不允许调用 desktop_send_frame");
      }
      await invoke<void>("desktop_send_frame", { frame });
    },
    async onServerFrame(handler: (frame: ServerFrame) => void): Promise<() => void> {
      if (!tauriRuntime) {
        return () => {};
      }
      return listen<ServerFrame>("auriga://server-frame", (event) => {
        handler(event.payload);
      });
    },
    async onHostDisconnected(handler: (reason: string) => void): Promise<() => void> {
      if (!tauriRuntime) {
        return testControl?.subscribeHostDisconnected?.(handler) ?? (() => {});
      }
      return listen<{ readonly reason?: string }>("auriga://host-disconnected", (event) => {
        handler(event.payload?.reason ?? "后台守护进程已断开");
      });
    },
    async sendRemoteFrame(nodeId: string, frame: ClientFrame, connectionGeneration: number): Promise<void> {
      if (!tauriRuntime) {
        if (testControl?.onSendRemoteFrame) {
          await testControl.onSendRemoteFrame(nodeId, frame);
          return;
        }
        throw new Error("非 Tauri 运行时不允许调用 desktop_remote_send_frame");
      }
      await invoke<void>("desktop_remote_send_frame", { nodeId, frame, connectionGeneration });
    },
    async onRemoteServerFrame(
      handler: (event: RemoteServerFrameEvent) => void,
    ): Promise<() => void> {
      if (!tauriRuntime) {
        return testControl?.subscribeRemoteServerFrame?.(handler) ?? (() => {});
      }
      return listen<RemoteServerFrameEvent>("auriga://remote-server-frame", (event) => {
        handler(event.payload);
      });
    },
    async onRemoteNodeState(handler: (snapshot: RemoteNodeSnapshot) => void): Promise<() => void> {
      if (!tauriRuntime) {
        return testControl?.subscribeRemoteNodeState?.(handler) ?? (() => {});
      }
      return listen<RemoteNodeSnapshot>("auriga://remote-node-state", (event) => {
        handler(event.payload);
      });
    },
    async listRemoteNodes(): Promise<readonly RemoteNodeSnapshot[]> {
      if (!tauriRuntime) {
        return testControl?.onListRemoteNodes ? testControl.onListRemoteNodes() : [];
      }
      return invoke<RemoteNodeSnapshot[]>("desktop_remote_nodes_list");
    },
    async previewPairingCode(rawCode: string): Promise<PairingCodePreview> {
      if (!tauriRuntime) {
        if (testControl?.onPreviewPairingCode) {
          return testControl.onPreviewPairingCode(rawCode);
        }
        throw new Error("非 Tauri 运行时未注入 previewPairingCode 测试桩");
      }
      return invoke<PairingCodePreview>("desktop_preview_pairing_code", { rawCode });
    },
    async submitPairing(rawCode: string, label: string | null = null): Promise<PairingSubmitView> {
      if (!tauriRuntime) {
        if (testControl?.onSubmitPairing) {
          return testControl.onSubmitPairing(rawCode, label);
        }
        throw new Error("非 Tauri 运行时未注入 submitPairing 测试桩");
      }
      return invoke<PairingSubmitView>("desktop_submit_pairing", { rawCode, label });
    },
    async pollPairing(pairingSessionId: string): Promise<PairingPollView> {
      if (!tauriRuntime) {
        if (testControl?.onPollPairing) {
          return testControl.onPollPairing(pairingSessionId);
        }
        throw new Error("非 Tauri 运行时未注入 pollPairing 测试桩");
      }
      return invoke<PairingPollView>("desktop_poll_pairing", { pairingSessionId });
    },
    async connectRemoteNode(nodeId: string): Promise<RemoteNodeSnapshot> {
      if (!tauriRuntime) {
        if (testControl?.onConnectRemoteNode) {
          return testControl.onConnectRemoteNode(nodeId);
        }
        throw new Error("非 Tauri 运行时未注入 connectRemoteNode 测试桩");
      }
      return invoke<RemoteNodeSnapshot>("desktop_connect_remote_node", { nodeId });
    },
    async disconnectRemoteNode(nodeId: string): Promise<void> {
      if (!tauriRuntime) {
        if (testControl?.onDisconnectRemoteNode) {
          await testControl.onDisconnectRemoteNode(nodeId);
          return;
        }
        return;
      }
      await invoke<void>("desktop_disconnect_remote_node", { nodeId });
    },
    async removeRemoteNode(nodeId: string): Promise<void> {
      if (!tauriRuntime) {
        if (testControl?.onRemoveRemoteNode) {
          await testControl.onRemoveRemoteNode(nodeId);
          return;
        }
        return;
      }
      await invoke<void>("desktop_remove_remote_node", { nodeId });
    },
    async probeRemoteConnections(): Promise<void> {
      if (!tauriRuntime) {
        await testControl?.onProbeRemoteConnections?.();
        return;
      }
      await invoke<void>("desktop_probe_remote_connections");
    },
    async inspectTlsCert(certPemPath: string, keyPemPath: string): Promise<TlsCertInspectResult> {
      if (!tauriRuntime) {
        if (testControl?.onInspectTlsCert) {
          return testControl.onInspectTlsCert(certPemPath, keyPemPath);
        }
        throw new Error("非 Tauri 运行时未注入 inspectTlsCert 测试桩");
      }
      return invoke<TlsCertInspectResult>("desktop_inspect_tls_cert", {
        certPemPath,
        keyPemPath,
      });
    },
    async stageEphemeralBlob(input: StageEphemeralBlobInput): Promise<StagedBlobSummary> {
      assertEphemeralBlobWithinLimit(input.bytes.byteLength);
      if (!tauriRuntime) {
        return {
          blobId: input.blobId,
          ownerClientId: input.nodeId ? `remote:${input.nodeId}` : "local:owner",
          mediaType: input.mediaType,
          byteLen: input.bytes.byteLength,
          sha256Hex: "0".repeat(64),
          isEphemeral: true,
          expiresAtMs: null,
          rootSessionId: null,
        };
      }
      const headers: Record<string, string> = {
        "x-auriga-blob-id": input.blobId,
        "x-auriga-media-type": input.mediaType,
        "x-auriga-ttl-seconds": String(input.ttlSeconds ?? 600),
      };
      if (input.nodeId) {
        headers["x-auriga-node-id"] = input.nodeId;
      }
      return invoke<StagedBlobSummary>("desktop_stage_ephemeral_blob", input.bytes, {
        headers,
      });
    },
    async loadBlobRange(
      nodeId: string,
      blobId: string,
      start: number,
      endInclusive: number,
    ): Promise<BlobRangeChunk> {
      if (!tauriRuntime && testControl?.onLoadBlobRange) {
        const localChunk = await testControl.onLoadBlobRange(
          nodeId,
          blobId,
          start,
          endInclusive,
        );
        if (localChunk !== null) {
          return localChunk;
        }
      }
      const cleanId = encodeURIComponent(blobId);
      const targetUrl = tauriRuntime
        ? buildPlatformBlobUrl(getPlatform(), blobId, nodeId || undefined)
        : `/__mock_blobs/${cleanId}${nodeId ? `?nodeId=${encodeURIComponent(nodeId)}` : ""}`;
      const response = await fetch(targetUrl, {
        method: "GET",
        headers: {
          Range: `bytes=${start}-${endInclusive}`,
        },
      });
      if (!response.ok && response.status !== 206) {
        throw new Error(`读取大载荷分片失败 (HTTP ${response.status}) [${nodeId}]`);
      }
      const text = await response.text();
      return {
        text,
        contentRange: response.headers.get("Content-Range"),
        status: response.status,
      };
    },
  };
}
