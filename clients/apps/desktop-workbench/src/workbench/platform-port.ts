/**
 * L2-3 桌面壳宿主平台端口与 Tauri IPC 桥接适配器。
 *
 * 全前端仅在此文件按需接入 `@tauri-apps/api`，其余组件一律消费 `HostPlatformPort`。
 */

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { BLOB_URI_SCHEME, type HostPlatformPort } from "@auriga/contract-client";
import type { DesktopPlatformTag } from "../styles/theme.js";

export interface DesktopBootstrapState {
  readonly connected: boolean;
  readonly backing: "attached_owner_pipe" | "in_process_host" | "standalone_preview";
  readonly nodeId: string;
  readonly grantedScope: string;
  readonly platform: DesktopPlatformTag;
}

export interface CloseGuardSummary {
  readonly activeRuns: number;
  readonly pendingApprovals: number;
  readonly shouldWarn: boolean;
}

export interface DesktopBridgePort extends HostPlatformPort {
  bootstrap(): Promise<DesktopBootstrapState>;
  queryCloseGuard(): Promise<CloseGuardSummary>;
  onHostDisconnected(handler: (reason: string) => void): Promise<() => void>;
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

export function createDesktopBridgePort(
  getPlatform: () => DesktopPlatformTag,
): DesktopBridgePort {
  const tauriRuntime = isTauri();

  return {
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
    async onHostDisconnected(handler: (reason: string) => void): Promise<() => void> {
      if (!tauriRuntime) {
        return () => {};
      }
      return listen<{ readonly reason?: string }>("auriga://host-disconnected", (event) => {
        handler(event.payload?.reason ?? "后台守护进程已断开");
      });
    },
  };
}
