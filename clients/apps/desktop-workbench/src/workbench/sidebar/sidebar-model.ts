/**
 * 左侧「环境节点 -> 项目目录 -> 会话」三级树与单驱动外部会话纯逻辑模型（零 DOM 依赖）。
 */

import type {
  AccessScope,
  ExternalNativeSessionSummary,
  HarnessRuntimeConfigItem,
  SessionSummary,
  SessionTimelineState,
} from "@auriga/contract-client";
import { makeSessionKey } from "@auriga/contract-client";
import {
  canReadSessions,
  computeThreadLifecycleStatus,
  matchesSidebarFilter,
  type SidebarNodeScope,
  type SidebarStatusFilter,
  type ThreadLifecycleStatus,
  type WorkbenchNodeEntry,
} from "../workbench-store.js";

/** 单目录默认展示的最多活跃/历史会话数。 */
export const DEFAULT_MAX_SESSIONS_PER_DIR = 3;

/** 外部原生会话查询候选驱动固定顺序。 */
export const EXTERNAL_QUERY_HARNESS_IDS = ["codex", "agy", "pi"] as const;

/** 规范化显示驱动名称。 */
export function formatCanonicalHarnessName(harnessId: string): string {
  switch (harnessId.trim().toLowerCase()) {
    case "codex":
      return "Codex";
    case "agy":
      return "Antigravity";
    case "pi":
      return "Pi";
    default:
      return harnessId;
  }
}

/** 分解跨平台路径（支持 Windows `\`、盘符 `C:\`、UNC `\\wsl$\...` 与 POSIX `/`、`~`）。 */
export interface SplitPathResult {
  readonly rootPrefix: string;
  readonly segments: readonly string[];
  readonly normalizedKey: string;
}

export function splitPathSegments(rawPath: string): SplitPathResult {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return { rootPrefix: "", segments: [], normalizedKey: "" };
  }

  // UNC 路径（例如 \\wsl$\Ubuntu\work\Auriga 或 //server/share/dir）
  if (trimmed.startsWith("\\\\") || trimmed.startsWith("//")) {
    const body = trimmed.replace(/^[\\/]+/, "");
    const parts = body.split(/[\\/]+/).filter(Boolean);
    const rootPrefix = parts.length >= 2 ? `//${parts[0]}/${parts[1]}` : "//";
    const rest = parts.length >= 2 ? parts.slice(2) : parts;
    const allSegs = parts;
    return {
      rootPrefix,
      segments: allSegs,
      normalizedKey:
        rest.length > 0 ? `${rootPrefix}/${rest.join("/")}`.toLowerCase() : rootPrefix.toLowerCase(),
    };
  }

  // Windows 盘符路径（例如 C:\Users\dev\Auriga 或 D:/work/Auriga）
  const driveMatch = /^([a-zA-Z]:)(?:[\\/](.*))?$/.exec(trimmed);
  if (driveMatch) {
    const drive = driveMatch[1] ?? "";
    const restRaw = driveMatch[2] ?? "";
    const restSegs = restRaw.split(/[\\/]+/).filter(Boolean);
    const segments = [drive, ...restSegs];
    return {
      rootPrefix: drive,
      segments,
      normalizedKey: `${drive.toLowerCase()}/${restSegs.join("/")}`.toLowerCase(),
    };
  }

  // 波浪号用户路径（~/projects/Auriga）
  if (trimmed === "~" || trimmed.startsWith("~/") || trimmed.startsWith("~\\")) {
    const restSegs = trimmed
      .slice(1)
      .split(/[\\/]+/)
      .filter(Boolean);
    const segments = ["~", ...restSegs];
    return {
      rootPrefix: "~",
      segments,
      normalizedKey: `~/${restSegs.join("/")}`,
    };
  }

  const isPosixRoot = trimmed.startsWith("/");
  const segments = trimmed.split(/[\\/]+/).filter(Boolean);
  return {
    rootPrefix: isPosixRoot ? "/" : "",
    segments,
    normalizedKey: `${isPosixRoot ? "/" : ""}${segments.join("/")}`,
  };
}

