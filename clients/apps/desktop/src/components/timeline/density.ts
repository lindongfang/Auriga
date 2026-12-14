/**
 * 4 档对话过程展示密度纯逻辑过滤器与同轮用量归并引擎。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层：零 `workbench/*` 引用、零 DOM 依赖。
 */

import {
  buildRenderBlocks,
  type ProjectedTimelineItem,
  type SessionTreePendingGates,
  type SubagentTimelineState,
  type TimelineRenderBlock,
  type TurnUsagePayload,
} from "@auriga/contract-client";
import type { IconName } from "../ui/icon-paths.js";

/** 四档过程展示密度枚举。 */
export type ChatDisplayMode = "expanded" | "all" | "compact" | "zen";

/** 展示密度选项元信息。 */
export interface ChatDisplayModeMeta {
  readonly id: ChatDisplayMode;
  readonly shortLabel: string;
  readonly label: string;
  readonly description: string;
  readonly icon: IconName;
}

/** 与封板原型一致的四档过程展示模式定义。 */
export const CHAT_DISPLAY_MODES: readonly ChatDisplayModeMeta[] = [
  {
    id: "expanded",
    shortLabel: "全展开",
    label: "全展开轨迹",
    description: "默认展开思考过程、只读检索组、任务清单、工具输出与子代理详情。",
    icon: "chevrons-up-down",
  },
  {
    id: "all",
    shortLabel: "标准",
    label: "显示全部",
    description: "默认视图：保留完整过程卡片，思考过程与连续只读检索默认折叠为单行摘要。",
    icon: "layers",
  },
  {
    id: "compact",
    shortLabel: "精简",
    label: "隐藏工具调用",
    description: "将连续思考与已完成常规工具收敛为「已执行 N 步工作流」折叠条。",
    icon: "chevrons-down-up",
  },
  {
    id: "zen",
    shortLabel: "专注 Zen",
    label: "专注对话模式",
    description: "隐藏中间过程与过渡消息；待审批、待提问、运行中与错误条目永不隐藏。",
    icon: "sparkles",
  },
] as const;

export function getChatDisplayModeMeta(mode: ChatDisplayMode): ChatDisplayModeMeta {
  return CHAT_DISPLAY_MODES.find((m) => m.id === mode) ?? CHAT_DISPLAY_MODES[1]!;
}

/** 展示条目联合模型。 */
export type TimelineDisplayEntry =
  | {
      readonly kind: "item";
      readonly key: string;
      readonly item: ProjectedTimelineItem;
      readonly associatedTurnUsage?: TurnUsagePayload | undefined;
    }
  | {
      readonly kind: "readonly_tool_group";
      readonly key: string;
      readonly items: readonly ProjectedTimelineItem[];
    }
  | {
      readonly kind: "compact_work_fold";
      readonly key: string;
      readonly items: readonly ProjectedTimelineItem[];
      readonly expanded: boolean;
    };

export interface BuildTimelineDisplayOptions {
  readonly subagentTimelines?: Readonly<Record<string, SubagentTimelineState>> | undefined;
  readonly pendingGates?: SessionTreePendingGates | null | undefined;
  readonly expandedWorkFolds?: Readonly<Record<string, boolean>> | undefined;
}

const ERROR_TEXT_RE =
  /(?:^|\b)(?:error|failed|failure|exception|panic|aborted|timed?\s*out)(?:\b|$)|失败|报错|异常|超时/i;

/** 判定单个时间线条目是否包含运行中或错误/失败特征。 */
export function isRunningOrErrorTimelineItem(
  item: ProjectedTimelineItem,
): boolean {
  if (item.kind === "tool_call") {
    if (!item.isComplete) {
      return true;
    }
    return ERROR_TEXT_RE.test(item.text);
  }
  if (item.kind === "unknown") {
    return ERROR_TEXT_RE.test(item.text);
  }
  return false;
}

/** 判定时间线内某个子代理是否处于运行中或携带有待决门禁（支持递归兜底）。 */
export function hasSubagentPendingOrRunningWork(
  item: ProjectedTimelineItem,
  options?: BuildTimelineDisplayOptions,
): boolean {
  if (item.kind !== "subagent_delegation" || item.delegation === null) {
    return false;
  }
  const del = item.delegation;
  if (del.status === "running") {
    return true;
  }
  const subId = del.subagentSessionId;
  const gates = options?.pendingGates;
  if (gates) {
    if (
      (gates.pendingApprovalCountBySubagent[subId] ?? 0) > 0 ||
      (gates.pendingElicitationCountBySubagent[subId] ?? 0) > 0
    ) {
      return true;
    }
  }

  const timelines = options?.subagentTimelines;
  if (!timelines) {
    return false;
  }

  const visited = new Set<string>();
  const stack: string[] = [subId];
  while (stack.length > 0 && visited.size < 64) {
    const curId = stack.pop();
    if (!curId || visited.has(curId)) {
      continue;
    }
    visited.add(curId);
    const subState = timelines[curId];
    if (!subState) {
      continue;
    }
    for (const child of subState.items) {
      if (child.kind === "approval_card" && child.approvalCard?.status === "pending") {
        return true;
      }
      if (
        child.kind === "elicitation_card" &&
        child.elicitationCard?.status === "pending"
      ) {
        return true;
      }
      if (
        child.kind === "subagent_delegation" &&
        child.delegation !== null
      ) {
        if (child.delegation.status === "running") {
          return true;
        }
        stack.push(child.delegation.subagentSessionId);
      }
    }
  }
  return false;
}

