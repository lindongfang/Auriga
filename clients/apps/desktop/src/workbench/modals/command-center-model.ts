/**
 * F-07 `⌘K` 全局命令中心纯逻辑模型与检索/键盘导航辅助。
 *
 * 严格零 DOM / 零 `@tauri-apps/*` 耦合，供 `CommandCenterModal` 与 Vitest 单测共用。
 */

import type {
  AccessScope,
  SessionSummary,
  WorkspaceFileChangeKind,
} from "@auriga/contract-client";
import type { IconName } from "../../components/ui/icon-paths.js";
import {
  formatShortcutHint,
  type CanonicalThemeScheme,
  type DesktopPlatformTag,
} from "../../styles/theme.js";
import type {
  SidebarNodeScope,
  SidebarStatusFilter,
  WorkbenchPreferredViewMode,
  WorkbenchSidebarViewMode,
} from "../workbench-store.js";
import {
  CHAT_DISPLAY_DENSITIES,
  SETTINGS_TABS,
  resolveSettingsCapabilities,
  type ChatDisplayDensity,
  type SettingsTabId,
} from "../settings/settings-helpers.js";

/** 命令中心兼容的工作区文件描述（兼容扩展 `isBinary` 标记与扩展名兜底）。 */
export interface CommandCenterWorkspaceFile {
  readonly path: string;
  readonly changeKind?: WorkspaceFileChangeKind | null | undefined;
  readonly additions?: number | undefined;
  readonly deletions?: number | undefined;
  readonly isBinary?: boolean | null | undefined;
}

export type WorkspaceOpenViewMode = "source" | "split";

export type CommandCenterAction =
  | {
      readonly kind: "new_session";
    }
  | {
      readonly kind: "fork_session";
    }
  | {
      readonly kind: "review_session";
    }
  | {
      readonly kind: "toggle_right_panel";
    }
  | {
      readonly kind: "jump_session";
      readonly nodeId: string;
      readonly sessionId: string;
      readonly archived: boolean;
      readonly autoSwitchToArchived: boolean;
    }
  | {
      readonly kind: "open_workspace_file";
      readonly path: string;
      readonly openMode: WorkspaceOpenViewMode;
    }
  | {
      readonly kind: "set_theme";
      readonly theme: CanonicalThemeScheme;
    }
  | {
      readonly kind: "set_density";
      readonly density: ChatDisplayDensity;
    }
  | {
      readonly kind: "open_settings";
      readonly tab: SettingsTabId;
    };

export interface CommandCenterItem {
  readonly id: string;
  readonly category: "action" | "session" | "workspace_file" | "theme" | "density";
  readonly icon: IconName;
  readonly title: string;
  readonly subtitle: string;
  readonly action: CommandCenterAction;
}

/** 命令中心多节点会话条目（按所在节点分组绑定 `SessionSummary`）。 */
export interface CommandCenterSessionEntry {
  readonly nodeId: string;
  readonly nodeLabel?: string | undefined;
  readonly summary: SessionSummary;
}

export interface BuildCommandCenterItemsInput {
  readonly grantedScope: AccessScope;
  readonly sessions: readonly CommandCenterSessionEntry[];
  readonly workspaceFiles: readonly CommandCenterWorkspaceFile[];
  readonly nodeLabelsById?: Readonly<Record<string, string>> | undefined;
  readonly canCreateSession?: boolean | undefined;
  readonly canForkActiveSession?: boolean | undefined;
  readonly canReviewActiveSession?: boolean | undefined;
  readonly reviewActiveSessionHint?: string | undefined;
  readonly canToggleRightPanel?: boolean | undefined;
  readonly platform?: DesktopPlatformTag | undefined;
}

const BINARY_EXTENSION_RE =
  /\.(png|jpe?g|gif|webp|ico|bmp|tiff?|pdf|zip|gz|tar|7z|rar|exe|dll|so|dylib|bin|wasm|ttf|otf|woff2?|mp3|mp4|wav|mov|sqlite|db|auribak)$/i;

/** 判定工作区文件是否属于二进制文件（显式 `isBinary` 标记优先，其次常见二进制扩展名）。 */
export function isBinaryWorkspaceFile(file: CommandCenterWorkspaceFile): boolean {
  if (file.isBinary === true) {
    return true;
  }
  if (file.isBinary === false) {
    return false;
  }
  return BINARY_EXTENSION_RE.test(file.path.trim());
}

