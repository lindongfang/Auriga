/**
 * 纯逻辑时间线归并投影引擎与 `(nodeId, sessionId)` 多节点状态容器（`ES2023` 纯标准库）。
 *
 * 严格遵循：
 * 1. `applyHistoryPage` 对所有命中项一律执行整体快照替换（绝不因 `mergeMode === "append"` 误拼接），
 *    并按 `eventSeq` 单调保护防止旧页覆盖更新的实时增量；
 * 2. 子会话分页的 `persistedWatermarkSeq` 绝不推进主会话 `CursorStream` 的 `lastEventSeq`；
 * 3. `applyStreamDelta` 按 `subagentSessionId` 隔离主/子作用域，并按 `anchorSeq` 稳定插入与原位更新；
 * 4. 所有块聚合、Diff 结构化解析与 `auriga-blob` 识别均产出纯数据模型，零 HTML 拼接。
 */

import type {
  ApprovalCardPayload,
  CursorStreamFrame,
  DiagnosticNoticePayload,
  ElicitationCardPayload,
  FileDiffPayload,
  PlanChecklistPayload,
  SessionHistoryPageResult,
  SessionSubagentsListResult,
  SubagentDelegationPayload,
  SubagentIndexEntry,
  TimelineDelta,
  TimelineGenerationToken,
  TimelineHistoryItem,
  TimelineItemKind,
  TurnUsagePayload,
  UserPromptStatus,
} from "./generated/contract.js";

/** 投影后的单条结构化时间线条目（纯数据模型）。 */
export interface ProjectedTimelineItem {
  readonly display?: TimelineHistoryItem["display"];
  readonly details?: TimelineHistoryItem["details"];
  readonly itemKey: string;
  readonly anchorSeq: number;
  readonly lastItemEventSeq: number;
  readonly turnIndex: number;
  readonly kind: TimelineItemKind;
  readonly isComplete: boolean;
  readonly text: string;
  readonly subagentSessionId: string | null;
  readonly delegation: SubagentDelegationPayload | null;
  readonly approvalCard: ApprovalCardPayload | null;
  readonly promptStatus: UserPromptStatus | null;
  readonly fileDiff: FileDiffPayload | null;
  readonly turnUsage: TurnUsagePayload | null;
  readonly compactedAtMs: number | null;
  readonly createdAtMs: number | null;
  readonly payloadRawBytes: number | null;
  readonly planChecklist: PlanChecklistPayload | null;
  readonly elicitationCard: ElicitationCardPayload | null;
  readonly diagnosticNotice: DiagnosticNoticePayload | null;
}

/** 单个子 Agent 会话的作用域状态。 */
export interface SubagentTimelineState {
  readonly subagentSessionId: string;
  readonly items: readonly ProjectedTimelineItem[];
  readonly nextContinuation?: string | null;
  readonly nextCursorTurn: number | null;
  readonly hasLoadedHistory: boolean;
  readonly hasWriteGap: boolean;
}

/** 单个根会话的时间线完整投影状态（严格隔离在 `(nodeId, sessionId)` 下）。 */
export interface SessionTimelineState {
  readonly nodeId: string;
  readonly sessionId: string;
  readonly generation: TimelineGenerationToken | null;
  readonly lastEventSeq: number;
  readonly hasWriteGap: boolean;
  readonly mainItems: readonly ProjectedTimelineItem[];
  readonly mainNextContinuation?: string | null;
  readonly mainNextCursorTurn: number | null;
  readonly subagentIndex: readonly SubagentIndexEntry[];
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
}

/** 多节点复合键：`${nodeId}::${sessionId}`。 */
export function makeSessionKey(nodeId: string, sessionId: string): string {
  return `${nodeId}::${sessionId}`;
}

/** 创建空会话投影状态。 */
export function createEmptySessionTimeline(
  nodeId: string,
  sessionId: string,
  generation: TimelineGenerationToken | null = null,
): SessionTimelineState {
  return {
    nodeId,
    sessionId,
    generation,
    lastEventSeq: 0,
    hasWriteGap: false,
    mainItems: [],
    mainNextCursorTurn: null,
    mainNextContinuation: null,
    subagentIndex: [],
    subagentTimelines: {},
  };
}

/** 收到 `StreamReset` 或代际切换时清空过期投影与游标。 */
export function resetSessionGeneration(
  state: SessionTimelineState,
  newGeneration: TimelineGenerationToken,
): SessionTimelineState {
  return {
    nodeId: state.nodeId,
    sessionId: state.sessionId,
    generation: newGeneration,
    lastEventSeq: 0,
    hasWriteGap: false,
    mainItems: [],
    mainNextCursorTurn: null,
    mainNextContinuation: null,
    subagentIndex: [],
    subagentTimelines: {},
  };
}

export function compareProjectedItems(a: ProjectedTimelineItem, b: ProjectedTimelineItem): number {
  if (a.anchorSeq !== b.anchorSeq) {
    return a.anchorSeq - b.anchorSeq;
  }
  if (a.turnIndex !== b.turnIndex) {
    return a.turnIndex - b.turnIndex;
  }
  return a.itemKey < b.itemKey ? -1 : a.itemKey > b.itemKey ? 1 : 0;
}

