/**
 * 新建会话、Fork 分叉、重命名与归档/硬删除四类受控模态框的纯逻辑模型（零 DOM 依赖）。
 */

import type {
  HarnessCapabilities,
  HarnessPermissionModeWire,
  HarnessRuntimeConfigItem,
  SessionSummary,
} from "@auriga/contract-client";
import {
  extractPathBasename,
  normalizeDirectoryPath,
} from "../sidebar/sidebar-model.js";
import { canWriteSessions, type WorkbenchNodeEntry } from "../workbench-store.js";

/**
 * 按连接授予权限过滤可用于新建会话的运行环境节点（保留在线与离线可写节点，过滤只读哨兵或无写权限节点）。
 */
export function filterWritableNewSessionNodes(
  nodeOrder: readonly string[],
  nodesById: Readonly<Record<string, WorkbenchNodeEntry>>,
): WorkbenchNodeEntry[] {
  const writable: WorkbenchNodeEntry[] = [];
  for (const nid of nodeOrder) {
    const node = nodesById[nid];
    if (node && canWriteSessions(node.grantedScope)) {
      writable.push(node);
    }
  }
  return writable;
}

/**
 * 在已过滤的可写节点列表中确定新建会话弹窗初始选中的节点标识：
 * 优先命中传入的 `initialNodeId`，否则选择首个在线可写节点，再回退首个可写节点。
 */
export function resolvePreferredNewSessionNodeId(
  writableNodes: readonly WorkbenchNodeEntry[],
  initialNodeId?: string | null,
): string {
  const trimmedInitial = initialNodeId?.trim();
  if (trimmedInitial && writableNodes.some((n) => n.nodeId === trimmedInitial)) {
    return trimmedInitial;
  }
  return (
    writableNodes.find((n) => n.connected)?.nodeId ??
    writableNodes[0]?.nodeId ??
    ""
  );
}

/** 收集当前节点已知工作区路径（最近工作区优先，按规范化路径去重），用于默认预填与切换节点判定。 */
export function collectKnownWorkspacesForNode(
  nodeSessions: readonly SessionSummary[],
  recentWorkspaces: readonly string[] = [],
): string[] {
  const seen = new Set<string>();
  const paths: string[] = [];

  const pushPath = (rawPath: string) => {
    const trimmed = rawPath.trim();
    if (!trimmed) {
      return;
    }
    const key = normalizeDirectoryPath(trimmed);
    if (seen.has(key)) {
      return;
    }
    seen.add(key);
    paths.push(trimmed);
  };

  for (const recent of recentWorkspaces) {
    pushPath(recent);
  }
  for (const session of nodeSessions) {
    pushPath(session.workspacePath);
  }
  return paths;
}

export interface ResolveWorkspacePathOnNodeSwitchInput {
  readonly currentPath: string;
  readonly previousNodeKnownPaths: readonly string[];
  readonly previousNodeInitialPath?: string | null | undefined;
  readonly nextNodeKnownPaths: readonly string[];
}

/**
 * 新建会话弹窗切换目标运行节点时决定工作区路径：
 * - 若当前路径为空、命中旧节点已知目录或等于旧节点初始带入路径，自动切换为目标节点首条近期/已知路径或清空；
 * - 若为用户手动输入的非旧节点专属自定义路径，则保留不误清空。
 */
export function resolveWorkspacePathOnNodeSwitch(
  input: ResolveWorkspacePathOnNodeSwitchInput,
): string {
  const trimmed = input.currentPath.trim();
  const nextDefault = input.nextNodeKnownPaths[0] ?? "";
  if (!trimmed) {
    return nextDefault;
  }
  const currentKey = normalizeDirectoryPath(trimmed);
  const matchesPrevKnown = input.previousNodeKnownPaths.some(
    (path) => normalizeDirectoryPath(path) === currentKey,
  );
  const prevInit = input.previousNodeInitialPath?.trim();
  const matchesPrevInitial = Boolean(
    prevInit && normalizeDirectoryPath(prevInit) === currentKey,
  );
  if (matchesPrevKnown || matchesPrevInitial) {
    return nextDefault;
  }
  return input.currentPath;
}

/** 按目标节点解析出的可用 Harness 驱动条目及其能力声明。 */
export interface ResolvedNodeHarnessOption {
  readonly harnessId: string;
  readonly displayName?: string | null | undefined;
  readonly capabilities: HarnessCapabilities | null;
}

