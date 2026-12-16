/**
 * 4 档对话过程展示密度纯逻辑过滤器（零框架与零 DOM 依赖）。
 */

import {
  buildRenderBlocks,
  type ProjectedTimelineItem,
  type SessionTreePendingGates,
  type SubagentTimelineState,
  type TimelineRenderBlock,
} from "@auriga/contract-client";

/** 四档过程展示密度枚举。 */
export type ChatDisplayMode = "expanded" | "all" | "compact" | "zen";

/** 展示条目联合模型。 */
export type TimelineDisplayEntry =
  | {
      readonly kind: "item";
      readonly key: string;
      readonly item: ProjectedTimelineItem;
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
  /**
   * 精简模式下是否在当前末尾活跃过程区间先按单步折叠、待步骤流式执行完毕或进入最终回复后再整体折叠。
   */
  readonly deferCompactTail?: boolean | undefined;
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
    const facts = item.display;
    if ((facts?.exitCode != null && facts.exitCode !== 0) || facts?.status === "failed" || facts?.status === "error") {
      return true;
    }
    return ERROR_TEXT_RE.test(item.text);
  }
  if (item.kind === "subagent_delegation") {
    return item.delegation?.status === "failed" || item.delegation?.status === "running";
  }
  if (item.kind === "unknown") {
    return ERROR_TEXT_RE.test(item.text);
  }
  return false;
}

/** 判定时间线内某个子代理是否处于运行中或携带有待决门禁（支持递归兜底）。 */
function hasSubagentPendingOrRunningWork(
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
      return item.isComplete;
    case "tool_call":
      return !isRunningOrErrorTimelineItem(item);
    case "subagent_delegation":
      return !isRunningOrErrorTimelineItem(item) && !hasSubagentPendingOrRunningWork(item, options);
    default:
      return false;
  }
}

/**
 * 定位精简模式下末尾仍在流式推进的活跃过程区间起点（最后一条用户消息或已完成助手答复之后）。
 * 若末尾并无活跃过程步骤则返回 `items.length`，避免误影响历史已完成轮次的整体折叠。
 */
function findCompactTailDeferStart(items: readonly ProjectedTimelineItem[]): number {
  let start = 0;
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i]!;
    if (it.kind === "user_prompt" || (it.kind === "assistant_message" && it.isComplete)) {
      start = i + 1;
      break;
    }
  }
  return start < items.length ? start : items.length;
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

/**
 * 判定是否为后端回合结束时发出的空正文 `turn_end` 哨兵（`assistant_message` + `isComplete` + 空正文），
 * 避免时间线渲染空正文助手行。未完成的流式占位（`isComplete === false`）绝不过滤。
 */
export function isEmptyTurnEndSentinel(item: ProjectedTimelineItem): boolean {
  if (item.kind !== "assistant_message" || !item.isComplete) {
    return false;
  }
  if (item.text.trim().length > 0 || item.details?.length) {
    return false;
  }
  return item.itemKey.endsWith(":turn_end") || item.turnUsage === null;
}

function collectZenKeptAssistants(
  items: readonly ProjectedTimelineItem[],
  options?: BuildTimelineDisplayOptions,
): ReadonlySet<ProjectedTimelineItem> {
  const kept = new Set<ProjectedTimelineItem>();
  let turnAssistants: ProjectedTimelineItem[] = [];

  const flushLatestAssistant = () => {
    const latest = turnAssistants[turnAssistants.length - 1];
    if (latest) {
      kept.add(latest);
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
): void {
  for (const block of blocks) {
    if (block.kind === "readonly_tool_group") {
      target.push({
        kind: "readonly_tool_group",
        key: block.key,
        items: block.items,
      });
    } else {
      target.push({
        kind: "item",
        key: block.key,
        item: block.item,
      });
    }
  }
}

/**
 * 按指定过程展示密度过滤并分组时间线条目（直接剔除空正文 `turn_end` 哨兵与 `turn_usage` 条目）。
 * - `expanded` / `all`：保留全量对话与过程条目；
 * - `compact`：将连续可折叠中间活动折叠为 `compact_work_fold`（点击可局部展开）；
 * - `zen`：隐藏可折叠过程、`file_diff` 与中间过渡助手消息，绝不隐藏待决门禁/含门禁子代理/运行与错误条目。
 */
export function buildTimelineDisplayEntries(
  items: readonly ProjectedTimelineItem[],
  mode: ChatDisplayMode,
  options?: BuildTimelineDisplayOptions,
): readonly TimelineDisplayEntry[] {
  const visibleItems = items.filter(
    (it) => !isEmptyTurnEndSentinel(it) && it.kind !== "turn_usage",
  );

  if (mode === "zen") {
    const keptAssistants = collectZenKeptAssistants(visibleItems, options);
    const zenEntries: TimelineDisplayEntry[] = [];
    for (const item of visibleItems) {
      if (item.kind === "file_diff") {
        continue;
      }
      if (isFoldableActivityItem(item, options)) {
        continue;
      }
      if (item.kind === "assistant_message" && !keptAssistants.has(item)) {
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

  const out: TimelineDisplayEntry[] = [];

  if (mode === "compact") {
    const expandedFolds = options?.expandedWorkFolds ?? {};
    const deferStart = options?.deferCompactTail
      ? findCompactTailDeferStart(visibleItems)
      : visibleItems.length;
    let i = 0;
    while (i < visibleItems.length) {
      const cur = visibleItems[i]!;
      if (i < deferStart && isFoldableActivityItem(cur, options)) {
        const foldBatch: ProjectedTimelineItem[] = [cur];
        let j = i + 1;
        while (
          j < deferStart &&
          isFoldableActivityItem(visibleItems[j]!, options)
        ) {
          foldBatch.push(visibleItems[j]!);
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
          appendRenderBlocks(out, buildRenderBlocks(foldBatch));
        }
        i = j;
        continue;
      }
      out.push({
        kind: "item",
        key: cur.itemKey,
        item: cur,
      });
      i += 1;
    }
    return out;
  }

  appendRenderBlocks(out, buildRenderBlocks(visibleItems));
  return out;
}