function historyItemToProjected(item: TimelineHistoryItem): ProjectedTimelineItem {
  return {
    display: item.display,
    details: item.details,
    itemKey: item.itemKey,
    anchorSeq: item.stamp.anchorSeq,
    lastItemEventSeq: item.stamp.eventSeq,
    turnIndex: item.turnIndex,
    kind: item.kind,
    isComplete: item.isComplete,
    text: item.text,
    subagentSessionId: item.subagentSessionId ?? null,
    delegation: item.delegation ?? null,
    approvalCard: item.approvalCard ?? null,
    promptStatus: item.promptStatus ?? null,
    fileDiff: item.fileDiff ?? null,
    turnUsage: item.turnUsage ?? null,
    compactedAtMs: item.compactedAtMs ?? null,
    createdAtMs: item.createdAtMs ?? null,
    payloadRawBytes: item.payloadRawBytes ?? null,
    planChecklist: item.planChecklist ?? null,
    elicitationCard: item.elicitationCard ?? null,
    diagnosticNotice: item.diagnosticNotice ?? null,
  };
}

/** 将一批条目以“条目级单调快照替换（绝不误拼接）”规则合并入目标列表。 */
function mergeSnapshotItems(
  existingItems: readonly ProjectedTimelineItem[],
  incomingItems: readonly TimelineHistoryItem[],
): ProjectedTimelineItem[] {
  const identity = (item: ProjectedTimelineItem) => `${item.anchorSeq}:${item.itemKey}`;
  const byKey = new Map<string, ProjectedTimelineItem>();
  for (const item of existingItems) {
    byKey.set(identity(item), item);
  }
  for (const raw of incomingItems) {
    const candidate = historyItemToProjected(raw);
    const current = byKey.get(identity(candidate));
    if (!current || candidate.lastItemEventSeq >= current.lastItemEventSeq) {
      // 同一稳定锚点只使用最新快照；业务键可跨执行复用。
      byKey.set(
        identity(candidate),
        current
          ? {
              ...candidate,
              createdAtMs: current.createdAtMs ?? candidate.createdAtMs,
            }
          : candidate,
      );
    }
  }
  return [...byKey.values()].sort(compareProjectedItems);
}

/**
 * 将 `session_history_page` 响应归并至会话投影状态。
 *
 * - 主会话分页：单页首尾完整且边界明确时用 `boundarySeq` 推进 `lastEventSeq`（当未显式抑制时），并记录 `mainNextCursorTurn`；
 * - 子会话分页：仅更新 `subagentTimelines[subId]`，**严禁推进主会话 `lastEventSeq`**。
 */
export function applyHistoryPage(
  state: SessionTimelineState,
  page: SessionHistoryPageResult,
  options?: { readonly historicalOnly?: boolean; readonly updateCursorTurn?: boolean | undefined },
): SessionTimelineState {
  if (page.sessionId !== state.sessionId) {
    return state;
  }

  let base = state;
  const pageGen = page.generation ?? null;
  if (pageGen !== null && base.generation !== null && pageGen !== base.generation) {
    base = resetSessionGeneration(base, pageGen);
  } else if (pageGen !== null && base.generation === null) {
    base = { ...base, generation: pageGen };
  }

  const subId = page.subagentSessionId ?? null;
  const updateCursorTurn = options?.updateCursorTurn ?? true;

  if (subId !== null) {
    const existingSub: SubagentTimelineState = (Object.hasOwn(base.subagentTimelines, subId) ? base.subagentTimelines[subId] : undefined) ?? {
      subagentSessionId: subId,
      items: [],
      nextCursorTurn: null,
      hasLoadedHistory: false,
      hasWriteGap: false,
    };
    const mergedSubItems = mergeSnapshotItems(existingSub.items, page.items);
    const nextSubState: SubagentTimelineState = {
      subagentSessionId: subId,
      items: mergedSubItems,
      nextContinuation: updateCursorTurn ? page.nextContinuation ?? null : existingSub.nextContinuation ?? null,
      nextCursorTurn: updateCursorTurn
        ? (page.nextCursorTurn ?? null)
        : existingSub.nextCursorTurn,
      hasLoadedHistory: updateCursorTurn || existingSub.hasLoadedHistory,
      hasWriteGap: existingSub.hasWriteGap || page.hasWriteGap,
    };
    return {
      ...base,
      subagentTimelines: {
        ...base.subagentTimelines,
        [subId]: nextSubState,
      },
    };
  }

  const mergedMain = mergeSnapshotItems(base.mainItems, page.items);
  return {
    ...base,
    lastEventSeq: !updateCursorTurn || page.recoveryId || page.hasWriteGap || page.firstTurnComplete !== true || page.lastTurnComplete !== true || page.boundarySeq == null || !Number.isSafeInteger(page.boundarySeq) || options?.historicalOnly
      ? base.lastEventSeq : Math.max(base.lastEventSeq, page.boundarySeq),
    hasWriteGap: base.hasWriteGap || page.hasWriteGap,
    mainItems: mergedMain,
    mainNextContinuation: updateCursorTurn ? page.nextContinuation ?? null : base.mainNextContinuation ?? null,
    mainNextCursorTurn: updateCursorTurn
      ? (page.nextCursorTurn ?? null)
      : base.mainNextCursorTurn,
  };
}

