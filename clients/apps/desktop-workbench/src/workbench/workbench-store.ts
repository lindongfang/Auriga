/**
 * SolidJS `createStore` 路径级响应式工作台状态管理与权限裁剪辅助。
 *
 * 遵守 `styles -> components -> workbench` 分层，使用路径级 `setState` 更新正文与终态，
 * 确保高频流式增量更新期间绝不替换外层容器树或打断输入框焦点。
 */

import { createStore, produce, reconcile } from "solid-js/store";
import {
  applyHistoryPage,
  applyStreamDelta,
  applySubagentsList,
  createEmptySessionTimeline,
  makeSessionKey,
  resetSessionGeneration,
  type AccessScope,
  type ApprovalCardPayload,
  type CursorStreamFrame,
  type HostStatusSnapshot,
  type RemoteDisconnectCategory,
  type SessionHistoryPageResult,
  type SessionSubagentsListResult,
  type SessionSummary,
  type SessionTimelineState,
  type StorageStatsResult,
  type SubagentDelegationPayload,
  type SubagentIndexEntry,
  type SubagentTimelineState,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineItemKind,
  type UserPromptStatus,
} from "@auriga/contract-client";
import type { DesktopStartupMode, RemoteNodeSnapshot } from "./platform-port.js";

/** 待发送的本地临时附件芯片状态。 */
export interface PendingAttachmentChip {
  blobId: string;
  name: string;
  mediaType: string;
  byteLen: number;
}

/** 单个受管节点在工作台 Store 中的实时状态。 */
export interface WorkbenchNodeEntry {
  nodeId: string;
  label: string;
  kind: "local" | "remote";
  url: string;
  spkiGroupedFingerprint: string;
  connected: boolean;
  status: "disconnected" | "connecting" | "connected";
  disconnectCategory: RemoteDisconnectCategory | null;
  disconnectReason: string | null;
  grantedScope: AccessScope;
  acceptedFeatures: string[];
  hostStatus: HostStatusSnapshot | null;
  storageStats: StorageStatsResult | null;
  sessions: SessionSummary[];
  selectedSessionId: string | null;
  autoReconnectAttempts: number;
}

/** `createStore` 内部使用的可变投影条目类型（与 `ProjectedTimelineItem` 结构兼容）。 */
interface MutableTimelineItem {
  itemKey: string;
  anchorSeq: number;
  lastItemEventSeq: number;
  turnIndex: number;
  kind: TimelineItemKind;
  isComplete: boolean;
  text: string;
  subagentSessionId: string | null;
  delegation: SubagentDelegationPayload | null;
  approvalCard: ApprovalCardPayload | null;
  promptStatus: UserPromptStatus | null;
}

/** `createStore` 内部使用的可变会话时间线模型（与 `SessionTimelineState` 结构兼容）。 */
interface MutableSessionTimeline {
  nodeId: string;
  sessionId: string;
  generation: TimelineGenerationToken | null;
  lastEventSeq: number;
  hasWriteGap: boolean;
  mainItems: MutableTimelineItem[];
  mainNextCursorTurn: number | null;
  subagentIndex: SubagentIndexEntry[];
  subagentTimelines: Record<string, SubagentTimelineState>;
}

/** 工作台根 store 数据结构（供 SolidJS `createStore` 进行路径级写更新）。 */
export interface WorkbenchStoreState {
  startupMode: DesktopStartupMode;
  localNodeId: string | null;
  activeNodeId: string;
  nodeOrder: string[];
  nodesById: Record<string, WorkbenchNodeEntry>;
  desktopDeviceId: string | null;
  desktopKeyProtectionLevel: string | null;
  desktopKeyError: string | null;
  connected: boolean;
  disconnectReason: string | null;
  nodeId: string;
  grantedScope: AccessScope;
  hostStatus: HostStatusSnapshot | null;
  sessions: SessionSummary[];
  includeArchived: boolean;
  selectedSessionId: string | null;
  timelinesByKey: Record<string, MutableSessionTimeline>;
  loadingHistory: boolean;
  pendingAttachments: PendingAttachmentChip[];
  statusBanner: string | null;
}