function isFoldableActivityItem(
  item: ProjectedTimelineItem,
  options?: BuildTimelineDisplayOptions,
): boolean {
  switch (item.kind) {
    case "reasoning_block":
    case "plan_checklist":
      return true;
    case "tool_call":
      return !isRunningOrErrorTimelineItem(item);
    case "subagent_delegation":
      return !hasSubagentPendingOrRunningWork(item, options);
    default:
      return false;
  }
}

function isPendingGateItem(item: ProjectedTimelineItem): boolean {
  if (item.kind === "approval_card") {
    return item.approvalCard?.status === "pending";
  }
  if (item.kind === "elicitation_card") {
    return item.elicitationCard?.status === "pending";
  }
  return false;
}

interface TurnUsageAssociationResult {
  readonly usageByAssistantKey: ReadonlyMap<string, TurnUsagePayload>;
  readonly consumedUsageKeys: ReadonlySet<string>;
}

/**
 * 判定是否为后端回合结束时发出的空正文 `turn_end` 哨兵（`assistant_message` + `isComplete` + 空正文），
 * 避免时间线多出空正文 `Codex` 行或误将 `turn_usage` 归并到空哨兵上。
 * 未完成的流式占位（`isComplete === false`）绝不过滤。
 */
export function isEmptyTurnEndSentinel(item: ProjectedTimelineItem): boolean {
  if (item.kind !== "assistant_message" || !item.isComplete) {
    return false;
  }
  if (item.text.trim().length > 0) {
    return false;
  }
  return item.itemKey.endsWith(":turn_end") || item.turnUsage === null;
}

/**
 * 为时间线中的 `turn_usage` 关联所属的已完成 `assistant_message`：
 * 1. 优先精确绑定同 `turnIndex` 的最后一条非空已完成助手消息；
 * 2. 若同 `turnIndex` 无非空已完成助手，则仅在当前交互段（不跨 `user_prompt` 边界）内就近回退到尚未绑定精确用量的最近一条非空已完成助手消息；
 * 3. 均未命中时保留独立 `turn_usage` 条目由时间线降级为轻量内联脚注条展示。
 */
function associateTurnUsageToAssistants(
  items: readonly ProjectedTimelineItem[],
): TurnUsageAssociationResult {
  const lastCompleteAssistantByTurn = new Map<number, string>();
  for (const item of items) {
    if (
      item.kind === "assistant_message" &&
      item.isComplete &&
      !isEmptyTurnEndSentinel(item)
    ) {
      lastCompleteAssistantByTurn.set(item.turnIndex, item.itemKey);
    }
  }

  const usageByAssistantKey = new Map<string, TurnUsagePayload>();
  const exactBoundAssistants = new Set<string>();
  const consumedUsageKeys = new Set<string>();
  let latestSegmentAssistantKey: string | null = null;

  for (const item of items) {
    if (item.kind === "user_prompt") {
      latestSegmentAssistantKey = null;
      continue;
    }
    if (
      item.kind === "assistant_message" &&
      item.isComplete &&
      !isEmptyTurnEndSentinel(item)
    ) {
      latestSegmentAssistantKey = item.itemKey;
      continue;
    }
    if (item.kind !== "turn_usage") {
      continue;
    }

    const exactTarget = lastCompleteAssistantByTurn.get(item.turnIndex);
    if (exactTarget) {
      if (item.turnUsage !== null) {
        usageByAssistantKey.set(exactTarget, item.turnUsage);
        exactBoundAssistants.add(exactTarget);
      }
      consumedUsageKeys.add(item.itemKey);
      continue;
    }

    if (
      latestSegmentAssistantKey &&
      !exactBoundAssistants.has(latestSegmentAssistantKey)
    ) {
      if (item.turnUsage !== null) {
        usageByAssistantKey.set(latestSegmentAssistantKey, item.turnUsage);
      }
      consumedUsageKeys.add(item.itemKey);
    }
  }

  return { usageByAssistantKey, consumedUsageKeys };
}

