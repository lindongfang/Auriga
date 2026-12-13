/**
 * 主会话与子 Agent 1:1 共用结构化时间线渲染器：
 * - 消费 4 档过程展示密度过滤器 `buildTimelineDisplayEntries`；
 * - 完整分发 `MessageCard`、`ReasoningBlock`、`ToolCallCard`、`ReadOnlyToolGroup`、
 *   `PlanChecklistCard`、`TurnFileChangesCard`、`ElicitationCard`、`ApprovalCard` 与 `SubagentDelegationCard`；
 * - 按 `entry.key` 复用未变化条目的对象引用，避免新增增量时销毁重建已展开卡片；
 * - 若设置 `delegationIds`，严格按绑定的委派标识集合过滤子代理卡片。
 */

import type { MessageEdit } from "./MessageCard.js";
import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type JSX,
} from "solid-js";
import { Portal } from "solid-js/web";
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
import { DiagnosticNoticeCard } from "./DiagnosticNoticeCard.js";
import { ElicitationCard } from "./ElicitationCard.js";
import { type BlobRangeLoader } from "./helpers.js";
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
  readonly isLocalOwner?: boolean | undefined;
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
  readonly onOpenElicitationUrl?: ((elicitationId: string) => Promise<void>) | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileDiff?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload) => void)
    | undefined;
  readonly onJumpToSubagent?: ((subagentSessionId: string) => void) | undefined;
  readonly onOpenSubagentModal?: ((subagentSessionId: string) => void) | undefined;
  readonly onForkFromItem?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onEditMessage?:
    | ((item: ProjectedTimelineItem) => MessageEdit)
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
          onEditMessage={props.onEditMessage}
          onInspectRaw={props.onInspectRaw}
          onOpenFileRef={props.onOpenFileRef}
        />
      );
    case "reasoning_block":
      return (
        <ReasoningBlock
          item={item}
          showIcons={showIcons()}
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
          isLocalOwner={props.isLocalOwner}
          showIcons={showIcons()}
          onRespond={props.onRespondElicitation}
          onOpenUrl={props.onOpenElicitationUrl}
          onJumpToSubagent={props.onJumpToSubagent}
        />
      ) : (
        <MessageCard
          item={item}
          showIcons={showIcons()}
          onInspectRaw={props.onInspectRaw}
        />
      );
    case "diagnostic_notice":
      return item.diagnosticNotice ? (
        <DiagnosticNoticeCard
          itemKey={item.itemKey}
          notice={item.diagnosticNotice}
          showIcons={showIcons()}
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
          onOpenElicitationUrl={props.onOpenElicitationUrl}
          isLocalOwner={props.isLocalOwner}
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
      // 对话区不渲染 Token 遥测行（底层 turnUsage 字段仍保留在原始载荷中供右键检视）。
      return null;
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

interface TimelineContextMenuTarget {
  readonly item: ProjectedTimelineItem;
  readonly selectedText: string;
  readonly x: number;
  readonly y: number;
}

function clampTimelineContextMenuPos(
  rawX: number,
  rawY: number,
): { readonly x: number; readonly y: number } {
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 800;
  const maxX = Math.max(8, vw - 210);
  const maxY = Math.max(8, vh - 120);
  return {
    x: Math.max(8, Math.min(rawX, maxX)),
    y: Math.max(8, Math.min(rawY, maxY)),
  };
}

export function TimelineView(props: TimelineViewProps) {
  const [expandedWorkFolds, setExpandedWorkFolds] = createSignal<
    Readonly<Record<string, boolean>>
  >({});
  const [contextMenu, setContextMenu] =
    createSignal<TimelineContextMenuTarget | null>(null);
  let menuRef: HTMLDivElement | undefined;

  createEffect(() => {
    if (!contextMenu() || typeof document === "undefined") {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (menuRef && target instanceof Node && menuRef.contains(target)) {
        return;
      }
      setContextMenu(null);
    };
    let scrollArmed = false;
    const armTimer = setTimeout(() => {
      scrollArmed = true;
    }, 120);
    const handleScroll = () => {
      if (scrollArmed) {
        setContextMenu(null);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setContextMenu(null);
      }
    };
    document.addEventListener("pointerdown", handlePointerDown);
    window.addEventListener("scroll", handleScroll, true);
    window.addEventListener("keydown", handleKeyDown, true);
    onCleanup(() => {
      clearTimeout(armTimer);
      document.removeEventListener("pointerdown", handlePointerDown);
      window.removeEventListener("scroll", handleScroll, true);
      window.removeEventListener("keydown", handleKeyDown, true);
    });
  });

  const handleOpenItemContextMenu = (
    event: MouseEvent,
    item: ProjectedTimelineItem,
  ) => {
    if (
      event.target instanceof HTMLElement &&
      event.target.closest("input, textarea")
    ) {
      return;
    }
    const selectedText =
      typeof window !== "undefined"
        ? (window.getSelection?.()?.toString().trim() ?? "")
        : "";
    const hasItemText = item.text.trim().length > 0;
    if (!props.onInspectRaw && !selectedText && !hasItemText) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const pos = clampTimelineContextMenuPos(event.clientX, event.clientY);
    setContextMenu({
      item,
      selectedText,
      x: pos.x,
      y: pos.y,
    });
  };

  const handleCopyFromContextMenu = async (target: TimelineContextMenuTarget) => {
    const textToCopy = target.selectedText || target.item.text;
    setContextMenu(null);
    if (!textToCopy) {
      return;
    }
    if (!target.selectedText && props.onCopyMessage) {
      props.onCopyMessage(target.item);
      return;
    }
    if (target.selectedText && props.onCopyCode) {
      props.onCopyCode(target.selectedText);
      return;
    }
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(textToCopy);
      } catch {
        // 剪贴板不可用时静默忽略
      }
    }
  };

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
    ).filter(
      (entry) =>
        !(entry.kind === "item" && entry.item.kind === "turn_usage"),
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
              data-anchor-seq={entry.item.anchorSeq}
              data-highlighted={
                props.highlightedItemKey === entry.item.itemKey
                  ? "true"
                  : undefined
              }
              onContextMenu={(e) => handleOpenItemContextMenu(e, entry.item)}
            >
              {renderTimelineItem(
                entry.item,
                entry.associatedTurnUsage,
                props,
              )}
            </div>
          )
        }
      </For>

      <Show when={contextMenu()}>
        {(target) => (
          <Portal>
            <div
              ref={(el) => {
                menuRef = el;
              }}
              class="tl-context-menu"
              role="menu"
              aria-label="时间线条目操作菜单"
              data-testid="timeline-context-menu"
              style={{
                left: `${target().x}px`,
                top: `${target().y}px`,
              }}
            >
              <Show
                when={
                  target().selectedText.length > 0 ||
                  target().item.text.trim().length > 0
                }
              >
                <button
                  type="button"
                  role="menuitem"
                  class="tl-context-menu-item"
                  data-testid="timeline-context-copy"
                  onClick={() => void handleCopyFromContextMenu(target())}
                >
                  <Show when={showIcons()}>
                    <Icon name="copy" size={13} />
                  </Show>
                  <span>
                    {target().selectedText.length > 0
                      ? "复制选中文本"
                      : "复制文本内容"}
                  </span>
                </button>
              </Show>
              <Show when={props.onInspectRaw}>
                <button
                  type="button"
                  role="menuitem"
                  class="tl-context-menu-item"
                  data-testid={`inspect-raw-${target().item.itemKey}`}
                  onClick={() => {
                    const item = target().item;
                    setContextMenu(null);
                    props.onInspectRaw?.(item);
                  }}
                >
                  <Show
                    when={showIcons()}
                    fallback={
                      <span class="tl-raw-glyph" aria-hidden="true">
                        &lt;/&gt;
                      </span>
                    }
                  >
                    <Icon name="code-2" size={13} />
                  </Show>
                  <span>查看原始载荷</span>
                </button>
              </Show>
            </div>
          </Portal>
        )}
      </Show>
    </div>
  );
}
