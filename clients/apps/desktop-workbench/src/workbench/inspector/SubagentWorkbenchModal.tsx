/**
 * 双栏子 Agent 协同审阅弹窗（Rank 3，`src/workbench/inspector/SubagentWorkbenchModal.tsx`）。
 *
 * 严格约束：
 * - 外壳结构与 `CodeReviewModal` 1:1 统一（左侧子代理切换栏 + 顶栏 4 档密度切换 + `[ / ]` 切换 + 底部工具范围与关联文件胶囊）；
 * - 右侧主视口直接复用 `F-04` 受控 `TimelineView`（`isSubagent={true}`）；
 * - 严禁提供子代理独立停止按钮，运行中统一标注「随主回合统一取消」；
 * - 点击底部关联文件或子代理时间线内文件变更卡触发 `onOpenLinkedFile`，由外部记录 `returnToSubagentId` 并支持原路退回；
 * - 显式分层接入全局 `EscapeStack`（`modal` + `floating_menu`）。
 */

import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
} from "solid-js";
import type {
  ElicitationDecisionInput,
  FileDiffEntry,
  FileDiffPayload,
  PermissionDecisionInput,
  ProjectedTimelineItem,
  SessionTreePendingGates,
  SubagentTimelineState,
} from "@auriga/contract-client";
import {
  CHAT_DISPLAY_MODES,
  type ChatDisplayMode,
} from "../../components/timeline/density.js";
import {
  resolveSubagentDriverLabel,
  resolveSubagentStatusPresentation,
  type BlobRangeLoader,
} from "../../components/timeline/helpers.js";
import { TimelineView } from "../../components/timeline/TimelineView.js";
import { DriverIcon, Icon } from "../../components/ui/index.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import type { InspectorSubagentViewEntry } from "./inspector-model.js";

export interface SubagentWorkbenchModalProps {
  readonly open: boolean;
  readonly subagents: readonly InspectorSubagentViewEntry[];
  readonly activeSubagentId: string | null;
  readonly focusItemKey?: string | null | undefined;
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly pendingGates?: SessionTreePendingGates | null | undefined;
  readonly canInteract: boolean;
  readonly isLocalOwner?: boolean | undefined;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onSelectSubagent: (subagentSessionId: string) => void;
  readonly onFocusItemConsumed?: (() => void) | undefined;
  readonly onClose: () => void;
  readonly onChangeDisplayMode?: ((mode: ChatDisplayMode) => void) | undefined;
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
  readonly onOpenLinkedFile: (path: string, fromSubagentId: string) => void;
  readonly onOpenLinkedSnapshot?:
    | ((entry: FileDiffEntry, payload: FileDiffPayload, fromSubagentId: string) => void)
    | undefined;
  readonly onCopyText?: ((text: string, label: string) => void) | undefined;
}

function isEditableKeyboardTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  return target.isContentEditable;
}

