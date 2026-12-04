/**
 * 可折叠模型思考块组件（零 `innerHTML`）。
 */

import { Show, createSignal } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";

export interface ReasoningBlockProps {
  readonly item: ProjectedTimelineItem;
}

export function ReasoningBlock(props: ReasoningBlockProps) {
  const [expanded, setExpanded] = createSignal(false);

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
        <span class="tl-meta-muted">{props.item.text.length} 字符</span>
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
