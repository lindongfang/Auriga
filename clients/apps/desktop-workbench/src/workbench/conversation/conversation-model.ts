/**
 * Rank 3 对话画布纯逻辑模型（无 DOM 依赖，便于 Vitest 直接验证）：
 * - 汇总主会话与任意深度子/孙会话的待介入提醒条清单（先待提问、后待审批）；
 * - 收集折叠态尚未加载历史的子/孙代理列表供静默预拉取（带防环与上限保护）；
 * - 计算向上冷历史分页插入后的阅读滚动锚点位置；
 * - 提取工作区物理拓扑、Git 分支与文件变更增删统计。
 */

import {
  collectSessionTreePendingGates,
  type ApprovalCardPayload,
  type ProjectedTimelineItem,
  type SessionSummary,
  type SessionTimelineState,
  type SessionTreePendingGates,
  type SubagentIndexEntry,
} from "@auriga/contract-client";
import { summarizeFileDiffTotals } from "../../components/timeline/TurnFileChangesCard.js";

/** 顶部唯一聚合提醒条语义色阶。 */
export type PendingAttentionTone = "cyan" | "amber" | "rose";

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
  readonly tone: PendingAttentionTone;
  readonly items: readonly PendingAttentionItem[];
}

/** 空会话就绪引导卡快捷开场指令定义。 */
export interface WorkspaceQuickStarter {
  readonly label: string;
  readonly prompt: string;
}

/** 默认工作区就绪快捷开场指令列表。 */
export const WORKSPACE_QUICK_STARTERS: readonly WorkspaceQuickStarter[] = [
  {
    label: "分析当前分支并补齐测试",
    prompt: "分析当前分支改动并补充回归测试套件",
  },
  {
    label: "排查构建与类型隐患",
    prompt: "检查工作区类型定义与构建脚本隐患",
  },
  {
    label: "梳理模块职责与待办清单",
    prompt: "梳理当前工作区核心模块结构与潜在边界风险",
  },
];

const DESTRUCTIVE_OR_PRIVILEGED_RE =
  /(?:\b(?:rm|rmdir|unlink|delete|remove|destroy|purge|drop|truncate|format|sudo|chmod|chown|kill|pkill|shutdown|reboot)\b|delete[_-]?file|remove[_-]?file|rm\s+-rf|git\s+(?:reset\s+--hard|push\s+(?:-f|--force)|clean\s+-f)|danger|full[_-]?access|bypass)/i;

const SHELL_COMMAND_TOOL_RE =
  /(?:^|[:/\s])(?:run_command|exec_command|shell_exec|run_shell|bash|sh|zsh|powershell|pwsh|cmd|terminal)(?:$|\b|:)/i;

const DANGEROUS_OPTION_RE = /(?:danger|full[_-]?access|bypass|allow_all_always)/i;

/**
 * 判定待决审批是否属于真正高危（删除/破坏/提权、Shell 命令执行或危险权限项）。
 * 常规写/改/补丁或只读工具归入常规琥珀审批，避免泛化染红。
 */
export function isHighRiskApproval(
  card: ApprovalCardPayload,
  itemText?: string | null,
): boolean {
  const toolName = card.toolName ?? "";
  if (
    DESTRUCTIVE_OR_PRIVILEGED_RE.test(toolName) ||
    (itemText ? DESTRUCTIVE_OR_PRIVILEGED_RE.test(itemText) : false)
  ) {
    return true;
  }
  if (SHELL_COMMAND_TOOL_RE.test(toolName)) {
    return true;
  }
  for (const opt of card.options) {
    if (
      (opt.kind && DANGEROUS_OPTION_RE.test(opt.kind)) ||
      DANGEROUS_OPTION_RE.test(opt.optionId)
    ) {
      return true;
    }
  }
  return false;
}