/** 按目标节点隔离解析后的可用 Harness 驱动列表与默认选中结果。 */
export interface NodeHarnessResolution {
  /** 目标节点当前已启用（可用于新建会话）的驱动列表，按规范顺序排列。 */
  readonly options: readonly ResolvedNodeHarnessOption[];
  /** 是否存在该节点的权威配置且全部驱动均为 `enabled === false`。 */
  readonly allDisabled: boolean;
  /** 推荐默认选中的驱动（优先保留合法当前项，其次顺延首个启用项，全禁用为 `null`）。 */
  readonly defaultHarnessId: string | null;
}

/**
 * 严格按目标 `nodeId` 隔离解析指定驱动的 `HarnessCapabilities`（严禁跨节点回退）：
 * 优先读取该节点 `harnessConfigsByNode[nodeId]`，其次回退到该节点既有会话的 `capabilities`。
 */
export function resolveCapabilitiesForNodeHarness(
  nodeId: string,
  harnessId: string,
  node: WorkbenchNodeEntry | null | undefined,
  harnessConfigsByNode?: Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>> | undefined,
): HarnessCapabilities | null {
  const normalizedId = harnessId.trim();
  if (!nodeId || !normalizedId) {
    return null;
  }
  const nodeConfigs = harnessConfigsByNode?.[nodeId];
  if (nodeConfigs) {
    const matchedCfg = nodeConfigs.find((item) => item.harnessId === normalizedId);
    if (matchedCfg) {
      return matchedCfg.capabilities;
    }
  }
  const nodeSessionCaps = node?.sessions.find(
    (s) => s.harnessId === normalizedId && s.capabilities,
  )?.capabilities;
  return nodeSessionCaps ?? null;
}

/**
 * 严格按目标 `nodeId` 隔离读取该节点指定 Harness 已配置的默认权限模式标识（严禁跨节点回退）。
 */
export function resolveConfiguredDefaultPermissionModeForNodeHarness(
  nodeId: string,
  harnessId: string,
  harnessConfigsByNode?: Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>> | undefined,
): string | null {
  const normalizedId = harnessId.trim();
  if (!nodeId || !normalizedId) {
    return null;
  }
  const matchedCfg = harnessConfigsByNode?.[nodeId]?.find(
    (item) => item.harnessId === normalizedId,
  );
  const configured = matchedCfg?.defaultPermissionMode?.trim();
  return configured || null;
}

/**
 * 解析新建会话弹窗中模型下拉框的默认展示/选中项：
 * 优先使用驱动真实声明的 `defaultModel`（命中候选集），否则回退候选集首项。
 */
export function resolveInitialSessionModel(
  capabilities: HarnessCapabilities | null | undefined,
): string | null {
  const models = capabilities?.models ?? [];
  if (models.length === 0) {
    return null;
  }
  const defaultModel = capabilities?.defaultModel?.trim();
  if (defaultModel && models.includes(defaultModel)) {
    return defaultModel;
  }
  return models[0] ?? null;
}

/**
 * 解析提交 `session_create` 时的 `model` 参数：
 * - 用户未手动切换模型，或切回驱动默认模型 `defaultModel` 时，下发 `null` 沿用本机默认配置；
 * - 仅当用户显式改选其他模型时下发具体模型标识。
 */
export function resolveSubmittedSessionModel(input: {
  readonly availableModels: readonly string[];
  readonly defaultModel: string | null | undefined;
  readonly selectedModel: string | null;
  readonly userModifiedModel: boolean;
}): string | null {
  if (input.availableModels.length === 0 || !input.selectedModel) {
    return null;
  }
  if (!input.userModifiedModel) {
    return null;
  }
  const normalizedDefault = input.defaultModel?.trim() || null;
  if (normalizedDefault && input.selectedModel === normalizedDefault) {
    return null;
  }
  return input.selectedModel;
}

/**
 * 解析提交 `session_create` 时的 `permissionMode` 参数：
 * - 驱动未声明候选权限模式，或所选模式无效时返回 `null`；
 * - 选中项等于驱动底层原生默认模式 `driverDefaultPermissionMode` 时返回 `null` 沿用底层原生配置；
 * - 用户未手动改动时，仅当存在不同于原生默认的已保存设置覆写 `configuredDefaultPermissionMode` 且选中该值时透传之，其余情况返回 `null`；
 * - 用户显式改选非原生默认项时透传 `selectedPermissionMode`。
 */
