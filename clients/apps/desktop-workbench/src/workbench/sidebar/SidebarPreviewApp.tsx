/**
 * F-03 独立预览与 Playwright 双内核验收壳（`/?sidebar-preview=1`）。
 *
 * 组合 `F-01` `WorkbenchShell` + `F-02` `createWorkbenchStore` & `createMockWorkbenchTransport`
 * + `F-03` `WorkbenchSidebar` & 四类受控弹窗，零触碰旧 `DesktopWorkbenchApp.tsx`。
 */

import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type {
  ExternalNativeSessionSummary,
  ExternalSessionsListResult,
  HarnessCapabilities,
  HarnessRuntimeConfigItem,
  SessionSummary,
  TimelineGenerationToken,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { createDesktopHello } from "../shell.js";
import { detectBrowserDefaultPlatform, type RemoteNodeSnapshot } from "../platform-port.js";
import { WorkbenchShell } from "../layout/WorkbenchShell.js";
import {
  createMockWorkbenchTransport,
  parseMockScopeFromSearch,
} from "../mock-transport.js";
import { createWorkbenchStore } from "../workbench-store.js";
import {
  ArchiveDeleteSessionModal,
  ForkSessionModal,
  NewSessionModal,
  RenameSessionModal,
  type ArchiveDeleteModalMode,
  type ForkSessionSubmitPayload,
  type NewSessionSubmitParams,
} from "../modals/index.js";
import {
  SidebarActivityBar,
  WorkbenchSidebar,
  buildSidebarPriorityModel,
  loadPersistedSidebarViewMode,
  savePersistedSidebarViewMode,
  type SidebarViewMode,
} from "./index.js";

export interface SidebarPreviewTestHandle {
  getSettingsOpenCount(): number;
  getEnvSettingsTargetNodeId(): string | null;
  getProbedNodeIds(): readonly string[];
  setExternalListDelayMs(delayMs: number): void;
  setNodeOnline(nodeId: string, connected: boolean): void;
  triggerBackgroundSessionsRefresh(): void;
  getStoreSnapshot(): {
    readonly activeNodeId: string;
    readonly selectedSessionId: string | null;
    readonly sessionIds: readonly string[];
    readonly externalPreviewThread: {
      readonly key: string;
      readonly nativeSessionId: string;
      readonly truncated: boolean;
      readonly itemsCount: number;
    } | null;
  };
}

declare global {
  interface Window {
    __aurigaSidebarPreview?: SidebarPreviewTestHandle;
  }
}

const GEN_PREVIEW = "gen-sb-1" as TimelineGenerationToken;

function buildMockCapabilities(harnessId: string): HarnessCapabilities {
  const isCodex = harnessId === "codex";
  return {
    driverTrack: isCodex ? "native" : "standard_acp",
    supportsEffort: true,
    supportedEfforts: ["low", "medium", "high"],
    supportsSteer: isCodex,
    supportsFork: isCodex,
    supportsRevert: isCodex,
    supportsReview: isCodex,
    supportsStructuredDiff: true,
    supportsUsageTelemetry: true,
    supportsInteractiveApproval: true,
    supportsElicitation: true,
    supportsNativeResume: true,
    supportsExternalSessions: isCodex || harnessId === "agy",
    supportsExternalPreview: isCodex || harnessId === "agy",
    supportsImageAttachments: isCodex,
    models: [],
    permissionModes: [],
    defaultModel: null,
    defaultPermissionMode: null,
    optionDescriptors: [],
  };
}

export function SidebarPreviewApp() {
  const scope =
    typeof window !== "undefined"
      ? parseMockScopeFromSearch(window.location.search)
      : "local_owner";
  const mock = createMockWorkbenchTransport(scope);
  const store = createWorkbenchStore();
  const [platform] = createSignal(detectBrowserDefaultPlatform());
  const [reqSeq, setReqSeq] = createSignal(0);
  const nextReqId = () => {
    const next = reqSeq() + 1;
    setReqSeq(next);
    return `sb-req-${next}`;
  };

  const storagePort = typeof window !== "undefined" ? window.localStorage : null;
  const [leftOpen, setLeftOpen] = createSignal(
    typeof window !== "undefined" ? window.innerWidth >= 768 : true,
  );
  store.setSidebarViewMode(loadPersistedSidebarViewMode(storagePort));

  const sidebarStats = createMemo(() =>
    buildSidebarPriorityModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "all",
      nodeScope: store.state.sidebarNodeScope,
      collapsedSections: {},
    }),
  );

  const handleSelectViewMode = (mode: SidebarViewMode) => {
    store.setSidebarViewMode(mode);
    const nodeId = store.state.localNodeId;
    if (mode === "archived" && nodeId) {
      void mock.transport.sendCommand(nextReqId(), "session_list", { includeArchived: true })
        .then(({ sessions }) => {
          const active = store.state.nodesById[nodeId]?.sessions.filter(s => !s.archived) ?? [];
          const ids = new Set(active.map(s => s.sessionId));
          store.setSessions([...active, ...sessions.filter(s => s.archived && !ids.has(s.sessionId))], nodeId);
        })
        .catch(() => store.setStatusBanner("读取归档会话失败"));
    }
    if (mode === "hierarchy" || mode === "priority") {
      savePersistedSidebarViewMode(storagePort, mode);
    }
  };

  // 弹窗受控状态
  const [renameTarget, setRenameTarget] = createSignal<{
    readonly nodeId: string;
    readonly session: SessionSummary;
  } | null>(null);
  const [newModalState, setNewModalState] = createSignal<{
    readonly open: boolean;
    readonly initialNodeId: string | null;
    readonly initialDir: string | null;
  }>({ open: false, initialNodeId: null, initialDir: null });
  const [forkTarget, setForkTarget] = createSignal<{
    readonly nodeId: string;
    readonly session: SessionSummary;
  } | null>(null);
  const [archiveTarget, setArchiveTarget] = createSignal<{
    readonly mode: ArchiveDeleteModalMode;
    readonly nodeId: string;
    readonly session: SessionSummary;
  } | null>(null);
  const [modalBusy, setModalBusy] = createSignal(false);

  // 外部接管与可观测测试钩子
  const [adoptInputText, setAdoptInputText] = createSignal("");
  const [adoptedNativeIds, setAdoptedNativeIds] = createSignal<Set<string>>(new Set());
  const [probingNodeIds, setProbingNodeIds] = createSignal<Set<string>>(new Set());
  const [harnessConfigsByNode, setHarnessConfigsByNode] = createSignal<
    Record<string, readonly HarnessRuntimeConfigItem[]>
  >({});
  const [settingsOpenCount, setSettingsOpenCount] = createSignal(0);
  const [envSettingsNodeId, setEnvSettingsNodeId] = createSignal<string | null>(null);
  const [actionMessage, setActionMessage] = createSignal<string | null>(null);
  const probedNodeLog: string[] = [];
  let externalListDelayMs = 0;

  let unsubSessionsWatch: (() => void) | null = null;

  onMount(async () => {
    const welcome = await mock.transport.handshake(createDesktopHello("0.1.0"));
    const localNodeId = welcome.nodeId;
    store.setConnected(localNodeId, welcome.grantedScope);

    // 构造多目录同名碰撞 + 超 3 条折叠 + Worktree 会话夹具
    const seededSessions: SessionSummary[] = [
      {
        sessionId: "sess-alpha",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "codex",
        title: "Alpha 工作台集成会话",
        generation: GEN_PREVIEW,
        isRunning: false,
        pendingApprovals: 1,
        queuedInputs: 0,
        archived: false,
        capabilities: buildMockCapabilities("codex"),
        model: "gpt-5-codex",
        permissionMode: "workspace-write",
        gitBranch: "feat/sidebar-tree",
        isWorktree: true,
        worktreePath: "D:/Workspace/Auriga.wt/sidebar-tree",
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-run-1",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "codex",
        title: "Beta 实时运行会话",
        generation: GEN_PREVIEW,
        isRunning: true,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: buildMockCapabilities("codex"),
        model: "gpt-5-codex",
        permissionMode: "workspace-write",
        gitBranch: "feat/streaming",
        isWorktree: false,
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-done-1",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "agy",
        title: "Gamma 已完成会话",
        generation: GEN_PREVIEW,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: buildMockCapabilities("agy"),
        model: null,
        permissionMode: null,
        gitBranch: "main",
        isWorktree: false,
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-done-2",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "pi",
        title: "Delta 历史会话 4",
        generation: GEN_PREVIEW,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: buildMockCapabilities("pi"),
        model: null,
        permissionMode: null,
        gitBranch: "docs/spec",
        isWorktree: false,
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-sandbox-1",
        workspacePath: "D:/Sandbox/Auriga",
        harnessId: "codex",
        title: "Sandbox 同名目录对照",
        generation: GEN_PREVIEW,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: false,
        capabilities: buildMockCapabilities("codex"),
        model: "gpt-5-codex",
        permissionMode: "workspace-write",
        gitBranch: "chore/sandbox",
        isWorktree: false,
        worktreeCleaned: false,
      },
      {
        sessionId: "sess-archived",
        workspacePath: "D:/Workspace/Auriga",
        harnessId: "codex",
        title: "已归档历史会话",
        generation: GEN_PREVIEW,
        isRunning: false,
        pendingApprovals: 0,
        queuedInputs: 0,
        archived: true,
        capabilities: buildMockCapabilities("codex"),
        model: null,
        permissionMode: null,
        gitBranch: "legacy/old",
        isWorktree: false,
        worktreeCleaned: false,
      },
    ];
    mock.host.setSessionsSummary(seededSessions);

    // 同时挂载一个离线远程节点用于验证断连探针与新建强拦截
    const offlineSnap: RemoteNodeSnapshot = {
      nodeId: "remote-offline",
      label: "离线构建机",
      url: "https://10.0.0.12:48443",
      spkiSha256: "a".repeat(64),
      spkiGroupedFingerprint: "aaaa aaaa",
      status: "disconnected",
      disconnectCategory: "network_unreachable",
      errorMessage: "network_unreachable: 连接超时",
      grantedScope: "remote_client",
      acceptedFeatures: ["sessions_summary"],
      addedAtMs: Date.now(),
      autoReconnectAttempts: 1,
      connectionGeneration: 1,
      pingSentCount: 0,
    };
    store.upsertRemoteNodeSnapshot(offlineSnap);
    store.setSessions(
      [
        {
          sessionId: "sess-offline-1",
          workspacePath: "/srv/builds/Auriga",
          harnessId: "codex",
          title: "远端离线排查会话",
          generation: GEN_PREVIEW,
          isRunning: false,
          pendingApprovals: 0,
          queuedInputs: 0,
          archived: false,
          capabilities: buildMockCapabilities("codex"),
          model: null,
          permissionMode: null,
          gitBranch: "main",
          isWorktree: false,
          worktreeCleaned: false,
        },
      ],
      "remote-offline",
    );

    unsubSessionsWatch = mock.transport.subscribeWatch("sessions_summary", (update) => {
      store.setSessions(update.state, localNodeId);
    });
    const harnessCfgRes = await mock.transport.sendCommand(
      nextReqId(),
      "harness_config_list",
      {},
    );
    setHarnessConfigsByNode({
      [localNodeId]: harnessCfgRes.harnesses,
      "remote-offline": harnessCfgRes.harnesses,
    });
    store.setSessions(seededSessions, localNodeId);
    store.selectNodeAndSession(localNodeId, "sess-alpha");
  });

  onCleanup(() => {
    unsubSessionsWatch?.();
    mock.transport.dispose();
  });

  const activeRegularSession = createMemo<SessionSummary | null>(() => {
    const nid = store.state.activeNodeId;
    const sid = store.state.selectedSessionId;
    if (!nid || !sid) {
      return null;
    }
    return store.state.nodesById[nid]?.sessions.find((s) => s.sessionId === sid) ?? null;
  });

  const handleListExternalSessions = async (
    _nodeId: string,
    workspacePath: string,
    harnessId: string,
    cursor: string | null,
  ): Promise<ExternalSessionsListResult> => {
    const currentDelay = externalListDelayMs;
    if (currentDelay > 0) {
      await new Promise((resolve) => setTimeout(resolve, currentDelay));
    }
    return mock.transport.sendCommand(nextReqId(), "external_sessions_list", {
      workspacePath,
      harnessId,
      cursor,
    });
  };

  const handlePreviewExternalSession = async (
    nodeId: string,
    workspacePath: string,
    item: ExternalNativeSessionSummary,
  ) => {
    const res = await mock.transport.sendCommand(nextReqId(), "external_session_preview", {
      workspacePath,
      harnessId: item.harnessId,
      nativeSessionId: item.nativeSessionId,
    });
    store.openExternalPreviewThread({
      nodeId,
      harnessId: item.harnessId,
      nativeSessionId: item.nativeSessionId,
      workspacePath,
      title: item.title ?? item.nativeSessionId,
      items: res.items,
      truncated: res.truncated,
    });
  };

  const handleAdoptExternalPreview = async (promptTextOrNull: string | null) => {
    const preview = store.state.externalPreviewThread;
    if (!preview) {
      return;
    }
    const res = await mock.transport.sendCommand(nextReqId(), "external_session_prompt", {
      workspacePath: preview.workspacePath,
      harnessId: preview.harnessId,
      nativeSessionId: preview.nativeSessionId,
      title: preview.title,
      text: promptTextOrNull,
      attachmentBlobIds: [],
    });
    setAdoptedNativeIds((prev) => {
      const next = new Set(prev);
      next.add(preview.nativeSessionId);
      return next;
    });
    setAdoptInputText("");
    store.adoptExternalPreviewThread(res.sessionId);
    setActionMessage(
      promptTextOrNull
        ? `已发送首条消息并接管外部会话：${res.sessionId}`
        : `已登记并接管外部会话：${res.sessionId}`,
    );
  };

  const handleProbeNode = async (nodeId: string) => {
    probedNodeLog.push(nodeId);
    setProbingNodeIds((prev) => {
      const next = new Set(prev);
      next.add(nodeId);
      return next;
    });
    await new Promise((resolve) => setTimeout(resolve, 60));
    setProbingNodeIds((prev) => {
      const next = new Set(prev);
      next.delete(nodeId);
      return next;
    });
    setActionMessage(`已向节点 ${nodeId} 发送重连探针`);
  };

  const handleRenameConfirm = async (
    _nid: string,
    sessionId: string,
    title: string | null,
  ) => {
    setModalBusy(true);
    try {
      await mock.transport.sendCommand(nextReqId(), "session_rename", {
        sessionId,
        title,
      });
      setRenameTarget(null);
    } finally {
      setModalBusy(false);
    }
  };

  const handleNewSessionSubmit = async (params: NewSessionSubmitParams) => {
    setModalBusy(true);
    try {
      const created = await mock.transport.sendCommand(nextReqId(), "session_create", {
        workspacePath: params.workspacePath,
        harnessId: params.harnessId,
        title: params.title,
        useWorktree: params.useWorktree,
        baseBranch: params.baseBranch,
        newBranch: params.newBranch,
      });
      setNewModalState({
        open: false,
        initialNodeId: null,
        initialDir: null,
      });
      store.selectNodeAndSession(params.nodeId, created.sessionId);
    } finally {
      setModalBusy(false);
    }
  };

  const handleForkSubmit = async (payload: ForkSessionSubmitPayload) => {
    setModalBusy(true);
    try {
      if (payload.kind === "native_fork") {
        const forked = await mock.transport.sendCommand(nextReqId(), "session_fork", {
          sessionId: payload.sourceSessionId,
          useWorktree: true,
          baseBranch: payload.baseBranch,
          newBranch: payload.newBranch,
        });
        setForkTarget(null);
        store.selectNodeAndSession(payload.nodeId, forked.forkedSessionId);
        return;
      }
      const created = await mock.transport.sendCommand(nextReqId(), "session_create", {
        workspacePath: payload.workspacePath,
        harnessId: payload.harnessId,
        title: payload.title,
        useWorktree: true,
        baseBranch: payload.baseBranch,
        newBranch: payload.newBranch,
      });
      setForkTarget(null);
      store.selectNodeAndSession(payload.nodeId, created.sessionId);
    } finally {
      setModalBusy(false);
    }
  };

  const handleArchiveDeleteConfirm = async (params: {
    readonly mode: ArchiveDeleteModalMode;
    readonly nodeId: string;
    readonly sessionId: string;
    readonly cleanupWorktree: boolean;
  }) => {
    setModalBusy(true);
    try {
      if (params.mode === "archive") {
        await mock.transport.sendCommand(nextReqId(), "session_archive", {
          sessionId: params.sessionId,
          archived: true,
          cleanupWorktree: params.cleanupWorktree,
        });
      } else {
        await mock.transport.sendCommand(nextReqId(), "session_delete_hard", {
          sessionId: params.sessionId,
          cleanupWorktree: params.cleanupWorktree,
        });
      }
      setArchiveTarget(null);
    } finally {
      setModalBusy(false);
    }
  };

  if (typeof window !== "undefined") {
    window.__aurigaSidebarPreview = {
      getSettingsOpenCount: () => settingsOpenCount(),
      getEnvSettingsTargetNodeId: () => envSettingsNodeId(),
      getProbedNodeIds: () => [...probedNodeLog],
      setExternalListDelayMs: (ms) => {
        externalListDelayMs = Math.max(0, ms);
      },
      setNodeOnline: (nodeId, connected) => {
        const existing = store.state.nodesById[nodeId];
        if (!existing) {
          return;
        }
        store.upsertRemoteNodeSnapshot({
          nodeId,
          label: existing.label,
          url: existing.url,
          spkiSha256: "a".repeat(64),
          spkiGroupedFingerprint: existing.spkiGroupedFingerprint,
          status: connected ? "connected" : "disconnected",
          disconnectCategory: connected ? null : "network_unreachable",
          errorMessage: connected ? null : "network_unreachable: 离线",
          grantedScope: existing.grantedScope,
          acceptedFeatures: existing.acceptedFeatures,
          addedAtMs: Date.now(),
          autoReconnectAttempts: 0,
          connectionGeneration: 2,
          pingSentCount: 0,
        });
      },
      triggerBackgroundSessionsRefresh: () => {
        const localId = store.state.localNodeId ?? "auriga-preview";
        const currentSessions = store.state.nodesById[localId]?.sessions ?? [];
        mock.host.setSessionsSummary(
          currentSessions.map((s) => ({
            ...s,
            capabilities: {
              ...s.capabilities,
              supportedEfforts: [...s.capabilities.supportedEfforts],
              models: [...s.capabilities.models],
              permissionModes: [...s.capabilities.permissionModes],
            },
          })),
        );
      },
      getStoreSnapshot: () => ({
        activeNodeId: store.state.activeNodeId,
        selectedSessionId: store.state.selectedSessionId,
        sessionIds: store.state.sessions.map((s) => s.sessionId),
        externalPreviewThread: store.state.externalPreviewThread
          ? {
              key: store.state.externalPreviewThread.key,
              nativeSessionId: store.state.externalPreviewThread.nativeSessionId,
              truncated: store.state.externalPreviewThread.truncated,
              itemsCount: store.state.externalPreviewThread.items.length,
            }
          : null,
      }),
    };
  }

  return (
    <WorkbenchShell
      platform={platform()}
      theme="obsidian"
      grantedScope={store.state.grantedScope}
      hasRightPanel={false}
      leftOpen={leftOpen()}
      onLeftOpenChange={setLeftOpen}
      activityBar={
        <SidebarActivityBar
          viewMode={store.state.sidebarViewMode}
          attentionCount={sidebarStats().attentionCount}
          archivedCount={sidebarStats().counts.archived}
          onSelectViewMode={handleSelectViewMode}
          onEnsureSidebarOpen={() => setLeftOpen(true)}
        />
      }
      sidebar={
        <WorkbenchSidebar
          nodeOrder={store.state.nodeOrder}
          nodesById={store.state.nodesById}
          activeNodeId={store.state.activeNodeId}
          selectedSessionId={store.state.selectedSessionId}
          externalPreviewThread={store.state.externalPreviewThread}
          timelinesByKey={store.state.timelinesByKey}
          statusFilter={store.state.sidebarStatusFilter}
          nodeScope={store.state.sidebarNodeScope}
          viewMode={store.state.sidebarViewMode}
          probingNodeIds={probingNodeIds()}
          harnessConfigsByNode={harnessConfigsByNode()}
          adoptedNativeIds={adoptedNativeIds()}
          onSelectNodeScope={(nextScope) =>
            store.applySidebarFilter(undefined, nextScope)
          }
          onSelectStatusFilter={(nextFilter) =>
            store.applySidebarFilter(nextFilter, undefined)
          }
          onSelectViewMode={handleSelectViewMode}
          onSelectSession={(nid, sid) => store.selectNodeAndSession(nid, sid)}
          onProbeNode={handleProbeNode}
          onRequestNewSession={(presetNodeId, presetDir) =>
            setNewModalState({
              open: true,
              initialNodeId: presetNodeId ?? null,
              initialDir: presetDir ?? null,
            })
          }
          onRequestRenameSession={(nid, sess) =>
            setRenameTarget({ nodeId: nid, session: sess })
          }
          onRequestForkSession={(nid, sess) => {
            if (store.state.externalPreviewThread) {
              store.clearExternalPreviewThread();
            }
            setForkTarget({ nodeId: nid, session: sess });
          }}
          onRequestArchiveSession={(nid, sess) =>
            setArchiveTarget({ mode: "archive", nodeId: nid, session: sess })
          }
          onRequestUnarchiveSession={(nid, sess) => {
            void mock.transport.sendCommand(nextReqId(), "session_archive", {
              sessionId: sess.sessionId,
              archived: false,
              cleanupWorktree: false,
            });
            setActionMessage(`已取消归档（节点 ${nid}）：${sess.sessionId}`);
          }}
          onRequestDeleteHardSession={(nid, sess) =>
            setArchiveTarget({ mode: "delete_hard", nodeId: nid, session: sess })
          }
          onListExternalSessions={handleListExternalSessions}
          onPreviewExternalSession={handlePreviewExternalSession}
          onOpenSettings={() => {
            setSettingsOpenCount((c) => c + 1);
            setActionMessage(`已请求打开设置中心（第 ${settingsOpenCount()} 次）`);
          }}
        />
      }
      main={
        <div class="aw-sidebar-preview-main scroll-region" data-testid="sidebar-preview-main">
          <Show when={actionMessage()}>
            {(msg) => (
              <div class="aw-modal-alert" data-testid="sidebar-preview-status">
                <span>{msg()}</span>
              </div>
            )}
          </Show>

          <Show
            when={store.state.externalPreviewThread}
            fallback={
              <Show
                when={activeRegularSession()}
                fallback={
                  <div class="aw-preview-card" data-testid="sidebar-preview-empty-main">
                    <strong>当前筛选下未选中会话</strong>
                  </div>
                }
              >
                {(sess) => (
                  <div class="aw-preview-card" data-testid="sidebar-preview-session-card">
                    <div class="aw-modal-summary-row">
                      <strong data-testid="preview-active-session-title">
                        {sess().title?.trim() || "未命名会话"}
                      </strong>
                      <span class="aw-modal-badge">{sess().harnessId}</span>
                    </div>
                    <div class="aw-modal-hint">
                      节点：{store.state.activeNodeId} · 目录：{sess().workspacePath} · 分支：
                      {sess().gitBranch ?? "main"}
                    </div>
                  </div>
                )}
              </Show>
            }
          >
            {(ext) => (
              <div class="aw-preview-card" data-testid="external-preview-thread-card">
                <div class="aw-modal-summary-row">
                  <strong data-testid="external-preview-title">
                    {ext().title ?? ext().nativeSessionId}
                  </strong>
                  <span class="aw-ext-readonly-badge">只读外部预览（零落库）</span>
                </div>

                <Show when={ext().truncated}>
                  <div class="aw-modal-alert is-warn" data-testid="external-preview-truncated">
                    <div class="aw-modal-alert-main">
                      <Icon name="info" size={14} />
                      <span>早期历史较长，已截断仅显示最近只读摘要。</span>
                    </div>
                  </div>
                </Show>

                <div class="aw-preview-list" data-testid="external-preview-items">
                  <For each={ext().items}>
                    {(item) => <div class="aw-preview-item">{item.text}</div>}
                  </For>
                </div>

                <div class="aw-preview-adopt-bar">
                  <button
                    type="button"
                    class="aw-modal-btn is-primary"
                    data-testid="external-adopt-only-btn"
                    onClick={() => {
                      void handleAdoptExternalPreview(null);
                    }}
                  >
                    登记并接管
                  </button>
                  <button
                    type="button"
                    class="aw-modal-btn"
                    data-testid="external-preview-fork-locked-btn"
                    onClick={() =>
                      setActionMessage("外部只读预览未接管前禁止直接 Fork")
                    }
                  >
                    <Icon name="lock" size={12} />
                    <span>Fork 已锁定</span>
                  </button>
                  <button
                    type="button"
                    class="aw-modal-btn"
                    data-testid="external-preview-close-btn"
                    onClick={() => store.clearExternalPreviewThread()}
                  >
                    退出只读预览
                  </button>
                </div>

                <div class="aw-preview-adopt-bar">
                  <input
                    type="text"
                    class="aw-modal-input"
                    data-testid="external-adopt-prompt-input"
                    placeholder="输入首条续聊消息直接接管…"
                    value={adoptInputText()}
                    onInput={(e) => setAdoptInputText(e.currentTarget.value)}
                  />
                  <button
                    type="button"
                    class="aw-modal-btn is-primary"
                    data-testid="external-adopt-send-btn"
                    disabled={adoptInputText().trim().length === 0}
                    onClick={() => {
                      const text = adoptInputText().trim();
                      if (text) {
                        void handleAdoptExternalPreview(text);
                      }
                    }}
                  >
                    直接发消息接管
                  </button>
                </div>
              </div>
            )}
          </Show>
        </div>
      }
      modals={
        <>
          <RenameSessionModal
            open={renameTarget() !== null}
            nodeId={renameTarget()?.nodeId ?? null}
            session={renameTarget()?.session ?? null}
            busy={modalBusy()}
            onClose={() => setRenameTarget(null)}
            onConfirm={(nid, sessionId, title) => {
              void handleRenameConfirm(nid, sessionId, title);
            }}
          />

          <NewSessionModal
            open={newModalState().open}
            nodeOrder={store.state.nodeOrder}
            nodesById={store.state.nodesById}
            initialNodeId={newModalState().initialNodeId}
            initialWorkspacePath={newModalState().initialDir}
            harnessConfigsByNode={harnessConfigsByNode()}
            busy={modalBusy()}
            onClose={() =>
              setNewModalState({ open: false, initialNodeId: null, initialDir: null })
            }
            onOpenEnvironmentSettings={(nodeId) => {
              setEnvSettingsNodeId(nodeId);
              setSettingsOpenCount((c) => c + 1);
              setActionMessage(`前往环境设置：${nodeId}`);
            }}
            onListDirectories={(_nodeId, path) =>
              mock.transport.sendCommand(nextReqId(), "host_list_directories", { path })
            }
            onCreateDirectory={(_nodeId, parentPath, name) =>
              mock.transport.sendCommand(nextReqId(), "host_create_directory", {
                parentPath,
                name,
              })
            }
            onSubmit={(params) => {
              void handleNewSessionSubmit(params);
            }}
          />

          <ForkSessionModal
            open={forkTarget() !== null}
            nodeId={forkTarget()?.nodeId ?? null}
            sourceSession={forkTarget()?.session ?? null}
            nodesById={store.state.nodesById}
            harnessConfigsByNode={harnessConfigsByNode()}
            isExternalPreviewLocked={store.state.externalPreviewThread !== null}
            busy={modalBusy()}
            onClose={() => setForkTarget(null)}
            onProbeNode={handleProbeNode}
            onSubmit={(payload) => {
              void handleForkSubmit(payload);
            }}
          />

          <ArchiveDeleteSessionModal
            open={archiveTarget() !== null}
            mode={archiveTarget()?.mode ?? "archive"}
            nodeId={archiveTarget()?.nodeId ?? null}
            session={archiveTarget()?.session ?? null}
            nodesById={store.state.nodesById}
            busy={modalBusy()}
            onClose={() => setArchiveTarget(null)}
            onConfirm={(params) => {
              void handleArchiveDeleteConfirm(params);
            }}
          />
        </>
      }
    />
  );
}
