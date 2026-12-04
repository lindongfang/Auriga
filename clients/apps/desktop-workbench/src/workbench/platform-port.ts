/**
 * L2-3 桌面壳宿主平台端口与 Tauri IPC 桥接适配器。
 *
 * 全前端仅在此文件按需接入 `@tauri-apps/api`，其余组件一律消费 `HostPlatformPort` / `SessionTransportPort`。
 */

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  BLOB_URI_SCHEME,
  PROTOCOL_VERSION,
  type AccessScope,
  type ClientFrame,
  type HostPlatformPort,
  type ServerFrame,
} from "@auriga/contract-client";
import type { BlobRangeChunk } from "../components/timeline/helpers.js";
import type { DesktopPlatformTag } from "../styles/theme.js";

/** 临时上行附件单文件硬上限（16 MiB，与 `auriga-transcript` 对齐）。 */
export const MAX_EPHEMERAL_BLOB_BYTES = 16 * 1024 * 1024;

export interface DesktopBootstrapState {
  readonly connected: boolean;
  readonly backing: "attached_owner_pipe" | "in_process_host" | "standalone_preview";
  readonly nodeId: string;
  readonly grantedScope: AccessScope | string;
  readonly platform: DesktopPlatformTag;
  readonly protocolVersion: number;
  readonly productVersion: string;
  readonly acceptedFeatures: readonly string[];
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
}

export interface NonTauriBridgeTestControl {
  readonly subscribeCloseGuard?:
    | ((handler: (summary: CloseGuardSummary) => void) => () => void)
    | undefined;
  readonly subscribeHostDisconnected?:
    | ((handler: (reason: string) => void) => () => void)
    | undefined;
  readonly onConfirmCloseWindow?: (() => void | Promise<void>) | undefined;
  readonly onReconnectHost?: (() => Promise<DesktopBootstrapState>) | undefined;
}

export interface DesktopBridgePort extends HostPlatformPort {
  readonly isTauriRuntime: boolean;
  bootstrap(): Promise<DesktopBootstrapState>;
  queryCloseGuard(): Promise<CloseGuardSummary>;
  onCloseGuardActive(handler: (summary: CloseGuardSummary) => void): Promise<() => void>;
  confirmCloseWindow(): Promise<void>;
  reconnectHost(): Promise<DesktopBootstrapState>;
  sendFrame(frame: ClientFrame): Promise<void>;
  onServerFrame(handler: (frame: ServerFrame) => void): Promise<() => void>;
  onHostDisconnected(handler: (reason: string) => void): Promise<() => void>;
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

/** 按目标平台生成与 `auriga-blob` 协议一致的只读资源 URL。 */
export function buildPlatformBlobUrl(platform: DesktopPlatformTag, blobId: string): string {
  const cleanId = encodeURIComponent(blobId);
  if (platform === "tauri-windows") {
    return `http://${BLOB_URI_SCHEME}.localhost/${cleanId}`;
  }
  return `${BLOB_URI_SCHEME}://localhost/${cleanId}`;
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
    resolveBlobUrl(_nodeId: string, blobId: string): string {
      return buildPlatformBlobUrl(getPlatform(), blobId);
    },
    async pickLocalDirectory(): Promise<string | null> {
      if (!tauriRuntime) {
        return null;
      }
      return invoke<string | null>("desktop_pick_directory");
    },
    async bootstrap(): Promise<DesktopBootstrapState> {
      if (!tauriRuntime) {
        return {
          connected: true,
          backing: "standalone_preview",
          nodeId: "auriga-preview",
          grantedScope: "local_owner",
          platform: getPlatform(),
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
    async stageEphemeralBlob(input: StageEphemeralBlobInput): Promise<StagedBlobSummary> {
      assertEphemeralBlobWithinLimit(input.bytes.byteLength);
      if (!tauriRuntime) {
        return {
          blobId: input.blobId,
          ownerClientId: "local:owner",
          mediaType: input.mediaType,
          byteLen: input.bytes.byteLength,
          sha256Hex: "0".repeat(64),
          isEphemeral: true,
          expiresAtMs: null,
          rootSessionId: null,
        };
      }
      return invoke<StagedBlobSummary>("desktop_stage_ephemeral_blob", input.bytes, {
        headers: {
          "x-auriga-blob-id": input.blobId,
          "x-auriga-media-type": input.mediaType,
          "x-auriga-ttl-seconds": String(input.ttlSeconds ?? 600),
        },
      });
    },
    async loadBlobRange(
      nodeId: string,
      blobId: string,
      start: number,
      endInclusive: number,
    ): Promise<BlobRangeChunk> {
      const targetUrl = tauriRuntime
        ? buildPlatformBlobUrl(getPlatform(), blobId)
        : `/__mock_blobs/${encodeURIComponent(blobId)}`;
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
