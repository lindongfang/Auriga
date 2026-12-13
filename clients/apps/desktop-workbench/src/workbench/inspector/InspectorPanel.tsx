/**
 * 右侧「文件 / 子 Agent」检视面板组件（Rank 3，`src/workbench/inspector/InspectorPanel.tsx`）。
 *
 * 严格遵守：
 * - 严禁 `innerHTML` 与 `props` 解构；
 * - 默认聚焦「会话变更」并支持切换「工作区文件」、显示 `truncated == true` 友好截断提示、
 *   按需刷新、关键字过滤、折叠目录聚合变更色点；
 * - 单击文件行直接打开代码审阅窗，行尾悬浮 `@` 按钮阻止冒泡直接注入输入框引用芯片；
 * - 「子 Agent」标签页展示委派列表、状态圆点、驱动徽章与最近摘要，点击打开子 Agent 详情窗。
 */

import { For, Show, createMemo, createSignal } from "solid-js";
import type { WorkspaceFileChangeKind, WorkspaceFileEntryWire } from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/index.js";
import { formatHarnessDisplayName } from "../../components/harness-presentation.js";
import { normalizeFileChangeKind } from "../../components/code/diff-engine.js";
import {
  buildWorkspaceFileTree,
  filterWorkspaceFileTree,
  type InspectorSubagentViewEntry,
  type WorkspaceTreeDirNode,
  type WorkspaceTreeNode,
} from "./inspector-model.js";

export type InspectorTab = "files" | "subagents";
export type InspectorFileFilterMode = "changed" | "all";

export interface InspectorPanelProps {
  readonly sessionId: string | null;
  readonly files: readonly WorkspaceFileEntryWire[];
  readonly changesAvailable?: boolean | undefined;
  readonly filesTruncated: boolean;
  readonly totalFileCount?: number | null | undefined;
  readonly loadingFiles?: boolean | undefined;
  readonly filesError?: string | null | undefined;
  readonly selectedFilePath?: string | null | undefined;
  readonly subagents: readonly InspectorSubagentViewEntry[];
  readonly activeTab?: InspectorTab | undefined;
  readonly onChangeTab?: ((tab: InspectorTab) => void) | undefined;
  readonly fileFilterMode?: InspectorFileFilterMode | undefined;
  readonly onChangeFileFilterMode?: ((mode: InspectorFileFilterMode) => void) | undefined;
  readonly showCodeReviewAction?: boolean | undefined;
  readonly codeReviewDisabled?: boolean | undefined;
  readonly codeReviewDisabledReason?: string | null | undefined;
  readonly onOpenCodeReview?: (() => void) | undefined;
  readonly onRefreshFiles: () => void;
  readonly onOpenFile: (path: string) => void;
  readonly composerBusy?: boolean | undefined;
  readonly onAttachFileMention: (
    path: string,
    changeKind: WorkspaceFileChangeKind | null,
  ) => void;
  readonly onOpenSubagent: (subagentSessionId: string) => void;
  readonly onClose?: (() => void) | undefined;
}

function resolveDriverLabel(driverId: string): string {
  return formatHarnessDisplayName(driverId, { matchContains: true });
}

function changeColor(kind: "added" | "modified" | "deleted" | null): string {
  switch (kind) {
    case "added":
      return "var(--diff-add-text)";
    case "deleted":
      return "var(--diff-del-text)";
    case "modified":
      return "var(--amber)";
    default:
      return "var(--text-muted)";
  }
}

interface TreeBranchProps {
  readonly nodes: readonly WorkspaceTreeNode[];
  readonly depth: number;
  readonly forceExpandAll: boolean;
  readonly collapsedDirs: Readonly<Record<string, boolean>>;
  readonly selectedFilePath: string | null;
  readonly onToggleDir: (dirPath: string) => void;
  readonly onOpenFile: (path: string) => void;
  readonly composerBusy?: boolean | undefined;
  readonly onAttachFileMention: (
    path: string,
    changeKind: WorkspaceFileChangeKind | null,
  ) => void;
}

