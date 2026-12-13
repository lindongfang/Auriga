/**
 * 对话画布主容器（Rank 3）：
 * - 组合 `ConversationHeader` + 顶部唯一 `PendingAttentionBar` + 滚动时间线容器；
 * - 保持子代理 UI 折叠态不变，静默预拉取未加载子/孙代理首页以支撑折叠态冒泡徽章与提醒条计数；
 * - 顶部支持 `session_history_page`「加载更早历史轮次」并在插入后维持当前阅读滚动锚点不跳动；
 * - 点击提醒条「定位处理」或「查看子 Agent」自动展开目标祖先子代理链、平滑滚动至对应卡片并闪烁高亮；
 * - 离开底部时悬浮纯「最新输出」回底胶囊。
 */

import type { MessageEdit } from "../../components/timeline/MessageCard.js";
import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type {
  ElicitationDecisionInput,
  FileDiffEntry,
  FileDiffPayload,
  PermissionDecisionInput,
  ProjectedTimelineItem,
  SessionSummary,
  SessionTimelineState,
  SubagentIndexEntry,
} from "@auriga/contract-client";
import { collectSessionTreePendingGates } from "@auriga/contract-client";
import type { ChatDisplayMode } from "../../components/timeline/density.js";
import type { BlobRangeLoader } from "../../components/timeline/helpers.js";
import { TimelineView } from "../../components/timeline/TimelineView.js";
import { Icon } from "../../components/ui/Icon.js";
import {
  WORKSPACE_QUICK_STARTERS,
  buildPendingAttentionSummary,
  collectUnloadedSubagentIds,
  computePrependedScrollTop,
  deriveConversationHeaderStatus,
  deriveTurnIdleWarningView,
  summarizeWorkspaceTopology,
  type PendingAttentionItem,
} from "./conversation-model.js";
import { ConversationHeader } from "./ConversationHeader.js";
import { PendingAttentionBar } from "./PendingAttentionBar.js";

export interface ConversationCanvasProps {
  readonly nodeLabel: string;
  readonly nodeKind: "local" | "remote";
  readonly nodeConnected: boolean;
  readonly session: SessionSummary | null;
  readonly timeline: SessionTimelineState | null;
  readonly subagentIndex?: readonly SubagentIndexEntry[] | undefined;
  readonly canInteract: boolean;
  readonly isLocalOwner?: boolean | undefined;
  readonly canUnarchive?: boolean | undefined;
  readonly displayMode: ChatDisplayMode;
  readonly loadingOlder?: boolean | undefined;
  readonly durationLabel?: string | undefined;
  readonly supportsFork?: boolean | undefined;
  readonly supportsRevert?: boolean | undefined;
  readonly delegationIds?: ReadonlySet<string> | undefined;
  readonly onChangeDisplayMode: (mode: ChatDisplayMode) => void;
  readonly onLoadOlderHistory?: (() => Promise<void>) | undefined;
  readonly onSilentPrefetchSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onExpandSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onLoadMoreSubagent?: ((subagentSessionId: string) => Promise<void>) | undefined;
  readonly onDecideApproval?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onRespondElicitation?:
    | ((elicitationId: string, decision: ElicitationDecisionInput) => Promise<void>)
    | undefined;
  readonly onOpenElicitationUrl?: ((elicitationId: string) => Promise<void>) | undefined;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileDiff?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload) => void)
    | undefined;
  readonly onOpenFileRef?: ((refSpec: string) => void) | undefined;
  readonly onOpenSubagentModal?:
    | ((subagentSessionId: string, focusItemKey?: string | null) => void)
    | undefined;
  readonly onForkWorktree?: (() => void) | undefined;
  readonly onForkFromItem?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onEditMessage?:
    | ((item: ProjectedTimelineItem) => MessageEdit)
    | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
  readonly onCopyMessage?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onCopyText?: ((text: string) => void) | undefined;
  readonly onUnarchiveSession?: (() => Promise<void> | void) | undefined;
  readonly onCancelRun?: (() => Promise<void> | void) | undefined;
  readonly onQuickStarter?: ((prompt: string) => Promise<void> | void) | undefined;
  readonly hasOverlayDock?: boolean | undefined;
  readonly dockHeightPx?: number | undefined;
  readonly externalScrollBottomHost?: boolean | undefined;
  readonly onScrollBottomChange?: ((visible: boolean) => void) | undefined;
  readonly onRegisterScrollToBottom?: ((handler: (() => void) | null) => void) | undefined;
}

