/**
 * 主时间线渲染器（消费 `@auriga/contract-client` 块级投影结果并汇总渲染全部受控安全原语）。
 */

import { For, Show, createMemo, type JSX } from "solid-js";
import {
  buildRenderBlocks,
  type PermissionDecisionInput,
  type ProjectedTimelineItem,
  type SubagentTimelineState,
  type TimelineRenderBlock,
} from "@auriga/contract-client";
import { ApprovalCard } from "./ApprovalCard.js";
import { MessageCard } from "./MessageCard.js";
import { ReadOnlyToolGroup } from "./ReadOnlyToolGroup.js";
import { ReasoningBlock } from "./ReasoningBlock.js";
import { SubagentDelegationCard } from "./SubagentDelegationCard.js";
import { ToolCallCard } from "./ToolCallCard.js";
import type { BlobRangeLoader } from "./helpers.js";

export interface TimelineViewProps {
  readonly items: readonly ProjectedTimelineItem[];
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly canInteract: boolean;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onDecideApproval?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
}

function renderTimelineItem(
  item: ProjectedTimelineItem,
  props: TimelineViewProps,
): JSX.Element {
  switch (item.kind) {
    case "user_prompt":
    case "assistant_message":
      return <MessageCard item={item} />;
    case "reasoning_block":
      return <ReasoningBlock item={item} />;
    case "tool_call":
      return <ToolCallCard item={item} loadBlobRange={props.loadBlobRange} />;
    case "approval_card":
      return item.approvalCard ? (
        <ApprovalCard
          itemKey={item.itemKey}
          approval={item.approvalCard}
          canInteract={props.canInteract}
          onDecide={props.onDecideApproval}
        />
      ) : (
        <MessageCard item={item} />
      );
    case "subagent_delegation":
      return item.delegation ? (
        <SubagentDelegationCard
          item={item}
          delegation={item.delegation}
          subagentTimelines={props.subagentTimelines}
          canInteract={props.canInteract}
          loadBlobRange={props.loadBlobRange}
          onDecideApproval={props.onDecideApproval}
          onExpandSubagent={props.onExpandSubagent}
          onLoadMoreSubagent={props.onLoadMoreSubagent}
        />
      ) : (
        <MessageCard item={item} />
      );
    case "unknown":
    default:
      return <MessageCard item={item} />;
  }
}

export function TimelineView(props: TimelineViewProps) {
  let prevByKey = new Map<string, TimelineRenderBlock>();

  // 按 block.key 复用未变化条目的块包装引用，避免主列表新增条目时销毁重建已展开子会话/工具卡。
  const blocks = createMemo(() => {
    const raw = buildRenderBlocks(props.items);
    const nextByKey = new Map<string, TimelineRenderBlock>();
    const stabilized = raw.map((block) => {
      const prev = prevByKey.get(block.key);
      if (prev && prev.kind === block.kind) {
        if (
          prev.kind === "item" &&
          block.kind === "item" &&
          prev.item === block.item
        ) {
          nextByKey.set(block.key, prev);
          return prev;
        }
        if (
          prev.kind === "readonly_tool_group" &&
          block.kind === "readonly_tool_group" &&
          prev.items.length === block.items.length &&
          prev.items.every((it, idx) => it === block.items[idx])
        ) {
          nextByKey.set(block.key, prev);
          return prev;
        }
      }
      nextByKey.set(block.key, block);
      return block;
    });
    prevByKey = nextByKey;
    return stabilized;
  });

  return (
    <div class="tl-list" data-testid="timeline-view">
      <For each={blocks()}>
        {(block) =>
          block.kind === "readonly_tool_group" ? (
            <ReadOnlyToolGroup
              groupKey={block.key}
              items={block.items}
              loadBlobRange={props.loadBlobRange}
            />
          ) : (
            <div class="tl-item-wrap">
              {renderTimelineItem(block.item, props)}
              <Show when={props.onInspectRaw}>
                <div class="tl-item-inspect-row">
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact"
                    data-testid={`inspect-raw-${block.item.itemKey}`}
                    onClick={() => props.onInspectRaw?.(block.item)}
                  >
                    原始载荷
                  </button>
                </div>
              </Show>
            </div>
          )
        }
      </For>
    </div>
  );
}