/** 构造命令中心候选项列表：受四级 `AccessScope` 裁剪、跳过二进制源码、已删文件直达 `split`。 */
export function buildCommandCenterItems(
  input: BuildCommandCenterItemsInput,
): readonly CommandCenterItem[] {
  const caps = resolveSettingsCapabilities(input.grantedScope);
  const items: CommandCenterItem[] = [];
  const platformTag = input.platform ?? "tauri-macos";

  const canCreateSession =
    caps.canAccessSessions &&
    (input.canCreateSession ??
      (input.grantedScope === "local_owner" || input.grantedScope === "remote_client"));

  if (canCreateSession) {
    items.push({
      id: "act:new",
      category: "action",
      icon: "plus",
      title: "新建项目会话",
      subtitle: "选择环境节点、项目目录与分支",
      action: { kind: "new_session" },
    });
  }

  if (caps.canAccessSessions && input.canForkActiveSession === true) {
    items.push({
      id: "act:fork",
      category: "action",
      icon: "git-fork",
      title: "Fork 新 Worktree 会话",
      subtitle: "基于当前选中会话创建独立工作目录",
      action: { kind: "fork_session" },
    });
  }

  const canWriteScope =
    input.grantedScope === "local_owner" || input.grantedScope === "remote_client";

  if (caps.canAccessSessions && canWriteScope && input.canReviewActiveSession === true) {
    items.push({
      id: "act:review",
      category: "action",
      icon: "file-diff",
      title: "启动代码审查（Code Review）",
      subtitle:
        input.reviewActiveSessionHint?.trim() ||
        "选择未提交变更、基准分支、指定提交或自定义指令发起原生内联审查",
      action: { kind: "review_session" },
    });
  }

  if (caps.canAccessSessions && input.canToggleRightPanel !== false) {
    items.push({
      id: "act:toggle-right",
      category: "action",
      icon: "panel-right",
      title: "切换右侧文件与子 Agent 面板",
      subtitle: `快捷键 ${formatShortcutHint(platformTag, "J")}`,
      action: { kind: "toggle_right_panel" },
    });
  }

  for (const tab of SETTINGS_TABS) {
    if (!caps.visibleTabs.includes(tab.id)) {
      continue;
    }
    const icon: IconName =
      tab.id === "environments"
        ? "server"
        : tab.id === "harnesses"
          ? "layers"
          : tab.id === "policy"
            ? "shield-check"
            : tab.id === "appearance"
              ? "sparkles"
              : tab.id === "shortcuts"
                ? "terminal"
                : "stethoscope";
    items.push({
      id: `settings:${tab.id}`,
      category: "action",
      icon,
      title: `打开设置：${tab.label}`,
      subtitle: `${tab.group} · 设置中心`,
      action: { kind: "open_settings", tab: tab.id },
    });
  }

  if (caps.canAccessSessions) {
    for (const entry of input.sessions) {
      const session = entry.summary;
      const nodeLabel =
        entry.nodeLabel ?? input.nodeLabelsById?.[entry.nodeId] ?? entry.nodeId;
      const titleText = session.title?.trim() || session.sessionId;
      const branchText = session.gitBranch?.trim();
      const subtitleParts = [
        `[${nodeLabel}] ${session.workspacePath}`,
        ...(branchText ? [branchText] : []),
        session.harnessId,
      ];
      items.push({
        id: `session:${entry.nodeId}:${session.sessionId}`,
        category: "session",
        icon: session.archived ? "archive" : "file-text",
        title: session.archived ? `[已归档] ${titleText}` : titleText,
        subtitle: subtitleParts.join(" · "),
        action: {
          kind: "jump_session",
          nodeId: entry.nodeId,
          sessionId: session.sessionId,
          archived: session.archived,
          autoSwitchToArchived: session.archived,
        },
      });
    }

    for (const file of input.workspaceFiles) {
      if (isBinaryWorkspaceFile(file)) {
        continue;
      }
      const isDeleted = file.changeKind === "deleted";
      const fileName = file.path.split(/[\\/]/).pop() || file.path;
      items.push({
        id: `file:${file.path}`,
        category: "workspace_file",
        icon: isDeleted ? "file-minus-2" : "file-code-2",
        title: isDeleted ? `对比查看已删文件：${fileName}` : `查看工作区源码：${fileName}`,
        subtitle: `${file.path}${isDeleted ? " · Split 对比视图" : " · 源码视图"}`,
        action: {
          kind: "open_workspace_file",
          path: file.path,
          openMode: isDeleted ? "split" : "source",
        },
      });
    }
  }

  const themeOptions: ReadonlyArray<{
    readonly id: CanonicalThemeScheme;
    readonly icon: IconName;
    readonly title: string;
    readonly subtitle: string;
  }> = [
    { id: "obsidian", icon: "sparkles", title: "切换主题：Obsidian 深空黑", subtitle: "默认深色高对比画布" },
    { id: "slate", icon: "layers", title: "切换主题：Slate 深海蓝灰", subtitle: "深海蓝灰沉浸夜间画布" },
    { id: "daylight", icon: "eye", title: "切换主题：Daylight 日间白", subtitle: "浅色高对比日间画布" },
  ];
  for (const themeOpt of themeOptions) {
    items.push({
      id: `theme:${themeOpt.id}`,
      category: "theme",
      icon: themeOpt.icon,
      title: themeOpt.title,
      subtitle: themeOpt.subtitle,
      action: { kind: "set_theme", theme: themeOpt.id },
    });
  }

  for (const densityOpt of CHAT_DISPLAY_DENSITIES) {
    const isZen = densityOpt.id === "zen";
    items.push({
      id: `density:${densityOpt.id}`,
      category: "density",
      icon: densityOpt.icon,
      title: isZen
        ? "切换极简对话模式（专注 Zen）"
        : `切换对话展示模式：${densityOpt.label}（${densityOpt.shortLabel}）`,
      subtitle: densityOpt.description,
      action: { kind: "set_density", density: densityOpt.id },
    });
  }

  return items;
}