/** 跨平台提取末级目录/文件名。 */
export function extractPathBasename(rawPath: string): string {
  const { segments } = splitPathSegments(rawPath);
  if (segments.length === 0) {
    return rawPath.trim();
  }
  return segments[segments.length - 1] ?? rawPath.trim();
}

/** 规范化目录路径键（Windows 不区分大小写，POSIX 区分大小写）。 */
export function normalizeDirectoryPath(rawPath: string): string {
  return splitPathSegments(rawPath).normalizedKey;
}

/** 中段省略超长路径（保留首段与末两段或首尾窗口）。 */
export function middleTruncatePath(rawPath: string, maxLen = 28): string {
  const trimmed = rawPath.trim();
  if (trimmed.length <= maxLen) {
    return trimmed;
  }
  const { rootPrefix, segments } = splitPathSegments(trimmed);
  if (segments.length >= 3) {
    const first =
      rootPrefix === "/"
        ? `/${segments[0] ?? ""}`
        : (segments[0] ?? rootPrefix);
    const tailTwo = segments.slice(-2).join("/");
    const candidate = `${first}/…/${tailTwo}`;
    if (candidate.length <= maxLen + 4) {
      return candidate;
    }
    const last = segments[segments.length - 1] ?? "";
    return `${first}/…/${last}`;
  }
  const head = Math.max(1, Math.ceil((maxLen - 1) * 0.42));
  const tail = Math.max(1, Math.floor((maxLen - 1) * 0.58));
  return `${trimmed.slice(0, head)}…${trimmed.slice(trimmed.length - tail)}`;
}

/**
 * 对同一环境节点下的可见项目目录执行同名消歧：
 * - 无同名末级目录碰撞时直接展示 `basename`；
 * - 存在碰撞时逐级向前补齐父路径段（2 段、3 段…）直至同节点内全部碰撞目录唯一；
 * - 仅盘符/根前缀等无法通过尾部段区分时展示带前缀的紧凑路径。
 */
export function disambiguateDirectoryNames(
  dirPaths: readonly string[],
): ReadonlyMap<string, string> {
  const uniquePaths: string[] = [];
  const seenRaw = new Set<string>();
  for (const dir of dirPaths) {
    if (!dir || seenRaw.has(dir)) {
      continue;
    }
    seenRaw.add(dir);
    uniquePaths.push(dir);
  }

  const parsedMap = new Map<string, SplitPathResult>();
  for (const dir of uniquePaths) {
    parsedMap.set(dir, splitPathSegments(dir));
  }

  const result = new Map<string, string>();
  for (const dir of uniquePaths) {
    const parsed = parsedMap.get(dir)!;
    const base = extractPathBasename(dir) || dir;
    const collisions = uniquePaths.filter((other) => {
      if (other === dir) {
        return false;
      }
      const otherParsed = parsedMap.get(other)!;
      if (otherParsed.normalizedKey === parsed.normalizedKey) {
        return false;
      }
      return (extractPathBasename(other) || other) === base;
    });

    if (collisions.length === 0) {
      result.set(dir, base);
      continue;
    }

    let resolved: string | null = null;
    const maxSegCount = parsed.segments.length;
    for (let depth = 2; depth <= maxSegCount; depth += 1) {
      const candidate = parsed.segments.slice(-depth).join("/");
      const stillCollides = collisions.some((other) => {
        const otherSegs = parsedMap.get(other)!.segments;
        return otherSegs.slice(-depth).join("/") === candidate;
      });
      if (!stillCollides) {
        resolved = candidate;
        break;
      }
    }

    result.set(dir, resolved ?? middleTruncatePath(dir, 28));
  }

  return result;
}

/** 构造目录作用域稳定键 `nodeId::workspacePath`。 */
export function makeDirectoryKey(nodeId: string, workspacePath: string): string {
  return `${nodeId}::${workspacePath}`;
}