export function resolveSubmittedSessionPermissionMode(input: {
  readonly availablePermissionModes: readonly HarnessPermissionModeWire[];
  readonly driverDefaultPermissionMode: string | null | undefined;
  readonly configuredDefaultPermissionMode: string | null | undefined;
  readonly selectedPermissionMode: string | null;
  readonly userModifiedPermissionMode: boolean;
}): string | null {
  const selected = input.selectedPermissionMode?.trim() || null;
  if (
    input.availablePermissionModes.length === 0 ||
    !selected ||
    !input.availablePermissionModes.some((m) => m.id === selected)
  ) {
    return null;
  }
  const driverDefault = input.driverDefaultPermissionMode?.trim() || null;
  if (driverDefault && selected === driverDefault) {
    return null;
  }
  if (!input.userModifiedPermissionMode) {
    const configuredDefault = input.configuredDefaultPermissionMode?.trim() || null;
    if (configuredDefault && selected === configuredDefault) {
      return configuredDefault;
    }
    return null;
  }
  return selected;
}

/**
 * 严格按目标 `nodeId` 隔离解析当前节点可用于新建/分叉会话的 Harness 驱动选项列表：
 * - 统一按 `harnessConfigsByNode?.[nodeId]` 动态解析已启用驱动（含自定义声明式驱动）；
 * - 若过滤后为空或目标节点尚未集成任何驱动，标记 `allDisabled: true` 且 `defaultHarnessId: null`，不再回退硬编码三驱动名单。
 */
export function resolveNodeHarnessOptions(
  nodeId: string,
  _node: WorkbenchNodeEntry | null | undefined,
  harnessConfigsByNode?: Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>> | undefined,
  preferredHarnessId?: string | null | undefined,
): NodeHarnessResolution {
  const nodeConfigs = nodeId ? harnessConfigsByNode?.[nodeId] : undefined;
  const options: ResolvedNodeHarnessOption[] =
    nodeConfigs && nodeConfigs.length > 0
      ? nodeConfigs
          .filter((cfg) => cfg.enabled)
          .map((cfg) => ({
            harnessId: cfg.harnessId,
            displayName: cfg.displayName ?? null,
            capabilities: cfg.capabilities,
          }))
      : [];

  const allDisabled = options.length === 0;
  const preferred = preferredHarnessId?.trim();
  const defaultHarnessId =
    (preferred && options.some((opt) => opt.harnessId === preferred) ? preferred : null) ??
    options[0]?.harnessId ??
    null;

  return {
    options,
    allDisabled,
    defaultHarnessId,
  };
}

/** Fork 执行模式：外部预览锁定 / 同驱动原生分叉 / 异构或不支持时独立 Worktree 新建空白会话。 */
export type ForkExecutionMode =
  | "locked_external_preview"
  | "native_fork"
  | "fresh_worktree_fallback";

export interface ForkModeResolution {
  readonly mode: ForkExecutionMode;
  readonly sameHarness: boolean;
  readonly reason: string;
}

/**
 * 根据源会话及目标 Harness 能力精确判定 Fork 执行路径。
 */
export function resolveForkExecutionMode(
  source: SessionSummary | null | undefined,
  targetHarnessId: string,
  options?: { readonly isExternalPreview?: boolean | undefined },
): ForkModeResolution {
  if (!source || options?.isExternalPreview) {
    return {
      mode: "locked_external_preview",
      sameHarness: false,
      reason: "外部原生历史仅处于只读预览，请先「登记并接管」转为正式会话后再创建分叉。",
    };
  }

  const sameHarness =
    source.harnessId.trim().toLowerCase() === targetHarnessId.trim().toLowerCase();

  if (sameHarness && source.capabilities.supportsFork) {
    return {
      mode: "native_fork",
      sameHarness: true,
      reason: "同驱动无损分叉：将在新建独立 Worktree 中完整延续当前历史上下文。",
    };
  }

  if (!sameHarness) {
    return {
      mode: "fresh_worktree_fallback",
      sameHarness: false,
      reason:
        "跨驱动降级保护：异构 Harness 不共享底层原生会话与缓存，将在新建独立 Worktree 中启动全新空白会话。",
    };
  }

  return {
    mode: "fresh_worktree_fallback",
    sameHarness: true,
    reason: "当前驱动暂不支持继承历史上下文，将在新建独立 Worktree 中启动全新空白会话。",
  };
}

/**
 * 按规则生成分叉隔离分支建议：`fork/<原分支语义>-<harness>-f<序号>`，并自动避开已有分支重名。
 */
