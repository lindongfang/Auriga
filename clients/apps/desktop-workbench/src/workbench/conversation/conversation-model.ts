/**
 * Rank 3 对话画布纯逻辑模型（无 DOM 依赖，便于 Vitest 直接验证）：
 * - 汇总主会话与任意深度子/孙会话的待介入提醒条清单（先待提问、后待审批）；
 * - 收集折叠态尚未加载历史的子/孙代理列表供静默预拉取（带防环与上限保护）；
 * - 计算向上冷历史分页插入后的阅读滚动锚点位置；
 * - 提取工作区物理拓扑、Git 分支与文件变更增删统计。
 */

import {
  collectSessionTreePendingGates,
  type ProjectedTimelineItem,
  type SessionSummary,
  type SessionTimelineState,
  type SubagentIndexEntry,
} from "@auriga/contract-client";
import { summarizeFileDiffTotals } from "../../components/timeline/TurnFileChangesCard.js";

/** 对话区顶部唯一聚合提醒条中的单条待处理门禁项。 */
export interface PendingAttentionItem {
  readonly kind: "elicitation" | "approval";
  readonly id: string;
  readonly itemKey: string;
  readonly subagentSessionId: string | null;
  readonly ancestryPath: readonly string[];
  readonly label: string;
  readonly sourceLabel: string;
  readonly highRisk: boolean;
}

/** 聚合提醒条全量摘要。 */
export interface PendingAttentionSummary {
  readonly elicitationCount: number;
  readonly approvalCount: number;
  readonly totalCount: number;
  readonly items: readonly PendingAttentionItem[];
}

const HIGH_RISK_TOOL_RE =
  /(?:write|edit|patch|delete|remove|rm|exec|bash|shell|apply|terminal|command|run)/i;

function resolveSubagentTitle(
  subagentId: string | null,
  subagentIndex: readonly SubagentIndexEntry[],
  timeline: SessionTimelineState,
): string {
  if (!subagentId) {
    return "主会话";
  }
  const idxEntry = subagentIndex.find((e) => e.subagentSessionId === subagentId);
  if (idxEntry?.title) {
    return idxEntry.title;
  }
  for (const item of timeline.mainItems) {
    if (
      item.kind === "subagent_delegation" &&
      item.delegation?.subagentSessionId === subagentId
    ) {
      return item.delegation.title;
    }
  }
  for (const sub of Object.values(timeline.subagentTimelines)) {
    for (const item of sub.items) {
      if (
        item.kind === "subagent_delegation" &&
        item.delegation?.subagentSessionId === subagentId
      ) {
        return item.delegation.title;
      }
    }
  }
  return subagentId;
}

/**
 * 汇总主会话与嵌套子/孙会话全部待决提问与待决审批，生成顶部唯一聚合提醒条队列。
 * 顺序：待提问（浅层优先、`anchorSeq` 升序）→ 待审批（浅层优先、`anchorSeq` 升序）。
 */
export function buildPendingAttentionSummary(
  timeline: SessionTimelineState | null | undefined,
  subagentIndexOverride?: readonly SubagentIndexEntry[],
): PendingAttentionSummary {
  if (!timeline) {
    return {
      elicitationCount: 0,
      approvalCount: 0,
      totalCount: 0,
      items: [],
    };
  }
  const indexList = subagentIndexOverride ?? timeline.subagentIndex;
  const gates = collectSessionTreePendingGates(timeline);
  const items: PendingAttentionItem[] = [];

  for (const el of gates.pendingElicitations) {
    const firstQ = el.elicitationCard.questions[0];
    const stem =
      firstQ?.shortStem?.trim() ||
      firstQ?.prompt?.trim() ||
      el.elicitationId;
    const sourceLabel = resolveSubagentTitle(
      el.subagentSessionId,
      indexList,
      timeline,
    );
    items.push({
      kind: "elicitation",
      id: el.elicitationId,
      itemKey: el.itemKey,
      subagentSessionId: el.subagentSessionId,
      ancestryPath: el.ancestryPath,
      label:
        el.elicitationCard.questions.length > 1
          ? `待确认提问（${el.elicitationCard.questions.length} 题）：${stem}`
          : `待确认提问：${stem}`,
      sourceLabel,
      highRisk: false,
    });
  }

  for (const ap of gates.pendingApprovals) {
    const sourceLabel = resolveSubagentTitle(
      ap.subagentSessionId,
      indexList,
      timeline,
    );
    items.push({
      kind: "approval",
      id: ap.approvalId,
      itemKey: ap.itemKey,
      subagentSessionId: ap.subagentSessionId,
      ancestryPath: ap.ancestryPath,
      label: `待审批工具：${ap.approvalCard.toolName}`,
      sourceLabel,
      highRisk: HIGH_RISK_TOOL_RE.test(ap.approvalCard.toolName),
    });
  }

  return {
    elicitationCount: gates.pendingElicitations.length,
    approvalCount: gates.pendingApprovals.length,
    totalCount: items.length,
    items,
  };
}