/** 会话生命周期状态排序优先级：`approval/question (0) < running (1) < idle (2) < done (3)`。 */
export function getLifecycleSortPriority(status: ThreadLifecycleStatus): number {
  switch (status) {
    case "approval":
    case "question":
      return 0;
    case "running":
      return 1;
    case "idle":
      return 2;
    case "done":
      return 3;
  }
}

/** 左侧五胶囊状态筛选统计。 */
export interface SidebarStatusCounts {
  readonly all: number;
  readonly blocked: number;
  readonly approval: number;
  readonly question: number;
  readonly running: number;
  readonly done: number;
  readonly archived: number;
}

export interface SidebarSessionItemView {
  readonly summary: SessionSummary;
  readonly nodeId: string;
  readonly lifecycleStatus: ThreadLifecycleStatus;
  readonly displayTitle: string;
  readonly displayBranch: string;
}

export interface SidebarDirectoryGroupView {
  readonly dirKey: string;
  readonly nodeId: string;
  readonly workspacePath: string;
  readonly displayName: string;
  readonly pinned: boolean;
  readonly collapsed: boolean;
  readonly expandedMore: boolean;
  readonly totalCount: number;
  readonly hiddenCount: number;
  readonly visibleSessions: readonly SidebarSessionItemView[];
  readonly allSessions: readonly SidebarSessionItemView[];
}

export interface SidebarNodeGroupView {
  readonly nodeId: string;
  readonly label: string;
  readonly kind: "local" | "remote";
  readonly connected: boolean;
  readonly status: "disconnected" | "connecting" | "connected";
  readonly grantedScope: AccessScope;
  readonly collapsed: boolean;
  readonly directories: readonly SidebarDirectoryGroupView[];
  readonly totalMatchingSessions: number;
}

export interface SidebarTreeModel {
  readonly counts: SidebarStatusCounts;
  readonly nodes: readonly SidebarNodeGroupView[];
  readonly totalMatchingSessions: number;
}

export interface BuildSidebarTreeInput {
  readonly nodeOrder: readonly string[];
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly timelinesByKey: Readonly<Record<string, SessionTimelineState>>;
  readonly statusFilter: SidebarStatusFilter;
  readonly nodeScope: SidebarNodeScope;
  readonly searchQuery?: string | undefined;
  readonly collapsedNodes: Readonly<Record<string, boolean>>;
  readonly collapsedDirs: Readonly<Record<string, boolean>>;
  readonly pinnedDirs: Readonly<Record<string, boolean>>;
  readonly expandedDirMore: Readonly<Record<string, boolean>>;
  readonly maxSessionsPerDir?: number | undefined;
}