function findTimelineItemText(
  timeline: SessionTimelineState,
  itemKey: string,
  subagentSessionId: string | null,
): string | null {
  if (!subagentSessionId) {
    return timeline.mainItems.find((it) => it.itemKey === itemKey)?.text ?? null;
  }
  return (
    timeline.subagentTimelines[subagentSessionId]?.items.find(
      (it) => it.itemKey === itemKey,
    )?.text ?? null
  );
}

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
      tone: "amber",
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
    const itemText = findTimelineItemText(
      timeline,
      ap.itemKey,
      ap.subagentSessionId,
    );
    items.push({
      kind: "approval",
      id: ap.approvalId,
      itemKey: ap.itemKey,
      subagentSessionId: ap.subagentSessionId,
      ancestryPath: ap.ancestryPath,
      label: `待审批工具：${ap.approvalCard.toolName}`,
      sourceLabel,
      highRisk: isHighRiskApproval(ap.approvalCard, itemText),
    });
  }

  const anyHighRisk = items.some((item) => item.highRisk);
  const tone: PendingAttentionTone = anyHighRisk
    ? "rose"
    : gates.pendingApprovals.length === 0 && gates.pendingElicitations.length > 0
      ? "cyan"
      : "amber";

  return {
    elicitationCount: gates.pendingElicitations.length,
    approvalCount: gates.pendingApprovals.length,
    totalCount: items.length,
    tone,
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

/** 会话顶栏运行状态语义枚举（与左侧导航状态语义保持同源一致）。 */
export type ConversationHeaderStatus =
  | "approval"
  | "question"
  | "running"
  | "idle"
  | "done";

/** 会话顶栏状态圆点展示元数据。 */
export interface ConversationStatusMeta {
  readonly status: ConversationHeaderStatus;
  readonly label: string;
  readonly pulse: boolean;
}

/**
 * 推导会话顶栏状态指示圆点语义。
 * 优先级严格与左侧树一致：`approval > question > running > done > idle`。
 */
export function deriveConversationHeaderStatus(
  session: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
  pendingGates?: SessionTreePendingGates | null | undefined,
): ConversationHeaderStatus {
  const gates =
    pendingGates ?? (timeline ? collectSessionTreePendingGates(timeline) : null);

  if (
    (gates !== null && gates.pendingApprovals.length > 0) ||
    (session?.pendingApprovals ?? 0) > 0
  ) {
    return "approval";
  }
  if (gates !== null && gates.pendingElicitations.length > 0) {
    return "question";
  }
  if (session?.isRunning) {
    return "running";
  }
  if (timeline) {
    if (timeline.mainItems.some((item) => !item.isComplete)) {
      return "running";
    }
    if (
      timeline.mainItems.some(
        (item) =>
          item.kind === "subagent_delegation" &&
          item.delegation?.status === "running",
      )
    ) {
      return "running";
    }
    for (const sub of Object.values(timeline.subagentTimelines)) {
      if (sub.items.some((item) => !item.isComplete)) {
        return "running";
      }
    }
    if (timeline.mainItems.length > 0) {
      return "done";
    }
  }
  return "idle";
}

/** 根据会话顶栏状态返回圆点文案与脉冲标志。 */
export function resolveConversationStatusMeta(
  status: ConversationHeaderStatus,
): ConversationStatusMeta {
  switch (status) {
    case "approval":
      return { status, label: "待审批", pulse: true };
    case "question":
      return { status, label: "待回答", pulse: true };
    case "running":
      return { status, label: "运行中", pulse: true };
    case "idle":
      return { status, label: "空闲", pulse: false };
    case "done":
      return { status, label: "已完成", pulse: false };
  }
}

/** 回合长时间无新输出的克制轻提示视图模型（D8）。 */
export interface TurnIdleWarningView {
  readonly idleSecs: number;
  readonly triggeredAtMs: number;
  readonly message: string;
}

/**
 * 推导当前会话是否应显示 10 分钟静默无响应轻提示条：
 * - 仅在未归档、运行中（`session.isRunning === true`）、携带 `session.idleWarning`、
 *   且不存在待决审批或待决提问挂起时返回轻提示模型；
 * - 收到新输出（store 清除 `idleWarning`）、待决门禁挂起或回合终结时自动消退为 `null`。
 */
export function deriveTurnIdleWarningView(
  session: SessionSummary | null | undefined,
  timeline: SessionTimelineState | null | undefined,
  pendingGates?: SessionTreePendingGates | null | undefined,
): TurnIdleWarningView | null {
  if (!session || session.archived || session.isRunning !== true) {
    return null;
  }
  const warning = session.idleWarning;
  if (!warning) {
    return null;
  }
  const gates =
    pendingGates ?? (timeline ? collectSessionTreePendingGates(timeline) : null);
  const hasPendingGate =
    (session.pendingApprovals ?? 0) > 0 ||
    (gates !== null &&
      (gates.pendingApprovals.length > 0 || gates.pendingElicitations.length > 0));
  if (hasPendingGate) {
    return null;
  }
  const idleSecs = Math.max(0, Math.floor(warning.idleSecs));
  const mins = Math.floor(idleSecs / 60);
  const message =
    mins >= 1
      ? `已 ${mins} 分钟无新输出，若在执行长构建或深度思考可继续等待`
      : "已长时间无新输出，若在执行长构建或深度思考可继续等待";
  return {
    idleSecs,
    triggeredAtMs: warning.triggeredAtMs,
    message,
  };
}