function collectZenKeptAssistantKeys(
  items: readonly ProjectedTimelineItem[],
  options?: BuildTimelineDisplayOptions,
): ReadonlySet<string> {
  const kept = new Set<string>();
  let turnAssistants: ProjectedTimelineItem[] = [];

  const flushLatestAssistant = () => {
    const latest = turnAssistants[turnAssistants.length - 1];
    if (latest) {
      kept.add(latest.itemKey);
    }
  };

  for (const item of items) {
    if (item.kind === "user_prompt") {
      flushLatestAssistant();
      turnAssistants = [];
    } else if (
      isPendingGateItem(item) ||
      (item.kind === "subagent_delegation" &&
        hasSubagentPendingOrRunningWork(item, options))
    ) {
      flushLatestAssistant();
    } else if (
      item.kind === "assistant_message" &&
      !isEmptyTurnEndSentinel(item)
    ) {
      turnAssistants.push(item);
    }
  }
  flushLatestAssistant();
  return kept;
}

function appendRenderBlocks(
  target: TimelineDisplayEntry[],
  blocks: readonly TimelineRenderBlock[],
  usageMap: ReadonlyMap<string, TurnUsagePayload> | null,
): void {
  for (const block of blocks) {
    if (block.kind === "readonly_tool_group") {
      target.push({
        kind: "readonly_tool_group",
        key: block.key,
        items: block.items,
      });
    } else {
      const usage = usageMap?.get(block.item.itemKey);
      target.push({
        kind: "item",
        key: block.key,
        item: block.item,
        associatedTurnUsage: usage,
      });
    }
  }
}

/**
 * 按指定过程展示密度过滤并分组时间线条目。
 * - `expanded` / `all`：保留全量（同轮 `turn_usage` 归并至助手气泡，无对应助手气泡时保留原条目）；
 * - `compact`：将连续可折叠中间活动折叠为 `compact_work_fold`（点击可局部展开）；
 * - `zen`：隐藏可折叠过程、`file_diff`、`turn_usage` 与中间过渡助手消息，绝不隐藏待决门禁/含门禁子代理/运行与错误条目。
 */
export function buildTimelineDisplayEntries(
  items: readonly ProjectedTimelineItem[],
  mode: ChatDisplayMode,
  options?: BuildTimelineDisplayOptions,
): readonly TimelineDisplayEntry[] {
  const cleanedItems = items.filter((it) => !isEmptyTurnEndSentinel(it));
  const association =
    mode === "zen" ? null : associateTurnUsageToAssistants(cleanedItems);
  const usageMap = association ? association.usageByAssistantKey : null;
  const consumedUsageKeys = association ? association.consumedUsageKeys : null;

  const filterStandaloneUsage = (source: readonly ProjectedTimelineItem[]) =>
    source.filter((it) => {
      if (it.kind !== "turn_usage") {
        return true;
      }
      if (mode === "zen") {
        return false;
      }
      return !consumedUsageKeys?.has(it.itemKey);
    });

  if (mode === "zen") {
    const keptAssistants = collectZenKeptAssistantKeys(cleanedItems, options);
    const zenEntries: TimelineDisplayEntry[] = [];
    for (const item of cleanedItems) {
      if (item.kind === "file_diff" || item.kind === "turn_usage") {
        continue;
      }
      if (isFoldableActivityItem(item, options)) {
        continue;
      }
      if (item.kind === "assistant_message" && !keptAssistants.has(item.itemKey)) {
        continue;
      }
      zenEntries.push({
        kind: "item",
        key: item.itemKey,
        item,
      });
    }
    return zenEntries;
  }

  const effectiveItems = filterStandaloneUsage(cleanedItems);
  const out: TimelineDisplayEntry[] = [];

  if (mode === "compact") {
    const expandedFolds = options?.expandedWorkFolds ?? {};
    let i = 0;
    while (i < effectiveItems.length) {
      const cur = effectiveItems[i]!;
      if (isFoldableActivityItem(cur, options)) {
        const foldBatch: ProjectedTimelineItem[] = [cur];
        let j = i + 1;
        while (
          j < effectiveItems.length &&
          isFoldableActivityItem(effectiveItems[j]!, options)
        ) {
          foldBatch.push(effectiveItems[j]!);
          j += 1;
        }
        const foldKey = `wf:${cur.itemKey}`;
        const isExpanded = Boolean(expandedFolds[foldKey]);
        out.push({
          kind: "compact_work_fold",
          key: foldKey,
          items: foldBatch,
          expanded: isExpanded,
        });
        if (isExpanded) {
          appendRenderBlocks(out, buildRenderBlocks(foldBatch), usageMap);
        }
        i = j;
        continue;
      }
      out.push({
        kind: "item",
        key: cur.itemKey,
        item: cur,
        associatedTurnUsage: usageMap?.get(cur.itemKey),
      });
      i += 1;
    }
    return out;
  }

  appendRenderBlocks(out, buildRenderBlocks(effectiveItems), usageMap);
  return out;
}
