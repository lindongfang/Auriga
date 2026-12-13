/**
 * SolidJS `createStore` 路径级响应式工作台状态管理与权限裁剪辅助。
 *
 * 遵守 `styles -> components -> workbench` 分层，使用路径级 `setState` 更新正文与终态，
 * 确保高频流式增量更新期间绝不替换外层容器树或打断输入框焦点。
 */

import { createPromptFeedback } from "./session-recovery.js";
import { createStore, produce, reconcile } from "solid-js/store";
import {
  applyHistoryPage,
  applyInitialHistory,
  applyStreamDelta,
  projectLiveText,
  applySubagentsList,
  collectSessionTreePendingGates,
  createEmptySessionTimeline,
  makeSessionKey,
  resetSessionGeneration,
  type AccessScope,
  type ApprovalCardPayload,
  type CursorStreamFrame,
  type DiagnosticNoticePayload,
  type ElicitationCardPayload,
  type ExternalPreviewItem,
  type FileDiffPayload,
  type HostStatusSnapshot,
  type PlanChecklistPayload,
  type ProjectedTimelineItem,
  type RemoteDisconnectCategory,
  type SessionHistoryPageResult,
  type SessionSubagentsListResult,
  type SessionSummary,
  type SessionTimelineState,
  type RecoverLaggedStreamResult,
  type SessionTreePendingGates,
  type StorageStatsResult,
  type SubagentDelegationPayload,
  type SubagentIndexEntry,
  type SubagentTimelineState,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineItemKind,
  type TurnUsagePayload,
  type UserPromptStatus,
  type WorkspaceFileChangeKind,
} from "@auriga/contract-client";
import type { RemoteNodeSnapshot } from "./platform-port.js";

/** 待发送的本地临时附件芯片状态。 */
export interface PendingAttachmentChip {
  blobId: string;
  name: string;
  mediaType: string;
  byteLen: number;
}

/** 输入框内 `@` 工作区相对路径引用芯片状态。 */
export interface WorkspaceMentionChip {
  path: string;
  label?: string | undefined;
  changeKind?: WorkspaceFileChangeKind | null | undefined;
}

/** 按复合会话键隔离保存的输入框草稿、引用芯片与待发附件。 */
export interface SessionComposerDraft {
  text: string;
  mentions: WorkspaceMentionChip[];
  pendingAttachments: PendingAttachmentChip[];
}

/** 触发临时 `Blob` 租约释放的四类清理场景原因。 */
export type BlobLeaseReleaseReason =
  | "remove_attachment"
  | "session_delete_hard"
  | "remote_node_disconnect"
  | "remote_node_remove"
  | "leave_external_preview";

/** 单次临时 `Blob` 租约释放记录（供审计与测试验证）。 */
export interface ReleasedBlobLeaseRecord {
  readonly nodeId: string;
  readonly blobId: string;
  readonly reason: BlobLeaseReleaseReason;
  readonly releasedAtMs: number;
}

/** 创建工作台状态控制器时的可选宿主能力注入选项。 */
export interface WorkbenchStoreOptions {
  readonly releaseBlobLease?:
    | ((
        nodeId: string,
        blobId: string,
        reason: BlobLeaseReleaseReason,
      ) => void | Promise<void>)
    | undefined;
}

/** 会话生命周期聚合状态（严格优先级：`approval -> question -> running -> done -> idle`）。 */
export type ThreadLifecycleStatus = "approval" | "question" | "running" | "done" | "idle";

/** 侧栏活跃状态筛选（单行 4 项：全部 / 待介入 / 运行 / 已完成）。 */
export type ActiveSidebarStatusFilter = "all" | "blocked" | "running" | "done";

/** 侧栏会话状态筛选（含归档箱内部使用的 `"archived"`）。 */
export type SidebarStatusFilter = ActiveSidebarStatusFilter | "archived";

/** 侧栏左活动栏视图模式（层级树 / 状态优先级 / 归档箱）。 */
export type WorkbenchSidebarViewMode = "hierarchy" | "priority" | "archived";

/** 可持久化的常用活跃视图模式（冷启动不恢复低频归档箱）。 */
export type WorkbenchPreferredViewMode = "hierarchy" | "priority";

/** 侧栏节点范围筛选。 */
export type SidebarNodeScope = "all" | (string & {});

/** 零落库外部原生历史只读预览槽位模型（绝不写入 `sessions` 或 `timelinesByKey`）。 */
export interface ExternalPreviewThreadState {
  readonly key: string;
  readonly nodeId: string;
  readonly harnessId: string;
  readonly nativeSessionId: string;
  readonly workspacePath: string;
  readonly title: string | null;
  readonly items: readonly ExternalPreviewItem[];
  readonly truncated: boolean;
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
  display?: ProjectedTimelineItem["display"];
  details?: ProjectedTimelineItem["details"];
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
  fileDiff: FileDiffPayload | null;
  turnUsage: TurnUsagePayload | null;
  compactedAtMs: number | null;
  createdAtMs: number | null;
  payloadRawBytes: number | null;
  planChecklist: PlanChecklistPayload | null;
  elicitationCard: ElicitationCardPayload | null;
  diagnosticNotice: DiagnosticNoticePayload | null;
}

/** `createStore` 内部使用的可变会话时间线模型（与 `SessionTimelineState` 结构兼容）。 */
interface MutableSessionTimeline {
  nodeId: string;
  sessionId: string;
  generation: TimelineGenerationToken | null;
  lastEventSeq: number;
  hasWriteGap: boolean;
  mainItems: MutableTimelineItem[];
  mainNextContinuation: string | null;
  mainNextCursorTurn: number | null;
  subagentIndex: SubagentIndexEntry[];
  subagentTimelines: Record<string, SubagentTimelineState>;
}