/** 统一构造三级导航树视图模型（保证计数、节点内消歧、目录置顶、状态排序与超 3 条折叠一致）。 */
export function buildSidebarTreeModel(input: BuildSidebarTreeInput): SidebarTreeModel {
  const maxPerDir = input.maxSessionsPerDir ?? DEFAULT_MAX_SESSIONS_PER_DIR;
  const trimmedQuery = (input.searchQuery ?? "").trim().toLowerCase();

  const scopedNodes: WorkbenchNodeEntry[] = [];
  for (const nid of input.nodeOrder) {
    const entry = input.nodesById[nid];
    if (!entry) {
      continue;
    }
    if (input.nodeScope !== "all" && entry.nodeId !== input.nodeScope) {
      continue;
    }
    scopedNodes.push(entry);
  }

  let allCount = 0;
  let approvalCount = 0;
  let questionCount = 0;
  let runningCount = 0;
  let doneCount = 0;
  let archivedCount = 0;

  for (const node of scopedNodes) {
    for (const summary of node.sessions) {
      if (summary.archived) {
        archivedCount += 1;
        continue;
      }
      allCount += 1;
      const timeline = input.timelinesByKey[makeSessionKey(node.nodeId, summary.sessionId)];
      const status = computeThreadLifecycleStatus(summary, timeline);
      if (status === "approval") {
        approvalCount += 1;
      } else if (status === "question") {
        questionCount += 1;
      } else if (status === "running") {
        runningCount += 1;
      } else {
        doneCount += 1;
      }
    }
  }

  const counts: SidebarStatusCounts = {
    all: allCount,
    blocked: approvalCount + questionCount,
    approval: approvalCount,
    question: questionCount,
    running: runningCount,
    done: doneCount,
    archived: archivedCount,
  };

  const nodeViews: SidebarNodeGroupView[] = [];
  let totalMatchingSessions = 0;

  for (const node of scopedNodes) {
    const dirSessionsMap = new Map<string, SidebarSessionItemView[]>();
    const dirOrder: string[] = [];

    for (const summary of node.sessions) {
      const timeline = input.timelinesByKey[makeSessionKey(node.nodeId, summary.sessionId)];
      if (
        !matchesSidebarFilter(
          summary,
          timeline,
          node.nodeId,
          input.statusFilter,
          input.nodeScope,
        )
      ) {
        continue;
      }

      const displayTitle = summary.title?.trim() || "未命名会话";
      const displayBranch = summary.gitBranch?.trim() || "main";
      if (trimmedQuery.length > 0) {
        const haystack = [
          displayTitle,
          summary.workspacePath,
          displayBranch,
          summary.harnessId,
          node.label,
        ]
          .join("\n")
          .toLowerCase();
        if (!haystack.includes(trimmedQuery)) {
          continue;
        }
      }

      const lifecycleStatus = computeThreadLifecycleStatus(summary, timeline);
      const itemView: SidebarSessionItemView = {
        summary,
        nodeId: node.nodeId,
        lifecycleStatus,
        displayTitle,
        displayBranch,
      };
      const existingList = dirSessionsMap.get(summary.workspacePath);
      if (existingList) {
        existingList.push(itemView);
      } else {
        dirSessionsMap.set(summary.workspacePath, [itemView]);
        dirOrder.push(summary.workspacePath);
      }
    }

    const disambiguatedNames = disambiguateDirectoryNames(dirOrder);
    const sortedDirs = [...dirOrder].sort((a, b) => {
      const aPinned = input.pinnedDirs[makeDirectoryKey(node.nodeId, a)] === true ? 0 : 1;
      const bPinned = input.pinnedDirs[makeDirectoryKey(node.nodeId, b)] === true ? 0 : 1;
      return aPinned - bPinned;
    });

    const directories: SidebarDirectoryGroupView[] = [];
    let nodeMatchingCount = 0;

    for (const workspacePath of sortedDirs) {
      const dirKey = makeDirectoryKey(node.nodeId, workspacePath);
      const rawItems = dirSessionsMap.get(workspacePath) ?? [];
      const sortedItems = [...rawItems].sort(
        (a, b) =>
          getLifecycleSortPriority(a.lifecycleStatus) -
          getLifecycleSortPriority(b.lifecycleStatus),
      );
      const forceExpandedMore =
        trimmedQuery.length > 0 || input.expandedDirMore[dirKey] === true;
      const visibleSessions = forceExpandedMore
        ? sortedItems
        : sortedItems.slice(0, maxPerDir);
      const hiddenCount = Math.max(0, sortedItems.length - visibleSessions.length);
      nodeMatchingCount += sortedItems.length;

      directories.push({
        dirKey,
        nodeId: node.nodeId,
        workspacePath,
        displayName: disambiguatedNames.get(workspacePath) ?? extractPathBasename(workspacePath),
        pinned: input.pinnedDirs[dirKey] === true,
        collapsed: input.collapsedDirs[dirKey] === true,
        expandedMore: forceExpandedMore,
        totalCount: sortedItems.length,
        hiddenCount,
        visibleSessions,
        allSessions: sortedItems,
      });
    }

    totalMatchingSessions += nodeMatchingCount;
    nodeViews.push({
      nodeId: node.nodeId,
      label: node.label,
      kind: node.kind,
      connected: node.connected,
      status: node.status,
      grantedScope: node.grantedScope,
      collapsed: input.collapsedNodes[node.nodeId] === true,
      directories,
      totalMatchingSessions: nodeMatchingCount,
    });
  }

  return {
    counts,
    nodes: nodeViews,
    totalMatchingSessions,
  };
}