export function suggestForkBranchName(
  sourceBranchOrDir: string,
  harnessId: string,
  existingBranches: readonly string[],
): string {
  const prov =
    harnessId
      .trim()
      .split(":")[0]
      ?.toLowerCase()
      .replace(/[^a-z0-9-]+/g, "") || "agent";

  const rawBase = sourceBranchOrDir.trim() || extractPathBasename(sourceBranchOrDir) || "work";
  const withoutPrefix = rawBase.replace(
    /^(feat|fix|chore|refactor|docs|test|fork|wt|relay)\//i,
    "",
  );
  const isAlreadyForkBranch = /^fork\//i.test(rawBase);
  const escapedProv = prov.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  let slug = withoutPrefix
    .replace(new RegExp(`-${escapedProv}-f\\d+$`, "i"), "")
    .replace(/-agent-f\d+$/i, "")
    .replace(isAlreadyForkBranch ? /-[a-z0-9]+-f\d+$/i : /-f\d+$/i, "")
    .replace(/-f\d+$/i, "")
    .replace(/[^a-zA-Z0-9._-]+/g, "-")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "")
    .toLowerCase();

  if (slug.length > 26) {
    slug = slug.slice(0, 26).replace(/-$/g, "");
  }
  if (!slug) {
    slug = "work";
  }

  const existingSet = new Set(
    existingBranches.map((b) => b.trim().toLowerCase()).filter(Boolean),
  );
  let seq = 1;
  let candidate = `fork/${slug}-${prov}-f${seq}`;
  while (existingSet.has(candidate.toLowerCase()) && seq < 99) {
    seq += 1;
    candidate = `fork/${slug}-${prov}-f${seq}`;
  }
  return candidate;
}

export interface BranchValidationResult {
  readonly valid: boolean;
  readonly error: string | null;
}

/**
 * 校验 Git 分支名合法性及同节点同目录重名拦截（大小写不敏感）。
 */
export function validateForkBranchName(
  rawBranch: string,
  existingBranches: readonly string[],
): BranchValidationResult {
  const branch = rawBranch.trim();
  if (!branch) {
    return { valid: false, error: "请输入隔离分支名称" };
  }
  if (
    /\s/.test(branch) ||
    branch.includes("..") ||
    branch.includes("//") ||
    branch.includes("\\") ||
    /[~^:?*[\]@{]/.test(branch) ||
    branch.startsWith("/") ||
    branch.endsWith("/") ||
    branch.startsWith(".") ||
    branch.endsWith(".") ||
    branch.endsWith(".lock")
  ) {
    return {
      valid: false,
      error: "分支名称包含非法 Git 引用字符或格式（禁止空格、..、~、^、:、\\ 或 .lock 结尾）",
    };
  }
  const lowered = branch.toLowerCase();
  if (existingBranches.some((existing) => existing.trim().toLowerCase() === lowered)) {
    return {
      valid: false,
      error: `分支 "${branch}" 在当前项目目录已存在，请更换分支名以免 Worktree 冲突`,
    };
  }
  return { valid: true, error: null };
}

/** 根据项目路径与分支名推导可读的独立 Worktree 隔离预览路径（兼容 Windows `\` 与 POSIX `/`）。 */
export function formatForkWorktreePreviewPath(
  workspacePath: string,
  branchName: string,
): string {
  const isWindowsStyle =
    /^[a-zA-Z]:/.test(workspacePath.trim()) ||
    (workspacePath.includes("\\") && !workspacePath.includes("/"));
  const cleanedDir = workspacePath.trim().replace(/[\\/]+$/, "") || "~/projects/Auriga";
  const folderSlug =
    branchName
      .trim()
      .replace(/^fork\//i, "")
      .replace(/[^a-zA-Z0-9._-]+/g, "-")
      .replace(/-+/g, "-")
      .replace(/^-|-$/g, "") || "worktree";
  const sep = isWindowsStyle ? "\\" : "/";
  return `${cleanedDir}.wt${sep}${folderSlug}`;
}

/** 生成派生会话默认标题。 */
export function buildDefaultForkTitle(
  sourceTitle: string | null | undefined,
  sourceHarnessId: string,
  targetHarnessId: string,
  targetHarnessLabel: string,
): string {
  const base = (sourceTitle?.trim() || "会话")
    .replace(/\s*\((Fork|fork|[^)]*接力)\)\s*$/g, "")
    .trim();
  const same =
    sourceHarnessId.trim().toLowerCase() === targetHarnessId.trim().toLowerCase();
  return same ? `${base} (Fork)` : `${base} (${targetHarnessLabel})`;
}
