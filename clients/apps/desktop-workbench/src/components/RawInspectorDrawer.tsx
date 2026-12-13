/**
 * 只读原始载荷检查器抽屉（严格纯文本 `<pre><code>` 渲染，支持 `Escape` 与关闭按钮收起，零 `innerHTML`）。
 */

import { Show, For, createSignal, createEffect, createMemo, onCleanup } from "solid-js";
import type { HistoryFieldRef, HistoryDetailResult, HistoryStatus, ProjectedTimelineItem } from "@auriga/contract-client";
import {
  formatTimelineItemRawJson,
  summarizeTimelineItemInspector,
} from "./timeline/inspector-helpers.js";

export interface RawInspectorDrawerProps {
  readonly readDetail?: ((item: ProjectedTimelineItem, ref: HistoryFieldRef, offset: number) =>
    Promise<HistoryDetailResult>) | undefined;
  readonly open: boolean;
  readonly item: ProjectedTimelineItem | null;
  readonly onClose: () => void;
}

const statusText: Record<HistoryStatus, string> = {
  complete: "完整", available: "可续读", source_missing: "来源缺失", write_gap: "写入缺口",
  truncated: "已裁剪", compacted: "已精简", read_failed: "读取失败", unknown: "未知",
};
const labels = {
  message: "消息", reasoning: "公开推理", tool_input: "工具输入", tool_output: "工具输出", diff_text: "文件差异",
};
function Detail(props: { drawer: RawInspectorDrawerProps; field: HistoryFieldRef }) {
  const [offset, setOffset] = createSignal<number | null>(0);
  const [busy, setBusy] = createSignal(false);
  const [body, setBody] = createSignal("");
  const [status, setStatus] = createSignal<HistoryStatus | undefined>();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let active = true;
  onCleanup(() => { active = false; });
  const load = async () => {
    const start = offset();
    const item = props.drawer.item;
    if (!item || busy() || start === null || !props.drawer.readDetail) return;
    setBusy(true);
    try {
      const result = await props.drawer.readDetail(item, props.field, start);
      if (!active || item !== props.drawer.item) return;
      const bytes = Uint8Array.from(atob(result.dataBase64), char => char.charCodeAt(0));
      const next = result.nextOffset ?? null;
      if (next !== null && (!bytes.length || next !== start + bytes.length)) {
        throw new Error("详情位置无效");
      }
      setBody(decoder.decode(bytes, { stream: next !== null }));
      setOffset(next);
      setStatus(next === null ? result.status : props.field.status);
    } catch {
      if (active) setStatus("read_failed");
    } finally {
      if (active) setBusy(false);
    }
  };
  return (
    <section data-testid="history-detail">
      {labels[props.field.field]} · {statusText[status() ?? props.field.status]}
      <Show when={props.drawer.readDetail && offset() !== null &&
        !["source_missing", "write_gap", "unknown"].includes(props.field.status)}>
        <button type="button" class="desktop-button tl-btn-compact" disabled={busy()} onClick={load}>
          {status() === "read_failed" ? "重试" : offset() ? "加载下一段" : "读取详情"}
        </button>
      </Show>
      <Show when={body()}><pre class="tl-code-block scroll-region">{body()}</pre></Show>
    </section>
  );
}

export function RawInspectorDrawer(props: RawInspectorDrawerProps) {
  const formattedJson = createMemo(() =>
    props.item ? formatTimelineItemRawJson(props.item) : "",
  );
  const summary = createMemo(() =>
    props.item ? summarizeTimelineItemInspector(props.item) : null,
  );

  createEffect(() => {
    if (!props.open || typeof window === "undefined") {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown);
    });
  });

  return (
    <Show when={props.open && props.item !== null}>
      <div
        class="raw-inspector-backdrop"
        data-testid="raw-inspector-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) {
            props.onClose();
          }
        }}
      >
        <aside
          class="raw-inspector-drawer"
          role="dialog"
          aria-modal="true"
          aria-label="原始载荷检查器"
          data-testid="raw-inspector-drawer"
        >
          <header class="raw-inspector-header">
            <div class="raw-inspector-title-group">
              <strong class="raw-inspector-title">原始载荷检查器 (RawInspector)</strong>
              <Show when={summary()}>
                {(meta) => (
                  <span class="tl-meta-muted">
                    key: {meta().key} · kind: {meta().kind} · turn: {meta().turnIndex} · anchor:{" "}
                    {meta().anchorSeq}
                  </span>
                )}
              </Show>
            </div>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid="raw-inspector-close-btn"
              onClick={() => props.onClose()}
            >
              关闭
            </button>
          </header>

          <div class="scroll-region raw-inspector-pre">
            <Show when={props.item?.display?.reasoningSource}>
              {source => <div>公开推理 · {{ text: "正文", summary: "摘要", unknown: "来源未知" }[source()]}</div>}
            </Show>
            <For each={props.item?.details}>{field => <Detail drawer={props} field={field} />}</For>
          <pre class="tl-code-block scroll-region raw-inspector-pre" data-testid="raw-inspector-json">
            <code>{formattedJson()}</code>
          </pre>
          </div>
        </aside>
      </div>
    </Show>
  );
}
