/**
 * 只读原始载荷检查器抽屉（严格纯文本 `<pre><code>` 渲染，支持 `Escape` 与关闭按钮收起，零 `innerHTML`）。
 */

import { Show, createEffect, createMemo, onCleanup } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import {
  formatTimelineItemRawJson,
  summarizeTimelineItemInspector,
} from "./timeline/inspector-helpers.js";

export interface RawInspectorDrawerProps {
  readonly open: boolean;
  readonly item: ProjectedTimelineItem | null;
  readonly onClose: () => void;
}

export function RawInspectorDrawer(props: RawInspectorDrawerProps) {
  const formattedJson = createMemo(() =>
    props.item ? formatTimelineItemRawJson(props.item) : "",
  );
  const summary = createMemo(() =>
    props.item ? summarizeTimelineItemInspector(props.item) : null,
  );

  createEffect(() => {
    if (!props.open || typeof window === "undefined") {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown);
    });
  });

  return (
    <Show when={props.open && props.item !== null}>
      <div
        class="raw-inspector-backdrop"
        data-testid="raw-inspector-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) {
            props.onClose();
          }
        }}
      >
        <aside
          class="raw-inspector-drawer"
          role="dialog"
          aria-modal="true"
          aria-label="原始载荷检查器"
          data-testid="raw-inspector-drawer"
        >
          <header class="raw-inspector-header">
            <div class="raw-inspector-title-group">
              <strong class="raw-inspector-title">原始载荷检查器 (RawInspector)</strong>
              <Show when={summary()}>
                {(meta) => (
                  <span class="tl-meta-muted">
                    key: {meta().key} · kind: {meta().kind} · turn: {meta().turnIndex} · anchor:{" "}
                    {meta().anchorSeq}
                  </span>
                )}
              </Show>
            </div>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="raw-inspector-close-btn"
              onClick={() => props.onClose()}
            >
              关闭
            </button>
          </header>

          <pre class="tl-code-block scroll-region raw-inspector-pre" data-testid="raw-inspector-json">
            <code>{formattedJson()}</code>
          </pre>
        </aside>
      </div>
    </Show>
  );
}
