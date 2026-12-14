/**
 * 会话顶栏组件（Rank 3 画布容器）：
 * - 左侧展示环境节点状态胶囊、会话标题、Git 分支与增删统计胶囊（点击弹出物理工作区拓扑详情与 Fork 入口）；
 * - 右侧展示 4 档过程展示密度切换按钮与 Popover；
 * - 两个 Popover 均通过 `useEscapeHandler` 接入 F-01 全局 LIFO `Escape` 焦点栈。
 */

import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import type { SessionSummary } from "@auriga/contract-client";
import {
  CHAT_DISPLAY_MODES,
  getChatDisplayModeMeta,
  type ChatDisplayMode,
} from "../../components/timeline/density.js";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  resolveConversationStatusMeta,
  type ConversationHeaderStatus,
  type WorkspaceTopologySummary,
} from "./conversation-model.js";

export interface ConversationHeaderProps {
  readonly nodeLabel: string;
  readonly nodeKind: "local" | "remote";
  readonly nodeConnected: boolean;
  readonly session: SessionSummary | null;
  readonly sessionStatus?: ConversationHeaderStatus | undefined;
  readonly topology: WorkspaceTopologySummary;
  readonly displayMode: ChatDisplayMode;
  readonly canFork: boolean;
  readonly onChangeDisplayMode: (mode: ChatDisplayMode) => void;
  readonly onForkWorktree?: (() => void) | undefined;
  readonly onCopyText?: ((text: string) => void) | undefined;
}