function toMutableTimeline(src: SessionTimelineState): MutableSessionTimeline {
  return {
    nodeId: src.nodeId,
    sessionId: src.sessionId,
    generation: src.generation,
    lastEventSeq: src.lastEventSeq,
    hasWriteGap: src.hasWriteGap,
    mainItems: src.mainItems.map((it) => ({ ...it })),
    mainNextCursorTurn: src.mainNextCursorTurn,
    subagentIndex: [...src.subagentIndex],
    subagentTimelines: { ...src.subagentTimelines },
  };
}

/** 仅本机所有者（`local_owner`）与已配对远程会话客户端（`remote_client`）具备会话只读权限。 */
export function canReadSessions(scope: AccessScope): boolean {
  return scope === "local_owner" || scope === "remote_client";
}

/** 仅本机所有者（`local_owner`）与已配对远程会话客户端（`remote_client`）具备会话写与审批权限。 */
export function canWriteSessions(scope: AccessScope): boolean {
  return scope === "local_owner" || scope === "remote_client";
}

/** 仅本机所有者（`local_owner`）与本机管理终端（`local_admin`）具备宿主运维与诊断权限。 */
export function canManageHost(scope: AccessScope): boolean {
  return scope === "local_owner" || scope === "local_admin";
}

function filterVisibleSessions(
  summaries: readonly SessionSummary[],
  includeArchived: boolean,
): SessionSummary[] {
  return includeArchived ? [...summaries] : summaries.filter((s) => !s.archived);
}

function normalizeScopeString(raw: string | null | undefined): AccessScope {
  switch (raw) {
    case "local_owner":
    case "local_admin":
    case "remote_client":
    case "remote_notifier":
      return raw;
    default:
      return "unknown";
  }
}

