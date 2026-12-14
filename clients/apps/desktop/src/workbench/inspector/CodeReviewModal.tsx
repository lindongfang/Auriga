/**
 * 双栏只读 `源码 / Split Diff` 代码审阅工作台弹窗（Rank 3，`src/workbench/inspector/CodeReviewModal.tsx`）。
 *
 * 核心契约：
 * - 顶栏严格仅保留 `源码`（默认）与 `Split` 双视图切换，严禁出现 Unified 视图或还原/写入按钮；
 * - 实时模式透明加载内联与 `auriga-blob` 旁路双源，配合 `loadSeq` + `AbortController` 严格防竞态；
 * - 不可变历史轮次快照模式消费 `CodeReviewSnapshotBundle`，与实时工作区完全隔离；
 * - 新版行号单击及 `Shift + 单击` 区间连选生成 `@relative/path:Lstart-Lend`，旧版删除行号禁止作为当前坐标引用；
 * - 显式分层接入全局 `EscapeStack`（`modal` + `modal_substate`）及 `returnToSubagentId` 原路退回栈。
 */

import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  untrack,
} from "solid-js";
import type {
  SessionTransportPort,
  WorkspaceFileChangeKind,
  WorkspaceFileEntryWire,
} from "@auriga/contract-client";
import {
  CodeSelectionBar,
  DiffStatMeter,
  SourceCodeView,
  SplitDiffView,
  clampLineSelectionToLines,
  computeNextLineSelection,
  formatLineRangeRef,
  getFileLanguageLabel,
  hasFoldableSplitContext,
  normalizeFileChangeKind,
  type CodeLineSelectionRange,
  type NormalizedChangeKind,
} from "../../components/code/index.js";
import { Icon } from "../../components/ui/index.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  buildWorkspaceFileTree,
  filterWorkspaceFileTree,
  flattenWorkspaceTreeFiles,
  isAbortError,
  loadLiveWorkspaceFile,
  type BlobTextLoader,
  type CodeReviewSnapshotBundle,
  type LoadedCodeDocument,
  type WorkspaceTreeDirNode,
  type WorkspaceTreeNode,
} from "./inspector-model.js";

export type CodeReviewViewMode = "source" | "split";

export interface CodeSelectionAskPayload {
  readonly refSpec: string;
  readonly path: string;
  readonly startLine: number;
  readonly endLine: number;
  readonly snippet: string;
  readonly question: string;
}

export interface CodeReviewModalProps {
  readonly composerBusy?: boolean;
  readonly open: boolean;
  readonly nodeId: string;
  readonly sessionId: string | null;
  readonly transport: Pick<SessionTransportPort, "sendCommand"> | null;
  readonly loadBlobText: BlobTextLoader;
  readonly files: readonly WorkspaceFileEntryWire[];
  readonly initialPath: string | null;
  readonly initialSelection?: CodeLineSelectionRange | null | undefined;
  readonly initialViewMode?: CodeReviewViewMode | undefined;
  readonly snapshotBundle?: CodeReviewSnapshotBundle | null | undefined;
  readonly returnToSubagentId?: string | null | undefined;
  readonly onClose: () => void;
  readonly onBackToSubagent?: ((subagentSessionId: string) => void) | undefined;
  readonly onCopyText?: ((text: string, label: string) => void) | undefined;
  readonly onAttachReference?:
    | ((refSpec: string, path: string, changeKind: WorkspaceFileChangeKind | null) => void)
    | undefined;
  readonly onAskSelection?: ((payload: CodeSelectionAskPayload) => void) | undefined;
}

function isEditableKeyboardTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  return target.isContentEditable;
}

function changeColor(kind: NormalizedChangeKind): string {
  switch (kind) {
    case "added":
      return "var(--diff-add-text)";
    case "deleted":
      return "var(--diff-del-text)";
    case "modified":
      return "var(--amber)";
    default:
      return "var(--text-muted)";
  }
}

function splitBreadcrumb(filePath: string): {
  readonly dir: string;
  readonly name: string;
} {
  const norm = filePath.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  if (idx < 0) return { dir: "", name: norm };
  return {
    dir: norm.slice(0, idx).split("/").join(" / ") + " /",
    name: norm.slice(idx + 1),
  };
}

