/**
 * F-06 右侧检视面板、双栏只读代码/Split Diff 审阅窗与双栏子 Agent 协同弹窗独立双内核验证页
 * （挂载于 `/?inspector-preview=1`）。
 *
 * 严格遵循：
 * - 不修改冻结的 `DesktopWorkbenchApp.tsx` 与 `mock-transport.ts`；
 * - 复用 `WorkbenchShell`、`createWorkbenchStore`、`createMockWorkbenchTransport` 与 `ConversationCanvas`；
 * - 在预览外层按需注入多子代理增量、可控双源/慢速 Blob 夹具、不可变历史轮次快照与轻量受控草稿/芯片观测栏，
 *   供 Playwright `chromium` + `webkit` 双内核完整验证 `WKBN-026` 与 `WKBN-027`。
 */

import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount, untrack } from "solid-js";
import {
  createStreamWithRecovery,
  makeSessionKey,
  type CursorStreamFrame,
  type FileDiffEntry,
  type FileDiffPayload,
  type ManagedStreamSubscription,
  type ProjectedTimelineItem,
  type SessionTransportPort,
  type TimelineDelta,
  type TimelineGenerationToken,
  type WorkspaceFileEntryWire,
} from "@auriga/contract-client";
import type { CodeLineSelectionRange } from "../../components/code/index.js";
import type { ChatDisplayMode } from "../../components/timeline/density.js";
import type { BlobRangeLoader } from "../../components/timeline/helpers.js";
import { Icon } from "../../components/ui/index.js";
import {
  THEME_METADATA,
  THEME_SCHEMES,
  type CanonicalThemeScheme,
} from "../../styles/theme.js";
import { ConversationCanvas } from "../conversation/ConversationCanvas.js";
import { WorkbenchShell } from "../layout/WorkbenchShell.js";
import {
  createMockWorkbenchTransport,
  parseMockScopeFromSearch,
} from "../mock-transport.js";
import {
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
} from "../platform-port.js";
import { createWorkbenchStore } from "../workbench-store.js";
import {
  CodeReviewModal,
  type CodeReviewViewMode,
  type CodeSelectionAskPayload,
} from "./CodeReviewModal.js";
import { InspectorPanel } from "./InspectorPanel.js";
import { SubagentWorkbenchModal } from "./SubagentWorkbenchModal.js";
import {
  deriveSubagentInspectorEntries,
  loadSnapshotFileDiff,
  mergeAskDraftText,
  resolveFileRefTarget,
  type BlobTextLoader,
  type CodeReviewSnapshotBundle,
} from "./inspector-model.js";

const PREVIEW_BLOB_TEXT_MAP: Readonly<Record<string, string>> = {
  "blob-ws-large-base": [
    "export function processPipeline(input: string): string {",
    "  const normalized = input.trim();",
    "  const step1 = normalized.toLowerCase();",
    "  const ctx1 = 'keep-1';",
    "  const ctx2 = 'keep-2';",
    "  const ctx3 = 'keep-3';",
    "  const ctx4 = 'keep-4';",
    "  const ctx5 = 'keep-5';",
    "  const ctx6 = 'keep-6';",
    "  const ctx7 = 'keep-7';",
    "  const ctx8 = 'keep-8';",
    "  const legacyFlag = false;",
    "  return `${step1}:${ctx1}:${ctx8}:${legacyFlag}`;",
    "}",
  ].join("\n"),
  "blob-ws-large-cur": [
    "export function processPipeline(input: string): string {",
    "  const normalized = input.trim();",
    "  const step1 = normalized.toUpperCase();",
    "  const ctx1 = 'keep-1';",
    "  const ctx2 = 'keep-2';",
    "  const ctx3 = 'keep-3';",
    "  const ctx4 = 'keep-4';",
    "  const ctx5 = 'keep-5';",
    "  const ctx6 = 'keep-6';",
    "  const ctx7 = 'keep-7';",
    "  const ctx8 = 'keep-8';",
    "  const strictMode = true;",
    "  return `${step1}:${ctx1}:${ctx8}:${strictMode}`;",
    "}",
  ].join("\n"),
  "blob-ws-medium-cur": [
    "// medium blob payload loaded via auriga-blob://",
    "export const aurigaBlobTarget = 'blob-first-match';",
    "export const secondHit = 'aurigaBlobTarget';",
    'export const xssLiteral = "<script>window.__aurigaXss=99</script>";',
    'export const imgLiteral = "<img src=x onerror=\\"window.__aurigaXss=100\\">";',
    "export const safeLink = 'javascript:window.__aurigaXss=101';",
  ].join("\n"),
  "df-snapshot-blob-1": [
    "--- a/src/snapshot-only.ts",
    "+++ b/src/snapshot-only.ts",
    "@@ -120,4 +120,5 @@ export function snapshotHandler() {",
    "   const snapshotStart = 120;",
    "-  const oldFlag = false;",
    "+  const oldFlag = true;",
    "+  const immutableMarker = 'turn-1-snapshot';",
    "   return snapshotStart;",
    "}",
  ].join("\n"),
};

