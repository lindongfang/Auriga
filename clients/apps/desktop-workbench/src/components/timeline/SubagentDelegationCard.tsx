/**
 * 主时间线与子 Agent 委派摘要卡片（`SubagentDelegationCard.tsx`）：
 * - 默认弹窗模式（传入 `onOpenSubagentModal`）：保持紧凑两行摘要形态，点击直接唤起双栏
 *   `SubagentWorkbenchModal` 检视完整轨迹与审批门禁，避免长日志冲散主对话流；
 * - 降级原地模式（未传入 `onOpenSubagentModal`，如独立预览路由）：保留原地嵌套 `TimelineView` 展开；
 * - 统一渲染 5 态中文语义胶囊（待介入 / 运行中 / 已完成 / 失败 / 已取消），零裸露英文协议枚举。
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
import { DriverIcon, Icon } from "../ui/index.js";
import type { ChatDisplayMode } from "./density.js";
import {
  resolveSubagentDriverLabel,
  resolveSubagentStatusPresentation,
  summarizeSubagentLatestText,
  type BlobRangeLoader,
} from "./helpers.js";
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
  readonly isLocalOwner?: boolean | undefined;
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
  readonly onOpenElicitationUrl?: ((elicitationId: string) => Promise<void>) | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileDiff?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload) => void)
    | undefined;
  readonly onJumpToSubagent?: ((subagentSessionId: string) => void) | undefined;
  readonly onOpenSubagentModal?: ((subagentSessionId: string) => void) | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
  readonly onCopyMessage?: ((item: ProjectedTimelineItem) => void) | undefined;
}

export function SubagentDelegationCard(props: SubagentDelegationCardProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded));
  const [loading, setLoading] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);

  const isModalMode = () => typeof props.onOpenSubagentModal === "function";
  const subId = () => props.delegation.subagentSessionId;
  const subState = () => props.subagentTimelines[subId()];

  const ensureLoaded = async () => {
    if (!subState()?.hasLoadedHistory && props.onExpandSubagent) {
      setLoading(true);
      setErrorMsg(null);
      try {
        await props.onExpandSubagent(subId());
      } catch (err) {
        setErrorMsg(err instanceof Error ? err.message : String(err));
      } finally {
        setLoading(false);
      }
    }
  };

  createEffect(() => {
    if (isModalMode()) {
      return;
    }
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
      if (props.defaultExpanded) {
        void ensureLoaded();
      }
    }
  });

  createEffect(() => {
    if (isModalMode()) {
      return;
    }
    if (props.autoExpandedSubagentIds?.has(subId())) {
      setExpanded(true);
      void ensureLoaded();
    }
  });

  const badgeCounts = createMemo(() => {
    const id = subId();
    const recursive = countRecursivePendingSubagentGates(id, props.subagentTimelines);
    const gates = props.pendingGates;
    const approvals = gates
      ? gates.pendingApprovalCountBySubagent[id] ?? recursive.approvals
      : recursive.approvals;
    const elicitations = gates
      ? gates.pendingElicitationCountBySubagent[id] ?? recursive.elicitations
      : recursive.elicitations;
    const running = props.delegation.status === "running" || recursive.running;
    return { approvals, elicitations, running };
  });

  const statusInfo = createMemo(() =>
    resolveSubagentStatusPresentation(
      props.delegation.status,
      badgeCounts().approvals,
      badgeCounts().elicitations,
      badgeCounts().running,
    ),
  );

  const latestSummary = createMemo(() =>
    summarizeSubagentLatestText(
      subState()?.items ?? [],
      isModalMode() ? "点击查看独立执行轨迹与审批门禁" : subId(),
    ),
  );

  const handleCardAction = async () => {
    if (isModalMode()) {
      props.onOpenSubagentModal?.(subId());
      return;
    }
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
      await props.onLoadMoreSubagent(subId());
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <section
      class="tl-card tl-card-subagent"
      data-testid={`subagent-card-${subId()}`}
    >
      <button
        type="button"
        class="tl-subagent-trigger"
        data-testid={`subagent-toggle-${subId()}`}
        aria-expanded={isModalMode() ? undefined : expanded()}
        onClick={() => void handleCardAction()}
      >
        <div class="tl-subagent-top">
          <div class="tl-subagent-left">
            <span
              class={`tl-subagent-dot is-${statusInfo().kind}${
                statusInfo().pulse ? " is-pulse" : ""
              }`}
            />
            <span class="tl-subagent-title">{props.delegation.title}</span>
            <Show when={props.providerId}>
              {(pid) => (
                <span class="tl-subagent-driver-chip">
                  <DriverIcon providerId={pid()} size={12} />
                  <span>
                    {resolveSubagentDriverLabel(pid())}
                    {props.modelLabel ? ` · ${props.modelLabel}` : ""}
                  </span>
                </span>
              )}
            </Show>
            <Show when={badgeCounts().approvals > 0}>
              <span
                class="tl-subagent-badge tl-subagent-badge-approval tl-tabular"
                data-testid={`subagent-badge-approval-${subId()}`}
              >
                {badgeCounts().approvals} 待审
              </span>
            </Show>
            <Show when={badgeCounts().elicitations > 0}>
              <span
                class="tl-subagent-badge tl-subagent-badge-question tl-tabular"
                data-testid={`subagent-badge-elicitation-${subId()}`}
              >
                {badgeCounts().elicitations} 待答
              </span>
            </Show>
          </div>

          <div class="tl-subagent-right">
            <span
              class={`tl-subagent-status-pill is-${statusInfo().kind}`}
              data-testid={`subagent-status-pill-${subId()}`}
            >
              {statusInfo().label}
            </span>
            <Show
              when={isModalMode()}
              fallback={
                <span class="tl-meta-muted">
                  {expanded() ? "收起 ▴" : "展开 ▾"}
                </span>
              }
            >
              <span
                class="tl-subagent-open-hint"
                data-testid={`subagent-open-hint-${subId()}`}
              >
                <span>查看执行轨迹</span>
                <Icon name="arrow-up-right" size={13} />
              </span>
            </Show>
          </div>
        </div>

        <div
          class="tl-subagent-summary-line"
          data-testid={`subagent-summary-line-${subId()}`}
        >
          {latestSummary()}
        </div>
      </button>

      <Show when={!isModalMode() && expanded()}>
        <div
          class="tl-subagent-body"
          data-testid={`subagent-body-${subId()}`}
        >
          <Show when={loading() && (subState()?.items.length ?? 0) === 0}>
            <div class="tl-meta-muted">正在加载子会话历史步骤…</div>
          </Show>
          <Show when={errorMsg()}>
            {(msg) => <div class="tl-error-note">{msg()}</div>}
          </Show>

          <TimelineView
            testId={`subagent-timeline-${subId()}`}
            items={subState()?.items ?? []}
            subagentTimelines={props.subagentTimelines}
            canInteract={props.canInteract}
            isLocalOwner={props.isLocalOwner}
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
            onOpenElicitationUrl={props.onOpenElicitationUrl}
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
              subState()?.nextContinuation != null || subState()?.nextCursorTurn !== null &&
              subState()?.nextCursorTurn !== undefined
            }
          >
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid={`subagent-load-more-${subId()}`}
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
