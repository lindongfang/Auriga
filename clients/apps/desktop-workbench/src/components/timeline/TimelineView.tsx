/**
 * 主会话与子 Agent 1:1 共用结构化时间线渲染器：
 * - 消费 4 档过程展示密度过滤器 `buildTimelineDisplayEntries`；
 * - 完整分发 `MessageCard`、`ReasoningBlock`、`ToolCallCard`、`ReadOnlyToolGroup`、
 *   `PlanChecklistCard`、`TurnFileChangesCard`、`ElicitationCard`、`ApprovalCard` 与 `SubagentDelegationCard`；
 * - 按 `entry.key` 复用未变化条目的对象引用，避免新增增量时销毁重建已展开卡片；
 * - 若设置 `delegationIds`，严格按绑定的委派标识集合过滤子代理卡片。
 */

import { For, Show, createMemo, createSignal, type JSX } from "solid-js";
import type {
  ElicitationDecisionInput,
  FileDiffEntry,
  FileDiffPayload,
  PermissionDecisionInput,
  ProjectedTimelineItem,
  SessionTreePendingGates,
  SubagentTimelineState,
  TurnUsagePayload,
} from "@auriga/contract-client";
import { ApprovalCard } from "./ApprovalCard.js";
import {
  buildTimelineDisplayEntries,
  type ChatDisplayMode,
  type TimelineDisplayEntry,
} from "./density.js";
import { ElicitationCard } from "./ElicitationCard.js";
import {
  formatTurnUsageSummary,
  itemHasInternalRawButton,
  type BlobRangeLoader,
} from "./helpers.js";
import { MessageCard } from "./MessageCard.js";
import { PlanChecklistCard } from "./PlanChecklistCard.js";
import { ReadOnlyToolGroup } from "./ReadOnlyToolGroup.js";
import { ReasoningBlock } from "./ReasoningBlock.js";
import { SubagentDelegationCard } from "./SubagentDelegationCard.js";
import { ToolCallCard } from "./ToolCallCard.js";
import { TurnFileChangesCard } from "./TurnFileChangesCard.js";
import { Icon } from "../ui/Icon.js";

export interface TimelineViewProps {
  readonly items: readonly ProjectedTimelineItem[];
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly canInteract: boolean;
  readonly testId?: string | undefined;
  readonly showIcons?: boolean | undefined;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly isSubagent?: boolean | undefined;
  readonly providerId?: string | undefined;
  readonly modelLabel?: string | undefined;
  readonly durationLabel?: string | undefined;
  readonly supportsFork?: boolean | undefined;
  readonly supportsRevert?: boolean | undefined;
  readonly pendingGates?: SessionTreePendingGates | null | undefined;
  readonly highlightedItemKey?: string | null | undefined;
  readonly autoExpandedSubagentIds?: ReadonlySet<string> | undefined;
  readonly delegationIds?: ReadonlySet<string> | undefined;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onDecideApproval?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onRespondElicitation?:
    | ((elicitationId: string, decision: ElicitationDecisionInput) => Promise<void>)
    | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileDiff?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload) => void)
    | undefined;
  readonly onJumpToSubagent?: ((subagentSessionId: string) => void) | undefined;
  readonly onOpenSubagentModal?: ((subagentSessionId: string) => void) | undefined;
  readonly onForkFromItem?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onRevertMessage?:
    | ((item: ProjectedTimelineItem, nextText: string) => Promise<void> | void)
    | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
  readonly onCopyMessage?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileRef?: ((refSpec: string) => void) | undefined;
}

