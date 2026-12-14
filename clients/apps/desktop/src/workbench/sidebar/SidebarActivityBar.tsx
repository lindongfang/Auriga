/**
 * 最左侧垂直活动栏（Activity Bar / Ribbon，宽 42px）：
 * - 上部高频视图入口：层级树（hierarchy）与状态优先级（priority，含待决策计数角标）；
 * - 下部低频视图入口：归档箱（archived）。
 * - 遵守单向分层与受控渲染红线（零原生 `<select>`、零 `innerHTML`）。
 */

import { Show } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import type { SidebarViewMode } from "./sidebar-model.js";

export interface SidebarActivityBarProps {
  readonly viewMode: SidebarViewMode;
  readonly attentionCount: number;
  readonly archivedCount: number;
  readonly onSelectViewMode: (mode: SidebarViewMode) => void;
  readonly onEnsureSidebarOpen?: (() => void) | undefined;
}

export function SidebarActivityBar(props: SidebarActivityBarProps) {
  const handleSelect = (mode: SidebarViewMode) => {
    props.onSelectViewMode(mode);
    props.onEnsureSidebarOpen?.();
  };

  return (
    <nav
      class="aw-activity-bar"
      aria-label="侧栏视图模式"
      data-testid="sidebar-activity-bar"
    >
      <div class="aw-activity-bar-top">
        <button
          type="button"
          class={
            props.viewMode === "hierarchy"
              ? "aw-activity-btn is-active"
              : "aw-activity-btn"
          }
          data-testid="activity-bar-mode-hierarchy"
          aria-pressed={props.viewMode === "hierarchy"}
          aria-label="层级树视图"
          title="层级树视图（环境节点 → 项目目录 → 会话）"
          onClick={() => handleSelect("hierarchy")}
        >
          <Icon name="folder-tree" size={16} />
        </button>

        <button
          type="button"
          class={
            props.viewMode === "priority"
              ? "aw-activity-btn is-active"
              : "aw-activity-btn"
          }
          data-testid="activity-bar-mode-priority"
          aria-pressed={props.viewMode === "priority"}
          aria-label="状态优先级视图"
          title="状态优先级视图（待决策 → 运行中 → 空闲/已完成）"
          onClick={() => handleSelect("priority")}
        >
          <Icon name="activity" size={16} />
          <Show when={props.attentionCount > 0}>
            <span
              class="aw-activity-badge"
              data-testid="activity-bar-attention-badge"
            >
              {props.attentionCount > 99 ? "99+" : props.attentionCount}
            </span>
          </Show>
        </button>
      </div>

      <div class="aw-activity-bar-bottom">
        <button
          type="button"
          class={
            props.viewMode === "archived"
              ? "aw-activity-btn is-active"
              : "aw-activity-btn"
          }
          data-testid="activity-bar-mode-archived"
          aria-pressed={props.viewMode === "archived"}
          aria-label="归档箱"
          title={props.archivedCount > 0 ? `归档箱 (${props.archivedCount})` : "归档箱"}
          onClick={() => handleSelect("archived")}
        >
          <Icon name="archive" size={16} />
        </button>
      </div>
    </nav>
  );
}