/** 主会话首屏按时间倒序补齐被截断的轮，验证全部接缝后一次提交边界。 */
export function applyInitialHistory(
  state: SessionTimelineState,
  pages: readonly SessionHistoryPageResult[],
): SessionTimelineState | null {
  const first = pages[0];
  const boundary = first?.boundarySeq;
  if (!first || boundary == null || !Number.isSafeInteger(boundary) || boundary < 0 ||
      first.lastTurnComplete !== true || pages.at(-1)?.firstTurnComplete !== true) return null;
  const seen = new Set<string>();
  for (const [i, page] of pages.entries()) {
    if (page.sessionId !== state.sessionId || page.generation !== first.generation ||
        page.boundarySeq !== boundary || page.subagentSessionId != null || page.recoveryId != null ||
        page.hasWriteGap || page.firstTurnComplete == null || page.lastTurnComplete == null) return null;
    const newer = pages[i - 1];
    if (newer) {
      const position = newer.nextContinuation;
      const left = page.items.at(-1);
      const right = newer.items[0];
      if (!position || seen.has(position) || newer.firstTurnComplete || page.lastTurnComplete ||
          !left || !right || left.turnIndex !== right.turnIndex ||
          page.lastTurn !== left.turnIndex || newer.firstTurn !== right.turnIndex ||
          left.stamp.anchorSeq >= right.stamp.anchorSeq) return null;
      seen.add(position);
    }
  }
  // 接缝全部通过才合并，避免一个大轮被拆成多页后逐页复制和排序前缀。
  const next = applyHistoryPage(state, { ...pages.at(-1)!, items: pages.flatMap(page => page.items) },
    { historicalOnly: true });
  // 主首屏的边界包含离线期间的子事件。旧子页不能证明已覆盖该边界；
  // 保留投影，废弃旧页游标，由展开视图按需补读，不在此遍历发请求。
  const subagentTimelines = { ...next.subagentTimelines };
  for (const [id, sub] of Object.entries(subagentTimelines)) {
    subagentTimelines[id] = {
      ...sub, hasLoadedHistory: false, nextCursorTurn: null, nextContinuation: null,
    };
  }
  return { ...next, subagentTimelines, lastEventSeq: Math.max(next.lastEventSeq, boundary) };
}

/** 应用 `session_subagents_list` 返回的子 Agent 侧表索引。 */
export function applySubagentsList(
  state: SessionTimelineState,
  result: SessionSubagentsListResult,
): SessionTimelineState {
  if (result.sessionId !== state.sessionId) {
    return state;
  }
  let base = state;
  const resGen = result.generation ?? null;
  if (resGen !== null && base.generation !== null && resGen !== base.generation) {
    base = resetSessionGeneration(base, resGen);
  } else if (resGen !== null && base.generation === null) {
    base = { ...base, generation: resGen };
  }

  const byId = new Map<string, SubagentIndexEntry>();
  for (const entry of base.subagentIndex) {
    byId.set(entry.delegationId, entry);
  }
  for (const entry of result.subagents) {
    byId.set(entry.delegationId, entry);
  }
  const merged = [...byId.values()].sort((a, b) => {
    if (a.parentAnchorSeq !== b.parentAnchorSeq) {
      return a.parentAnchorSeq - b.parentAnchorSeq;
    }
    return a.delegationId < b.delegationId ? -1 : a.delegationId > b.delegationId ? 1 : 0;
  });

  return {
    ...base,
    subagentIndex: merged,
  };
}

/** 历史预览缺少中间正文。保留预览并换用新事件修订，完整替换才移除对应正文引用。 */
export function projectLiveText(current: ProjectedTimelineItem, frame: CursorStreamFrame<TimelineDelta>) {
  const { delta, mergeMode, stamp } = frame;
  const replaced = mergeMode === "replace" && delta.textDelta != null;
  const details = current.details?.flatMap(ref => {
    const body = ref.field === "message" || ref.field === "reasoning";
    if (body && replaced) return [];
    return [{ ...ref, revision: [stamp.anchorSeq, stamp.eventSeq, current.compactedAtMs ?? 0].join("-"),
      rawBytes: body && delta.textDelta ? null : ref.rawBytes ?? null }];
  }) ?? null;
  const preview = details?.some(ref => ref.field === "message" || ref.field === "reasoning");
  const text = replaced ? delta.textDelta ?? "" : preview || mergeMode === "replace"
    ? current.text : current.text + (delta.textDelta ?? "");
  return { text, details };
}

