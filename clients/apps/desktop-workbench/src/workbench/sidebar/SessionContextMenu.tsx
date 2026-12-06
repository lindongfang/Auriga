/**
 * 会话行右键 / 三点菜单（视口防溢出定位、全局 `floating_menu` Escape 栈接入）。
 */

import { Show, createMemo, onCleanup, onMount } from "solid-js";
import type { SessionSummary } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import { clampContextMenuPosition } from "./sidebar-model.js";

export interface SessionContextMenuTarget {
  readonly nodeId: string;
  readonly session: SessionSummary;
  readonly x: number;
  readonly y: number;
}

export interface SessionContextMenuProps {
  readonly target: SessionContextMenuTarget | null;
  readonly canWrite: boolean;
  readonly isExternalPreviewLocked: boolean;
  readonly onClose: () => void;
  readonly onRename: (nodeId: string, session: SessionSummary) => void;
  readonly onFork: (nodeId: string, session: SessionSummary) => void;
  readonly onArchive: (nodeId: string, session: SessionSummary) => void;
  readonly onUnarchive: (nodeId: string, session: SessionSummary) => void;
  readonly onDeleteHard: (nodeId: string, session: SessionSummary) => void;
}

export function SessionContextMenu(props: SessionContextMenuProps) {
  let menuEl: HTMLDivElement | undefined;

  useEscapeHandler(() =>
    props.target
      ? {
          id: "sidebar-session-context-menu",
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
    return clampContextMenuPosition(props.target.x, props.target.y, vw, vh);
  });

  return (
    <Show when={props.target}>
      {(ctx) => (
        <div
          ref={(el) => {
            menuEl = el;
          }}
          role="menu"
          class="aw-context-menu"
          data-testid="session-context-menu"
          style={{
            left: `${clampedPos().x}px`,
            top: `${clampedPos().y}px`,
          }}
        >
          <button
            type="button"
            role="menuitem"
            class="aw-context-menu-item"
            data-testid="context-menu-rename"
            disabled={!props.canWrite}
            onClick={() => {
              const current = ctx();
              props.onClose();
              props.onRename(current.nodeId, current.session);
            }}
          >
            <Icon name="pencil" size={14} />
            <span>重命名</span>
          </button>

          <Show when={!ctx().session.archived}>
            <button
              type="button"
              role="menuitem"
              class="aw-context-menu-item"
              data-testid="context-menu-fork"
              disabled={!props.canWrite || props.isExternalPreviewLocked}
              title={
                props.isExternalPreviewLocked
                  ? "当前处于外部只读预览，请先登记并接管后再 Fork"
                  : "创建分叉会话"
              }
              onClick={() => {
                const current = ctx();
                props.onClose();
                props.onFork(current.nodeId, current.session);
              }}
            >
              <Icon name="git-fork" size={14} />
              <span>Fork</span>
            </button>
          </Show>

          <div class="aw-context-menu-sep" />

          <Show
            when={ctx().session.archived}
            fallback={
              <button
                type="button"
                role="menuitem"
                class="aw-context-menu-item"
                data-testid="context-menu-archive"
                disabled={!props.canWrite}
                onClick={() => {
                  const current = ctx();
                  props.onClose();
                  props.onArchive(current.nodeId, current.session);
                }}
              >
                <Icon name="archive" size={14} />
                <span>归档</span>
              </button>
            }
          >
            <button
              type="button"
              role="menuitem"
              class="aw-context-menu-item"
              data-testid="context-menu-unarchive"
              disabled={!props.canWrite}
              onClick={() => {
                const current = ctx();
                props.onClose();
                props.onUnarchive(current.nodeId, current.session);
              }}
            >
              <Icon name="archive-restore" size={14} />
              <span>取消归档</span>
            </button>
          </Show>

          <button
            type="button"
            role="menuitem"
            class="aw-context-menu-item is-danger"
            data-testid="context-menu-delete-hard"
            disabled={!props.canWrite}
            onClick={() => {
              const current = ctx();
              props.onClose();
              props.onDeleteHard(current.nodeId, current.session);
            }}
          >
            <Icon name="trash-2" size={14} />
            <span>彻底删除</span>
          </button>
        </div>
      )}
    </Show>
  );
}