/** 判断一级环境节点分组是否应在左栏树中渲染（无搜索词且筛选为 `"all"` 时保留在线空节点）。 */
export function shouldRenderSidebarNodeGroup(
  nodeGroup: Pick<SidebarNodeGroupView, "connected" | "directories">,
  statusFilter: SidebarStatusFilter,
  searchQuery = "",
): boolean {
  if (nodeGroup.directories.length > 0 || !nodeGroup.connected) {
    return true;
  }
  return statusFilter === "all" && searchQuery.trim().length === 0;
}

export type SidebarFooterAlertSeverity = "error" | "warning";

export interface SidebarFooterAlert {
  readonly severity: SidebarFooterAlertSeverity;
  readonly label: string;
}

export interface ResolveSidebarFooterAlertInput {
  readonly nodeOrder: readonly string[];
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly harnessConfigsByNode?:
    | Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>>
    | undefined;
  readonly fallbackEnabledDriverCount?: number | undefined;
}

/**
 * 仅在存在真实异常时返回左栏底栏告警（未连接节点 / 节点断连 / 可用驱动数为 0），
 * 正常在线且有启用驱动时返回 `null`；若某节点驱动配置尚未拉取则不误报为 0 驱动。
 */
export function resolveSidebarFooterAlert(
  input: ResolveSidebarFooterAlertInput,
): SidebarFooterAlert | null {
  const nodes: WorkbenchNodeEntry[] = [];
  for (const nid of input.nodeOrder) {
    const entry = input.nodesById[nid];
    if (entry) {
      nodes.push(entry);
    }
  }

  if (nodes.length === 0) {
    return { severity: "warning", label: "未连接节点" };
  }

  const offlineCount = nodes.filter((node) => !node.connected).length;
  if (offlineCount > 0) {
    return { severity: "error", label: `${offlineCount} 节点断连` };
  }

  if (input.harnessConfigsByNode) {
    for (const node of nodes) {
      if (
        !Object.prototype.hasOwnProperty.call(
          input.harnessConfigsByNode,
          node.nodeId,
        )
      ) {
        continue;
      }
      const configs = input.harnessConfigsByNode[node.nodeId];
      if (!configs) {
        continue;
      }
      const enabledCount = configs.filter((item) => item.enabled).length;
      if (enabledCount === 0) {
        return { severity: "warning", label: "未启用驱动" };
      }
    }
  } else if (input.fallbackEnabledDriverCount === 0) {
    return { severity: "warning", label: "未启用驱动" };
  }

  return null;
}

/** 单个目录下单驱动外部会话浏览器状态。 */
export interface DirectoryExternalBrowserState {
  readonly open: boolean;
  readonly harnessId: string;
  readonly loading: boolean;
  readonly loadingMore: boolean;
  readonly unsupportedMessage: string | null;
  readonly errorMessage: string | null;
  readonly items: readonly ExternalNativeSessionSummary[];
  readonly nextCursor: string | null;
  readonly requestToken: number;
}

/** 创建收起态的目录外部会话初始状态（默认不扫描）。 */
export function createClosedDirectoryExternalState(
  defaultHarnessId = "codex",
): DirectoryExternalBrowserState {
  return {
    open: false,
    harnessId: defaultHarnessId,
    loading: false,
    loadingMore: false,
    unsupportedMessage: null,
    errorMessage: null,
    items: [],
    nextCursor: null,
    requestToken: 0,
  };
}

/**
 * 合并游标分页返回的外部原生会话，按 `nativeSessionId` 去重，
 * 并自动过滤已登记（`registeredSessionId != null` 或匹配节点内已有会话）。
 */
