import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ClientFrame, ServerFrame, WelcomeFrame } from "@auriga/contract-client";
import {
  ClipboardWriteError,
  classifyClipboardError,
  writeBrowserClipboardText,
  type ClipboardWriter,
} from "../shared/clipboard";

export interface RemoteState {
  readonly nodeId: string;
  readonly label: string;
  readonly connectionGeneration: number;
  readonly addedAtMs?: number;
  readonly spkiSha256?: string;
  readonly url?: string;
  readonly disconnectCategory?: string | null;
  readonly status: "connected" | "connecting" | "disconnected";
  readonly grantedScope: string | null;
  readonly acceptedFeatures: readonly string[];
}

interface PairResult {
  pairingSessionId: string;
  requestId: string;
  nodeId: string;
  status: string;
  expiresAtMs: number;
  node?: RemoteState | null;
}

interface DesktopEvents {
  "auriga://server-frame": ServerFrame;
  "auriga://host-disconnected": unknown;
  "auriga://remote-server-frame": Pick<RemoteState, "nodeId" | "connectionGeneration"> & { frame: ServerFrame };
  "auriga://remote-node-state": RemoteState;
}

export type ReleaseListener = () => void | Promise<void>;

export interface DirectoryBridge {
  on<K extends keyof DesktopEvents>(name: K, receive: (payload: DesktopEvents[K]) => void): Promise<ReleaseListener>;
  bootstrap(): Promise<WelcomeFrame & { connected: boolean; platform?: string; nativeClipboardWrite?: boolean }>;
  setPlatform?(platform: string): void;
  remotes(): Promise<RemoteState[]>;
  send(nodeId: null, frame: ClientFrame): Promise<void>;
  send(nodeId: string, frame: ClientFrame, connectionGeneration: number): Promise<void>;
  writeClipboard?: ClipboardWriter;
  lifecycle?: {
    onGuard(show: (summary: unknown) => void): Promise<ReleaseListener>;
    close(): Promise<void>;
    reconnect(): Promise<WelcomeFrame & { connected: boolean; nativeClipboardWrite?: boolean }>;
  };
  connections?: {
    submit(rawCode: string, label: string | null): Promise<PairResult>;
    poll(pairingSessionId: string): Promise<PairResult>;
    connect(nodeId: string): Promise<RemoteState>;
    disconnect(nodeId: string): Promise<void>;
    remove(nodeId: string): Promise<void>;
    probe(): Promise<void>;
  };
  stage?(nodeId: string, blobId: string, bytes: Uint8Array, mediaType: string): Promise<string>;
}

export function validRemoteIdentity(nodeId: string, generation: number, disconnected = false) {
  // 未发起过连接的已保存节点可处于第 0 代，实际通道从 1 开始。
  return typeof nodeId === "string" && !!nodeId.trim() && Number.isSafeInteger(generation) &&
    generation >= (disconnected ? 0 : 1);
}

export function desktopBridge(setPlatform: (platform: string) => void): DirectoryBridge {
  let nativeClipboard = false;
  return {
    async on(name, receive) {
      if (!isTauri()) throw new Error("桌面宿主不可用");
      return listen<Parameters<typeof receive>[0]>(name, event => receive(event.payload));
    },
    async bootstrap() {
      const state = await invoke<WelcomeFrame & { connected: boolean; platform?: string; nativeClipboardWrite?: boolean }>(
        "desktop_bootstrap_state",
      );
      nativeClipboard = state.nativeClipboardWrite === true;
      return state;
    },
    setPlatform,
    remotes: () => invoke("desktop_remote_nodes_list"),
    async writeClipboard(text: string) {
      if (import.meta.env.MODE === "preview" || !nativeClipboard) {
        await writeBrowserClipboardText(text);
        return;
      }
      if (typeof document !== "undefined" && typeof document.hasFocus === "function" && !document.hasFocus()) {
        throw new ClipboardWriteError("unfocused");
      }
      try {
        await invoke<void>("desktop_write_clipboard_text", { text });
      } catch (error) {
        throw new ClipboardWriteError(classifyClipboardError(error));
      }
    },
    lifecycle: {
      async onGuard(show) {
        if (!isTauri()) throw new Error("桌面宿主不可用");
        return listen("auriga://close-guard-active", event => show(event.payload));
      },
      close: () => invoke("desktop_confirm_close_window"),
      async reconnect() {
        const state = await invoke<WelcomeFrame & { connected: boolean; nativeClipboardWrite?: boolean }>(
          "desktop_reconnect_host",
        );
        if (typeof state.nativeClipboardWrite === "boolean") nativeClipboard = state.nativeClipboardWrite;
        return state;
      },
    },
    connections: {
      submit: (rawCode, label) => invoke("desktop_submit_pairing", { rawCode, label }),
      poll: pairingSessionId => invoke("desktop_poll_pairing", { pairingSessionId }),
      connect: nodeId => invoke("desktop_connect_remote_node", { nodeId }),
      disconnect: nodeId => invoke("desktop_disconnect_remote_node", { nodeId }),
      remove: nodeId => invoke("desktop_remove_remote_node", { nodeId }),
      probe: () => invoke("desktop_probe_remote_connections"),
    },
    async stage(nodeId, blobId, bytes, mediaType) {
      const result = await invoke<{ blobId: string; byteLen: number; isEphemeral: boolean }>(
        "desktop_stage_ephemeral_blob", bytes, { headers: {
          "x-auriga-node-id": nodeId, "x-auriga-blob-id": blobId,
          "x-auriga-media-type": mediaType, "x-auriga-ttl-seconds": "600",
        } });
      if (result.blobId !== blobId || result.byteLen !== bytes.byteLength || !result.isEphemeral)
        throw new Error("附件未确认");
      return blobId;
    },
    async send(nodeId: string | null, frame: ClientFrame, connectionGeneration?: number) {
      if (!frame || typeof frame !== "object") throw new Error("未发送：缺少控制帧");
      if (nodeId === null && connectionGeneration === undefined) return invoke<void>("desktop_send_frame", { frame });
      if (nodeId == null || connectionGeneration == null || !validRemoteIdentity(nodeId, connectionGeneration))
        throw new Error("未发送：远端连接标识无效");
      return invoke<void>("desktop_remote_send_frame", { nodeId, connectionGeneration, frame });
    },
  };
}
