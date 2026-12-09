/**
 * 项目目录行右键 / 「更多（...）」操作菜单（视口防溢出定位、全局 `floating_menu` Escape 栈接入）。
 */

import { Show, createMemo, onCleanup, onMount } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { clampContextMenuPosition } from "./sidebar-model.js";

export interface DirectoryContextMenuTarget {
  readonly nodeId: string;
  readonly dirKey: string;
  readonly workspacePath: string;
  readonly displayName: string;
  readonly pinned: boolean;
  readonly collapsed: boolean;
  readonly x: number;
  readonly y: number;
}

export interface DirectoryContextMenuProps {
  readonly target: DirectoryContextMenuTarget | null;
  readonly connected: boolean;
  readonly canRead: boolean;
  readonly canWrite: boolean;
  readonly disabledExternalReason: string | null;
  readonly onClose: () => void;
  readonly onBrowseExternal: (target: DirectoryContextMenuTarget) => void;
  readonly onNewSession: (nodeId: string, workspacePath: string) => void;
  readonly onTogglePin: (dirKey: string) => void;
  readonly onToggleCollapse: (dirKey: string) => void;
}

export function DirectoryContextMenu(props: DirectoryContextMenuProps) {
  let menuEl: HTMLDivElement | undefined;

  useEscapeHandler(() =>
    props.target
      ? {
          id: "sidebar-directory-context-menu",
          tier: "floating_menu",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  onMount(() => {
    const handlePointerDown = (event: PointerEvent) => {
      if (!props.target) {
        return;
      }
      const targetNode = event.target;
      if (menuEl && targetNode instanceof Node && menuEl.contains(targetNode)) {
        return;
      }
      props.onClose();
    };
    window.addEventListener("pointerdown", handlePointerDown, { capture: true });
    onCleanup(() => {
      window.removeEventListener("pointerdown", handlePointerDown, { capture: true });
    });
  });

  const clampedPos = createMemo(() => {
    if (!props.target) {
      return { x: 8, y: 8 };
    }
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    return clampContextMenuPosition(props.target.x, props.target.y, vw, vh, 220, 180);
  });

  const canBrowseExternal = () => props.connected && props.canRead;

  return (
    <Show when={props.target}>
      {(ctx) => (
        <div
          ref={(el) => {
            menuEl = el;
          }}
          role="menu"
          class="aw-context-menu aw-dir-context-menu"
          data-testid="directory-context-menu"
          style={{
            left: `${clampedPos().x}px`,
            top: `${clampedPos().y}px`,
          }}
        >
          <button
            type="button"
            role="menuitem"
            class="aw-context-menu-item"
            data-testid="dir-context-menu-browse-external"
            disabled={!canBrowseExternal()}
            title={
              props.disabledExternalReason ?? "查看该目录下其他驱动的历史会话"
            }
            onClick={() => {
              const current = ctx();
              props.onClose();
              props.onBrowseExternal(current);
            }}
          >
            <Icon name="history" size={14} />
            <span>浏览 / 导入外部会话…</span>
          </button>

          <div class="aw-context-menu-sep" />

          <Show when={props.connected && props.canWrite}>
            <button
              type="button"
              role="menuitem"
              class="aw-context-menu-item"
              data-testid="dir-context-menu-new-session"
              onClick={() => {
                const current = ctx();
                props.onClose();
                props.onNewSession(current.nodeId, current.workspacePath);
              }}
            >
              <Icon name="plus" size={14} />
              <span>在此目录新建会话</span>
            </button>
          </Show>

          <button
            type="button"
            role="menuitem"
            class="aw-context-menu-item"
            data-testid="dir-context-menu-toggle-pin"
            onClick={() => {
              const current = ctx();
              props.onClose();
              props.onTogglePin(current.dirKey);
            }}
          >
            <Icon name="pin" size={14} />
            <span>{ctx().pinned ? "取消置顶" : "置顶项目"}</span>
          </button>

          <button
            type="button"
            role="menuitem"
            class="aw-context-menu-item"
            data-testid="dir-context-menu-toggle-collapse"
            onClick={() => {
              const current = ctx();
              props.onClose();
              props.onToggleCollapse(current.dirKey);
            }}
          >
            <Icon name={ctx().collapsed ? "folder-open" : "folder"} size={14} />
            <span>{ctx().collapsed ? "展开目录" : "折叠目录"}</span>
          </button>
        </div>
      )}
    </Show>
  );
}