function makeDeltaFrame(
  sessionId: string,
  gen: TimelineGenerationToken,
  eventSeq: number,
  anchorSeq: number,
  delta: TimelineDelta,
): CursorStreamFrame<TimelineDelta> {
  return {
    streamId: sessionId,
    stamp: { generation: gen, eventSeq, anchorSeq },
    mergeMode: "replace",
    coalesced: false,
    delta,
  };
}

function makeSnapshotDiffPayload(): FileDiffPayload {
  return {
    itemId: "preview-turn-snapshot-1",
    totalRawBytes: 1800,
    files: [
      {
        path: "src/app.ts",
        kind: "update",
        movePath: null,
        byteLen: 260,
        truncated: false,
        diffBlobId: null,
        preview: [
          "--- a/src/app.ts",
          "+++ b/src/app.ts",
          "@@ -1,2 +1,2 @@",
          "-export const appVersion = 0;",
          "+export const appVersion = 1;",
          " export const snapTag = 'turn-1-inline';",
        ].join("\n"),
      },
      {
        path: "src/snapshot-only.ts",
        kind: "update",
        movePath: null,
        byteLen: 1540,
        truncated: true,
        diffBlobId: "df-snapshot-blob-1",
        preview: "truncated snapshot preview",
      },
    ],
  };
}