export function ConversationHeader(props: ConversationHeaderProps) {
  const [topologyOpen, setTopologyOpen] = createSignal(false);
  const [modeMenuOpen, setModeMenuOpen] = createSignal(false);
  const [copiedPath, setCopiedPath] = createSignal(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  onCleanup(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });

  const activeModeMeta = createMemo(() =>
    getChatDisplayModeMeta(props.displayMode),
  );

  useEscapeHandler(() =>
    topologyOpen()
      ? {
          id: "conversation:worktree-topology-popover",
          tier: "floating_menu",
          isActive: () => topologyOpen(),
          onEscape: () => setTopologyOpen(false),
        }
      : null,
  );

  useEscapeHandler(() =>
    modeMenuOpen()
      ? {
          id: "conversation:display-mode-popover",
          tier: "floating_menu",
          isActive: () => modeMenuOpen(),
          onEscape: () => setModeMenuOpen(false),
        }
      : null,
  );

  const toggleTopology = () => {
    const next = !topologyOpen();
    setTopologyOpen(next);
    if (next) {
      setModeMenuOpen(false);
    }
  };

  const toggleModeMenu = () => {
    const next = !modeMenuOpen();
    setModeMenuOpen(next);
    if (next) {
      setTopologyOpen(false);
    }
  };

  const handleCopyPhysicalPath = async () => {
    const targetPath = props.topology.physicalPath;
    if (!targetPath || targetPath === "-") {
      return;
    }
    if (props.onCopyText) {
      props.onCopyText(targetPath);
    } else if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(targetPath);
      } catch {
        // 剪贴板不可用时保留局部视觉反馈。
      }
    }
    setCopiedPath(true);
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => setCopiedPath(false), 1500);
  };

  const isNonDefaultMode = () => props.displayMode !== "all";

  const sessionTitle = () =>
    props.session?.title?.trim() ||
    props.session?.sessionId ||
    "未选择会话";

  const statusMeta = createMemo(() => {
    if (props.sessionStatus) {
      return resolveConversationStatusMeta(props.sessionStatus);
    }
    if (props.session?.isRunning) {
      return resolveConversationStatusMeta("running");
    }
    if ((props.session?.pendingApprovals ?? 0) > 0) {
      return resolveConversationStatusMeta("approval");
    }
    return resolveConversationStatusMeta(props.session ? "done" : "idle");
  });

  const nodePillClass = () => {
    if (!props.nodeConnected) {
      return "conv-node-pill conv-node-disconnected";
    }
    return props.nodeKind === "remote"
      ? "conv-node-pill conv-node-connected conv-node-remote"
      : "conv-node-pill conv-node-connected conv-node-local";
  };

  const nodePillLabel = () => {
    if (!props.nodeConnected && !props.nodeLabel.includes("断连")) {
      return `${props.nodeLabel} · 断连`;
    }
    return props.nodeLabel;
  };

  return (
    <header class="conv-header" data-testid="conversation-header">
      <div class="conv-header-left">
        <span
          class={nodePillClass()}
          data-testid="conv-node-pill"
          title={`运行环境：${props.nodeLabel}`}
        >
          <Icon
            name={
              !props.nodeConnected
                ? "wifi-off"
                : props.nodeKind === "local"
                  ? "laptop"
                  : "server"
            }
            size={12}
          />
          <span>{nodePillLabel()}</span>
        </span>

        <Show when={props.session}>
          <span class="conv-title-group">
            <span
              class={
                statusMeta().pulse
                  ? "conv-session-status-dot is-pulse"
                  : "conv-session-status-dot"
              }
              data-testid="conv-session-status-dot"
              data-status={statusMeta().status}
              data-pulse={statusMeta().pulse ? "true" : "false"}
              role="img"
              aria-label={`会话状态：${statusMeta().label}`}
              title={`会话状态：${statusMeta().label}`}
            />
            <h2
              class="conv-title"
              data-testid="conv-session-title"
              title={sessionTitle()}
            >
              {sessionTitle()}
            </h2>
          </span>
        </Show>

        <div class="conv-popover-anchor">
          <button
            type="button"
            class="conv-topology-pill"
            data-testid="conv-topology-trigger"
            aria-expanded={topologyOpen()}
            title="查看工作区拓扑详情或基于当前分支 Fork 新 Worktree"
            onClick={toggleTopology}
          >
            <Icon
              name={props.topology.isWorktree ? "git-branch" : "folder"}
              size={12}
              class={
                props.topology.isWorktree
                  ? "conv-topology-icon is-worktree"
                  : "conv-topology-icon"
              }
            />
            <span class="conv-branch-name">{props.topology.branchLabel}</span>
            <Show
              when={
                props.topology.additions > 0 || props.topology.deletions > 0
              }
            >
              <span class="conv-diff-pills tl-tabular">
                <Show when={props.topology.additions > 0}>
                  <span class="tl-stat-add">+{props.topology.additions}</span>
                </Show>
                <Show when={props.topology.deletions > 0}>
                  <span class="tl-stat-del">-{props.topology.deletions}</span>
                </Show>
              </span>
            </Show>
          </button>

          <Show when={topologyOpen()}>
            <div
              class="conv-popover conv-popover-left"
              role="dialog"
              aria-label="物理工作区拓扑详情"
              data-testid="conv-topology-popover"
            >
              <div class="conv-popover-title-row">
                <strong>工作区拓扑详情</strong>
                <span class="conv-topology-tag">
                  {props.topology.isWorktree ? "独立 Worktree" : "目录直连"}
                </span>
              </div>
              <dl class="conv-topology-meta">
                <div>
                  <dt>所属节点</dt>
                  <dd>{props.nodeLabel}</dd>
                </div>
                <div>
                  <dt>分支</dt>
                  <dd>{props.topology.branchLabel}</dd>
                </div>
                <div>
                  <dt>物理路径</dt>
                  <dd class="selectable-content">{props.topology.physicalPath}</dd>
                </div>
                <div>
                  <dt>本轮变更</dt>
                  <dd class="tl-tabular">
                    {props.topology.changedFileCount} 个文件（+{props.topology.additions} / -{props.topology.deletions}）
                  </dd>
                </div>
              </dl>
              <Show when={props.topology.worktreeCleaned}>
                <div class="tl-meta-muted">
                  关联独立 Worktree 已清理（仅保留只读历史）。
                </div>
              </Show>
              <div class="conv-popover-actions">
                <button
                  type="button"
                  class="desktop-button tl-btn-compact conv-popover-copy-btn"
                  data-testid="conv-topology-copy-path-btn"
                  disabled={!props.topology.physicalPath || props.topology.physicalPath === "-"}
                  onClick={() => void handleCopyPhysicalPath()}
                >
                  <Icon name={copiedPath() ? "check" : "copy"} size={12} />
                  <span>{copiedPath() ? "已复制路径" : "复制路径"}</span>
                </button>
                <Show when={props.canFork && props.onForkWorktree}>
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact"
                    data-testid="conv-topology-fork-btn"
                    onClick={() => {
                      setTopologyOpen(false);
                      props.onForkWorktree?.();
                    }}
                  >
                    <Icon name="git-fork" size={13} />
                    <span>Fork 新 Worktree</span>
                  </button>
                </Show>
              </div>
            </div>
          </Show>
        </div>
      </div>

      <div class="conv-header-right">
        <div class="conv-popover-anchor">
          <button
            type="button"
            class={
              isNonDefaultMode()
                ? "conv-mode-trigger conv-mode-trigger-active"
                : "conv-mode-trigger"
            }
            data-testid="conv-display-mode-trigger"
            data-active={isNonDefaultMode() ? "true" : "false"}
            aria-expanded={modeMenuOpen()}
            onClick={toggleModeMenu}
          >
            <Icon name={activeModeMeta().icon} size={13} />
            <span>{activeModeMeta().shortLabel}</span>
            <Icon name="chevron-down" size={12} />
          </button>

          <Show when={modeMenuOpen()}>
            <div
              class="conv-popover conv-popover-right"
              role="menu"
              aria-label="过程展示密度"
              data-testid="conv-display-mode-popover"
            >
              <div class="conv-popover-title-row">
                <strong>对话过程展示模式</strong>
              </div>
              <div class="conv-mode-list">
                <For each={CHAT_DISPLAY_MODES}>
                  {(modeItem) => {
                    const isSelected = () => props.displayMode === modeItem.id;
                    return (
                      <button
                        type="button"
                        role="menuitemradio"
                        aria-checked={isSelected()}
                        class={
                          isSelected()
                            ? "conv-mode-option conv-mode-option-active"
                            : "conv-mode-option"
                        }
                        data-testid={`conv-mode-option-${modeItem.id}`}
                        onClick={() => {
                          props.onChangeDisplayMode(modeItem.id);
                          setModeMenuOpen(false);
                        }}
                      >
                        <div class="conv-mode-option-head">
                          <span class="conv-mode-option-name">
                            <Icon name={modeItem.icon} size={14} />
                            <span>{modeItem.shortLabel}</span>
                            <span class="tl-meta-muted">· {modeItem.label}</span>
                          </span>
                          <Show when={isSelected()}>
                            <Icon name="check" size={13} />
                          </Show>
                        </div>
                        <div class="conv-mode-option-desc">
                          {modeItem.description}
                        </div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </div>
          </Show>
        </div>
      </div>
    </header>
  );
}
