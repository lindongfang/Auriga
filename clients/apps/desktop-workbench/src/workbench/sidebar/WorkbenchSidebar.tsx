/**
 * 左侧「环境节点 -> 项目目录 -> 会话列表」三级可折叠导航树（`WorkbenchSidebar`）。
 *
 * 严格遵守 Wave 2 目录边界与单向导入规范：
 * - 零修改 `workbench-store.ts` 与 `DesktopWorkbenchApp.tsx`；
 * - 会话行仅呈现状态圆点、标题、绑定分支与单色驱动图标（绝不渲染代码增删行数噪音）；
 * - 外部会话按需单驱动懒加载，零自动扫描。
 */

import { For, Show, createMemo, createSignal } from "solid-js";
import type {
  ExternalNativeSessionSummary,
  ExternalSessionsListResult,
  HarnessRuntimeConfigItem,
  SessionSummary,
  SessionTimelineState,
} from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import { useShellLayout } from "../layout/layout-context.js";
import {
  canReadSessions,
  canWriteSessions,
  type ExternalPreviewThreadState,
  type SidebarNodeScope,
  type SidebarStatusFilter,
  type ThreadLifecycleStatus,
  type WorkbenchNodeEntry,
} from "../workbench-store.js";
import {
  DirectoryContextMenu,
  type DirectoryContextMenuTarget,
} from "./DirectoryContextMenu.js";
import { DirectoryExternalSessions } from "./DirectoryExternalSessions.js";
import {
  SessionContextMenu,
  type SessionContextMenuTarget,
} from "./SessionContextMenu.js";
import { SidebarHeader } from "./SidebarHeader.js";
import {
  applyExternalQueryError,
  applyExternalQuerySuccess,
  buildSidebarPriorityModel,
  buildSidebarTreeModel,
  canBrowseDirectoryExternalSessions,
  createClosedDirectoryExternalState,
  formatCanonicalHarnessName,
  makeDirectoryKey,
  resolveDirectoryExternalDisabledReason,
  resolveSidebarFooterAlert,
  shouldRenderSidebarNodeGroup,
  type DirectoryExternalBrowserState,
  type SidebarPrioritySectionId,
  type SidebarPrioritySessionItemView,
  type SidebarSessionItemView,
  type SidebarViewMode,
} from "./sidebar-model.js";

export interface WorkbenchSidebarProps {
  readonly nodeOrder: readonly string[];
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly activeNodeId: string;
  readonly selectedSessionId: string | null;
  readonly externalPreviewThread: ExternalPreviewThreadState | null;
  readonly timelinesByKey: Readonly<Record<string, SessionTimelineState>>;
  readonly statusFilter: SidebarStatusFilter;
  readonly nodeScope: SidebarNodeScope;
  readonly viewMode?: SidebarViewMode | undefined;
  readonly probingNodeIds?: ReadonlySet<string> | undefined;
  readonly enabledDriverCount?: number | undefined;
  readonly harnessConfigsByNode?:
    | Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>>
    | undefined;
  readonly adoptedNativeIds?: ReadonlySet<string> | undefined;
  readonly onSelectNodeScope: (scope: SidebarNodeScope) => void;
  readonly onSelectStatusFilter: (filter: SidebarStatusFilter) => void;
  readonly onSelectViewMode?: ((mode: SidebarViewMode) => void) | undefined;
  readonly onSelectSession: (nodeId: string, sessionId: string) => void;
  readonly onProbeNode: (nodeId: string) => void | Promise<void>;
  readonly onRequestNewSession: (presetNodeId?: string, presetDir?: string) => void;
  readonly onRequestRenameSession: (nodeId: string, session: SessionSummary) => void;
  readonly onRequestForkSession: (nodeId: string, session: SessionSummary) => void;
  readonly onRequestArchiveSession: (nodeId: string, session: SessionSummary) => void;
  readonly onRequestUnarchiveSession: (nodeId: string, session: SessionSummary) => void;
  readonly onRequestDeleteHardSession: (nodeId: string, session: SessionSummary) => void;
  readonly onListExternalSessions: (
    nodeId: string,
    workspacePath: string,
    harnessId: string,
    cursor: string | null,
  ) => Promise<ExternalSessionsListResult>;
  readonly onPreviewExternalSession: (
    nodeId: string,
    workspacePath: string,
    item: ExternalNativeSessionSummary,
  ) => void | Promise<void>;
  readonly onOpenSettings: () => void;
  readonly onOpenRemotePairing?: (() => void) | undefined;
}

function statusDotClass(status: ThreadLifecycleStatus): string {
  switch (status) {
    case "approval":
      return "aw-status-dot is-approval is-pulsing";
    case "question":
      return "aw-status-dot is-question is-pulsing";
    case "running":
      return "aw-status-dot is-running is-pulsing";
    case "idle":
      return "aw-status-dot is-idle";
    case "done":
      return "aw-status-dot is-done";
  }
}

