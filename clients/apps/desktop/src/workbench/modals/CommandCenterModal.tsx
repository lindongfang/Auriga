/**
 * F-07 `⌘K` / `Ctrl+K` 全局命令中心模态组件：
 * - 注册 `EscapeStack` `tier: "modal"`，遵循 LIFO 逐层剥离且绝不中断后台活跃回合；
 * - 支持 `ArrowUp` / `ArrowDown` / `Enter` 键盘上下导航与实时过滤；
 * - 跳转会话（已归档会话自动通知切至 `archived` 筛选）、打开工作区源码（已过滤二进制、已删直达 `split`）、切换主题/展示密度与直达设置标签。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type { AccessScope } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import type { CanonicalThemeScheme, DesktopPlatformTag } from "../../styles/theme.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import type { ChatDisplayDensity, SettingsTabId } from "../settings/settings-helpers.js";
import {
  buildCommandCenterItems,
  filterCommandCenterItems,
  stepCommandSelection,
  type CommandCenterItem,
  type CommandCenterSessionEntry,
  type CommandCenterWorkspaceFile,
  type WorkspaceOpenViewMode,
} from "./command-center-model.js";

export interface CommandCenterModalProps {
  readonly open: boolean;
  readonly grantedScope: AccessScope;
  readonly platform?: DesktopPlatformTag | undefined;
  readonly canCreateSession?: boolean | undefined;
  readonly canForkActiveSession?: boolean | undefined;
  readonly canReviewActiveSession?: boolean | undefined;
  readonly reviewActiveSessionHint?: string | undefined;
  readonly canToggleRightPanel?: boolean | undefined;
  readonly sessions: readonly CommandCenterSessionEntry[];
  readonly workspaceFiles: readonly CommandCenterWorkspaceFile[];
  readonly nodeLabelsById?: Readonly<Record<string, string>> | undefined;
  readonly onClose: () => void;
  readonly onNewSession?: (() => void) | undefined;
  readonly onForkSession?: (() => void) | undefined;
  readonly onReviewSession?: (() => void) | undefined;
  readonly onToggleRightPanel?: (() => void) | undefined;
  readonly onJumpSession: (input: {
    readonly nodeId: string;
    readonly sessionId: string;
    readonly archived: boolean;
    readonly autoSwitchToArchived: boolean;
  }) => void;
  readonly onOpenWorkspaceFile: (path: string, openMode: WorkspaceOpenViewMode) => void;
  readonly onSetTheme: (theme: CanonicalThemeScheme) => void;
  readonly onSetDensity: (density: ChatDisplayDensity) => void;
  readonly onOpenSettings: (tab: SettingsTabId) => void;
}

export function CommandCenterModal(props: CommandCenterModalProps) {
  const [query, setQuery] = createSignal("");
  const [selectedIndex, setSelectedIndex] = createSignal(0);
  let inputRef: HTMLInputElement | undefined;

  const allItems = createMemo(() =>
    buildCommandCenterItems({
      grantedScope: props.grantedScope,
      platform: props.platform,
      canCreateSession: props.canCreateSession,
      canForkActiveSession: props.canForkActiveSession,
      canReviewActiveSession: props.canReviewActiveSession,
      reviewActiveSessionHint: props.reviewActiveSessionHint,
      canToggleRightPanel: props.canToggleRightPanel,
      sessions: props.sessions,
      workspaceFiles: props.workspaceFiles,
      nodeLabelsById: props.nodeLabelsById,
    }),
  );

  const filteredItems = createMemo(() => filterCommandCenterItems(allItems(), query()));

  createEffect(() => {
    const len = filteredItems().length;
    if (selectedIndex() >= len) {
      setSelectedIndex(Math.max(0, len - 1));
    }
  });

  createEffect(() => {
    if (props.open) {
      setQuery("");
      setSelectedIndex(0);
      queueMicrotask(() => {
        inputRef?.focus();
      });
    }
  });

  useEscapeHandler(() =>
    props.open
      ? {
          id: "command-center-modal",
          tier: "modal",
          onEscape: props.onClose,
        }
      : null,
  );

  const executeItem = (item: CommandCenterItem) => {
    props.onClose();
    switch (item.action.kind) {
      case "new_session":
        props.onNewSession?.();
        return;
      case "fork_session":
        props.onForkSession?.();
        return;
      case "review_session":
        props.onReviewSession?.();
        return;
      case "toggle_right_panel":
        props.onToggleRightPanel?.();
        return;
      case "jump_session":
        props.onJumpSession(item.action);
        return;
      case "open_workspace_file":
        props.onOpenWorkspaceFile(item.action.path, item.action.openMode);
        return;
      case "set_theme":
        props.onSetTheme(item.action.theme);
        return;
      case "set_density":
        props.onSetDensity(item.action.density);
        return;
      case "open_settings":
        props.onOpenSettings(item.action.tab);
        return;
    }
  };

  const handleKeyDown = (e: KeyboardEvent) => {
    const list = filteredItems();
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIndex((idx) => stepCommandSelection(idx, 1, list.length));
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIndex((idx) => stepCommandSelection(idx, -1, list.length));
      return;
    }
    if (e.key === "Enter") {
      const target = list[selectedIndex()];
      if (target) {
        e.preventDefault();
        executeItem(target);
      }
    }
  };

  return (
    <Show when={props.open}>
      <div
        class="aw-cmd-backdrop"
        data-testid="command-center-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) {
            props.onClose();
          }
        }}
      >
        <section
          class="aw-cmd-modal"
          role="dialog"
          aria-modal="true"
          aria-label="全局命令中心"
          data-testid="command-center-modal"
          onKeyDown={handleKeyDown}
        >
          <div class="aw-cmd-input-row">
            <Icon name="search" size={15} />
            <input
              ref={inputRef}
              type="text"
              class="aw-cmd-input"
              placeholder="搜索项目会话、工作区源码或执行命令...（↑↓ 选择，Enter 执行）"
              data-testid="command-center-input"
              value={query()}
              onInput={(e) => {
                setQuery(e.currentTarget.value);
                setSelectedIndex(0);
              }}
            />
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="command-center-close"
              onClick={() => props.onClose()}
            >
              Esc
            </button>
          </div>

          <div
            class="aw-cmd-results scroll-region"
            role="listbox"
            aria-label="命令结果"
            data-testid="command-center-results"
          >
            <Show
              when={filteredItems().length > 0}
              fallback={
                <div class="aw-settings-desc" style={{ padding: "16px", "text-align": "center" }}>
                  无匹配命令或文件
                </div>
              }
            >
              <For each={filteredItems()}>
                {(item, idx) => (
                  <button
                    type="button"
                    role="option"
                    aria-selected={idx() === selectedIndex()}
                    class="aw-cmd-item"
                    data-selected={idx() === selectedIndex() ? "true" : "false"}
                    data-testid={`cmd-item-${item.id}`}
                    onMouseEnter={() => setSelectedIndex(idx())}
                    onClick={() => executeItem(item)}
                  >
                    <span class="aw-cmd-item-left">
                      <Icon name={item.icon} size={15} />
                      <span class="aw-cmd-item-text">
                        <span class="aw-cmd-item-title">{item.title}</span>
                        <span class="aw-cmd-item-sub">{item.subtitle}</span>
                      </span>
                    </span>
                    <Show when={idx() === selectedIndex()}>
                      <kbd class="aw-kbd">↵</kbd>
                    </Show>
                  </button>
                )}
              </For>
            </Show>
          </div>

          <footer class="aw-cmd-footer" data-testid="command-center-footer">
            <span class="aw-cmd-footer-hints">
              <span>
                <kbd class="aw-kbd">↑</kbd> <kbd class="aw-kbd">↓</kbd> 导航
              </span>
              <span>
                <kbd class="aw-kbd">Enter</kbd> 执行
              </span>
              <span>
                <kbd class="aw-kbd">Esc</kbd> 关闭
              </span>
            </span>
            <span class="aw-cmd-footer-brand">Auriga Command Center</span>
          </footer>
        </section>
      </div>
    </Show>
  );
}