/** 已按作用域、锚点与条目键定位。全量投影和增量索引共用相同的字段合并规则。 */
export function mergeProjectedItem(
  current: ProjectedTimelineItem | undefined,
  frame: CursorStreamFrame<TimelineDelta>,
): ProjectedTimelineItem {
  const { delta, stamp, mergeMode } = frame;
  if (!current) {
    return {
      display: delta.display,
      itemKey: delta.itemKey,
      anchorSeq: stamp.anchorSeq,
      lastItemEventSeq: stamp.eventSeq,
      turnIndex: delta.turnIndex,
      kind: delta.kind,
      isComplete: delta.isComplete,
      text: delta.textDelta ?? "",
      subagentSessionId: delta.subagentSessionId ?? null,
      delegation: delta.delegation ?? null,
      approvalCard: delta.approvalCard ?? null,
      promptStatus: delta.promptStatus ?? null,
      fileDiff: delta.fileDiff ?? null,
      turnUsage: delta.turnUsage ?? null,
      compactedAtMs: null,
      createdAtMs: delta.createdAtMs ?? null,
      payloadRawBytes: null,
      planChecklist: delta.planChecklist ?? null,
      elicitationCard: delta.elicitationCard ?? null,
      diagnosticNotice: delta.diagnosticNotice ?? null,
    };
  }
  if (stamp.eventSeq <= current.lastItemEventSeq) return current;
  return {
    display: delta.display ?? current.display,
    itemKey: current.itemKey,
    anchorSeq: current.anchorSeq,
    lastItemEventSeq: stamp.eventSeq,
    turnIndex: delta.turnIndex,
    kind: delta.kind,
    isComplete: delta.isComplete,
    ...projectLiveText(current, frame),
    subagentSessionId: delta.subagentSessionId ?? current.subagentSessionId,
    delegation: delta.delegation != null ? delta.delegation : current.delegation,
    approvalCard:
      delta.approvalCard != null ? delta.approvalCard : current.approvalCard,
    promptStatus:
      mergeMode === "replace"
        ? (delta.promptStatus ?? null)
        : (delta.promptStatus ?? current.promptStatus),
    fileDiff: delta.fileDiff != null ? delta.fileDiff : current.fileDiff,
    turnUsage: delta.turnUsage != null ? delta.turnUsage : current.turnUsage,
    compactedAtMs: current.compactedAtMs,
    createdAtMs: current.createdAtMs ?? delta.createdAtMs ?? null,
    payloadRawBytes: current.payloadRawBytes,
    planChecklist:
      delta.planChecklist != null ? delta.planChecklist : current.planChecklist,
    elicitationCard:
      delta.elicitationCard != null ? delta.elicitationCard : current.elicitationCard,
    diagnosticNotice:
      delta.diagnosticNotice != null ? delta.diagnosticNotice : current.diagnosticNotice,
  };
}

function mergeDeltaIntoList(
  items: readonly ProjectedTimelineItem[],
  frame: CursorStreamFrame<TimelineDelta>,
): ProjectedTimelineItem[] {
  const { delta, stamp } = frame;
  const idx = items.findIndex((it) => it.itemKey === delta.itemKey && it.anchorSeq === stamp.anchorSeq);
  const updated = mergeProjectedItem(items[idx], frame);
  if (idx === -1) {
    return [...items, updated].sort(compareProjectedItems);
  }
  const next = [...items];
  next[idx] = updated;
  return next;
}

/**
 * 将单条 `CursorStreamFrame<TimelineDelta>` 归并至投影状态。
 *
 * - 校验 `generation` 一致（忽略旧代际残余帧）；
 * - 按 `subagentSessionId` 分流到主列表或子会话时间线；
 * - 按 `anchorSeq` 稳定排序且按条目 `eventSeq` 严格单调去重。
 */
export function applyStreamDelta(
  state: SessionTimelineState,
  frame: CursorStreamFrame<TimelineDelta>,
): SessionTimelineState {
  if (frame.streamId !== state.sessionId) {
    return state;
  }

  let base = state;
  if (base.generation === null) {
    base = { ...base, generation: frame.stamp.generation };
  } else if (base.generation !== frame.stamp.generation) {
    return state;
  }

  const nextLastEventSeq = Math.max(base.lastEventSeq, frame.stamp.eventSeq);
  const subId = frame.delta.subagentSessionId ?? null;

  if (subId !== null) {
    const existingSub: SubagentTimelineState = (Object.hasOwn(base.subagentTimelines, subId) ? base.subagentTimelines[subId] : undefined) ?? {
      subagentSessionId: subId,
      items: [],
      nextCursorTurn: null,
      hasLoadedHistory: false,
      hasWriteGap: false,
    };
    const nextSubItems = mergeDeltaIntoList(existingSub.items, frame);
    return {
      ...base,
      lastEventSeq: nextLastEventSeq,
      subagentTimelines: {
        ...base.subagentTimelines,
        [subId]: {
          ...existingSub,
          items: nextSubItems,
        },
      },
    };
  }

  return {
    ...base,
    lastEventSeq: nextLastEventSeq,
    mainItems: mergeDeltaIntoList(base.mainItems, frame),
  };
}

/** 按 `(nodeId, sessionId)` 复合键隔离的多节点会话时间线状态仓库。 */
export class MultiNodeSessionStore {
  private readonly sessions = new Map<string, SessionTimelineState>();

  get(nodeId: string, sessionId: string): SessionTimelineState | null {
    return this.sessions.get(makeSessionKey(nodeId, sessionId)) ?? null;
  }

