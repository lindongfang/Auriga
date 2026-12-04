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
  type SessionHistoryPageResult,
  type SessionSubagentsListResult,
  type SessionSummary,
  type SessionTimelineState,
  type SubagentDelegationPayload,
  type SubagentIndexEntry,
  type SubagentTimelineState,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineItemKind,
} from "@auriga/contract-client";

/** 待发送的本地临时附件芯片状态。 */
export interface PendingAttachmentChip {
  blobId: string;
  name: string;
  mediaType: string;
  byteLen: number;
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

/** 创建基于 SolidJS `createStore` 的路径级工作台状态控制器。 */
export function createWorkbenchStore() {
  const [state, setState] = createStore<WorkbenchStoreState>({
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

  const setConnected = (nodeId: string, scope: AccessScope) => {
    setState({
      connected: true,
      disconnectReason: null,
      nodeId,
      grantedScope: scope,
    });
  };

  const setDisconnected = (reason: string) => {
    setState({
      connected: false,
      disconnectReason: reason,
    });
  };

  const setHostStatus = (snapshot: HostStatusSnapshot) => {
    setState("hostStatus", snapshot);
  };

  const setSessions = (summaries: readonly SessionSummary[]) => {
    const visible = state.includeArchived
      ? summaries
      : summaries.filter((s) => !s.archived);
    setState("sessions", reconcile([...visible], { key: "sessionId" }));
  };

  const setIncludeArchived = (include: boolean) => {
    setState("includeArchived", include);
  };

  const selectSession = (sessionId: string | null) => {
    setState("selectedSessionId", sessionId);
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
    setState(
      "sessions",
      state.sessions.filter((s) => s.sessionId !== sessionId),
    );
    const key = makeSessionKey(nodeId, sessionId);
    setState(
      "timelinesByKey",
      produce((map) => {
        delete map[key];
      }),
    );
    if (state.selectedSessionId === sessionId) {
      setState("selectedSessionId", state.sessions[0]?.sessionId ?? null);
    }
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
    setConnected,
    setDisconnected,
    setHostStatus,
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