function statusPillMeta(
  status: ThreadLifecycleStatus,
): { readonly label: string; readonly className: string } | null {
  switch (status) {
    case "approval":
      return { label: "待审批", className: "aw-thread-status-pill is-approval" };
    case "question":
      return { label: "待提问", className: "aw-thread-status-pill is-question" };
    case "running":
      return { label: "运行中", className: "aw-thread-status-pill is-running" };
    case "idle":
    case "done":
      return null;
  }
}

export function WorkbenchSidebar(props: WorkbenchSidebarProps) {
  const shellLayout = useShellLayout();
  const [collapsedNodes, setCollapsedNodes] = createSignal<Record<string, boolean>>({});
  const [collapsedDirs, setCollapsedDirs] = createSignal<Record<string, boolean>>({});
  const [collapsedPrioritySections, setCollapsedPrioritySections] = createSignal<
    Partial<Record<SidebarPrioritySectionId, boolean>>
  >({});
  const [pinnedDirs, setPinnedDirs] = createSignal<Record<string, boolean>>({});
  const [expandedDirMore, setExpandedDirMore] = createSignal<Record<string, boolean>>({});
  const [externalBrowsers, setExternalBrowsers] = createSignal<
    Record<string, DirectoryExternalBrowserState>
  >({});
  const externalTokenByDir = new Map<string, number>();
  const [contextMenuTarget, setContextMenuTarget] =
    createSignal<SessionContextMenuTarget | null>(null);
  const [dirContextMenuTarget, setDirContextMenuTarget] =
    createSignal<DirectoryContextMenuTarget | null>(null);
  const [externalModalTarget, setExternalModalTarget] = createSignal<{
    readonly nodeId: string;
    readonly dirKey: string;
    readonly workspacePath: string;
    readonly displayName: string;
    readonly defaultHarnessId: string;
  } | null>(null);

  const isUnsupportedExternalError = (err: unknown): boolean => {
    if (err && typeof err === "object" && "category" in err) {
      if ((err as { category?: unknown }).category === "capability_unsupported") {
        return true;
      }
    }
    const msg = err instanceof Error ? err.message : String(err);
    return /capability_unsupported|不支持|session\/list/i.test(msg);
  };

  const handleQueryExternalHarness = async (
    nodeId: string,
    dirKey: string,
    workspacePath: string,
    harnessId: string,
    cursor: string | null,
    append: boolean,
  ) => {
    const nextToken = (externalTokenByDir.get(dirKey) ?? 0) + 1;
    externalTokenByDir.set(dirKey, nextToken);

    setExternalBrowsers((prev) => {
      const current = prev[dirKey] ?? createClosedDirectoryExternalState(harnessId);
      return {
        ...prev,
        [dirKey]: {
          ...current,
          open: true,
          harnessId,
          loading: !append,
          loadingMore: append,
          unsupportedMessage: null,
          errorMessage: null,
          ...(append ? {} : { items: [], nextCursor: null }),
          requestToken: nextToken,
        },
      };
    });

    try {
      const result = await props.onListExternalSessions(
        nodeId,
        workspacePath,
        harnessId,
        cursor,
      );
      if (externalTokenByDir.get(dirKey) !== nextToken) {
        return;
      }
      setExternalBrowsers((prev) => {
        const current = prev[dirKey] ?? createClosedDirectoryExternalState(harnessId);
        return {
          ...prev,
          [dirKey]: applyExternalQuerySuccess(
            current,
            nextToken,
            result.sessions,
            result.nextCursor,
            append,
          ),
        };
      });
    } catch (err) {
      if (externalTokenByDir.get(dirKey) !== nextToken) {
        return;
      }
      const msg = err instanceof Error ? err.message : String(err);
      const unsupported = isUnsupportedExternalError(err);
      setExternalBrowsers((prev) => {
        const current = prev[dirKey] ?? createClosedDirectoryExternalState(harnessId);
        return {
          ...prev,
          [dirKey]: applyExternalQueryError(
            current,
            nextToken,
            harnessId,
            unsupported,
            msg,
          ),
        };
      });
    }
  };

  const handleCollapseExternalDir = (dirKey: string, defaultHarnessId: string) => {
    const nextToken = (externalTokenByDir.get(dirKey) ?? 0) + 1;
    externalTokenByDir.set(dirKey, nextToken);
    setExternalBrowsers((prev) => {
      const current = prev[dirKey] ?? createClosedDirectoryExternalState(defaultHarnessId);
      return {
        ...prev,
        [dirKey]: {
          ...current,
          open: false,
          loading: false,
          loadingMore: false,
          requestToken: nextToken,
        },
      };
    });
  };

  const effectiveViewMode = createMemo<SidebarViewMode>(() => {
    if (props.viewMode) {
      return props.viewMode;
    }
    return props.statusFilter === "archived" ? "archived" : "hierarchy";
  });

  const effectiveTreeStatusFilter = createMemo<SidebarStatusFilter>(() =>
    effectiveViewMode() === "archived" ? "archived" : props.statusFilter,
  );

  const treeModel = createMemo(() =>
    buildSidebarTreeModel({
      nodeOrder: props.nodeOrder,
      nodesById: props.nodesById,
      timelinesByKey: props.timelinesByKey,
      statusFilter: effectiveTreeStatusFilter(),
      nodeScope: props.nodeScope,
      collapsedNodes: collapsedNodes(),
      collapsedDirs: collapsedDirs(),
      pinnedDirs: pinnedDirs(),
      expandedDirMore: expandedDirMore(),
    }),
  );

  const priorityModel = createMemo(() =>
    buildSidebarPriorityModel({
      nodeOrder: props.nodeOrder,
      nodesById: props.nodesById,
      timelinesByKey: props.timelinesByKey,
      statusFilter: props.statusFilter,
      nodeScope: props.nodeScope,
      collapsedSections: collapsedPrioritySections(),
    }),
  );

  const headerCounts = createMemo(() =>
    effectiveViewMode() === "priority" ? priorityModel().counts : treeModel().counts,
  );

  const allDirectoriesCollapsed = createMemo(() => {
    if (effectiveViewMode() === "priority") {
      const sections = priorityModel().sections;
      return sections.length > 0 && sections.every((s) => s.collapsed);
    }
    const dirs = treeModel().nodes.flatMap((n) => n.directories);
    return dirs.length > 0 && dirs.every((d) => d.collapsed);
  });

  const showInlineModeSwitcher = createMemo(
    () =>
      props.onSelectViewMode !== undefined &&
      (!shellLayout.hasExternalActivityBar() || shellLayout.isNarrow()),
  );

  const canCreateAnySession = createMemo(() => {
    if (props.nodeOrder.length === 0) {
      return false;
    }
    const active = props.nodesById[props.activeNodeId];
    if (active) {
      return canWriteSessions(active.grantedScope);
    }
    return props.nodeOrder.some((nid) => {
      const n = props.nodesById[nid];
      return n ? canWriteSessions(n.grantedScope) : false;
    });
  });

  const footerAlert = createMemo(() =>
    resolveSidebarFooterAlert({
      nodeOrder: props.nodeOrder,
      nodesById: props.nodesById,
      harnessConfigsByNode: props.harnessConfigsByNode,
      fallbackEnabledDriverCount: props.enabledDriverCount,
    }),
  );

  const contextMenuCanWrite = createMemo(() => {
    const target = contextMenuTarget();
    if (!target) {
      return false;
    }
    const node = props.nodesById[target.nodeId];
    return node ? canWriteSessions(node.grantedScope) : false;
  });

  const dirContextMenuNode = createMemo(() => {
    const target = dirContextMenuTarget();
    return target ? props.nodesById[target.nodeId] ?? null : null;
  });

  const dirContextMenuConnected = createMemo(
    () => dirContextMenuNode()?.connected ?? false,
  );

  const dirContextMenuCanRead = createMemo(() => {
    const node = dirContextMenuNode();
    return node ? canReadSessions(node.grantedScope) : false;
  });

  const dirContextMenuCanWrite = createMemo(() => {
    const node = dirContextMenuNode();
    return node ? canWriteSessions(node.grantedScope) : false;
  });

  const dirContextMenuDisabledExternalReason = createMemo(() => {
    const node = dirContextMenuNode();
    if (!node) {
      return "节点信息不可用";
    }
    return resolveDirectoryExternalDisabledReason(
      node.connected,
      node.grantedScope,
    );
  });

  const externalModalNode = createMemo(() => {
    const target = externalModalTarget();
    return target ? props.nodesById[target.nodeId] ?? null : null;
  });

  const externalModalConnected = createMemo(
    () => externalModalNode()?.connected ?? false,
  );

  const externalModalCanRead = createMemo(() => {
    const node = externalModalNode();
    return node ? canReadSessions(node.grantedScope) : false;
  });

  const resolveExternalHarnessesForNode = (nodeId: string) => {
    const configs = nodeId ? (props.harnessConfigsByNode?.[nodeId] ?? []) : [];
    return configs
      .filter((cfg) => cfg.enabled)
      .map((cfg) => ({
        harnessId: cfg.harnessId,
        displayName: cfg.displayName ?? null,
        supportsExternalSessions: cfg.capabilities.supportsExternalSessions,
      }));
  };

  const handleOpenExternalModal = (target: {
    readonly nodeId: string;
    readonly dirKey: string;
    readonly workspacePath: string;
    readonly displayName: string;
    readonly defaultHarnessId: string;
  }) => {
    const node = props.nodesById[target.nodeId];
    if (
      !node ||
      !canBrowseDirectoryExternalSessions(node.connected, node.grantedScope)
    ) {
      return;
    }
    const available = resolveExternalHarnessesForNode(target.nodeId);
    if (available.length === 0) {
      setExternalModalTarget(target);
      return;
    }
    const existingBrowser = externalBrowsers()[target.dirKey];
    const harnessId =
      (existingBrowser && available.some((h) => h.harnessId === existingBrowser.harnessId)
        ? existingBrowser.harnessId
        : null) ??
      (target.defaultHarnessId && available.some((h) => h.harnessId === target.defaultHarnessId)
        ? target.defaultHarnessId
        : null) ??
      available[0]!.harnessId;
    setExternalModalTarget(target);
    void handleQueryExternalHarness(
      target.nodeId,
      target.dirKey,
      target.workspacePath,
      harnessId,
      null,
      false,
    );
  };

  const handleCloseExternalModal = () => {
    const target = externalModalTarget();
    if (target) {
      handleCollapseExternalDir(target.dirKey, target.defaultHarnessId);
    }
    setExternalModalTarget(null);
  };

  const handleToggleCollapseAll = () => {
    if (effectiveViewMode() === "priority") {
      const sections = priorityModel().sections;
      if (sections.length === 0) {
        return;
      }
      const shouldCollapse = !allDirectoriesCollapsed();
      setCollapsedPrioritySections((prev) => {
        const next: Partial<Record<SidebarPrioritySectionId, boolean>> = { ...prev };
        for (const sec of sections) {
          next[sec.id] = shouldCollapse;
        }
        return next;
      });
      return;
    }
    const dirs = treeModel().nodes.flatMap((n) => n.directories);
    if (dirs.length === 0) {
      return;
    }
    const shouldCollapse = !allDirectoriesCollapsed();
    setCollapsedDirs((prev) => {
      const next = { ...prev };
      for (const dir of dirs) {
        next[dir.dirKey] = shouldCollapse;
      }
      return next;
    });
    if (!shouldCollapse) {
      setCollapsedNodes({});
    }
  };

  const renderSessionRow = (
    item: SidebarSessionItemView,
    priorityItem?: SidebarPrioritySessionItemView,
  ) => {
    const isActive = () =>
      !props.externalPreviewThread &&
      props.activeNodeId === item.nodeId &&
      props.selectedSessionId === item.summary.sessionId;
    return (
      <div
        class={isActive() ? "aw-thread-row is-active" : "aw-thread-row"}
        data-testid={`sidebar-session-${item.summary.sessionId}`}
        onContextMenu={(e) => {
          e.preventDefault();
          setDirContextMenuTarget(null);
          setContextMenuTarget({
            nodeId: item.nodeId,
            session: item.summary,
            x: e.clientX,
            y: e.clientY,
          });
        }}
      >
        <button
          type="button"
          class="aw-thread-select-btn"
          data-testid={`sidebar-session-select-${item.summary.sessionId}`}
          onClick={() => props.onSelectSession(item.nodeId, item.summary.sessionId)}
        >
          <div class="aw-thread-main-line">
            <span
              class={statusDotClass(item.lifecycleStatus)}
              data-status={item.lifecycleStatus}
            />
            <span class="aw-thread-title">{item.displayTitle}</span>
            <Show when={statusPillMeta(item.lifecycleStatus)}>
              {(pill) => (
                <span
                  class={pill().className}
                  data-testid={`sidebar-session-status-pill-${item.summary.sessionId}`}
                  data-status={item.lifecycleStatus}
                >
                  {pill().label}
                </span>
              )}
            </Show>
          </div>
          <div class="aw-thread-meta-line">
            <span class="aw-thread-branch">
              <Icon name="git-branch" size={11} />
              <span class="aw-thread-branch-text">{item.displayBranch}</span>
            </span>
            <span class="aw-thread-driver">
              <DriverIcon providerId={item.summary.harnessId} size={11} />
              <span>{formatCanonicalHarnessName(item.summary.harnessId)}</span>
            </span>
          </div>
          <Show when={priorityItem}>
            {(meta) => (
              <div class="aw-thread-context-line">
                <span
                  class="aw-thread-env-badge"
                  data-testid={`sidebar-priority-env-${item.summary.sessionId}`}
                  title={meta().nodeLabel}
                >
                  <span
                    class={
                      !meta().nodeConnected
                        ? "aw-status-dot is-offline"
                        : meta().nodeKind === "remote"
                          ? "aw-status-dot is-remote"
                          : "aw-status-dot is-online"
                    }
                  />
                  <span class="aw-thread-context-text">{meta().nodeLabel}</span>
                </span>
                <span
                  class="aw-thread-dir-badge"
                  data-testid={`sidebar-priority-dir-${item.summary.sessionId}`}
                  title={item.summary.workspacePath}
                >
                  <Icon name="folder" size={10} />
                  <span class="aw-thread-context-text">{meta().directoryDisplayName}</span>
                </span>
              </div>
            )}
          </Show>
        </button>

        <button
          type="button"
          class="aw-thread-menu-btn"
          data-testid={`sidebar-session-menu-${item.summary.sessionId}`}
          title="更多操作"
          aria-label={`打开 ${item.displayTitle} 操作菜单`}
          onClick={(e) => {
            e.stopPropagation();
            const rect = e.currentTarget.getBoundingClientRect();
            setDirContextMenuTarget(null);
            setContextMenuTarget({
              nodeId: item.nodeId,
              session: item.summary,
              x: rect.right - 160,
              y: rect.bottom + 4,
            });
          }}
        >
          <Icon name="more-horizontal" size={13} />
        </button>
      </div>
    );
  };

  return (
    <div
      class="aw-sidebar-root"
      data-testid="workbench-sidebar"
      data-view-mode={effectiveViewMode()}
    >
      <SidebarHeader
        nodeOrder={props.nodeOrder}
        nodesById={props.nodesById}
        nodeScope={props.nodeScope}
        statusFilter={props.statusFilter}
        viewMode={effectiveViewMode()}
        showInlineModeSwitcher={showInlineModeSwitcher()}
        counts={headerCounts()}
        allDirectoriesCollapsed={allDirectoriesCollapsed()}
        canCreateSession={canCreateAnySession()}
        onSelectNodeScope={(scope) => props.onSelectNodeScope(scope)}
        onSelectStatusFilter={(filter) => props.onSelectStatusFilter(filter)}
        onSelectViewMode={props.onSelectViewMode}
        onToggleCollapseAllDirectories={handleToggleCollapseAll}
        onRequestNewSession={() =>
          props.onRequestNewSession(
            props.nodeScope !== "all" ? props.nodeScope : props.activeNodeId || undefined,
          )
        }
      />

      <div
        class="aw-sidebar-tree scroll-region"
        data-testid="sidebar-tree-container"
      >
        <Show
          when={props.nodeOrder.length > 0}
          fallback={
            <div class="aw-sidebar-empty" data-testid="sidebar-empty-no-nodes">
              <div>尚未连接任何环境节点</div>
              <Show when={props.onOpenRemotePairing}>
                {(openPair) => (
                  <button
                    type="button"
                    class="aw-modal-btn is-primary"
                    data-testid="sidebar-empty-pair-btn"
                    onClick={() => openPair()()}
                  >
                    <Icon name="link" size={13} />
                    <span>粘贴配对码接入节点</span>
                  </button>
                )}
              </Show>
            </div>
          }
        >
          <Show
            when={effectiveViewMode() !== "priority"}
            fallback={
              <Show
                when={priorityModel().sections.length > 0}
                fallback={
                  <div class="aw-sidebar-empty" data-testid="sidebar-empty-filtered">
                    当前筛选条件下暂无会话
                  </div>
                }
              >
                <div class="aw-priority-list" data-testid="sidebar-priority-list">
                  <For each={priorityModel().sections}>
                    {(section) => (
                      <section
                        class="aw-priority-section"
                        data-testid={`sidebar-priority-section-${section.id}`}
                        data-section={section.id}
                      >
                        <button
                          type="button"
                          class="aw-priority-section-header"
                          data-testid={`sidebar-priority-toggle-${section.id}`}
                          aria-expanded={!section.collapsed}
                          onClick={() =>
                            setCollapsedPrioritySections((prev) => ({
                              ...prev,
                              [section.id]: !prev[section.id],
                            }))
                          }
                        >
                          <span class="aw-priority-section-title">
                            <Icon
                              name={section.collapsed ? "chevron-right" : "chevron-down"}
                              size={12}
                            />
                            <span>{section.label}</span>
                          </span>
                          <span
                            class={
                              section.id === "needs_attention"
                                ? "aw-priority-count is-attention"
                                : "aw-priority-count"
                            }
                            data-testid={`sidebar-priority-count-${section.id}`}
                          >
                            {section.count}
                          </span>
                        </button>

                        <Show when={!section.collapsed}>
                          <div class="aw-priority-items">
                            <For each={section.items}>
                              {(item) => renderSessionRow(item, item)}
                            </For>
                          </div>
                        </Show>
                      </section>
                    )}
                  </For>
                </div>
              </Show>
            }
          >
            <Show
              when={treeModel().nodes.some((n) =>
                shouldRenderSidebarNodeGroup(n, effectiveTreeStatusFilter()),
              )}
              fallback={
                <div class="aw-sidebar-empty" data-testid="sidebar-empty-filtered">
                  {effectiveViewMode() === "archived"
                    ? "暂无已归档会话"
                    : "当前筛选条件下暂无会话"}
                </div>
              }
            >
              <For each={treeModel().nodes}>
                {(nodeGroup) => {
                  const isProbing = () =>
                    props.probingNodeIds?.has(nodeGroup.nodeId) === true;
                  const canWriteNode = () => canWriteSessions(nodeGroup.grantedScope);
                  const visibleNodeWhenEmpty = () =>
                    shouldRenderSidebarNodeGroup(nodeGroup, effectiveTreeStatusFilter());

                  return (
                    <Show when={visibleNodeWhenEmpty()}>
                    <section
                      class={
                        nodeGroup.connected
                          ? "aw-node-group"
                          : "aw-node-group is-offline"
                      }
                      data-testid={`sidebar-node-${nodeGroup.nodeId}`}
                    >
                      <div class="aw-node-row">
                        <button
                          type="button"
                          class="aw-node-toggle"
                          data-testid={`sidebar-node-toggle-${nodeGroup.nodeId}`}
                          aria-expanded={!nodeGroup.collapsed}
                          onClick={() =>
                            setCollapsedNodes((prev) => ({
                              ...prev,
                              [nodeGroup.nodeId]: !prev[nodeGroup.nodeId],
                            }))
                          }
                        >
                          <Icon
                            name={nodeGroup.collapsed ? "chevron-right" : "chevron-down"}
                            size={13}
                          />
                          <span
                            class={
                              !nodeGroup.connected
                                ? "aw-status-dot is-offline is-pulsing"
                                : nodeGroup.kind === "remote"
                                  ? "aw-status-dot is-remote"
                                  : "aw-status-dot is-online"
                            }
                          />
                          <span class="aw-node-label">{nodeGroup.label}</span>
                        </button>

                        <div class="aw-node-actions">
                          <Show
                            when={nodeGroup.connected}
                            fallback={
                              <button
                                type="button"
                                class="aw-probe-btn"
                                data-testid={`sidebar-probe-node-${nodeGroup.nodeId}`}
                                disabled={isProbing()}
                                title="发送重连探针"
                                onClick={() => {
                                  void props.onProbeNode(nodeGroup.nodeId);
                                }}
                              >
                                <Icon name="refresh-cw" size={11} spin={isProbing()} />
                                <span>{isProbing() ? "握手中" : "重连"}</span>
                              </button>
                            }
                          >
                            <Show when={canWriteNode()}>
                              <button
                                type="button"
                                class="aw-row-action-btn"
                                data-testid={`sidebar-node-new-${nodeGroup.nodeId}`}
                                title="在此节点新建会话"
                                aria-label={`在 ${nodeGroup.label} 新建会话`}
                                onClick={() => props.onRequestNewSession(nodeGroup.nodeId)}
                              >
                                <Icon name="folder-plus" size={13} />
                              </button>
                            </Show>
                            <span class="aw-node-scope-tag">
                              {nodeGroup.kind === "remote" ? "远程" : "本机"}
                            </span>
                          </Show>
                        </div>
                      </div>

                      <Show when={!nodeGroup.collapsed}>
                        <div class="aw-node-children">
                          <Show
                            when={nodeGroup.directories.length > 0}
                            fallback={
                              <div
                                class="aw-ext-status-box"
                                data-testid={`sidebar-node-empty-${nodeGroup.nodeId}`}
                              >
                                <span>
                                  {nodeGroup.connected
                                    ? canWriteNode()
                                      ? "暂无会话，点击右上角在此节点新建"
                                      : "暂无会话（当前节点仅只读）"
                                    : "节点离线中，可点击右侧重连恢复同步"}
                                </span>
                              </div>
                            }
                          >
                            <For each={nodeGroup.directories}>
                              {(dirGroup) => {
                                return (
                                  <div
                                    class="aw-dir-group"
                                    data-testid={`sidebar-dir-${dirGroup.dirKey}`}
                                  >
                                    <div
                                      class="aw-dir-row"
                                      onContextMenu={(e) => {
                                        e.preventDefault();
                                        setContextMenuTarget(null);
                                        setDirContextMenuTarget({
                                          nodeId: nodeGroup.nodeId,
                                          dirKey: dirGroup.dirKey,
                                          workspacePath: dirGroup.workspacePath,
                                          displayName: dirGroup.displayName,
                                          pinned: dirGroup.pinned,
                                          collapsed: dirGroup.collapsed,
                                          x: e.clientX,
                                          y: e.clientY,
                                        });
                                      }}
                                    >
                                      <button
                                        type="button"
                                        class="aw-dir-toggle"
                                        data-testid={`sidebar-dir-toggle-${dirGroup.dirKey}`}
                                        title={dirGroup.workspacePath}
                                        aria-expanded={!dirGroup.collapsed}
                                        onClick={() =>
                                          setCollapsedDirs((prev) => ({
                                            ...prev,
                                            [dirGroup.dirKey]: !prev[dirGroup.dirKey],
                                          }))
                                        }
                                      >
                                        <Icon
                                          name={dirGroup.collapsed ? "folder" : "folder-open"}
                                          size={13}
                                          class={
                                            dirGroup.collapsed
                                              ? "aw-dir-folder-icon is-collapsed"
                                              : "aw-dir-folder-icon is-expanded"
                                          }
                                        />
                                        <span
                                          class="aw-dir-label"
                                          data-testid={`sidebar-dir-label-${dirGroup.dirKey}`}
                                        >
                                          {dirGroup.displayName}
                                        </span>
                                      </button>

                                      <Show when={nodeGroup.connected && canWriteNode()}>
                                        <button
                                          type="button"
                                          class="aw-row-action-btn"
                                          data-testid={`sidebar-dir-new-${dirGroup.dirKey}`}
                                          title="在此项目目录新建会话"
                                          aria-label={`在 ${dirGroup.displayName} 新建会话`}
                                          onClick={() =>
                                            props.onRequestNewSession(
                                              nodeGroup.nodeId,
                                              dirGroup.workspacePath,
                                            )
                                          }
                                        >
                                          <Icon name="plus" size={12} />
                                        </button>
                                      </Show>

                                      <button
                                        type="button"
                                        class={
                                          dirGroup.pinned
                                            ? "aw-row-action-btn is-pinned"
                                            : "aw-row-action-btn"
                                        }
                                        data-testid={`sidebar-dir-pin-${dirGroup.dirKey}`}
                                        title={dirGroup.pinned ? "取消置顶" : "置顶项目"}
                                        aria-label={dirGroup.pinned ? "取消置顶" : "置顶项目"}
                                        aria-pressed={dirGroup.pinned}
                                        onClick={() =>
                                          setPinnedDirs((prev) => ({
                                            ...prev,
                                            [makeDirectoryKey(
                                              nodeGroup.nodeId,
                                              dirGroup.workspacePath,
                                            )]: !prev[dirGroup.dirKey],
                                          }))
                                        }
                                      >
                                        <Icon name="pin" size={12} />
                                      </button>

                                      <span class="aw-dir-count">{dirGroup.totalCount}</span>

                                      <button
                                        type="button"
                                        class="aw-row-action-btn"
                                        data-testid={`sidebar-dir-menu-${dirGroup.dirKey}`}
                                        title="目录更多操作"
                                        aria-label={`打开 ${dirGroup.displayName} 目录操作菜单`}
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          const rect =
                                            e.currentTarget.getBoundingClientRect();
                                          setContextMenuTarget(null);
                                          setDirContextMenuTarget({
                                            nodeId: nodeGroup.nodeId,
                                            dirKey: dirGroup.dirKey,
                                            workspacePath: dirGroup.workspacePath,
                                            displayName: dirGroup.displayName,
                                            pinned: dirGroup.pinned,
                                            collapsed: dirGroup.collapsed,
                                            x: rect.right - 216,
                                            y: rect.bottom + 4,
                                          });
                                        }}
                                      >
                                        <Icon name="more-horizontal" size={13} />
                                      </button>
                                    </div>

                                    <Show when={!dirGroup.collapsed}>
                                      <div class="aw-dir-children">
                                        <For each={dirGroup.visibleSessions}>
                                          {(item) => renderSessionRow(item)}
                                        </For>

                                        <Show when={dirGroup.hiddenCount > 0}>
                                          <button
                                            type="button"
                                            class="aw-tree-more-btn"
                                            data-testid={`sidebar-dir-expand-more-${dirGroup.dirKey}`}
                                            onClick={() =>
                                              setExpandedDirMore((prev) => ({
                                                ...prev,
                                                [dirGroup.dirKey]: true,
                                              }))
                                            }
                                          >
                                            <Icon name="more-horizontal" size={12} />
                                            <span>
                                              展开其余 {dirGroup.hiddenCount} 条历史会话
                                            </span>
                                          </button>
                                        </Show>

                                        <Show
                                          when={
                                            dirGroup.hiddenCount === 0 &&
                                            dirGroup.totalCount > 3
                                          }
                                        >
                                          <button
                                            type="button"
                                            class="aw-tree-more-btn"
                                            data-testid={`sidebar-dir-collapse-more-${dirGroup.dirKey}`}
                                            onClick={() =>
                                              setExpandedDirMore((prev) => ({
                                                ...prev,
                                                [dirGroup.dirKey]: false,
                                              }))
                                            }
                                          >
                                            <Icon name="chevron-up" size={12} />
                                            <span>收起历史会话</span>
                                          </button>
                                        </Show>
                                      </div>
                                    </Show>
                                  </div>
                                );
                              }}
                            </For>
                          </Show>
                        </div>
                      </Show>
                    </section>
                  </Show>
                );
              }}
            </For>
            </Show>
          </Show>
        </Show>
      </div>

      <footer class="aw-sidebar-footer" data-testid="sidebar-footer">
        <button
          type="button"
          class="aw-sidebar-settings-btn"
          data-testid="sidebar-open-settings"
          title="打开环境节点与 Harness 配置"
          onClick={() => props.onOpenSettings()}
        >
          <span class="aw-sidebar-settings-main">
            <Icon name="settings" size={14} />
            <span>设置</span>
          </span>
          <Show when={footerAlert()}>
            {(alert) => (
              <span
                class={
                  alert().severity === "error"
                    ? "aw-sidebar-footer-alert is-error"
                    : "aw-sidebar-footer-alert is-warning"
                }
                data-testid="sidebar-footer-alert"
                data-severity={alert().severity}
              >
                <span
                  class={
                    alert().severity === "error"
                      ? "aw-status-dot is-offline"
                      : "aw-status-dot is-approval"
                  }
                />
                <span class="aw-sidebar-footer-alert-text">{alert().label}</span>
              </span>
            )}
          </Show>
        </button>
      </footer>

      <SessionContextMenu
        target={contextMenuTarget()}
        canWrite={contextMenuCanWrite()}
        onClose={() => setContextMenuTarget(null)}
        onRename={(nid, sess) => props.onRequestRenameSession(nid, sess)}
        onFork={(nid, sess) => props.onRequestForkSession(nid, sess)}
        onArchive={(nid, sess) => props.onRequestArchiveSession(nid, sess)}
        onUnarchive={(nid, sess) => props.onRequestUnarchiveSession(nid, sess)}
        onDeleteHard={(nid, sess) => props.onRequestDeleteHardSession(nid, sess)}
      />

      <DirectoryContextMenu
        target={dirContextMenuTarget()}
        connected={dirContextMenuConnected()}
        canRead={dirContextMenuCanRead()}
        canWrite={dirContextMenuCanWrite()}
        disabledExternalReason={dirContextMenuDisabledExternalReason()}
        onClose={() => setDirContextMenuTarget(null)}
        onBrowseExternal={(target) => {
          const node = props.nodesById[target.nodeId];
          const firstInDir = node?.sessions.find(
            (s) => s.workspacePath === target.workspacePath,
          );
          handleOpenExternalModal({
            nodeId: target.nodeId,
            dirKey: target.dirKey,
            workspacePath: target.workspacePath,
            displayName: target.displayName,
            defaultHarnessId:
              firstInDir?.harnessId ??
              resolveExternalHarnessesForNode(target.nodeId)[0]?.harnessId ??
              "",
          });
        }}
        onNewSession={(nid, wsPath) => props.onRequestNewSession(nid, wsPath)}
        onTogglePin={(dirKey) =>
          setPinnedDirs((prev) => ({
            ...prev,
            [dirKey]: !prev[dirKey],
          }))
        }
        onToggleCollapse={(dirKey) =>
          setCollapsedDirs((prev) => ({
            ...prev,
            [dirKey]: !prev[dirKey],
          }))
        }
      />

      <DirectoryExternalSessions
        open={externalModalTarget() !== null}
        nodeId={externalModalTarget()?.nodeId ?? ""}
        nodeLabel={externalModalNode()?.label ?? externalModalTarget()?.nodeId ?? ""}
        dirKey={externalModalTarget()?.dirKey ?? ""}
        workspacePath={externalModalTarget()?.workspacePath ?? ""}
        displayName={externalModalTarget()?.displayName ?? ""}
        connected={externalModalConnected()}
        canRead={externalModalCanRead()}
        availableHarnesses={resolveExternalHarnessesForNode(externalModalTarget()?.nodeId ?? "")}
        browser={
          externalModalTarget()
            ? (externalBrowsers()[externalModalTarget()!.dirKey] ??
                createClosedDirectoryExternalState(
                  resolveExternalHarnessesForNode(externalModalTarget()!.nodeId)[0]?.harnessId ??
                    externalModalTarget()!.defaultHarnessId,
                ))
            : createClosedDirectoryExternalState("")
        }
        nodeSessions={externalModalNode()?.sessions ?? []}
        activeExternalKey={props.externalPreviewThread?.key ?? null}
        adoptedNativeIds={props.adoptedNativeIds}
        onQueryHarness={(hid, cursor, append) => {
          const current = externalModalTarget();
          if (!current) {
            return;
          }
          void handleQueryExternalHarness(
            current.nodeId,
            current.dirKey,
            current.workspacePath,
            hid,
            cursor,
            append,
          );
        }}
        onClose={handleCloseExternalModal}
        onPreviewExternalSession={props.onPreviewExternalSession}
      />
    </div>
  );
}