function ModalFileTreeBranch(props: {
  readonly nodes: readonly WorkspaceTreeNode[];
  readonly depth: number;
  readonly activePath: string | null;
  readonly forceExpandAll: boolean;
  readonly collapsedDirs: Readonly<Record<string, boolean>>;
  readonly onToggleDir: (path: string) => void;
  readonly onPickFile: (path: string) => void;
}) {
  return (
    <For each={props.nodes}>
      {(node) => (
        <Show
          when={node.kind === "dir"}
          fallback={(() => {
            const f = node as Exclude<WorkspaceTreeNode, WorkspaceTreeDirNode>;
            const active = () => props.activePath === f.path;
            return (
              <button
                type="button"
                class={`insp-file-row ${active() ? "is-selected" : ""}`}
                style={{
                  "padding-left": `${props.depth * 11 + 14}px`,
                  width: "100%",
                  "text-align": "left",
                }}
                data-testid={`code-modal-tree-file-${f.path}`}
                onClick={() => props.onPickFile(f.path)}
              >
                <span class="insp-file-main">
                  <span style={{ color: changeColor(f.changeKind), display: "inline-flex" }}>
                    <Icon name="file-code-2" size={13} />
                  </span>
                  <span
                    class={`insp-file-name ${
                      f.changeKind === "deleted" ? "is-deleted" : ""
                    }`}
                  >
                    {f.name}
                  </span>
                </span>
                <Show when={f.additions > 0 || f.deletions > 0}>
                  <span class="insp-file-meta">
                    <Show when={f.additions > 0}>
                      <span class="insp-stat-add">+{f.additions}</span>
                    </Show>
                    <Show when={f.deletions > 0}>
                      <span class="insp-stat-del">-{f.deletions}</span>
                    </Show>
                  </span>
                </Show>
              </button>
            );
          })()}
        >
          {(() => {
            const dir = node as WorkspaceTreeDirNode;
            const collapsed = () =>
              !props.forceExpandAll && Boolean(props.collapsedDirs[dir.path]);
            return (
              <div>
                <button
                  type="button"
                  class="insp-dir-btn"
                  style={{ "padding-left": `${props.depth * 11 + 6}px` }}
                  onClick={() => props.onToggleDir(dir.path)}
                >
                  <span class="insp-dir-label">
                    <Icon
                      name={collapsed() ? "chevron-right" : "chevron-down"}
                      size={12}
                    />
                    <Icon
                      name={collapsed() ? "folder" : "folder-open"}
                      size={13}
                    />
                    <span class="insp-mono-truncate">{dir.name}</span>
                  </span>
                </button>
                <Show when={!collapsed()}>
                  <ModalFileTreeBranch
                    nodes={dir.children}
                    depth={props.depth + 1}
                    activePath={props.activePath}
                    forceExpandAll={props.forceExpandAll}
                    collapsedDirs={props.collapsedDirs}
                    onToggleDir={props.onToggleDir}
                    onPickFile={props.onPickFile}
                  />
                </Show>
              </div>
            );
          })()}
        </Show>
      )}
    </For>
  );
}