function injectInspectorPreviewFixtures(
  store: ReturnType<typeof createWorkbenchStore>,
  nodeId: string,
  sessionId: string,
): void {
  const tl = store.state.timelinesByKey[makeSessionKey(nodeId, sessionId)];
  if (!tl || !tl.generation) return;
  const gen = tl.generation;
  let seq = tl.lastEventSeq + 50;

  // 1. 注入一条含内联 + diffBlobId 旁路补丁的不可变轮次文件变更卡
  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 40, {
      itemKey: "insp-preview-turn-diff",
      kind: "file_diff",
      turnIndex: 1,
      isComplete: true,
      textDelta: "第 1 轮不可变文件变更快照",
      subagentSessionId: null,
      fileDiff: makeSnapshotDiffPayload(),
    }),
  );

  // 2. 注入第 2 个运行中子 Agent（支持 [ / ] 切换、取消归属提示与关联文件跳代码审阅窗）
  store.mergeSubagentsList(nodeId, {
    sessionId,
    generation: gen,
    subagents: [
      ...tl.subagentIndex,
      {
        delegationId: "del-sub-run-2",
        subagentSessionId: "sub-run-2",
        parentSessionId: sessionId,
        parentAnchorSeq: 41,
        parentTurnIndex: 2,
        parentToolCallId: "tc-sub-run-2",
        title: "流式代码与 Diff 核验子 Agent",
        status: "running",
        hasHistory: true,
      },
    ],
  });

  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 41, {
      itemKey: "insp-preview-sub-run-del",
      kind: "subagent_delegation",
      turnIndex: 2,
      isComplete: false,
      textDelta: "委派流式代码与 Diff 核验子 Agent",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-sub-run-2",
        subagentSessionId: "sub-run-2",
        parentSessionId: sessionId,
        title: "流式代码与 Diff 核验子 Agent",
        status: "running",
      },
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 42, {
      itemKey: "sub-run-2-user",
      kind: "user_prompt",
      turnIndex: 0,
      isComplete: true,
      textDelta: "请检查 src/app.ts 与大文件 Diff 渲染安全性",
      subagentSessionId: "sub-run-2",
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 43, {
      itemKey: "sub-run-2-tool",
      kind: "tool_call",
      turnIndex: 0,
      isComplete: true,
      textDelta: "[read_file] 检查 src/app.ts 与 src/new-feature.ts",
      subagentSessionId: "sub-run-2",
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 44, {
      itemKey: "sub-run-2-diff",
      kind: "file_diff",
      turnIndex: 0,
      isComplete: true,
      textDelta: "关联变更文件",
      subagentSessionId: "sub-run-2",
      fileDiff: {
        itemId: "sub-run-diff",
        totalRawBytes: 512,
        files: [
          {
            path: "src/app.ts",
            kind: "update",
            movePath: null,
            byteLen: 120,
            truncated: false,
            diffBlobId: null,
            preview: "@@ -1,1 +1,1 @@\n-export const appVersion = 1;\n+export const appVersion = 2;\n",
          },
          {
            path: "src/new-feature.ts",
            kind: "add",
            movePath: null,
            byteLen: 120,
            truncated: false,
            diffBlobId: null,
            preview: "@@ -0,0 +1,1 @@\n+export const ready = true;\n",
          },
          {
            path: "fixtures/large-inline-with-base.ts",
            kind: "update",
            movePath: null,
            byteLen: 120,
            truncated: false,
            diffBlobId: null,
            preview: "@@ -1,1 +1,1 @@\n-const a = 1;\n+const a = 2;\n",
          },
        ],
      },
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeDeltaFrame(sessionId, gen, ++seq, 45, {
      itemKey: "sub-run-2-asst",
      kind: "assistant_message",
      turnIndex: 0,
      isComplete: true,
      textDelta:
        '已完成核验，所有文本节点均未含 `<script>window.__aurigaXss=99</script>` 执行风险。',
      subagentSessionId: "sub-run-2",
    }),
  );
}

export function InspectorPreview() {
  const scope =
    typeof window !== "undefined"
      ? parseMockScopeFromSearch(window.location.search)
      : "local_owner";
  const mock = createMockWorkbenchTransport(scope);
  const rawTransport = mock.transport;
  const store = createWorkbenchStore();
  const [platform] = createSignal(detectBrowserDefaultPlatform());
  const bridge = createDesktopBridgePort(
    platform,
    mock.host.createBridgeTestControl(),
  );

  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [displayMode, setDisplayMode] = createSignal<ChatDisplayMode>("all");
  const [rightOpen, setRightOpen] = createSignal(true);
  const [simulateTruncated, setSimulateTruncated] = createSignal(false);
  const [simulateSlowRead, setSimulateSlowRead] = createSignal(false);
  const [liveWorkspaceMutated, setLiveWorkspaceMutated] = createSignal(false);
  const [changesAvailable, setChangesAvailable] = createSignal<boolean>();
  const [workspaceFiles, setWorkspaceFiles] = createSignal<readonly WorkspaceFileEntryWire[]>([]);
  const [filesTruncated, setFilesTruncated] = createSignal(false);
  const [totalFileCount, setTotalFileCount] = createSignal<number | null>(null);
  const [loadingFiles, setLoadingFiles] = createSignal(false);
  const [filesError, setFilesError] = createSignal<string | null>(null);
  const [fileFilterMode, setFileFilterMode] = createSignal<"changed" | "all">("changed");
  const [refreshCount, setRefreshCount] = createSignal(0);

  const [codeModalOpen, setCodeModalOpen] = createSignal(false);
  const [codeModalPath, setCodeModalPath] = createSignal<string | null>(null);
  const [codeModalSelection, setCodeModalSelection] =
    createSignal<CodeLineSelectionRange | null>(null);
  const [codeModalViewMode, setCodeModalViewMode] = createSignal<CodeReviewViewMode>("source");
  const [codeModalSnapshot, setCodeModalSnapshot] =
    createSignal<CodeReviewSnapshotBundle | null>(null);
  const [returnToSubagentId, setReturnToSubagentId] = createSignal<string | null>(null);

  let draftInputRef: HTMLTextAreaElement | undefined;

  const [subagentModalOpen, setSubagentModalOpen] = createSignal(false);
  const [activeSubagentId, setActiveSubagentId] = createSignal<string | null>(null);

  const [inspectedItem, setInspectedItem] =
    createSignal<ProjectedTimelineItem | null>(null);
  const [lastActionNote, setLastActionNote] = createSignal<string>(
    "就绪：F-06 检视面板与双审阅弹窗预览台",
  );
  const [copiedPayload, setCopiedPayload] = createSignal<string>("");

  let reqSeq = 0;
  let filesSeq = 0;
  let listCalls = 0;
  const scenario = new URLSearchParams(window.location.search).get("changes");
  let streamSub: ManagedStreamSubscription | null = null;
  let unsubSessions: (() => void) | null = null;
  const nextReqId = () => `f06-prev-${++reqSeq}`;

  // 包装 transport.sendCommand：不改动冻结 mock-transport.ts，支持截断、慢速竞态与实时工作区覆写模拟。
  const previewTransport: Pick<SessionTransportPort, "sendCommand"> = {
    sendCommand: (async (requestId, action, payload) => {
      if (action === "workspace_files_list") {
        const call = ++listCalls;
        if (!("changedOnly" in payload)) throw new Error("缺少文件列表参数");
        const res = await rawTransport.sendCommand(requestId, "workspace_files_list", payload);
        if (scenario === "race" && call === 2) {
          await new Promise((resolve) => setTimeout(resolve, 400));
          return { ...res, files: [], changesAvailable: false };
        }
        if (scenario === "error" && call > 1) throw new Error("文件加载失败");
        if (scenario === "clean" || scenario === "unknown" || scenario === "unavailable") {
          const files = res.files.filter((f) => f.changeKind === null);
          const data = { sessionId: res.sessionId, files, totalCount: files.length, truncated: untrack(simulateTruncated) };
          return scenario === "unknown" ? data : { ...data, changesAvailable: scenario === "clean" };
        }
        if (untrack(simulateTruncated)) {
          return {
            ...res,
            truncated: true,
            totalCount: 42,
          };
        }
        return res;
      }
      if (action === "workspace_read_file") {
        const p = payload as { sessionId: string; path: string; includeBase: boolean };
        if (untrack(simulateSlowRead) && p.path === "README.md") {
          await new Promise((resolve) => setTimeout(resolve, 300));
        }
        const res = await rawTransport.sendCommand(requestId, action, payload);
        if (untrack(liveWorkspaceMutated) && p.path === "src/app.ts") {
          return {
            ...res,
            content: "export const appVersion = 999; // live workspace reverted/overwritten\n",
          };
        }
        return res;
      }
      return rawTransport.sendCommand(requestId, action, payload);
    }) as SessionTransportPort["sendCommand"],
  };

  const loadBlobText: BlobTextLoader = async (nodeId, blobId, signal) => {
    if (signal?.aborted) {
      const err = new Error("Aborted");
      err.name = "AbortError";
      throw err;
    }
    const mapped = PREVIEW_BLOB_TEXT_MAP[blobId];
    if (mapped !== undefined) {
      return mapped;
    }
    const url = bridge.resolveBlobUrl(nodeId, blobId);
    const resp = await fetch(url, signal ? { signal } : undefined);
    if (!resp.ok) {
      throw new Error(`Blob fetch failed: ${resp.status}`);
    }
    return resp.text();
  };

  const loadWorkspaceFiles = async (
    nodeId: string,
    sessionId: string,
    changedOnly: boolean,
  ) => {
    const seq = ++filesSeq;
    const current = () => seq === filesSeq && nodeId === store.state.nodeId && sessionId === store.state.selectedSessionId;
    setLoadingFiles(true);
    setFilesError(null);
    try {
      const res = await previewTransport.sendCommand(
        nextReqId(),
        "workspace_files_list",
        {
          sessionId,
          changedOnly,
          pathPrefix: null,
        },
      );
      if (!current() || res.sessionId !== sessionId) return;
      setChangesAvailable(res.changesAvailable);
      setWorkspaceFiles(res.files);
      setFilesTruncated(res.truncated);
      setTotalFileCount(res.totalCount ?? null);
    } catch (err) {
      if (!current()) return;
      setChangesAvailable(undefined);
      setWorkspaceFiles([]);
      setFilesTruncated(false);
      setTotalFileCount(null);
      setFilesError(err instanceof Error ? err.message : String(err));
    } finally {
      if (current()) setLoadingFiles(false);
    }
  };

  onCleanup(() => {
    filesSeq++;
    streamSub?.stop();
    unsubSessions?.();
    rawTransport.dispose("InspectorPreview 卸载");
  });

  onMount(() => {
    void (async () => {
      const welcome = await rawTransport.handshake({
        protocolVersion: 1,
        productVersion: "0.1.0",
        clientKind: "local_workbench",
        features: ["cursor_stream", "sessions_summary", "host_status"],
      });
      store.setConnected(welcome.nodeId, welcome.grantedScope);
      unsubSessions = rawTransport.subscribeWatch("sessions_summary", (frame) => {
        store.setSessions(frame.state, welcome.nodeId);
      });
      const list = await rawTransport.sendCommand(nextReqId(), "session_list", {
        includeArchived: false,
      });
      store.setSessions(list.sessions, welcome.nodeId);
      const targetSid =
        list.sessions.find((s) => s.sessionId === "sess-alpha")?.sessionId ??
        list.sessions[0]?.sessionId;
      if (!targetSid) return;
      store.selectSession(targetSid, welcome.nodeId);

      const [firstPage, subagents] = await Promise.all([
        rawTransport.sendCommand(nextReqId(), "session_history_page", {
          sessionId: targetSid,
          generation: null,
          subagentSessionId: null,
          direction: "backward_from_latest",
          cursorTurn: null,
          turnsPerPage: 10,
        }),
        rawTransport.sendCommand(nextReqId(), "session_subagents_list", {
          sessionId: targetSid,
          generation: null,
          parentSessionId: null,
        }),
      ]);
      store.mergeHistoryPage(welcome.nodeId, firstPage);
      store.mergeSubagentsList(welcome.nodeId, subagents);
      injectInspectorPreviewFixtures(store, welcome.nodeId, targetSid);

      await loadWorkspaceFiles(
        welcome.nodeId,
        targetSid,
        false,
      );

      const tl =
        store.state.timelinesByKey[makeSessionKey(welcome.nodeId, targetSid)];
      streamSub = createStreamWithRecovery({
        transport: rawTransport,
        sessionId: targetSid,
        initialCursor: tl?.generation
          ? { generation: tl.generation, lastEventSeq: tl.lastEventSeq }
          : null,
        createRequestId: nextReqId,
        getExpandedSubagentIds: () => {
          const cur =
            store.state.timelinesByKey[makeSessionKey(welcome.nodeId, targetSid)];
          return cur ? Object.keys(cur.subagentTimelines) : [];
        },
        onDelta: (frame) => {
          store.mergeStreamDelta(welcome.nodeId, frame);
        },
        onReset: async (newGen) => {
          store.resetGeneration(welcome.nodeId, targetSid, newGen);
        },
        onRecovered: () => {},
      });
    })();
  });

  // 切换主会话时强制清空双弹窗及返回栈，杜绝跨会话串台。
  let prevSessionKey = "";
  createEffect(() => {
    const sid = store.state.selectedSessionId ?? "";
    const nid = store.state.nodeId;
    const key = sid ? makeSessionKey(nid, sid) : "";
    if (key !== prevSessionKey) {
      filesSeq++;
      setChangesAvailable(undefined);
      setWorkspaceFiles([]);
      setFilesTruncated(false);
      setTotalFileCount(null);
      setFilesError(null);
      setLoadingFiles(false);
      if (!key) {
        prevSessionKey = "";
        return;
      }
      if (prevSessionKey !== "") {
        setCodeModalOpen(false);
        setCodeModalPath(null);
        setCodeModalSelection(null);
        setCodeModalSnapshot(null);
        setSubagentModalOpen(false);
        setActiveSubagentId(null);
        setReturnToSubagentId(null);
        void loadWorkspaceFiles(nid, sid, false);
      }
      prevSessionKey = key;
    }
  });

  const activeSession = createMemo(
    () =>
      store.state.sessions.find(
        (s) => s.sessionId === store.state.selectedSessionId,
      ) ?? null,
  );

  const activeTimeline = createMemo(() => {
    const sid = store.state.selectedSessionId;
    if (!sid) return null;
    return (
      store.state.timelinesByKey[makeSessionKey(store.state.nodeId, sid)] ?? null
    );
  });

  const pendingGates = createMemo(() => {
    const tl = activeTimeline();
    if (!tl) return null;
    return store.getSessionPendingGates(store.state.nodeId, tl.sessionId);
  });

  const subagentEntries = createMemo(() =>
    deriveSubagentInspectorEntries(activeTimeline(), activeSession()),
  );

  const currentDraft = createMemo(() => store.getComposerDraft());

  const canInteract = createMemo(
    () =>
      store.state.grantedScope === "local_owner" ||
      store.state.grantedScope === "remote_client",
  );

  const loadBlobRange: BlobRangeLoader = async (blobId, start, endInclusive) =>
    bridge.loadBlobRange(store.state.nodeId, blobId, start, endInclusive);

  const openLiveCodeModal = (
    rawRefOrPath: string,
    preferView: CodeReviewViewMode = "source",
    fromSubagentId: string | null = null,
  ) => {
    if (fromSubagentId) {
      setSubagentModalOpen(false);
      setReturnToSubagentId(fromSubagentId);
    } else {
      setReturnToSubagentId(null);
    }
    const target = resolveFileRefTarget(rawRefOrPath);
    setCodeModalSnapshot(null);
    setCodeModalPath(target.path);
    setCodeModalSelection(target.selection);
    setCodeModalViewMode(preferView);
    setCodeModalOpen(true);
    setLastActionNote(`打开实时代码审阅：${target.path}`);
  };

  const openSnapshotCodeModal = async (
    entry: FileDiffEntry,
    payload: FileDiffPayload,
    fromSubagentId: string | null = null,
  ) => {
    const bundle = await loadSnapshotFileDiff({
      turnEventId: payload.itemId,
      payload,
      nodeId: store.state.nodeId,
      loadBlobText,
    });
    if (fromSubagentId) {
      setSubagentModalOpen(false);
      setReturnToSubagentId(fromSubagentId);
    } else {
      setReturnToSubagentId(null);
    }
    setCodeModalSnapshot(bundle);
    setCodeModalPath(entry.path || bundle.files[0]?.path || null);
    setCodeModalSelection(null);
    setCodeModalViewMode("split");
    setCodeModalOpen(true);
    setLastActionNote(`打开历史轮次快照：${entry.path}`);
  };

  const handleOpenSubagentModal = (subagentSessionId: string) => {
    setCodeModalOpen(false);
    setReturnToSubagentId(null);
    setActiveSubagentId(subagentSessionId);
    setSubagentModalOpen(true);
    setLastActionNote(`打开子 Agent 协同弹窗：${subagentSessionId}`);
  };

  const handleLoadSubagentPage = async (subagentSessionId: string) => {
    const tl = activeTimeline();
    if (!tl) return;
    const page = await rawTransport.sendCommand(nextReqId(), "session_history_page", {
      sessionId: tl.sessionId,
      generation: tl.generation,
      subagentSessionId,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    store.mergeHistoryPage(store.state.nodeId, page);
  };

  return (
    <WorkbenchShell
      platform={platform()}
      theme={theme()}
      grantedScope={store.state.grantedScope}
      testId="inspector-preview-shell"
      leftOpen={false}
      rightOpen={rightOpen()}
      onRightOpenChange={setRightOpen}
      hasRightPanel={true}
      rawInspector={{
        open: inspectedItem() !== null,
        item: inspectedItem(),
        onClose: () => setInspectedItem(null),
      }}
      rightPanel={
        <InspectorPanel
          sessionId={store.state.selectedSessionId}
          files={workspaceFiles()}
          changesAvailable={changesAvailable()}
          filesTruncated={filesTruncated()}
          totalFileCount={totalFileCount()}
          loadingFiles={loadingFiles()}
          filesError={filesError()}
          selectedFilePath={codeModalPath()}
          subagents={subagentEntries()}
          fileFilterMode={fileFilterMode()}
          onChangeFileFilterMode={(mode) => {
            setFileFilterMode(mode);
          }}
          onRefreshFiles={() => {
            setRefreshCount((c) => c + 1);
            const sid = store.state.selectedSessionId;
            if (sid) {
              void loadWorkspaceFiles(
                store.state.nodeId,
                sid,
                false,
              );
            }
          }}
          onOpenFile={(path) => openLiveCodeModal(path, "source", null)}
          onAttachFileMention={(path, changeKind) => {
            store.addMentionChip({ path, changeKind });
            setLastActionNote(`已注入 @${path} 引用芯片`);
          }}
          onOpenSubagent={handleOpenSubagentModal}
          onClose={() => setRightOpen(false)}
        />
      }
      modals={
        <>
          <CodeReviewModal
            open={codeModalOpen()}
            nodeId={store.state.nodeId}
            sessionId={store.state.selectedSessionId}
            transport={previewTransport}
            loadBlobText={loadBlobText}
            files={workspaceFiles()}
            initialPath={codeModalPath()}
            initialSelection={codeModalSelection()}
            initialViewMode={codeModalViewMode()}
            snapshotBundle={codeModalSnapshot()}
            returnToSubagentId={returnToSubagentId()}
            onClose={() => {
              setCodeModalOpen(false);
              setCodeModalSelection(null);
              setCodeModalSnapshot(null);
              setReturnToSubagentId(null);
            }}
            onBackToSubagent={(subId) => {
              setCodeModalOpen(false);
              setCodeModalSelection(null);
              setCodeModalSnapshot(null);
              setReturnToSubagentId(null);
              setActiveSubagentId(subId);
              setSubagentModalOpen(true);
              setLastActionNote(`已原路返回子 Agent：${subId}`);
            }}
            onCopyText={(text, label) => {
              setCopiedPayload(text);
              setLastActionNote(`已复制 ${label} (${text.length} 字符)`);
            }}
            onAttachReference={(refSpec, _path, changeKind) => {
              const cleanRef = refSpec.replace(/^@/, "");
              store.addMentionChip({ path: cleanRef, changeKind });
              setCodeModalOpen(false);
              setCodeModalSelection(null);
              setReturnToSubagentId(null);
              queueMicrotask(() => {
                draftInputRef?.focus();
              });
              setLastActionNote(`已回填引用芯片：${refSpec}`);
            }}
            onAskSelection={(ask: CodeSelectionAskPayload) => {
              store.addMentionChip({ path: ask.refSpec.replace(/^@/, ""), changeKind: null });
              if (ask.question.trim().length > 0) {
                store.setDraftText(
                  mergeAskDraftText(store.getComposerDraft().text, ask.question),
                );
              }
              setCodeModalOpen(false);
              setCodeModalSelection(null);
              setReturnToSubagentId(null);
              queueMicrotask(() => {
                draftInputRef?.focus();
              });
              setLastActionNote(`已填入追问草稿：${ask.refSpec}`);
            }}
          />

          <SubagentWorkbenchModal
            open={subagentModalOpen()}
            subagents={subagentEntries()}
            activeSubagentId={activeSubagentId()}
            subagentTimelines={activeTimeline()?.subagentTimelines ?? {}}
            pendingGates={pendingGates()}
            canInteract={canInteract()}
            displayMode={displayMode()}
            loadBlobRange={loadBlobRange}
            onSelectSubagent={(id) => setActiveSubagentId(id)}
            onClose={() => setSubagentModalOpen(false)}
            onChangeDisplayMode={setDisplayMode}
            onExpandSubagent={handleLoadSubagentPage}
            onLoadMoreSubagent={handleLoadSubagentPage}
            onInspectRaw={(item) => setInspectedItem(item)}
            onOpenLinkedFile={(path, fromSubagentId) =>
              openLiveCodeModal(path, "source", fromSubagentId)
            }
            onOpenLinkedSnapshot={(entry, payload, fromSubagentId) =>
              void openSnapshotCodeModal(entry, payload, fromSubagentId)
            }
            onCopyText={(text, label) => {
              setCopiedPayload(text);
              setLastActionNote(`已复制 ${label} (${text.length} 字符)`);
            }}
          />
        </>
      }
      main={
        <div class="insp-preview-root">
          <div class="insp-preview-toolbar">
            <div style={{ display: "flex", "align-items": "center", gap: "6px", "flex-wrap": "wrap" }}>
              <For each={THEME_SCHEMES}>
                {(id) => (
                  <button
                    type="button"
                    class={`insp-seg-btn ${theme() === id ? "is-active" : ""}`}
                    data-testid={`insp-preview-theme-${id}`}
                    onClick={() => setTheme(id)}
                  >
                    {THEME_METADATA[id].label}
                  </button>
                )}
              </For>

              <button
                type="button"
                class="insp-capsule-btn"
                data-testid="insp-preview-open-snapshot-btn"
                onClick={() => {
                  const payload = makeSnapshotDiffPayload();
                  const entry = payload.files[0];
                  if (entry) void openSnapshotCodeModal(entry, payload, null);
                }}
              >
                打开历史轮次快照
              </button>

              <button
                type="button"
                class={`insp-capsule-btn ${simulateTruncated() ? "is-primary" : ""}`}
                data-testid="insp-preview-toggle-truncated"
                onClick={() => {
                  setSimulateTruncated((v) => !v);
                  const sid = store.state.selectedSessionId;
                  if (sid) {
                    void loadWorkspaceFiles(
                      store.state.nodeId,
                      sid,
                      false,
                    );
                  }
                }}
              >
                模拟列表截断
              </button>

              <button
                type="button"
                class={`insp-capsule-btn ${simulateSlowRead() ? "is-primary" : ""}`}
                data-testid="insp-preview-toggle-slow-read"
                onClick={() => setSimulateSlowRead((v) => !v)}
              >
                模拟慢速读取
              </button>

              <button
                type="button"
                class={`insp-capsule-btn ${liveWorkspaceMutated() ? "is-primary" : ""}`}
                data-testid="insp-preview-mutate-live"
                onClick={() => setLiveWorkspaceMutated((v) => !v)}
              >
                覆写实时工作区
              </button>

              <button
                type="button"
                class="insp-capsule-btn"
                data-testid="insp-preview-switch-session"
                onClick={() => {
                  const cur = store.state.selectedSessionId;
                  const next = cur === "sess-alpha" ? "sess-beta" : "sess-alpha";
                  store.selectSession(next, store.state.nodeId);
                }}
              >
                切换会话
              </button>
            </div>

            <div style={{ display: "flex", "align-items": "center", gap: "8px", "font-size": "11px" }}>
              <span data-testid="insp-preview-refresh-count">刷新次数:{refreshCount()}</span>
              <span data-testid="insp-preview-action-note" style={{ color: "var(--text-secondary)" }}>
                {lastActionNote()}
              </span>
            </div>
          </div>

          <div style={{ flex: "1 1 auto", "min-width": "0", "min-height": "0", display: "flex", "flex-direction": "column" }}>
            <ConversationCanvas
              nodeLabel="本机节点 (Local)"
              nodeKind="local"
              nodeConnected={store.state.connected}
              session={activeSession()}
              timeline={activeTimeline()}
              canInteract={canInteract()}
              displayMode={displayMode()}
              onChangeDisplayMode={setDisplayMode}
              onSilentPrefetchSubagent={handleLoadSubagentPage}
              onExpandSubagent={handleLoadSubagentPage}
              onLoadMoreSubagent={handleLoadSubagentPage}
              loadBlobRange={loadBlobRange}
              onInspectRaw={(item) => setInspectedItem(item)}
              onOpenFileDiff={(entry, payload) =>
                void openSnapshotCodeModal(entry, payload, null)
              }
            />
          </div>

          {/* 轻量受控草稿与引用芯片观测栏 */}
          <div class="insp-preview-draft-dock" data-testid="insp-preview-draft-dock">
            <div class="insp-preview-chips" data-testid="insp-preview-mention-chips">
              <Show
                when={currentDraft().mentions.length > 0}
                fallback={
                  <span style={{ color: "var(--text-muted)", "font-size": "11px" }}>
                    暂无 @ 引用芯片
                  </span>
                }
              >
                <For each={currentDraft().mentions}>
                  {(chip) => (
                    <span
                      class="insp-mention-chip"
                      data-testid={`insp-preview-chip-${chip.path}`}
                    >
                      <button
                        type="button"
                        class="insp-icon-btn"
                        style={{ height: "18px", padding: "0 4px", "font-family": "var(--font-mono)", "font-size": "11px" }}
                        data-testid={`insp-preview-open-chip-${chip.path}`}
                        onClick={() => openLiveCodeModal(chip.path, "source", null)}
                      >
                        {chip.path.startsWith("@") ? chip.path : `@${chip.path}`}
                      </button>
                      <button
                        type="button"
                        class="insp-icon-btn"
                        style={{ height: "18px", padding: "0 2px" }}
                        onClick={() => store.removeMentionChip(chip.path)}
                      >
                        <Icon name="x" size={11} />
                      </button>
                    </span>
                  )}
                </For>
              </Show>
              <Show when={copiedPayload()}>
                <span
                  data-testid="insp-preview-copied-payload"
                  style={{ "font-size": "11px", color: "var(--text-muted)" }}
                >
                  已复制：{copiedPayload().slice(0, 64)}
                </span>
              </Show>
            </div>
            <textarea
              ref={(el) => {
                draftInputRef = el;
              }}
              class="insp-preview-textarea"
              data-testid="insp-preview-draft-input"
              placeholder="观察回填的草稿正文或手动输入…"
              value={currentDraft().text}
              onInput={(e) => store.setDraftText(e.currentTarget.value)}
            />
          </div>
        </div>
      }
    />
  );
}