function renderTimelineItem(
  item: ProjectedTimelineItem,
  associatedTurnUsage: TurnUsagePayload | undefined,
  props: TimelineViewProps,
): JSX.Element {
  const showIcons = () => props.showIcons ?? (props.displayMode !== undefined);
  switch (item.kind) {
    case "user_prompt":
    case "assistant_message":
      return (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          providerId={props.providerId}
          modelLabel={props.modelLabel}
          durationLabel={
            item.kind === "assistant_message" && item.isComplete
              ? props.durationLabel
              : undefined
          }
          turnUsage={
            props.displayMode === "zen"
              ? null
              : (associatedTurnUsage ?? item.turnUsage)
          }
          isSubagent={props.isSubagent}
          isReadOnly={!props.canInteract}
          supportsFork={props.supportsFork}
          supportsRevert={props.supportsRevert}
          onCopyCode={props.onCopyCode}
          onCopyMessage={props.onCopyMessage}
          onForkFromItem={props.onForkFromItem}
          onRevertMessage={props.onRevertMessage}
          onInspectRaw={props.onInspectRaw}
          onOpenFileRef={props.onOpenFileRef}
        />
      );
    case "reasoning_block":
      return (
        <ReasoningBlock
          item={item}
          defaultExpanded={(props.displayMode ?? "all") === "expanded"}
        />
      );
    case "tool_call":
      return (
        <ToolCallCard
          item={item}
          loadBlobRange={props.loadBlobRange}
          defaultExpanded={(props.displayMode ?? "all") === "expanded"}
          displayMode={props.displayMode}
          showIcons={showIcons()}
        />
      );
    case "plan_checklist":
      return item.planChecklist ? (
        <PlanChecklistCard
          itemKey={item.itemKey}
          checklist={item.planChecklist}
          defaultExpanded={true}
          showIcons={showIcons()}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "file_diff":
      return item.fileDiff ? (
        <TurnFileChangesCard
          itemKey={item.itemKey}
          fileDiff={item.fileDiff}
          showIcons={showIcons()}
          onOpenFileDiff={props.onOpenFileDiff}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "elicitation_card":
      return item.elicitationCard ? (
        <ElicitationCard
          itemKey={item.itemKey}
          elicitation={item.elicitationCard}
          canInteract={props.canInteract}
          showIcons={showIcons()}
          onRespond={props.onRespondElicitation}
          onJumpToSubagent={props.onJumpToSubagent}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "approval_card":
      return item.approvalCard ? (
        <ApprovalCard
          itemKey={item.itemKey}
          approval={item.approvalCard}
          canInteract={props.canInteract}
          showIcons={showIcons()}
          itemText={item.text}
          fileDiff={item.fileDiff}
          onDecide={props.onDecideApproval}
          onJumpToSubagent={props.onJumpToSubagent}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "subagent_delegation":
      return item.delegation ? (
        <SubagentDelegationCard
          item={item}
          delegation={item.delegation}
          subagentTimelines={props.subagentTimelines}
          canInteract={props.canInteract}
          displayMode={props.displayMode}
          defaultExpanded={(props.displayMode ?? "all") === "expanded"}
          providerId={props.providerId}
          modelLabel={props.modelLabel}
          pendingGates={props.pendingGates}
          highlightedItemKey={props.highlightedItemKey}
          autoExpandedSubagentIds={props.autoExpandedSubagentIds}
          loadBlobRange={props.loadBlobRange}
          onDecideApproval={props.onDecideApproval}
          onRespondElicitation={props.onRespondElicitation}
          onExpandSubagent={props.onExpandSubagent}
          onLoadMoreSubagent={props.onLoadMoreSubagent}
          onInspectRaw={props.onInspectRaw}
          onOpenFileDiff={props.onOpenFileDiff}
          onJumpToSubagent={props.onJumpToSubagent}
          onOpenSubagentModal={props.onOpenSubagentModal}
          onCopyCode={props.onCopyCode}
          onCopyMessage={props.onCopyMessage}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "turn_usage": {
      const summaryText = item.turnUsage
        ? formatTurnUsageSummary(item.turnUsage)
        : item.text.trim() || "本轮用量";
      return (
        <aside
          class="tl-usage-inline-row"
          data-testid={`timeline-item-${item.itemKey}`}
          data-kind={item.kind}
        >
          <div class="tl-message-telemetry tl-tabular">
            <Show when={showIcons()}>
              <Icon name="activity" size={12} />
            </Show>
            <span
              class="tl-usage-badge"
              data-testid={`turn-usage-summary-${item.itemKey}`}
            >
              {summaryText}
            </span>
          </div>
          <div class="tl-message-actions">
            <span class="tl-meta-muted tl-tabular">#{item.anchorSeq}</span>
            <Show when={props.onInspectRaw}>
              <button
                type="button"
                class="tl-action-link tl-raw-icon-btn"
                data-testid={`inspect-raw-${item.itemKey}`}
                aria-label="查看原始载荷"
                title="查看原始载荷"
                onClick={() => props.onInspectRaw?.(item)}
              >
                <Show
                  when={showIcons()}
                  fallback={
                    <span class="tl-raw-glyph" aria-hidden="true">
                      &lt;/&gt;
                    </span>
                  }
                >
                  <Icon name="code-2" size={12} />
                </Show>
              </button>
            </Show>
          </div>
        </aside>
      );
    }
    case "unknown":
    default:
      return (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          isSubagent={props.isSubagent}
          isReadOnly={!props.canInteract}
          onInspectRaw={props.onInspectRaw}
        />
      );
  }
}

export function TimelineView(props: TimelineViewProps) {
  const [expandedWorkFolds, setExpandedWorkFolds] = createSignal<
    Readonly<Record<string, boolean>>
  >({});

  let prevByKey = new Map<string, TimelineDisplayEntry>();

  const scopedItems = createMemo(() => {
    const allowedIds = props.delegationIds;
    if (!allowedIds) {
      return props.items;
    }
    return props.items.filter(
      (it) =>
        it.kind !== "subagent_delegation" ||
        it.delegation === null ||
        allowedIds.has(it.delegation.delegationId),
    );
  });

  // 按 entry.key 复用未变化条目的对象引用，避免主列表新增条目时销毁重建已展开子会话/工具卡。
  const entries = createMemo(() => {
    const raw = buildTimelineDisplayEntries(
      scopedItems(),
      props.displayMode ?? "all",
      {
        subagentTimelines: props.subagentTimelines,
        pendingGates: props.pendingGates,
        expandedWorkFolds: expandedWorkFolds(),
      },
    );
    const nextByKey = new Map<string, TimelineDisplayEntry>();
    const stabilized = raw.map((entry) => {
      const prev = prevByKey.get(entry.key);
      if (prev && prev.kind === entry.kind) {
        if (
          prev.kind === "item" &&
          entry.kind === "item" &&
          prev.item === entry.item &&
          prev.associatedTurnUsage === entry.associatedTurnUsage
        ) {
          nextByKey.set(entry.key, prev);
          return prev;
        }
        if (
          prev.kind === "readonly_tool_group" &&
          entry.kind === "readonly_tool_group" &&
          prev.items.length === entry.items.length &&
          prev.items.every((it, idx) => it === entry.items[idx])
        ) {
          nextByKey.set(entry.key, prev);
          return prev;
        }
        if (
          prev.kind === "compact_work_fold" &&
          entry.kind === "compact_work_fold" &&
          prev.expanded === entry.expanded &&
          prev.items.length === entry.items.length &&
          prev.items.every((it, idx) => it === entry.items[idx])
        ) {
          nextByKey.set(entry.key, prev);
          return prev;
        }
      }
      nextByKey.set(entry.key, entry);
      return entry;
    });
    prevByKey = nextByKey;
    return stabilized;
  });

  const isExpandedMode = () => (props.displayMode ?? "all") === "expanded";
  const showIcons = () => props.showIcons ?? (props.displayMode !== undefined);

  const toggleWorkFold = (foldKey: string) => {
    setExpandedWorkFolds((prev) => ({
      ...prev,
      [foldKey]: !prev[foldKey],
    }));
  };

  return (
    <div
      class="tl-list"
      data-testid={props.testId ?? "timeline-view"}
      data-display-mode={props.displayMode ?? "all"}
    >
      <For each={entries()}>
        {(entry) =>
          entry.kind === "readonly_tool_group" ? (
            <ReadOnlyToolGroup
              groupKey={entry.key}
              items={entry.items}
              loadBlobRange={props.loadBlobRange}
              defaultExpanded={isExpandedMode()}
              displayMode={props.displayMode}
              showIcons={showIcons()}
            />
          ) : entry.kind === "compact_work_fold" ? (
            <section
              class="tl-work-fold"
              data-testid={`work-fold-${entry.key}`}
            >
              <button
                type="button"
                class="tl-collapse-trigger tl-work-fold-trigger"
                data-testid={`work-fold-toggle-${entry.key}`}
                aria-expanded={entry.expanded}
                onClick={() => toggleWorkFold(entry.key)}
              >
                <span class="tl-work-fold-label">
                  <Show when={props.showIcons ?? (props.displayMode !== undefined)}>
                    <Icon name="layers" size={13} />
                  </Show>
                  <span>已执行 {entry.items.length} 步工作流</span>
                </span>
                <span class="tl-meta-muted">
                  {entry.expanded ? "收起明细" : "展开查看"}
                </span>
              </button>
            </section>
          ) : (
            <div
              class={
                props.highlightedItemKey === entry.item.itemKey
                  ? "tl-item-wrap tl-item-highlighted"
                  : "tl-item-wrap"
              }
              data-item-key={entry.item.itemKey}
              data-highlighted={
                props.highlightedItemKey === entry.item.itemKey
                  ? "true"
                  : undefined
              }
            >
              {renderTimelineItem(
                entry.item,
                entry.associatedTurnUsage,
                props,
              )}
              <Show
                when={
                  props.onInspectRaw && !itemHasInternalRawButton(entry.item)
                }
              >
                <button
                  type="button"
                  class="tl-raw-corner-btn"
                  data-testid={`inspect-raw-${entry.item.itemKey}`}
                  aria-label="查看原始载荷"
                  title="查看原始载荷"
                  onClick={() => props.onInspectRaw?.(entry.item)}
                >
                  <Show
                    when={showIcons()}
                    fallback={
                      <span class="tl-raw-glyph" aria-hidden="true">
                        &lt;/&gt;
                      </span>
                    }
                  >
                    <Icon name="code-2" size={11} />
                  </Show>
                </button>
              </Show>
            </div>
          )
        }
      </For>
    </div>
  );
}
