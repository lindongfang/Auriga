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
import type { BlobRangeLoader } from "../../components/timeline/helpers.js";
import { TimelineView } from "../../components/timeline/TimelineView.js";
import { DriverIcon, Icon } from "../../components/ui/index.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import type { InspectorSubagentViewEntry } from "./inspector-model.js";

export interface SubagentWorkbenchModalProps {
  readonly open: boolean;
  readonly subagents: readonly InspectorSubagentViewEntry[];
  readonly activeSubagentId: string | null;
  readonly subagentTimelines: Readonly<Record<string, SubagentTimelineState>>;
  readonly pendingGates?: SessionTreePendingGates | null | undefined;
  readonly canInteract: boolean;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly onSelectSubagent: (subagentSessionId: string) => void;
  readonly onClose: () => void;
  readonly onChangeDisplayMode?: ((mode: ChatDisplayMode) => void) | undefined;
  readonly onDecideApproval?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onRespondElicitation?:
    | ((elicitationId: string, decision: ElicitationDecisionInput) => Promise<void>)
    | undefined;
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

function resolveDriverLabel(driverId: string): string {
  const lower = driverId.toLowerCase();
  if (lower.includes("agy") || lower.includes("antigravity")) return "Antigravity";
  if (lower.includes("pi")) return "Pi";
  if (lower.includes("codex")) return "Codex";
  return driverId;
}

export function SubagentWorkbenchModal(props: SubagentWorkbenchModalProps) {
  const [sidebarOpen, setSidebarOpen] = createSignal(true);
  const [internalDisplayMode, setInternalDisplayMode] =
    createSignal<ChatDisplayMode>("all");
  const [filesPopoverOpen, setFilesPopoverOpen] = createSignal(false);
  const [loadingMore, setLoadingMore] = createSignal(false);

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

  // 自动按需拉取尚未加载正文的子代理首页。
  createEffect(() => {
    if (!props.open) {
      setFilesPopoverOpen(false);
      return;
    }
    const cur = activeEntry();
    if (!cur) return;
    const tl = props.subagentTimelines[cur.subagentSessionId];
    if ((!tl || tl.items.length === 0) && cur.hasHistory && props.onExpandSubagent) {
      void props.onExpandSubagent(cur.subagentSessionId).catch(() => undefined);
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
        const isWaiting = () =>
          entry().pendingApprovals > 0 || entry().pendingElicitations > 0;
        const isRunning = () => entry().status === "running";
        const dotCls = () => {
          if (isWaiting()) return "insp-dot insp-dot-mod insp-dot-pulse";
          if (isRunning()) return "insp-dot insp-dot-run insp-dot-pulse";
          if (entry().status === "failed") return "insp-dot insp-dot-del";
          return "insp-dot insp-dot-done";
        };
        const pillCls = () => {
          if (isWaiting()) return "insp-status-pill is-waiting";
          if (isRunning()) return "insp-status-pill is-running";
          if (entry().status === "failed") return "insp-status-pill is-failed";
          return "insp-status-pill is-done";
        };
        const statusLabel = () => {
          if (isWaiting()) return "待介入";
          if (isRunning()) return "运行中";
          if (entry().status === "failed") return "失败";
          if (entry().status === "cancelled") return "已取消";
          return "已完成";
        };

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

                  <span class={dotCls()} />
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
                    <span>{resolveDriverLabel(entry().driverId)}</span>
                    <span>·</span>
                    <span style={{ "font-family": "var(--font-mono)" }}>
                      {entry().modelLabel}
                    </span>
                  </span>

                  <span class={pillCls()} data-testid="subagent-modal-status">
                    {statusLabel()}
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
                  <Show when={isRunning()}>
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
                          const itemWait = () =>
                            item.pendingApprovals > 0 ||
                            item.pendingElicitations > 0;
                          const itemRun = () => item.status === "running";
                          const itemDot = () => {
                            if (itemWait())
                              return "insp-dot insp-dot-mod insp-dot-pulse";
                            if (itemRun())
                              return "insp-dot insp-dot-run insp-dot-pulse";
                            if (item.status === "failed")
                              return "insp-dot insp-dot-del";
                            return "insp-dot insp-dot-done";
                          };
                          return (
                            <button
                              type="button"
                              class={`insp-subagent-card ${
                                isActive() ? "is-selected" : ""
                              }`}
                              style={{
                                "border-color": isActive()
                                  ? "var(--accent-border)"
                                  : undefined,
                              }}
                              data-testid={`subagent-modal-pick-${item.subagentSessionId}`}
                              onClick={() => {
                                setFilesPopoverOpen(false);
                                props.onSelectSubagent(item.subagentSessionId);
                              }}
                            >
                              <div class="insp-subagent-top">
                                <span class="insp-subagent-title-wrap">
                                  <span class={itemDot()} />
                                  <span class="insp-subagent-title">
                                    {item.title}
                                  </span>
                                </span>
                              </div>
                              <div
                                class="insp-mono-truncate"
                                style={{
                                  color: "var(--text-secondary)",
                                  "font-size": "11px",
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
                    class="insp-subagent-scroll"
                    data-testid="subagent-modal-stream-viewport"
                  >
                    <div class="insp-subagent-stream-inner">
                      <TimelineView
                        testId={`subagent-modal-timeline-${entry().subagentSessionId}`}
                        items={activeTimelineState()?.items ?? []}
                        subagentTimelines={props.subagentTimelines}
                        canInteract={props.canInteract}
                        displayMode={displayMode()}
                        isSubagent={true}
                        providerId={entry().driverId}
                        modelLabel={entry().modelLabel}
                        pendingGates={props.pendingGates}
                        loadBlobRange={props.loadBlobRange}
                        onDecideApproval={props.onDecideApproval}
                        onRespondElicitation={props.onRespondElicitation}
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
                        onCopyCode={(code) =>
                          props.onCopyText?.(code, "代码块")
                        }
                        onCopyMessage={(item) =>
                          props.onCopyText?.(item.text, "消息正文")
                        }
                      />

                      <Show
                        when={
                          activeTimelineState()?.nextCursorTurn !== null &&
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
