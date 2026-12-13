/**
 * 可折叠模型思考块组件（零 `innerHTML`，支持与 4 档展示密度联动）。
 */

import { Show, createEffect, createMemo, createSignal } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";

export interface ReasoningBlockProps {
  readonly item: ProjectedTimelineItem;
  readonly defaultExpanded?: boolean | undefined;
  readonly showIcons?: boolean | undefined;
}

export function ReasoningBlock(props: ReasoningBlockProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
    }
  });

  const summaryLine = createMemo(() => {
    if (!props.item.isComplete) {
      return "思考中…";
    }
    const firstNonEmpty = props.item.text
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0);
    if (!firstNonEmpty) {
      return "已完成";
    }
    return firstNonEmpty.length > 72
      ? `${firstNonEmpty.slice(0, 72)}…`
      : firstNonEmpty;
  });

  const showIcons = () => props.showIcons ?? true;

  return (
    <section
      class="tl-card tl-card-reasoning"
      data-testid={`reasoning-block-${props.item.itemKey}`}
    >
      <button
        type="button"
        class="tl-collapse-trigger tl-reasoning-trigger"
        data-testid={`reasoning-toggle-${props.item.itemKey}`}
        aria-expanded={expanded()}
        onClick={() => setExpanded((prev) => !prev)}
      >
        <span class="tl-reasoning-main">
          <Show when={showIcons()}>
            <Icon name="brain" size={13} class="tl-reasoning-icon" />
          </Show>
          <span class="tl-reasoning-title">思考过程</span>
          <span class="tl-reasoning-summary" title={summaryLine()}>
            · {summaryLine()}
          </span>
        </span>
        <span class="tl-reasoning-meta tl-tabular">
          <span class="tl-meta-muted">{props.item.text.length} 字符</span>
          <Show
            when={showIcons()}
            fallback={
              <span class="tl-tool-chevron" aria-hidden="true">
                {expanded() ? "▴" : "▾"}
              </span>
            }
          >
            <Icon
              name={expanded() ? "chevron-up" : "chevron-down"}
              size={13}
              class="tl-tool-chevron"
            />
          </Show>
        </span>
      </button>
      <Show when={expanded()}>
        <div
          class="tl-reasoning-body selectable-content scroll-region"
          data-testid={`reasoning-body-${props.item.itemKey}`}
        >
          {props.item.text}
        </div>
      </Show>
    </section>
  );
}