function InspectorFileTreeBranch(props: TreeBranchProps) {
  return (
    <For each={props.nodes}>
      {(node) => (
        <Show
          when={node.kind === "dir"}
          fallback={(() => {
            const file = node as Exclude<WorkspaceTreeNode, WorkspaceTreeDirNode>;
            const isSelected = () => props.selectedFilePath === file.path;
            return (
              <div
                class={`insp-file-row ${isSelected() ? "is-selected" : ""}`}
                style={{ "padding-left": `${props.depth * 12 + 16}px` }}
                data-testid={`inspector-file-row-${file.path}`}
              >
                <button
                  type="button"
                  class="insp-file-main"
                  data-testid={`inspector-file-open-${file.path}`}
                  title={`单击查看只读源码与 Diff：${file.path}`}
                  onClick={() => props.onOpenFile(file.path)}
                >
                  <span
                    style={{
                      color: changeColor(file.changeKind),
                      display: "inline-flex",
                      "flex-shrink": "0",
                    }}
                  >
                    <Icon name="file-code-2" size={14} />
                  </span>
                  <span
                    class={`insp-file-name ${
                      file.changeKind === "deleted" ? "is-deleted" : ""
                    }`}
                  >
                    {file.name}
                  </span>
                </button>
                <span class="insp-file-meta">
                  <button
                    type="button"
                    class="insp-at-btn"
                    disabled={props.composerBusy}
                    data-testid={`inspector-file-at-${file.path}`}
                    title={`将 @${file.path} 加入输入框引用`}
                    onClick={(e) => {
                      e.stopPropagation();
                      props.onAttachFileMention(file.path, file.rawChangeKind);
                    }}
                  >
                    @
                  </button>
                  <Show when={file.changeKind !== null}>
                    <Show when={file.additions > 0}>
                      <span class="insp-stat-add">+{file.additions}</span>
                    </Show>
                    <Show when={file.deletions > 0}>
                      <span class="insp-stat-del">-{file.deletions}</span>
                    </Show>
                  </Show>
                </span>
              </div>
            );
          })()}
        >
          {(() => {
            const dir = node as WorkspaceTreeDirNode;
            const collapsed = () =>
              !props.forceExpandAll && Boolean(props.collapsedDirs[dir.path]);
            return (
              <div>
                <button
                  type="button"
                  class="insp-dir-btn"
                  style={{ "padding-left": `${props.depth * 12 + 6}px` }}
                  data-testid={`inspector-dir-toggle-${dir.path}`}
                  aria-expanded={!collapsed()}
                  title={dir.path}
                  onClick={() => props.onToggleDir(dir.path)}
                >
                  <span class="insp-dir-label">
                    <Icon
                      name={collapsed() ? "chevron-right" : "chevron-down"}
                      size={13}
                    />
                    <Icon
                      name={collapsed() ? "folder" : "folder-open"}
                      size={14}
                    />
                    <span class="insp-mono-truncate">{dir.name}</span>
                  </span>
                  <Show when={collapsed() && dir.stats.changedCount > 0}>
                    <span
                      class="insp-dot-group"
                      data-testid={`inspector-dir-dots-${dir.path}`}
                    >
                      <Show when={dir.stats.modifiedCount > 0}>
                        <span
                          class="insp-dot insp-dot-mod"
                          data-testid={`inspector-dir-dot-mod-${dir.path}`}
                          title={`${dir.stats.modifiedCount} 个修改`}
                        />
                      </Show>
                      <Show when={dir.stats.addedCount > 0}>
                        <span
                          class="insp-dot insp-dot-add"
                          data-testid={`inspector-dir-dot-add-${dir.path}`}
                          title={`${dir.stats.addedCount} 个新增`}
                        />
                      </Show>
                      <Show when={dir.stats.deletedCount > 0}>
                        <span
                          class="insp-dot insp-dot-del"
                          data-testid={`inspector-dir-dot-del-${dir.path}`}
                          title={`${dir.stats.deletedCount} 个删除`}
                        />
                      </Show>
                    </span>
                  </Show>
                </button>
                <Show when={!collapsed()}>
                  <InspectorFileTreeBranch
                    nodes={dir.children}
                    depth={props.depth + 1}
                    forceExpandAll={props.forceExpandAll}
                    collapsedDirs={props.collapsedDirs}
                    selectedFilePath={props.selectedFilePath}
                    onToggleDir={props.onToggleDir}
                    onOpenFile={props.onOpenFile}
                    composerBusy={props.composerBusy}
                    onAttachFileMention={props.onAttachFileMention}
                  />
                </Show>
              </div>
            );
          })()}
        </Show>
      )}
    </For>
  );
}