/** 创建基于 SolidJS `createStore` 的路径级多节点工作台状态控制器。 */
export function createWorkbenchStore() {
  const [state, setState] = createStore<WorkbenchStoreState>({
    startupMode: "local_host",
    localNodeId: null,
    activeNodeId: "",
    nodeOrder: [],
    nodesById: {},
    desktopDeviceId: null,
    desktopKeyProtectionLevel: null,
    desktopKeyError: null,
    connected: false,
    disconnectReason: null,
    nodeId: "",
    grantedScope: "unknown",
    hostStatus: null,
    sessions: [],
    includeArchived: false,
    selectedSessionId: null,
    timelinesByKey: {},
    loadingHistory: false,
    pendingAttachments: [],
    statusBanner: null,
  });

  const projectNodeToRoot = (nodeId: string) => {
    const entry = state.nodesById[nodeId];
    if (!entry) {
      setState({
        activeNodeId: "",
        nodeId: "",
        connected: false,
        disconnectReason: null,
        grantedScope: "unknown",
        hostStatus: null,
        sessions: [],
        selectedSessionId: null,
      });
      return;
    }
    const visible = filterVisibleSessions(entry.sessions, state.includeArchived);
    setState({
      activeNodeId: entry.nodeId,
      nodeId: entry.nodeId,
      connected: entry.connected,
      disconnectReason: entry.disconnectReason,
      grantedScope: entry.grantedScope,
      hostStatus: entry.hostStatus,
      selectedSessionId: entry.selectedSessionId,
    });
    setState("sessions", reconcile(visible, { key: "sessionId" }));
  };

  const ensureNodeEntry = (
    nodeId: string,
    defaults?: Partial<WorkbenchNodeEntry>,
  ) => {
    if (!nodeId) return;
    if (!state.nodesById[nodeId]) {
      setState("nodesById", nodeId, {
        nodeId,
        label: defaults?.label ?? (defaults?.kind === "local" ? "本机宿主" : nodeId),
        kind: defaults?.kind ?? "remote",
        url: defaults?.url ?? "",
        spkiGroupedFingerprint: defaults?.spkiGroupedFingerprint ?? "",
        connected: defaults?.connected ?? false,
        status: defaults?.status ?? "disconnected",
        disconnectCategory: defaults?.disconnectCategory ?? null,
        disconnectReason: defaults?.disconnectReason ?? null,
        grantedScope: defaults?.grantedScope ?? "unknown",
        acceptedFeatures: defaults?.acceptedFeatures ?? [],
        hostStatus: defaults?.hostStatus ?? null,
        storageStats: defaults?.storageStats ?? null,
        sessions: defaults?.sessions ?? [],
        selectedSessionId: defaults?.selectedSessionId ?? null,
        autoReconnectAttempts: defaults?.autoReconnectAttempts ?? 0,
      });
      if (!state.nodeOrder.includes(nodeId)) {
        if (defaults?.kind === "local") {
          setState("nodeOrder", (prev) => [nodeId, ...prev.filter((id) => id !== nodeId)]);
        } else {
          setState("nodeOrder", (prev) => [...prev, nodeId]);
        }
      }
    }
  };

  const setStartupMeta = (meta: {
    readonly startupMode: DesktopStartupMode;
    readonly desktopDeviceId?: string | null | undefined;
    readonly desktopKeyProtectionLevel?: string | null | undefined;
    readonly desktopKeyError?: string | null | undefined;
  }) => {
    setState({
      startupMode: meta.startupMode,
      desktopDeviceId: meta.desktopDeviceId ?? null,
      desktopKeyProtectionLevel: meta.desktopKeyProtectionLevel ?? null,
      desktopKeyError: meta.desktopKeyError ?? null,
    });
  };

  const upsertRemoteNodeSnapshot = (snap: RemoteNodeSnapshot) => {
    const scope = normalizeScopeString(snap.grantedScope);
    const isConnected = snap.status === "connected";
    const normalizedDisconnectCategory = snap.disconnectCategory ?? null;
    const reasonText = isConnected
      ? null
      : (snap.errorMessage ??
        (normalizedDisconnectCategory ? `${normalizedDisconnectCategory}` : null));
    ensureNodeEntry(snap.nodeId, {
      label: snap.label || snap.nodeId,
      kind: "remote",
      url: snap.url,
      spkiGroupedFingerprint: snap.spkiGroupedFingerprint,
      connected: isConnected,
      status: snap.status,
      disconnectCategory: normalizedDisconnectCategory,
      disconnectReason: reasonText,
      grantedScope: scope,
      acceptedFeatures: [...snap.acceptedFeatures],
      autoReconnectAttempts: snap.autoReconnectAttempts,
    });
    setState("nodesById", snap.nodeId, {
      label: snap.label || snap.nodeId,
      url: snap.url,
      spkiGroupedFingerprint: snap.spkiGroupedFingerprint,
      connected: isConnected,
      status: snap.status,
      disconnectCategory: normalizedDisconnectCategory,
      disconnectReason: reasonText,
      grantedScope: scope,
      acceptedFeatures: [...snap.acceptedFeatures],
      autoReconnectAttempts: snap.autoReconnectAttempts,
    });

    if (state.activeNodeId === snap.nodeId || !state.activeNodeId) {
      projectNodeToRoot(snap.nodeId);
    }
  };

  const removeRemoteNode = (nodeId: string) => {
    setState("nodeOrder", (prev) => prev.filter((id) => id !== nodeId));
    setState(
      "nodesById",
      produce((map) => {
        delete map[nodeId];
      }),
    );
    setState(
      "timelinesByKey",
      produce((map) => {
        const prefix = `${nodeId}::`;
        for (const key of Object.keys(map)) {
          if (key.startsWith(prefix)) {
            delete map[key];
          }
        }
      }),
    );
    if (state.activeNodeId === nodeId) {
      const nextActive = state.localNodeId ?? state.nodeOrder[0] ?? "";
      if (nextActive) {
        projectNodeToRoot(nextActive);
      } else {
        projectNodeToRoot("");
      }
    }
  };

  const setConnected = (nodeId: string, scope: AccessScope, label?: string) => {
    ensureNodeEntry(nodeId, {
      kind: "local",
      label: label ?? "本机宿主",
      connected: true,
      status: "connected",
      grantedScope: scope,
    });
    setState("localNodeId", nodeId);
    setState("nodesById", nodeId, {
      kind: "local",
      label: label ?? state.nodesById[nodeId]?.label ?? "本机宿主",
      connected: true,
      status: "connected",
      disconnectCategory: null,
      disconnectReason: null,
      grantedScope: scope,
    });
    if (!state.activeNodeId || state.activeNodeId === nodeId || state.localNodeId === nodeId) {
      projectNodeToRoot(nodeId);
    }
  };

  const setDisconnected = (reason: string, targetNodeId?: string) => {
    const nid = targetNodeId ?? (state.localNodeId || state.activeNodeId || state.nodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, {
        connected: false,
        status: "disconnected",
        disconnectReason: reason,
      });
      if (state.activeNodeId === nid || state.nodeId === nid) {
        setState({
          connected: false,
          disconnectReason: reason,
        });
      }
      return;
    }
    setState({
      connected: false,
      disconnectReason: reason,
    });
  };

  const switchActiveNode = (nodeId: string) => {
    if (!state.nodesById[nodeId]) return;
    setState("pendingAttachments", []);
    projectNodeToRoot(nodeId);
  };

  const setHostStatus = (snapshot: HostStatusSnapshot, targetNodeId?: string) => {
    const nid = targetNodeId ?? (snapshot.nodeId || state.localNodeId || state.activeNodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "hostStatus", snapshot);
    }
    if (!nid || nid === state.activeNodeId || nid === state.nodeId) {
      setState("hostStatus", snapshot);
    }
  };

  const setNodeStorageStats = (nodeId: string, stats: StorageStatsResult | null) => {
    if (nodeId && state.nodesById[nodeId]) {
      setState("nodesById", nodeId, "storageStats", stats);
    }
  };

  const setSessions = (summaries: readonly SessionSummary[], targetNodeId?: string) => {
    const nid = targetNodeId ?? (state.activeNodeId || state.nodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "sessions", [...summaries]);
    }
    if (!nid || nid === state.activeNodeId || nid === state.nodeId) {
      const visible = filterVisibleSessions(summaries, state.includeArchived);
      setState("sessions", reconcile(visible, { key: "sessionId" }));
    }
  };

  const setIncludeArchived = (include: boolean) => {
    setState("includeArchived", include);
    const active = state.activeNodeId ? state.nodesById[state.activeNodeId] : undefined;
    if (active) {
      const visible = filterVisibleSessions(active.sessions, include);
      setState("sessions", reconcile(visible, { key: "sessionId" }));
    }
  };

  const selectSession = (sessionId: string | null, targetNodeId?: string) => {
    const nid = targetNodeId ?? (state.activeNodeId || state.nodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "selectedSessionId", sessionId);
      if (nid !== state.activeNodeId) {
        projectNodeToRoot(nid);
        return;
      }
    }
    setState("selectedSessionId", sessionId);
  };

  const selectNodeAndSession = (nodeId: string, sessionId: string) => {
    if (!state.nodesById[nodeId]) return;
    if (state.activeNodeId !== nodeId) {
      setState("pendingAttachments", []);
    }
    setState("nodesById", nodeId, "selectedSessionId", sessionId);
    projectNodeToRoot(nodeId);
  };

  const setLoadingHistory = (loading: boolean) => {
    setState("loadingHistory", loading);
  };

  const setStatusBanner = (msg: string | null) => {
    setState("statusBanner", msg);
  };

  const ensureSessionKey = (nodeId: string, sessionId: string) => {
    const key = makeSessionKey(nodeId, sessionId);
    if (!state.timelinesByKey[key]) {
      const summary = state.sessions.find((s) => s.sessionId === sessionId);
      setState(
        "timelinesByKey",
        key,
        toMutableTimeline(
          createEmptySessionTimeline(nodeId, sessionId, summary?.generation ?? null),
        ),
      );
    }
    return key;
  };

  const mergeHistoryPage = (
    nodeId: string,
    page: SessionHistoryPageResult,
    options?: { readonly updateCursorTurn?: boolean | undefined },
  ) => {
    const key = ensureSessionKey(nodeId, page.sessionId);
    const subId = page.subagentSessionId ?? null;
    if (subId !== null) {
      setState(
        "timelinesByKey",
        key,
        produce((draft) => {
          const next = applyHistoryPage(draft, page, options);
          draft.generation = next.generation;
          const subState = next.subagentTimelines[subId];
          if (subState) {
            draft.subagentTimelines[subId] = subState;
          }
        }),
      );
      return;
    }

    const current = state.timelinesByKey[key];
    if (!current) {
      return;
    }
    const next = applyHistoryPage(current, page, options);
    setState("timelinesByKey", key, "generation", next.generation);
    setState("timelinesByKey", key, "lastEventSeq", next.lastEventSeq);
    setState("timelinesByKey", key, "hasWriteGap", next.hasWriteGap);
    setState("timelinesByKey", key, "mainNextCursorTurn", next.mainNextCursorTurn);
    setState(
      "timelinesByKey",
      key,
      "mainItems",
      reconcile(next.mainItems.map((it) => ({ ...it })), { key: "itemKey" }),
    );
  };

  const mergeSubagentsList = (nodeId: string, result: SessionSubagentsListResult) => {
    const key = ensureSessionKey(nodeId, result.sessionId);
    setState(
      "timelinesByKey",
      key,
      produce((draft) => {
        const next = applySubagentsList(draft, result);
        draft.generation = next.generation;
        draft.subagentIndex = [...next.subagentIndex];
      }),
    );
  };

  /**
   * 路径级应用实时流式增量：
   * 若目标条目已存在于主列表且仅为 `text` / `isComplete` / `approvalCard` / `delegation` 更新，
   * 直接按索引定点写字段，避免整体替换数组导致外层视图抖动或失焦。
   */
  const mergeStreamDelta = (nodeId: string, frame: CursorStreamFrame<TimelineDelta>) => {
    const key = ensureSessionKey(nodeId, frame.streamId);
    const current = state.timelinesByKey[key];
    if (!current) {
      return;
    }

    if (current.generation !== null && current.generation !== frame.stamp.generation) {
      return;
    }

    const subId = frame.delta.subagentSessionId ?? null;
    if (subId === null) {
      const existingIdx = current.mainItems.findIndex(
        (item) => item.itemKey === frame.delta.itemKey,
      );
      if (existingIdx !== -1) {
        const existingItem = current.mainItems[existingIdx];
        if (!existingItem || frame.stamp.eventSeq <= existingItem.lastItemEventSeq) {
          return;
        }
        const incomingText = frame.delta.textDelta ?? "";
        const nextText =
          frame.mergeMode === "replace"
            ? (frame.delta.textDelta !== null ? incomingText : existingItem.text)
            : `${existingItem.text}${incomingText}`;

        setState("timelinesByKey", key, "generation", frame.stamp.generation);
        setState(
          "timelinesByKey",
          key,
          "lastEventSeq",
          Math.max(current.lastEventSeq, frame.stamp.eventSeq),
        );
        setState(
          "timelinesByKey",
          key,
          "mainItems",
          existingIdx,
          produce((itemDraft) => {
            itemDraft.lastItemEventSeq = frame.stamp.eventSeq;
            itemDraft.isComplete = frame.delta.isComplete;
            itemDraft.text = nextText;
            if (frame.delta.delegation != null) {
              itemDraft.delegation = frame.delta.delegation;
            }
            if (frame.delta.approvalCard != null) {
              itemDraft.approvalCard = frame.delta.approvalCard;
            }
            if (frame.mergeMode === "replace") {
              itemDraft.promptStatus = frame.delta.promptStatus ?? null;
            } else if (frame.delta.promptStatus != null) {
              itemDraft.promptStatus = frame.delta.promptStatus;
            }
          }),
        );
        return;
      }

      const next = applyStreamDelta(current, frame);
      setState("timelinesByKey", key, "generation", next.generation);
      setState("timelinesByKey", key, "lastEventSeq", next.lastEventSeq);
      setState(
        "timelinesByKey",
        key,
        "mainItems",
        reconcile(next.mainItems.map((it) => ({ ...it })), { key: "itemKey" }),
      );
      return;
    }

    setState(
      "timelinesByKey",
      key,
      produce((draft) => {
        const next = applyStreamDelta(draft, frame);
        draft.generation = next.generation;
        draft.lastEventSeq = next.lastEventSeq;
        const subState = next.subagentTimelines[subId];
        if (subState) {
          draft.subagentTimelines[subId] = subState;
        }
      }),
    );
  };

  const resetGeneration = (
    nodeId: string,
    sessionId: string,
    newGeneration: TimelineGenerationToken,
  ) => {
    const key = ensureSessionKey(nodeId, sessionId);
    setState("timelinesByKey", key, (prev) =>
      toMutableTimeline(
        resetSessionGeneration(
          prev ?? createEmptySessionTimeline(nodeId, sessionId, newGeneration),
          newGeneration,
        ),
      ),
    );
  };

  const removeSessionLocally = (nodeId: string, sessionId: string) => {
    const entry = state.nodesById[nodeId];
    if (entry) {
      const nextSessions = entry.sessions.filter((s) => s.sessionId !== sessionId);
      setState("nodesById", nodeId, "sessions", nextSessions);
      if (entry.selectedSessionId === sessionId) {
        const nextSel = filterVisibleSessions(nextSessions, state.includeArchived)[0]?.sessionId ?? null;
        setState("nodesById", nodeId, "selectedSessionId", nextSel);
      }
    }
    if (!entry || state.activeNodeId === nodeId || state.nodeId === nodeId) {
      const filtered = state.sessions.filter((s) => s.sessionId !== sessionId);
      setState("sessions", filtered);
      if (state.selectedSessionId === sessionId) {
        setState("selectedSessionId", filtered[0]?.sessionId ?? null);
      }
    }
    const key = makeSessionKey(nodeId, sessionId);
    setState(
      "timelinesByKey",
      produce((map) => {
        delete map[key];
      }),
    );
  };

  const addPendingAttachment = (chip: PendingAttachmentChip) => {
    setState("pendingAttachments", (prev) => [...prev, chip]);
  };

  const removePendingAttachment = (blobId: string) => {
    setState("pendingAttachments", (prev) => prev.filter((item) => item.blobId !== blobId));
  };

  const clearPendingAttachments = () => {
    setState("pendingAttachments", []);
  };

  /**
   * 断连后准备重连时的状态清理：
   * 复位连接与过期错误提示、清空旧状态快照，但保留 `selectedSessionId` 以便重连后自动恢复当前会话。
   */
  const resetForReconnect = () => {
    const localId = state.localNodeId;
    if (localId && state.nodesById[localId]) {
      setState("nodesById", localId, {
        connected: false,
        status: "disconnected",
        disconnectReason: null,
        hostStatus: null,
        storageStats: null,
      });
    }
    setState({
      connected: false,
      disconnectReason: null,
      statusBanner: null,
      loadingHistory: false,
      hostStatus: null,
    });
  };

  return {
    state,
    setStartupMeta,
    upsertRemoteNodeSnapshot,
    removeRemoteNode,
    switchActiveNode,
    selectNodeAndSession,
    setConnected,
    setDisconnected,
    setHostStatus,
    setNodeStorageStats,
    setSessions,
    setIncludeArchived,
    selectSession,
    setLoadingHistory,
    setStatusBanner,
    mergeHistoryPage,
    mergeSubagentsList,
    mergeStreamDelta,
    resetGeneration,
    removeSessionLocally,
    addPendingAttachment,
    removePendingAttachment,
    clearPendingAttachments,
    resetForReconnect,
  };
}
