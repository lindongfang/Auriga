/**
 * 受控工具调用卡：
 * - 常规长输出施加 `196px` 封顶摘要预览（`tl-tool-output-capped`），内存长输出支持原地展开完整正文；
 * - 若关联合法 `auriga-blob` 资源标识，则通过注入的 `loadBlobRange` 按 HTTP `Range` 分片按需加载并设限长保护；
 * - 支持 `defaultExpanded` 与「全展开」密度模式联动；内嵌结构化 Diff 视图且全量零 `innerHTML`。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { DiffView } from "./DiffView.js";
import {
  BLOB_CHUNK_BYTES,
  MAX_INLINE_BLOB_BYTES,
  buildToolCardDisplay,
  parseContentRange,
  parseContentRangeTotalBytes,
  type BlobRangeLoader,
} from "./helpers.js";

export interface ToolCallCardProps {
  readonly item: ProjectedTimelineItem;
  readonly loadBlobRange?: BlobRangeLoader | undefined;
  readonly defaultExpanded?: boolean | undefined;
}

export function ToolCallCard(props: ToolCallCardProps) {
  const [expandedInline, setExpandedInline] = createSignal(
    Boolean(props.defaultExpanded),
  );
  const [blobLoadedText, setBlobLoadedText] = createSignal<string | null>(null);
  const [blobNextOffset, setBlobNextOffset] = createSignal(0);
  const [blobTotalBytes, setBlobTotalBytes] = createSignal<number | null>(null);
  const [blobLoading, setBlobLoading] = createSignal(false);
  const [blobError, setBlobError] = createSignal<string | null>(null);
  const [activeBlobId, setActiveBlobId] = createSignal<string | null>(null);

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpandedInline(props.defaultExpanded);
    }
  });

  const display = createMemo(() => buildToolCardDisplay(props.item));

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

  return (
    <article
      class="tl-card tl-card-tool"
      data-testid={`tool-card-${props.item.itemKey}`}
    >
      <header class="tl-card-header">
        <span class="tl-tool-name">{display().toolName}</span>
        <span class="tl-meta-muted tl-tabular">
          {props.item.isComplete ? "已完成" : "执行中…"} · {display().summary.totalLines} 行
        </span>
      </header>

      <pre
        class={
          expandedInline()
            ? "tl-tool-output tl-tool-output-expanded selectable-content scroll-region"
            : "tl-tool-output tl-tool-output-capped selectable-content scroll-region"
        }
        data-testid={`tool-output-${props.item.itemKey}`}
      >
        {expandedInline() ? display().summary.fullText : display().summary.previewText}
      </pre>

      <div class="tl-tool-actions">
        <Show when={display().summary.isTruncated}>
          <button
            type="button"
            class="desktop-button tl-btn-compact"
            data-testid={`tool-expand-${props.item.itemKey}`}
            onClick={() => setExpandedInline((v) => !v)}
          >
            {expandedInline() ? "收起完整输出" : "展开完整输出"}
          </button>
        </Show>

        <For each={display().blobIds}>
          {(blobId) => (
            <Show when={props.loadBlobRange}>
              <button
                type="button"
                class="desktop-button tl-btn-compact"
                data-testid={`tool-load-blob-${blobId}`}
                disabled={blobLoading()}
                onClick={() => void handleLoadBlob(blobId, true)}
              >
                {blobLoading() && activeBlobId() === blobId
                  ? "分片加载中…"
                  : `加载全文 (${blobId.slice(0, 10)}…)`}
              </button>
            </Show>
          )}
        </For>
      </div>

      <Show when={blobError()}>
        {(msg) => <div class="tl-error-note">{msg()}</div>}
      </Show>

      <Show when={blobLoadedText() !== null}>
        <div
          class="tl-blob-panel"
          data-testid={`tool-blob-content-${props.item.itemKey}`}
        >
          <div class="tl-blob-panel-header">
            <span>大载荷分片正文（Range 已加载 {blobNextOffset()} B）</span>
            <Show when={hasMoreBlob() && activeBlobId()}>
              <button
                type="button"
                class="desktop-button tl-btn-compact"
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
          <pre class="tl-tool-output selectable-content scroll-region">
            {blobLoadedText() ?? ""}
          </pre>
          <Show when={hitBlobSafetyLimit()}>
            <div
              class="tl-meta-muted"
              data-testid={`tool-blob-limit-${props.item.itemKey}`}
            >
              已达页内安全展示上限（{MAX_INLINE_BLOB_BYTES} 字节），剩余内容未自动拉取以防界面卡顿。
            </div>
          </Show>
        </div>
      </Show>

      <Show when={display().diffBlocks.length > 0}>
        <DiffView blocks={display().diffBlocks} />
      </Show>
    </article>
  );
}