export function CodeReviewModal(props: CodeReviewModalProps) {
  const [sidebarOpen, setSidebarOpen] = createSignal(true);
  const [sidebarFilter, setSidebarFilter] = createSignal<"changed" | "all">("changed");
  const [collapsedDirs, setCollapsedDirs] = createSignal<Record<string, boolean>>({});
  const [activePath, setActivePath] = createSignal<string | null>(null);
  const [viewMode, setViewMode] = createSignal<CodeReviewViewMode>("source");
  const [wrapLines, setWrapLines] = createSignal(false);
  const [expandAllContext, setExpandAllContext] = createSignal(false);
  const [expandedHunks, setExpandedHunks] = createSignal<Record<string, boolean>>({});

  const [searchOpen, setSearchOpen] = createSignal(false);
  const [searchQuery, setSearchQuery] = createSignal("");
  const [searchIdx, setSearchIdx] = createSignal(0);
  const [searchHitCount, setSearchHitCount] = createSignal(0);
  const [changeBlockCount, setChangeBlockCount] = createSignal(0);
  const [changeBlockCursor, setChangeBlockCursor] = createSignal(0);

  const [selectionAnchor, setSelectionAnchor] = createSignal<number | null>(null);
  const [selectionRange, setSelectionRange] = createSignal<CodeLineSelectionRange>({
    start: null,
    end: null,
  });
  const [pendingSelection, setPendingSelection] =
    createSignal<CodeLineSelectionRange | null>(null);
  const [askOpen, setAskOpen] = createSignal(false);

  const [liveLoading, setLiveLoading] = createSignal(false);
  const [liveError, setLiveError] = createSignal<string | null>(null);
  const [liveDoc, setLiveDoc] = createSignal<LoadedCodeDocument | null>(null);
  const [reloadTick, setReloadTick] = createSignal(0);

  let codeScrollRef: HTMLDivElement | undefined;
  let searchInputRef: HTMLInputElement | undefined;
  let loadSeq = 0;
  let activeAbort: AbortController | null = null;

  const isSnapshot = createMemo(() => Boolean(props.snapshotBundle));

  const sourceFiles = createMemo<readonly WorkspaceFileEntryWire[]>(() => {
    const snap = props.snapshotBundle;
    if (snap) {
      return snap.files;
    }
    return props.files;
  });

  const treeNodes = createMemo(() => {
    const raw = buildWorkspaceFileTree(sourceFiles());
    return filterWorkspaceFileTree(raw, {
      changedOnly: !isSnapshot() && sidebarFilter() === "changed",
      query: "",
    });
  });

  const navFiles = createMemo(() => flattenWorkspaceTreeFiles(treeNodes()));

  const clearSelectionState = () => {
    setSelectionAnchor(null);
    setSelectionRange({ start: null, end: null });
    setAskOpen(false);
  };

  // 打开弹窗或外部指定 initialPath 变化时同步内部焦点路径、视图与筛选器。
  createEffect(() => {
    if (!props.open) {
      activeAbort?.abort();
      activeAbort = null;
      setPendingSelection(null);
      return;
    }
    const targetPath =
      props.initialPath ?? untrack(() => sourceFiles()[0]?.path ?? null);
    const targetEntry = targetPath
      ? untrack(() => sourceFiles().find((f) => f.path === targetPath))
      : undefined;
    const isUnchangedLive =
      !props.snapshotBundle &&
      Boolean(targetEntry && normalizeFileChangeKind(targetEntry.changeKind) === null);

    setActivePath(targetPath);
    setViewMode(
      isUnchangedLive ? "source" : (props.initialViewMode ?? "source"),
    );
    setSearchOpen(false);
    setSearchQuery("");
    setSearchIdx(0);
    setChangeBlockCursor(0);
    setExpandAllContext(false);
    clearSelectionState();

    const initSel = props.initialSelection;
    setPendingSelection(
      initSel && initSel.start !== null && initSel.end !== null
        ? { start: initSel.start, end: initSel.end }
        : null,
    );

    // 若从外部打开了未变更工作区文件，自动把左侧列表筛选切为全部，保证文件可见。
    if (!props.snapshotBundle && targetPath && isUnchangedLive) {
      setSidebarFilter("all");
    }
  });

  // 实时模式加载文件：使用递增请求序号 + AbortController 防止慢响应覆盖快切换。
  createEffect(() => {
    if (!props.open) return;
    const snap = props.snapshotBundle;
    const path = activePath();
    void reloadTick();

    if (snap) {
      activeAbort?.abort();
      activeAbort = null;
      setLiveLoading(false);
      setLiveError(null);
      setLiveDoc(null);
      return;
    }

    if (!path || !props.sessionId || !props.transport) {
      setLiveLoading(false);
      setLiveError(null);
      setLiveDoc(null);
      return;
    }

    const fileEntry = untrack(() =>
      props.files.find((f) => f.path === path),
    );
    const changeHint = normalizeFileChangeKind(fileEntry?.changeKind);
    activeAbort?.abort();
    const controller = new AbortController();
    activeAbort = controller;
    const mySeq = ++loadSeq;

    setLiveLoading(true);
    setLiveError(null);

    void loadLiveWorkspaceFile({
      transport: props.transport,
      nodeId: props.nodeId,
      sessionId: props.sessionId,
      path,
      changeKindHint: changeHint,
      includeBase: true,
      loadBlobText: props.loadBlobText,
      signal: controller.signal,
    })
      .then((doc) => {
        if (controller.signal.aborted || mySeq !== loadSeq) return;
        setLiveDoc(doc);
        setLiveLoading(false);
      })
      .catch((err) => {
        if (controller.signal.aborted || isAbortError(err) || mySeq !== loadSeq) {
          return;
        }
        setLiveDoc(null);
        setLiveError(err instanceof Error ? err.message : String(err));
        setLiveLoading(false);
      });

    onCleanup(() => {
      controller.abort();
    });
  });

  const currentDoc = createMemo<LoadedCodeDocument | null>(() => {
    const path = activePath();
    if (!path) return null;
    const snap = props.snapshotBundle;
    if (snap) {
      return snap.docsByPath[path] ?? null;
    }
    return liveDoc();
  });

  // 外部通过 @path:Lstart-Lend 打开时，待文件加载完成后自动设置行选区并平滑滚动至可视区中部。
  createEffect(() => {
    if (!props.open) return;
    const pending = pendingSelection();
    if (!pending || pending.start === null || pending.end === null) return;
    if (liveLoading()) return;
    const curPath = activePath();
    const doc = currentDoc();
    if (!curPath || !doc || doc.path !== curPath) return;

    setPendingSelection(null);
    if (
      doc.isBinary ||
      doc.exceedsSizeLimit ||
      doc.changeKind === "deleted" ||
      doc.lines.length === 0
    ) {
      return;
    }

    const clamped = clampLineSelectionToLines(pending, doc.lines);
    if (clamped.start !== null && clamped.end !== null) {
      setSelectionAnchor(clamped.start);
      setSelectionRange(clamped);
      queueMicrotask(() => {
        const lineBtn = codeScrollRef?.querySelector(
          `[data-select-line="new:${clamped.start}"]`,
        );
        const rowEl =
          lineBtn?.closest(".insp-code-row, .insp-split-pair") ?? lineBtn;
        rowEl?.scrollIntoView?.({ block: "center", behavior: "smooth" });
      });
    }
  });

  const handleCloseOrReturn = () => {
    if (props.returnToSubagentId && props.onBackToSubagent) {
      props.onBackToSubagent(props.returnToSubagentId);
      return;
    }
    props.onClose();
  };

  const hasLineSelection = createMemo(
    () => selectionRange().start !== null && selectionRange().end !== null,
  );

  // 严格按 EscapeTier 注册：选行/搜索/追问子状态（tier: modal_substate）高于顶层弹窗（tier: modal）。
  useEscapeHandler(() =>
    props.open
      ? {
          id: "code-review-modal",
          tier: "modal",
          onEscape: handleCloseOrReturn,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.open && hasLineSelection()
      ? {
          id: "code-review-selection",
          tier: "modal_substate",
          onEscape: clearSelectionState,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.open && searchOpen()
      ? {
          id: "code-review-search",
          tier: "modal_substate",
          onEscape: () => setSearchOpen(false),
        }
      : null,
  );

  useEscapeHandler(() =>
    props.open && askOpen()
      ? {
          id: "code-review-ask",
          tier: "modal_substate",
          onEscape: () => setAskOpen(false),
        }
      : null,
  );

  const pickFile = (nextPath: string) => {
    if (nextPath === activePath()) return;
    setPendingSelection(null);
    const nextEntry = sourceFiles().find((f) => f.path === nextPath);
    if (
      !isSnapshot() &&
      viewMode() === "split" &&
      nextEntry &&
      normalizeFileChangeKind(nextEntry.changeKind) === null
    ) {
      setViewMode("source");
    }
    setActivePath(nextPath);
    setChangeBlockCursor(0);
    setSearchIdx(0);
    clearSelectionState();
  };

  const stepFile = (delta: number) => {
    const list = navFiles();
    if (list.length === 0) return;
    const cur = activePath();
    const curIdx = list.findIndex((f) => f.path === cur);
    const nextIdx =
      curIdx < 0 ? 0 : (curIdx + delta + list.length) % list.length;
    const nextFile = list[nextIdx];
    if (nextFile) {
      pickFile(nextFile.path);
    }
  };

  const stepSearchMatch = (delta: number) => {
    const total = searchHitCount();
    if (total <= 0) return;
    const next = (searchIdx() + delta + total) % total;
    setSearchIdx(next);
    queueMicrotask(() => {
      const target = codeScrollRef?.querySelector(
        `mark[data-search-hit-idx="${next}"]`,
      );
      target?.scrollIntoView?.({ block: "center", behavior: "auto" });
    });
  };

  const stepChangeBlock = (delta: number) => {
    const total = changeBlockCount();
    if (total <= 0) return;
    const next = (changeBlockCursor() + delta + total) % total;
    setChangeBlockCursor(next);
    queueMicrotask(() => {
      const target = codeScrollRef?.querySelector(
        `[data-diff-change-block="${next}"]`,
      );
      target?.scrollIntoView?.({ block: "center", behavior: "auto" });
    });
  };

  const openSearchBar = () => {
    setSearchOpen(true);
    queueMicrotask(() => {
      searchInputRef?.focus();
      searchInputRef?.select();
    });
  };

  // 全局快捷键：⌘F/Ctrl+F 唤起页内搜索，[ / ] 切换文件。
  createEffect(() => {
    if (!props.open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        openSearchBar();
        return;
      }
      if (isEditableKeyboardTarget(e.target)) {
        return;
      }
      if (e.key === "[") {
        e.preventDefault();
        stepFile(-1);
      } else if (e.key === "]") {
        e.preventDefault();
        stepFile(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => window.removeEventListener("keydown", onKeyDown));
  });

  const handleSelectNewLine = (lineNumber: number, shiftKey: boolean) => {
    setPendingSelection(null);
    const next = computeNextLineSelection(
      selectionRange(),
      selectionAnchor(),
      lineNumber,
      shiftKey,
    );
    if (next.range.start === null || next.range.end === null) {
      clearSelectionState();
      return;
    }
    setSelectionAnchor(next.anchor);
    setSelectionRange(next.range);
  };

  const selectedRefSpec = createMemo(() => {
    const path = activePath();
    const sel = selectionRange();
    if (!path || sel.start === null || sel.end === null) return null;
    return formatLineRangeRef(path, sel.start, sel.end);
  });

  const selectedSnippet = createMemo(() => {
    const doc = currentDoc();
    const sel = selectionRange();
    if (!doc || sel.start === null || sel.end === null) return "";
    return doc.lines
      .filter((l) => l.lineNumber >= sel.start! && l.lineNumber <= sel.end!)
      .map((l) => l.text)
      .join("\n");
  });

  const selectedLineCount = createMemo(() => {
    const sel = selectionRange();
    return sel.start !== null && sel.end !== null
      ? sel.end - sel.start + 1
      : 0;
  });

  const copyToClipboard = (text: string, label: string) => {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(text).catch(() => undefined);
    }
    props.onCopyText?.(text, label);
  };

  const activeFileEntry = createMemo(() =>
    sourceFiles().find((f) => f.path === activePath()) ?? null,
  );

  const navIndex = createMemo(() => {
    const list = navFiles();
    const cur = activePath();
    return list.findIndex((f) => f.path === cur);
  });

  const canFoldContext = createMemo(() => {
    const doc = currentDoc();
    if (!doc || viewMode() !== "split" || searchOpen()) return false;
    return hasFoldableSplitContext(doc.splitPairs);
  });

  const fullCopyText = createMemo(() => {
    const doc = currentDoc();
    if (!doc || doc.isBinary || doc.exceedsSizeLimit) return "";
    if (doc.changeKind === "deleted") {
      return doc.diffRows
        .filter((r) => r.type === "del")
        .map((r) => r.text)
        .join("\n");
    }
    return doc.lines.map((l) => l.text).join("\n");
  });

  const totalLineSummary = createMemo(() => {
    const doc = currentDoc();
    if (!doc || doc.exceedsSizeLimit) return null;
    if (doc.isBinary) {
      return `${Math.max(1, Math.round(doc.byteLen / 1024))} KiB (Binary)`;
    }
    const lineCount =
      doc.changeKind === "deleted" ? doc.deletions : doc.lines.length;
    return `${lineCount} lines`;
  });

  return (
    <Show when={props.open}>
      <div
        class="insp-modal-backdrop"
        data-testid="code-review-modal-backdrop"
        role="dialog"
        aria-modal="true"
        aria-label="只读代码审阅工作台"
        onClick={(e) => {
          if (e.target === e.currentTarget) handleCloseOrReturn();
        }}
      >
        <div class="insp-modal-card" data-testid="code-review-modal">
          {/* 顶栏：仅含 源码 / Split 双视图切换，严禁出现 Unified 或工作区文件还原按钮 */}
          <header class="insp-modal-header">
            <div class="insp-modal-header-left">
              <Show when={props.returnToSubagentId}>
                <button
                  type="button"
                  class="insp-back-btn"
                  data-testid="code-modal-back-to-subagent"
                  onClick={() => handleCloseOrReturn()}
                >
                  <Icon name="arrow-left" size={13} />
                  <span>返回子 Agent</span>
                </button>
              </Show>

              <button
                type="button"
                class="insp-icon-btn"
                data-testid="code-modal-toggle-sidebar"
                title={sidebarOpen() ? "收起左侧文件树" : "展开左侧文件树"}
                onClick={() => setSidebarOpen((v) => !v)}
              >
                <Icon name="panel-left" size={15} />
              </button>

              <div class="insp-divider-v" />

              <Show when={activePath()}>
                {(fp) => {
                  const bc = () => splitBreadcrumb(fp());
                  const kind = () =>
                    currentDoc()?.changeKind ??
                    normalizeFileChangeKind(activeFileEntry()?.changeKind);
                  return (
                    <>
                      <span
                        style={{
                          color: changeColor(kind()),
                          display: "inline-flex",
                          "flex-shrink": "0",
                        }}
                      >
                        <Icon name="file-code-2" size={15} />
                      </span>
                      <div class="insp-breadcrumb" title={fp()}>
                        <Show when={bc().dir}>
                          <span class="insp-breadcrumb-dir">{bc().dir}</span>
                        </Show>
                        <span
                          class={`insp-breadcrumb-file ${
                            kind() === "deleted" ? "is-deleted" : ""
                          }`}
                          data-testid="code-modal-active-filename"
                        >
                          {bc().name}
                        </span>
                      </div>
                      <button
                        type="button"
                        class="insp-icon-btn"
                        data-testid="code-modal-copy-path"
                        title="复制文件相对路径"
                        onClick={() => copyToClipboard(fp(), "文件路径")}
                      >
                        <Icon name="copy" size={13} />
                      </button>
                    </>
                  );
                }}
              </Show>

              <Show when={currentDoc()}>
                {(doc) => (
                  <Show when={doc().additions > 0 || doc().deletions > 0}>
                    <span class="insp-file-meta">
                      <Show when={doc().additions > 0}>
                        <span class="insp-stat-add">+{doc().additions}</span>
                      </Show>
                      <Show when={doc().deletions > 0}>
                        <span class="insp-stat-del">-{doc().deletions}</span>
                      </Show>
                      <DiffStatMeter
                        additions={doc().additions}
                        deletions={doc().deletions}
                      />
                    </span>
                  </Show>
                )}
              </Show>

              <Show when={isSnapshot()}>
                <span
                  class="insp-snapshot-badge"
                  data-testid="code-modal-snapshot-badge"
                >
                  <Icon name="history" size={12} />
                  <span>历史轮次快照 · 只读</span>
                </span>
              </Show>
            </div>

            <div class="insp-modal-header-right">
              {/* 严禁出现 Unified 或还原按钮 */}
              <div
                class="insp-segmented"
                role="group"
                aria-label="代码视图模式"
                data-testid="code-modal-view-switcher"
              >
                <button
                  type="button"
                  class={`insp-seg-btn ${viewMode() === "source" ? "is-active" : ""}`}
                  data-testid="code-modal-view-source"
                  onClick={() => setViewMode("source")}
                >
                  <Icon name="code-2" size={12} />
                  <span>源码</span>
                </button>
                <button
                  type="button"
                  class={`insp-seg-btn ${viewMode() === "split" ? "is-active" : ""}`}
                  data-testid="code-modal-view-split"
                  onClick={() => setViewMode("split")}
                >
                  <Icon name="columns-2" size={12} />
                  <span>Split</span>
                </button>
              </div>

              <div class="insp-segmented">
                <button
                  type="button"
                  class="insp-icon-btn"
                  data-testid="code-modal-prev-block"
                  title="上一变更块"
                  disabled={changeBlockCount() === 0}
                  onClick={() => stepChangeBlock(-1)}
                >
                  <Icon name="chevron-up" size={13} />
                </button>
                <span
                  style={{
                    padding: "0 4px",
                    "font-family": "var(--font-mono)",
                    "font-size": "11px",
                    color: "var(--text-muted)",
                  }}
                  data-testid="code-modal-block-counter"
                >
                  {changeBlockCount() > 0
                    ? `${changeBlockCursor() + 1}/${changeBlockCount()}`
                    : "0/0"}
                </span>
                <button
                  type="button"
                  class="insp-icon-btn"
                  data-testid="code-modal-next-block"
                  title="下一变更块"
                  disabled={changeBlockCount() === 0}
                  onClick={() => stepChangeBlock(1)}
                >
                  <Icon name="chevron-down" size={13} />
                </button>
              </div>

              <Show when={canFoldContext()}>
                <button
                  type="button"
                  class={`insp-icon-btn ${expandAllContext() ? "is-active" : ""}`}
                  data-testid="code-modal-toggle-context"
                  title={expandAllContext() ? "折叠未修改上下文" : "展开全部上下文"}
                  onClick={() => setExpandAllContext((v) => !v)}
                >
                  <Icon
                    name={expandAllContext() ? "chevrons-down-up" : "chevrons-up-down"}
                    size={14}
                  />
                </button>
              </Show>

              <button
                type="button"
                class={`insp-icon-btn ${wrapLines() ? "is-active" : ""}`}
                data-testid="code-modal-toggle-wrap"
                title="自动换行"
                aria-pressed={wrapLines()}
                onClick={() => setWrapLines((v) => !v)}
              >
                <Icon name="wrap-text" size={14} />
              </button>

              <button
                type="button"
                class={`insp-icon-btn ${searchOpen() ? "is-active" : ""}`}
                data-testid="code-modal-toggle-search"
                title="页内搜索 (Ctrl/⌘ + F)"
                onClick={() => (searchOpen() ? setSearchOpen(false) : openSearchBar())}
              >
                <Icon name="search-code" size={14} />
              </button>

              <div class="insp-segmented">
                <button
                  type="button"
                  class="insp-icon-btn"
                  data-testid="code-modal-prev-file"
                  title="上一个文件 ([)"
                  disabled={navFiles().length <= 1}
                  onClick={() => stepFile(-1)}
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
                  data-testid="code-modal-file-counter"
                >
                  {navFiles().length > 0
                    ? `${Math.max(0, navIndex()) + 1}/${navFiles().length}`
                    : "0/0"}
                </span>
                <button
                  type="button"
                  class="insp-icon-btn"
                  data-testid="code-modal-next-file"
                  title="下一个文件 (])"
                  disabled={navFiles().length <= 1}
                  onClick={() => stepFile(1)}
                >
                  <Icon name="chevron-right" size={13} />
                </button>
              </div>

              <button
                type="button"
                class="insp-icon-btn"
                data-testid="code-modal-close-btn"
                title="关闭弹窗 (Esc)"
                onClick={() => handleCloseOrReturn()}
              >
                <Icon name="x" size={15} />
              </button>
            </div>
          </header>

          {/* 页内搜索条 */}
          <Show when={searchOpen()}>
            <div class="insp-modal-search-bar" data-testid="code-modal-search-bar">
              <Icon name="search" size={14} />
              <input
                ref={(el) => {
                  searchInputRef = el;
                }}
                type="text"
                class="insp-modal-search-input"
                data-testid="code-modal-search-input"
                placeholder="在当前文件内容中搜索…（Enter 下一处，Shift+Enter 上一处，Esc 关闭）"
                value={searchQuery()}
                onInput={(e) => {
                  setSearchQuery(e.currentTarget.value);
                  setSearchIdx(0);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    stepSearchMatch(e.shiftKey ? -1 : 1);
                  }
                }}
              />
              <span
                data-testid="code-modal-search-counter"
                style={{
                  "font-family": "var(--font-mono)",
                  "font-size": "11px",
                  color: "var(--text-secondary)",
                }}
              >
                {searchHitCount() > 0
                  ? `${searchIdx() + 1}/${searchHitCount()}`
                  : "0/0"}
              </span>
              <button
                type="button"
                class="insp-icon-btn"
                data-testid="code-modal-search-prev"
                disabled={searchHitCount() === 0}
                onClick={() => stepSearchMatch(-1)}
              >
                <Icon name="chevron-up" size={13} />
              </button>
              <button
                type="button"
                class="insp-icon-btn"
                data-testid="code-modal-search-next"
                disabled={searchHitCount() === 0}
                onClick={() => stepSearchMatch(1)}
              >
                <Icon name="chevron-down" size={13} />
              </button>
              <button
                type="button"
                class="insp-icon-btn"
                data-testid="code-modal-search-close"
                onClick={() => setSearchOpen(false)}
              >
                <Icon name="x" size={13} />
              </button>
            </div>
          </Show>

          {/* 双栏主体：左侧目录树 + 右侧只读源码/Split Diff */}
          <div class="insp-modal-body">
            <Show when={sidebarOpen()}>
              <aside class="insp-modal-sidebar" data-testid="code-modal-sidebar">
                <div class="insp-modal-sidebar-head">
                  <span>{isSnapshot() ? "轮次快照文件" : "工作区文件"}</span>
                  <Show when={!isSnapshot()}>
                    <div class="insp-segmented">
                      <button
                        type="button"
                        class={`insp-seg-btn ${
                          sidebarFilter() === "changed" ? "is-active" : ""
                        }`}
                        data-testid="code-modal-filter-changed"
                        onClick={() => setSidebarFilter("changed")}
                      >
                        变更
                      </button>
                      <button
                        type="button"
                        class={`insp-seg-btn ${
                          sidebarFilter() === "all" ? "is-active" : ""
                        }`}
                        data-testid="code-modal-filter-all"
                        onClick={() => setSidebarFilter("all")}
                      >
                        全部
                      </button>
                    </div>
                  </Show>
                </div>

                <div class="insp-modal-sidebar-list">
                  <Show
                    when={treeNodes().length > 0}
                    fallback={
                      <div class="insp-empty-state">
                        <span>暂无可展示文件</span>
                      </div>
                    }
                  >
                    <ModalFileTreeBranch
                      nodes={treeNodes()}
                      depth={0}
                      activePath={activePath()}
                      forceExpandAll={isSnapshot() || sidebarFilter() === "changed"}
                      collapsedDirs={collapsedDirs()}
                      onToggleDir={(dirPath) =>
                        setCollapsedDirs((prev) => ({
                          ...prev,
                          [dirPath]: !prev[dirPath],
                        }))
                      }
                      onPickFile={pickFile}
                    />
                  </Show>
                </div>
              </aside>
            </Show>

            <main class="insp-modal-main">
              <div
                ref={(el) => {
                  codeScrollRef = el;
                }}
                class="insp-code-scroll"
                data-testid="code-modal-scroll-viewport"
              >
                <Show when={activePath()}>
                  {(fp) => (
                    <Show
                      when={viewMode() === "split"}
                      fallback={
                        <SourceCodeView
                          filePath={fp()}
                          lines={currentDoc()?.lines ?? []}
                          changeKind={currentDoc()?.changeKind ?? null}
                          addedLineNumbers={currentDoc()?.addedLineNumbers}
                          isBinary={currentDoc()?.isBinary}
                          exceedsSizeLimit={currentDoc()?.exceedsSizeLimit}
                          byteLen={currentDoc()?.byteLen}
                          loading={liveLoading()}
                          errorMessage={liveError()}
                          wrapLines={wrapLines()}
                          selection={selectionRange()}
                          searchQuery={searchOpen() ? searchQuery() : ""}
                          activeSearchHitIndex={searchIdx()}
                          onSelectLine={handleSelectNewLine}
                          onSwitchToSplit={() => setViewMode("split")}
                          onRetryLoad={() => setReloadTick((n) => n + 1)}
                          onSearchStatsChange={(stats) => {
                            setSearchHitCount(stats.hitCount);
                            setChangeBlockCount(stats.changeBlockCount);
                          }}
                        />
                      }
                    >
                      <SplitDiffView
                        filePath={fp()}
                        fileKey={
                          props.snapshotBundle
                            ? `${props.snapshotBundle.turnEventId}:${fp()}`
                            : fp()
                        }
                        pairs={currentDoc()?.splitPairs ?? []}
                        changeKind={currentDoc()?.changeKind ?? null}
                        additions={currentDoc()?.additions ?? 0}
                        deletions={currentDoc()?.deletions ?? 0}
                        isBinary={currentDoc()?.isBinary}
                        exceedsSizeLimit={currentDoc()?.exceedsSizeLimit}
                        byteLen={currentDoc()?.byteLen}
                        loading={liveLoading()}
                        errorMessage={liveError()}
                        leftHeaderLabel={
                          isSnapshot() ? "轮次变更前 (Old)" : "变更前 (Base / Old)"
                        }
                        rightHeaderLabel={
                          isSnapshot()
                            ? "轮次变更后 (Snapshot / New)"
                            : "变更后 (Working Tree / New)"
                        }
                        wrapLines={wrapLines()}
                        expandAllContext={expandAllContext()}
                        expandedHunkKeys={expandedHunks()}
                        selection={selectionRange()}
                        searchQuery={searchOpen() ? searchQuery() : ""}
                        activeSearchHitIndex={searchIdx()}
                        onSelectNewLine={handleSelectNewLine}
                        onToggleHunk={(key) =>
                          setExpandedHunks((prev) => ({
                            ...prev,
                            [key]: !prev[key],
                          }))
                        }
                        onSwitchToSource={() => setViewMode("source")}
                        onRetryLoad={() => setReloadTick((n) => n + 1)}
                        onSearchStatsChange={(stats) => {
                          setSearchHitCount(stats.hitCount);
                          setChangeBlockCount(stats.changeBlockCount);
                        }}
                      />
                    </Show>
                  )}
                </Show>
              </div>

              {/* 底部选中行号胶囊：仅由新版工作树正整数行号触发 */}
              <Show when={selectedRefSpec()}>
                {(refSpec) => (
                  <CodeSelectionBar
                    composerBusy={props.composerBusy}
                    refSpec={refSpec()}
                    lineCount={selectedLineCount()}
                    askOpen={askOpen()}
                    onToggleAsk={setAskOpen}
                    onCopySelection={() =>
                      copyToClipboard(selectedSnippet(), refSpec())
                    }
                    onAttachMention={() => {
                      const fp = activePath();
                      if (!fp) return;
                      props.onAttachReference?.(
                        refSpec(),
                        fp,
                        activeFileEntry()?.changeKind ?? null,
                      );
                    }}
                    onSubmitAsk={(question) => {
                      const fp = activePath();
                      const sel = selectionRange();
                      if (!fp || sel.start === null || sel.end === null) return;
                      props.onAskSelection?.({
                        refSpec: refSpec(),
                        path: fp,
                        startLine: sel.start,
                        endLine: sel.end,
                        snippet: selectedSnippet(),
                        question,
                      });
                    }}
                    onClearSelection={clearSelectionState}
                  />
                )}
              </Show>
            </main>
          </div>

          {/* 底部状态栏 */}
          <footer class="insp-modal-footer">
            <div class="insp-modal-footer-group">
              <span>{isSnapshot() ? "不可变历史快照 · 只读" : "只读代码审阅"}</span>
              <Show when={activePath()}>
                {(fp) => (
                  <span style={{ "font-family": "var(--font-mono)" }}>
                    {getFileLanguageLabel(fp())}
                  </span>
                )}
              </Show>
              <Show when={totalLineSummary()}>
                {(summary) => (
                  <span
                    data-testid="code-modal-line-count"
                    style={{ "font-family": "var(--font-mono)" }}
                  >
                    {summary()}
                  </span>
                )}
              </Show>
              <Show when={currentDoc()}>
                {(doc) => (
                  <span
                    data-testid="code-modal-source-kind"
                    style={{ "font-family": "var(--font-mono)" }}
                  >
                    {doc().sourceKind === "blob"
                      ? "auriga-blob 旁路全文"
                      : doc().sourceKind === "snapshot_blob"
                        ? "diffBlobId 旁路快照"
                        : doc().sourceKind === "snapshot_preview"
                          ? "内联快照预览"
                          : doc().sourceKind === "guarded"
                            ? "安全拦截"
                            : "内联直返"}
                  </span>
                )}
              </Show>
            </div>
            <div class="insp-modal-footer-group">
              <span class="insp-footer-hint">点击新版行号 · Shift+点击连选 · [ / ] 切换文件</span>
              <button
                type="button"
                class="insp-capsule-btn insp-footer-btn"
                data-testid="code-modal-copy-full-btn"
                disabled={liveLoading() || fullCopyText().length === 0}
                onClick={() =>
                  copyToClipboard(
                    fullCopyText(),
                    `${activePath() ?? "文件"} 全文`,
                  )
                }
              >
                <Icon name="copy" size={12} />
                <span>复制全文</span>
              </button>
              <button
                type="button"
                class="insp-capsule-btn is-primary insp-footer-btn"
                data-testid="code-modal-attach-file-btn"
                disabled={!activePath() || props.composerBusy}
                onClick={() => {
                  const fp = activePath();
                  if (!fp) return;
                  props.onAttachReference?.(
                    `@${fp}`,
                    fp,
                    activeFileEntry()?.changeKind ?? null,
                  );
                }}
              >
                <Icon name="at-sign" size={12} />
                <span>引用整份文件</span>
              </button>
            </div>
          </footer>
        </div>
      </div>
    </Show>
  );
}