  getOrCreate(
    nodeId: string,
    sessionId: string,
    generation: TimelineGenerationToken | null = null,
  ): SessionTimelineState {
    const key = makeSessionKey(nodeId, sessionId);
    const existing = this.sessions.get(key);
    if (existing) {
      return existing;
    }
    const created = createEmptySessionTimeline(nodeId, sessionId, generation);
    this.sessions.set(key, created);
    return created;
  }

  set(state: SessionTimelineState): void {
    this.sessions.set(makeSessionKey(state.nodeId, state.sessionId), state);
  }

  applyHistoryPage(
    nodeId: string,
    page: SessionHistoryPageResult,
    options?: { readonly updateCursorTurn?: boolean | undefined },
  ): SessionTimelineState {
    const current = this.getOrCreate(nodeId, page.sessionId, page.generation ?? null);
    const next = applyHistoryPage(current, page, options);
    this.set(next);
    return next;
  }

  applySubagentsList(
    nodeId: string,
    result: SessionSubagentsListResult,
  ): SessionTimelineState {
    const current = this.getOrCreate(nodeId, result.sessionId, result.generation ?? null);
    const next = applySubagentsList(current, result);
    this.set(next);
    return next;
  }

  applyStreamDelta(
    nodeId: string,
    frame: CursorStreamFrame<TimelineDelta>,
  ): SessionTimelineState {
    const current = this.getOrCreate(nodeId, frame.streamId, frame.stamp.generation);
    const next = applyStreamDelta(current, frame);
    this.set(next);
    return next;
  }

  resetGeneration(
    nodeId: string,
    sessionId: string,
    newGeneration: TimelineGenerationToken,
  ): SessionTimelineState {
    const current = this.getOrCreate(nodeId, sessionId, newGeneration);
    const next = resetSessionGeneration(current, newGeneration);
    this.set(next);
    return next;
  }

  deleteSession(nodeId: string, sessionId: string): boolean {
    return this.sessions.delete(makeSessionKey(nodeId, sessionId));
  }

  listByNode(nodeId: string): readonly SessionTimelineState[] {
    const out: SessionTimelineState[] = [];
    for (const state of this.sessions.values()) {
      if (state.nodeId === nodeId) {
        out.push(state);
      }
    }
    return out;
  }
}

// ---------------------------------------------------------------------------
// 只读探索工具折叠、Diff 结构化解析、大输出截断与合法 Blob 引用提取
// ---------------------------------------------------------------------------

const READ_ONLY_TOOL_PREFIXES = [
  "read_file",
  "view_file",
  "grep_search",
  "grep",
  "list_dir",
  "list_files",
  "find_by_name",
  "find_files",
  "glob",
  "search",
  "inspect",
  "cat",
  "ls",
] as const;

const NON_READ_ONLY_TOOL_MARKERS = [
  "write",
  "edit",
  "patch",
  "delete",
  "remove",
  "bash",
  "shell",
  "exec",
  "run_command",
  "terminal",
  "create",
  "apply",
  "approval",
] as const;

/** 提取工具卡首行规范工具名（支持 `[read_file] ...` 或 `read_file: ...` 或首词）。 */
export function extractToolName(text: string): string {
  const firstLine = text.split("\n", 1)[0]?.trim() ?? "";
  if (firstLine.startsWith("[")) {
    const endIdx = firstLine.indexOf("]");
    if (endIdx > 1) {
      return firstLine.slice(1, endIdx).trim();
    }
  }
  const colonIdx = firstLine.indexOf(":");
  if (colonIdx > 0 && colonIdx < 48) {
    return firstLine.slice(0, colonIdx).trim();
  }
  const spaceIdx = firstLine.indexOf(" ");
  return (spaceIdx > 0 ? firstLine.slice(0, spaceIdx) : firstLine).trim() || "tool_call";
}

/** 判定单个时间线条目是否属于可自动折叠的只读探索工具调用。 */
export function isReadOnlyToolItem(item: ProjectedTimelineItem): boolean {
  if (item.kind !== "tool_call" || item.approvalCard !== null) {
    return false;
  }
  const lowerName = extractToolName(item.text).toLowerCase();
  if (!lowerName) {
    return false;
  }
  for (const forbidden of NON_READ_ONLY_TOOL_MARKERS) {
    if (lowerName.includes(forbidden)) {
      return false;
    }
  }
  for (const prefix of READ_ONLY_TOOL_PREFIXES) {
    if (
      lowerName === prefix ||
      lowerName.startsWith(`${prefix}_`) ||
      lowerName.startsWith(`${prefix} `)
    ) {
      return true;
    }
  }
  return false;
}

/** 块级渲染模型：单个条目或连续 `>= 2` 条只读工具聚合组。 */
export type TimelineRenderBlock =
  | {
      readonly kind: "item";
      readonly key: string;
      readonly item: ProjectedTimelineItem;
    }
  | {
      readonly kind: "readonly_tool_group";
      readonly key: string;
      readonly items: readonly ProjectedTimelineItem[];
    };

