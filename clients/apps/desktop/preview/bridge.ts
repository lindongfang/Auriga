import {
  PROTOCOL_VERSION, type ClientFrame, type CommandPayload, type CommandResponse,
  type ServerFrame, type SessionHistoryPageResult, type SessionSummary, type TimelineGenerationToken, type WelcomeFrame,
} from "@auriga/contract-client";

// 仅供预览构建替换 Tauri 模块。沿用 file-session 夹具的本机、工作区和单文件浏览路径。
const sessionId = "preview-session";
const generation = "preview-generation" as TimelineGenerationToken;
const session: SessionSummary = {
  sessionId, generation, title: "只读预览 · 项目概览", workspacePath: "/sample", gitBranch: "feat/sessions",
  harnessId: "preview", isRunning: false, archived: false, pendingApprovals: 0, queuedInputs: 0,
  isWorktree: false, worktreeCleaned: false,
  capabilities: {
    driverTrack: "unknown", models: [], supportedEfforts: [], permissionModes: [], optionDescriptors: [],
    supportsEffort: false, supportsSteer: false, supportsFork: false, supportsRevert: false,
    supportsReview: false, supportsStructuredDiff: false, supportsUsageTelemetry: false,
    supportsInteractiveApproval: false, supportsElicitation: false, supportsNativeResume: false,
    supportsExternalSessions: false, supportsExternalPreview: false, supportsImageAttachments: false,
  },
};

const path = "src/overview.ts";
const baseContent = 'export const overview = "项目概览";\n';
const content = 'export const overview = "浏览会话记录和文件变更";\n';
const bytes = (text: string) => new TextEncoder().encode(text).byteLength;
const history: SessionHistoryPageResult = {
  sessionId, generation, firstTurn: 0, lastTurn: 0, firstTurnComplete: true, lastTurnComplete: true,
  nextContinuation: null, nextCursorTurn: null, boundarySeq: 2, persistedWatermarkSeq: 2, hasWriteGap: false,
  items: [
    { itemKey: "question", turnIndex: 0, stamp: { generation, anchorSeq: 1, eventSeq: 1 },
      kind: "user_prompt", mergeMode: "replace", isComplete: true, text: "请把项目概览改成一句话，说明可以浏览哪些内容。" },
    { itemKey: "answer", turnIndex: 0, stamp: { generation, anchorSeq: 2, eventSeq: 2 },
      kind: "assistant_message", mergeMode: "replace", isComplete: true,
      text: "项目概览已改为**浏览会话记录和文件变更**。打开 `src/overview.ts` 可以对照修改前后的文字。" },
  ],
};

function read({ action, payload }: CommandPayload): CommandResponse | undefined {
  if (action === "session_list") return { action, data: { sessions: [session] } };
  if (!("sessionId" in payload) || payload.sessionId !== sessionId) return;
  switch (action) {
    case "session_history_page":
      if (payload.subagentSessionId == null && payload.cursorTurn == null && payload.continuation == null)
        return { action, data: history };
      return;
    case "session_subagents_list":
      return { action, data: { sessionId, generation, subagents: [] } };
    case "workspace_files_list":
      return { action, data: { sessionId, changesAvailable: true, truncated: false,
        files: [{ path, changeKind: "modified", additions: 1, deletions: 1 }] } };
    case "workspace_read_file":
      if (payload.path !== path) return;
      return { action, data: { sessionId, path, isBinary: false, exceedsSizeLimit: false,
        content, byteLen: bytes(content),
        ...(payload.includeBase && { baseContent, baseByteLen: bytes(baseContent) }) } };
  }
}

type Listener = { name: string; receive: (event: { payload: ServerFrame }) => void };
const listeners = new Set<Listener>();
const subscriptions = new Set<string>();
const counts = { bootstraps: 0, reads: 0, rejected: 0, blockedNative: 0 };
const snapshot = () => ({ ...counts, listeners: listeners.size, subscriptions: subscriptions.size });
export type PreviewCounts = ReturnType<typeof snapshot>;

// 只向预览页暴露计数副本，不暴露帧、回调或可执行命令。
Object.defineProperty(window, "__AURIGA_PREVIEW__", { value: snapshot });
document.title = "Auriga · 只读预览";

export function isTauri() {
  return true;
}

export async function listen(name: string, receive: Listener["receive"]) {
  const entry = { name, receive };
  listeners.add(entry);
  return () => { listeners.delete(entry); };
}

const readOnly = "只读预览使用示例数据，无法执行此操作。";
export function getCurrentWindow(): never {
  counts.blockedNative++;
  throw new Error(readOnly);
}

export async function invoke(command: string, args?: { frame: ClientFrame }) {
  if (command === "desktop_bootstrap_state") {
    counts.bootstraps++;
    return {
      nodeId: "auriga-preview-node", connected: true, grantedScope: "local_owner",
      protocolVersion: PROTOCOL_VERSION, productVersion: "0.0.0-preview", acceptedFeatures: [],
    } satisfies WelcomeFrame & { connected: boolean };
  }
  if (command === "desktop_remote_nodes_list") return [];
  if (command !== "desktop_send_frame" || !args?.frame) {
    counts.blockedNative++;
    throw new Error(readOnly);
  }
  const frame = args.frame;
  switch (frame.type) {
    case "subscribe":
      subscriptions.add(frame.subscriptionId);
      return;
    case "unsubscribe":
      subscriptions.delete(frame.subscriptionId);
      return;
    case "command": {
      const response = read(frame.command);
      if (response) counts.reads++;
      else counts.rejected++;
      const payload: ServerFrame = { type: "command_result", requestId: frame.requestId,
        outcome: response ? { status: "ok", response } : { status: "err", category: "unauthorized", message: readOnly } };
      for (const { name, receive } of listeners) {
        if (name === "auriga://server-frame") receive({ payload });
      }
      return;
    }
    default:
      counts.rejected++;
      throw new Error(readOnly);
  }
}