/** 工作台根 store 数据结构（供 SolidJS `createStore` 进行路径级写更新）。 */
export interface WorkbenchStoreState {
  localNodeId: string | null;
  activeNodeId: string;
  nodeOrder: string[];
  nodesById: Record<string, WorkbenchNodeEntry>;
  desktopDeviceId: string | null;
  desktopKeyProtectionLevel: string | null;
  desktopKeyError: string | null;
  desktopProductVersion: string | null;
  desktopProtocolVersion: number | null;
  localHostProductVersion: string | null;
  localHostProtocolVersion: number | null;
  connected: boolean;
  disconnectReason: string | null;
  nodeId: string;
  grantedScope: AccessScope;
  hostStatus: HostStatusSnapshot | null;
  sessions: SessionSummary[];
  includeArchived: boolean;
  selectedSessionId: string | null;
  sidebarViewMode: WorkbenchSidebarViewMode;
  preferredActiveViewMode: WorkbenchPreferredViewMode;
  lastActiveStatusFilter: ActiveSidebarStatusFilter;
  sidebarStatusFilter: SidebarStatusFilter;
  sidebarNodeScope: SidebarNodeScope;
  pinnedSessionKey: string | null;
  composerDraftsByKey: Record<string, SessionComposerDraft>;
  externalPreviewThread: ExternalPreviewThreadState | null;
  releasedBlobLeaseLog: ReleasedBlobLeaseRecord[];
  timelinesByKey: Record<string, MutableSessionTimeline>;
  loadingHistory: boolean;
  pendingAttachments: PendingAttachmentChip[];
  statusBanner: string | null;
}

/** 构造外部原生会话只读预览专用草稿作用域键：`ext::${nodeId}::${harnessId}::${nativeSessionId}`。 */
export function makeExternalPreviewKey(
  nodeId: string,
  harnessId: string,
  nativeSessionId: string,
): string {
  return `ext::${nodeId}::${harnessId}::${nativeSessionId}`;
}

function createEmptyComposerDraft(): SessionComposerDraft {
  return {
    text: "",
    mentions: [],
    pendingAttachments: [],
  };
}

function cloneComposerDraft(draft: SessionComposerDraft): SessionComposerDraft {
  return {
    text: draft.text,
    mentions: draft.mentions.map((m) => ({ ...m })),
    pendingAttachments: draft.pendingAttachments.map((a) => ({ ...a })),
  };
}

function isComposerDraftNonEmpty(draft: SessionComposerDraft | undefined | null): boolean {
  if (!draft) {
    return false;
  }
  return (
    draft.text.length > 0 ||
    draft.mentions.length > 0 ||
    draft.pendingAttachments.length > 0
  );
}

function extractNodeIdFromScopeKey(scopeKey: string, fallbackNodeId: string): string {
  if (scopeKey.startsWith("ext::")) {
    const rest = scopeKey.slice("ext::".length);
    const sep = rest.indexOf("::");
    return sep > 0 ? rest.slice(0, sep) : fallbackNodeId;
  }
  const sep = scopeKey.indexOf("::");
  if (sep > 0) {
    const candidate = scopeKey.slice(0, sep);
    return candidate === "__default__" ? fallbackNodeId : candidate;
  }
  return fallbackNodeId;
}

function hasIncompleteStreamingWorkInItems(
  items: readonly ProjectedTimelineItem[],
): boolean {
  for (const item of items) {
    if (item.kind === "subagent_delegation" && item.delegation?.status === "running") {
      return true;
    }
    if (
      !item.isComplete &&
      item.kind !== "approval_card" &&
      item.kind !== "elicitation_card"
    ) {
      return true;
    }
  }
  return false;
}

/**
 * 判定会话当前是否仍存在真实活跃运行中的工作（独立于阻塞式审批/提问门禁）。
 *
 * 一旦回合完结、不再存在未定稿的非门禁流式条目且子代理全部收敛，必须返回 `false`。
 */
export function hasLiveRunningWork(
  summary: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
): boolean {
  if (summary?.isRunning === true) {
    return true;
  }
  if (!timeline) {
    return false;
  }
  if (timeline.subagentIndex.some((entry) => entry.status === "running")) {
    return true;
  }
  if (hasIncompleteStreamingWorkInItems(timeline.mainItems)) {
    return true;
  }
  for (const subTimeline of Object.values(timeline.subagentTimelines)) {
    if (hasIncompleteStreamingWorkInItems(subTimeline.items)) {
      return true;
    }
  }
  return false;
}

/**
 * 判定会话当前是否因待决审批或待决结构化提问而阻塞等待用户介入。
 *
 * 结合时间线全树门禁聚合与权威摘要 `summary.pendingApprovals`（覆盖主时间线已加载但折叠子/孙会话尚未加载场景）。
 */
export function isThreadBlockedOnUser(
  summary: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
): boolean {
  const gates = timeline ? collectSessionTreePendingGates(timeline) : null;
  return (
    (gates !== null &&
      (gates.pendingApprovals.length > 0 || gates.pendingElicitations.length > 0)) ||
    (summary?.pendingApprovals ?? 0) > 0
  );
}

/** 判定会话当前是否处于活跃回合（运行中或等待用户裁决阻塞）。 */
export function isThreadActiveTurn(
  summary: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
): boolean {
  return hasLiveRunningWork(summary, timeline) || isThreadBlockedOnUser(summary, timeline);
}

/**
 * 计算会话聚合生命周期状态。
 *
 * 严格优先级：`approval > question > running > done > idle`。
 */
export function computeThreadLifecycleStatus(
  summary: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
): ThreadLifecycleStatus {
  const gates = timeline ? collectSessionTreePendingGates(timeline) : null;

  if (
    (gates !== null && gates.pendingApprovals.length > 0) ||
    (summary?.pendingApprovals ?? 0) > 0
  ) {
    return "approval";
  }
  if (gates !== null && gates.pendingElicitations.length > 0) {
    return "question";
  }
  if (hasLiveRunningWork(summary, timeline)) {
    return "running";
  }
  if (timeline != null && timeline.mainItems.length > 0) {
    return "done";
  }
  return "idle";
}