export function ConversationCanvas(props: ConversationCanvasProps) {
  const [autoExpandedSubagentIds, setAutoExpandedSubagentIds] = createSignal<
    ReadonlySet<string>
  >(new Set());
  const [highlightedItemKey, setHighlightedItemKey] = createSignal<string | null>(
    null,
  );
  const [showScrollBottom, setShowScrollBottom] = createSignal(false);
  const [cancellingIdleRun, setCancellingIdleRun] = createSignal(false);

  let scrollViewportRef: HTMLDivElement | undefined;
  let highlightTimer: ReturnType<typeof setTimeout> | null = null;
  const prefetchInFlight = new Set<string>();
  const prefetchAttempted = new Set<string>();
  let lastSessionKey = "";
  let prevDockHeightPx = 0;

  onCleanup(() => {
    if (highlightTimer !== null) {
      clearTimeout(highlightTimer);
    }
    props.onRegisterScrollToBottom?.(null);
    props.onScrollBottomChange?.(false);
  });

  const subagentIndexList = createMemo(
    () => props.subagentIndex ?? props.timeline?.subagentIndex ?? [],
  );

  const pendingGates = createMemo(() =>
    props.timeline ? collectSessionTreePendingGates(props.timeline) : null,
  );

  const headerStatus = createMemo(() =>
    deriveConversationHeaderStatus(props.session, props.timeline, pendingGates()),
  );

  const attentionSummary = createMemo(() =>
    buildPendingAttentionSummary(props.timeline, subagentIndexList()),
  );

  const idleWarningView = createMemo(() =>
    deriveTurnIdleWarningView(props.session, props.timeline, pendingGates()),
  );

  const topology = createMemo(() =>
    summarizeWorkspaceTopology(
      props.session,
      props.timeline?.mainItems ?? [],
    ),
  );

  const updateScrollBottomVisible = (visible: boolean) => {
    setShowScrollBottom(visible);
    props.onScrollBottomChange?.(visible);
  };

  // 切换会话时重置静默预拉取记录、回底胶囊与定位高亮状态。
  createEffect(() => {
    const key = props.timeline
      ? `${props.timeline.nodeId}::${props.timeline.sessionId}`
      : "";
    if (key !== lastSessionKey) {
      lastSessionKey = key;
      prefetchInFlight.clear();
      prefetchAttempted.clear();
      setAutoExpandedSubagentIds(new Set<string>());
      setHighlightedItemKey(null);
      updateScrollBottomVisible(false);
    }
  });

  // 折叠态静默预拉取未加载子/孙代理首页历史（UI 保持折叠不变），确保冒泡计数与提醒条完整聚合。
  createEffect(() => {
    const fetcher = props.onSilentPrefetchSubagent ?? props.onExpandSubagent;
    const timeline = props.timeline;
    if (!fetcher || !timeline) {
      return;
    }
    const skip = new Set<string>([...prefetchInFlight, ...prefetchAttempted]);
    const unloaded = collectUnloadedSubagentIds(
      timeline,
      subagentIndexList(),
      skip,
      16,
    );
    if (unloaded.length === 0) {
      return;
    }
    for (const subId of unloaded) {
      prefetchInFlight.add(subId);
      prefetchAttempted.add(subId);
      void fetcher(subId)
        .catch(() => {
          // 静默预拉取失败不阻断当前会话渲染，用户手动展开时仍可再次请求。
        })
        .finally(() => {
          prefetchInFlight.delete(subId);
        });
    }
  });

  const syncScrollBottomState = () => {
    if (!scrollViewportRef) {
      return;
    }
    const distance =
      scrollViewportRef.scrollHeight -
      scrollViewportRef.scrollTop -
      scrollViewportRef.clientHeight;
    updateScrollBottomVisible(distance > 96);
  };

  createEffect(() => {
    // 响应悬浮输入坞高度或时间线内容变化：贴底时自动随增高让位，并同步回底胶囊显示态。
    const nextDockHeight = props.dockHeightPx ?? 0;
    const delta = nextDockHeight - prevDockHeightPx;
    prevDockHeightPx = nextDockHeight;
    void props.timeline?.mainItems.length;

    const adjustAfterLayout = () => {
      if (delta > 0 && scrollViewportRef) {
        const prevDistanceFromBottom =
          scrollViewportRef.scrollHeight -
          scrollViewportRef.scrollTop -
          scrollViewportRef.clientHeight -
          delta;
        if (prevDistanceFromBottom <= 48) {
          scrollViewportRef.scrollTop = scrollViewportRef.scrollHeight;
        }
      }
      syncScrollBottomState();
    };

    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(adjustAfterLayout);
    } else {
      adjustAfterLayout();
    }
  });

  const scrollToElementWhenReady = (
    selector: string,
    itemKeyToHighlight: string | null,
    attemptsRemaining = 12,
  ) => {
    const tryLocate = () => {
      const target = scrollViewportRef?.querySelector(selector);
      if (target instanceof HTMLElement) {
        target.scrollIntoView({ behavior: "smooth", block: "center" });
        if (itemKeyToHighlight) {
          setHighlightedItemKey(itemKeyToHighlight);
          if (highlightTimer !== null) {
            clearTimeout(highlightTimer);
          }
          highlightTimer = setTimeout(() => setHighlightedItemKey(null), 2400);
        }
        return;
      }
      if (attemptsRemaining > 0 && typeof requestAnimationFrame === "function") {
        requestAnimationFrame(() =>
          scrollToElementWhenReady(
            selector,
            itemKeyToHighlight,
            attemptsRemaining - 1,
          ),
        );
      }
    };

    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(tryLocate);
    } else {
      tryLocate();
    }
  };

  const expandAncestryAndLocate = async (
    ancestryPath: readonly string[],
    targetSelector: string,
    highlightKey: string | null,
  ) => {
    if (ancestryPath.length > 0) {
      setAutoExpandedSubagentIds((prev) => {
        const next = new Set(prev);
        for (const id of ancestryPath) {
          next.add(id);
        }
        return next;
      });
      if (props.onExpandSubagent) {
        for (const id of ancestryPath) {
          if (!props.timeline?.subagentTimelines[id]?.hasLoadedHistory) {
            await props.onExpandSubagent(id).catch(() => {});
          }
        }
      }
    }
    scrollToElementWhenReady(targetSelector, highlightKey);
  };

  const handleLocateAttention = (item: PendingAttentionItem) => {
    if (props.onOpenSubagentModal && item.subagentSessionId) {
      props.onOpenSubagentModal(item.subagentSessionId, item.itemKey);
      return;
    }
    const selector = `[data-item-key="${item.itemKey}"]`;
    void expandAncestryAndLocate(item.ancestryPath, selector, item.itemKey);
  };

  const handleJumpToSubagent = (subagentSessionId: string) => {
    if (props.onOpenSubagentModal) {
      props.onOpenSubagentModal(subagentSessionId, null);
      return;
    }
    const ancestry: string[] = [];
    const visited = new Set<string>();
    const indexMap = new Map(
      subagentIndexList().map((e) => [e.subagentSessionId, e.parentSessionId]),
    );
    const rootId = props.timeline?.sessionId ?? "";
    let cur: string | undefined = subagentSessionId;
    while (cur && cur !== rootId && !visited.has(cur) && ancestry.length < 32) {
      visited.add(cur);
      ancestry.unshift(cur);
      const p = indexMap.get(cur);
      if (!p || p === rootId || p === cur) {
        break;
      }
      cur = p;
    }
    void expandAncestryAndLocate(
      ancestry,
      `[data-testid="subagent-card-${subagentSessionId}"]`,
      null,
    );
  };

  const handleLoadOlderWithAnchor = async () => {
    if (!props.onLoadOlderHistory || props.loadingOlder) {
      return;
    }
    const viewport = scrollViewportRef;
    const prevHeight = viewport?.scrollHeight ?? 0;
    const prevTop = viewport?.scrollTop ?? 0;
    // 追加历史会重建可折叠工具组。下方区域高度可能改变，不能只按总高度差推算。
    const top = viewport?.getBoundingClientRect().top ?? 0;
    const visible = Array.from(viewport?.querySelectorAll<HTMLElement>("[data-anchor-seq]") ?? [])
      .find(el => el.getBoundingClientRect().bottom > top);
    const seq = visible?.dataset.anchorSeq;
    const before = visible?.getBoundingClientRect().top;
    await props.onLoadOlderHistory();
    if (viewport) {
      const restoreAnchor = () => {
        const anchor = seq && viewport.querySelector<HTMLElement>(`[data-anchor-seq="${seq}"]`);
        viewport.scrollTop = anchor && before !== undefined
          ? viewport.scrollTop + anchor.getBoundingClientRect().top - before
          : computePrependedScrollTop(
          prevHeight,
          prevTop,
          viewport.scrollHeight,
        );
        syncScrollBottomState();
      };
      if (typeof requestAnimationFrame === "function") {
        requestAnimationFrame(() => requestAnimationFrame(restoreAnchor));
      } else {
        restoreAnchor();
      }
    }
  };

  const handleScrollToBottom = () => {
    if (!scrollViewportRef) {
      return;
    }
    scrollViewportRef.scrollTo({
      top: scrollViewportRef.scrollHeight,
      behavior: "smooth",
    });
    updateScrollBottomVisible(false);
  };

  onMount(() => {
    props.onRegisterScrollToBottom?.(handleScrollToBottom);
  });

  const mainNextCursor = () => props.timeline?.mainNextContinuation ?? props.timeline?.mainNextCursorTurn ?? null;
  const allowUnarchive = () =>
    Boolean(props.nodeConnected && (props.canUnarchive ?? props.canInteract));
  const allowQuickStarter = () =>
    Boolean(
      props.canInteract &&
        props.nodeConnected &&
        !props.session?.archived &&
        props.onQuickStarter,
    );

  const handleCancelFromIdleWarning = async () => {
    if (!props.onCancelRun || cancellingIdleRun()) {
      return;
    }
    setCancellingIdleRun(true);
    try {
      await props.onCancelRun();
    } finally {
      setCancellingIdleRun(false);
    }
  };

  return (
    <section
      class="conv-canvas"
      data-testid="conversation-canvas"
      data-display-mode={props.displayMode}
    >
      <ConversationHeader
        nodeLabel={props.nodeLabel}
        nodeKind={props.nodeKind}
        nodeConnected={props.nodeConnected}
        session={props.session}
        sessionStatus={headerStatus()}
        topology={topology()}
        displayMode={props.displayMode}
        canFork={Boolean(props.supportsFork && props.canInteract)}
        onChangeDisplayMode={props.onChangeDisplayMode}
        onForkWorktree={props.onForkWorktree}
        onCopyText={props.onCopyText}
      />

      <PendingAttentionBar
        summary={attentionSummary()}
        onLocateItem={handleLocateAttention}
      />

      <div class="conv-viewport-wrap">
        <div
          ref={(el) => {
            scrollViewportRef = el;
          }}
          class="conv-scroll-viewport scroll-region"
          data-testid="conv-scroll-viewport"
          data-dock-overlay={props.hasOverlayDock ? "true" : "false"}
          onScroll={syncScrollBottomState}
        >
          <Show when={props.session?.archived}>
            {(isArchived) => (
              <Show when={isArchived()}>
                <div
                  class="conv-archived-banner"
                  role="status"
                  data-testid="conv-archived-banner"
                >
                  <div class="conv-archived-banner-info">
                    <Icon name="archive" size={15} />
                    <span>
                      {props.session?.worktreeCleaned
                        ? "该会话处于已归档只读状态（关联独立 Worktree 已清理）。"
                        : "该会话处于已归档只读状态（磁盘 Worktree 仍保留）。"}
                    </span>
                  </div>
                  <Show when={props.onUnarchiveSession}>
                    <button
                      type="button"
                      class="desktop-button tl-btn-compact conv-unarchive-btn"
                      data-testid="conv-unarchive-btn"
                      disabled={!allowUnarchive()}
                      onClick={() => void props.onUnarchiveSession?.()}
                    >
                      <Icon name="archive-restore" size={13} />
                      <span>取消归档</span>
                    </button>
                  </Show>
                </div>
              </Show>
            )}
          </Show>

          <Show when={mainNextCursor() !== null && props.onLoadOlderHistory}>
            <div class="conv-history-pager">
              <button
                type="button"
                class="conv-load-older-btn"
                data-testid="conv-load-older-btn"
                disabled={Boolean(props.loadingOlder)}
                onClick={() => void handleLoadOlderWithAnchor()}
              >
                <Icon name="history" size={13} />
                <span>
                  {props.loadingOlder ? "正在加载历史轮次…" : "加载更早历史轮次"}
                </span>
              </button>
            </div>
          </Show>

          <Show
            when={props.timeline}
            fallback={
              <div class="conv-empty-state" data-testid="conv-empty-state">
                请选择左侧会话以浏览对话时间线。
              </div>
            }
          >
            {(tl) => (
              <Show
                when={tl().mainItems.length > 0 || !props.session}
                fallback={
                  <div
                    class="conv-empty-ready-card"
                    data-testid="conv-empty-ready-card"
                  >
                    <div class="conv-empty-ready-icon">
                      <Icon name="terminal" size={20} />
                    </div>
                    <h3 class="conv-empty-ready-title">项目工作区已就绪</h3>
                    <p class="conv-empty-ready-desc">
                      当前已绑定目录{" "}
                      <code class="tl-inline-code">{topology().physicalPath}</code>
                      （分支{" "}
                      <code class="tl-inline-code">{topology().branchLabel}</code>
                      ）。直接发送指令或通过{" "}
                      <code class="tl-inline-code">@</code>{" "}
                      引用文件即可开始协同开发。
                    </p>
                    <div class="conv-empty-starters">
                      <For each={WORKSPACE_QUICK_STARTERS}>
                        {(starter, idx) => (
                          <button
                            type="button"
                            class="conv-quick-starter-btn"
                            data-testid={`conv-quick-starter-${idx()}`}
                            disabled={!allowQuickStarter()}
                            onClick={() => void props.onQuickStarter?.(starter.prompt)}
                          >
                            {starter.label}
                          </button>
                        )}
                      </For>
                    </div>
                  </div>
                }
              >
                <TimelineView
                  items={tl().mainItems}
                  subagentTimelines={tl().subagentTimelines}
                  canInteract={props.canInteract}
                  isLocalOwner={props.isLocalOwner}
                  displayMode={props.displayMode}
                  isSubagent={false}
                  providerId={props.session?.harnessId}
                  modelLabel={props.session?.model ?? undefined}
                  durationLabel={props.durationLabel}
                  supportsFork={props.supportsFork}
                  supportsRevert={props.supportsRevert}
                  pendingGates={pendingGates()}
                  highlightedItemKey={highlightedItemKey()}
                  autoExpandedSubagentIds={autoExpandedSubagentIds()}
                  delegationIds={props.delegationIds}
                  loadBlobRange={props.loadBlobRange}
                  onDecideApproval={props.onDecideApproval}
                  onRespondElicitation={props.onRespondElicitation}
                  onOpenElicitationUrl={props.onOpenElicitationUrl}
                  onExpandSubagent={props.onExpandSubagent}
                  onLoadMoreSubagent={props.onLoadMoreSubagent}
                  onInspectRaw={props.onInspectRaw}
                  onOpenFileDiff={props.onOpenFileDiff}
                  onOpenFileRef={props.onOpenFileRef}
                  onJumpToSubagent={handleJumpToSubagent}
                  onOpenSubagentModal={
                    props.onOpenSubagentModal
                      ? (subId) => props.onOpenSubagentModal?.(subId, null)
                      : undefined
                  }
                  onForkFromItem={props.onForkFromItem}
                  onEditMessage={props.onEditMessage}
                  onCopyCode={props.onCopyCode}
                  onCopyMessage={props.onCopyMessage}
                />
              </Show>
            )}
          </Show>

          <Show when={idleWarningView()}>
            {(warning) => (
              <div
                class="conv-idle-warning-bar"
                role="status"
                data-testid="turn-idle-warning-bar"
                data-idle-secs={warning().idleSecs}
              >
                <div class="conv-idle-warning-left">
                  <Icon name="history" size={14} class="conv-idle-warning-icon" />
                  <span
                    class="conv-idle-warning-text"
                    data-testid="turn-idle-warning-text"
                  >
                    {warning().message}
                  </span>
                </div>
                <Show when={props.canInteract && props.nodeConnected && props.onCancelRun}>
                  <button
                    type="button"
                    class="desktop-button tl-btn-compact conv-idle-warning-cancel"
                    data-testid="turn-idle-warning-cancel"
                    disabled={cancellingIdleRun()}
                    onClick={() => void handleCancelFromIdleWarning()}
                  >
                    {cancellingIdleRun() ? "中断中…" : "中断"}
                  </button>
                </Show>
              </div>
            )}
          </Show>
        </div>

        <Show when={!props.externalScrollBottomHost && showScrollBottom()}>
          <button
            type="button"
            class="conv-scroll-bottom-pill"
            data-testid="conv-scroll-bottom-pill"
            onClick={handleScrollToBottom}
          >
            <Icon name="arrow-down" size={13} />
            <span>最新输出</span>
          </button>
        </Show>
      </div>
    </section>
  );
}