export interface ResolveJumpSidebarFilterInput {
  readonly currentStatusFilter: SidebarStatusFilter;
  readonly currentNodeScope: SidebarNodeScope;
  readonly targetNodeId: string;
  readonly targetArchived: boolean;
}

export interface ResolvedJumpSidebarFilter {
  readonly statusFilter: SidebarStatusFilter;
  readonly nodeScope: SidebarNodeScope;
  readonly changed: boolean;
}

/**
 * 经 `⌘K` 跨会话跳转时同步左栏筛选器：
 * - 目标会话已归档时切入 `archived`；目标非归档且当前处于 `archived` 时切回 `all`；
 * - 左栏锁定其他单节点筛选时自动放宽为 `all`，保证跳转后在左栏树中可见。
 */
export function resolveJumpSessionSidebarFilter(
  input: ResolveJumpSidebarFilterInput,
): ResolvedJumpSidebarFilter {
  let statusFilter = input.currentStatusFilter;
  let nodeScope = input.currentNodeScope;

  if (input.targetArchived) {
    statusFilter = "archived";
  } else if (input.currentStatusFilter === "archived") {
    statusFilter = "all";
  }

  if (input.currentNodeScope !== "all" && input.currentNodeScope !== input.targetNodeId) {
    nodeScope = "all";
  }

  return {
    statusFilter,
    nodeScope,
    changed:
      statusFilter !== input.currentStatusFilter ||
      nodeScope !== input.currentNodeScope,
  };
}

/**
 * 经 `⌘K` 跨会话跳转时计算目标侧栏活动视图模式：
 * - 跳转 `[已归档]` 会话自动切入 Activity Bar 归档箱视图（`"archived"`）；
 * - 从归档箱跳回常规活跃会话时恢复用户偏好的 `"hierarchy"` 或 `"priority"` 视图。
 */
export function resolveJumpSessionViewMode(input: {
  readonly currentViewMode: WorkbenchSidebarViewMode;
  readonly preferredActiveViewMode: WorkbenchPreferredViewMode;
  readonly targetArchived: boolean;
}): WorkbenchSidebarViewMode {
  if (input.targetArchived) {
    return "archived";
  }
  if (input.currentViewMode === "archived") {
    return input.preferredActiveViewMode;
  }
  return input.currentViewMode;
}

/** 按关键字实时过滤命令条目（大小写不敏感匹配标题与副标题）。 */
export function filterCommandCenterItems(
  items: readonly CommandCenterItem[],
  query: string,
): readonly CommandCenterItem[] {
  const q = query.trim().toLowerCase();
  if (!q) {
    return items;
  }
  return items.filter(
    (item) =>
      item.title.toLowerCase().includes(q) ||
      item.subtitle.toLowerCase().includes(q),
  );
}

/** 计算上下键盘导航的环形索引。 */
export function stepCommandSelection(
  currentIndex: number,
  delta: number,
  total: number,
): number {
  if (total <= 0) {
    return 0;
  }
  const normalized = ((currentIndex + delta) % total + total) % total;
  return normalized;
}