export function InspectorPanel(props: InspectorPanelProps) {
  const [internalTab, setInternalTab] = createSignal<InspectorTab>("files");
  const [internalFilterMode, setInternalFilterMode] =
    createSignal<InspectorFileFilterMode>("changed");
  const [searchQuery, setSearchQuery] = createSignal("");
  const [collapsedDirs, setCollapsedDirs] = createSignal<Record<string, boolean>>({});

  const activeTab = () => props.activeTab ?? internalTab();
  const setActiveTab = (tab: InspectorTab) => {
    props.onChangeTab?.(tab);
    if (props.activeTab === undefined) {
      setInternalTab(tab);
    }
  };

  const fileFilterMode = () => props.fileFilterMode ?? internalFilterMode();
  const setFileFilterMode = (mode: InspectorFileFilterMode) => {
    props.onChangeFileFilterMode?.(mode);
    if (props.fileFilterMode === undefined) {
      setInternalFilterMode(mode);
    }
  };

  const changedCount = createMemo(
    () => props.files.filter((f) => normalizeFileChangeKind(f.changeKind) !== null).length,
  );

  const treeNodes = createMemo(() => {
    const rawTree = buildWorkspaceFileTree(props.files);
    return filterWorkspaceFileTree(rawTree, {
      changedOnly: fileFilterMode() === "changed",
      query: searchQuery(),
    });
  });

  const forceExpandAll = createMemo(
    () => fileFilterMode() === "changed" || searchQuery().trim().length > 0,
  );

  const hasWaitingSubagent = createMemo(() =>
    props.subagents.some(
      (s) => s.pendingApprovals > 0 || s.pendingElicitations > 0,
    ),
  );

  const hasRunningSubagent = createMemo(() =>
    props.subagents.some((s) => s.status === "running"),
  );

  const handleToggleDir = (dirPath: string) => {
    setCollapsedDirs((prev) => ({
      ...prev,
      [dirPath]: !prev[dirPath],
    }));
  };

  return (
    <aside class="insp-panel" data-testid="inspector-panel">
      <div class="insp-tabs-bar">
        <div
          class="insp-tabs-group"
          role="tablist"
          aria-label="右侧检视面板标签"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab() === "files"}
            class={`insp-tab-btn ${activeTab() === "files" ? "is-active" : ""}`}
            data-testid="inspector-tab-files"
            onClick={() => setActiveTab("files")}
          >
            <Icon name="folder-tree" size={14} />
            <span>文件</span>
            <Show when={changedCount() > 0}>
              <span class="insp-tab-badge" data-testid="inspector-changed-count">
                {changedCount()}
              </span>
            </Show>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeTab() === "subagents"}
            class={`insp-tab-btn ${activeTab() === "subagents" ? "is-active" : ""}`}
            data-testid="inspector-tab-subagents"
            onClick={() => setActiveTab("subagents")}
          >
            <Icon name="git-fork" size={14} />
            <span>子 Agent</span>
            <Show when={props.subagents.length > 0}>
              <span class="insp-tab-badge" data-testid="inspector-subagents-count">
                <Show when={hasWaitingSubagent() || hasRunningSubagent()}>
                  <span
                    class={`insp-dot ${hasWaitingSubagent() ? "insp-dot-mod" : "insp-dot-run"} insp-dot-pulse`}
                    data-testid="inspector-subagents-pulse-dot"
                    data-pulse-state={hasWaitingSubagent() ? "waiting" : "running"}
                  />
                </Show>
                <span>{props.subagents.length}</span>
              </span>
            </Show>
          </button>
        </div>

        <Show when={props.onClose}>
          <button
            type="button"
            class="insp-icon-btn insp-panel-close-btn"
            data-testid="inspector-close-btn"
            title="收起右侧检视面板"
            aria-label="收起右侧检视面板"
            onClick={() => props.onClose?.()}
          >
            <Icon name="x" size={14} />
          </button>
        </Show>
      </div>

      <Show
        when={props.sessionId}
        fallback={
          <div class="insp-empty-state" data-testid="inspector-no-session">
            <span>连接环境并选择会话后可只读检视工作区文件与子 Agent</span>
          </div>
        }
      >
        <div class="insp-panel-body">
          <Show when={activeTab() === "files"}>
            <div class="insp-filter-row">
              <div class="insp-segmented" role="group" aria-label="工作区文件范围筛选">
                <button
                  type="button"
                  class={`insp-seg-btn ${
                    fileFilterMode() === "changed" ? "is-active" : ""
                  }`}
                  data-testid="inspector-filter-changed"
                  onClick={() => setFileFilterMode("changed")}
                >
                  会话变更
                </button>
                <button
                  type="button"
                  class={`insp-seg-btn ${
                    fileFilterMode() === "all" ? "is-active" : ""
                  }`}
                  data-testid="inspector-filter-all"
                  onClick={() => setFileFilterMode("all")}
                >
                  工作区文件
                </button>
              </div>

              <button
                type="button"
                class="insp-icon-btn"
                data-testid="inspector-refresh-files-btn"
                title="刷新工作区文件列表"
                disabled={props.loadingFiles}
                onClick={() => props.onRefreshFiles()}
              >
                <Icon name="refresh-cw" size={14} />
              </button>
            </div>

            <Show when={props.showCodeReviewAction && props.onOpenCodeReview}>
              <div class="insp-review-bar" data-testid="inspector-code-review-bar">
                <button
                  type="button"
                  class="insp-review-btn"
                  data-testid="inspector-code-review-btn"
                  disabled={props.codeReviewDisabled}
                  title={
                    props.codeReviewDisabled && props.codeReviewDisabledReason
                      ? props.codeReviewDisabledReason
                      : "启动原生内联代码审查（session_review）"
                  }
                  onClick={() => props.onOpenCodeReview?.()}
                >
                  <span class="insp-review-btn-label">
                    <Icon name="file-diff" size={14} />
                    <span>启动代码审查</span>
                  </span>
                  <Icon name="chevron-right" size={13} />
                </button>
                <Show when={props.codeReviewDisabled && props.codeReviewDisabledReason}>
                  {(reason) => (
                    <span class="insp-review-hint" data-testid="inspector-code-review-reason">
                      {reason()}
                    </span>
                  )}
                </Show>
              </div>
            </Show>

            <div class="insp-search-wrap">
              <span class="insp-search-icon">
                <Icon name="search" size={13} />
              </span>
              <input
                type="text"
                class="insp-search-input"
                data-testid="inspector-file-search-input"
                placeholder="过滤工作区文件…"
                value={searchQuery()}
                onInput={(e) => setSearchQuery(e.currentTarget.value)}
              />
            </div>

            <Show when={props.filesError}>
              {(err) => (
                <div class="insp-error-banner" data-testid="inspector-files-error">
                  <span>{err()}</span>
                  <button
                    type="button"
                    class="insp-capsule-btn"
                    onClick={() => props.onRefreshFiles()}
                  >
                    重试
                  </button>
                </div>
              )}
            </Show>

            <Show when={!props.loadingFiles && !props.filesError && props.changesAvailable === false}>
              <div class="insp-truncated-banner" data-testid="inspector-changes-unavailable">
                变更清单不可用，可切换到工作区文件继续浏览。
              </div>
            </Show>
            <Show when={props.filesTruncated}>
              <div
                class="insp-truncated-banner"
                data-testid="inspector-files-truncated-notice"
              >
                <Icon name="info" size={14} />
                <span>
                  文件列表已按单帧预算截断，当前仅展示前 {props.files.length} 项
                  <Show when={props.totalFileCount != null}>
                    （共 {props.totalFileCount} 项）
                  </Show>
                  ，已优先保留会话变更文件；请输入关键字进一步缩小范围。
                </span>
              </div>
            </Show>

            <Show
              when={treeNodes().length > 0}
              fallback={
                <div class="insp-empty-state" data-testid="inspector-files-empty">
                  <span>
                    {props.loadingFiles ? "正在刷新工作区文件…"
                      : fileFilterMode() !== "changed" || props.filesError || searchQuery().trim()
                        ? "当前筛选条件下无匹配文件"
                        : props.changesAvailable === undefined ? "变更状态未知"
                        : !props.changesAvailable ? "无法列出变更文件"
                        : props.filesTruncated ? "已返回的文件中没有变更"
                        : "当前工作区无变化"}
                  </span>
                </div>
              }
            >
              <div class="insp-tree-list" role="tree" data-testid="inspector-file-tree">
                <InspectorFileTreeBranch
                  nodes={treeNodes()}
                  depth={0}
                  forceExpandAll={forceExpandAll()}
                  collapsedDirs={collapsedDirs()}
                  selectedFilePath={props.selectedFilePath ?? null}
                  onToggleDir={handleToggleDir}
                  onOpenFile={props.onOpenFile}
                  composerBusy={props.composerBusy}
                  onAttachFileMention={props.onAttachFileMention}
                />
              </div>
            </Show>
          </Show>

          <Show when={activeTab() === "subagents"}>
            <Show
              when={props.subagents.length > 0}
              fallback={
                <div class="insp-empty-state" data-testid="inspector-subagents-empty">
                  <Icon name="git-fork" size={20} />
                  <span>当前会话暂无委派的子 Agent</span>
                </div>
              }
            >
              <div class="insp-tree-list" data-testid="inspector-subagent-list">
                <For each={props.subagents}>
                  {(sa) => {
                    const isWaiting = () =>
                      sa.pendingApprovals > 0 || sa.pendingElicitations > 0;
                    const isRunning = () => sa.status === "running";
                    const dotCls = () => {
                      if (isWaiting()) return "insp-dot insp-dot-mod insp-dot-pulse";
                      if (isRunning()) return "insp-dot insp-dot-run insp-dot-pulse";
                      if (sa.status === "failed") return "insp-dot insp-dot-del";
                      return "insp-dot insp-dot-done";
                    };
                    const pillCls = () => {
                      if (isWaiting()) return "insp-status-pill is-waiting";
                      if (isRunning()) return "insp-status-pill is-running";
                      if (sa.status === "failed") return "insp-status-pill is-failed";
                      return "insp-status-pill is-done";
                    };
                    const statusLabel = () => {
                      if (isWaiting()) return "待介入";
                      if (isRunning()) return "运行中";
                      if (sa.status === "failed") return "失败";
                      if (sa.status === "cancelled") return "已取消";
                      return "已完成";
                    };

                    return (
                      <button
                        type="button"
                        class="insp-subagent-card"
                        data-testid={`inspector-subagent-card-${sa.subagentSessionId}`}
                        onClick={() => props.onOpenSubagent(sa.subagentSessionId)}
                      >
                        <div class="insp-subagent-top">
                          <span class="insp-subagent-title-wrap">
                            <span
                              class={dotCls()}
                              data-testid={`inspector-subagent-dot-${sa.subagentSessionId}`}
                            />
                            <span class="insp-subagent-title">{sa.title}</span>
                          </span>
                          <span class={pillCls()}>{statusLabel()}</span>
                        </div>
                        <div
                          style={{
                            display: "flex",
                            "align-items": "center",
                            gap: "6px",
                            "min-width": "0",
                          }}
                        >
                          <span
                            class="insp-driver-badge"
                            data-testid={`inspector-subagent-driver-${sa.subagentSessionId}`}
                          >
                            <DriverIcon providerId={sa.driverId} size={12} />
                            <span>{resolveDriverLabel(sa.driverId)}</span>
                          </span>
                          <span class="insp-mono-truncate" style={{ color: "var(--text-secondary)" }}>
                            {sa.summaryText}
                          </span>
                        </div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </Show>
          </Show>
        </div>
      </Show>
    </aside>
  );
}