/** 将有序投影条目分组为块级渲染序列：仅连续 `>= 2` 条只读工具折叠为组。 */
export function buildRenderBlocks(
  items: readonly ProjectedTimelineItem[],
): readonly TimelineRenderBlock[] {
  const blocks: TimelineRenderBlock[] = [];
  let buffer: ProjectedTimelineItem[] = [];

  const flushBuffer = () => {
    if (buffer.length === 0) {
      return;
    }
    if (buffer.length >= 2) {
      const first = buffer[0];
      blocks.push({
        kind: "readonly_tool_group",
        key: `ro-group:${first?.itemKey ?? blocks.length}`,
        items: buffer,
      });
    } else if (buffer[0]) {
      blocks.push({
        kind: "item",
        key: buffer[0].itemKey,
        item: buffer[0],
      });
    }
    buffer = [];
  };

  for (const item of items) {
    if (isReadOnlyToolItem(item)) {
      buffer.push(item);
    } else {
      flushBuffer();
      blocks.push({
        kind: "item",
        key: item.itemKey,
        item,
      });
    }
  }
  flushBuffer();
  return blocks;
}

/** 结构化 Diff 行。 */
export interface StructuredDiffLine {
  readonly type: "hunk" | "add" | "del" | "context" | "meta";
  readonly oldLineNumber: number | null;
  readonly newLineNumber: number | null;
  readonly content: string;
}

/** 结构化 Diff 区块（按单个文件或独立 diff 段落分组）。 */
export interface StructuredDiffBlock {
  readonly header: string;
  readonly lines: readonly StructuredDiffLine[];
}

const HUNK_HEADER_RE = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@(.*)$/;

function parseDiffSegment(rawLines: readonly string[]): StructuredDiffBlock | null {
  const parsed: StructuredDiffLine[] = [];
  let header = "Diff";
  let oldLine = 0;
  let newLine = 0;
  let hasChanges = false;

  for (const raw of rawLines) {
    if (raw.startsWith("diff --git ") || raw.startsWith("--- ") || raw.startsWith("+++ ")) {
      if (raw.startsWith("+++ ")) {
        const candidate = raw.slice(4).replace(/^b\//, "").trim();
        if (candidate && candidate !== "/dev/null") {
          header = candidate;
        }
      }
      parsed.push({
        type: "meta",
        oldLineNumber: null,
        newLineNumber: null,
        content: raw,
      });
      continue;
    }

    const hunkMatch = HUNK_HEADER_RE.exec(raw);
    if (hunkMatch) {
      oldLine = Number.parseInt(hunkMatch[1] ?? "1", 10);
      newLine = Number.parseInt(hunkMatch[2] ?? "1", 10);
      hasChanges = true;
      parsed.push({
        type: "hunk",
        oldLineNumber: null,
        newLineNumber: null,
        content: raw,
      });
      continue;
    }

    if (raw.startsWith("+") && !raw.startsWith("+++")) {
      hasChanges = true;
      parsed.push({
        type: "add",
        oldLineNumber: null,
        newLineNumber: newLine,
        content: raw.slice(1),
      });
      newLine += 1;
      continue;
    }

    if (raw.startsWith("-") && !raw.startsWith("---")) {
      hasChanges = true;
      parsed.push({
        type: "del",
        oldLineNumber: oldLine,
        newLineNumber: null,
        content: raw.slice(1),
      });
      oldLine += 1;
      continue;
    }

    if (raw.startsWith(" ")) {
      parsed.push({
        type: "context",
        oldLineNumber: oldLine,
        newLineNumber: newLine,
        content: raw.slice(1),
      });
      oldLine += 1;
      newLine += 1;
    }
  }

  if (!hasChanges || parsed.length === 0) {
    return null;
  }
  return { header, lines: parsed };
}

/**
 * 从文本中提取结构化 Diff 区块（支持 ```diff fenced 块与顶层 unified diff）。
 * 纯结构化解析，绝不构造 HTML 字符串。
 */
export function parseStructuredDiff(text: string): readonly StructuredDiffBlock[] {
  const blocks: StructuredDiffBlock[] = [];
  const lines = text.split("\n");
  let i = 0;

  while (i < lines.length) {
    const line = lines[i] ?? "";
    if (line.trimStart().startsWith("```diff")) {
      const inner: string[] = [];
      i += 1;
      while (i < lines.length && !(lines[i] ?? "").trimStart().startsWith("```")) {
        inner.push(lines[i] ?? "");
        i += 1;
      }
      const parsed = parseDiffSegment(inner);
      if (parsed) {
        blocks.push(parsed);
      }
      i += 1;
      continue;
    }

    if (line.startsWith("--- ") && i + 1 < lines.length && (lines[i + 1] ?? "").startsWith("+++ ")) {
      const inner: string[] = [line];
      i += 1;
      while (i < lines.length) {
        const cur = lines[i] ?? "";
        if (
          cur.startsWith("+++ ") ||
          cur.startsWith("@@ ") ||
          cur.startsWith("+") ||
          cur.startsWith("-") ||
          cur.startsWith(" ")
        ) {
          inner.push(cur);
          i += 1;
          continue;
        }
        break;
      }
      const parsed = parseDiffSegment(inner);
      if (parsed) {
        blocks.push(parsed);
      }
      continue;
    }

    i += 1;
  }

  return blocks;
}

// 连字符属于标识。只在正文边界结束，不能把多余路径或非法后缀截成另一份资源。
const VALID_BLOB_URI_RE =
  /(?:^|[^\w+./\\-])(?:auriga-blob:\/\/localhost|http:\/\/auriga-blob\.localhost)\/([a-z0-9-]{16,64})(?=$|[\s)\]}>"'`，。；：！？、）】》”’]|[.,:;!](?:\s|$))/g;

