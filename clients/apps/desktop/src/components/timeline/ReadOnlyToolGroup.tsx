/**
 * 连续只读探索工具自动折叠摘要组（默认折叠，支持受展示密度联动展开，点击展开逐条查看内部紧凑 `ToolCallCard`）。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { extractToolName, type ProjectedTimelineItem } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { ToolCallCard } from "./ToolCallCard.js";
import type { ChatDisplayMode } from "./density.js";
import { formatReadOnlyGroupDuration, type BlobRangeLoader } from "./helpers.js";

export interface ReadOnlyToolGroupProps {
  readonly groupKey: string;
  readonly items: readonly ProjectedTimelineItem[];
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly defaultExpanded?: boolean | undefined;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly showIcons?: boolean | undefined;
}

export function ReadOnlyToolGroup(props: ReadOnlyToolGroupProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
    }
  });

  const summaryNames = createMemo(() => {
    const names = props.items.map((item) => extractToolName(item.text));
    return [...new Set(names)].join(" · ");
  });

  const totalDuration = createMemo(() => formatReadOnlyGroupDuration(props.items));
  const showIcons = () => props.showIcons ?? true;

  return (
    <section
      class="tl-readonly-group"
      data-testid={`readonly-group-${props.groupKey}`}
    >
      <button
        type="button"
        class="tl-collapse-trigger tl-readonly-group-trigger"
        data-testid={`readonly-group-toggle-${props.groupKey}`}
        aria-expanded={expanded()}
        onClick={() => setExpanded((v) => !v)}
      >
        <span class="tl-readonly-group-main">
          <Show when={showIcons()}>
            <Icon
              name="search-code"
              size={13}
              class="tl-readonly-group-icon"
            />
          </Show>
          <span class="tl-readonly-group-title">
            {expanded() ? "已展开" : "已折叠"} {props.items.length} 条只读探索工具
          </span>
          <span class="tl-readonly-group-tools" title={summaryNames()}>
            ({summaryNames()})
          </span>
        </span>
        <span class="tl-readonly-group-meta tl-tabular">
          <Show when={totalDuration()}>
            {(dur) => <span class="tl-tool-duration">{dur()}</span>}
          </Show>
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
          class="tl-readonly-group-items"
          data-testid={`readonly-group-items-${props.groupKey}`}
        >
          <For each={props.items}>
            {(item) => (
              <ToolCallCard
                item={item}
                loadBlobRange={props.loadBlobRange}
                defaultExpanded={props.defaultExpanded}
                displayMode={props.displayMode}
                showIcons={showIcons()}
                compactInGroup={true}
              />
            )}
          </For>
        </div>
      </Show>
    </section>
  );
}
