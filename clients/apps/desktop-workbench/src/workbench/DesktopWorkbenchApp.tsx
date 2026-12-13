/**
 * Auriga 跨平台多节点桌面工作台正式根入口（Wave 4 全栈总装配）。
 *
 * 严格遵循：
 * - SolidJS + 严格模式 TypeScript + `@kobalte/core` 无头原语；
 * - 参照 `docs/prototypes/auriga_agent.html` 三栏 IDE 架构总装配 `F-01..F-07`；
 * - 单向分层：`styles -> components -> workbench`；
 * - 全量受控渲染（零 `innerHTML`、零原生 `<select>`、零大面积 `backdrop-filter: blur()`）；
 * - 路径级 `createStore` 响应式更新，确保高频流式输出下输入框焦点零丢失；
 * - 100% 贯通 `CloseGuard`、断连显式重连、`RawInspectorDrawer` 与 `RemoteNotifier` 受限分流。
 */

import { bindMessageEdit } from "./message-edit.js";
import { promptFailure, recoveryNotice } from "./session-recovery.js";
import {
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
  type ElicitationDecisionInput,
  type ExternalNativeSessionSummary,
  type ExternalSessionsListResult,
  type FileDiffEntry,
  type FileDiffPayload,
  type HarnessCapabilities,
  type HarnessCatalogEntry,
  type HarnessReloadEnvResult,
  type HarnessRuntimeConfigItem,
  type HostBackupCreatedResult,
  type HostDoctorSummary,
  type ManagedStreamSubscription,
  type PairedDeviceSummary,
  type PendingPairingRequestSummary,
  type PermissionDecisionInput,
  type ProjectedTimelineItem,
  type SessionHistoryPageResult,
  type RemoteGatewayStatusResult,
  type RemotePairingCodeResult,
  type RemotePeerRole,
  type ReviewTargetWire,
  type SessionSummary,
  type SessionTransportPort,
  type StorageCompactColdResult,
  type TimelineGenerationToken,
  type WelcomeFrame,
  type WorkspaceFileChangeKind,
  type WorkspaceFileEntryWire,
} from "@auriga/contract-client";
import { ExternalPreviewList } from "../components/ExternalPreviewList.js";
import { FALLBACK_EMPTY_HARNESS_CAPABILITIES } from "../components/harness-presentation.js";
import type { CodeLineSelectionRange } from "../components/code/index.js";
import type { ChatDisplayMode } from "../components/timeline/density.js";
import type { BlobRangeLoader } from "../components/timeline/helpers.js";
import { Icon } from "../components/ui/Icon.js";
import {
  normalizeThemeScheme,
  type CanonicalThemeScheme,
  type DesktopPlatformTag,
} from "../styles/theme.js";
import { createWorkbenchBlobTextLoader } from "./blob-text-loader.js";
import {
  ComposerDock,
  extractLatestPlanChecklist,
  resolveTopDisconnectBannerState,
  type EnabledHarnessOption,
  type OutboundComposerPrompt,
  type WorkspaceFileCandidate,
} from "./composer/index.js";
import { ConversationCanvas } from "./conversation/index.js";
import {
  CodeReviewModal,
  InspectorPanel,
  SubagentWorkbenchModal,
  deriveSubagentInspectorEntries,
  loadSnapshotFileDiff,
  mergeAskDraftText,
  resolveFileRefTarget,
  type CodeReviewSnapshotBundle,
  type CodeReviewViewMode,
  type CodeSelectionAskPayload,
  type InspectorFileFilterMode,
  type InspectorTab,
} from "./inspector/index.js";
import { WorkbenchShell, createEscapeStack } from "./layout/index.js";
import {
  createMockWorkbenchTransport,
  parseMockBootOptionsFromSearch,
  parseMockScopeFromSearch,
} from "./mock-transport.js";
import { CommandCenterModal } from "./modals/CommandCenterModal.js";
import {
  isBinaryWorkspaceFile,
  resolveJumpSessionSidebarFilter,
  resolveJumpSessionViewMode,
  type CommandCenterSessionEntry,
  type CommandCenterWorkspaceFile,
} from "./modals/command-center-model.js";
import {
  ArchiveDeleteSessionModal,
  ForkSessionModal,
  NewSessionModal,
  RenameSessionModal,
  SessionReviewModal,
  resolveSessionReviewGate,
  type ArchiveDeleteModalMode,
  type ForkSessionSubmitPayload,
  type NewSessionSubmitParams,
} from "./modals/index.js";
import {
  loadNodeRecentWorkspaces,
  recordNodeRecentWorkspace,
  saveNodeRecentWorkspaces,
  type NodeRecentWorkspacesMap,
} from "./ops-helpers.js";
import { formatDisconnectCategoryLabel, formatSpkiGrouped } from "./pairing-helpers.js";
import {
  MAX_EPHEMERAL_BLOB_BYTES,
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
  extractBootstrapVersionMeta,
  type CloseGuardSummary,
  type DesktopBootstrapState,
  type RemoteNodeSnapshot,
} from "./platform-port.js";
import {
  SettingsModal,
  applyReadingWidthCssVariable,
  loadPersistedReadingWidth,
  resolveEffectiveSettingsScope,
  resolveSettingsCapabilities,
  savePersistedReadingWidth,
  type HarnessConfigUpdateInput,
  type ReadingWidthPx,
  type SettingsEnvironmentNode,
  type SettingsTabId,
} from "./settings/index.js";
import {
  SidebarActivityBar,
  WorkbenchSidebar,
  buildSidebarPriorityModel,
  loadPersistedSidebarViewMode,
  savePersistedSidebarViewMode,
  type SidebarViewMode,
} from "./sidebar/index.js";
import {
  createTauriFrameTransport,
  createTauriRemoteNodeChannel,
} from "./tauri-transport.js";
import {
  canManageHost,
  canReadSessions,
  canWriteSessions,
  createWorkbenchStore,
  type PendingAttachmentChip,
} from "./workbench-store.js";

function makeSafeBlobId(seq: number): string {
  const stamp = Date.now().toString(36);
  const tail = `00000000${seq.toString(36)}`.slice(-8);
  return `up-${stamp}-${tail}`.toLowerCase().replace(/[^a-z0-9-]/g, "0");
}

function copyTextToClipboard(text: string): void {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    void navigator.clipboard.writeText(text).catch(() => {});
  }
}

const FALLBACK_HARNESS_CAPABILITIES: HarnessCapabilities = FALLBACK_EMPTY_HARNESS_CAPABILITIES;

