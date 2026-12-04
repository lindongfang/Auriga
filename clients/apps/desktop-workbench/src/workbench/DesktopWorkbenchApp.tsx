/**
 * Auriga 核心多栏会话桌面工作台（M3-2）。
 *
 * 严格遵循：
 * - 单向分层：`styles -> components -> workbench`；
 * - 全量受控渲染（零 `innerHTML`、零原生 `<select>`）；
 * - `createStore` 路径级细粒度更新，确保高频流式输出下输入框焦点零丢失；
 * - 按 `WelcomeFrame.grantedScope` 精准裁剪写入口与审批按钮。
 */

import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import {
  createStreamWithRecovery,
  makeSessionKey,
  type ManagedStreamSubscription,
  type PermissionDecisionInput,
  type ProjectedTimelineItem,
  type SessionTransportPort,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import { ConfirmDialog } from "../components/ConfirmDialog.js";
import { PlatformSelect } from "../components/PlatformSelect.js";
import { RawInspectorDrawer } from "../components/RawInspectorDrawer.js";
import { SelectField, type SelectFieldOption } from "../components/SelectField.js";
import { TimelineView } from "../components/timeline/TimelineView.js";
import {
  applyDesktopThemeAttributes,
  type DesktopPlatformTag,
  type ThemeScheme,
} from "../styles/theme.js";
import { ExternalSessionsPanel } from "./ExternalSessionsPanel.js";
import { HostOpsPanel } from "./HostOpsPanel.js";
import {
  loadWorkspacePresets,
  saveWorkspacePresets,
  type WorkspacePreset,
} from "./ops-helpers.js";
import {
  MAX_EPHEMERAL_BLOB_BYTES,
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
  isDesktopTauriRuntime,
  type CloseGuardSummary,
} from "./platform-port.js";
import { createMockWorkbenchTransport, parseMockScopeFromSearch } from "./mock-transport.js";
import { createTauriFrameTransport } from "./tauri-transport.js";
import {
  canManageHost,
  canReadSessions,
  canWriteSessions,
  createWorkbenchStore,
} from "./workbench-store.js";

type WorkbenchView = "chat" | "external" | "ops";

const PRESET_HARNESS_OPTIONS: readonly SelectFieldOption[] = [
  { value: "codex", label: "Codex (内置预设)" },
  { value: "pi", label: "Pi (内置预设)" },
  { value: "__custom__", label: "自定义 Harness ID…" },
];

function makeSafeBlobId(seq: number): string {
  const stamp = Date.now().toString(36);
  const tail = `00000000${seq.toString(36)}`.slice(-8);
  return `up-${stamp}-${tail}`.toLowerCase().replace(/[^a-z0-9-]/g, "0");
}

export function DesktopWorkbenchApp() {
  const [platform, setPlatform] = createSignal<DesktopPlatformTag>(detectBrowserDefaultPlatform());
  const [theme, setTheme] = createSignal<ThemeScheme>("light");
  const [draftText, setDraftText] = createSignal("");
  const [newWorkspacePath, setNewWorkspacePath] = createSignal("D:/Workspace/Project");
  const [newHarnessSelect, setNewHarnessSelect] = createSignal("codex");
  const [customHarnessId, setCustomHarnessId] = createSignal("");
  const [newSessionTitle, setNewSessionTitle] = createSignal("");
  const [showCreateForm, setShowCreateForm] = createSignal(false);
  const [creatingSession, setCreatingSession] = createSignal(false);
  const [deleteTargetId, setDeleteTargetId] = createSignal<string | null>(null);
  const [deletingSession, setDeletingSession] = createSignal(false);
  const [loadingOlder, setLoadingOlder] = createSignal(false);
  const [activeView, setActiveView] = createSignal<WorkbenchView>("chat");
  const [viewTouchedByUser, setViewTouchedByUser] = createSignal(false);
  const [inspectedItem, setInspectedItem] = createSignal<ProjectedTimelineItem | null>(null);
  const [closeGuardSummary, setCloseGuardSummary] = createSignal<CloseGuardSummary | null>(null);
  const [confirmingClose, setConfirmingClose] = createSignal(false);
  const [reconnecting, setReconnecting] = createSignal(false);
  const [externalWorkspacePath, setExternalWorkspacePath] = createSignal("D:/Workspace/Auriga");
  const [externalHarnessId, setExternalHarnessId] = createSignal("codex");

  const storagePort = typeof window !== "undefined" ? window.localStorage : null;
  const [presets, setPresets] = createSignal<readonly WorkspacePreset[]>(
    loadWorkspacePresets(storagePort),
  );

  const store = createWorkbenchStore();
  const tauriEnv = isDesktopTauriRuntime();
  const mockScope =
    !tauriEnv && typeof window !== "undefined"
      ? parseMockScopeFromSearch(window.location.search)
      : "local_owner";
  const mockSession = !tauriEnv ? createMockWorkbenchTransport(mockScope) : null;
  const bridge = createDesktopBridgePort(
    platform,
    mockSession ? mockSession.host.createBridgeTestControl() : undefined,
  );

  let reqCounter = 0;
  let blobCounter = 0;
  let sessionLoadSeq = 0;
  let mounted = true;
  let fileInputRef: HTMLInputElement | undefined;
  const [transport, setTransport] = createSignal<SessionTransportPort | null>(null);
  let unsubSessionsWatch: (() => void) | null = null;
  let unsubHostWatch: (() => void) | null = null;
  let unsubCloseGuard: (() => void) | null = null;
  let activeStream: ManagedStreamSubscription | null = null;
  let disposeTransportHandle: (() => void) | null = null;

  const stopActiveStream = () => {
    if (activeStream) {
      activeStream.stop();
      activeStream = null;
    }
  };

  const nextRequestId = () => {
    reqCounter += 1;
    return `wb-${reqCounter}`;
  };

  createEffect(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(document.documentElement, platform(), theme());
    }
  });

  const canRead = createMemo(() => canReadSessions(store.state.grantedScope));
  const canWrite = createMemo(() => canWriteSessions(store.state.grantedScope));
  const canManage = createMemo(() => canManageHost(store.state.grantedScope));
  const hasSelectedSession = createMemo(() => store.state.selectedSessionId !== null);

  const selectedSummary = createMemo(
    () =>
      store.state.sessions.find((s) => s.sessionId === store.state.selectedSessionId) ?? null,
  );

  const activeTimeline = createMemo(() => {
    const sid = store.state.selectedSessionId;
    const nid = store.state.nodeId;
    if (!sid || !nid) {
      return null;
    }
    return store.state.timelinesByKey[makeSessionKey(nid, sid)] ?? null;
  });

  const loadSessionFirstScreenAndSubscribe = async (sessionId: string) => {
    const t = transport();
    const nid = store.state.nodeId;
    if (!t || !nid || !mounted) {
      return;
    }
    const loadSeq = ++sessionLoadSeq;
    stopActiveStream();
    store.setLoadingHistory(true);
    try {
      const [firstPage, subagents] = await Promise.all([
        t.sendCommand(nextRequestId(), "session_history_page", {
          sessionId,
          generation: null,
          subagentSessionId: null,
          direction: "backward_from_latest",
          cursorTurn: null,
          turnsPerPage: 10,
        }),
        t.sendCommand(nextRequestId(), "session_subagents_list", {
          sessionId,
          generation: null,
          parentSessionId: null,
        }),
      ]);
      if (
        !mounted ||
        loadSeq !== sessionLoadSeq ||
        store.state.selectedSessionId !== sessionId
      ) {
        return;
      }
      store.mergeHistoryPage(nid, firstPage);
      store.mergeSubagentsList(nid, subagents);

      const timeline = store.state.timelinesByKey[makeSessionKey(nid, sessionId)];
      const initialCursor =
        timeline?.generation && timeline.lastEventSeq > 0
          ? {
              generation: timeline.generation,
              lastEventSeq: timeline.lastEventSeq,
            }
          : null;

      stopActiveStream();
      activeStream = createStreamWithRecovery({
        transport: t,
        sessionId,
        initialCursor,
        createRequestId: nextRequestId,
        getExpandedSubagentIds: () => {
          const cur = store.state.timelinesByKey[makeSessionKey(nid, sessionId)];
          return cur ? Object.keys(cur.subagentTimelines) : [];
        },
        onDelta: (frame) => {
          store.mergeStreamDelta(nid, frame);
        },
        onReset: async (newGeneration: TimelineGenerationToken) => {
          if (!mounted) return;
          store.resetGeneration(nid, sessionId, newGeneration);
          const refreshed = await t.sendCommand(nextRequestId(), "session_history_page", {
            sessionId,
            generation: newGeneration,
            subagentSessionId: null,
            direction: "backward_from_latest",
            cursorTurn: null,
            turnsPerPage: 10,
          });
          if (!mounted) return;
          store.mergeHistoryPage(nid, refreshed);
        },
        onRecovered: (recovered) => {
          for (const page of recovered.pagesChronological) {
            store.mergeHistoryPage(nid, page, { updateCursorTurn: false });
          }
          if (recovered.subagentIndexResult) {
            store.mergeSubagentsList(nid, recovered.subagentIndexResult);
          }
          for (const subPage of recovered.subagentPages) {
            store.mergeHistoryPage(nid, subPage, { updateCursorTurn: false });
          }
        },
        onError: (err) => {
          store.setStatusBanner(`流式订阅异常：${err.message}`);
        },
      });
    } catch (err) {
      if (mounted && loadSeq === sessionLoadSeq) {
        store.setStatusBanner(
          `加载会话快照失败：${err instanceof Error ? err.message : String(err)}`,
        );
      }
    } finally {
      if (mounted && loadSeq === sessionLoadSeq) {
        store.setLoadingHistory(false);
      }
    }
  };

  const handleSelectSession = (sessionId: string) => {
    if (store.state.selectedSessionId === sessionId) {
      return;
    }
    store.selectSession(sessionId);
    void loadSessionFirstScreenAndSubscribe(sessionId);
  };

  const connectAndBootstrap = async (
    activeTransport: SessionTransportPort,
    isReconnect: boolean,
  ) => {
    setTransport(activeTransport);
    const welcome = await activeTransport.handshake({
      protocolVersion: 1,
      productVersion: "0.1.0",
      clientKind: "local_workbench",
      features: ["cursor_stream", "sessions_summary"],
    });
    if (!mounted) return;

    store.setConnected(welcome.nodeId, welcome.grantedScope);
    const scope = welcome.grantedScope;

    if (!isReconnect && scope === "local_admin" && !viewTouchedByUser()) {
      setActiveView("ops");
    }

    if (canReadSessions(scope) || canManageHost(scope)) {
      unsubHostWatch = activeTransport.subscribeWatch("host_status", (frame) => {
        store.setHostStatus(frame.state);
      });
    }
    if (canManageHost(scope)) {
      try {
        const snap = await activeTransport.sendCommand(nextRequestId(), "host_status", {});
        if (mounted) {
          store.setHostStatus(snap);
        }
      } catch (err) {
        if (mounted) {
          store.setStatusBanner(err instanceof Error ? err.message : String(err));
        }
      }
    }

    if (canReadSessions(scope)) {
      unsubSessionsWatch = activeTransport.subscribeWatch("sessions_summary", (frame) => {
        store.setSessions(frame.state);
      });
      const initialList = await activeTransport.sendCommand(
        nextRequestId(),
        "session_list",
        { includeArchived: store.state.includeArchived },
      );
      if (!mounted) return;
      store.setSessions(initialList.sessions);
      const preserved =
        store.state.selectedSessionId &&
        initialList.sessions.some((s) => s.sessionId === store.state.selectedSessionId)
          ? store.state.selectedSessionId
          : (initialList.sessions.find((s) => !s.archived) ?? initialList.sessions[0])?.sessionId ??
            null;
      if (preserved) {
        store.selectSession(preserved);
        await loadSessionFirstScreenAndSubscribe(preserved);
      }
    }
  };

  const buildTransportFromRuntime = () => {
    if (bridge.isTauriRuntime) {
      const handle = createTauriFrameTransport(bridge);
      disposeTransportHandle = () => handle.dispose();
      handle.transport.onDisconnected((reason) => {
        store.setDisconnected(reason);
      });
      return handle.transport;
    }
    const rebuilt = mockSession
      ? mockSession.host.createTransport()
      : createMockWorkbenchTransport(mockScope).transport;
    disposeTransportHandle = () => rebuilt.dispose();
    rebuilt.onDisconnected((reason) => {
      store.setDisconnected(reason);
    });
    return rebuilt;
  };

  onMount(() => {
    let alive = true;
    const init = async () => {
      try {
        unsubCloseGuard = await bridge.onCloseGuardActive((summary) => {
          if (alive) {
            setCloseGuardSummary(summary);
          }
        });
        if (!alive) {
          unsubCloseGuard?.();
          unsubCloseGuard = null;
          return;
        }
        const activeTransport = buildTransportFromRuntime();
        await connectAndBootstrap(activeTransport, false);
      } catch (err) {
        if (!alive) return;
        store.setDisconnected(err instanceof Error ? err.message : String(err));
      }
    };
    void init();

    onCleanup(() => {
      alive = false;
      mounted = false;
      activeStream?.stop();
      activeStream = null;
      unsubSessionsWatch?.();
      unsubHostWatch?.();
      unsubCloseGuard?.();
      disposeTransportHandle?.();
    });
  });

  const handleReconnectHost = async () => {
    if (reconnecting()) return;
    setReconnecting(true);
    try {
      stopActiveStream();
      unsubSessionsWatch?.();
      unsubSessionsWatch = null;
      unsubHostWatch?.();
      unsubHostWatch = null;
      disposeTransportHandle?.();
      disposeTransportHandle = null;
      setTransport(null);
      store.resetForReconnect();

      const boot = await bridge.reconnectHost();
      if (!boot.connected) {
        throw new Error("重连后宿主仍处于未就绪状态");
      }
      const rebuilt = buildTransportFromRuntime();
      await connectAndBootstrap(rebuilt, true);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      store.setDisconnected(msg);
      store.setStatusBanner(`宿主重连失败：${msg}`);
    } finally {
      setReconnecting(false);
    }
  };

  const handleConfirmCloseWindow = async () => {
    if (confirmingClose()) return;
    setConfirmingClose(true);
    try {
      await bridge.confirmCloseWindow();
      setCloseGuardSummary(null);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setConfirmingClose(false);
    }
  };

  const handleUpdatePresets = (next: readonly WorkspacePreset[]) => {
    setPresets(next);
    saveWorkspacePresets(storagePort, next);
  };

  const handleApplyPreset = (preset: WorkspacePreset) => {
    setNewWorkspacePath(preset.workspacePath);
    setExternalWorkspacePath(preset.workspacePath);
    if (preset.harnessId === "codex" || preset.harnessId === "pi") {
      setNewHarnessSelect(preset.harnessId);
    } else {
      setNewHarnessSelect("__custom__");
      setCustomHarnessId(preset.harnessId);
    }
    setExternalHarnessId(preset.harnessId);
  };

  const handleRegisteredExternalOpen = async (sessionId: string) => {
    const t = transport();
    if (!t) return;
    const list = await t.sendCommand(nextRequestId(), "session_list", {
      includeArchived: store.state.includeArchived,
    });
    store.setSessions(list.sessions);
    store.selectSession(sessionId);
    setViewTouchedByUser(true);
    setActiveView("chat");
    await loadSessionFirstScreenAndSubscribe(sessionId);
  };

  const handleToggleArchivedFilter = async () => {
    const t = transport();
    if (!t) return;
    const next = !store.state.includeArchived;
    store.setIncludeArchived(next);
    try {
      const list = await t.sendCommand(nextRequestId(), "session_list", {
        includeArchived: next,
      });
      store.setSessions(list.sessions);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCreateSession = async () => {
    const t = transport();
    if (!t || !canWrite() || creatingSession()) return;
    const workspacePath = newWorkspacePath().trim();
    const chosenHarness =
      newHarnessSelect() === "__custom__"
        ? customHarnessId().trim()
        : newHarnessSelect().trim();
    if (!workspacePath || !chosenHarness) {
      store.setStatusBanner("请填写工作区路径与有效 Harness 标识");
      return;
    }
    setCreatingSession(true);
    store.setStatusBanner(null);
    try {
      const title = newSessionTitle().trim();
      const created = await t.sendCommand(nextRequestId(), "session_create", {
        workspacePath,
        harnessId: chosenHarness,
        title: title.length > 0 ? title : null,
      });
      const list = await t.sendCommand(nextRequestId(), "session_list", {
        includeArchived: store.state.includeArchived,
      });
      store.setSessions(list.sessions);
      store.selectSession(created.sessionId);
      setShowCreateForm(false);
      setNewSessionTitle("");
      await loadSessionFirstScreenAndSubscribe(created.sessionId);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setCreatingSession(false);
    }
  };

  const handleToggleArchiveSession = async (sessionId: string, archived: boolean) => {
    const t = transport();
    if (!t || !canWrite()) return;
    try {
      await t.sendCommand(nextRequestId(), "session_archive", { sessionId, archived });
      const list = await t.sendCommand(nextRequestId(), "session_list", {
        includeArchived: store.state.includeArchived,
      });
      store.setSessions(list.sessions);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleConfirmHardDelete = async () => {
    const t = transport();
    const targetId = deleteTargetId();
    if (!t || !targetId || !canWrite() || deletingSession()) return;
    setDeletingSession(true);
    try {
      await t.sendCommand(nextRequestId(), "session_delete_hard", { sessionId: targetId });
      if (store.state.selectedSessionId === targetId) {
        activeStream?.stop();
        activeStream = null;
      }
      store.removeSessionLocally(store.state.nodeId, targetId);
      setDeleteTargetId(null);
      if (store.state.selectedSessionId) {
        await loadSessionFirstScreenAndSubscribe(store.state.selectedSessionId);
      }
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setDeletingSession(false);
    }
  };

  const handleLoadOlderTurns = async () => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    const timeline = activeTimeline();
    if (!t || !sid || !timeline || timeline.mainNextCursorTurn === null || loadingOlder()) {
      return;
    }
    setLoadingOlder(true);
    try {
      const page = await t.sendCommand(nextRequestId(), "session_history_page", {
        sessionId: sid,
        generation: timeline.generation,
        subagentSessionId: null,
        direction: "backward_from_latest",
        cursorTurn: timeline.mainNextCursorTurn,
        turnsPerPage: 10,
      });
      store.mergeHistoryPage(store.state.nodeId, page);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingOlder(false);
    }
  };

  const handleExpandSubagent = async (subagentSessionId: string) => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    const timeline = activeTimeline();
    if (!t || !sid || !timeline) return;
    const page = await t.sendCommand(nextRequestId(), "session_history_page", {
      sessionId: sid,
      generation: timeline.generation,
      subagentSessionId,
      direction: "forward_from_first",
      cursorTurn: 0,
      turnsPerPage: 10,
    });
    store.mergeHistoryPage(store.state.nodeId, page);
  };

  const handleLoadMoreSubagent = async (subagentSessionId: string) => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    const timeline = activeTimeline();
    const sub = timeline?.subagentTimelines[subagentSessionId];
    if (!t || !sid || !timeline || !sub || sub.nextCursorTurn === null) return;
    const page = await t.sendCommand(nextRequestId(), "session_history_page", {
      sessionId: sid,
      generation: timeline.generation,
      subagentSessionId,
      direction: "forward_from_first",
      cursorTurn: sub.nextCursorTurn,
      turnsPerPage: 10,
    });
    store.mergeHistoryPage(store.state.nodeId, page);
  };

  const handleDecideApproval = async (
    approvalId: string,
    decision: PermissionDecisionInput,
  ) => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !canWrite()) return;
    await t.sendCommand(nextRequestId(), "approval_decide", {
      sessionId: sid,
      approvalId,
      decision,
    });
  };

  const handleFilesSelected = async (files: FileList | null) => {
    if (!files || !canWrite()) return;
    try {
      for (const file of Array.from(files)) {
        if (file.size > MAX_EPHEMERAL_BLOB_BYTES) {
          store.setStatusBanner(`附件 ${file.name} 超过 16 MiB 硬上限，已拦截上传`);
          continue;
        }
        blobCounter += 1;
        const blobId = makeSafeBlobId(blobCounter);
        const buf = new Uint8Array(await file.arrayBuffer());
        const staged = await bridge.stageEphemeralBlob({
          blobId,
          mediaType: file.type || "application/octet-stream",
          bytes: buf,
          ttlSeconds: 600,
        });
        store.addPendingAttachment({
          blobId: staged.blobId,
          name: file.name,
          mediaType: staged.mediaType,
          byteLen: staged.byteLen,
        });
      }
    } catch (err) {
      store.setStatusBanner(
        `附件暂存失败：${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      if (fileInputRef) {
        fileInputRef.value = "";
      }
    }
  };

  const handleRemoveAttachment = async (blobId: string) => {
    const t = transport();
    store.removePendingAttachment(blobId);
    if (!t || !canWrite()) return;
    try {
      await t.sendCommand(nextRequestId(), "blob_lease_release", { blobId });
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSendPrompt = async () => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    const text = draftText().trim();
    if (!t || !sid || !canWrite() || (!text && store.state.pendingAttachments.length === 0)) {
      return;
    }
    const attachmentBlobIds = store.state.pendingAttachments.map((a) => a.blobId);
    setDraftText("");
    store.clearPendingAttachments();
    try {
      await t.sendCommand(nextRequestId(), "session_prompt", {
        sessionId: sid,
        text: text || "[附件]",
        attachmentBlobIds,
      });
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancelRun = async () => {
    const t = transport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !canWrite()) return;
    try {
      await t.sendCommand(nextRequestId(), "session_cancel", { sessionId: sid });
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div class="desktop-shell" data-testid="desktop-shell">
      <header class="desktop-topbar" data-testid="topbar">
        <div class="wb-topbar-left">
          <span class="desktop-brand">Auriga Workbench</span>
          <span
            class="desktop-status-badge"
            data-testid="host-status-badge"
            data-state={store.state.connected ? "connected" : "disconnected"}
          >
            {store.state.connected
              ? `Connected (${store.state.grantedScope})`
              : `Disconnected: ${store.state.disconnectReason ?? "pending"}`}
          </span>
        </div>
        <div class="desktop-toolbar">
          <nav class="wb-nav-tabs" aria-label="工作台视图切换" data-testid="workbench-nav">
            <button
              type="button"
              class={
                activeView() === "chat"
                  ? "desktop-button desktop-button-primary tl-btn-compact"
                  : "desktop-button tl-btn-compact"
              }
              data-testid="nav-tab-chat"
              onClick={() => {
                setViewTouchedByUser(true);
                setActiveView("chat");
              }}
            >
              对话工作台
            </button>
            <Show when={canRead()}>
              <button
                type="button"
                class={
                  activeView() === "external"
                    ? "desktop-button desktop-button-primary tl-btn-compact"
                    : "desktop-button tl-btn-compact"
                }
                data-testid="nav-tab-external"
                onClick={() => {
                  setViewTouchedByUser(true);
                  setActiveView("external");
                }}
              >
                外部原生会话
              </button>
            </Show>
            <Show when={canManage()}>
              <button
                type="button"
                class={
                  activeView() === "ops"
                    ? "desktop-button desktop-button-primary tl-btn-compact"
                    : "desktop-button tl-btn-compact"
                }
                data-testid="nav-tab-ops"
                onClick={() => {
                  setViewTouchedByUser(true);
                  setActiveView("ops");
                }}
              >
                宿主运维
              </button>
            </Show>
          </nav>
          <PlatformSelect value={platform()} onChange={setPlatform} />
          <button
            type="button"
            class="desktop-button"
            data-testid="toggle-theme-btn"
            onClick={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
          >
            Theme: {theme()}
          </button>
        </div>
      </header>

      <Show when={!store.state.connected && store.state.disconnectReason !== null}>
        <div class="wb-error-banner wb-disconnect-banner" data-testid="host-disconnect-banner">
          <span>
            后台宿主连接已断开：{store.state.disconnectReason}
          </span>
          <button
            type="button"
            class="desktop-button desktop-button-primary tl-btn-compact"
            data-testid="reconnect-host-btn"
            disabled={reconnecting()}
            onClick={() => void handleReconnectHost()}
          >
            {reconnecting() ? "正在重新连接…" : "重新连接宿主"}
          </button>
        </div>
      </Show>

      <Show when={!canWrite()}>
        <div class="wb-readonly-banner wb-global-readonly" data-testid="readonly-scope-notice">
          当前授权范围（{store.state.grantedScope}）已禁用会话写入与审批交互
          {canManage() ? "（仅开放宿主运维管理）" : "（只读/受限模式）"}。
        </div>
      </Show>

      <Show when={store.state.statusBanner}>
        {(banner) => (
          <div class="wb-error-banner wb-global-readonly" data-testid="workbench-banner">
            <span>{banner()}</span>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              onClick={() => store.setStatusBanner(null)}
            >
              关闭
            </button>
          </div>
        )}
      </Show>

      <Show when={activeView() === "external" && canRead()}>
        <ExternalSessionsPanel
          transport={transport()}
          canWrite={canWrite()}
          presets={presets()}
          workspacePath={externalWorkspacePath()}
          harnessId={externalHarnessId()}
          nextRequestId={nextRequestId}
          onWorkspacePathChange={setExternalWorkspacePath}
          onHarnessIdChange={setExternalHarnessId}
          onRegisteredOpen={handleRegisteredExternalOpen}
          onReportBanner={(msg) => store.setStatusBanner(msg)}
        />
      </Show>

      <Show when={activeView() === "ops" && canManage()}>
        <HostOpsPanel
          transport={transport()}
          hostStatus={store.state.hostStatus}
          presets={presets()}
          nextRequestId={nextRequestId}
          queryCloseGuard={() => bridge.queryCloseGuard()}
          onUpdatePresets={handleUpdatePresets}
          onApplyPreset={handleApplyPreset}
          onHostStatusUpdated={(snap) => store.setHostStatus(snap)}
          onReportBanner={(msg) => store.setStatusBanner(msg)}
        />
      </Show>

      <Show when={activeView() === "chat"}>
        <div class="wb-workspace">
          <aside class="wb-sidebar" data-testid="session-sidebar">
            <div class="wb-sidebar-header">
              <span class="wb-sidebar-title">会话列表</span>
              <div class="wb-sidebar-actions">
                <Show when={canRead()}>
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact"
                    data-testid="toggle-archived-filter-btn"
                    onClick={() => void handleToggleArchivedFilter()}
                  >
                    {store.state.includeArchived ? "隐藏已归档" : "显示已归档"}
                  </button>
                </Show>
                <Show when={canWrite()}>
                  <button
                    type="button"
                    class="desktop-button desktop-button-primary tl-btn-compact"
                    data-testid="open-create-session-btn"
                    onClick={() => setShowCreateForm((v) => !v)}
                  >
                    {showCreateForm() ? "收起" : "+ 新建会话"}
                  </button>
                </Show>
              </div>
            </div>

          <Show when={canWrite() && showCreateForm()}>
            <div class="wb-create-form" data-testid="create-session-form">
              <input
                type="text"
                class="desktop-input"
                data-testid="create-workspace-input"
                placeholder="工作区目录路径"
                value={newWorkspacePath()}
                onInput={(e) => setNewWorkspacePath(e.currentTarget.value)}
              />
              <SelectField
                testId="create-harness-select"
                ariaLabel="选择 Harness"
                options={PRESET_HARNESS_OPTIONS}
                value={newHarnessSelect()}
                onChange={setNewHarnessSelect}
              />
              <Show when={newHarnessSelect() === "__custom__"}>
                <input
                  type="text"
                  class="desktop-input"
                  data-testid="create-custom-harness-input"
                  placeholder="输入自定义 Harness ID"
                  value={customHarnessId()}
                  onInput={(e) => setCustomHarnessId(e.currentTarget.value)}
                />
              </Show>
              <input
                type="text"
                class="desktop-input"
                data-testid="create-title-input"
                placeholder="可选会话标题"
                value={newSessionTitle()}
                onInput={(e) => setNewSessionTitle(e.currentTarget.value)}
              />
              <button
                type="button"
                class="desktop-button desktop-button-primary"
                data-testid="submit-create-session-btn"
                disabled={creatingSession()}
                onClick={() => void handleCreateSession()}
              >
                {creatingSession() ? "创建中…" : "确认创建"}
              </button>
            </div>
          </Show>

          <div class="wb-session-list scroll-region" data-testid="session-list">
            <For each={store.state.sessions}>
              {(sess) => (
                <div
                  class={
                    sess.sessionId === store.state.selectedSessionId
                      ? "wb-session-item wb-session-item-active"
                      : "wb-session-item"
                  }
                  data-testid={`session-item-${sess.sessionId}`}
                >
                  <button
                    type="button"
                    class="wb-session-select-btn"
                    data-testid={`session-select-${sess.sessionId}`}
                    onClick={() => handleSelectSession(sess.sessionId)}
                  >
                    <div class="wb-session-title">
                      {sess.title ?? sess.sessionId}
                    </div>
                    <div class="wb-session-meta">
                      <span>{sess.harnessId}</span>
                      <Show when={sess.isRunning}>
                        <span class="wb-pill wb-pill-run">运行中</span>
                      </Show>
                      <Show when={sess.queuedInputs > 0}>
                        <span
                          class="wb-pill wb-pill-queue"
                          data-testid={`session-queue-badge-${sess.sessionId}`}
                        >
                          排队 {sess.queuedInputs}
                        </span>
                      </Show>
                      <Show when={sess.pendingApprovals > 0}>
                        <span class="wb-pill wb-pill-warn">
                          审批 {sess.pendingApprovals}
                        </span>
                      </Show>
                      <Show when={sess.archived}>
                        <span class="wb-pill">已归档</span>
                      </Show>
                    </div>
                  </button>

                  <Show when={canWrite()}>
                    <div class="wb-session-item-actions">
                      <button
                        type="button"
                        class="desktop-button tl-btn-compact"
                        data-testid={`session-archive-btn-${sess.sessionId}`}
                        onClick={() =>
                          void handleToggleArchiveSession(sess.sessionId, !sess.archived)
                        }
                      >
                        {sess.archived ? "取消归档" : "归档"}
                      </button>
                      <button
                        type="button"
                        class="desktop-button desktop-button-danger tl-btn-compact"
                        data-testid={`session-delete-btn-${sess.sessionId}`}
                        onClick={() => setDeleteTargetId(sess.sessionId)}
                      >
                        彻底删除
                      </button>
                    </div>
                  </Show>
                </div>
              )}
            </For>
          </div>
        </aside>

        <main class="wb-main">
          <div class="wb-session-header" data-testid="active-session-header">
            <div class="wb-session-header-title">
              <strong>
                {selectedSummary()?.title ?? store.state.selectedSessionId ?? "未选择会话"}
              </strong>
              <span class="tl-meta-muted">
                {selectedSummary()
                  ? `${selectedSummary()?.workspacePath} · ${selectedSummary()?.harnessId}`
                  : ""}
              </span>
            </div>
            <Show when={selectedSummary()?.isRunning}>
              <span class="wb-pill wb-pill-run" data-testid="active-running-indicator">
                运行中 · 排队 {selectedSummary()?.queuedInputs ?? 0}
              </span>
            </Show>
          </div>

          <section
            class="wb-timeline-region scroll-region"
            data-testid="timeline-scroll-region"
          >
            <Show
              when={
                activeTimeline()?.mainNextCursorTurn !== null &&
                activeTimeline()?.mainNextCursorTurn !== undefined
              }
            >
              <div class="wb-load-older-row">
                <button
                  type="button"
                  class="desktop-button tl-btn-compact"
                  data-testid="load-older-turns-btn"
                  disabled={loadingOlder()}
                  onClick={() => void handleLoadOlderTurns()}
                >
                  {loadingOlder() ? "加载更早轮次中…" : "加载更早轮次"}
                </button>
              </div>
            </Show>

            <Show when={store.state.loadingHistory && (activeTimeline()?.mainItems.length ?? 0) === 0}>
              <div class="tl-meta-muted">正在加载会话历史快照…</div>
            </Show>

            <Show when={activeTimeline()}>
              {(tl) => (
                <TimelineView
                  items={tl().mainItems}
                  subagentTimelines={tl().subagentTimelines}
                  canInteract={canWrite()}
                  loadBlobRange={(blobId, start, endInclusive) =>
                    bridge.loadBlobRange(store.state.nodeId, blobId, start, endInclusive)
                  }
                  onDecideApproval={handleDecideApproval}
                  onExpandSubagent={handleExpandSubagent}
                  onLoadMoreSubagent={handleLoadMoreSubagent}
                  onInspectRaw={(item) => setInspectedItem(item)}
                />
              )}
            </Show>
          </section>

          <Show when={canWrite() && hasSelectedSession()}>
            <footer class="wb-composer" data-testid="workbench-composer">
              <Show when={store.state.pendingAttachments.length > 0}>
                <div class="wb-attachment-row" data-testid="attachment-chips">
                  <For each={store.state.pendingAttachments}>
                    {(chip) => (
                      <span
                        class="wb-attachment-chip"
                        data-testid={`attachment-chip-${chip.blobId}`}
                      >
                        <span>
                          {chip.name} ({chip.byteLen} B)
                        </span>
                        <button
                          type="button"
                          class="wb-chip-remove"
                          data-testid={`attachment-remove-${chip.blobId}`}
                          aria-label={`移除附件 ${chip.name}`}
                          onClick={() => void handleRemoveAttachment(chip.blobId)}
                        >
                          ×
                        </button>
                      </span>
                    )}
                  </For>
                </div>
              </Show>

              <div class="wb-composer-row">
                <input
                  ref={fileInputRef}
                  type="file"
                  class="wb-file-input-hidden"
                  data-testid="workbench-file-input"
                  onChange={(e) => void handleFilesSelected(e.currentTarget.files)}
                />
                <button
                  type="button"
                  class="desktop-button"
                  data-testid="attach-file-btn"
                  onClick={() => fileInputRef?.click()}
                >
                  附加文件
                </button>
                <input
                  type="text"
                  class="desktop-input"
                  data-testid="workbench-prompt-input"
                  placeholder="输入提示词（运行中自动入队，绝不顶号）…"
                  value={draftText()}
                  onInput={(e) => setDraftText(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey) {
                      e.preventDefault();
                      void handleSendPrompt();
                    }
                  }}
                />
                <button
                  type="button"
                  class="desktop-button desktop-button-primary"
                  data-testid="workbench-send-btn"
                  onClick={() => void handleSendPrompt()}
                >
                  {selectedSummary()?.isRunning ? "入队发送" : "发送"}
                </button>
                <Show when={selectedSummary()?.isRunning}>
                  <button
                    type="button"
                    class="desktop-button desktop-button-danger"
                    data-testid="workbench-cancel-run-btn"
                    onClick={() => void handleCancelRun()}
                  >
                    取消运行
                  </button>
                </Show>
              </div>
            </footer>
          </Show>
        </main>
      </div>
      </Show>

      <ConfirmDialog
        open={deleteTargetId() !== null}
        testId="hard-delete-confirm-dialog"
        title="彻底硬删除会话"
        description={`确定彻底删除会话 ${deleteTargetId() ?? ""}？此操作将级联清理本地历史快照与临时附件且不可恢复。`}
        confirmLabel={deletingSession() ? "删除中…" : "确认彻底删除"}
        cancelLabel="取消"
        danger={true}
        busy={deletingSession()}
        onCancel={() => setDeleteTargetId(null)}
        onConfirm={() => void handleConfirmHardDelete()}
      />

      <ConfirmDialog
        open={closeGuardSummary() !== null}
        testId="close-guard-confirm-dialog"
        title="后台仍有活跃任务或待决审批"
        description={`当前存在 ${closeGuardSummary()?.activeRuns ?? 0} 个运行中任务、${closeGuardSummary()?.pendingApprovals ?? 0} 项待决审批。确认关闭窗口后，后台宿主与活跃任务将继续在后台运行。`}
        confirmLabel={confirmingClose() ? "正在关闭…" : "仍要关闭窗口"}
        cancelLabel="取消"
        danger={false}
        busy={confirmingClose()}
        onCancel={() => setCloseGuardSummary(null)}
        onConfirm={() => void handleConfirmCloseWindow()}
      />

      <RawInspectorDrawer
        open={inspectedItem() !== null}
        item={inspectedItem()}
        onClose={() => setInspectedItem(null)}
      />
    </div>
  );
}