function pathBasename(p: string): string {
  const norm = p.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

function statusDotClass(kind: "waiting" | "running" | "failed" | "cancelled" | "completed", pulse: boolean): string {
  const pulseCls = pulse ? " insp-dot-pulse" : "";
  switch (kind) {
    case "waiting":
      return `insp-dot insp-dot-mod${pulseCls}`;
    case "running":
      return `insp-dot insp-dot-run${pulseCls}`;
    case "failed":
      return "insp-dot insp-dot-del";
    case "cancelled":
    case "completed":
    default:
      return "insp-dot insp-dot-done";
  }
}

function statusPillClass(kind: "waiting" | "running" | "failed" | "cancelled" | "completed"): string {
  switch (kind) {
    case "waiting":
      return "insp-status-pill is-waiting";
    case "running":
      return "insp-status-pill is-running";
    case "failed":
      return "insp-status-pill is-failed";
    case "cancelled":
      return "insp-status-pill is-cancelled";
    case "completed":
    default:
      return "insp-status-pill is-done";
  }
}

export function SubagentWorkbenchModal(props: SubagentWorkbenchModalProps) {
  const [sidebarOpen, setSidebarOpen] = createSignal(true);
  const [internalDisplayMode, setInternalDisplayMode] =
    createSignal<ChatDisplayMode>("all");
  const [filesPopoverOpen, setFilesPopoverOpen] = createSignal(false);
  const [loadingMore, setLoadingMore] = createSignal(false);
  const [highlightedItemKey, setHighlightedItemKey] = createSignal<string | null>(null);

  let streamViewportRef: HTMLDivElement | undefined;
  let highlightTimer: ReturnType<typeof setTimeout> | null = null;
  const expandingIds = new Set<string>();

  onCleanup(() => {
    if (highlightTimer !== null) {
      clearTimeout(highlightTimer);
    }
  });

  const displayMode = () => props.displayMode ?? internalDisplayMode();
  const setDisplayMode = (mode: ChatDisplayMode) => {
    props.onChangeDisplayMode?.(mode);
    if (props.displayMode === undefined) {
      setInternalDisplayMode(mode);
    }
  };

  const activeEntry = createMemo(() => {
    if (!props.activeSubagentId) return props.subagents[0] ?? null;
    return (
      props.subagents.find((s) => s.subagentSessionId === props.activeSubagentId) ??
      props.subagents[0] ??
      null
    );
  });

  const activeIndex = createMemo(() => {
    const cur = activeEntry();
    if (!cur) return -1;
    return props.subagents.findIndex(
      (s) => s.subagentSessionId === cur.subagentSessionId,
    );
  });

  const activeTimelineState = createMemo<SubagentTimelineState | null>(() => {
    const cur = activeEntry();
    if (!cur) return null;
    return props.subagentTimelines[cur.subagentSessionId] ?? null;
  });

  // 自动按需拉取尚未加载完整首页历史的子代理（含仅有实时增量、尚未补全首页的实例）。
  createEffect(() => {
    if (!props.open) {
      setFilesPopoverOpen(false);
      setHighlightedItemKey(null);
      expandingIds.clear();
      return;
    }
    const cur = activeEntry();
    if (!cur) return;
    const subId = cur.subagentSessionId;
    const tl = props.subagentTimelines[subId];
    if (
      (!tl || !tl.hasLoadedHistory) &&
      cur.hasHistory &&
      props.onExpandSubagent &&
      !expandingIds.has(subId)
    ) {
      expandingIds.add(subId);
      void props
        .onExpandSubagent(subId)
        .catch(() => undefined)
        .finally(() => {
          expandingIds.delete(subId);
        });
    }
  });

  // 定位聚焦到指定条目（如顶部 PendingAttentionBar 点击定位子/孙代理审批或提问门禁）。
  createEffect(() => {
    if (!props.open) return;
    const focusKey = props.focusItemKey;
    const tl = activeTimelineState();
    if (!focusKey || !tl) return;
    if (!tl.items.some((it) => it.itemKey === focusKey)) return;

    const tryLocate = () => {
      const target = streamViewportRef?.querySelector(`[data-item-key="${focusKey}"]`);
      if (target instanceof HTMLElement) {
        target.scrollIntoView({ behavior: "smooth", block: "center" });
        setHighlightedItemKey(focusKey);
        if (highlightTimer !== null) {
          clearTimeout(highlightTimer);
        }
        highlightTimer = setTimeout(() => setHighlightedItemKey(null), 2400);
        props.onFocusItemConsumed?.();
      }
    };

    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => requestAnimationFrame(tryLocate));
    } else {
      tryLocate();
    }
  });

  // 严格按 EscapeTier 注册：更多关联文件弹出层（floating_menu）高于顶层弹窗（modal）。
  useEscapeHandler(() =>
    props.open
      ? {
          id: "subagent-workbench-modal",
          tier: "modal",
          onEscape: props.onClose,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.open && filesPopoverOpen()
      ? {
          id: "subagent-files-popover",
          tier: "floating_menu",
          onEscape: () => setFilesPopoverOpen(false),
        }
      : null,
  );

  const stepSubagent = (delta: number) => {
    const list = props.subagents;
    if (list.length === 0) return;
    const cur = activeIndex();
    const nextIdx =
      cur < 0 ? 0 : (cur + delta + list.length) % list.length;
    const next = list[nextIdx];
    if (next) {
      setFilesPopoverOpen(false);
      props.onSelectSubagent(next.subagentSessionId);
    }
  };

  createEffect(() => {
    if (!props.open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditableKeyboardTarget(e.target)) return;
      if (e.key === "[") {
        e.preventDefault();
        stepSubagent(-1);
      } else if (e.key === "]") {
        e.preventDefault();
        stepSubagent(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => window.removeEventListener("keydown", onKeyDown));
  });

  const transcriptPlain = createMemo(() => {
    const cur = activeEntry();
    const items = activeTimelineState()?.items ?? [];
    if (!cur) return "";
    const lines = items
      .filter((it) => it.kind === "user_prompt" || it.kind === "assistant_message")
      .map(
        (it) =>
          `[${it.kind === "user_prompt" ? "委派指令" : cur.title}] ${it.text}`,
      );
    return lines.join("\n\n") || cur.summaryText;
  });

  const copyTranscript = () => {
    const text = transcriptPlain();
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(text).catch(() => undefined);
    }
    props.onCopyText?.(text, "子 Agent 对话");
  };

  const handleLoadMore = async () => {
    const cur = activeEntry();
    if (!cur || !props.onLoadMoreSubagent || loadingMore()) return;
    setLoadingMore(true);
    try {
      await props.onLoadMoreSubagent(cur.subagentSessionId);
    } finally {
      setLoadingMore(false);
    }
  };

  return (
    <Show when={props.open && activeEntry()}>
      {(entry) => {
        const statusInfo = () =>
          resolveSubagentStatusPresentation(
            entry().status,
            entry().pendingApprovals,
            entry().pendingElicitations,
          );

        return (
          <div
            class="insp-modal-backdrop"
            data-testid="subagent-workbench-modal-backdrop"
            role="dialog"
            aria-modal="true"
            aria-label="子 Agent 协同审阅工作台"
            onClick={(e) => {
              if (e.target === e.currentTarget) props.onClose();
            }}
          >
            <div class="insp-modal-card" data-testid="subagent-workbench-modal">
              {/* 顶栏：与 CodeReviewModal 1:1 统一 */}
              <header class="insp-modal-header">
                <div class="insp-modal-header-left">
                  <button
                    type="button"
                    class="insp-icon-btn"
                    data-testid="subagent-modal-toggle-sidebar"
                    title={sidebarOpen() ? "收起左侧子代理列表" : "展开左侧子代理列表"}
                    onClick={() => setSidebarOpen((v) => !v)}
                  >
                    <Icon name="panel-left" size={15} />
                  </button>

                  <div class="insp-divider-v" />

                  <span class={statusDotClass(statusInfo().kind, statusInfo().pulse)} />
                  <span
                    style={{
                      "font-size": "13px",
                      "font-weight": "600",
                      color: "var(--text-primary)",
                    }}
                    data-testid="subagent-modal-title"
                  >
                    {entry().title}
                  </span>

                  <span class="insp-driver-badge">
                    <DriverIcon providerId={entry().driverId} size={12} />
                    <span>{resolveSubagentDriverLabel(entry().driverId)}</span>
                    <span>·</span>
                    <span style={{ "font-family": "var(--font-mono)" }}>
                      {entry().modelLabel}
                    </span>
                  </span>

                  <span
                    class={statusPillClass(statusInfo().kind)}
                    data-testid="subagent-modal-status"
                  >
                    {statusInfo().label}
                  </span>
                </div>

                <div class="insp-modal-header-right">
                  {/* 4 档展示密度切换 */}
                  <div
                    class="insp-segmented"
                    role="group"
                    aria-label="子 Agent 对话过程展示密度"
                    data-testid="subagent-modal-density-switcher"
                  >
                    <For each={CHAT_DISPLAY_MODES}>
                      {(mode) => (
                        <button
                          type="button"
                          class={`insp-seg-btn ${
                            displayMode() === mode.id ? "is-active" : ""
                          }`}
                          data-testid={`subagent-modal-density-${mode.id}`}
                          title={mode.description}
                          onClick={() => setDisplayMode(mode.id)}
                        >
                          <Icon name={mode.icon} size={12} />
                          <span>{mode.shortLabel}</span>
                        </button>
                      )}
                    </For>
                  </div>

                  {/* [ / ] 步进切换子代理 */}
                  <div class="insp-segmented">
                    <button
                      type="button"
                      class="insp-icon-btn"
                      data-testid="subagent-modal-prev"
                      title="上一个子代理 ([)"
                      disabled={props.subagents.length <= 1}
                      onClick={() => stepSubagent(-1)}
                    >
                      <Icon name="chevron-left" size={13} />
                    </button>
                    <span
                      style={{
                        padding: "0 4px",
                        "font-family": "var(--font-mono)",
                        "font-size": "11px",
                        color: "var(--text-muted)",
                      }}
                      data-testid="subagent-modal-counter"
                    >
                      {activeIndex() >= 0 ? activeIndex() + 1 : 1}/
                      {props.subagents.length}
                    </span>
                    <button
                      type="button"
                      class="insp-icon-btn"
                      data-testid="subagent-modal-next"
                      title="下一个子代理 (])"
                      disabled={props.subagents.length <= 1}
                      onClick={() => stepSubagent(1)}
                    >
                      <Icon name="chevron-right" size={13} />
                    </button>
                  </div>

                  {/* 严禁提供子代理独立停止按钮，统一标注随根主回合取消 */}
                  <Show when={entry().status === "running"}>
                    <span
                      class="insp-cancel-scope-pill"
                      data-testid="subagent-modal-cancel-scope-hint"
                      title="以根主会话活跃回合为取消粒度，子代理随主回合统一取消"
                    >
                      <Icon name="link" size={12} />
                      <span>随主回合统一取消</span>
                    </span>
                  </Show>

                  <button
                    type="button"
                    class="insp-icon-btn"
                    data-testid="subagent-modal-close-btn"
                    title="关闭弹窗 (Esc)"
                    onClick={() => props.onClose()}
                  >
                    <Icon name="x" size={15} />
                  </button>
                </div>
              </header>

              {/* 双栏主体：左侧子代理切换栏 + 右侧复用 TimelineView */}
              <div class="insp-modal-body">
                <Show when={sidebarOpen()}>
                  <aside
                    class="insp-modal-sidebar"
                    data-testid="subagent-modal-sidebar"
                  >
                    <div class="insp-modal-sidebar-head">
                      <span>本会话子 Agent</span>
                      <span style={{ "font-family": "var(--font-mono)" }}>
                        独立上下文
                      </span>
                    </div>
                    <div class="insp-modal-sidebar-list">
                      <For each={props.subagents}>
                        {(item) => {
                          const isActive = () =>
                            item.subagentSessionId === entry().subagentSessionId;
                          const itemStatus = () =>
                            resolveSubagentStatusPresentation(
                              item.status,
                              item.pendingApprovals,
                              item.pendingElicitations,
                            );
                          return (
                            <button
                              type="button"
                              class={`insp-subagent-card ${
                                isActive() ? "is-selected" : ""
                              }`}
                              data-testid={`subagent-modal-pick-${item.subagentSessionId}`}
                              onClick={() => {
                                setFilesPopoverOpen(false);
                                props.onSelectSubagent(item.subagentSessionId);
                              }}
                            >
                              <div class="insp-subagent-top">
                                <span class="insp-subagent-title-wrap">
                                  <span
                                    class={statusDotClass(
                                      itemStatus().kind,
                                      itemStatus().pulse,
                                    )}
                                  />
                                  <span class="insp-subagent-title">
                                    {item.title}
                                  </span>
                                </span>
                                <span class={statusPillClass(itemStatus().kind)}>
                                  {itemStatus().label}
                                </span>
                              </div>
                              <div
                                class="insp-subagent-driver-row"
                                data-testid={`subagent-modal-pick-driver-${item.subagentSessionId}`}
                              >
                                <DriverIcon providerId={item.driverId} size={12} />
                                <span class="insp-mono-truncate">
                                  {resolveSubagentDriverLabel(item.driverId)}
                                  {item.modelLabel ? ` · ${item.modelLabel}` : ""}
                                </span>
                              </div>
                              <div
                                class="insp-mono-truncate"
                                style={{
                                  color: "var(--text-secondary)",
                                  "font-size": "11px",
                                  "padding-left": "13px",
                                }}
                              >
                                {item.summaryText}
                              </div>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </aside>
                </Show>

                <main class="insp-modal-main">
                  <div
                    ref={(el) => {
                      streamViewportRef = el;
                    }}
                    class="insp-subagent-scroll"
                    data-testid="subagent-modal-stream-viewport"
                  >
                    <div class="insp-subagent-stream-inner">
                      <TimelineView
                        testId={`subagent-modal-timeline-${entry().subagentSessionId}`}
                        items={activeTimelineState()?.items ?? []}
                        subagentTimelines={props.subagentTimelines}
                        canInteract={props.canInteract}
                        isLocalOwner={props.isLocalOwner}
                        displayMode={displayMode()}
                        isSubagent={true}
                        providerId={entry().driverId}
                        modelLabel={entry().modelLabel}
                        pendingGates={props.pendingGates}
                        highlightedItemKey={highlightedItemKey()}
                        loadBlobRange={props.loadBlobRange}
                        onDecideApproval={props.onDecideApproval}
                        onRespondElicitation={props.onRespondElicitation}
                        onOpenElicitationUrl={props.onOpenElicitationUrl}
                        onExpandSubagent={props.onExpandSubagent}
                        onLoadMoreSubagent={props.onLoadMoreSubagent}
                        onInspectRaw={props.onInspectRaw}
                        onOpenFileDiff={(diffEntry, payload) => {
                          if (props.onOpenLinkedSnapshot) {
                            props.onOpenLinkedSnapshot(
                              diffEntry,
                              payload,
                              entry().subagentSessionId,
                            );
                          } else if (diffEntry.path) {
                            props.onOpenLinkedFile(
                              diffEntry.path,
                              entry().subagentSessionId,
                            );
                          }
                        }}
                        onJumpToSubagent={(targetId) =>
                          props.onSelectSubagent(targetId)
                        }
                        onOpenSubagentModal={(targetId) =>
                          props.onSelectSubagent(targetId)
                        }
                        onCopyCode={(code) =>
                          props.onCopyText?.(code, "代码块")
                        }
                        onCopyMessage={(item) =>
                          props.onCopyText?.(item.text, "消息正文")
                        }
                      />

                      <Show
                        when={
                          activeTimelineState()?.nextContinuation != null || activeTimelineState()?.nextCursorTurn !== null &&
                          activeTimelineState()?.nextCursorTurn !== undefined
                        }
                      >
                        <div style={{ "margin-top": "12px", "text-align": "center" }}>
                          <button
                            type="button"
                            class="insp-capsule-btn"
                            data-testid="subagent-modal-load-more"
                            disabled={loadingMore()}
                            onClick={() => void handleLoadMore()}
                          >
                            {loadingMore() ? "加载中…" : "加载更多子步骤"}
                          </button>
                        </div>
                      </Show>
                    </div>
                  </div>
                </main>
              </div>

              {/* 底栏：工具范围 + 关联文件胶囊（点击跳转代码审阅窗且可返回）+ 复制对话 */}
              <footer class="insp-modal-footer">
                <div class="insp-modal-footer-group">
                  <span style={{ color: "var(--text-secondary)", "font-weight": "500" }}>
                    独立上下文窗口
                  </span>
                  <span
                    data-testid="subagent-modal-tool-scope"
                    style={{ "font-family": "var(--font-mono)" }}
                  >
                    {entry().toolScopeText}
                  </span>
                  <span>[ / ] 切换子代理</span>
                </div>

                <div class="insp-modal-footer-group">
                  <For each={entry().touchedFiles.slice(0, 2)}>
                    {(fp) => (
                      <button
                        type="button"
                        class="insp-chip-btn"
                        data-testid={`subagent-modal-linked-file-${fp}`}
                        title={`打开代码审阅（关闭后原路返回子 Agent）：${fp}`}
                        onClick={() =>
                          props.onOpenLinkedFile(fp, entry().subagentSessionId)
                        }
                      >
                        <Icon name="file-code-2" size={12} />
                        <span>{pathBasename(fp)}</span>
                      </button>
                    )}
                  </For>

                  <Show when={entry().touchedFiles.length > 2}>
                    <div class="insp-popover-wrap">
                      <button
                        type="button"
                        class="insp-chip-btn"
                        data-testid="subagent-modal-more-files-btn"
                        onClick={() => setFilesPopoverOpen((v) => !v)}
                      >
                        +{entry().touchedFiles.length - 2}
                      </button>
                      <Show when={filesPopoverOpen()}>
                        <div
                          class="insp-popover-menu"
                          data-testid="subagent-modal-more-files-popover"
                        >
                          <For each={entry().touchedFiles}>
                            {(fp) => (
                              <button
                                type="button"
                                class="insp-dir-btn"
                                data-testid={`subagent-modal-linked-file-pop-${fp}`}
                                onClick={() => {
                                  setFilesPopoverOpen(false);
                                  props.onOpenLinkedFile(
                                    fp,
                                    entry().subagentSessionId,
                                  );
                                }}
                              >
                                <span class="insp-dir-label">
                                  <Icon name="file-code-2" size={12} />
                                  <span class="insp-mono-truncate">{fp}</span>
                                </span>
                              </button>
                            )}
                          </For>
                        </div>
                      </Show>
                    </div>
                  </Show>

                  <button
                    type="button"
                    class="insp-chip-btn"
                    data-testid="subagent-modal-copy-transcript"
                    onClick={copyTranscript}
                  >
                    <Icon name="copy" size={12} />
                    <span>复制对话</span>
                  </button>
                </div>
              </footer>
            </div>
          </div>
        );
      }}
    </Show>
  );
}
