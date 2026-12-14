/**
 * 受控工具调用卡：
 * - 紧凑单行头部：语义图标 + 规范工具名 + 精简命令/路径摘要（超长省略）+ 耗时胶囊 + 状态/体量与折叠箭头；
 * - 按输出体量与 4 档过程展示密度自适应折叠或紧缩内边距；
 * - 长输出施加 `196px` 封顶摘要预览（`tl-tool-output-capped`），并在容器底缘提供轻量化日志脚注条；
 * - 若关联合法 `auriga-blob` 资源标识，则通过注入的 `loadBlobRange` 按 HTTP `Range` 分片按需加载并设限长保护；
 * - 内嵌结构化 Diff 视图且全量零 `innerHTML`。
 */

import { For, Show, createEffect, createMemo, createSignal, untrack } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import type { IconName } from "../ui/icon-paths.js";
import { DiffView } from "./DiffView.js";
import type { ChatDisplayMode } from "./density.js";
import {
  BLOB_CHUNK_BYTES,
  MAX_INLINE_BLOB_BYTES,
  buildToolCardDisplay,
  parseContentRange,
  parseContentRangeTotalBytes,
  resolveToolCardDefaultBodyOpen,
  type BlobRangeLoader,
  type ToolCardDisplayModel,
} from "./helpers.js";

export interface ToolCallCardProps {
  readonly item: ProjectedTimelineItem;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly defaultExpanded?: boolean | undefined;
  readonly displayMode?: ChatDisplayMode | undefined;
  readonly showIcons?: boolean | undefined;
  readonly compactInGroup?: boolean | undefined;
}

function resolveToolIconName(display: ToolCardDisplayModel): IconName {
  if (display.status === "running") {
    return "loader-2";
  }
  if (display.status === "error") {
    return "alert-triangle";
  }
  switch (display.category) {
    case "read":
      return "file-text";
    case "search":
      return "search-code";
    case "edit":
      return "file-diff";
    case "shell":
    case "other":
    default:
      return "terminal";
  }
}

function resolveToolIconClass(display: ToolCardDisplayModel): string {
  if (display.status === "running") {
    return "tl-tool-icon tl-tool-icon-running";
  }
  if (display.status === "error") {
    return "tl-tool-icon tl-tool-icon-error";
  }
  return `tl-tool-icon tl-tool-icon-${display.category}`;
}