/** 按主动侧栏状态筛选胶囊与节点范围判定指定会话是否命中筛选列表。 */
export function matchesSidebarFilter(
  summary: SessionSummary,
  timeline: SessionTimelineState | null | undefined,
  sessionNodeId: string,
  statusFilter: SidebarStatusFilter,
  nodeScope: SidebarNodeScope,
): boolean {
  if (nodeScope !== "all" && sessionNodeId !== nodeScope) {
    return false;
  }
  if (statusFilter === "archived") {
    return Boolean(summary.archived);
  }
  if (summary.archived) {
    return false;
  }
  if (statusFilter === "all") {
    return true;
  }
  const status = computeThreadLifecycleStatus(summary, timeline);
  if (statusFilter === "blocked") {
    return status === "approval" || status === "question";
  }
  if (statusFilter === "done") {
    return status === "done" || status === "idle";
  }
  return status === "running";
}

/**
 * 防跳台守卫：在非用户主动换筛选操作期间，仅校对节点在线、节点范围与归档态一致性，
 * 故意忽略 `blocked` / `running` / `done` 动态状态变迁，避免画布在操作卡片后突然跳台。
 */
export function canKeepActiveThreadPinned(
  summary: SessionSummary | null | undefined,
  sessionNodeId: string,
  nodeConnected: boolean,
  statusFilter: SidebarStatusFilter,
  nodeScope: SidebarNodeScope,
): boolean {
  if (!summary || !nodeConnected) {
    return false;
  }
  if (nodeScope !== "all" && sessionNodeId !== nodeScope) {
    return false;
  }
  if (Boolean(summary.archived) !== (statusFilter === "archived")) {
    return false;
  }
  return true;
}

