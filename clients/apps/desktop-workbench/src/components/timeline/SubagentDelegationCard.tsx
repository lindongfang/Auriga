/**
 * 父步骤内子 Agent 委派正序分页展开卡片：
 * - 折叠态同步展示子代理及嵌套后代的待审批/待提问冒泡徽章与运行中徽章；
 * - 展开态 1:1 复用共用 `TimelineView` 渲染器（传入唯一 `testId` 并完整透传交互回调）；
 * - 支持按需「加载更多子步骤」及受顶部提醒条或「查看子 Agent」驱动的祖先链自动展开。
 */

import { Show, createEffect, createMemo, createSignal } from "solid-js";
import type {
  ElicitationDecisionInput,
  FileDiffEntry,
  FileDiffPayload,
  PermissionDecisionInput,
  ProjectedTimelineItem,
  SessionTreePendingGates,
  SubagentDelegationPayload,
  SubagentTimelineState,
} from "@auriga/contract-client";
import type { ChatDisplayMode } from "./density.js";
import type { BlobRangeLoader } from "./helpers.js";
import { TimelineView } from "./TimelineView.js";

function countRecursivePendingSubagentGates(
  rootSubId: string,
  timelines: Readonly<Record<string, SubagentTimelineState>>,
): { readonly approvals: number; readonly elicitations: number; readonly running: boolean } {
  const visited = new Set<string>();
  const stack: string[] = [rootSubId];
  let approvals = 0;
  let elicitations = 0;
  let running = false;

  while (stack.length > 0 && visited.size < 64) {
    const id = stack.pop();
    if (!id || visited.has(id)) {
      continue;
    }
    visited.add(id);
    const sub = timelines[id];
    if (!sub) {
      continue;
    }
    for (const item of sub.items) {
      if (item.kind === "approval_card" && item.approvalCard?.status === "pending") {
        approvals += 1;
      } else if (
        item.kind === "elicitation_card" &&
        item.elicitationCard?.status === "pending"
      ) {
        elicitations += 1;
      } else if (item.kind === "subagent_delegation" && item.delegation !== null) {
        if (item.delegation.status === "running") {
          running = true;
        }
        stack.push(item.delegation.subagentSessionId);
      }
    }
  }
  return { approvals, elicitations, running };
}

export interface SubagentDelegationCardProps {
  readonly item: ProjectedTimelineItem;
  readonly delegation: SubagentDelegationPayload;
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly canInteract: boolean;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly defaultExpanded?: boolean | undefined;
  readonly providerId?: string | undefined;
  readonly modelLabel?: string | undefined;
  readonly pendingGates?: SessionTreePendingGates | null | undefined;
  readonly highlightedItemKey?: string | null | undefined;
  readonly autoExpandedSubagentIds?: ReadonlySet<string> | undefined;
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
  readonly onCopyCode?: ((code: string) => void) | undefined;
  readonly onCopyMessage?: ((item: ProjectedTimelineItem) => void) | undefined;
}

export function SubagentDelegationCard(props: SubagentDelegationCardProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));
  const [loading, setLoading] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);

  const subState = () =>
    props.subagentTimelines[props.delegation.subagentSessionId];

  const ensureLoaded = async () => {
    if (!subState()?.hasLoadedHistory && props.onExpandSubagent) {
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

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
      if (props.defaultExpanded) {
        void ensureLoaded();
      }
    }
  });

  createEffect(() => {
    if (props.autoExpandedSubagentIds?.has(props.delegation.subagentSessionId)) {
      setExpanded(true);
      void ensureLoaded();
    }
  });

  const badgeCounts = createMemo(() => {
    const subId = props.delegation.subagentSessionId;
    const recursive = countRecursivePendingSubagentGates(
      subId,
      props.subagentTimelines,
    );
    const gates = props.pendingGates;
    const approvals = gates
      ? gates.pendingApprovalCountBySubagent[subId] ?? recursive.approvals
      : recursive.approvals;
    const elicitations = gates
      ? gates.pendingElicitationCountBySubagent[subId] ?? recursive.elicitations
      : recursive.elicitations;
    const running = props.delegation.status === "running" || recursive.running;
    return { approvals, elicitations, running };
  });

  const handleToggle = async () => {
    const nextExpanded = !expanded();
    setExpanded(nextExpanded);
    if (nextExpanded) {
      await ensureLoaded();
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
        <span class="tl-subagent-summary">
          <span>
            {expanded() ? "▾" : "▸"} 子 Agent：{props.delegation.title}（{props.delegation.subagentSessionId}）
          </span>
          <Show when={badgeCounts().running}>
            <span
              class="tl-subagent-badge tl-subagent-badge-running"
              data-testid={`subagent-badge-running-${props.delegation.subagentSessionId}`}
            >
              运行中
            </span>
          </Show>
          <Show when={badgeCounts().approvals > 0}>
            <span
              class="tl-subagent-badge tl-subagent-badge-approval tl-tabular"
              data-testid={`subagent-badge-approval-${props.delegation.subagentSessionId}`}
            >
              {badgeCounts().approvals} 待审
            </span>
          </Show>
          <Show when={badgeCounts().elicitations > 0}>
            <span
              class="tl-subagent-badge tl-subagent-badge-question tl-tabular"
              data-testid={`subagent-badge-elicitation-${props.delegation.subagentSessionId}`}
            >
              {badgeCounts().elicitations} 待答
            </span>
          </Show>
        </span>
        <span class="tl-meta-muted">状态: {props.delegation.status}</span>
      </button>

      <Show when={expanded()}>
        <div
          class="tl-subagent-body"
          data-testid={`subagent-body-${props.delegation.subagentSessionId}`}
        >
          <Show when={loading() && (subState()?.items.length ?? 0) === 0}>
            <div class="tl-meta-muted">正在加载子会话历史步骤…</div>
          </Show>
          <Show when={errorMsg()}>
            {(msg) => <div class="tl-error-note">{msg()}</div>}
          </Show>

          <TimelineView
            testId={`subagent-timeline-${props.delegation.subagentSessionId}`}
            items={subState()?.items ?? []}
            subagentTimelines={props.subagentTimelines}
            canInteract={props.canInteract}
            displayMode={props.displayMode}
            isSubagent={true}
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
            onCopyCode={props.onCopyCode}
            onCopyMessage={props.onCopyMessage}
          />

          <Show
            when={
              subState()?.nextCursorTurn !== null &&
              subState()?.nextCursorTurn !== undefined
            }
          >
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
