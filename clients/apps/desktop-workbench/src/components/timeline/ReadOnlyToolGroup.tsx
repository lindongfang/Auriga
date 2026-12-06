/**
 * 连续只读探索工具自动折叠摘要组（默认折叠，支持受展示密度联动展开，点击展开逐条查看内部 `ToolCallCard`）。
 */

import { For, Show, createEffect, createSignal } from "solid-js";
import { extractToolName, type ProjectedTimelineItem } from "@auriga/contract-client";
import { ToolCallCard } from "./ToolCallCard.js";
import type { BlobRangeLoader } from "./helpers.js";

export interface ReadOnlyToolGroupProps {
  readonly groupKey: string;
  readonly items: readonly ProjectedTimelineItem[];
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly defaultExpanded?: boolean | undefined;
}

export function ReadOnlyToolGroup(props: ReadOnlyToolGroupProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
    }
  });

  const summaryNames = () => {
    const names = props.items.map((item) => extractToolName(item.text));
    return [...new Set(names)].join(" / ");
  };

  return (
    <section
      class="tl-readonly-group"
      data-testid={`readonly-group-${props.groupKey}`}
    >
      <button
        type="button"
        class="tl-collapse-trigger"
        data-testid={`readonly-group-toggle-${props.groupKey}`}
        aria-expanded={expanded()}
        onClick={() => setExpanded((v) => !v)}
      >
        <span>
          {expanded() ? "▾" : "▸"} 已折叠 {props.items.length} 条只读探索工具（{summaryNames()}）
        </span>
        <span class="tl-meta-muted">{expanded() ? "点击收起" : "点击展开"}</span>
      </button>
      <Show when={expanded()}>
        <div
          class="tl-readonly-group-items"
          data-testid={`readonly-group-items-${props.groupKey}`}
        >
          <For each={props.items}>
            {(item) => (
              <ToolCallCard
                item={item}
                loadBlobRange={props.loadBlobRange}
                defaultExpanded={props.defaultExpanded}
              />
            )}
          </For>
        </div>
      </Show>
    </section>
  );
}