/** 从文本中提取合法 `auriga-blob` 资源标识列表（去重并保持出现顺序）。 */
export function extractBlobReferences(text: string): readonly string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const match of text.matchAll(VALID_BLOB_URI_RE)) {
    const id = match[1];
    if (id && !seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  }
  return out;
}

/** 大体积输出摘要模型。 */
export interface LargeOutputSummary {
  readonly isTruncated: boolean;
  readonly previewText: string;
  readonly fullText: string;
  readonly totalLines: number;
  readonly totalChars: number;
}

export const DEFAULT_PREVIEW_MAX_LINES = 24;
export const DEFAULT_PREVIEW_MAX_CHARS = 2000;

/** 对长工具输出按行数与字符上限生成受控摘要预览。 */
export function summarizeLargeOutput(
  text: string,
  maxLines = DEFAULT_PREVIEW_MAX_LINES,
  maxChars = DEFAULT_PREVIEW_MAX_CHARS,
): LargeOutputSummary {
  const lines = text.split("\n");
  const totalLines = lines.length;
  const totalChars = text.length;

  if (totalLines <= maxLines && totalChars <= maxChars) {
    return {
      isTruncated: false,
      previewText: text,
      fullText: text,
      totalLines,
      totalChars,
    };
  }

  let preview = lines.slice(0, maxLines).join("\n");
  if (preview.length > maxChars) {
    preview = preview.slice(0, maxChars);
  }
  return {
    isTruncated: true,
    previewText: preview,
    fullText: text,
    totalLines,
    totalChars,
  };
}

// ---------------------------------------------------------------------------
// 主子会话树待决门禁聚合（去重、终态退场、环引用防御与祖先冒泡计数）
// ---------------------------------------------------------------------------

/** 会话树中单条活跃待决权限审批门禁条目。 */
export interface TreePendingApprovalEntry {
  readonly approvalId: string;
  readonly itemKey: string;
  readonly anchorSeq: number;
  readonly lastItemEventSeq: number;
  readonly depth: number;
  readonly subagentSessionId: string | null;
  readonly ancestryPath: readonly string[];
  readonly approvalCard: ApprovalCardPayload;
}

/** 会话树中单条活跃待决结构化提问门禁条目。 */
export interface TreePendingElicitationEntry {
  readonly elicitationId: string;
  readonly itemKey: string;
  readonly anchorSeq: number;
  readonly lastItemEventSeq: number;
  readonly depth: number;
  readonly subagentSessionId: string | null;
  readonly ancestryPath: readonly string[];
  readonly elicitationCard: ElicitationCardPayload;
}

/** 整棵主子会话树的活跃待决门禁汇总及向祖先子会话冒泡的计数映射。 */
export interface SessionTreePendingGates {
  readonly pendingApprovals: readonly TreePendingApprovalEntry[];
  readonly pendingElicitations: readonly TreePendingElicitationEntry[];
  readonly pendingApprovalCountBySubagent: Readonly<Record<string, number>>;
  readonly pendingElicitationCountBySubagent: Readonly<Record<string, number>>;
}

const MAX_SUBAGENT_TREE_DEPTH = 64;

function resolveSubagentAncestryPath(
  subagentSessionId: string | null,
  rootSessionId: string,
  parentBySubagent: ReadonlyMap<string, string>,
): readonly string[] {
  if (!subagentSessionId || subagentSessionId === rootSessionId) {
    return [];
  }
  const reversed: string[] = [];
  const visited = new Set<string>();
  let current: string | undefined = subagentSessionId;
  while (
    current &&
    current !== rootSessionId &&
    !visited.has(current) &&
    reversed.length < MAX_SUBAGENT_TREE_DEPTH
  ) {
    visited.add(current);
    reversed.push(current);
    const parent = parentBySubagent.get(current);
    if (!parent || parent === current || parent === rootSessionId) {
      break;
    }
    current = parent;
  }
  reversed.reverse();
  return reversed;
}

function comparePendingGateEntries<
  T extends { readonly depth: number; readonly anchorSeq: number; readonly itemKey: string },
>(a: T, b: T): number {
  if (a.depth !== b.depth) {
    return a.depth - b.depth;
  }
  if (a.anchorSeq !== b.anchorSeq) {
    return a.anchorSeq - b.anchorSeq;
  }
  return a.itemKey < b.itemKey ? -1 : a.itemKey > b.itemKey ? 1 : 0;
}

/**
 * 扫描主会话与任意深度子/孙会话时间线，按 `lastItemEventSeq` 最新态去重聚合
 * 活跃 `pending` 审批与结构化提问，并将计数沿祖先子会话路径向上冒泡汇总。
 */
