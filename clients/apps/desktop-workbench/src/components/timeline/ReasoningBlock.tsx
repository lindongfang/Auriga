/**
 * 可折叠模型思考块组件（零 `innerHTML`，支持与 4 档展示密度联动）。
 */

import { Show, createEffect, createSignal } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";

export interface ReasoningBlockProps {
  readonly item: ProjectedTimelineItem;
  readonly defaultExpanded?: boolean | undefined;
}

export function ReasoningBlock(props: ReasoningBlockProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
    }
  });

  return (
    <section
      class="tl-card tl-card-reasoning"
      data-testid={`reasoning-block-${props.item.itemKey}`}
    >
      <button
        type="button"
        class="tl-collapse-trigger"
        data-testid={`reasoning-toggle-${props.item.itemKey}`}
        aria-expanded={expanded()}
        onClick={() => setExpanded((prev) => !prev)}
      >
        <span>
          {expanded() ? "▾" : "▸"} 思考过程（{props.item.isComplete ? "已完成" : "思考中…"}）
        </span>
        <span class="tl-meta-muted tl-tabular">{props.item.text.length} 字符</span>
      </button>
      <Show when={expanded()}>
        <pre
          class="tl-reasoning-body selectable-content scroll-region"
          data-testid={`reasoning-body-${props.item.itemKey}`}
        >
          {props.item.text}
        </pre>
      </Show>
    </section>
  );
}