export function DesktopWorkbenchApp() {
  const [platform, setPlatform] = createSignal<DesktopPlatformTag>(detectBrowserDefaultPlatform());
  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [displayMode, setDisplayMode] = createSignal<ChatDisplayMode>("all");
  const [defaultWorktree, setDefaultWorktree] = createSignal(true);


  const [closeGuardSummary, setCloseGuardSummary] = createSignal<CloseGuardSummary | null>(null);
  const [confirmingClose, setConfirmingClose] = createSignal(false);
  const [reconnecting, setReconnecting] = createSignal(false);
  const [loadingOlder, setLoadingOlder] = createSignal(false);
  const [probingNodeIds, setProbingNodeIds] = createSignal<ReadonlySet<string>>(new Set());
  const [adoptedNativeIds, setAdoptedNativeIds] = createSignal<ReadonlySet<string>>(new Set());

  // 弹窗受控状态（F-03 / F-06 / F-07）
  const [newModalState, setNewModalState] = createSignal<{
    readonly open: boolean;
    readonly initialNodeId: string | null;
    readonly initialDir: string | null;
  }>({ open: false, initialNodeId: null, initialDir: null });
  const [renameTarget, setRenameTarget] = createSignal<{
    readonly nodeId: string;
    readonly session: SessionSummary;
  } | null>(null);
  const [forkTarget, setForkTarget] = createSignal<{
    readonly nodeId: string;
    readonly session: SessionSummary;
    readonly initialHarnessId?: string | undefined;
  } | null>(null);
  const [archiveTarget, setArchiveTarget] = createSignal<{
    readonly mode: ArchiveDeleteModalMode;
    readonly nodeId: string;
    readonly session: SessionSummary;
  } | null>(null);
  const [sessionModalBusy, setSessionModalBusy] = createSignal(false);
  const [newSessionSubmitError, setNewSessionSubmitError] = createSignal<string | null>(null);
  const [reviewModalOpen, setReviewModalOpen] = createSignal(false);
  const [reviewSubmitBusy, setReviewSubmitBusy] = createSignal(false);
  const [reviewSubmitError, setReviewSubmitError] = createSignal<string | null>(null);

  const [inspectorTab, setInspectorTab] = createSignal<InspectorTab>("files");
  const [inspectorFileMode, setInspectorFileMode] =
    createSignal<InspectorFileFilterMode>("changed");
  const [workspaceFiles, setWorkspaceFiles] = createSignal<readonly WorkspaceFileEntryWire[]>([]);
  const [workspaceFilesTruncated, setWorkspaceFilesTruncated] = createSignal(false);
  const [workspaceFilesTotalCount, setWorkspaceFilesTotalCount] = createSignal<number | null>(null);
  const [loadingWorkspaceFiles, setLoadingWorkspaceFiles] = createSignal(false);
  const [workspaceFilesError, setWorkspaceFilesError] = createSignal<string | null>(null);

  const [codeModalOpen, setCodeModalOpen] = createSignal(false);
  const [codeModalPath, setCodeModalPath] = createSignal<string | null>(null);
  const [codeModalSelection, setCodeModalSelection] =
    createSignal<CodeLineSelectionRange | null>(null);
  const [codeModalViewMode, setCodeModalViewMode] = createSignal<CodeReviewViewMode>("source");
  const [codeModalSnapshot, setCodeModalSnapshot] =
    createSignal<CodeReviewSnapshotBundle | null>(null);
  const [activeComposerEffort, setActiveComposerEffort] = createSignal<string | null>(null);
  const [subagentModalOpen, setSubagentModalOpen] = createSignal(false);
  const [activeSubagentId, setActiveSubagentId] = createSignal<string | null>(null);
  const [subagentModalFocusItemKey, setSubagentModalFocusItemKey] =
    createSignal<string | null>(null);
  const [returnToSubagentId, setReturnToSubagentId] = createSignal<string | null>(null);

  const [settingsOpen, setSettingsOpen] = createSignal(false);
  const [settingsTab, setSettingsTab] = createSignal<SettingsTabId>("environments");
  const [focusHarnessId, setFocusHarnessId] = createSignal<string | null>(null);
  const [commandOpen, setCommandOpen] = createSignal(false);

  // 设置中心异步数据与状态
  const [envBusy, setEnvBusy] = createSignal(false);
  const [externalRegisterBusy, setExternalRegisterBusy] = createSignal(false);
  const [pairingBusy, setPairingBusy] = createSignal(false);
  const [pairingError, setPairingError] = createSignal<string | null>(null);
  const [gatewayStatus, setGatewayStatus] = createSignal<RemoteGatewayStatusResult | null>(null);
  const [gatewayBusy, setGatewayBusy] = createSignal(false);
  const [gatewayError, setGatewayError] = createSignal<string | null>(null);
  const [pendingPairingRequests, setPendingPairingRequests] = createSignal<
    readonly PendingPairingRequestSummary[]
  >([]);
  const [pairedDevices, setPairedDevices] = createSignal<readonly PairedDeviceSummary[]>([]);
  const [harnessConfigsByNode, setHarnessConfigsByNode] = createSignal<
    Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>>
  >({});
  const [harnessCatalogByNode, setHarnessCatalogByNode] = createSignal<
    Readonly<Record<string, readonly HarnessCatalogEntry[]>>
  >({});
  const [activeHarnessNodeId, setActiveHarnessNodeId] = createSignal("");
  const [harnessBusy, setHarnessBusy] = createSignal(false);
  const [reloadEnvBusy, setReloadEnvBusy] = createSignal(false);
  const [reloadEnvResult, setReloadEnvResult] =
    createSignal<HarnessReloadEnvResult | null>(null);
  const [reloadEnvError, setReloadEnvError] = createSignal<string | null>(null);
  const [activeStorageNodeId, setActiveStorageNodeId] = createSignal("");
  const [doctorReport, setDoctorReport] = createSignal<HostDoctorSummary | null>(null);
  const [doctorBusy, setDoctorBusy] = createSignal(false);
  const [storageBusy, setStorageBusy] = createSignal(false);
  const [compactResult, setCompactResult] = createSignal<StorageCompactColdResult | null>(null);
  const [backupBusy, setBackupBusy] = createSignal(false);
  const [backupResult, setBackupResult] = createSignal<HostBackupCreatedResult | null>(null);
  const [backupError, setBackupError] = createSignal<string | null>(null);

  const storagePort = typeof window !== "undefined" ? window.localStorage : null;
  const [readingWidth, setReadingWidth] = createSignal<ReadingWidthPx>(
    loadPersistedReadingWidth(storagePort),
  );
  const [rightPanelOpen, setRightPanelOpen] = createSignal(
    typeof window !== "undefined" ? window.innerWidth >= 1140 : true,
  );
  const [leftSidebarOpen, setLeftSidebarOpen] = createSignal(
    typeof window !== "undefined" ? window.innerWidth >= 768 : true,
  );
  const [windowMaximized, setWindowMaximized] = createSignal(false);
  const [recentWorkspacesByNode, setRecentWorkspacesByNode] =
    createSignal<NodeRecentWorkspacesMap>(loadNodeRecentWorkspaces(storagePort));

  createEffect(() => {
    if (typeof document !== "undefined") {
      applyReadingWidthCssVariable(document.documentElement, readingWidth());
    }
  });

  const handleChangeReadingWidth = (next: ReadingWidthPx) => {
    setReadingWidth(next);
    savePersistedReadingWidth(storagePort, next);
  };

  const mockScope =
    typeof window !== "undefined"
      ? parseMockScopeFromSearch(window.location.search)
      : "local_owner";
  const mockBootOpts =
    typeof window !== "undefined"
      ? parseMockBootOptionsFromSearch(window.location.search)
      : {};

  let reqCounter = 0;
  let blobCounter = 0;
  let sessionLoadSeq = 0;
  let filesLoadSeq = 0;
  let snapshotLoadSeq = 0;
  let externalPreviewSeq = 0;
  let mounted = true;
  let lastProbeTriggerMs = 0;
  let composerFocusHandle: { focusProgrammatically: () => void; focusUser: () => void } | null = null;
  let scrollCanvasToBottomFn: (() => void) | null = null;
  let snapshotLoadController: AbortController | null = null;
  const [canvasShowScrollBottom, setCanvasShowScrollBottom] = createSignal(false);
  const [composerDockHeight, setComposerDockHeight] = createSignal(0);

  const nextRequestId = () => {
    reqCounter += 1;
    return `wb-${reqCounter}`;
  };

  const [localTransport, setLocalTransport] = createSignal<SessionTransportPort | null>(null);
  const [remoteTransportVersion, setRemoteTransportVersion] = createSignal(0);

  interface RemoteRuntimeHandle {
    readonly transport: SessionTransportPort;
    readonly scope: AccessScope;
    unsubSessions?: () => void;
    dispose: () => void;
  }
  const remoteRuntimes = new Map<string, RemoteRuntimeHandle>();

  const getTransportForNode = (nodeId: string | null | undefined): SessionTransportPort | null => {
    remoteTransportVersion();
    const nid = nodeId?.trim();
    if (!nid) {
      return localTransport();
    }
    if (store.state.localNodeId && nid === store.state.localNodeId) {
      return localTransport();
    }
    return remoteRuntimes.get(nid)?.transport ?? null;
  };

  const releaseBlobLease = (nodeId: string, blobId: string): void => {
    const targetTransport = getTransportForNode(nodeId);
    if (!targetTransport) return;
    const nodeEntry = store.state.nodesById[nodeId];
    if (!nodeEntry || !nodeEntry.connected || !canWriteSessions(nodeEntry.grantedScope)) {
      return;
    }
    void targetTransport
      .sendCommand(nextRequestId(), "blob_lease_release", { blobId })
      .catch(() => {});
  };
  const store = createWorkbenchStore({ releaseBlobLease });
  store.setSidebarViewMode(loadPersistedSidebarViewMode(storagePort));

  const escapeStack = createEscapeStack();
  const dummyPlatformTag = () => platform();
  const isTauriEnv =
    typeof window !== "undefined" &&
    "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>);
  const mockSession = !isTauriEnv ? createMockWorkbenchTransport(mockScope, mockBootOpts) : null;
  const bridge = createDesktopBridgePort(
    dummyPlatformTag,
    mockSession ? mockSession.host.createBridgeTestControl() : undefined,
  );

  const readMockBlobRangeFn =
    !bridge.isTauriRuntime && mockBootOpts.showcase
      ? mockSession?.host.readMockBlobRange
      : undefined;

  const showcaseMockFetch: typeof fetch | undefined = readMockBlobRangeFn
    ? async (input, init) => {
        const rawUrl =
          typeof input === "string"
            ? input
            : input instanceof URL
              ? input.toString()
              : input.url;
        const match = /\/__mock_blobs\/([^/?#]+)/.exec(rawUrl);
        if (match?.[1]) {
          const blobId = decodeURIComponent(match[1]);
          let rangeHeader: string | null = null;
          if (init?.headers instanceof Headers) {
            rangeHeader = init.headers.get("Range");
          } else if (Array.isArray(init?.headers)) {
            const pair = init.headers.find(([k]) => k.toLowerCase() === "range");
            rangeHeader = pair?.[1] ?? null;
          } else if (init?.headers && typeof init.headers === "object") {
            const entries = Object.entries(init.headers);
            const found = entries.find(([k]) => k.toLowerCase() === "range");
            rangeHeader = typeof found?.[1] === "string" ? found[1] : null;
          }
          const rangeMatch = rangeHeader
            ? /^bytes=(\d+)-(\d+)$/i.exec(rangeHeader.trim())
            : null;
          const start = rangeMatch ? Number.parseInt(rangeMatch[1] ?? "0", 10) : 0;
          const endInclusive = rangeMatch
            ? Number.parseInt(rangeMatch[2] ?? "262143", 10)
            : 262_143;
          const slice = readMockBlobRangeFn(blobId, start, endInclusive);
          if (slice) {
            const bodyBuf = slice.bytes.buffer.slice(
              slice.bytes.byteOffset,
              slice.bytes.byteOffset + slice.bytes.byteLength,
            ) as ArrayBuffer;
            return new Response(bodyBuf, {
              status: slice.status,
              headers: {
                "Content-Range": slice.contentRange,
              },
            });
          }
        }
        return globalThis.fetch(input, init);
      }
    : undefined;

  const loadBlobText = createWorkbenchBlobTextLoader({
    isTauriRuntime: bridge.isTauriRuntime,
    resolveBlobUrl: (nodeId, blobId) => bridge.resolveBlobUrl(nodeId, blobId),
    ...(showcaseMockFetch ? { fetchImpl: showcaseMockFetch } : {}),
  });

  const loadBlobRange: BlobRangeLoader = async (blobId, start, endInclusive) =>
    bridge.loadBlobRange(store.state.nodeId, blobId, start, endInclusive);

  const activeTransport = createMemo<SessionTransportPort | null>(() => {
    remoteTransportVersion();
    const activeId = store.state.activeNodeId;
    if (!activeId) return localTransport();
    if (store.state.localNodeId && activeId === store.state.localNodeId) {
      return localTransport();
    }
    return remoteRuntimes.get(activeId)?.transport ?? null;
  });

  const activeNodeEntry = createMemo(() =>
    store.state.activeNodeId ? (store.state.nodesById[store.state.activeNodeId] ?? null) : null,
  );
  const localHostEntry = createMemo(() =>
    store.state.localNodeId ? (store.state.nodesById[store.state.localNodeId] ?? null) : null,
  );

  const settingsScope = createMemo<AccessScope>(() =>
    resolveEffectiveSettingsScope({
      activeNodeScope: store.state.grantedScope,
      localHostScope: localHostEntry()?.grantedScope ?? null,
    }),
  );

  const canRead = createMemo(() => canReadSessions(store.state.grantedScope));
  const canWrite = createMemo(() => canWriteSessions(store.state.grantedScope));
  const isLocalOwnerActive = createMemo(() => {
    const activeId = store.state.activeNodeId;
    const localId = store.state.localNodeId;
    const isLocalNode = !activeId || (Boolean(localId) && activeId === localId);
    return isLocalNode && store.state.grantedScope === "local_owner";
  });
  const canManage = createMemo(() => canManageHost(settingsScope()));
  const settingsCaps = createMemo(() => resolveSettingsCapabilities(settingsScope()));

  const hasWritableOnlineNode = createMemo(() =>
    store.state.nodeOrder.some((nid) => {
      const entry = store.state.nodesById[nid];
      return Boolean(entry && entry.connected && canWriteSessions(entry.grantedScope));
    }),
  );

  const selectedSummary = createMemo(
    () => store.state.sessions.find((s) => s.sessionId === store.state.selectedSessionId) ?? null,
  );
  const activeTimeline = createMemo(() => {
    const sid = store.state.selectedSessionId;
    const nid = store.state.nodeId;
    if (!sid || !nid) return null;
    return store.state.timelinesByKey[makeSessionKey(nid, sid)] ?? null;
  });
  const [inspection, setInspection] = createSignal<{
    nodeId: string; sessionId: string; generation: TimelineGenerationToken | null;
    scope: string | null; key: string; anchor: number;
  } | null>(null);
  const setInspectedItem = (item: ProjectedTimelineItem | null) => {
    const timeline = activeTimeline();
    setInspection(item && timeline ? {
      nodeId: timeline.nodeId, sessionId: timeline.sessionId, generation: timeline.generation,
      scope: item.subagentSessionId, key: item.itemKey, anchor: item.anchorSeq,
    } : null);
  };
  const inspectedItem = createMemo(() => {
    const id = inspection();
    const timeline = activeTimeline();
    if (!id || !timeline || id.nodeId !== timeline.nodeId || id.sessionId !== timeline.sessionId ||
        id.generation !== timeline.generation) return null;
    const items = id.scope ? timeline.subagentTimelines[id.scope]?.items : timeline.mainItems;
    return items?.find(it => it.itemKey === id.key && it.anchorSeq === id.anchor) ?? null;
  });
  const pendingGates = createMemo(() => {
    const tl = activeTimeline();
    const nid = store.state.nodeId;
    if (!tl || !nid) return null;
    return store.getSessionPendingGates(nid, tl.sessionId);
  });
  const subagentEntries = createMemo(() =>
    deriveSubagentInspectorEntries(activeTimeline(), selectedSummary()),
  );

  const activeHarnessTargetNodeId = createMemo(
    () => activeHarnessNodeId() || store.state.localNodeId || store.state.activeNodeId || "",
  );

  const activeNodeHarnessConfigs = createMemo<readonly HarnessRuntimeConfigItem[]>(() => {
    const targetId = activeHarnessTargetNodeId();
    return targetId ? (harnessConfigsByNode()[targetId] ?? []) : [];
  });

  const activeNodeHarnessCatalog = createMemo<readonly HarnessCatalogEntry[]>(() => {
    const targetId = activeHarnessTargetNodeId();
    return targetId ? (harnessCatalogByNode()[targetId] ?? []) : [];
  });

  const setNodeHarnessConfigs = (
    nodeId: string,
    items: readonly HarnessRuntimeConfigItem[],
    catalog?: readonly HarnessCatalogEntry[],
  ) => {
    if (!nodeId) return;
    setHarnessConfigsByNode((prev) => ({
      ...prev,
      [nodeId]: items,
    }));
    if (catalog !== undefined) {
      setHarnessCatalogByNode((prev) => ({
        ...prev,
        [nodeId]: catalog,
      }));
    }
  };

  const clearNodeHarnessConfigs = (nodeId: string) => {
    if (!nodeId) return;
    setHarnessConfigsByNode((prev) => {
      if (!(nodeId in prev)) {
        return prev;
      }
      const next = { ...prev };
      delete next[nodeId];
      return next;
    });
    setHarnessCatalogByNode((prev) => {
      if (!(nodeId in prev)) {
        return prev;
      }
      const next = { ...prev };
      delete next[nodeId];
      return next;
    });
  };

  const refreshNodeHarnessConfigs = (nodeId: string) => {
    const nid = nodeId.trim();
    if (!nid || !mounted) return;
    const entry = store.state.nodesById[nid];
    if (!entry || !entry.connected || entry.grantedScope === "remote_notifier") {
      return;
    }
    const t = getTransportForNode(nid);
    if (!t) return;
    void t
      .sendCommand(nextRequestId(), "harness_config_list", {})
      .then((res) => {
        if (mounted) {
          setNodeHarnessConfigs(nid, res.harnesses, res.availableCatalog ?? []);
        }
      })
      .catch(() => {});
  };

  const enabledHarnesses = createMemo<readonly EnabledHarnessOption[]>(() => {
    const targetNodeId =
      store.state.externalPreviewThread?.nodeId ||
      store.state.activeNodeId ||
      store.state.nodeId ||
      store.state.localNodeId;
    const list = targetNodeId ? (harnessConfigsByNode()[targetNodeId] ?? []) : [];
    return list
      .filter((h) => h.enabled)
      .map((h) => ({
        harnessId: h.harnessId,
        defaultModel: h.capabilities.defaultModel ?? null,
      }));
  });

  const activeCapabilities = createMemo<HarnessCapabilities>(() => {
    const byNode = harnessConfigsByNode();
    const ext = store.state.externalPreviewThread;
    if (ext) {
      const targetNodeId = ext.nodeId || store.state.localNodeId;
      const cfg = targetNodeId
        ? byNode[targetNodeId]?.find((h) => h.harnessId === ext.harnessId)
        : undefined;
      if (cfg) {
        return cfg.capabilities;
      }
      const fallbackSess = store.state.nodesById[ext.nodeId]?.sessions.find(
        (s) => s.harnessId === ext.harnessId && s.capabilities,
      );
      if (fallbackSess?.capabilities) {
        return fallbackSess.capabilities;
      }
      return FALLBACK_HARNESS_CAPABILITIES;
    }
    const sess = selectedSummary();
    if (sess?.capabilities) {
      return sess.capabilities;
    }
    const hid = sess?.harnessId;
    const activeNodeId = store.state.nodeId || store.state.activeNodeId || store.state.localNodeId;
    if (hid && activeNodeId) {
      const cfg = byNode[activeNodeId]?.find((h) => h.harnessId === hid);
      if (cfg) {
        return cfg.capabilities;
      }
    }
    return FALLBACK_HARNESS_CAPABILITIES;
  });

  const hasRightPanel = createMemo(
    () =>
      canRead() &&
      store.state.externalPreviewThread === null &&
      selectedSummary() !== null,
  );

  const activeComposerScopeKey = createMemo(() => {
    const ext = store.state.externalPreviewThread;
    if (ext) return ext.key;
    const nid = store.state.nodeId;
    const sid = store.state.selectedSessionId;
    if (nid && sid) return makeSessionKey(nid, sid);
    return "__empty__";
  });

  const promptPending = createMemo(() => Boolean(store.prompts.state[activeComposerScopeKey()]?.pending));
  const currentComposerDraft = createMemo(() =>
    store.getComposerDraft(activeComposerScopeKey()),
  );

  const activePlanChecklist = createMemo(() =>
    extractLatestPlanChecklist(activeTimeline()),
  );

  const composerWorkspaceFiles = createMemo<readonly WorkspaceFileCandidate[]>(() =>
    workspaceFiles().map((f) => ({
      path: f.path,
      changeKind: f.changeKind ?? null,
      additions: f.additions ?? null,
      deletions: f.deletions ?? null,
      isBinary: isBinaryWorkspaceFile({ path: f.path }),
    })),
  );

  const commandCenterSessions = createMemo<readonly CommandCenterSessionEntry[]>(() => {
    const items: CommandCenterSessionEntry[] = [];
    for (const nid of store.state.nodeOrder) {
      const entry = store.state.nodesById[nid];
      if (!entry || !canReadSessions(entry.grantedScope)) continue;
      for (const s of entry.sessions) {
        items.push({
          nodeId: nid,
          nodeLabel: entry.label,
          summary: s,
        });
      }
    }
    return items;
  });

  const commandCenterFiles = createMemo<readonly CommandCenterWorkspaceFile[]>(() =>
    workspaceFiles().map((f) => ({
      path: f.path,
      changeKind: f.changeKind ?? null,
      additions: f.additions ?? undefined,
      deletions: f.deletions ?? undefined,
    })),
  );

  const nodeLabelsById = createMemo<Readonly<Record<string, string>>>(() => {
    const map: Record<string, string> = {};
    for (const nid of store.state.nodeOrder) {
      const entry = store.state.nodesById[nid];
      if (entry) {
        map[nid] = entry.label;
      }
    }
    return map;
  });

  const settingsEnvironmentNodes = createMemo<readonly SettingsEnvironmentNode[]>(() =>
    store.state.nodeOrder
      .map((nid) => store.state.nodesById[nid])
      .filter((e): e is NonNullable<typeof e> => Boolean(e))
      .map((e) => ({
        nodeId: e.nodeId,
        label: e.label,
        kind: e.kind,
        grantedScope: e.grantedScope,
        url: e.url || (e.kind === "local" ? "local://attached-owner-pipe" : ""),
        spkiGroupedFingerprint:
          e.spkiGroupedFingerprint ||
          formatSpkiGrouped(
            e.hostStatus?.identityFingerprint ?? "0".repeat(64),
          ),
        connected: e.connected,
        serverVersion:
          e.hostStatus?.productVersion ??
          (e.kind === "local" && e.connected
            ? (store.state.localHostProductVersion ?? undefined)
            : undefined),
        errorMessage: e.disconnectReason,
      })),
  );

  const sidebarActivityMetrics = createMemo(() =>
    buildSidebarPriorityModel({
      nodeOrder: store.state.nodeOrder,
      nodesById: store.state.nodesById,
      timelinesByKey: store.state.timelinesByKey,
      statusFilter: "all",
      nodeScope: store.state.sidebarNodeScope,
      collapsedSections: {},
    }),
  );

  const activeStorageStats = createMemo(() => {
    const targetId = activeStorageNodeId() || store.state.activeNodeId || store.state.nodeId;
    return targetId ? (store.state.nodesById[targetId]?.storageStats ?? null) : null;
  });

  let unsubSessionsWatch: (() => void) | null = null;
  let unsubHostWatch: (() => void) | null = null;
  let unsubPairedDevicesWatch: (() => void) | null = null;
  let unsubCloseGuard: (() => void) | null = null;
  let unsubRemoteNodeState: (() => void) | null = null;
  let unsubWindowResized: (() => void) | null = null;
  let activeStream: ManagedStreamSubscription | null = null;
  let disposeTransportHandle: (() => void) | null = null;

  const stopActiveStream = () => {
    if (activeStream) {
      activeStream.stop();
      activeStream = null;
    }
  };

  const [unsentEdit, setUnsentEdit] = createSignal<{ key: string; text: string } | null>(null);
  const clearInspectorAndModalsOnSessionSwitch = () => {
    setUnsentEdit(null);
    snapshotLoadController?.abort();
    snapshotLoadController = null;
    setCodeModalOpen(false);
    setCodeModalPath(null);
    setCodeModalSelection(null);
    setCodeModalSnapshot(null);
    setSubagentModalOpen(false);
    setActiveSubagentId(null);
    setSubagentModalFocusItemKey(null);
    setReturnToSubagentId(null);
    setReviewModalOpen(false);
    setReviewSubmitError(null);
  };

  const loadWorkspaceFiles = async (nodeId: string, sessionId: string) => {
    const t = getTransportForNode(nodeId);
    const entry = store.state.nodesById[nodeId];
    if (!t || !entry || !canReadSessions(entry.grantedScope)) {
      setWorkspaceFiles([]);
      setWorkspaceFilesTruncated(false);
      setWorkspaceFilesTotalCount(null);
      setWorkspaceFilesError(null);
      return;
    }
    const seq = ++filesLoadSeq;
    setLoadingWorkspaceFiles(true);
    setWorkspaceFilesError(null);
    try {
      const res = await t.sendCommand(nextRequestId(), "workspace_files_list", {
        sessionId,
        changedOnly: false,
        pathPrefix: null,
      });
      if (!mounted || seq !== filesLoadSeq) return;
      if (store.state.nodeId !== nodeId || store.state.selectedSessionId !== sessionId) return;
      setWorkspaceFiles(res.files);
      setWorkspaceFilesTruncated(res.truncated);
      setWorkspaceFilesTotalCount(res.totalCount ?? null);
    } catch (err) {
      if (!mounted || seq !== filesLoadSeq) return;
      setWorkspaceFiles([]);
      setWorkspaceFilesTruncated(false);
      setWorkspaceFilesTotalCount(null);
      setWorkspaceFilesError(err instanceof Error ? err.message : String(err));
    } finally {
      if (mounted && seq === filesLoadSeq) {
        setLoadingWorkspaceFiles(false);
      }
    }
  };

  const refreshLocalAdminState = async () => {
    const t = localTransport();
    if (!t || !canManage()) {
      return;
    }
    try {
      const [statusSnap, harnessList, gwStatus, pendingRes, devicesRes] = await Promise.all([
        t.sendCommand(nextRequestId(), "host_status", {}).catch(() => null),
        t.sendCommand(nextRequestId(), "harness_config_list", {}).catch(() => null),
        t.sendCommand(nextRequestId(), "remote_status", {}).catch(() => null),
        t.sendCommand(nextRequestId(), "pairing_requests_list", {}).catch(() => null),
        t.sendCommand(nextRequestId(), "device_list", {}).catch(() => null),
      ]);
      if (!mounted) return;
      if (statusSnap && store.state.localNodeId) {
        store.setHostStatus(statusSnap, store.state.localNodeId);
      }
      if (harnessList && store.state.localNodeId) {
        setNodeHarnessConfigs(
          store.state.localNodeId,
          harnessList.harnesses,
          harnessList.availableCatalog ?? [],
        );
      }
      if (gwStatus) {
        setGatewayStatus(gwStatus);
      }
      if (pendingRes) {
        setPendingPairingRequests(pendingRes.requests);
      }
      if (devicesRes) {
        setPairedDevices(devicesRes.devices);
      }
    } catch {
      // 管理面板辅助刷新失败时不阻塞主工作台。
    }
  };

  const loadSessionFirstScreenAndSubscribe = async (
    sessionId: string,
    targetNodeIdOverride?: string,
    expectedGeneration?: TimelineGenerationToken,
  ): Promise<boolean> => {
    const nid = targetNodeIdOverride ?? store.state.nodeId;
    const t = getTransportForNode(nid);
    if (!t || !nid || !mounted) {
      return false;
    }
    const loadSeq = ++sessionLoadSeq;
    setInspectedItem(null);
    const valid = () => mounted && sessionLoadSeq === loadSeq && getTransportForNode(nid) === t &&
      store.state.selectedSessionId === sessionId && store.state.nodeId === nid;
    const applyInitialPage = async (first: SessionHistoryPageResult, reset = false) => {
      if (!reset && expectedGeneration && first.generation !== expectedGeneration) return false;
      let page = first;
      const pages: SessionHistoryPageResult[] = [];
      const seen = new Set<string>();
      while (valid() && (!reset || activeTimeline()?.generation === first.generation) &&
        page.sessionId === sessionId && page.generation === first.generation &&
        page.boundarySeq === first.boundarySeq && page.subagentSessionId == null) {
        if (page.hasWriteGap) {
          if (!expectedGeneration || reset) store.mergeHistoryPage(nid, page, { historicalOnly: true });
          store.setStatusBanner("历史存在写入缺口，部分内容不可用，订阅已暂停");
          return false;
        }
        if (page.boundarySeq == null || !Number.isSafeInteger(page.boundarySeq) ||
            page.firstTurnComplete == null || page.lastTurnComplete == null || first.lastTurnComplete !== true) break;
        pages.push(page);
        if (page.firstTurnComplete) {
          if (store.commitInitialHistory(nid, sessionId, pages)) return true;
          break;
        }
        const continuation = page.nextContinuation;
        if (!continuation || seen.has(continuation)) break;
        seen.add(continuation);
        page = await t.sendCommand(nextRequestId(), "session_history_page", {
          sessionId, generation: first.generation ?? null, subagentSessionId: null,
          direction: "backward_from_latest", continuation, turnsPerPage: 10,
        });
      }
      if (valid()) store.setStatusBanner("历史页不完整，请重新加载");
      return false;
    };
    stopActiveStream();
    store.setLoadingHistory(true);
    try {
      const listSubagents = () => t.sendCommand(nextRequestId(), "session_subagents_list", {
        sessionId, generation: expectedGeneration ?? null, parentSessionId: null,
      });
      const [firstPage, subagents] = await Promise.all([
        t.sendCommand(nextRequestId(), "session_history_page", {
          sessionId,
          generation: expectedGeneration ?? null,
          subagentSessionId: null,
          direction: "backward_from_latest",
          cursorTurn: null,
          turnsPerPage: 10,
        }),
        expectedGeneration ? null : listSubagents(),
      ]);
      if (!valid() || !await applyInitialPage(firstPage) || !valid()) return false;
      if (subagents?.sessionId === sessionId && subagents.generation === firstPage.generation) {
        store.mergeSubagentsList(nid, subagents);
      }
      void loadWorkspaceFiles(nid, sessionId);

      const timeline = store.state.timelinesByKey[makeSessionKey(nid, sessionId)];
      const initialCursor =
        timeline?.generation && timeline.lastEventSeq > 0
          ? {
              generation: timeline.generation,
              lastEventSeq: timeline.lastEventSeq,
            }
          : null;

      stopActiveStream();
      const stream = createStreamWithRecovery({
        transport: t,
        sessionId,
        initialCursor,
        createRequestId: nextRequestId,
        getExpandedSubagentIds: () => {
          const id = activeSubagentId();
          return subagentModalOpen() && id ? [id] : [];
        },
        onDelta: (frame) => {
          store.mergeStreamDelta(nid, frame);
          if (frame.delta.kind === "file_diff" && frame.delta.isComplete) {
            void loadWorkspaceFiles(nid, sessionId);
          }
        },
        onReset: async (newGeneration: TimelineGenerationToken) => {
          if (!valid()) return;
          setInspectedItem(null);
          store.resetGeneration(nid, sessionId, newGeneration);
          const refreshed = await t.sendCommand(nextRequestId(), "session_history_page", {
            sessionId,
            generation: newGeneration,
            subagentSessionId: null,
            direction: "backward_from_latest",
            cursorTurn: null,
            turnsPerPage: 10,
          });
          if (!valid() || activeTimeline()?.generation !== newGeneration ||
              refreshed.generation !== newGeneration || !await applyInitialPage(refreshed, true)) {
            throw new Error("换代后历史不完整");
          }
        },
        maxPages: 3,
        onRecoveryProgress: async () => {
          if (valid()) store.setStatusBanner("正在继续补齐历史，尚未恢复订阅");
          await new Promise<void>(resolve => window.setTimeout(resolve, 0));
        },
        onGap: () => {
          if (valid()) store.setStatusBanner("历史存在缺口，订阅已暂停，请重新加载");
        },
        onRecovered: (recovered) => {
          if (!valid()) throw new Error("会话已切换");
          // 退订补页期间会话摘要仍可能先收到换代，旧页不能再推进游标。
          const currentGeneration = selectedSummary()?.generation;
          if (currentGeneration && currentGeneration !== recovered.generation) {
            throw new Error("会话已换代，旧订阅未恢复，请重新加载");
          }
          store.commitRecovery(nid, sessionId, recovered);
          store.setStatusBanner("历史已补齐");
        },
        onError: (err) => {
          if (valid()) store.setStatusBanner(`流式订阅异常：${err.message}`);
        },
      });
      activeStream = stream;
      const sent = stream.initialSend();
      if (!sent) return false;
      await sent;
      const attached = () => valid() && activeStream === stream && stream.initialSend() === sent;
      if (!attached()) return false;
      if (!expectedGeneration) return true;
      // 回退后按同一连接排序。ingress 在处理下一帧前登记订阅或入队拒绝，
      // 因此订阅帧发出后才查询子索引，并在其返回后检查拒绝和目标代际。
      const index = await listSubagents();
      const matches = () => attached() && activeTimeline()?.generation === expectedGeneration &&
        !activeTimeline()?.hasWriteGap;
      if (!matches() || index.sessionId !== sessionId || index.generation !== expectedGeneration) return false;
      store.mergeSubagentsList(nid, index);
      return matches();
    } catch (err) {
      if (mounted && loadSeq === sessionLoadSeq) {
        store.setStatusBanner(
          `加载会话快照失败：${err instanceof Error ? err.message : String(err)}`,
        );
      }
      return false;
    } finally {
      if (mounted && loadSeq === sessionLoadSeq) {
        store.setLoadingHistory(false);
      }
    }
  };

  const handleSelectSession = (nodeId: string, sessionId: string) => {
    const isSameNode = !nodeId || nodeId === store.state.nodeId;
    if (
      isSameNode &&
      store.state.selectedSessionId === sessionId &&
      store.state.externalPreviewThread === null
    ) {
      return;
    }
    externalPreviewSeq += 1;
    clearInspectorAndModalsOnSessionSwitch();
    if (nodeId && nodeId !== store.state.nodeId) {
      store.selectNodeAndSession(nodeId, sessionId);
      void loadSessionFirstScreenAndSubscribe(sessionId, nodeId);
      return;
    }
    store.selectSession(sessionId, nodeId);
    void loadSessionFirstScreenAndSubscribe(sessionId, nodeId);
  };

  const teardownRemoteRuntime = (targetNodeId: string) => {
    clearNodeHarnessConfigs(targetNodeId);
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
    const welcome: WelcomeFrame = {
      nodeId: snap.nodeId,
      protocolVersion: 1,
      productVersion: "0.1.0",
      grantedScope: remoteScope,
      acceptedFeatures: [...snap.acceptedFeatures],
    };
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
        const [list, harnessList] = await Promise.all([
          rTransport.sendCommand(nextRequestId(), "session_list", {
            includeArchived: store.state.includeArchived,
          }),
          rTransport.sendCommand(nextRequestId(), "harness_config_list", {}).catch(() => null),
        ]);
        if (!mounted || !remoteRuntimes.has(snap.nodeId)) return;
        if (harnessList) {
          setNodeHarnessConfigs(
            snap.nodeId,
            harnessList.harnesses,
            harnessList.availableCatalog ?? [],
          );
        }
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

  const connectAndBootstrap = async (activeLocalTransport: SessionTransportPort) => {
    setLocalTransport(activeLocalTransport);
    const welcome = await activeLocalTransport.handshake({
      protocolVersion: 1,
      productVersion: "0.1.0",
      clientKind: "local_workbench",
      features: ["cursor_stream", "sessions_summary"],
    });
    if (!mounted) return;

    store.setConnected(welcome.nodeId, welcome.grantedScope);
    if (!activeStorageNodeId()) {
      setActiveStorageNodeId(welcome.nodeId);
    }
    if (!activeHarnessNodeId()) {
      setActiveHarnessNodeId(welcome.nodeId);
    }
    const scope = welcome.grantedScope;

    if (canReadSessions(scope) || canManageHost(scope)) {
      unsubHostWatch = activeLocalTransport.subscribeWatch("host_status", (frame) => {
        store.setHostStatus(frame.state, welcome.nodeId);
      });
    }
    if (canManageHost(scope)) {
      unsubPairedDevicesWatch = activeLocalTransport.subscribeWatch("paired_devices", (frame) => {
        if (mounted) {
          setPairedDevices(frame.state);
        }
      });
      await refreshLocalAdminState();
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
      if (!canManageHost(scope)) {
        void activeLocalTransport
          .sendCommand(nextRequestId(), "harness_config_list", {})
          .then((harnessList) => {
            if (mounted) {
              setNodeHarnessConfigs(
                welcome.nodeId,
                harnessList.harnesses,
                harnessList.availableCatalog ?? [],
              );
            }
          })
          .catch(() => {});
      }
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
        store.setDisconnected(reason, store.state.localNodeId ?? undefined);
      });
      return handle.transport;
    }
    const rebuilt = mockSession
      ? mockSession.host.createTransport()
      : createMockWorkbenchTransport(mockScope, mockBootOpts).transport;
    disposeTransportHandle = () => rebuilt.dispose();
    rebuilt.onDisconnected((reason) => {
      store.setDisconnected(reason, store.state.localNodeId ?? undefined);
    });
    return rebuilt;
  };

  const applyBootstrapResult = async (boot: DesktopBootstrapState) => {
    if (boot.platform) {
      setPlatform(boot.platform);
    }
    store.setStartupMeta({
      desktopDeviceId: boot.desktopDeviceId,
      desktopKeyProtectionLevel: boot.desktopKeyProtectionLevel,
      desktopKeyError: boot.desktopKeyError,
      ...extractBootstrapVersionMeta(boot),
    });
    if (boot.desktopKeyError) {
      store.setStatusBanner(`桌面设备密钥提示：${boot.desktopKeyError}`);
    }

    const remoteList = boot.remoteNodes ?? [];
    for (const remoteSnap of remoteList) {
      await syncRemoteNodeConnection(remoteSnap);
    }

    const activeLocal = buildTransportFromRuntime();
    await connectAndBootstrap(activeLocal);
  };

  const triggerThrottledRemoteProbe = () => {
    const now = Date.now();
    if (now - lastProbeTriggerMs < 1000) return;
    lastProbeTriggerMs = now;
    void bridge.probeRemoteConnections().catch(() => {});
  };

  onMount(() => {
    let alive = true;
    const onWindowOnline = () => triggerThrottledRemoteProbe();
    const onWindowFocus = () => triggerThrottledRemoteProbe();
    const onVisibilityChange = () => {
      if (typeof document === "undefined" || document.visibilityState === "visible") {
        triggerThrottledRemoteProbe();
      }
    };

    if (typeof window !== "undefined") {
      window.addEventListener("online", onWindowOnline);
      window.addEventListener("focus", onWindowFocus);
    }
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibilityChange);
    }

    const init = async () => {
      try {
        if (bridge.isTauriRuntime) {
          void bridge
            .isWindowMaximized()
            .then((max) => {
              if (alive) {
                setWindowMaximized(max);
              }
            })
            .catch(() => {});
          unsubWindowResized = await bridge.onWindowResized(() => {
            void bridge
              .isWindowMaximized()
              .then((max) => {
                if (alive) {
                  setWindowMaximized(max);
                }
              })
              .catch(() => {});
          });
          if (!alive) {
            unsubWindowResized?.();
            unsubWindowResized = null;
            return;
          }
        }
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
          unsubWindowResized?.();
          unsubWindowResized = null;
          return;
        }
        const boot = await bridge.bootstrap();
        if (!alive) return;
        await applyBootstrapResult(boot);
      } catch (err) {
        if (!alive) return;
        store.setDisconnected(err instanceof Error ? err.message : String(err));
      }
    };
    void init();

    onCleanup(() => {
      alive = false;
      mounted = false;
      snapshotLoadController?.abort();
      if (typeof window !== "undefined") {
        window.removeEventListener("online", onWindowOnline);
        window.removeEventListener("focus", onWindowFocus);
      }
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
      activeStream?.stop();
      activeStream = null;
      unsubSessionsWatch?.();
      unsubHostWatch?.();
      unsubPairedDevicesWatch?.();
      unsubCloseGuard?.();
      unsubRemoteNodeState?.();
      unsubWindowResized?.();
      disposeTransportHandle?.();
      for (const rId of [...remoteRuntimes.keys()]) {
        teardownRemoteRuntime(rId);
      }
    });
  });

  // -------------------------------------------------------------------------
  // 生命周期：关窗确认 / 重连本机 & 远程节点
  // -------------------------------------------------------------------------
  const handleReconnectHost = async () => {
    if (reconnecting()) return;
    setReconnecting(true);
    setEnvBusy(true);
    try {
      stopActiveStream();
      unsubSessionsWatch?.();
      unsubSessionsWatch = null;
      unsubHostWatch?.();
      unsubHostWatch = null;
      unsubPairedDevicesWatch?.();
      unsubPairedDevicesWatch = null;
      disposeTransportHandle?.();
      disposeTransportHandle = null;
      setLocalTransport(null);
      store.resetForReconnect();

      const boot = await bridge.reconnectHost();
      store.setStartupMeta({
        desktopDeviceId: boot.desktopDeviceId,
        desktopKeyProtectionLevel: boot.desktopKeyProtectionLevel,
        desktopKeyError: boot.desktopKeyError,
        ...extractBootstrapVersionMeta(boot),
      });
      if (!boot.connected) {
        throw new Error("重连后宿主仍处于未就绪状态");
      }
      const rebuilt = buildTransportFromRuntime();
      await connectAndBootstrap(rebuilt);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      store.setDisconnected(msg, store.state.localNodeId ?? undefined);
      store.setStatusBanner(`宿主重连失败：${msg}`);
    } finally {
      setReconnecting(false);
      setEnvBusy(false);
    }
  };

  const handleReconnectRemoteNode = async (targetNodeId: string) => {
    setEnvBusy(true);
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
      setEnvBusy(false);
    }
  };

  const handleProbeNode = async (nodeId: string) => {
    setProbingNodeIds((prev) => {
      const next = new Set(prev);
      next.add(nodeId);
      return next;
    });
    try {
      if (store.state.localNodeId && nodeId === store.state.localNodeId) {
        await handleReconnectHost();
      } else {
        await handleReconnectRemoteNode(nodeId);
      }
    } finally {
      setProbingNodeIds((prev) => {
        const next = new Set(prev);
        next.delete(nodeId);
        return next;
      });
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

  // -------------------------------------------------------------------------
  // 侧栏与会话生命周期操作（F-03）
  // -------------------------------------------------------------------------
  const refreshSessionsForNode = async (nodeId: string, includeArchived: boolean) => {
    const t = getTransportForNode(nodeId);
    const entry = store.state.nodesById[nodeId];
    if (!t || !entry || !entry.connected || !canReadSessions(entry.grantedScope)) {
      return;
    }
    const list = await t.sendCommand(nextRequestId(), "session_list", {
      includeArchived,
    });
    if (mounted) {
      store.setSessions(list.sessions, nodeId);
    }
  };

  const handleSelectStatusFilter = (filter: typeof store.state.sidebarStatusFilter) => {
    const prevArchived = store.state.includeArchived;
    store.applySidebarFilter(filter, store.state.sidebarNodeScope);
    if (filter === "archived" && !prevArchived) {
      store.setIncludeArchived(true);
      for (const nid of store.state.nodeOrder) {
        void refreshSessionsForNode(nid, true).catch(() => {});
      }
    }
  };

  const handleSelectSidebarViewMode = (mode: SidebarViewMode) => {
    const prevArchived = store.state.includeArchived;
    store.setSidebarViewMode(mode);
    if (mode === "hierarchy" || mode === "priority") {
      savePersistedSidebarViewMode(storagePort, mode);
    }
    if (mode === "archived" && !prevArchived) {
      store.setIncludeArchived(true);
      for (const nid of store.state.nodeOrder) {
        void refreshSessionsForNode(nid, true).catch(() => {});
      }
    }
  };

  const handleListExternalSessions = async (
    nodeId: string,
    workspacePath: string,
    harnessId: string,
    cursor: string | null,
  ): Promise<ExternalSessionsListResult> => {
    const t = getTransportForNode(nodeId);
    if (!t) {
      throw new Error(`节点 ${nodeId} 尚未建立通信通道`);
    }
    return t.sendCommand(nextRequestId(), "external_sessions_list", {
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
    const t = getTransportForNode(nodeId);
    if (!t) return;
    const seq = ++externalPreviewSeq;
    try {
      const res = await t.sendCommand(nextRequestId(), "external_session_preview", {
        workspacePath,
        harnessId: item.harnessId,
        nativeSessionId: item.nativeSessionId,
      });
      if (!mounted || seq !== externalPreviewSeq) {
        return;
      }
      clearInspectorAndModalsOnSessionSwitch();
      store.openExternalPreviewThread({
        nodeId,
        harnessId: item.harnessId,
        nativeSessionId: item.nativeSessionId,
        workspacePath,
        title: item.title ?? item.nativeSessionId,
        items: res.items,
        truncated: res.truncated,
      });
    } catch (err) {
      if (mounted && seq === externalPreviewSeq) {
        store.setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    }
  };

  const handleChangeModel = async (nextModel: string): Promise<void> => {
    await handleUpdateSessionConfig({ model: nextModel });
  };

  const handleChangePermissionMode = async (nextMode: string): Promise<void> => {
    await handleUpdateSessionConfig({ permissionMode: nextMode });
  };

  const handleUnarchiveSelectedSession = async (): Promise<void> => {
    const sid = store.state.selectedSessionId;
    if (sid) {
      await handleUnarchiveSession(store.state.nodeId, sid);
    }
  };

  const handleRegisterExternalPreview = async (): Promise<void> => {
    await handleAdoptExternalPreview({
      text: null,
      attachmentBlobIds: [],
      effort: null,
    });
  };

  const handleSendExternalPreview = async (payload: {
    readonly text: string;
    readonly attachmentBlobIds: readonly string[];
    readonly effort: string | null;
  }): Promise<void> => {
    await handleAdoptExternalPreview({
      text: payload.text,
      attachmentBlobIds: payload.attachmentBlobIds,
      effort: payload.effort,
    });
  };

  const handleAdoptExternalPreview = async (payload: {
    readonly text: string | null;
    readonly attachmentBlobIds: readonly string[];
    readonly effort: string | null;
  }) => {
    if (externalRegisterBusy()) return;
    const ext = store.state.externalPreviewThread;
    if (!ext) return;
    const targetNode = store.state.nodesById[ext.nodeId];
    if (!targetNode || !canWriteSessions(targetNode.grantedScope)) return;
    const t = getTransportForNode(ext.nodeId);
    if (!t) return;
    setExternalRegisterBusy(true);
    try {
      const res = await t.sendCommand(nextRequestId(), "external_session_prompt", {
        workspacePath: ext.workspacePath,
        harnessId: ext.harnessId,
        nativeSessionId: ext.nativeSessionId,
        title: ext.title,
        text: payload.text,
        attachmentBlobIds: [...payload.attachmentBlobIds],
        effort: payload.effort,
      });
      setAdoptedNativeIds((prev) => {
        const next = new Set(prev);
        next.add(ext.nativeSessionId);
        return next;
      });
      await refreshSessionsForNode(ext.nodeId, store.state.includeArchived);
      store.adoptExternalPreviewThread(res.sessionId);
      await loadSessionFirstScreenAndSubscribe(res.sessionId, ext.nodeId);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setExternalRegisterBusy(false);
    }
  };

  const handleListDirectories = async (nodeId: string, path: string | null) => {
    const t = getTransportForNode(nodeId);
    if (!t) {
      throw new Error("当前节点未在线或传输通道尚未就绪");
    }
    return t.sendCommand(nextRequestId(), "host_list_directories", { path });
  };

  const handleCreateDirectory = async (nodeId: string, parentPath: string, name: string) => {
    const t = getTransportForNode(nodeId);
    if (!t) {
      throw new Error("当前节点未在线或传输通道尚未就绪");
    }
    return t.sendCommand(nextRequestId(), "host_create_directory", { parentPath, name });
  };

  const openNewSessionModal = (initialNodeId: string | null, initialDir: string | null) => {
    setNewSessionSubmitError(null);
    setNewModalState({ open: true, initialNodeId, initialDir });
  };

  const closeNewSessionModal = () => {
    setNewSessionSubmitError(null);
    setNewModalState({ open: false, initialNodeId: null, initialDir: null });
  };

  const handleNewSessionSubmit = async (params: NewSessionSubmitParams) => {
    const targetNode = store.state.nodesById[params.nodeId];
    if (!targetNode || !canWriteSessions(targetNode.grantedScope)) {
      setNewSessionSubmitError("当前所选环境节点无会话写入权限，无法创建会话");
      return;
    }
    const t = getTransportForNode(params.nodeId);
    if (!t) return;
    setNewSessionSubmitError(null);
    setSessionModalBusy(true);
    try {
      const created = await t.sendCommand(nextRequestId(), "session_create", {
        workspacePath: params.workspacePath,
        harnessId: params.harnessId,
        title: params.title,
        model: params.model ?? null,
        permissionMode: params.permissionMode ?? null,
        useWorktree: params.useWorktree,
        baseBranch: params.baseBranch,
        newBranch: params.newBranch,
      });
      const nextRecent = recordNodeRecentWorkspace(
        recentWorkspacesByNode(),
        params.nodeId,
        params.workspacePath,
      );
      setRecentWorkspacesByNode(nextRecent);
      saveNodeRecentWorkspaces(storagePort, nextRecent);
      await refreshSessionsForNode(params.nodeId, store.state.includeArchived);
      closeNewSessionModal();
      clearInspectorAndModalsOnSessionSwitch();
      store.selectNodeAndSession(params.nodeId, created.sessionId);
      await loadSessionFirstScreenAndSubscribe(created.sessionId, params.nodeId);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setNewSessionSubmitError(msg);
    } finally {
      setSessionModalBusy(false);
    }
  };

  const handleRenameConfirm = async (
    nodeId: string,
    sessionId: string,
    title: string | null,
  ) => {
    const t = getTransportForNode(nodeId);
    if (!t) return;
    setSessionModalBusy(true);
    try {
      await t.sendCommand(nextRequestId(), "session_rename", { sessionId, title });
      await refreshSessionsForNode(nodeId, store.state.includeArchived);
      setRenameTarget(null);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setSessionModalBusy(false);
    }
  };

  const handleForkSubmit = async (payload: ForkSessionSubmitPayload) => {
    const t = getTransportForNode(payload.nodeId);
    if (!t) return;
    setSessionModalBusy(true);
    try {
      let nextSid: string;
      if (payload.kind === "native_fork") {
        const forked = await t.sendCommand(nextRequestId(), "session_fork", {
          sessionId: payload.sourceSessionId,
          useWorktree: true,
          baseBranch: payload.baseBranch,
          newBranch: payload.newBranch,
        });
        nextSid = forked.forkedSessionId;
      } else {
        const created = await t.sendCommand(nextRequestId(), "session_create", {
          workspacePath: payload.workspacePath,
          harnessId: payload.harnessId,
          title: payload.title,
          useWorktree: true,
          baseBranch: payload.baseBranch,
          newBranch: payload.newBranch,
        });
        nextSid = created.sessionId;
      }
      await refreshSessionsForNode(payload.nodeId, store.state.includeArchived);
      setForkTarget(null);
      clearInspectorAndModalsOnSessionSwitch();
      store.selectNodeAndSession(payload.nodeId, nextSid);
      await loadSessionFirstScreenAndSubscribe(nextSid, payload.nodeId);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setSessionModalBusy(false);
    }
  };

  const handleUnarchiveSession = async (nodeId: string, sessionId: string) => {
    const t = getTransportForNode(nodeId);
    if (!t) return;
    try {
      await t.sendCommand(nextRequestId(), "session_archive", {
        sessionId,
        archived: false,
        cleanupWorktree: false,
      });
      await refreshSessionsForNode(nodeId, store.state.includeArchived);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleArchiveDeleteConfirm = async (params: {
    readonly mode: ArchiveDeleteModalMode;
    readonly nodeId: string;
    readonly sessionId: string;
    readonly cleanupWorktree: boolean;
  }) => {
    const t = getTransportForNode(params.nodeId);
    if (!t) return;
    setSessionModalBusy(true);
    try {
      if (params.mode === "archive") {
        await t.sendCommand(nextRequestId(), "session_archive", {
          sessionId: params.sessionId,
          archived: true,
          cleanupWorktree: params.cleanupWorktree,
        });
        await refreshSessionsForNode(params.nodeId, store.state.includeArchived);
      } else {
        await t.sendCommand(nextRequestId(), "session_delete_hard", {
          sessionId: params.sessionId,
          cleanupWorktree: params.cleanupWorktree,
        });
        if (store.state.selectedSessionId === params.sessionId && store.state.nodeId === params.nodeId) {
          stopActiveStream();
          clearInspectorAndModalsOnSessionSwitch();
        }
        store.removeSessionLocally(params.nodeId, params.sessionId);
        if (store.state.selectedSessionId && store.state.nodeId === params.nodeId) {
          await loadSessionFirstScreenAndSubscribe(store.state.selectedSessionId, params.nodeId);
        }
      }
      setArchiveTarget(null);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setSessionModalBusy(false);
    }
  };

  // -------------------------------------------------------------------------
  // 对话时间线与输入坞交互（F-04 / F-05）
  // -------------------------------------------------------------------------
  const loadHistory = async (subagentSessionId: string | null, first = false) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    const nid = store.state.nodeId;
    const timeline = activeTimeline();
    if (!t || !sid || !nid || !timeline) return;
    const generation = timeline.generation;
    const loadSeq = sessionLoadSeq;
    const sub = subagentSessionId ? timeline.subagentTimelines[subagentSessionId] : null;
    const continuation = first ? null :
      subagentSessionId ? sub?.nextContinuation : timeline.mainNextContinuation;
    const cursorTurn = first ? 0 :
      subagentSessionId ? sub?.nextCursorTurn : timeline.mainNextCursorTurn;
    if (!continuation && cursorTurn == null) return;
    const valid = () => mounted && sessionLoadSeq === loadSeq && store.state.nodeId === nid &&
      store.state.selectedSessionId === sid && activeTimeline()?.generation === generation;
    try {
      const page = await t.sendCommand(nextRequestId(), "session_history_page", {
        sessionId: sid, generation, subagentSessionId,
        direction: subagentSessionId ? "forward_from_first" : "backward_from_latest",
        ...(continuation ? { continuation } : { cursorTurn: cursorTurn ?? null }),
        turnsPerPage: 10,
      });
      if (!valid() || page.sessionId !== sid || page.generation !== generation ||
          (page.subagentSessionId ?? null) !== subagentSessionId) return;
      store.mergeHistoryPage(nid, page, { historicalOnly: true });
    } catch (err) {
      if (!valid()) return;
      if (continuation && err instanceof Error && err.message.includes("history_restart_required")) {
        store.setStatusBanner("历史位置已过期，正在重新加载");
        if (subagentSessionId) await loadHistory(subagentSessionId, true);
        else await loadSessionFirstScreenAndSubscribe(sid, nid);
      } else store.setStatusBanner("历史读取失败，请重试");
    }
  };
  const handleLoadOlderTurns = async () => {
    if (loadingOlder()) return;
    setLoadingOlder(true);
    try {
      await loadHistory(null);
    } finally {
      setLoadingOlder(false);
    }
  };
  const handleExpandSubagent = (id: string) => loadHistory(id, true);
  const handleLoadMoreSubagent = (id: string) => loadHistory(id);

  const handleDecideApproval = async (
    approvalId: string,
    decision: PermissionDecisionInput,
  ) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !canWrite()) return;
    await t.sendCommand(nextRequestId(), "approval_decide", {
      sessionId: sid,
      approvalId,
      decision,
    });
  };

  const handleRespondElicitation = async (
    elicitationId: string,
    decision: ElicitationDecisionInput,
  ) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !canWrite()) return;
    await t.sendCommand(nextRequestId(), "elicitation_respond", {
      sessionId: sid,
      elicitationId,
      decision,
    });
  };

  const handleOpenElicitationUrl = async (elicitationId: string) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !isLocalOwnerActive()) return;
    await t.sendCommand(nextRequestId(), "elicitation_open_url", {
      sessionId: sid,
      elicitationId,
    });
  };

  const handleEditMessage = (item: ProjectedTimelineItem) => {
    const nid = store.state.nodeId;
    const sid = store.state.selectedSessionId;
    const t = activeTransport();
    const load = sessionLoadSeq;
    const key = nid && sid ? makeSessionKey(nid, sid) : null;
    const draft = key ? store.state.composerDraftsByKey[key] : undefined;
    let editLoad = load;
    const same = () => mounted && activeTransport() === t && store.state.nodeId === nid &&
      store.state.selectedSessionId === sid && !store.state.externalPreviewThread &&
      canWrite() && (activeNodeEntry()?.connected ?? store.state.connected) && !selectedSummary()?.archived;
    return bindMessageEdit(item, {
      target: () => {
        const timeline = activeTimeline();
        const session = selectedSummary();
        if (!same() || !nid || !sid || !t || !session || session.isRunning ||
            !activeCapabilities().supportsRevert || !timeline?.generation ||
            timeline.generation !== session.generation || timeline.nodeId !== nid ||
            timeline.sessionId !== sid) return null;
        return { nodeId: nid, sessionId: sid, transport: t, load: sessionLoadSeq,
          generation: timeline.generation, items: timeline.mainItems };
      },
      requestId: nextRequestId,
      effort: activeComposerEffort,
      refresh: async generation => {
        if (!same() || !sid || !nid || load !== sessionLoadSeq) return false;
        editLoad = load + 1;
        const refreshed = await loadSessionFirstScreenAndSubscribe(sid, nid, generation);
        return refreshed && same() && sessionLoadSeq === editLoad && activeTimeline()?.generation === generation;
      },
      unsent: (text, reason) => {
        if (!same() || !key || sessionLoadSeq !== editLoad) return;
        const current = store.state.composerDraftsByKey[key];
        const message = reason === "refresh" ? "已回退，刷新失败，未自动重发。" : "重发失败，请核对历史。";
        if (current !== draft || current?.text || current?.mentions.length || current?.pendingAttachments.length) {
          setUnsentEdit({ key, text });
          store.setStatusBanner(message + "已保留当前草稿。");
        } else {
          store.setDraftText(text, key);
          store.setStatusBanner(message + "未发内容已放回输入框。");
          composerFocusHandle?.focusUser();
        }
      },
      expired: () => {
        if (mounted) store.setStatusBanner("原消息或连接已变化，编辑已失效，请重新打开原消息。");
      },
    });
  };

  const handleUploadAttachment = async (file: File): Promise<PendingAttachmentChip> => {
    const scope = activeScopeForComposer();
    if (!scope.nodeConnected || !scope.canWrite) {
      throw new Error("当前节点离线或处于只读权限，禁止上传附件租约");
    }
    if (file.size > MAX_EPHEMERAL_BLOB_BYTES) {
      throw new Error(`附件 ${file.name} 超过 16 MiB 硬上限，已拦截上传`);
    }
    blobCounter += 1;
    const blobId = makeSafeBlobId(blobCounter);
    const scopeKey = activeComposerScopeKey();
    const buf = new Uint8Array(await file.arrayBuffer());
    const staged = await bridge.stageEphemeralBlob({
      blobId,
      mediaType: file.type || "application/octet-stream",
      bytes: buf,
      ttlSeconds: 600,
      nodeId: scope.nodeId || undefined,
    });
    const chip: PendingAttachmentChip = {
      blobId: staged.blobId,
      name: file.name,
      mediaType: staged.mediaType,
      byteLen: staged.byteLen,
    };
    if (scopeKey !== activeComposerScopeKey() || store.prompts.state[scopeKey]?.pending) {
      releaseBlobLease(scope.nodeId, staged.blobId);
      return chip;
    }
    store.addPendingAttachment(chip, scopeKey);
    return chip;
  };

  const handleSendPrompt = async (payload: OutboundComposerPrompt, fromComposer = true) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    const scopeKey = activeComposerScopeKey();
    if (!t || !sid || !canWrite()) return;
    const summary = selectedSummary();
    const hasPendingGates =
      (summary?.pendingApprovals ?? 0) > 0 ||
      (pendingGates()?.pendingElicitations.length ?? 0) > 0;
    if (hasPendingGates && summary?.isRunning !== true) {
      store.setStatusBanner(
        "当前存在待确认提问或待审批门禁，请先处理待决事项或取消本轮后再发送。",
      );
      return;
    }
    if (!store.state.connected || summary?.archived || store.state.externalPreviewThread) return;
    const finish = store.prompts.begin(scopeKey, fromComposer);
    if (!finish) return;
    try {
      await t.sendCommand(nextRequestId(), "session_prompt", {
        sessionId: sid,
        text: payload.text,
        attachmentBlobIds: [...payload.attachmentBlobIds],
        effort: payload.effort,
      });
      finish();
    } catch (err) {
      finish(promptFailure(err));
    }
  };

  const handleSteerPrompt = async (payload: OutboundComposerPrompt) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    const scopeKey = activeComposerScopeKey();
    if (!t || !sid || !canWrite()) return;
    const summary = selectedSummary();
    if (summary?.isRunning !== true) {
      store.setStatusBanner("当前会话未处于运行回合中，无法执行实时转向纠偏。");
      return;
    }
    store.consumeComposerDraft(scopeKey);
    try {
      await t.sendCommand(nextRequestId(), "session_steer", {
        sessionId: sid,
        text: payload.text,
        attachmentBlobIds: [...payload.attachmentBlobIds],
      });
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancelRun = async () => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    if (!t || !sid || !canWrite()) return;
    try {
      await t.sendCommand(nextRequestId(), "session_cancel", { sessionId: sid });
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleUpdateSessionConfig = async (patch: {
    readonly model?: string | null;
    readonly permissionMode?: string | null;
  }) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    const nid = store.state.nodeId;
    if (!t || !sid || !nid || !canWrite()) return;
    try {
      const updated = await t.sendCommand(nextRequestId(), "session_config_update", {
        sessionId: sid,
        model: patch.model ?? null,
        permissionMode: patch.permissionMode ?? null,
      });
      if (!mounted) return;
      await refreshSessionsForNode(nid, store.state.includeArchived);
      if (updated.sessionId === sid) {
        // Summary watch will reconcile; explicit list refresh ensures immediate sync.
      }
    } catch (err) {
      if (mounted) {
        store.setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    }
  };

  // -------------------------------------------------------------------------
  // 右栏检视与代码审阅 / 子 Agent 协同往返（F-06）
  // -------------------------------------------------------------------------
  const openLiveCodeModal = (
    rawRefOrPath: string,
    preferView: CodeReviewViewMode = "source",
    fromSubagentId: string | null = null,
  ) => {
    snapshotLoadController?.abort();
    snapshotLoadController = null;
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
  };

  const openSnapshotCodeModal = async (
    entry: FileDiffEntry,
    payload: FileDiffPayload,
    fromSubagentId: string | null = null,
  ) => {
    const nid = store.state.nodeId;
    const sid = store.state.selectedSessionId;
    if (!nid || !sid) return;
    snapshotLoadController?.abort();
    const controller = new AbortController();
    snapshotLoadController = controller;
    const seq = ++snapshotLoadSeq;
    try {
      const bundle = await loadSnapshotFileDiff({
        turnEventId: payload.itemId,
        payload,
        nodeId: nid,
        loadBlobText,
        signal: controller.signal,
      });
      if (
        !mounted ||
        seq !== snapshotLoadSeq ||
        controller.signal.aborted ||
        store.state.nodeId !== nid ||
        store.state.selectedSessionId !== sid
      ) {
        return;
      }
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
    } catch (err) {
      if (!controller.signal.aborted && mounted) {
        store.setStatusBanner(err instanceof Error ? err.message : String(err));
      }
    }
  };

  const handleOpenSubagentModal = (
    subagentSessionId: string,
    focusItemKey: string | null = null,
  ) => {
    setCodeModalOpen(false);
    setReturnToSubagentId(null);
    setActiveSubagentId(subagentSessionId);
    setSubagentModalFocusItemKey(focusItemKey ?? null);
    setSubagentModalOpen(true);
    if (!activeTimeline()?.subagentTimelines[subagentSessionId]?.hasLoadedHistory) {
      void handleExpandSubagent(subagentSessionId).catch(() => {});
    }
  };

  const handleAttachCodeReference = (
    refSpec: string,
    _path: string,
    changeKind: WorkspaceFileChangeKind | null,
  ) => {
    const cleanRef = refSpec.replace(/^@/, "");
    store.addMentionChip(
      {
        path: cleanRef,
        label: cleanRef,
        changeKind,
      },
      activeComposerScopeKey(),
    );
    setCodeModalOpen(false);
    setCodeModalSelection(null);
    setReturnToSubagentId(null);
    queueMicrotask(() => {
      composerFocusHandle?.focusUser();
    });
  };

  const handleAskCodeSelection = (payload: CodeSelectionAskPayload) => {
    const scopeKey = activeComposerScopeKey();
    const cleanRef = payload.refSpec.replace(/^@/, "");
    const matchedEntry = workspaceFiles().find((f) => f.path === payload.path);
    store.addMentionChip(
      {
        path: cleanRef,
        label: cleanRef,
        changeKind: matchedEntry?.changeKind ?? null,
      },
      scopeKey,
    );
    const isArchived =
      store.state.externalPreviewThread === null &&
      (selectedSummary()?.archived ?? false);
    if (!isArchived && payload.question.trim().length > 0) {
      const prevText = store.getComposerDraft(scopeKey).text;
      store.setDraftText(mergeAskDraftText(prevText, payload.question), scopeKey);
    }
    setCodeModalOpen(false);
    setCodeModalSelection(null);
    setReturnToSubagentId(null);
    queueMicrotask(() => {
      composerFocusHandle?.focusUser();
    });
  };

  // -------------------------------------------------------------------------
  // 设置中心与 ⌘K 命令中心回调（F-07）
  // -------------------------------------------------------------------------
  const openSettingsAt = (tab: SettingsTabId, harnessFocus?: string | null) => {
    escapeStack.dismissTier("floating_menu");
    setFocusHarnessId(harnessFocus ?? null);
    setSettingsTab(tab);
    setSettingsOpen(true);
    if (canManage()) {
      void refreshLocalAdminState();
    }
  };

  const handleSubmitPairing = async (rawCode: string, label: string | null) => {
    setPairingBusy(true);
    setPairingError(null);
    try {
      const submitted = await bridge.submitPairing(rawCode, label);
      const deadline = Date.now() + 90_000;
      while (mounted && Date.now() < deadline) {
        const poll = await bridge.pollPairing(submitted.pairingSessionId);
        if (poll.status === "approved") {
          if (poll.node) {
            await syncRemoteNodeConnection(poll.node);
            store.switchActiveNode(poll.node.nodeId);
          }
          return;
        }
        if (poll.status === "rejected") {
          throw new Error("远端宿主机拒绝了本次配对申请，请核对设备指纹后重试。");
        }
        if (poll.status === "expired") {
          throw new Error("配对审批窗口已过期，请重新签发短期配对码。");
        }
        await new Promise((resolve) => setTimeout(resolve, 400));
      }
    } catch (err) {
      setPairingError(err instanceof Error ? err.message : String(err));
      throw err;
    } finally {
      if (mounted) {
        setPairingBusy(false);
      }
    }
  };

  const handleShutdownLocalHost = async () => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setEnvBusy(true);
    try {
      await t.sendCommand(nextRequestId(), "host_shutdown", {});
      if (store.state.localNodeId) {
        store.setDisconnected("本机后台守护已停机", store.state.localNodeId);
      }
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setEnvBusy(false);
    }
  };

  const handleRemoveRemoteNode = async (nodeId: string) => {
    setEnvBusy(true);
    try {
      await bridge.removeRemoteNode(nodeId);
      teardownRemoteRuntime(nodeId);
      store.removeRemoteNode(nodeId);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setEnvBusy(false);
    }
  };

  const handleEnableGateway = async (listenAddr: string) => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      const res = await t.sendCommand(nextRequestId(), "remote_enable", {
        listenAddr: listenAddr.trim() || "127.0.0.1:0",
        tlsCertPemPath: null,
        tlsKeyPemPath: null,
      });
      setGatewayStatus(res);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleDisableGateway = async () => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      const res = await t.sendCommand(nextRequestId(), "remote_disable", {});
      setGatewayStatus(res);
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleIssuePairingCode = async (): Promise<RemotePairingCodeResult | null> => {
    const t = localTransport();
    if (!t || !canManage()) return null;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      return await t.sendCommand(nextRequestId(), "remote_pairing_code", {
        advertiseUrl: null,
        ttlSeconds: 300,
      });
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleDecidePairingRequest = async (
    requestId: string,
    approve: boolean,
    grantedRole: RemotePeerRole,
  ) => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      await t.sendCommand(nextRequestId(), "pairing_request_decide", {
        requestId,
        approve,
        grantedRole,
      });
      await refreshLocalAdminState();
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleRevokeDevice = async (deviceId: string) => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setGatewayBusy(true);
    setGatewayError(null);
    try {
      await t.sendCommand(nextRequestId(), "device_revoke", { deviceId });
      await refreshLocalAdminState();
    } catch (err) {
      setGatewayError(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayBusy(false);
    }
  };

  const handleUpdateHarnessConfig = async (input: HarnessConfigUpdateInput) => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setHarnessBusy(true);
    try {
      const updated = await t.sendCommand(nextRequestId(), "harness_config_update", {
        harnessId: input.harnessId,
        enabled: input.enabled,
        customProgram: input.customProgram,
        defaultPermissionMode: input.defaultPermissionMode,
        ...(input.displayName !== undefined ? { displayName: input.displayName } : {}),
        ...(input.customArgs !== undefined
          ? { customArgs: input.customArgs ? [...input.customArgs] : null }
          : {}),
        ...(input.source !== undefined ? { source: input.source } : {}),
      });
      const localId = store.state.localNodeId;
      if (localId) {
        setHarnessConfigsByNode((prev) => {
          const current = prev[localId] ?? [];
          const nextList = current.some((h) => h.harnessId === updated.harnessId)
            ? current.map((h) => (h.harnessId === updated.harnessId ? updated : h))
            : [...current, updated];
          return {
            ...prev,
            [localId]: nextList,
          };
        });
        refreshNodeHarnessConfigs(localId);
      }
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setHarnessBusy(false);
    }
  };

  const handleRemoveHarnessConfig = async (harnessId: string) => {
    const t = localTransport();
    if (!t || !canManage()) return;
    setHarnessBusy(true);
    try {
      await t.sendCommand(nextRequestId(), "harness_config_remove", { harnessId });
      const localId = store.state.localNodeId;
      if (localId) {
        refreshNodeHarnessConfigs(localId);
      }
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setHarnessBusy(false);
    }
  };

  const handleReloadHarnessEnv = async () => {
    const t = localTransport();
    const localId = store.state.localNodeId;
    const targetId = activeHarnessTargetNodeId();
    if (!t || !canManage() || !localId || targetId !== localId || reloadEnvBusy()) {
      return;
    }
    setReloadEnvBusy(true);
    setReloadEnvError(null);
    try {
      const res = await t.sendCommand(nextRequestId(), "harness_reload_env", {});
      if (!mounted) return;
      setReloadEnvResult(res);
      const list = await t.sendCommand(nextRequestId(), "harness_config_list", {});
      if (mounted) {
        setNodeHarnessConfigs(localId, list.harnesses, list.availableCatalog ?? []);
      }
    } catch (err) {
      if (mounted) {
        setReloadEnvError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (mounted) {
        setReloadEnvBusy(false);
      }
    }
  };

  const handleRunDoctor = async () => {
    const t = localTransport();
    if (!t || !canManage() || doctorBusy()) return;
    setDoctorBusy(true);
    try {
      const report = await t.sendCommand(nextRequestId(), "host_doctor", {});
      setDoctorReport(report);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setDoctorBusy(false);
    }
  };

  const handleRefreshStorage = async (nodeId: string) => {
    const t = getTransportForNode(nodeId);
    if (!t || storageBusy()) return;
    setStorageBusy(true);
    setCompactResult(null);
    try {
      const stats = await t.sendCommand(nextRequestId(), "storage_stats", {});
      store.setNodeStorageStats(nodeId, stats);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setStorageBusy(false);
    }
  };

  const handleCompactStorage = async (nodeId: string) => {
    const t = getTransportForNode(nodeId);
    if (!t || storageBusy()) return;
    setStorageBusy(true);
    try {
      const result = await t.sendCommand(nextRequestId(), "storage_compact_cold", {});
      setCompactResult(result);
      const refreshed = await t.sendCommand(nextRequestId(), "storage_stats", {});
      store.setNodeStorageStats(nodeId, refreshed);
    } catch (err) {
      store.setStatusBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setStorageBusy(false);
    }
  };

  const handleCreateBackup = async (physicalAbsPath: string) => {
    const t = localTransport();
    if (!t || !canManage() || backupBusy()) return;
    setBackupBusy(true);
    setBackupError(null);
    try {
      const created = await t.sendCommand(nextRequestId(), "host_backup_create", {
        outputPath: physicalAbsPath,
      });
      setBackupResult(created);
    } catch (err) {
      setBackupError(err instanceof Error ? err.message : String(err));
    } finally {
      setBackupBusy(false);
    }
  };

  // -------------------------------------------------------------------------
  // 主画布与外围槽位组合渲染
  // -------------------------------------------------------------------------
  const activeScopeForComposer = createMemo(() => {
    const ext = store.state.externalPreviewThread;
    if (ext) {
      const entry = store.state.nodesById[ext.nodeId];
      return {
        nodeId: ext.nodeId,
        nodeLabel: entry?.label ?? ext.nodeId,
        nodeConnected: entry?.connected ?? false,
        isRemoteNode: entry?.kind === "remote",
        disconnectCategory: entry?.disconnectCategory ?? null,
        disconnectReason: entry?.disconnectReason ?? null,
        canWrite: Boolean(entry && canWriteSessions(entry.grantedScope)),
      };
    }
    const entry = activeNodeEntry();
    return {
      nodeId: store.state.nodeId,
      nodeLabel: entry?.label ?? store.state.nodeId,
      nodeConnected: entry?.connected ?? store.state.connected,
      isRemoteNode: entry?.kind === "remote",
      disconnectCategory: entry?.disconnectCategory ?? null,
      disconnectReason: entry?.disconnectReason ?? null,
      canWrite: canWrite(),
    };
  });

  const composerOfflineBannerNodeId = createMemo<string | null>(() => {
    if (store.state.grantedScope === "remote_notifier") {
      return null;
    }
    if (!canRead() && store.state.externalPreviewThread === null) {
      return null;
    }
    if (selectedSummary() === null && store.state.externalPreviewThread === null) {
      return null;
    }
    const scope = activeScopeForComposer();
    if (scope.nodeConnected || !scope.nodeId) {
      return null;
    }
    return scope.nodeId;
  });

  const topDisconnectBannerState = createMemo(() => {
    const localEntry = localHostEntry();
    const activeEntry = activeNodeEntry();
    return resolveTopDisconnectBannerState({
      localNodeId: store.state.localNodeId,
      localConnected: localEntry?.connected ?? true,
      localDisconnectReason: localEntry?.disconnectReason ?? null,
      activeNodeId: store.state.activeNodeId,
      activeNodeKind: activeEntry?.kind ?? null,
      activeNodeStatus: activeEntry?.status ?? null,
      composerOfflineBannerNodeId: composerOfflineBannerNodeId(),
    });
  });

  const renderTopBanners = () => (
    <div style={{ display: "flex", "flex-direction": "column" }}>
      <Show when={topDisconnectBannerState().showLocalHostDisconnectBanner}>
        <div class="aw-top-banner" data-testid="host-disconnect-banner">
          <div class="aw-top-banner-text">
            <Icon name="alert-triangle" size={14} />
            <span>后台宿主连接已断开：{localHostEntry()?.disconnectReason}</span>
          </div>
          <div class="aw-top-banner-actions">
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-primary"
              data-testid="reconnect-host-btn"
              disabled={reconnecting()}
              onClick={() => void handleReconnectHost()}
            >
              {reconnecting() ? "正在重新连接…" : "重新连接宿主"}
            </button>
          </div>
        </div>
      </Show>

      <Show when={topDisconnectBannerState().showActiveRemoteDisconnectBanner}>
        <div class="aw-top-banner" data-testid="remote-disconnect-banner">
          <div class="aw-top-banner-text">
            <Icon name="wifi-off" size={14} />
            <span>{formatDisconnectCategoryLabel(activeNodeEntry()?.disconnectCategory)}</span>
          </div>
          <div class="aw-top-banner-actions">
            <button
              type="button"
              class="aw-settings-btn aw-settings-btn-primary"
              data-testid="reconnect-active-remote-btn"
              disabled={envBusy()}
              onClick={() =>
                activeNodeEntry() && void handleReconnectRemoteNode(activeNodeEntry()!.nodeId)
              }
            >
              重新连接远程节点
            </button>
          </div>
        </div>
      </Show>

      <Show when={store.state.activeNodeId && !canWrite()}>
        <div class="aw-settings-card-sub" data-testid="readonly-scope-notice">
          <span>
            当前授权范围（{store.state.grantedScope}）已禁用会话写入与审批交互
            {canManageHost(store.state.grantedScope) ? "（仅开放宿主设置运维与诊断）" : "（只读/受限模式）"}。
          </span>
        </div>
      </Show>

      <Show when={store.state.statusBanner}>
        {(banner) => (
          <div class="aw-top-banner" data-testid="workbench-banner">
            <div class="aw-top-banner-text">
              <Icon name="info" size={14} />
              <span>{banner()}</span>
              <Show when={unsentEdit()?.key === activeComposerScopeKey() && unsentEdit()}>
                {saved => <details>
                  <summary>查看未发稿</summary>
                  <textarea data-testid="unsent-edit" aria-label="未发稿" readOnly value={saved().text} />
                </details>}
              </Show>
            </div>
            <div class="aw-top-banner-actions">
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="dismiss-workbench-banner-btn"
                onClick={() => { setUnsentEdit(null); store.setStatusBanner(null); }}
              >
                关闭
              </button>
            </div>
          </div>
        )}
      </Show>
    </div>
  );

  const hasComposerDock = () =>
    selectedSummary() !== null || store.state.externalPreviewThread !== null;

  const renderMainContent = () => (
    <Show
      when={canRead() || store.state.externalPreviewThread !== null}
        fallback={
          <div class="aw-restricted-view" data-testid="local-admin-landing-view">
            <div class="aw-restricted-card">
              <div class="aw-restricted-header">
                <Icon name="shield-check" size={16} />
                <span>本机运维管理模式（{store.state.grantedScope}）</span>
              </div>
              <p class="aw-restricted-desc">
                当前通道按最小权限原则仅开放本机宿主运维、远程网关与 2A 设备审批、Harness 驱动配置及健康诊断与备份，不读取用户会话正文。
              </p>
              <div class="aw-settings-actions">
                <button
                  type="button"
                  class="aw-settings-btn aw-settings-btn-primary"
                  data-testid="admin-open-settings-env-btn"
                  onClick={() => openSettingsAt("environments")}
                >
                  打开环境与网关管理
                </button>
                <button
                  type="button"
                  class="aw-settings-btn"
                  data-testid="admin-open-settings-diag-btn"
                  onClick={() => openSettingsAt("diagnostics")}
                >
                  运行诊断与存储备份
                </button>
              </div>
            </div>
          </div>
        }
      >
        <div
          class="conv-center-stage"
          data-has-dock={hasComposerDock() ? "true" : "false"}
          style={{ "--conv-dock-height": `${hasComposerDock() ? composerDockHeight() : 0}px` }}
        >
          <Show
            when={store.state.externalPreviewThread}
            fallback={
              <ConversationCanvas
                nodeLabel={activeNodeEntry()?.label ?? store.state.nodeId}
                nodeKind={activeNodeEntry()?.kind ?? "local"}
                nodeConnected={activeNodeEntry()?.connected ?? store.state.connected}
                session={selectedSummary()}
                timeline={activeTimeline()}
                subagentIndex={activeTimeline()?.subagentIndex}
                canInteract={canWrite()}
                isLocalOwner={isLocalOwnerActive()}
                canUnarchive={canWrite()}
                displayMode={displayMode()}
                loadingOlder={loadingOlder()}
                supportsFork={activeCapabilities().supportsFork}
                supportsRevert={activeCapabilities().supportsRevert}
                hasOverlayDock={hasComposerDock()}
                dockHeightPx={hasComposerDock() ? composerDockHeight() : 0}
                externalScrollBottomHost={hasComposerDock()}
                onScrollBottomChange={setCanvasShowScrollBottom}
                onRegisterScrollToBottom={(fn) => {
                  scrollCanvasToBottomFn = fn;
                }}
                onChangeDisplayMode={(mode) => setDisplayMode(mode)}
                onLoadOlderHistory={handleLoadOlderTurns}
                onExpandSubagent={handleExpandSubagent}
                onLoadMoreSubagent={handleLoadMoreSubagent}
                onDecideApproval={handleDecideApproval}
                onRespondElicitation={handleRespondElicitation}
                onOpenElicitationUrl={handleOpenElicitationUrl}
                loadBlobRange={loadBlobRange}
                onInspectRaw={(item) => setInspectedItem(item)}
                onOpenFileDiff={(entry, payload) => void openSnapshotCodeModal(entry, payload, null)}
                onOpenFileRef={(refSpec) => openLiveCodeModal(refSpec, "source", null)}
                onOpenSubagentModal={handleOpenSubagentModal}
                onForkWorktree={() => {
                  const sess = selectedSummary();
                  if (sess) {
                    setForkTarget({ nodeId: store.state.nodeId, session: sess });
                  }
                }}
                onForkFromItem={() => {
                  const sess = selectedSummary();
                  if (sess) {
                    setForkTarget({ nodeId: store.state.nodeId, session: sess });
                  }
                }}
                onEditMessage={handleEditMessage}
                onCopyCode={(code) => copyTextToClipboard(code)}
                onCopyMessage={(item) => copyTextToClipboard(item.text)}
                onCopyText={(text) => copyTextToClipboard(text)}
                onCancelRun={handleCancelRun}
                onUnarchiveSession={handleUnarchiveSelectedSession}
                onQuickStarter={(prompt) =>
                  void handleSendPrompt({
                    text: prompt,
                    attachmentBlobIds: [],
                    effort: activeComposerEffort(),
                  }, false)
                }
              />
            }
          >
            {(ext) => (
              <div class="ext-preview-canvas" data-testid="external-preview-canvas">
                <ExternalPreviewList
                  nativeSessionId={ext().nativeSessionId}
                  title={ext().title}
                  harnessId={ext().harnessId}
                  workspacePath={ext().workspacePath}
                  nodeLabel={activeScopeForComposer().nodeLabel}
                  nodeKind={activeScopeForComposer().isRemoteNode ? "remote" : "local"}
                  nodeConnected={activeScopeForComposer().nodeConnected}
                  truncated={ext().truncated}
                  canWrite={activeScopeForComposer().canWrite}
                  registerBusy={externalRegisterBusy()}
                  items={ext().items}
                  loading={false}
                  onLeavePreview={() => store.clearExternalPreviewThread()}
                  onRegisterExternal={() => void handleRegisterExternalPreview()}
                  onCopyCode={(code) => copyTextToClipboard(code)}
                />
              </div>
            )}
          </Show>

          <Show when={hasComposerDock()}>
            <ComposerDock
              overlay={true}
              showScrollToBottom={
                store.state.externalPreviewThread === null &&
                canvasShowScrollBottom()
              }
              onScrollToBottom={() => scrollCanvasToBottomFn?.()}
              onDockHeightChange={setComposerDockHeight}
              scopeKey={activeComposerScopeKey()}
              nodeId={activeScopeForComposer().nodeId}
              sessionId={
                store.state.externalPreviewThread
                  ? store.state.externalPreviewThread.nativeSessionId
                  : store.state.selectedSessionId
              }
              platform={platform()}
              nodeLabel={activeScopeForComposer().nodeLabel}
              nodeConnected={activeScopeForComposer().nodeConnected}
              isRemoteNode={activeScopeForComposer().isRemoteNode}
              disconnectCategory={activeScopeForComposer().disconnectCategory}
              disconnectReason={activeScopeForComposer().disconnectReason}
              reconnecting={reconnecting() || envBusy()}
              canWrite={activeScopeForComposer().canWrite}
              archived={
                store.state.externalPreviewThread === null &&
                (selectedSummary()?.archived ?? false)
              }
              isRunning={
                store.state.externalPreviewThread === null &&
                (selectedSummary()?.isRunning ?? false)
              }
              activeTurn={
                store.state.externalPreviewThread === null &&
                (selectedSummary()?.isRunning === true ||
                  (selectedSummary()?.pendingApprovals ?? 0) > 0 ||
                  (pendingGates()?.pendingElicitations.length ?? 0) > 0)
              }
              blockedOnUser={
                store.state.externalPreviewThread === null &&
                ((selectedSummary()?.pendingApprovals ?? 0) > 0 ||
                  (pendingGates()?.pendingElicitations.length ?? 0) > 0)
              }
              isExternalPreview={store.state.externalPreviewThread !== null}
              harnessId={
                store.state.externalPreviewThread?.harnessId ??
                selectedSummary()?.harnessId ??
                enabledHarnesses()[0]?.harnessId ??
                ""
              }
              capabilities={activeCapabilities()}
              enabledHarnesses={enabledHarnesses()}
              currentModel={
                store.state.externalPreviewThread === null
                  ? (selectedSummary()?.model ?? null)
                  : null
              }
              currentPermissionModeId={
                store.state.externalPreviewThread === null
                  ? (selectedSummary()?.permissionMode ?? null)
                  : null
              }
              planChecklist={
                store.state.externalPreviewThread === null ? activePlanChecklist() : null
              }
              queuedCount={
                store.state.externalPreviewThread === null
                  ? (selectedSummary()?.queuedInputs ?? 0)
                  : 0
              }
              recoveryNotice={store.state.externalPreviewThread || !selectedSummary()
                ? null : recoveryNotice(selectedSummary()?.capabilities?.supportsNativeResume)}
              promptPending={promptPending()}
              promptError={store.prompts.state[activeComposerScopeKey()]?.error ?? null}
              onDismissPromptError={() => store.prompts.clear(activeComposerScopeKey())}
              draftText={currentComposerDraft().text}
              mentions={currentComposerDraft().mentions}
              attachments={currentComposerDraft().pendingAttachments}
              workspaceFiles={composerWorkspaceFiles()}
              onEnsureWorkspaceFiles={() => {
                const sid = store.state.selectedSessionId;
                const nid = store.state.nodeId;
                if (sid && nid && workspaceFiles().length === 0) {
                  void loadWorkspaceFiles(nid, sid);
                }
              }}
              onOpenFileRef={(refPath) =>
                openLiveCodeModal(refPath, "source", null)
              }
              onDraftTextChange={(nextText) =>
                store.setDraftText(nextText, activeComposerScopeKey())
              }
              onAddMention={(chip) =>
                store.addMentionChip(chip, activeComposerScopeKey())
              }
              onRemoveMention={(path) =>
                store.removeMentionChip(path, activeComposerScopeKey())
              }
              onUploadAttachment={handleUploadAttachment}
              onRemoveAttachment={(blobId) =>
                store.removePendingAttachment(blobId, activeComposerScopeKey())
              }
              onChangeModel={handleChangeModel}
              onChangePermissionMode={handleChangePermissionMode}
              onSendPrompt={handleSendPrompt}
              onSteerPrompt={handleSteerPrompt}
              onCancelRun={handleCancelRun}
              onUnarchive={handleUnarchiveSelectedSession}
              onRegisterExternal={handleRegisterExternalPreview}
              onSendExternal={handleSendExternalPreview}
              onReconnectNode={() => {
                const nid = activeScopeForComposer().nodeId;
                if (nid) {
                  void handleProbeNode(nid);
                }
              }}
              onForkSameDriver={() => {
                const sess = selectedSummary();
                if (sess) {
                  setForkTarget({ nodeId: store.state.nodeId, session: sess });
                }
              }}
              onLaunchCrossDriverWorktree={(targetHarnessId) => {
                const sess = selectedSummary();
                if (sess) {
                  setForkTarget({
                    nodeId: store.state.nodeId,
                    session: sess,
                    initialHarnessId: targetHarnessId,
                  });
                }
              }}
              onOpenHarnessSettings={() => openSettingsAt("harnesses")}
              onEffortChange={(effort) => setActiveComposerEffort(effort)}
              onRegisterFocusHandle={(handle) => {
                composerFocusHandle = handle;
              }}
            />
          </Show>
        </div>
      </Show>
  );

  const canForkActiveSession = createMemo(() =>
    Boolean(
      selectedSummary() &&
        !selectedSummary()!.archived &&
        store.state.externalPreviewThread === null &&
        canWrite() &&
        activeCapabilities().supportsFork,
    ),
  );

  const activeReviewGate = createMemo(() =>
    resolveSessionReviewGate({
      session: selectedSummary(),
      capabilities: activeCapabilities(),
      canWrite: canWrite(),
      nodeConnected: activeScopeForComposer().nodeConnected,
      isExternalPreview: store.state.externalPreviewThread !== null,
      pendingElicitationsCount: pendingGates()?.pendingElicitations.length ?? 0,
    }),
  );

  const handleOpenCodeReview = () => {
    const gate = activeReviewGate();
    if (!gate.visible) {
      return;
    }
    setReviewSubmitError(null);
    setReviewModalOpen(true);
  };

  const handleReviewSubmit = async (target: ReviewTargetWire) => {
    const t = activeTransport();
    const sid = store.state.selectedSessionId;
    const nid = store.state.nodeId;
    const gate = activeReviewGate();
    if (!t || !sid || !nid || !gate.visible || !gate.enabled) {
      return;
    }
    setReviewSubmitBusy(true);
    setReviewSubmitError(null);
    try {
      await t.sendCommand(nextRequestId(), "session_review", {
        sessionId: sid,
        target,
      });
      if (!mounted) {
        return;
      }
      setReviewModalOpen(false);
      await refreshSessionsForNode(nid, store.state.includeArchived);
    } catch (err) {
      if (mounted) {
        setReviewSubmitError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (mounted) {
        setReviewSubmitBusy(false);
      }
    }
  };

  return (
    <WorkbenchShell
      platform={platform()}
      theme={theme()}
      grantedScope={settingsScope()}
      escapeStack={escapeStack}
      windowControls={
        bridge.isTauriRuntime && platform() === "tauri-windows"
          ? {
              maximized: windowMaximized(),
              onMinimize: () => void bridge.minimizeWindow().catch(() => {}),
              onToggleMaximize: () =>
                void bridge
                  .toggleMaximizeWindow()
                  .then(() => bridge.isWindowMaximized())
                  .then((max) => {
                    if (mounted) {
                      setWindowMaximized(max);
                    }
                  })
                  .catch(() => {}),
              onClose: () => void bridge.requestCloseWindow().catch(() => {}),
            }
          : undefined
      }
      leftOpen={leftSidebarOpen()}
      onLeftOpenChange={setLeftSidebarOpen}
      rightOpen={rightPanelOpen()}
      onRightOpenChange={setRightPanelOpen}
      onOpenCommandPalette={() => {
        if (settingsScope() !== "remote_notifier") {
          escapeStack.dismissTier("floating_menu");
          setCommandOpen(true);
          // 按需补拉全部已归档会话，使全局命令中心可跨筛选直接检索并跳转归档历史
          if (!store.state.includeArchived) {
            store.setIncludeArchived(true);
            for (const nid of store.state.nodeOrder) {
              void refreshSessionsForNode(nid, true).catch(() => {});
            }
          }
        }
      }}
      onToggleSettings={() => {
        if (settingsOpen()) {
          setSettingsOpen(false);
          return;
        }
        setCommandOpen(false);
        const allowed = settingsCaps().visibleTabs;
        const targetTab = allowed.includes(settingsTab())
          ? settingsTab()
          : (allowed[0] ?? "appearance");
        openSettingsAt(targetTab);
      }}
      topBanner={renderTopBanners()}
      closeGuard={{
        summary: closeGuardSummary(),
        busy: confirmingClose(),
        onConfirm: () => void handleConfirmCloseWindow(),
        onCancel: () => setCloseGuardSummary(null),
      }}
      rawInspector={{
        open: inspectedItem() !== null,
        item: inspectedItem(),
        readDetail: async (item, ref, offset) => {
          const timeline = activeTimeline();
          const transport = activeTransport();
          const seq = sessionLoadSeq;
          const generation = timeline?.generation;
          if (!generation || !transport || !timeline) throw new Error("历史已过期");
          const selected = inspection();
          const current = () => selected === inspection() && inspectedItem()?.details?.some(
            d => d.field === ref.field && d.revision === ref.revision,
          );
          if (!current()) throw new Error("历史已过期");
          const result = await transport.sendCommand(nextRequestId(), "history_detail", {
            sessionId: timeline.sessionId, generation, subagentSessionId: item.subagentSessionId,
            itemKey: item.itemKey, field: ref.field, revision: ref.revision, offset,
          });
          if (!mounted || sessionLoadSeq !== seq || activeTransport() !== transport ||
              activeTimeline()?.generation !== generation || !current()) {
            throw new Error("历史已过期");
          }
          return result;
        },
        onClose: () => setInspectedItem(null),
      }}
      restrictedView={
        <div class="aw-restricted-view" data-testid="restricted-notifier-view">
          <div class="aw-restricted-card">
            <div class="aw-restricted-header">
              <Icon name="radio" size={16} />
              <span>RemoteNotifier 受限只读中继视图</span>
            </div>
            <p class="aw-restricted-desc">
              当前连接以 remote_notifier 权限接入，仅允许中继通知摘要；会话目录、时间线正文与宿主管控面板已按安全边界隐藏。
            </p>
            <div class="aw-settings-actions">
              <button
                type="button"
                class="aw-settings-btn"
                data-testid="restricted-open-settings-btn"
                onClick={() => openSettingsAt("appearance")}
              >
                打开外观与快捷键偏好
              </button>
            </div>
          </div>
        </div>
      }
      activityBar={
        <SidebarActivityBar
          viewMode={store.state.sidebarViewMode}
          attentionCount={sidebarActivityMetrics().attentionCount}
          archivedCount={sidebarActivityMetrics().counts.archived}
          onSelectViewMode={handleSelectSidebarViewMode}
          onEnsureSidebarOpen={() => setLeftSidebarOpen(true)}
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
          onSelectNodeScope={(scope) => {
            if (scope !== store.state.sidebarNodeScope) {
              store.applySidebarFilter(store.state.sidebarStatusFilter, scope);
            }
          }}
          onSelectStatusFilter={handleSelectStatusFilter}
          onSelectViewMode={handleSelectSidebarViewMode}
          onSelectSession={handleSelectSession}
          onProbeNode={(nid) => void handleProbeNode(nid)}
          onRequestNewSession={(presetNodeId, presetDir) =>
            openNewSessionModal(
              presetNodeId ?? (store.state.activeNodeId || null),
              presetDir ?? null,
            )
          }
          onRequestRenameSession={(nid, session) => setRenameTarget({ nodeId: nid, session })}
          onRequestForkSession={(nid, session) => {
            if (store.state.externalPreviewThread !== null) {
              externalPreviewSeq += 1;
              store.clearExternalPreviewThread();
            }
            setForkTarget({ nodeId: nid, session });
          }}
          onRequestArchiveSession={(nid, session) =>
            setArchiveTarget({ mode: "archive", nodeId: nid, session })
          }
          onRequestUnarchiveSession={(nid, session) =>
            void handleUnarchiveSession(nid, session.sessionId)
          }
          onRequestDeleteHardSession={(nid, session) =>
            setArchiveTarget({ mode: "delete_hard", nodeId: nid, session })
          }
          onListExternalSessions={handleListExternalSessions}
          onPreviewExternalSession={(nid, wsPath, item) =>
            void handlePreviewExternalSession(nid, wsPath, item)
          }
          onOpenSettings={() => openSettingsAt("environments")}
          onOpenRemotePairing={() => openSettingsAt("environments")}
        />
      }
      main={renderMainContent()}
      hasRightPanel={hasRightPanel()}
      rightPanel={
        <InspectorPanel
          composerBusy={promptPending()}
          sessionId={store.state.selectedSessionId}
          files={workspaceFiles()}
          filesTruncated={workspaceFilesTruncated()}
          totalFileCount={workspaceFilesTotalCount()}
          loadingFiles={loadingWorkspaceFiles()}
          filesError={workspaceFilesError()}
          selectedFilePath={codeModalOpen() ? codeModalPath() : null}
          subagents={subagentEntries()}
          activeTab={inspectorTab()}
          fileFilterMode={inspectorFileMode()}
          onChangeTab={setInspectorTab}
          onChangeFileFilterMode={setInspectorFileMode}
          showCodeReviewAction={activeReviewGate().visible}
          codeReviewDisabled={!activeReviewGate().enabled}
          codeReviewDisabledReason={activeReviewGate().disabledMessage}
          onOpenCodeReview={handleOpenCodeReview}
          onRefreshFiles={() => {
            const sid = store.state.selectedSessionId;
            if (sid && store.state.nodeId) {
              void loadWorkspaceFiles(store.state.nodeId, sid);
            }
          }}
          onOpenFile={(path) => openLiveCodeModal(path, "source", null)}
          onAttachFileMention={(path, kind) => {
            store.addMentionChip({ path, label: path, changeKind: kind }, activeComposerScopeKey());
          }}
          onOpenSubagent={handleOpenSubagentModal}
          onClose={() => setRightPanelOpen(false)}
        />
      }
      modals={
        <>
          <NewSessionModal
            open={newModalState().open}
            nodeOrder={store.state.nodeOrder}
            nodesById={store.state.nodesById}
            initialNodeId={newModalState().initialNodeId}
            initialWorkspacePath={newModalState().initialDir}
            recentWorkspacesByNode={recentWorkspacesByNode()}
            harnessConfigsByNode={harnessConfigsByNode()}
            localNodeId={store.state.localNodeId}
            busy={sessionModalBusy()}
            submitError={newSessionSubmitError()}
            onClearSubmitError={() => setNewSessionSubmitError(null)}
            onClose={closeNewSessionModal}
            onOpenEnvironmentSettings={() => {
              closeNewSessionModal();
              openSettingsAt("environments");
            }}
            onListDirectories={handleListDirectories}
            onCreateDirectory={handleCreateDirectory}
            onRefreshNodeHarnessConfigs={refreshNodeHarnessConfigs}
            onOpenHarnessSettings={
              canManage()
                ? () => {
                    closeNewSessionModal();
                    openSettingsAt("harnesses");
                  }
                : undefined
            }
            onSubmit={handleNewSessionSubmit}
          />

          <RenameSessionModal
            open={renameTarget() !== null}
            nodeId={renameTarget()?.nodeId ?? null}
            session={renameTarget()?.session ?? null}
            busy={sessionModalBusy()}
            onClose={() => setRenameTarget(null)}
            onConfirm={handleRenameConfirm}
          />

          <ForkSessionModal
            open={forkTarget() !== null}
            nodeId={forkTarget()?.nodeId ?? null}
            sourceSession={forkTarget()?.session ?? null}
            initialHarnessId={forkTarget()?.initialHarnessId}
            nodesById={store.state.nodesById}
            harnessConfigsByNode={harnessConfigsByNode()}
            isExternalPreviewLocked={store.state.externalPreviewThread !== null}
            busy={sessionModalBusy()}
            onClose={() => setForkTarget(null)}
            onProbeNode={handleProbeNode}
            onOpenHarnessSettings={
              canManage()
                ? () => {
                    setForkTarget(null);
                    openSettingsAt("harnesses");
                  }
                : undefined
            }
            onSubmit={handleForkSubmit}
          />

          <ArchiveDeleteSessionModal
            open={archiveTarget() !== null}
            mode={archiveTarget()?.mode ?? "archive"}
            nodeId={archiveTarget()?.nodeId ?? null}
            session={archiveTarget()?.session ?? null}
            nodesById={store.state.nodesById}
            busy={sessionModalBusy()}
            onClose={() => setArchiveTarget(null)}
            onConfirm={handleArchiveDeleteConfirm}
          />

          <SessionReviewModal
            open={reviewModalOpen()}
            nodeLabel={activeNodeEntry()?.label ?? store.state.nodeId}
            session={selectedSummary()}
            gate={activeReviewGate()}
            busy={reviewSubmitBusy()}
            submitError={reviewSubmitError()}
            onClose={() => {
              if (!reviewSubmitBusy()) {
                setReviewModalOpen(false);
                setReviewSubmitError(null);
              }
            }}
            onSubmit={handleReviewSubmit}
          />

          <CodeReviewModal
            composerBusy={promptPending()}
            open={codeModalOpen()}
            nodeId={store.state.nodeId}
            sessionId={store.state.selectedSessionId}
            transport={activeTransport()}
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
              setReturnToSubagentId(null);
            }}
            onBackToSubagent={(subId) => {
              setCodeModalOpen(false);
              setCodeModalSelection(null);
              setReturnToSubagentId(null);
              setActiveSubagentId(subId);
              setSubagentModalOpen(true);
            }}
            onCopyText={(text) => copyTextToClipboard(text)}
            onAttachReference={handleAttachCodeReference}
            onAskSelection={handleAskCodeSelection}
          />

          <SubagentWorkbenchModal
            open={subagentModalOpen()}
            subagents={subagentEntries()}
            activeSubagentId={activeSubagentId()}
            focusItemKey={subagentModalFocusItemKey()}
            subagentTimelines={activeTimeline()?.subagentTimelines ?? {}}
            pendingGates={pendingGates()}
            canInteract={canWrite()}
            isLocalOwner={isLocalOwnerActive()}
            displayMode={displayMode()}
            loadBlobRange={loadBlobRange}
            onSelectSubagent={(id) => {
              setSubagentModalFocusItemKey(null);
              setActiveSubagentId(id);
            }}
            onFocusItemConsumed={() => setSubagentModalFocusItemKey(null)}
            onClose={() => {
              setSubagentModalOpen(false);
              setSubagentModalFocusItemKey(null);
            }}
            onChangeDisplayMode={setDisplayMode}
            onDecideApproval={handleDecideApproval}
            onRespondElicitation={handleRespondElicitation}
            onOpenElicitationUrl={handleOpenElicitationUrl}
            onExpandSubagent={handleExpandSubagent}
            onLoadMoreSubagent={handleLoadMoreSubagent}
            onInspectRaw={(item) => setInspectedItem(item)}
            onOpenLinkedFile={(path, fromSubId) => openLiveCodeModal(path, "source", fromSubId)}
            onOpenLinkedSnapshot={(entry, payload, fromSubId) =>
              void openSnapshotCodeModal(entry, payload, fromSubId)
            }
            onCopyText={(text) => copyTextToClipboard(text)}
          />

          <SettingsModal
            open={settingsOpen()}
            activeTab={settingsTab()}
            onChangeTab={setSettingsTab}
            onClose={() => setSettingsOpen(false)}
            grantedScope={settingsScope()}
            platform={platform()}
            nodes={settingsEnvironmentNodes()}
            envBusy={envBusy()}
            pairingBusy={pairingBusy()}
            pairingError={pairingError()}
            hostIdentityFingerprint={
              localHostEntry()?.hostStatus?.identityFingerprint ??
              store.state.hostStatus?.identityFingerprint ??
              ""
            }
            gatewayStatus={gatewayStatus()}
            gatewayBusy={gatewayBusy()}
            gatewayError={gatewayError()}
            pendingPairingRequests={pendingPairingRequests()}
            pairedDevices={pairedDevices()}
            harnesses={activeNodeHarnessConfigs()}
            availableCatalog={activeNodeHarnessCatalog()}
            activeHarnessNodeId={activeHarnessTargetNodeId()}
            onSelectHarnessNode={(nid) => {
              setActiveHarnessNodeId(nid);
              refreshNodeHarnessConfigs(nid);
            }}
            harnessBusy={harnessBusy()}
            reloadEnvBusy={reloadEnvBusy()}
            reloadEnvResult={reloadEnvResult()}
            reloadEnvError={reloadEnvError()}
            focusHarnessId={focusHarnessId()}
            defaultWorktree={defaultWorktree()}
            theme={theme()}
            density={displayMode()}
            readingWidth={readingWidth()}
            activeStorageNodeId={
              activeStorageNodeId() || store.state.activeNodeId || store.state.nodeId
            }
            doctorReport={doctorReport()}
            doctorBusy={doctorBusy()}
            storageStats={activeStorageStats()}
            storageBusy={storageBusy()}
            compactResult={compactResult()}
            backupBusy={backupBusy()}
            backupResult={backupResult()}
            backupError={backupError()}
            onReconnectLocalHost={handleReconnectHost}
            onShutdownLocalHost={handleShutdownLocalHost}
            onRemoveRemoteNode={handleRemoveRemoteNode}
            onReconnectRemoteNode={handleReconnectRemoteNode}
            onSubmitPairing={handleSubmitPairing}
            onEnableGateway={handleEnableGateway}
            onDisableGateway={handleDisableGateway}
            onIssuePairingCode={handleIssuePairingCode}
            onDecidePairingRequest={handleDecidePairingRequest}
            onRevokeDevice={handleRevokeDevice}
            onUpdateHarnessConfig={handleUpdateHarnessConfig}
            onRemoveHarnessConfig={handleRemoveHarnessConfig}
            onReloadHarnessEnv={handleReloadHarnessEnv}
            onToggleDefaultWorktree={setDefaultWorktree}
            onChangeTheme={(next) => setTheme(normalizeThemeScheme(next))}
            onChangeDensity={setDisplayMode}
            onChangeReadingWidth={handleChangeReadingWidth}
            onSelectStorageNode={(nid) => {
              setActiveStorageNodeId(nid);
              void handleRefreshStorage(nid);
            }}
            onRunDoctor={handleRunDoctor}
            onRefreshStorage={handleRefreshStorage}
            onCompactStorage={handleCompactStorage}
            onCreateBackup={handleCreateBackup}
          />

          <CommandCenterModal
            open={commandOpen()}
            grantedScope={settingsScope()}
            platform={platform()}
            canCreateSession={hasWritableOnlineNode()}
            canForkActiveSession={canForkActiveSession()}
            canReviewActiveSession={activeReviewGate().visible}
            reviewActiveSessionHint={activeReviewGate().disabledMessage ?? undefined}
            canToggleRightPanel={hasRightPanel()}
            sessions={commandCenterSessions()}
            workspaceFiles={commandCenterFiles()}
            nodeLabelsById={nodeLabelsById()}
            onClose={() => setCommandOpen(false)}
            onNewSession={() =>
              openNewSessionModal(store.state.activeNodeId || null, null)
            }
            onForkSession={() => {
              const sess = selectedSummary();
              if (sess) {
                setForkTarget({ nodeId: store.state.nodeId, session: sess });
              }
            }}
            onReviewSession={handleOpenCodeReview}
            onToggleRightPanel={() => setRightPanelOpen((v) => !v)}
            onJumpSession={(input) => {
              if (input.archived && !store.state.includeArchived) {
                store.setIncludeArchived(true);
                void refreshSessionsForNode(input.nodeId, true);
              }
              const targetViewMode = resolveJumpSessionViewMode({
                currentViewMode: store.state.sidebarViewMode,
                preferredActiveViewMode: store.state.preferredActiveViewMode,
                targetArchived: input.archived,
              });
              if (targetViewMode !== store.state.sidebarViewMode) {
                handleSelectSidebarViewMode(targetViewMode);
              }
              const nextFilter = resolveJumpSessionSidebarFilter({
                currentStatusFilter: store.state.sidebarStatusFilter,
                currentNodeScope: store.state.sidebarNodeScope,
                targetNodeId: input.nodeId,
                targetArchived: input.archived,
              });
              if (nextFilter.changed) {
                store.applySidebarFilter(nextFilter.statusFilter, nextFilter.nodeScope);
              }
              handleSelectSession(input.nodeId, input.sessionId);
            }}
            onOpenWorkspaceFile={(path, openMode) => openLiveCodeModal(path, openMode, null)}
            onSetTheme={(next) => setTheme(normalizeThemeScheme(next))}
            onSetDensity={setDisplayMode}
            onOpenSettings={(tab) => {
              if (settingsCaps().visibleTabs.includes(tab)) {
                openSettingsAt(tab);
              }
            }}
          />
        </>
      }
    />
  );
}
