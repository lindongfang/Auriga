/**
 * Auriga 核心多栏会话桌面工作台（M3-2）。
 *
 * 严格遵循：
 * - 单向分层：`styles -> components -> workbench`；
 * - 全量受控渲染（零 `innerHTML`、零原生 `<select>`）；
 * - `createStore` 路径级细粒度更新，确保高频流式输出下输入框焦点零丢失；
 * - 按 `WelcomeFrame.grantedScope` 精准裁剪写入口与审批按钮。
 */

import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  untrack,
} from "solid-js";
import {
  FrameSessionTransport,
  createStreamWithRecovery,
  makeSessionKey,
  type AccessScope,
  type HarnessRuntimeConfigItem,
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
import { NodeStoragePanel } from "./NodeStoragePanel.js";
import { RemotePairingModal } from "./RemotePairingModal.js";
import { StartupModeDialog } from "./StartupModeDialog.js";
import { formatDisconnectCategoryLabel } from "./pairing-helpers.js";
import { canAccessNodeStorage, summarizeSoftWarnings } from "./storage-helpers.js";
import {
  DEFAULT_PREWARM_COOLDOWN_MS,
  buildPrewarmScopeKey,
  loadWorkspacePresets,
  saveWorkspacePresets,
  shouldTriggerSessionPrewarm,
  type SessionPrewarmTrigger,
  type WorkspacePreset,
} from "./ops-helpers.js";
import {
  MAX_EPHEMERAL_BLOB_BYTES,
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
  isDesktopTauriRuntime,
  type CloseGuardSummary,
  type DesktopBootstrapState,
  type RemoteNodeSnapshot,
} from "./platform-port.js";
import {
  createMockWorkbenchTransport,
  parseMockBootOptionsFromSearch,
  parseMockScopeFromSearch,
} from "./mock-transport.js";
import {
  bootstrapStateToWelcome,
  createTauriFrameTransport,
  createTauriRemoteNodeChannel,
} from "./tauri-transport.js";
import {
  canManageHost,
  canReadSessions,
  canWriteSessions,
  createWorkbenchStore,
} from "./workbench-store.js";

type WorkbenchView = "chat" | "external" | "ops" | "storage";

const PRESET_HARNESS_OPTIONS: readonly SelectFieldOption[] = [
  { value: "codex", label: "Codex (内置预设)" },
  { value: "pi", label: "Pi (内置预设)" },
  { value: "agy", label: "Antigravity (agy)" },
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

  const [startupBusy, setStartupBusy] = createSignal(false);
  const [startupErr, setStartupErr] = createSignal<string | null>(null);
  const [pairingModalOpen, setPairingModalOpen] = createSignal(false);
  const [remoteActionBusyNode, setRemoteActionBusyNode] = createSignal<string | null>(null);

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
  const mockBootOpts =
    !tauriEnv && typeof window !== "undefined"
      ? parseMockBootOptionsFromSearch(window.location.search)
      : {};
  const mockSession = !tauriEnv ? createMockWorkbenchTransport(mockScope, mockBootOpts) : null;
  const bridge = createDesktopBridgePort(
    platform,
    mockSession ? mockSession.host.createBridgeTestControl() : undefined,
  );

  let reqCounter = 0;
  let blobCounter = 0;
  let sessionLoadSeq = 0;
  let mounted = true;
  let fileInputRef: HTMLInputElement | undefined;
  let lastProbeTriggerMs = 0;
  const prewarmInFlightKeys = new Set<string>();
  const prewarmedAtByKey = new Map<string, number>();
  let suppressFocusPrewarmUntilMs = 0;
  let lastComposerPointerGestureMs = 0;
  let lastGlobalTabGestureMs = 0;
  const [localTransport, setLocalTransport] = createSignal<SessionTransportPort | null>(null);
  const [remoteTransportVersion, setRemoteTransportVersion] = createSignal(0);

  interface RemoteRuntimeHandle {
    readonly transport: SessionTransportPort;
    readonly scope: AccessScope;
    unsubSessions?: () => void;
    dispose: () => void;
  }
  const remoteRuntimes = new Map<string, RemoteRuntimeHandle>();

  const activeTransport = createMemo<SessionTransportPort | null>(() => {
    remoteTransportVersion();
    const activeId = store.state.activeNodeId;
    if (!activeId) return localTransport();
    if (store.state.localNodeId && activeId === store.state.localNodeId) {
      return localTransport();
    }
    return remoteRuntimes.get(activeId)?.transport ?? null;
  });

  // 兼容旧代码局部引用名
  const transport = activeTransport;

  let unsubSessionsWatch: (() => void) | null = null;
  let unsubHostWatch: (() => void) | null = null;
  let unsubCloseGuard: (() => void) | null = null;
  let unsubRemoteNodeState: (() => void) | null = null;
  let activeStream: ManagedStreamSubscription | null = null;
  let disposeTransportHandle: (() => void) | null = null;

  const stopActiveStream = () => {
    if (activeStream) {
      activeStream.stop();
      activeStream = null;
    }
  };

  const clearSessionPrewarmState = (
    nodeId: string | null | undefined,
    sessionId: string | null | undefined,
  ) => {
    const key = buildPrewarmScopeKey(nodeId, sessionId);
    if (!key) return;
    prewarmInFlightKeys.delete(key);
    prewarmedAtByKey.delete(key);
  };

  const clearNodePrewarmState = (nodeId: string | null | undefined) => {
    const nid = nodeId?.trim();
    if (!nid) return;
    const prefix = `${nid}\u0000`;
    for (const k of [...prewarmInFlightKeys]) {
      if (k.startsWith(prefix)) prewarmInFlightKeys.delete(k);
    }
    for (const k of [...prewarmedAtByKey.keys()]) {
      if (k.startsWith(prefix)) prewarmedAtByKey.delete(k);
    }
  };

  const triggerSessionPrewarm = (
    trigger: SessionPrewarmTrigger,
    opts?: {
      readonly nodeId?: string | null | undefined;
      readonly sessionId?: string | null | undefined;
      readonly isUserInitiatedFocus?: boolean | undefined;
      readonly suppressFocusPrewarm?: boolean | undefined;
      readonly prevDraftText?: string | undefined;
      readonly nextDraftText?: string | undefined;
    },
  ) => {
    const nid = opts?.nodeId ?? store.state.nodeId;
    const sid = opts?.sessionId ?? store.state.selectedSessionId;
    const nodeEntry = nid ? (store.state.nodesById[nid] ?? null) : null;
    const t =
      nid && store.state.localNodeId && nid === store.state.localNodeId
        ? localTransport()
        : nid
          ? (remoteRuntimes.get(nid)?.transport ?? activeTransport())
          : activeTransport();
    if (!t || !nid || !sid || !nodeEntry) {
      return;
    }
    const sess = nodeEntry.sessions.find((s) => s.sessionId === sid) ?? null;
    const shouldPrewarm = shouldTriggerSessionPrewarm({
      nodeId: nid,
      sessionId: sid,
      connected: nodeEntry.connected,
      canWrite: canWriteSessions(nodeEntry.grantedScope),
      isRunning: sess?.isRunning ?? false,
      trigger,
      isUserInitiatedFocus: opts?.isUserInitiatedFocus ?? false,
      suppressFocusPrewarm: opts?.suppressFocusPrewarm ?? false,
      prevDraftText: opts?.prevDraftText ?? "",
      nextDraftText: opts?.nextDraftText ?? "",
      inFlightKeys: prewarmInFlightKeys,
      warmedAtByKey: prewarmedAtByKey,
      nowMs: Date.now(),
      cooldownMs: DEFAULT_PREWARM_COOLDOWN_MS,
    });
    if (!shouldPrewarm) {
      return;
    }
    const key = buildPrewarmScopeKey(nid, sid);
    if (!key) {
      return;
    }
    prewarmInFlightKeys.add(key);
    void t
      .sendCommand(nextRequestId(), "session_prewarm", { sessionId: sid })
      .then(() => {
        prewarmInFlightKeys.delete(key);
        if (!mounted) return;
        const latestNode = store.state.nodesById[nid];
        const stillExists = Boolean(
          latestNode &&
            latestNode.connected &&
            latestNode.sessions.some((s) => s.sessionId === sid),
        );
        if (stillExists) {
          prewarmedAtByKey.set(key, Date.now());
        } else {
          prewarmedAtByKey.delete(key);
        }
      })
      .catch(() => {
        // 预热失败静默降级：清理在途与冷却标记允许后续重试，严禁弹出 statusBanner 或阻塞发送。
        prewarmInFlightKeys.delete(key);
        prewarmedAtByKey.delete(key);
      });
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

  const activeNodeEntry = createMemo(() =>
    store.state.activeNodeId ? (store.state.nodesById[store.state.activeNodeId] ?? null) : null,
  );

  const canRead = createMemo(() => canReadSessions(store.state.grantedScope));
  const canWrite = createMemo(() => canWriteSessions(store.state.grantedScope));
  const canManage = createMemo(
    () => store.state.startupMode !== "remote_only" && canManageHost(store.state.grantedScope),
  );
  const canViewRemoteStorage = createMemo(() => {
    const entry = activeNodeEntry();
    return entry?.kind === "remote" && entry.grantedScope === "remote_client";
  });
  const activeStorageWarningSummary = createMemo(() => {
    const entry = activeNodeEntry();
    if (!entry || !canAccessNodeStorage(entry.grantedScope) || !entry.storageStats) {
      return null;
    }
    // 仅对本机管理员入口或远程 remote_client 节点展示软水位徽标，杜绝无入口节点误显。
    const hasEntry =
      (entry.kind === "local" && canManage()) ||
      (entry.kind === "remote" && entry.grantedScope === "remote_client");
    if (!hasEntry) {
      return null;
    }
    const summary = summarizeSoftWarnings(entry.storageStats);
    return summary.hasWarnings ? summary : null;
  });
  const hasSelectedSession = createMemo(() => store.state.selectedSessionId !== null);

  const reconcileActiveViewForCurrentNode = () => {
    const view = activeView();
    if (view === "ops" && !canManage()) {
      setActiveView("chat");
    } else if (view === "storage" && !canViewRemoteStorage()) {
      setActiveView("chat");
    } else if (view === "external" && !canRead()) {
      setActiveView("chat");
    }
  };

  createEffect(() => {
    reconcileActiveViewForCurrentNode();
  });

  const localHostTransport = createMemo(() => localTransport());
  const localHostEntry = createMemo(() =>
    store.state.localNodeId ? (store.state.nodesById[store.state.localNodeId] ?? null) : null,
  );
  const [harnessConfigs, setHarnessConfigs] = createSignal<readonly HarnessRuntimeConfigItem[]>([]);
  const [resettingHarnessId, setResettingHarnessId] = createSignal<string | null>(null);
  const openCircuitHarnesses = createMemo(() =>
    canManage() && localHostTransport() !== null
      ? harnessConfigs().filter((item) => item.circuitState === "open")
      : [],
  );

  const refreshHarnessConfigs = async () => {
    const t = localHostTransport();
    if (!t || !canManage()) {
      setHarnessConfigs([]);
      return;
    }
    try {
      const res = await t.sendCommand(nextRequestId(), "harness_config_list", {});
      if (mounted) {
        setHarnessConfigs(res.harnesses);
      }
    } catch {
      // 鉴权尚未就绪或通道断开时不阻塞主工作台。
    }
  };

  const handleResetHarnessCircuit = async (harnessId: string) => {
    const t = localHostTransport();
    if (!t || !canManage() || resettingHarnessId()) return;
    setResettingHarnessId(harnessId);
    try {
      const updated = await t.sendCommand(nextRequestId(), "harness_circuit_reset", {
        harnessId,
      });
      if (mounted) {
        setHarnessConfigs((prev) =>
          prev.some((h) => h.harnessId === updated.harnessId)
            ? prev.map((h) => (h.harnessId === updated.harnessId ? updated : h))
            : [...prev, updated],
        );
      }
    } catch (err) {
      if (mounted) {
        store.setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (mounted) {
        setResettingHarnessId(null);
      }
    }
  };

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

  const loadSessionFirstScreenAndSubscribe = async (
    sessionId: string,
    targetNodeIdOverride?: string,
  ) => {
    const nid = targetNodeIdOverride ?? store.state.nodeId;
    const t =
      nid && store.state.localNodeId && nid === store.state.localNodeId
        ? localTransport()
        : nid
          ? (remoteRuntimes.get(nid)?.transport ?? activeTransport())
          : activeTransport();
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
        store.state.selectedSessionId !== sessionId ||
        store.state.nodeId !== nid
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

  const handleSelectSession = (sessionId: string, nodeIdOverride?: string) => {
    const targetNodeId = nodeIdOverride ?? store.state.nodeId;
    const isSameNode = !targetNodeId || targetNodeId === store.state.nodeId;
    if (isSameNode && store.state.selectedSessionId === sessionId) {
      return;
    }
    suppressFocusPrewarmUntilMs = Date.now() + 250;
    if (targetNodeId && targetNodeId !== store.state.nodeId) {
      store.selectNodeAndSession(targetNodeId, sessionId);
      reconcileActiveViewForCurrentNode();
      void loadSessionFirstScreenAndSubscribe(sessionId, targetNodeId);
      return;
    }
    store.selectSession(sessionId, targetNodeId);
    void loadSessionFirstScreenAndSubscribe(sessionId, targetNodeId);
  };

  const handleSwitchActiveNode = (targetNodeId: string) => {
    if (store.state.activeNodeId === targetNodeId) {
      return;
    }
    suppressFocusPrewarmUntilMs = Date.now() + 250;
    stopActiveStream();
    store.switchActiveNode(targetNodeId);
    reconcileActiveViewForCurrentNode();
    const sid = store.state.selectedSessionId;
    if (sid && store.state.connected) {
      void loadSessionFirstScreenAndSubscribe(sid, targetNodeId);
    }
  };

  const teardownRemoteRuntime = (targetNodeId: string) => {
    clearNodePrewarmState(targetNodeId);
    const existing = remoteRuntimes.get(targetNodeId);
    if (!existing) return;
    existing.unsubSessions?.();
    existing.dispose();
    remoteRuntimes.delete(targetNodeId);
    setRemoteTransportVersion((v) => v + 1);
  };

  const syncRemoteNodeConnection = async (snap: RemoteNodeSnapshot) => {
    store.upsertRemoteNodeSnapshot(snap);
    if (snap.status !== "connected") {
      if (store.state.activeNodeId === snap.nodeId) {
        stopActiveStream();
      }
      teardownRemoteRuntime(snap.nodeId);
      return;
    }

    if (remoteRuntimes.has(snap.nodeId)) {
      return;
    }

    const scopeStr = snap.grantedScope ?? "remote_client";
    const remoteScope: AccessScope =
      scopeStr === "local_owner" ||
      scopeStr === "local_admin" ||
      scopeStr === "remote_client" ||
      scopeStr === "remote_notifier"
        ? scopeStr
        : "unknown";
    const welcome = bootstrapStateToWelcome({
      connected: true,
      backing: "remote_only",
      nodeId: snap.nodeId,
      grantedScope: remoteScope,
      platform: untrack(() => platform()),
      protocolVersion: 1,
      productVersion: "0.1.0",
      acceptedFeatures: snap.acceptedFeatures,
    });
    const channel = createTauriRemoteNodeChannel(bridge, snap.nodeId, welcome);
    const rTransport = new FrameSessionTransport(channel);
    const runtimeEntry: RemoteRuntimeHandle = {
      transport: rTransport,
      scope: remoteScope,
      dispose: () => rTransport.dispose("远程节点传输释放"),
    };
    remoteRuntimes.set(snap.nodeId, runtimeEntry);
    setRemoteTransportVersion((v) => v + 1);

    try {
      await rTransport.handshake({
        protocolVersion: 1,
        productVersion: "0.1.0",
        clientKind: "remote_session_client",
        features: ["cursor_stream", "sessions_summary"],
      });
      if (!mounted || !remoteRuntimes.has(snap.nodeId)) return;

      if (canReadSessions(remoteScope)) {
        runtimeEntry.unsubSessions = rTransport.subscribeWatch("sessions_summary", (frame) => {
          store.setSessions(frame.state, snap.nodeId);
        });
        const list = await rTransport.sendCommand(nextRequestId(), "session_list", {
          includeArchived: store.state.includeArchived,
        });
        if (!mounted || !remoteRuntimes.has(snap.nodeId)) return;
        store.setSessions(list.sessions, snap.nodeId);
        const existingNode = store.state.nodesById[snap.nodeId];
        const chosen =
          existingNode?.selectedSessionId &&
          list.sessions.some((s) => s.sessionId === existingNode.selectedSessionId)
            ? existingNode.selectedSessionId
            : (list.sessions.find((s) => !s.archived) ?? list.sessions[0])?.sessionId ?? null;
        if (chosen) {
          store.selectSession(chosen, snap.nodeId);
          if (store.state.activeNodeId === snap.nodeId) {
            await loadSessionFirstScreenAndSubscribe(chosen, snap.nodeId);
          }
        }
      }
      // 仅对 remote_client 预探一次脱敏存储账单以驱动顶栏软水位提示；remote_notifier 严禁发出存储指令。
      if (remoteScope === "remote_client") {
        void rTransport
          .sendCommand(nextRequestId(), "storage_stats", {})
          .then((stats) => {
            if (mounted && remoteRuntimes.has(snap.nodeId)) {
              store.setNodeStorageStats(snap.nodeId, stats);
            }
          })
          .catch(() => {});
      }
    } catch (err) {
      if (mounted) {
        store.setStatusBanner(
          `远程节点 ${snap.label || snap.nodeId} 同步会话失败：${
            err instanceof Error ? err.message : String(err)
          }`,
        );
      }
    }
  };

  const connectAndBootstrap = async (
    activeLocalTransport: SessionTransportPort,
    isReconnect: boolean,
  ) => {
    setLocalTransport(activeLocalTransport);
    const welcome = await activeLocalTransport.handshake({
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
      unsubHostWatch = activeLocalTransport.subscribeWatch("host_status", (frame) => {
        store.setHostStatus(frame.state, welcome.nodeId);
      });
    }
    if (canManageHost(scope)) {
      try {
        const [snap, harnessList] = await Promise.all([
          activeLocalTransport.sendCommand(nextRequestId(), "host_status", {}),
          activeLocalTransport
            .sendCommand(nextRequestId(), "harness_config_list", {})
            .catch(() => null),
        ]);
        if (mounted) {
          store.setHostStatus(snap, welcome.nodeId);
          if (harnessList) {
            setHarnessConfigs(harnessList.harnesses);
          }
        }
      } catch (err) {
        if (mounted) {
          store.setStatusBanner(err instanceof Error ? err.message : String(err));
        }
      }
      void activeLocalTransport
        .sendCommand(nextRequestId(), "storage_stats", {})
        .then((stats) => {
          if (mounted) {
            store.setNodeStorageStats(welcome.nodeId, stats);
          }
        })
        .catch(() => {});
    }

    if (canReadSessions(scope)) {
      unsubSessionsWatch = activeLocalTransport.subscribeWatch("sessions_summary", (frame) => {
        store.setSessions(frame.state, welcome.nodeId);
      });
      const initialList = await activeLocalTransport.sendCommand(
        nextRequestId(),
        "session_list",
        { includeArchived: store.state.includeArchived },
      );
      if (!mounted) return;
      store.setSessions(initialList.sessions, welcome.nodeId);
      const preserved =
        store.state.selectedSessionId &&
        initialList.sessions.some((s) => s.sessionId === store.state.selectedSessionId)
          ? store.state.selectedSessionId
          : (initialList.sessions.find((s) => !s.archived) ?? initialList.sessions[0])?.sessionId ??
            null;
      if (preserved) {
        store.selectSession(preserved, welcome.nodeId);
        await loadSessionFirstScreenAndSubscribe(preserved, welcome.nodeId);
      }
    }
  };

  const buildTransportFromRuntime = () => {
    if (bridge.isTauriRuntime) {
      const handle = createTauriFrameTransport(bridge);
      disposeTransportHandle = () => handle.dispose();
      handle.transport.onDisconnected((reason) => {
        clearNodePrewarmState(store.state.localNodeId);
        store.setDisconnected(reason, store.state.localNodeId ?? undefined);
      });
      return handle.transport;
    }
    const rebuilt = mockSession
      ? mockSession.host.createTransport()
      : createMockWorkbenchTransport(mockScope, mockBootOpts).transport;
    disposeTransportHandle = () => rebuilt.dispose();
    rebuilt.onDisconnected((reason) => {
      clearNodePrewarmState(store.state.localNodeId);
      store.setDisconnected(reason, store.state.localNodeId ?? undefined);
    });
    return rebuilt;
  };

  const applyBootstrapResult = async (boot: DesktopBootstrapState, isReconnect: boolean) => {
    const mode = boot.mode ?? "local_host";
    store.setStartupMeta({
      startupMode: mode,
      desktopDeviceId: boot.desktopDeviceId,
      desktopKeyProtectionLevel: boot.desktopKeyProtectionLevel,
      desktopKeyError: boot.desktopKeyError,
    });
    if (boot.desktopKeyError) {
      store.setStatusBanner(`桌面设备密钥提示：${boot.desktopKeyError}`);
    }

    if (mode === "pending_mode_choice") {
      return;
    }

    const remoteList = boot.remoteNodes ?? [];
    for (const remoteSnap of remoteList) {
      await syncRemoteNodeConnection(remoteSnap);
    }

    if (mode === "local_host") {
      const activeLocal = buildTransportFromRuntime();
      await connectAndBootstrap(activeLocal, isReconnect);
    } else if (remoteList.length > 0 && !store.state.activeNodeId) {
      const firstReady = remoteList.find((r) => r.status === "connected") ?? remoteList[0];
      if (firstReady) {
        store.switchActiveNode(firstReady.nodeId);
      }
    }
  };

  const triggerThrottledRemoteProbe = () => {
    if (store.state.startupMode === "pending_mode_choice") return;
    const now = Date.now();
    if (now - lastProbeTriggerMs < 1000) {
      return;
    }
    lastProbeTriggerMs = now;
    void bridge.probeRemoteConnections().catch(() => {});
  };

  onMount(() => {
    let alive = true;
    const onWindowOnline = () => triggerThrottledRemoteProbe();
    const onWindowFocus = () => triggerThrottledRemoteProbe();
    const onWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Tab") {
        lastGlobalTabGestureMs = Date.now();
      }
    };
    const onVisibilityChange = () => {
      if (typeof document === "undefined" || document.visibilityState === "visible") {
        triggerThrottledRemoteProbe();
      }
    };

    if (typeof window !== "undefined") {
      window.addEventListener("online", onWindowOnline);
      window.addEventListener("focus", onWindowFocus);
      window.addEventListener("keydown", onWindowKeyDown, true);
    }
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibilityChange);
    }

    const init = async () => {
      try {
        unsubCloseGuard = await bridge.onCloseGuardActive((summary) => {
          if (alive) {
            setCloseGuardSummary(summary);
          }
        });
        unsubRemoteNodeState = await bridge.onRemoteNodeState((snap) => {
          if (alive) {
            untrack(() => {
              void syncRemoteNodeConnection(snap);
            });
          }
        });
        if (!alive) {
          unsubCloseGuard?.();
          unsubCloseGuard = null;
          unsubRemoteNodeState?.();
          unsubRemoteNodeState = null;
          return;
        }
        const boot = await bridge.bootstrap();
        if (!alive) return;
        await applyBootstrapResult(boot, false);
      } catch (err) {
        if (!alive) return;
        store.setDisconnected(err instanceof Error ? err.message : String(err));
      }
    };
    void init();

    onCleanup(() => {
      alive = false;
      mounted = false;
      if (typeof window !== "undefined") {
        window.removeEventListener("online", onWindowOnline);
        window.removeEventListener("focus", onWindowFocus);
        window.removeEventListener("keydown", onWindowKeyDown, true);
      }
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
      activeStream?.stop();
      activeStream = null;
      unsubSessionsWatch?.();
      unsubHostWatch?.();
      unsubCloseGuard?.();
      unsubRemoteNodeState?.();
      disposeTransportHandle?.();
      for (const rId of [...remoteRuntimes.keys()]) {
        teardownRemoteRuntime(rId);
      }
    });
  });

  const handleSelectStartupMode = async (mode: "local_host" | "remote_only") => {
    if (startupBusy()) return;
    setStartupBusy(true);
    setStartupErr(null);
    try {
      const boot = await bridge.selectStartupMode(mode);
      await applyBootstrapResult(boot, false);
    } catch (err) {
      setStartupErr(err instanceof Error ? err.message : String(err));
    } finally {
      setStartupBusy(false);
    }
  };

  const handleEnableLocalHost = async () => {
    if (startupBusy()) return;
    setStartupBusy(true);
    store.setStatusBanner(null);
    try {
      const boot = await bridge.enableLocalHost();
      await applyBootstrapResult(boot, false);
    } catch (err) {
      store.setStatusBanner(
        `开启本机宿主失败：${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      setStartupBusy(false);
    }
  };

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
      setLocalTransport(null);
      clearNodePrewarmState(store.state.localNodeId);
      store.resetForReconnect();

      const boot = await bridge.reconnectHost();
      if (!boot.connected) {
        throw new Error("重连后宿主仍处于未就绪状态");
      }
      const rebuilt = buildTransportFromRuntime();
      await connectAndBootstrap(rebuilt, true);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      store.setDisconnected(msg, store.state.localNodeId ?? undefined);
      store.setStatusBanner(`宿主重连失败：${msg}`);
    } finally {
      setReconnecting(false);
    }
  };

  const handleReconnectRemoteNode = async (targetNodeId: string) => {
    if (remoteActionBusyNode()) return;
    setRemoteActionBusyNode(targetNodeId);
    try {
      const snap = await bridge.connectRemoteNode(targetNodeId);
      await syncRemoteNodeConnection(snap);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      store.setStatusBanner(`远程节点重连失败：${msg}`);
      try {
        const list = await bridge.listRemoteNodes();
        for (const item of list) {
          store.upsertRemoteNodeSnapshot(item);
        }
      } catch {
        // ignore list refresh failure
      }
    } finally {
      setRemoteActionBusyNode(null);
    }
  };

  const handleDisconnectRemoteNode = async (targetNodeId: string) => {
    if (remoteActionBusyNode()) return;
    setRemoteActionBusyNode(targetNodeId);
    try {
      await bridge.disconnectRemoteNode(targetNodeId);
      teardownRemoteRuntime(targetNodeId);
      const list = await bridge.listRemoteNodes();
      for (const item of list) {
        if (item.nodeId === targetNodeId) {
          store.upsertRemoteNodeSnapshot(item);
        }
      }
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setRemoteActionBusyNode(null);
    }
  };

  const handleRemoveRemoteNode = async (targetNodeId: string) => {
    if (remoteActionBusyNode()) return;
    setRemoteActionBusyNode(targetNodeId);
    try {
      await bridge.removeRemoteNode(targetNodeId);
      teardownRemoteRuntime(targetNodeId);
      store.removeRemoteNode(targetNodeId);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setRemoteActionBusyNode(null);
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
    if (preset.harnessId === "codex" || preset.harnessId === "pi" || preset.harnessId === "agy") {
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
      triggerSessionPrewarm("post_create", {
        nodeId: store.state.nodeId,
        sessionId: created.sessionId,
      });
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
      clearSessionPrewarmState(store.state.nodeId, targetId);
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
          nodeId: store.state.nodeId || undefined,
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
            data-state={
              store.state.startupMode === "pending_mode_choice"
                ? "pending"
                : store.state.connected
                  ? "connected"
                  : "disconnected"
            }
          >
            {store.state.startupMode === "pending_mode_choice"
              ? "等待选择启动模式"
              : store.state.startupMode === "remote_only" && !store.state.activeNodeId
                ? "纯远程模式（未接入节点）"
                : store.state.connected
                  ? `Connected (${store.state.grantedScope})`
                  : `Disconnected: ${store.state.disconnectReason ?? "pending"}`}
          </span>
          <Show when={activeStorageWarningSummary()}>
            {(summary) => (
              <button
                type="button"
                class="wb-storage-warn-pill"
                data-testid="node-storage-warning-pill"
                onClick={() => {
                  setViewTouchedByUser(true);
                  if (canManage()) {
                    setActiveView("ops");
                  } else if (canViewRemoteStorage()) {
                    setActiveView("storage");
                  }
                }}
              >
                {summary().pillLabel}
              </button>
            )}
          </Show>
        </div>
        <div class="desktop-toolbar">
          <Show when={store.state.startupMode !== "pending_mode_choice"}>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="open-add-remote-node-btn"
              onClick={() => setPairingModalOpen(true)}
            >
              + 添加远程节点
            </button>
          </Show>
          <Show when={store.state.startupMode === "remote_only"}>
            <button
              type="button"
              class="desktop-button desktop-button-primary tl-btn-compact"
              data-testid="enable-local-host-btn"
              disabled={startupBusy()}
              onClick={() => void handleEnableLocalHost()}
            >
              {startupBusy() ? "启动本机中…" : "开启本机宿主"}
            </button>
          </Show>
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
            <Show when={canViewRemoteStorage()}>
              <button
                type="button"
                class={
                  activeView() === "storage"
                    ? "desktop-button desktop-button-primary tl-btn-compact"
                    : "desktop-button tl-btn-compact"
                }
                data-testid="nav-tab-storage"
                onClick={() => {
                  setViewTouchedByUser(true);
                  setActiveView("storage");
                }}
              >
                节点存储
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

      <Show
        when={
          store.state.startupMode === "local_host" &&
          localHostEntry() !== null &&
          !localHostEntry()!.connected &&
          localHostEntry()!.disconnectReason !== null
        }
      >
        <div class="wb-error-banner wb-disconnect-banner" data-testid="host-disconnect-banner">
          <span>
            后台宿主连接已断开：{localHostEntry()?.disconnectReason}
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

      <Show
        when={
          activeNodeEntry()?.kind === "remote" &&
          activeNodeEntry()?.status === "disconnected"
        }
      >
        <div class="wb-error-banner wb-disconnect-banner" data-testid="remote-disconnect-banner">
          <span>
            {formatDisconnectCategoryLabel(activeNodeEntry()?.disconnectCategory)}
          </span>
          <button
            type="button"
            class="desktop-button desktop-button-primary tl-btn-compact"
            data-testid="reconnect-active-remote-btn"
            disabled={remoteActionBusyNode() === activeNodeEntry()?.nodeId}
            onClick={() =>
              activeNodeEntry() && void handleReconnectRemoteNode(activeNodeEntry()!.nodeId)
            }
          >
            重新连接远程节点
          </button>
        </div>
      </Show>

      <Show when={store.state.startupMode !== "pending_mode_choice" && store.state.activeNodeId && !canWrite()}>
        <div class="wb-readonly-banner wb-global-readonly" data-testid="readonly-scope-notice">
          当前授权范围（{store.state.grantedScope}）已禁用会话写入与审批交互
          {canManage() ? "（仅开放宿主运维管理）" : "（只读/受限模式）"}。
        </div>
      </Show>

      <Show when={openCircuitHarnesses().length > 0}>
        <div
          class="wb-error-banner wb-global-readonly"
          data-testid="topbar-harness-circuit-banner"
        >
          <For each={openCircuitHarnesses()}>
            {(item) => (
              <div class="ops-inline-row">
                <span class="ext-path-text">
                  {item.harnessId} 风控熔断开启 ({item.circuitReason})：
                  {item.circuitDetail ?? "已保护性阻断新启动，请排查后手动重置。"}
                </span>
                <button
                  type="button"
                  class="desktop-button desktop-button-primary tl-btn-compact"
                  data-testid={`topbar-reset-circuit-${item.harnessId}`}
                  disabled={resettingHarnessId() === item.harnessId}
                  onClick={() => void handleResetHarnessCircuit(item.harnessId)}
                >
                  {resettingHarnessId() === item.harnessId ? "重置中…" : "手动重置熔断"}
                </button>
              </div>
            )}
          </For>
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
          nodeId={localHostEntry()?.nodeId ?? store.state.localNodeId ?? store.state.nodeId}
          grantedScope={localHostEntry()?.grantedScope ?? store.state.grantedScope}
          transport={localHostTransport()}
          hostStatus={localHostEntry()?.hostStatus ?? store.state.hostStatus}
          presets={presets()}
          harnessConfigs={harnessConfigs()}
          resettingHarnessId={resettingHarnessId()}
          nextRequestId={nextRequestId}
          queryCloseGuard={() => bridge.queryCloseGuard()}
          inspectTlsCert={(cert, key) => bridge.inspectTlsCert(cert, key)}
          onUpdatePresets={handleUpdatePresets}
          onApplyPreset={handleApplyPreset}
          onHostStatusUpdated={(snap) => store.setHostStatus(snap, store.state.localNodeId ?? undefined)}
          onRefreshHarnessConfigs={refreshHarnessConfigs}
          onHarnessConfigUpdated={(updated) =>
            setHarnessConfigs((prev) =>
              prev.some((h) => h.harnessId === updated.harnessId)
                ? prev.map((h) => (h.harnessId === updated.harnessId ? updated : h))
                : [...prev, updated],
            )
          }
          onResetHarnessCircuit={handleResetHarnessCircuit}
          onStorageStatsLoaded={(nid, stats) => store.setNodeStorageStats(nid, stats)}
          onReportBanner={(msg) => store.setStatusBanner(msg)}
        />
      </Show>

      <Show when={activeView() === "storage" && canViewRemoteStorage() && activeNodeEntry()}>
        {(entry) => (
          <div class="storage-view-panel scroll-region" data-testid="remote-storage-view">
            <NodeStoragePanel
              nodeId={entry().nodeId}
              nodeKind="remote"
              grantedScope={entry().grantedScope}
              transport={transport()}
              nextRequestId={nextRequestId}
              onStatsLoaded={(nid, stats) => store.setNodeStorageStats(nid, stats)}
              onReportBanner={(msg) => store.setStatusBanner(msg)}
            />
          </div>
        )}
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
            <Show
              when={store.state.nodeOrder.length > 0}
              fallback={
                <div class="tl-meta-muted" data-testid="sidebar-no-nodes-hint">
                  当前尚未连接任何节点，可点击顶栏「+ 添加远程节点」或开启本机宿主。
                </div>
              }
            >
              <For each={store.state.nodeOrder}>
                {(nid) => {
                  const nodeEntry = () => store.state.nodesById[nid];
                  const nodeVisibleSessions = () => {
                    const entry = nodeEntry();
                    if (!entry) return [];
                    return store.state.includeArchived
                      ? entry.sessions
                      : entry.sessions.filter((s) => !s.archived);
                  };
                  const isActiveNode = () => store.state.activeNodeId === nid;
                  const nodeReadable = () =>
                    canReadSessions(nodeEntry()?.grantedScope ?? "unknown");
                  const nodeWritable = () =>
                    canWriteSessions(nodeEntry()?.grantedScope ?? "unknown");
                  return (
                    <div
                      class={
                        isActiveNode()
                          ? "wb-node-group wb-node-group-active"
                          : "wb-node-group"
                      }
                      data-testid={`node-group-${nid}`}
                    >
                      <div class="wb-node-group-header">
                        <button
                          type="button"
                          class="wb-node-select-btn"
                          data-testid={`node-select-${nid}`}
                          onClick={() => handleSwitchActiveNode(nid)}
                        >
                          <strong class="wb-node-label">
                            {nodeEntry()?.kind === "local" ? "本机" : "远程"} ·{" "}
                            {nodeEntry()?.label ?? nid}
                          </strong>
                          <span class="wb-node-submeta">
                            <span class="wb-pill">{nodeEntry()?.status ?? "disconnected"}</span>
                            <span class="wb-pill">{nodeEntry()?.grantedScope ?? "unknown"}</span>
                          </span>
                        </button>
                        <Show when={nodeEntry()?.kind === "remote"}>
                          <div class="wb-node-actions">
                            <Show
                              when={nodeEntry()?.status === "connected"}
                              fallback={
                                <button
                                  type="button"
                                  class="desktop-button tl-btn-compact"
                                  data-testid={`node-reconnect-${nid}`}
                                  disabled={remoteActionBusyNode() === nid}
                                  onClick={() => void handleReconnectRemoteNode(nid)}
                                >
                                  重连
                                </button>
                              }
                            >
                              <button
                                type="button"
                                class="desktop-button tl-btn-compact"
                                data-testid={`node-disconnect-${nid}`}
                                disabled={remoteActionBusyNode() === nid}
                                onClick={() => void handleDisconnectRemoteNode(nid)}
                              >
                                断开
                              </button>
                            </Show>
                            <button
                              type="button"
                              class="desktop-button desktop-button-danger tl-btn-compact"
                              data-testid={`node-remove-${nid}`}
                              disabled={remoteActionBusyNode() === nid}
                              onClick={() => void handleRemoveRemoteNode(nid)}
                            >
                              移除
                            </button>
                          </div>
                        </Show>
                      </div>

                      <Show
                        when={
                          nodeEntry()?.status === "disconnected" &&
                          Boolean(nodeEntry()?.disconnectCategory)
                        }
                      >
                        <div
                          class="tl-error-note"
                          data-testid={`node-disconnect-category-${nid}`}
                        >
                          {formatDisconnectCategoryLabel(nodeEntry()?.disconnectCategory)}
                        </div>
                      </Show>

                      <Show
                        when={nodeReadable()}
                        fallback={
                          <div class="tl-meta-muted">
                            {nodeEntry()?.grantedScope === "remote_notifier"
                              ? "通知端授权（remote_notifier），不开放会话读取"
                              : `当前节点状态：${nodeEntry()?.status ?? "disconnected"}`}
                          </div>
                        }
                      >
                        <For each={nodeVisibleSessions()}>
                          {(sess) => (
                            <div
                              class={
                                isActiveNode() &&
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
                                onClick={() => handleSelectSession(sess.sessionId, nid)}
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

                              <Show when={nodeWritable() && isActiveNode()}>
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
                      </Show>
                    </div>
                  );
                }}
              </For>
            </Show>
          </div>
        </aside>

        <main class="wb-main">
          <Show when={store.state.startupMode === "remote_only" && !store.state.activeNodeId}>
            <section class="wb-remote-empty-view" data-testid="remote-only-empty-view">
              <h3>纯远程客户端工作模式</h3>
              <p class="tl-meta-muted">
                当前未创建或启动任何本机数据库（control.db / transcript.db）、本机文件锁或后台守护进程。请添加远程宿主或按需在顶栏开启本机宿主。
              </p>
              <button
                type="button"
                class="desktop-button desktop-button-primary"
                data-testid="empty-open-pairing-btn"
                onClick={() => setPairingModalOpen(true)}
              >
                配对并接入第一台远程节点
              </button>
            </section>
          </Show>

          <Show when={store.state.startupMode !== "remote_only" || store.state.activeNodeId}>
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
                  onPointerDown={() => {
                    lastComposerPointerGestureMs = Date.now();
                  }}
                  onMouseDown={() => {
                    lastComposerPointerGestureMs = Date.now();
                  }}
                  onFocus={() => {
                    const now = Date.now();
                    const isUserInitiatedFocus =
                      now - lastComposerPointerGestureMs <= 250 ||
                      now - lastGlobalTabGestureMs <= 250;
                    const suppressFocusPrewarm = now < suppressFocusPrewarmUntilMs;
                    triggerSessionPrewarm("composer_focus", {
                      isUserInitiatedFocus,
                      suppressFocusPrewarm,
                    });
                  }}
                  onInput={(e) => {
                    const prev = draftText();
                    const next = e.currentTarget.value;
                    setDraftText(next);
                    triggerSessionPrewarm("composer_first_input", {
                      prevDraftText: prev,
                      nextDraftText: next,
                    });
                  }}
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

      <StartupModeDialog
        open={store.state.startupMode === "pending_mode_choice"}
        busy={startupBusy()}
        errorMessage={startupErr()}
        onSelectMode={(mode) => void handleSelectStartupMode(mode)}
      />

      <RemotePairingModal
        open={pairingModalOpen()}
        onClose={() => setPairingModalOpen(false)}
        onSubmitPairing={(rawCode, label) => bridge.submitPairing(rawCode, label)}
        onPollPairing={(pairingSessionId) => bridge.pollPairing(pairingSessionId)}
        onPairingApproved={(node) => {
          void syncRemoteNodeConnection(node);
          store.switchActiveNode(node.nodeId);
        }}
      />
    </div>
  );
}