export function mergeExternalSessionPage(
  existing: readonly ExternalNativeSessionSummary[],
  incoming: readonly ExternalNativeSessionSummary[],
  append: boolean,
  registeredSessionIds?: ReadonlySet<string>,
): ExternalNativeSessionSummary[] {
  const base = append ? existing : [];
  const merged: ExternalNativeSessionSummary[] = [];
  const seenNativeIds = new Set<string>();

  for (const item of [...base, ...incoming]) {
    if (seenNativeIds.has(item.nativeSessionId)) {
      continue;
    }
    if (
      item.registeredSessionId &&
      registeredSessionIds?.has(item.registeredSessionId)
    ) {
      continue;
    }
    seenNativeIds.add(item.nativeSessionId);
    merged.push(item);
  }

  return merged;
}

/**
 * 过滤已被当前节点登记为常规会话的外部条目，保留真正未接管的条目。
 */
export function filterUnadoptedExternalSessions(
  items: readonly ExternalNativeSessionSummary[],
  nodeSessions: readonly SessionSummary[],
  adoptedNativeIds?: ReadonlySet<string>,
): ExternalNativeSessionSummary[] {
  const knownSessionIds = new Set(nodeSessions.map((s) => s.sessionId));
  return items.filter((item) => {
    if (adoptedNativeIds?.has(item.nativeSessionId)) {
      return false;
    }
    if (item.registeredSessionId && knownSessionIds.has(item.registeredSessionId)) {
      return false;
    }
    return true;
  });
}

/** 归并单驱动外部查询成功响应（若请求序号已过期则返回原状态，防止乱序覆盖）。 */
export function applyExternalQuerySuccess(
  current: DirectoryExternalBrowserState,
  responseToken: number,
  incoming: readonly ExternalNativeSessionSummary[],
  nextCursor: string | null | undefined,
  append: boolean,
): DirectoryExternalBrowserState {
  if (current.requestToken !== responseToken) {
    return current;
  }
  return {
    ...current,
    loading: false,
    loadingMore: false,
    unsupportedMessage: null,
    errorMessage: null,
    items: mergeExternalSessionPage(current.items, incoming, append),
    nextCursor: nextCursor ?? null,
  };
}

/** 归并单驱动外部查询异常响应（若请求序号已过期则返回原状态，防止乱序覆盖）。 */
export function applyExternalQueryError(
  current: DirectoryExternalBrowserState,
  responseToken: number,
  harnessId: string,
  unsupported: boolean,
  message: string,
): DirectoryExternalBrowserState {
  if (current.requestToken !== responseToken) {
    return current;
  }
  if (unsupported) {
    return {
      ...current,
      loading: false,
      loadingMore: false,
      unsupportedMessage: `${formatCanonicalHarnessName(harnessId)} 当前暂不支持枚举外部历史会话（${message}）。`,
      errorMessage: null,
      items: [],
      nextCursor: null,
    };
  }
  return {
    ...current,
    loading: false,
    loadingMore: false,
    errorMessage: message || "读取外部历史会话失败",
  };
}

/** 判断指定环境节点当前是否允许浏览外部原生历史会话（需在线且具备会话读权限）。 */
export function canBrowseDirectoryExternalSessions(
  connected: boolean,
  grantedScope: AccessScope,
): boolean {
  return connected && canReadSessions(grantedScope);
}

/** 解析无法浏览目录外部历史会话的用户友好禁用原因；可用时返回 `null`。 */
export function resolveDirectoryExternalDisabledReason(
  connected: boolean,
  grantedScope: AccessScope,
): string | null {
  if (!connected) {
    return "节点离线，暂无法浏览外部历史会话";
  }
  if (!canReadSessions(grantedScope)) {
    return "当前授权无会话读取权限";
  }
  return null;
}

/** 裁剪上下文菜单坐标，保证弹层完整落在当前视口内。 */
export function clampContextMenuPosition(
  rawX: number,
  rawY: number,
  viewportWidth: number,
  viewportHeight: number,
  menuWidth = 188,
  menuHeight = 180,
): { readonly x: number; readonly y: number } {
  const maxX = Math.max(8, viewportWidth - menuWidth - 8);
  const maxY = Math.max(8, viewportHeight - menuHeight - 8);
  return {
    x: Math.max(8, Math.min(rawX, maxX)),
    y: Math.max(8, Math.min(rawY, maxY)),
  };
}
