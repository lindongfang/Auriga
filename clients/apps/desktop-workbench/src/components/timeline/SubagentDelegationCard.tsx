/**
 * 父步骤内子 Agent 委派正序分页展开卡片（支持递归嵌套子委派与按需“加载更多”）。
 */

import { For, Show, createSignal, type JSX } from "solid-js";
import {
  buildRenderBlocks,
  type PermissionDecisionInput,
  type ProjectedTimelineItem,
  type SubagentDelegationPayload,
  type SubagentTimelineState,
} from "@auriga/contract-client";
import { ApprovalCard } from "./ApprovalCard.js";
import { MessageCard } from "./MessageCard.js";
import { ReadOnlyToolGroup } from "./ReadOnlyToolGroup.js";
import { ReasoningBlock } from "./ReasoningBlock.js";
import { ToolCallCard } from "./ToolCallCard.js";
import type { BlobRangeLoader } from "./helpers.js";

export interface SubagentDelegationCardProps {
  readonly item: ProjectedTimelineItem;
  readonly delegation: SubagentDelegationPayload;
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly canInteract: boolean;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onDecideApproval?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
}

function renderSubItem(
  item: ProjectedTimelineItem,
  props: SubagentDelegationCardProps,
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

export function SubagentDelegationCard(props: SubagentDelegationCardProps) {
  const [expanded, setExpanded] = createSignal(false);
  const [loading, setLoading] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);

  const subState = () => props.subagentTimelines[props.delegation.subagentSessionId];
  const blocks = () => buildRenderBlocks(subState()?.items ?? []);

  const handleToggle = async () => {
    const nextExpanded = !expanded();
    setExpanded(nextExpanded);
    if (nextExpanded && !subState()?.hasLoadedHistory && props.onExpandSubagent) {
      setLoading(true);
      setErrorMsg(null);
      try {
        await props.onExpandSubagent(props.delegation.subagentSessionId);
      } catch (err) {
        setErrorMsg(err instanceof Error ? err.message : String(err));
      } finally {
        setLoading(false);
      }
    }
  };

  const handleLoadMore = async () => {
    if (!props.onLoadMoreSubagent || loading()) {
      return;
    }
    setLoading(true);
    setErrorMsg(null);
    try {
      await props.onLoadMoreSubagent(props.delegation.subagentSessionId);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <section
      class="tl-card tl-card-subagent"
      data-testid={`subagent-card-${props.delegation.subagentSessionId}`}
    >
      <button
        type="button"
        class="tl-collapse-trigger"
        data-testid={`subagent-toggle-${props.delegation.subagentSessionId}`}
        aria-expanded={expanded()}
        onClick={() => void handleToggle()}
      >
        <span>
          {expanded() ? "▾" : "▸"} 子 Agent：{props.delegation.title}（{props.delegation.subagentSessionId}）
        </span>
        <span class="tl-meta-muted">状态: {props.delegation.status}</span>
      </button>

      <Show when={expanded()}>
        <div
          class="tl-subagent-body"
          data-testid={`subagent-body-${props.delegation.subagentSessionId}`}
        >
          <Show when={loading() && blocks().length === 0}>
            <div class="tl-meta-muted">正在加载子会话历史步骤…</div>
          </Show>
          <Show when={errorMsg()}>
            {(msg) => <div class="tl-error-note">{msg()}</div>}
          </Show>

          <For each={blocks()}>
            {(block) =>
              block.kind === "readonly_tool_group" ? (
                <ReadOnlyToolGroup
                  groupKey={block.key}
                  items={block.items}
                  loadBlobRange={props.loadBlobRange}
                />
              ) : (
                renderSubItem(block.item, props)
              )
            }
          </For>

          <Show when={subState()?.nextCursorTurn !== null && subState()?.nextCursorTurn !== undefined}>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid={`subagent-load-more-${props.delegation.subagentSessionId}`}
              disabled={loading()}
              onClick={() => void handleLoadMore()}
            >
              {loading() ? "加载中…" : "加载更多子步骤"}
            </button>
          </Show>
        </div>
      </Show>
    </section>
  );
}
