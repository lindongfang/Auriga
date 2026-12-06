/**
 * 新建会话、Fork 分叉、重命名与归档/硬删除四类受控模态框的纯逻辑模型（零 DOM 依赖）。
 */

import type { SessionSummary } from "@auriga/contract-client";
import {
  extractPathBasename,
  normalizeDirectoryPath,
} from "../sidebar/sidebar-model.js";

/** 工作区预设芯片项（仅来源于调用方预设与当前节点已知会话目录，严禁目录遍历）。 */
export interface WorkspacePresetChip {
  readonly path: string;
  readonly label: string;
}

/** 收集当前节点下可用的常用工作区预设芯片并按规范化路径去重。 */
export function collectWorkspacePresetsForNode(
  nodeSessions: readonly SessionSummary[],
  configuredPresets: readonly string[] = [],
): WorkspacePresetChip[] {
  const seen = new Set<string>();
  const chips: WorkspacePresetChip[] = [];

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
    chips.push({
      path: trimmed,
      label: extractPathBasename(trimmed) || trimmed,
    });
  };

  for (const preset of configuredPresets) {
    pushPath(preset);
  }
  for (const session of nodeSessions) {
    pushPath(session.workspacePath);
  }
  return chips;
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
      .replace(/[^a-z0-9-]+/g, "") || "codex";

  const rawBase = sourceBranchOrDir.trim() || extractPathBasename(sourceBranchOrDir) || "work";
  let slug = rawBase
    .replace(/^(feat|fix|chore|refactor|docs|test|fork|wt|relay)\//i, "")
    .replace(/-(codex|agy|pi)-f\d+$/i, "")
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