export function ToolCallCard(props: ToolCallCardProps) {
  const display = createMemo(() => buildToolCardDisplay(props.item));
  const effectiveMode = createMemo<ChatDisplayMode>(() => props.displayMode ?? "all");
  const hasBody = createMemo(
    () =>
      display().hasRenderableOutput ||
      display().diffBlocks.length > 0 ||
      display().blobIds.length > 0,
  );
  const showFooter = createMemo(
    () =>
      display().needsLogCap ||
      (Boolean(props.loadBlobRange) && display().blobIds.length > 0),
  );
  const showIcons = () => props.showIcons ?? true;

  const [manualBodyToggle, setManualBodyToggle] = createSignal(false);
  const [bodyOpen, setBodyOpen] = createSignal(
    untrack(() =>
      resolveToolCardDefaultBodyOpen(
        display(),
        effectiveMode(),
        props.defaultExpanded,
      ),
    ),
  );
  const [expandedInline, setExpandedInline] = createSignal(
    untrack(
      () => Boolean(props.defaultExpanded) || effectiveMode() === "expanded",
    ),
  );
  const [blobLoadedText, setBlobLoadedText] = createSignal<string | null>(null);
  const [blobNextOffset, setBlobNextOffset] = createSignal(0);
  const [blobTotalBytes, setBlobTotalBytes] = createSignal<number | null>(null);
  const [blobLoading, setBlobLoading] = createSignal(false);
  const [blobError, setBlobError] = createSignal<string | null>(null);
  const [activeBlobId, setActiveBlobId] = createSignal<string | null>(null);

  createEffect(() => {
    const mode = effectiveMode();
    const explicitDefault = props.defaultExpanded;
    const itemKey = props.item.itemKey;
    void itemKey;
    setManualBodyToggle(false);
    if (explicitDefault !== undefined) {
      setExpandedInline(explicitDefault);
    } else {
      setExpandedInline(mode === "expanded");
    }
  });

  createEffect(() => {
    const curDisplay = display();
    const mode = effectiveMode();
    const explicitDefault = props.defaultExpanded;
    if (!manualBodyToggle()) {
      setBodyOpen(
        resolveToolCardDefaultBodyOpen(curDisplay, mode, explicitDefault),
      );
    }
  });

  const handleLoadBlob = async (blobId: string, resetOffset: boolean) => {
    const loader = props.loadBlobRange;
    if (!loader || blobLoading()) {
      return;
    }
    if (resetOffset) {
      setBlobTotalBytes(null);
      setBlobNextOffset(0);
    }
    const start = resetOffset ? 0 : blobNextOffset();
    if (start >= MAX_INLINE_BLOB_BYTES) {
      return;
    }
    const endInclusive = Math.min(
      start + BLOB_CHUNK_BYTES - 1,
      MAX_INLINE_BLOB_BYTES - 1,
    );
    setBlobLoading(true);
    setBlobError(null);
    setActiveBlobId(blobId);
    try {
      const chunk = await loader(blobId, start, endInclusive);
      const parsedRange = parseContentRange(chunk.contentRange);
      const total = parsedRange?.total ?? parseContentRangeTotalBytes(chunk.contentRange);
      if (total !== null) {
        setBlobTotalBytes(total);
      }
      setBlobLoadedText((prev) =>
        resetOffset || prev === null ? chunk.text : `${prev}${chunk.text}`,
      );
      const nextOffset = parsedRange
        ? parsedRange.endInclusive + 1
        : start + chunk.text.length;
      setBlobNextOffset(nextOffset);
    } catch (err) {
      setBlobError(err instanceof Error ? err.message : String(err));
    } finally {
      setBlobLoading(false);
    }
  };

  const hasMoreBlob = () => {
    const total = blobTotalBytes();
    const nextOff = blobNextOffset();
    if (nextOff === 0 || nextOff >= MAX_INLINE_BLOB_BYTES) {
      return false;
    }
    return total === null ? false : nextOff < total;
  };

  const hitBlobSafetyLimit = () => {
    const total = blobTotalBytes();
    const nextOff = blobNextOffset();
    return (
      total !== null &&
      total > MAX_INLINE_BLOB_BYTES &&
      nextOff >= MAX_INLINE_BLOB_BYTES
    );
  };

  const statusText = createMemo(() => {
    const d = display();
    if (d.status === "running") {
      return "执行中…";
    }
    if (d.status === "error") {
      return "失败";
    }
    if (d.hasRenderableOutput) {
      return `${d.outputSummary.totalLines} 行`;
    }
    if (d.diffBlocks.length > 0) {
      return `${d.diffBlocks.length} 处变更`;
    }
    if (d.blobIds.length > 0) {
      return "大输出";
    }
    return "已完成";
  });

  const statusClass = createMemo(() => {
    const st = display().status;
    if (st === "running") {
      return "tl-tool-status tl-tool-status-running";
    }
    if (st === "error") {
      return "tl-tool-status tl-tool-status-error";
    }
    return "tl-tool-status tl-tool-status-done";
  });

  const cardClass = createMemo(() => {
    const classes = ["tl-card", "tl-card-tool"];
    if (!hasBody()) {
      classes.push("tl-card-tool-single");
    }
    if (props.compactInGroup) {
      classes.push("tl-card-tool-in-group");
    }
    return classes.join(" ");
  });

  const outputClass = createMemo(() => {
    const classes = ["tl-tool-output", "selectable-content", "scroll-region"];
    if (display().outputTier === "short") {
      classes.push("tl-tool-output-short");
    }
    if (display().needsLogCap && !expandedInline()) {
      classes.push("tl-tool-output-capped");
    } else {
      classes.push("tl-tool-output-expanded");
    }
    return classes.join(" ");
  });

  const renderHeaderContent = () => (
    <>
      <span class="tl-tool-header-main">
        <Show when={showIcons()}>
          <Icon
            name={resolveToolIconName(display())}
            size={13}
            spin={display().status === "running"}
            class={resolveToolIconClass(display())}
          />
        </Show>
        <span class="tl-tool-name" title={display().toolName}>
          {display().toolName}
        </span>
        <Show when={display().commandSummary.length > 0}>
          <span
            class="tl-tool-command"
            title={display().commandSummary}
            data-testid={`tool-command-${props.item.itemKey}`}
          >
            {display().commandSummary}
          </span>
        </Show>
      </span>
      <span class="tl-tool-header-meta tl-tabular">
        <Show when={display().durationLabel}>
          {(dur) => (
            <span
              class="tl-tool-duration"
              data-testid={`tool-duration-${props.item.itemKey}`}
            >
              {dur()}
            </span>
          )}
        </Show>
        <span class={statusClass()}>{statusText()}</span>
        <Show when={hasBody()}>
          <Show
            when={showIcons()}
            fallback={
              <span class="tl-tool-chevron" aria-hidden="true">
                {bodyOpen() ? "▴" : "▾"}
              </span>
            }
          >
            <Icon
              name={bodyOpen() ? "chevron-up" : "chevron-down"}
              size={13}
              class="tl-tool-chevron"
            />
          </Show>
        </Show>
      </span>
    </>
  );

  return (
    <article
      class={cardClass()}
      data-testid={`tool-card-${props.item.itemKey}`}
      data-output-tier={display().outputTier}
      data-tool-status={display().status}
      data-compact-in-group={props.compactInGroup ? "true" : undefined}
    >
      <Show
        when={hasBody()}
        fallback={
          <div class="tl-tool-header tl-tool-header-single">
            {renderHeaderContent()}
          </div>
        }
      >
        <button
          type="button"
          class="tl-tool-header tl-tool-header-interactive"
          aria-expanded={bodyOpen()}
          data-testid={`tool-toggle-${props.item.itemKey}`}
          onClick={() => {
            setManualBodyToggle(true);
            setBodyOpen((v) => !v);
          }}
        >
          {renderHeaderContent()}
        </button>
      </Show>

      <Show when={hasBody() && bodyOpen()}>
        <div
          class="tl-tool-body"
          data-testid={`tool-body-${props.item.itemKey}`}
        >
          <Show when={display().hasRenderableOutput}>
            <pre
              class={outputClass()}
              data-testid={`tool-output-${props.item.itemKey}`}
            >
              {expandedInline()
                ? display().outputSummary.fullText
                : display().outputSummary.previewText}
            </pre>
          </Show>

          <Show when={display().diffBlocks.length > 0}>
            <div class="tl-tool-diff-wrap">
              <DiffView blocks={display().diffBlocks} />
            </div>
          </Show>

          <Show when={showFooter()}>
            <div
              class="tl-tool-footer"
              data-testid={`tool-footer-${props.item.itemKey}`}
            >
              <span class="tl-tool-footer-info tl-tabular">
                {display().hasRenderableOutput
                  ? `共 ${display().outputSummary.totalLines} 行工具输出日志`
                  : "大体积工具输出日志"}
              </span>
              <div class="tl-tool-footer-actions">
                <Show when={display().needsLogCap}>
                  <button
                    type="button"
                    class="tl-tool-footer-action"
                    data-testid={`tool-expand-${props.item.itemKey}`}
                    onClick={() => setExpandedInline((v) => !v)}
                  >
                    {expandedInline() ? "收起日志 ▴" : "展开全部日志 ▾"}
                  </button>
                </Show>

                <For each={display().blobIds}>
                  {(blobId, idx) => (
                    <Show when={props.loadBlobRange}>
                      <button
                        type="button"
                        class="tl-tool-footer-action"
                        data-testid={`tool-load-blob-${blobId}`}
                        disabled={blobLoading()}
                        onClick={() => void handleLoadBlob(blobId, true)}
                      >
                        {blobLoading() && activeBlobId() === blobId
                          ? "加载中…"
                          : display().blobIds.length > 1
                            ? `加载全文 #${idx() + 1}`
                            : "加载全文"}
                      </button>
                    </Show>
                  )}
                </For>
              </div>
            </div>
          </Show>

          <Show when={blobError()}>
            {(msg) => <div class="tl-error-note tl-tool-blob-error">{msg()}</div>}
          </Show>

          <Show when={blobLoadedText() !== null}>
            <div
              class="tl-blob-panel"
              data-testid={`tool-blob-content-${props.item.itemKey}`}
            >
              <div class="tl-blob-panel-header">
                <span class="tl-tabular">
                  大载荷分片正文（Range 已加载 {blobNextOffset()} B）
                </span>
                <Show when={hasMoreBlob() && activeBlobId()}>
                  <button
                    type="button"
                    class="tl-tool-footer-action"
                    data-testid={`tool-load-blob-more-${props.item.itemKey}`}
                    disabled={blobLoading()}
                    onClick={() => {
                      const id = activeBlobId();
                      if (id) {
                        void handleLoadBlob(id, false);
                      }
                    }}
                  >
                    继续加载下一分片
                  </button>
                </Show>
              </div>
              <pre class="tl-tool-output tl-tool-output-blob selectable-content scroll-region">
                {blobLoadedText() ?? ""}
              </pre>
              <Show when={hitBlobSafetyLimit()}>
                <div
                  class="tl-meta-muted tl-tool-blob-limit"
                  data-testid={`tool-blob-limit-${props.item.itemKey}`}
                >
                  已达页内安全展示上限（{MAX_INLINE_BLOB_BYTES} 字节），剩余内容未自动拉取以防界面卡顿。
                </div>
              </Show>
            </div>
          </Show>
        </div>
      </Show>
    </article>
  );
}