function toMutableTimeline(src: SessionTimelineState): MutableSessionTimeline {
  return {
    nodeId: src.nodeId,
    sessionId: src.sessionId,
    generation: src.generation,
    lastEventSeq: src.lastEventSeq,
    hasWriteGap: src.hasWriteGap,
    mainItems: src.mainItems.map((it) => ({ ...it })),
    mainNextContinuation: src.mainNextContinuation ?? null,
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

const EMPTY_TREE_GATES: SessionTreePendingGates = {
  pendingApprovals: [],
  pendingElicitations: [],
  pendingApprovalCountBySubagent: {},
  pendingElicitationCountBySubagent: {},
};

/** 创建基于 SolidJS `createStore` 的路径级多节点工作台状态控制器。 */
export function createWorkbenchStore(options?: WorkbenchStoreOptions) {
  const [state, setState] = createStore<WorkbenchStoreState>({
    localNodeId: null,
    activeNodeId: "",
    nodeOrder: [],
    nodesById: {},
    desktopDeviceId: null,
    desktopKeyProtectionLevel: null,
    desktopKeyError: null,
    desktopProductVersion: null,
    desktopProtocolVersion: null,
    localHostProductVersion: null,
    localHostProtocolVersion: null,
    connected: false,
    disconnectReason: null,
    nodeId: "",
    grantedScope: "unknown",
    hostStatus: null,
    sessions: [],
    includeArchived: false,
    selectedSessionId: null,
    sidebarViewMode: "hierarchy",
    preferredActiveViewMode: "hierarchy",
    lastActiveStatusFilter: "all",
    sidebarStatusFilter: "all",
    sidebarNodeScope: "all",
    pinnedSessionKey: null,
    composerDraftsByKey: {},
    externalPreviewThread: null,
    releasedBlobLeaseLog: [],
    timelinesByKey: {},
    loadingHistory: false,
    pendingAttachments: [],
    statusBanner: null,
  });

  const resolveCurrentDraftScope = (): { readonly key: string; readonly nodeId: string } => {
    if (state.externalPreviewThread) {
      return {
        key: state.externalPreviewThread.key,
        nodeId: state.externalPreviewThread.nodeId,
      };
    }
    const nid = state.activeNodeId || state.nodeId || state.localNodeId || "";
    const sid =
      state.selectedSessionId ??
      (nid ? (state.nodesById[nid]?.selectedSessionId ?? null) : null);
    if (nid && sid) {
      return { key: makeSessionKey(nid, sid), nodeId: nid };
    }
    return {
      key: nid ? `${nid}::__unselected__` : "__default__::__unselected__",
      nodeId: nid,
    };
  };

  const prompts = createPromptFeedback(
    (key) => state.composerDraftsByKey[key],
    (key) => consumeComposerDraft(key),
  );

  const syncPendingAttachmentsMirror = () => {
    const scope = resolveCurrentDraftScope();
    const draft = state.composerDraftsByKey[scope.key];
    const nextAttachments = draft ? draft.pendingAttachments.map((a) => ({ ...a })) : [];
    setState("pendingAttachments", nextAttachments);
  };

  const releaseAttachmentsForNode = (
    nodeId: string,
    attachments: readonly PendingAttachmentChip[],
    reason: BlobLeaseReleaseReason,
  ) => {
    if (attachments.length === 0) {
      return;
    }
    const nowMs = Date.now();
    const records: ReleasedBlobLeaseRecord[] = [];
    for (const chip of attachments) {
      if (!chip.blobId) {
        continue;
      }
      records.push({
        nodeId,
        blobId: chip.blobId,
        reason,
        releasedAtMs: nowMs,
      });
      if (options?.releaseBlobLease) {
        try {
          const res = options.releaseBlobLease(nodeId, chip.blobId, reason);
          if (
            res !== null &&
            typeof res === "object" &&
            "then" in res &&
            typeof res.then === "function"
          ) {
            void Promise.resolve(res).catch(() => {
              // 孤立吸收异步租约释放失败，防止中断其余 blobId 释放与状态清理
            });
          }
        } catch {
          // 孤立吸收同步抛出异常，防止中断其余 blobId 释放与状态清理
        }
      }
    }
    if (records.length > 0) {
      setState("releasedBlobLeaseLog", (prev) => [...prev, ...records]);
    }
  };

  const releaseAllDraftsForNode = (nodeId: string, reason: BlobLeaseReleaseReason) => {
    prompts.disconnect(nodeId, true);
    const regularPrefix = `${nodeId}::`;
    const externalPrefix = `ext::${nodeId}::`;
    const collectedAttachments: PendingAttachmentChip[] = [];

    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        for (const key of Object.keys(drafts)) {
          if (key.startsWith(regularPrefix) || key.startsWith(externalPrefix)) {
            const entry = drafts[key];
            if (entry && entry.pendingAttachments.length > 0) {
              collectedAttachments.push(...entry.pendingAttachments.map((a) => ({ ...a })));
            }
            delete drafts[key];
          }
        }
      }),
    );

    if (state.externalPreviewThread?.nodeId === nodeId) {
      setState("externalPreviewThread", null);
    }

    syncPendingAttachmentsMirror();
    releaseAttachmentsForNode(nodeId, collectedAttachments, reason);
  };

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
        pinnedSessionKey: null,
      });
      syncPendingAttachmentsMirror();
      return;
    }
    const switched = state.nodeId !== nodeId;
    const visible = filterVisibleSessions(entry.sessions, state.includeArchived);
    setState({
      activeNodeId: entry.nodeId,
      nodeId: entry.nodeId,
      connected: entry.connected,
      disconnectReason: entry.disconnectReason,
      grantedScope: entry.grantedScope,
      hostStatus: entry.hostStatus,
      selectedSessionId: entry.selectedSessionId,
      pinnedSessionKey: entry.selectedSessionId
        ? makeSessionKey(entry.nodeId, entry.selectedSessionId)
        : null,
    });
    // sessionId 只在节点内唯一，跨节点原位归并会改写旧节点共享的能力对象。
    if (switched) setState("sessions", visible.map(session => ({ ...session })));
    else setState("sessions", reconcile(visible, { key: "sessionId" }));
    syncPendingAttachmentsMirror();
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
    readonly desktopDeviceId?: string | null | undefined;
    readonly desktopKeyProtectionLevel?: string | null | undefined;
    readonly desktopKeyError?: string | null | undefined;
    readonly desktopProductVersion?: string | null | undefined;
    readonly desktopProtocolVersion?: number | null | undefined;
    readonly localHostProductVersion?: string | null | undefined;
    readonly localHostProtocolVersion?: number | null | undefined;
  }) => {
    setState({
      desktopDeviceId: meta.desktopDeviceId ?? null,
      desktopKeyProtectionLevel: meta.desktopKeyProtectionLevel ?? null,
      desktopKeyError: meta.desktopKeyError ?? null,
      desktopProductVersion:
        meta.desktopProductVersion === undefined
          ? state.desktopProductVersion
          : meta.desktopProductVersion,
      desktopProtocolVersion:
        meta.desktopProtocolVersion === undefined
          ? state.desktopProtocolVersion
          : meta.desktopProtocolVersion,
      localHostProductVersion:
        meta.localHostProductVersion === undefined
          ? state.localHostProductVersion
          : meta.localHostProductVersion,
      localHostProtocolVersion:
        meta.localHostProtocolVersion === undefined
          ? state.localHostProtocolVersion
          : meta.localHostProtocolVersion,
    });
  };

  const upsertRemoteNodeSnapshot = (snap: RemoteNodeSnapshot) => {
    const scope = normalizeScopeString(snap.grantedScope);
    const isConnected = snap.status === "connected";
    if (!isConnected) prompts.disconnect(snap.nodeId);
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

  const disconnectRemoteNode = (nodeId: string, reason = "disconnected") => {
    if (state.nodesById[nodeId]) {
      setState("nodesById", nodeId, {
        connected: false,
        status: "disconnected",
        disconnectReason: reason,
      });
      if (state.activeNodeId === nodeId || state.nodeId === nodeId) {
        setState({
          connected: false,
          disconnectReason: reason,
        });
      }
    }
    releaseAllDraftsForNode(nodeId, "remote_node_disconnect");
  };

  const removeRemoteNode = (nodeId: string) => {
    releaseAllDraftsForNode(nodeId, "remote_node_remove");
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
    if (nid) prompts.disconnect(nid);
    const isLocalHost =
      !nid || nid === state.localNodeId || state.nodesById[nid]?.kind === "local";
    if (isLocalHost) {
      setState({
        localHostProductVersion: null,
        localHostProtocolVersion: null,
      });
    }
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

  const clearExternalPreviewThread = (
    reason: BlobLeaseReleaseReason = "leave_external_preview",
  ) => {
    const prev = state.externalPreviewThread;
    if (!prev) {
      return;
    }
    const prevDraft = state.composerDraftsByKey[prev.key];
    const stagedAttachments = prevDraft
      ? prevDraft.pendingAttachments.map((a) => ({ ...a }))
      : [];
    setState("externalPreviewThread", null);
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        delete drafts[prev.key];
      }),
    );
    syncPendingAttachmentsMirror();
    releaseAttachmentsForNode(prev.nodeId, stagedAttachments, reason);
  };

  const openExternalPreviewThread = (input: {
    readonly nodeId: string;
    readonly harnessId: string;
    readonly nativeSessionId: string;
    readonly workspacePath: string;
    readonly title?: string | null | undefined;
    readonly items: readonly ExternalPreviewItem[];
    readonly truncated: boolean;
  }): ExternalPreviewThreadState => {
    const nextKey = makeExternalPreviewKey(
      input.nodeId,
      input.harnessId,
      input.nativeSessionId,
    );
    if (state.externalPreviewThread && state.externalPreviewThread.key !== nextKey) {
      clearExternalPreviewThread("leave_external_preview");
    }
    const nextPreview: ExternalPreviewThreadState = {
      key: nextKey,
      nodeId: input.nodeId,
      harnessId: input.harnessId,
      nativeSessionId: input.nativeSessionId,
      workspacePath: input.workspacePath,
      title: input.title ?? null,
      items: input.items.map((it) => ({ ...it })),
      truncated: input.truncated,
    };
    setState("externalPreviewThread", nextPreview);
    syncPendingAttachmentsMirror();
    return nextPreview;
  };

  const adoptExternalPreviewThread = (registeredSessionId: string) => {
    const preview = state.externalPreviewThread;
    if (!preview) {
      selectSession(registeredSessionId);
      return;
    }
    const targetNodeId = preview.nodeId;
    const targetKey = makeSessionKey(targetNodeId, registeredSessionId);
    const extDraft = state.composerDraftsByKey[preview.key];
    const targetDraft = state.composerDraftsByKey[targetKey];

    setState("externalPreviewThread", null);
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        if (
          extDraft &&
          isComposerDraftNonEmpty(extDraft) &&
          !isComposerDraftNonEmpty(targetDraft)
        ) {
          drafts[targetKey] = cloneComposerDraft(extDraft);
        }
        delete drafts[preview.key];
      }),
    );

    if (state.nodesById[targetNodeId]) {
      setState("nodesById", targetNodeId, "selectedSessionId", registeredSessionId);
      if (state.activeNodeId !== targetNodeId) {
        projectNodeToRoot(targetNodeId);
        return;
      }
    }
    setState({
      selectedSessionId: registeredSessionId,
      pinnedSessionKey: targetKey,
    });
    syncPendingAttachmentsMirror();
  };

  const switchActiveNode = (nodeId: string) => {
    if (!state.nodesById[nodeId]) return;
    if (state.externalPreviewThread) {
      clearExternalPreviewThread("leave_external_preview");
    }
    projectNodeToRoot(nodeId);
  };

  const setHostStatus = (snapshot: HostStatusSnapshot, targetNodeId?: string) => {
    const nid = targetNodeId ?? (snapshot.nodeId || state.localNodeId || state.activeNodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "hostStatus", snapshot);
    }
    const isLocalHost =
      !nid || nid === state.localNodeId || state.nodesById[nid]?.kind === "local";
    if (isLocalHost) {
      setState({
        localHostProductVersion: snapshot.productVersion,
        localHostProtocolVersion: snapshot.protocolVersion,
      });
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
    const normalized = summaries.map((s) => ({
      ...s,
      idleWarning: s.idleWarning ?? null,
    }));
    const nid = targetNodeId ?? (state.activeNodeId || state.nodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "sessions", normalized);
    }
    const visible = filterVisibleSessions(normalized, state.includeArchived);
    if (!nid || nid === state.activeNodeId || nid === state.nodeId) {
      setState(
        "sessions",
        reconcile(
          visible.map((s) => ({ ...s })),
          { key: "sessionId" },
        ),
      );
    }
  };

  const clearSessionIdleWarning = (nodeId: string, sessionId: string) => {
    if (nodeId && state.nodesById[nodeId]) {
      const idx = state.nodesById[nodeId].sessions.findIndex(
        (s) => s.sessionId === sessionId,
      );
      if (idx !== -1 && state.nodesById[nodeId].sessions[idx]?.idleWarning != null) {
        setState("nodesById", nodeId, "sessions", idx, "idleWarning", null);
      }
    }
    if (!nodeId || state.activeNodeId === nodeId || state.nodeId === nodeId) {
      const rootIdx = state.sessions.findIndex((s) => s.sessionId === sessionId);
      if (rootIdx !== -1 && state.sessions[rootIdx]?.idleWarning != null) {
        setState("sessions", rootIdx, "idleWarning", null);
      }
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
    if (state.externalPreviewThread) {
      clearExternalPreviewThread("leave_external_preview");
    }
    const nid = targetNodeId ?? (state.activeNodeId || state.nodeId);
    if (nid && state.nodesById[nid]) {
      setState("nodesById", nid, "selectedSessionId", sessionId);
      if (nid !== state.activeNodeId) {
        projectNodeToRoot(nid);
        return;
      }
    }
    setState({
      selectedSessionId: sessionId,
      pinnedSessionKey: nid && sessionId ? makeSessionKey(nid, sessionId) : null,
    });
    syncPendingAttachmentsMirror();
  };

  const selectNodeAndSession = (nodeId: string, sessionId: string) => {
    if (!state.nodesById[nodeId]) return;
    if (state.externalPreviewThread) {
      clearExternalPreviewThread("leave_external_preview");
    }
    setState("nodesById", nodeId, "selectedSessionId", sessionId);
    projectNodeToRoot(nodeId);
  };

  const applySidebarFilter = (
    nextStatusFilter?: SidebarStatusFilter | null,
    nextNodeScope?: SidebarNodeScope | null,
  ) => {
    const targetFilter = nextStatusFilter ?? state.sidebarStatusFilter;
    const targetScope = nextNodeScope ?? state.sidebarNodeScope;
    const nextViewMode: WorkbenchSidebarViewMode =
      targetFilter === "archived"
        ? "archived"
        : state.sidebarViewMode === "archived"
          ? state.preferredActiveViewMode
          : state.sidebarViewMode;
    setState({
      sidebarViewMode: nextViewMode,
      ...(targetFilter !== "archived" ? { lastActiveStatusFilter: targetFilter } : {}),
      sidebarStatusFilter: targetFilter,
      sidebarNodeScope: targetScope,
    });

    if (state.externalPreviewThread) {
      const ext = state.externalPreviewThread;
      const extNodeConnected = state.nodesById[ext.nodeId]?.connected ?? true;
      const keepExt =
        targetFilter === "all" &&
        extNodeConnected &&
        (targetScope === "all" || ext.nodeId === targetScope);
      if (!keepExt) {
        clearExternalPreviewThread("leave_external_preview");
      } else {
        return;
      }
    }

    const curNodeId = state.activeNodeId || state.nodeId;
    const curSessionId = state.selectedSessionId;
    const curNode = curNodeId ? state.nodesById[curNodeId] : undefined;
    const curSummary = curSessionId
      ? (curNode?.sessions.find((s) => s.sessionId === curSessionId) ??
        state.sessions.find((s) => s.sessionId === curSessionId))
      : undefined;
    const curTimeline =
      curNodeId && curSessionId
        ? state.timelinesByKey[makeSessionKey(curNodeId, curSessionId)]
        : undefined;
    const curNodeConnected = curNode ? curNode.connected : state.connected;

    if (
      curSummary &&
      curNodeConnected &&
      matchesSidebarFilter(curSummary, curTimeline, curNodeId, targetFilter, targetScope)
    ) {
      setState(
        "pinnedSessionKey",
        curNodeId && curSessionId ? makeSessionKey(curNodeId, curSessionId) : null,
      );
      return;
    }

    const candidateNodeIds =
      targetScope !== "all"
        ? [targetScope]
        : state.nodeOrder.length > 0
          ? state.nodeOrder
          : curNodeId
            ? [curNodeId]
            : [];

    for (const nid of candidateNodeIds) {
      const nodeEntry = state.nodesById[nid];
      if (!nodeEntry || !nodeEntry.connected) {
        continue;
      }
      for (const summary of nodeEntry.sessions) {
        const tl = state.timelinesByKey[makeSessionKey(nid, summary.sessionId)];
        if (matchesSidebarFilter(summary, tl, nid, targetFilter, targetScope)) {
          if (nid !== state.activeNodeId) {
            setState("nodesById", nid, "selectedSessionId", summary.sessionId);
            projectNodeToRoot(nid);
          } else {
            setState("nodesById", nid, "selectedSessionId", summary.sessionId);
            setState({
              selectedSessionId: summary.sessionId,
              pinnedSessionKey: makeSessionKey(nid, summary.sessionId),
            });
            syncPendingAttachmentsMirror();
          }
          return;
        }
      }
    }

    // 回退处理仅调用 setSessions 未走 nodesById 的单节点兼容状态
    if (!curNode && state.connected && (targetScope === "all" || curNodeId === targetScope)) {
      for (const summary of state.sessions) {
        const tl = state.timelinesByKey[makeSessionKey(curNodeId, summary.sessionId)];
        if (matchesSidebarFilter(summary, tl, curNodeId, targetFilter, targetScope)) {
          setState({
            selectedSessionId: summary.sessionId,
            pinnedSessionKey: curNodeId
              ? makeSessionKey(curNodeId, summary.sessionId)
              : null,
          });
          syncPendingAttachmentsMirror();
          return;
        }
      }
    }

    if (curNodeId && state.nodesById[curNodeId]) {
      setState("nodesById", curNodeId, "selectedSessionId", null);
    }
    setState({
      selectedSessionId: null,
      pinnedSessionKey: null,
    });
    syncPendingAttachmentsMirror();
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
      const nodeSessions = state.nodesById[nodeId]?.sessions ?? state.sessions;
      const summary = nodeSessions.find((s) => s.sessionId === sessionId);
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
    options?: { readonly historicalOnly?: boolean; readonly updateCursorTurn?: boolean | undefined },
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
    setState("timelinesByKey", key, "mainNextContinuation", next.mainNextContinuation ?? null);
    setState("timelinesByKey", key, "mainNextCursorTurn", next.mainNextCursorTurn);
    setState(
      "timelinesByKey",
      key,
      "mainItems",
      reconcile(next.mainItems.map((it) => ({ ...it })), { key: "anchorSeq" }),
    );
  };

  const commitInitialHistory = (
    nodeId: string,
    sessionId: string,
    pages: readonly SessionHistoryPageResult[],
  ) => {
    const key = ensureSessionKey(nodeId, sessionId);
    const current = state.timelinesByKey[key];
    const next = current && applyInitialHistory(current, pages);
    if (!next) return false;
    setState("timelinesByKey", key, toMutableTimeline(next));
    return true;
  };

  const commitRecovery = (
    nodeId: string,
    sessionId: string,
    recovery: Extract<RecoverLaggedStreamResult, { outcome: "recovered" }>,
  ) => {
    const key = makeSessionKey(nodeId, sessionId);
    const current = state.timelinesByKey[key];
    if (!current || current.generation !== recovery.generation) {
      throw new Error("恢复已过期");
    }
    let next: SessionTimelineState = current;
    for (const page of [...recovery.pagesChronological, ...recovery.subagentPages]) {
      next = applyHistoryPage(next, page, { updateCursorTurn: false });
    }
    if (recovery.subagentIndexResult) {
      next = applySubagentsList(next, recovery.subagentIndexResult);
    }
    const timelines = { ...next.subagentTimelines };
    const refreshed = new Set(recovery.subagentPages.map(page => page.subagentSessionId));
    for (const [id, sub] of Object.entries(timelines)) {
      if (!refreshed.has(id)) timelines[id] = { ...sub, hasLoadedHistory: false };
    }
    setState("timelinesByKey", key, toMutableTimeline({
      ...next, lastEventSeq: recovery.resumeEventSeq, subagentTimelines: timelines,
    }));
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
   * 若目标条目已存在于主列表，直接按索引定点写字段，避免整体替换数组导致外层视图抖动或失焦。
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

    const prevLastEventSeq = Number.isFinite(current.lastEventSeq) ? current.lastEventSeq : 0;
    const shouldClearIdleWarning =
      frame.stamp.eventSeq > prevLastEventSeq &&
      frame.delta.kind !== "approval_card" &&
      frame.delta.kind !== "elicitation_card";

    const subId = frame.delta.subagentSessionId ?? null;
    if (subId === null) {
      const existingIdx = current.mainItems.findIndex(
        (item) => item.itemKey === frame.delta.itemKey && item.anchorSeq === frame.stamp.anchorSeq,
      );
      if (existingIdx !== -1) {
        const existingItem = current.mainItems[existingIdx];
        if (!existingItem || frame.stamp.eventSeq <= existingItem.lastItemEventSeq) {
          return;
        }
        const next = projectLiveText(existingItem, frame);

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
            itemDraft.details = next.details;
            itemDraft.display = frame.delta.display ?? itemDraft.display;
            itemDraft.isComplete = frame.delta.isComplete;
            itemDraft.text = next.text;
            if (frame.delta.delegation != null) {
              itemDraft.delegation = frame.delta.delegation;
            }
            if (frame.delta.approvalCard != null) {
              itemDraft.approvalCard = frame.delta.approvalCard;
            }
            if (frame.delta.fileDiff != null) {
              itemDraft.fileDiff = frame.delta.fileDiff;
            }
            if (frame.delta.turnUsage != null) {
              itemDraft.turnUsage = frame.delta.turnUsage;
            }
            if (frame.delta.planChecklist != null) {
              itemDraft.planChecklist = frame.delta.planChecklist;
            }
            if (frame.delta.elicitationCard != null) {
              itemDraft.elicitationCard = frame.delta.elicitationCard;
            }
            if (frame.delta.diagnosticNotice != null) {
              itemDraft.diagnosticNotice = frame.delta.diagnosticNotice;
            }
            if (itemDraft.createdAtMs === null && frame.delta.createdAtMs != null) {
              itemDraft.createdAtMs = frame.delta.createdAtMs;
            }
            if (frame.mergeMode === "replace") {
              itemDraft.promptStatus = frame.delta.promptStatus ?? null;
            } else if (frame.delta.promptStatus != null) {
              itemDraft.promptStatus = frame.delta.promptStatus;
            }
          }),
        );
        if (shouldClearIdleWarning) {
          clearSessionIdleWarning(nodeId, frame.streamId);
        }
        return;
      }

      const next = applyStreamDelta(current, frame);
      setState("timelinesByKey", key, "generation", next.generation);
      setState("timelinesByKey", key, "lastEventSeq", next.lastEventSeq);
      setState(
        "timelinesByKey",
        key,
        "mainItems",
        reconcile(next.mainItems.map((it) => ({ ...it })), { key: "anchorSeq" }),
      );
      if (shouldClearIdleWarning && next.lastEventSeq > prevLastEventSeq) {
        clearSessionIdleWarning(nodeId, frame.streamId);
      }
      return;
    }

    let advancedSubSeq = false;
    setState(
      "timelinesByKey",
      key,
      produce((draft) => {
        const beforeSeq = draft.lastEventSeq;
        const next = applyStreamDelta(draft, frame);
        draft.generation = next.generation;
        draft.lastEventSeq = next.lastEventSeq;
        advancedSubSeq = next.lastEventSeq > beforeSeq;
        const subState = next.subagentTimelines[subId];
        if (subState) {
          draft.subagentTimelines[subId] = subState;
        }
      }),
    );
    if (shouldClearIdleWarning && advancedSubSeq) {
      clearSessionIdleWarning(nodeId, frame.streamId);
    }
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
    prompts.clear(makeSessionKey(nodeId, sessionId));
    const entry = state.nodesById[nodeId];
    if (entry) {
      const nextSessions = entry.sessions.filter((s) => s.sessionId !== sessionId);
      setState("nodesById", nodeId, "sessions", nextSessions);
      if (entry.selectedSessionId === sessionId) {
        const nextSel =
          filterVisibleSessions(nextSessions, state.includeArchived)[0]?.sessionId ?? null;
        setState("nodesById", nodeId, "selectedSessionId", nextSel);
      }
    }
    if (!entry || state.activeNodeId === nodeId || state.nodeId === nodeId) {
      const filtered = state.sessions.filter((s) => s.sessionId !== sessionId);
      setState("sessions", filtered);
      if (state.selectedSessionId === sessionId) {
        const nextSel = filtered[0]?.sessionId ?? null;
        setState({
          selectedSessionId: nextSel,
          pinnedSessionKey: nextSel ? makeSessionKey(nodeId, nextSel) : null,
        });
      }
    }
    const key = makeSessionKey(nodeId, sessionId);
    if (state.pinnedSessionKey === key) {
      const activeSel = state.selectedSessionId;
      setState(
        "pinnedSessionKey",
        activeSel && state.activeNodeId ? makeSessionKey(state.activeNodeId, activeSel) : null,
      );
    }
    const existingDraft = state.composerDraftsByKey[key];
    const stagedAttachments = existingDraft
      ? existingDraft.pendingAttachments.map((a) => ({ ...a }))
      : [];

    setState(
      "timelinesByKey",
      produce((map) => {
        delete map[key];
      }),
    );
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        delete drafts[key];
      }),
    );
    syncPendingAttachmentsMirror();
    releaseAttachmentsForNode(nodeId, stagedAttachments, "session_delete_hard");
  };

  const getComposerDraft = (scopeKey?: string): SessionComposerDraft => {
    const targetKey = scopeKey ?? resolveCurrentDraftScope().key;
    const existing = state.composerDraftsByKey[targetKey];
    return existing ? cloneComposerDraft(existing) : createEmptyComposerDraft();
  };

  const setDraftText = (text: string, scopeKey?: string) => {
    const targetKey = scopeKey ?? resolveCurrentDraftScope().key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey] ?? createEmptyComposerDraft();
        drafts[targetKey] = {
          ...current,
          text,
        };
      }),
    );
  };

  const addMentionChip = (chip: WorkspaceMentionChip, scopeKey?: string) => {
    const targetKey = scopeKey ?? resolveCurrentDraftScope().key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey] ?? createEmptyComposerDraft();
        const withoutDup = current.mentions.filter((m) => m.path !== chip.path);
        drafts[targetKey] = {
          ...current,
          mentions: [...withoutDup, { ...chip }],
        };
      }),
    );
  };

  const removeMentionChip = (path: string, scopeKey?: string) => {
    const targetKey = scopeKey ?? resolveCurrentDraftScope().key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey];
        if (!current) {
          return;
        }
        drafts[targetKey] = {
          ...current,
          mentions: current.mentions.filter((m) => m.path !== path),
        };
      }),
    );
  };

  const clearMentionChips = (scopeKey?: string) => {
    const targetKey = scopeKey ?? resolveCurrentDraftScope().key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey];
        if (!current) {
          return;
        }
        drafts[targetKey] = {
          ...current,
          mentions: [],
        };
      }),
    );
  };

  const addPendingAttachment = (chip: PendingAttachmentChip, scopeKey?: string) => {
    const currentScope = resolveCurrentDraftScope();
    const targetKey = scopeKey ?? currentScope.key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey] ?? createEmptyComposerDraft();
        drafts[targetKey] = {
          ...current,
          pendingAttachments: [...current.pendingAttachments, { ...chip }],
        };
      }),
    );
    if (targetKey === currentScope.key) {
      syncPendingAttachmentsMirror();
    }
  };

  const removePendingAttachment = (blobId: string, scopeKey?: string) => {
    const currentScope = resolveCurrentDraftScope();
    const targetKey = scopeKey ?? currentScope.key;
    const ownerNodeId = extractNodeIdFromScopeKey(targetKey, currentScope.nodeId);
    const existing = state.composerDraftsByKey[targetKey];
    const removedChips = existing
      ? existing.pendingAttachments.filter((item) => item.blobId === blobId).map((a) => ({ ...a }))
      : [];

    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey];
        if (!current) {
          return;
        }
        drafts[targetKey] = {
          ...current,
          pendingAttachments: current.pendingAttachments.filter(
            (item) => item.blobId !== blobId,
          ),
        };
      }),
    );
    if (targetKey === currentScope.key) {
      syncPendingAttachmentsMirror();
    }
    releaseAttachmentsForNode(ownerNodeId, removedChips, "remove_attachment");
  };

  const clearPendingAttachments = (scopeKey?: string) => {
    const currentScope = resolveCurrentDraftScope();
    const targetKey = scopeKey ?? currentScope.key;
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        const current = drafts[targetKey];
        if (!current) {
          return;
        }
        drafts[targetKey] = {
          ...current,
          pendingAttachments: [],
        };
      }),
    );
    if (targetKey === currentScope.key) {
      syncPendingAttachmentsMirror();
    }
  };

  const consumeComposerDraft = (scopeKey?: string): SessionComposerDraft => {
    const currentScope = resolveCurrentDraftScope();
    const targetKey = scopeKey ?? currentScope.key;
    const existing = state.composerDraftsByKey[targetKey];
    const snapshot = existing ? cloneComposerDraft(existing) : createEmptyComposerDraft();
    setState(
      "composerDraftsByKey",
      produce((drafts) => {
        delete drafts[targetKey];
      }),
    );
    if (targetKey === currentScope.key) {
      syncPendingAttachmentsMirror();
    }
    return snapshot;
  };

  const getActiveThreadLifecycleStatus = (): ThreadLifecycleStatus => {
    if (state.externalPreviewThread) {
      return state.externalPreviewThread.items.length > 0 ? "done" : "idle";
    }
    const nid = state.activeNodeId || state.nodeId;
    const sid = state.selectedSessionId;
    if (!sid) {
      return "idle";
    }
    const nodeSessions = nid ? (state.nodesById[nid]?.sessions ?? state.sessions) : state.sessions;
    const summary = nodeSessions.find((s) => s.sessionId === sid);
    const timeline = nid ? state.timelinesByKey[makeSessionKey(nid, sid)] : undefined;
    return computeThreadLifecycleStatus(summary, timeline);
  };

  const getSessionPendingGates = (
    nodeId: string,
    sessionId: string,
  ): SessionTreePendingGates => {
    const timeline = state.timelinesByKey[makeSessionKey(nodeId, sessionId)];
    if (!timeline) {
      return EMPTY_TREE_GATES;
    }
    return collectSessionTreePendingGates(timeline);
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
      localHostProductVersion: null,
      localHostProtocolVersion: null,
    });
  };

  return {
    state,
    setStartupMeta,
    upsertRemoteNodeSnapshot,
    disconnectRemoteNode,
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
    applySidebarFilter,
    setSidebarViewMode(mode: WorkbenchSidebarViewMode) {
      if (mode === "archived") {
        const preservedActiveFilter =
          state.sidebarStatusFilter !== "archived"
            ? state.sidebarStatusFilter
            : state.lastActiveStatusFilter;
        setState({
          sidebarViewMode: "archived",
          lastActiveStatusFilter: preservedActiveFilter,
        });
        applySidebarFilter("archived", state.sidebarNodeScope);
        return;
      }
      setState({
        sidebarViewMode: mode,
        preferredActiveViewMode: mode,
      });
      if (state.sidebarStatusFilter === "archived") {
        applySidebarFilter(state.lastActiveStatusFilter, state.sidebarNodeScope);
      }
    },
    setLoadingHistory,
    setStatusBanner,
    commitInitialHistory,
    commitRecovery,
    mergeHistoryPage,
    mergeSubagentsList,
    mergeStreamDelta,
    resetGeneration,
    removeSessionLocally,
    getComposerDraft,
    setDraftText,
    addMentionChip,
    removeMentionChip,
    clearMentionChips,
    addPendingAttachment,
    removePendingAttachment,
    clearPendingAttachments,
    prompts,
    consumeComposerDraft,
    getActiveThreadLifecycleStatus,
    getSessionPendingGates,
    openExternalPreviewThread,
    clearExternalPreviewThread,
    adoptExternalPreviewThread,
    resetForReconnect,
  };
}