export function collectSessionTreePendingGates(
  state: SessionTimelineState,
): SessionTreePendingGates {
  const parentBySubagent = new Map<string, string>();
  const registerEdge = (childId: string, parentId: string) => {
    if (!childId || !parentId) {
      return;
    }
    if (parentId === state.sessionId || parentId === childId) {
      return;
    }
    if (!parentBySubagent.has(childId)) {
      parentBySubagent.set(childId, parentId);
    }
  };

  for (const entry of state.subagentIndex) {
    registerEdge(entry.subagentSessionId, entry.parentSessionId);
  }

  const scanDelegationEdges = (items: readonly ProjectedTimelineItem[]) => {
    for (const item of items) {
      if (item.kind === "subagent_delegation" && item.delegation !== null) {
        registerEdge(item.delegation.subagentSessionId, item.delegation.parentSessionId);
      }
    }
  };
  scanDelegationEdges(state.mainItems);
  for (const subTimeline of Object.values(state.subagentTimelines)) {
    scanDelegationEdges(subTimeline.items);
  }

  const approvalById = new Map<string, TreePendingApprovalEntry>();
  const elicitationById = new Map<string, TreePendingElicitationEntry>();

  const scanScopeItems = (
    items: readonly ProjectedTimelineItem[],
    scopeSubagentId: string | null,
  ) => {
    for (const item of items) {
      if (item.kind === "approval_card" && item.approvalCard !== null) {
        const card = item.approvalCard;
        const rawSubId = card.subagentSessionId ?? item.subagentSessionId ?? scopeSubagentId;
        const effectiveSubId =
          rawSubId && rawSubId !== state.sessionId ? rawSubId : null;
        const ancestryPath = resolveSubagentAncestryPath(
          effectiveSubId,
          state.sessionId,
          parentBySubagent,
        );
        const candidate: TreePendingApprovalEntry = {
          approvalId: card.approvalId,
          itemKey: item.itemKey,
          anchorSeq: item.anchorSeq,
          lastItemEventSeq: item.lastItemEventSeq,
          depth: ancestryPath.length,
          subagentSessionId: effectiveSubId,
          ancestryPath,
          approvalCard: card,
        };
        const existing = approvalById.get(card.approvalId);
        if (
          !existing ||
          candidate.lastItemEventSeq > existing.lastItemEventSeq ||
          (candidate.lastItemEventSeq === existing.lastItemEventSeq &&
            candidate.depth > existing.depth)
        ) {
          approvalById.set(card.approvalId, candidate);
        }
      }

      if (item.kind === "elicitation_card" && item.elicitationCard !== null) {
        const card = item.elicitationCard;
        const rawSubId = card.subagentSessionId ?? item.subagentSessionId ?? scopeSubagentId;
        const effectiveSubId =
          rawSubId && rawSubId !== state.sessionId ? rawSubId : null;
        const ancestryPath = resolveSubagentAncestryPath(
          effectiveSubId,
          state.sessionId,
          parentBySubagent,
        );
        const candidate: TreePendingElicitationEntry = {
          elicitationId: card.elicitationId,
          itemKey: item.itemKey,
          anchorSeq: item.anchorSeq,
          lastItemEventSeq: item.lastItemEventSeq,
          depth: ancestryPath.length,
          subagentSessionId: effectiveSubId,
          ancestryPath,
          elicitationCard: card,
        };
        const existing = elicitationById.get(card.elicitationId);
        if (
          !existing ||
          candidate.lastItemEventSeq > existing.lastItemEventSeq ||
          (candidate.lastItemEventSeq === existing.lastItemEventSeq &&
            candidate.depth > existing.depth)
        ) {
          elicitationById.set(card.elicitationId, candidate);
        }
      }
    }
  };

  scanScopeItems(state.mainItems, null);
  for (const [subId, subTimeline] of Object.entries(state.subagentTimelines)) {
    scanScopeItems(subTimeline.items, subId);
  }

  const pendingApprovals = [...approvalById.values()]
    .filter((entry) => entry.approvalCard.status === "pending")
    .sort(comparePendingGateEntries);

  const pendingElicitations = [...elicitationById.values()]
    .filter((entry) => entry.elicitationCard.status === "pending")
    .sort(comparePendingGateEntries);

  const pendingApprovalCountBySubagent: Record<string, number> = Object.create(null);
  for (const entry of pendingApprovals) {
    for (const subId of entry.ancestryPath) {
      pendingApprovalCountBySubagent[subId] =
        (pendingApprovalCountBySubagent[subId] ?? 0) + 1;
    }
  }

  const pendingElicitationCountBySubagent: Record<string, number> = Object.create(null);
  for (const entry of pendingElicitations) {
    for (const subId of entry.ancestryPath) {
      pendingElicitationCountBySubagent[subId] =
        (pendingElicitationCountBySubagent[subId] ?? 0) + 1;
    }
  }

  return {
    pendingApprovals,
    pendingElicitations,
    pendingApprovalCountBySubagent,
    pendingElicitationCountBySubagent,
  };
}