/**
 * 收集尚未加载历史且 `hasHistory !== false` 的子/孙代理标识列表（用于 UI 保持折叠态的静默预拉取）。
 * 自动跳过 `inFlightIds` 与已加载子代理，且受最大扫描与批量上限保护防环。
 */
export function collectUnloadedSubagentIds(
  timeline: SessionTimelineState | null | undefined,
  subagentIndexOverride?: readonly SubagentIndexEntry[],
  inFlightIds?: ReadonlySet<string>,
  maxBatch = 16,
): readonly string[] {
  if (!timeline) {
    return [];
  }
  const candidates: string[] = [];
  const seen = new Set<string>();
  const register = (subId: string | null | undefined) => {
    const clean = subId?.trim();
    if (!clean || seen.has(clean)) {
      return;
    }
    seen.add(clean);
    if (inFlightIds?.has(clean)) {
      return;
    }
    const existing = timeline.subagentTimelines[clean];
    if (existing?.hasLoadedHistory) {
      return;
    }
    candidates.push(clean);
  };

  for (const entry of subagentIndexOverride ?? timeline.subagentIndex) {
    if (entry.hasHistory !== false) {
      register(entry.subagentSessionId);
    }
  }
  for (const item of timeline.mainItems) {
    if (item.kind === "subagent_delegation" && item.delegation) {
      register(item.delegation.subagentSessionId);
    }
  }
  for (const sub of Object.values(timeline.subagentTimelines)) {
    for (const item of sub.items) {
      if (item.kind === "subagent_delegation" && item.delegation) {
        register(item.delegation.subagentSessionId);
      }
    }
  }

  return candidates.slice(0, Math.max(1, maxBatch));
}

/**
 * 向上插入更早历史轮次后，根据前后 `scrollHeight` 增量计算保持原阅读锚点不跳动的 `scrollTop`。
 */
export function computePrependedScrollTop(
  prevScrollHeight: number,
  prevScrollTop: number,
  nextScrollHeight: number,
): number {
  const delta = Math.max(0, nextScrollHeight - prevScrollHeight);
  return Math.max(0, prevScrollTop + delta);
}

/** 会话顶栏展示的物理工作区拓扑与文件增删统计摘要。 */
export interface WorkspaceTopologySummary {
  readonly isWorktree: boolean;
  readonly branchLabel: string;
  readonly physicalPath: string;
  readonly worktreeCleaned: boolean;
  readonly changedFileCount: number;
  readonly additions: number;
  readonly deletions: number;
}

/** 从会话摘要与主时间线 `file_diff` 条目汇总分支、拓扑与增删统计。 */
export function summarizeWorkspaceTopology(
  session: SessionSummary | null | undefined,
  mainItems: readonly ProjectedTimelineItem[],
): WorkspaceTopologySummary {
  let additions = 0;
  let deletions = 0;
  const changedPaths = new Set<string>();

  for (const item of mainItems) {
    if (item.kind === "file_diff" && item.fileDiff !== null) {
      const totals = summarizeFileDiffTotals(item.fileDiff);
      additions += totals.additions;
      deletions += totals.deletions;
      for (const f of item.fileDiff.files) {
        if (f.path) {
          changedPaths.add(f.path);
        }
      }
    }
  }

  const isWorktree = Boolean(session?.isWorktree);
  const branchLabel = session?.gitBranch?.trim() || "HEAD";
  const physicalPath =
    (isWorktree && session?.worktreePath?.trim()) ||
    session?.workspacePath?.trim() ||
    "-";

  return {
    isWorktree,
    branchLabel,
    physicalPath,
    worktreeCleaned: Boolean(session?.worktreeCleaned),
    changedFileCount: changedPaths.size,
    additions,
    deletions,
  };
}
