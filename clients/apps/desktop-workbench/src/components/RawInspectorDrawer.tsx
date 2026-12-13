/**
 * 只读原始载荷检查器抽屉（严格纯文本 `<pre><code>` 渲染，支持 `Escape` 与关闭按钮收起，零 `innerHTML`）。
 */

import { DetailReader } from "./timeline/detail-reader.js";
import { Show, For, createSignal, createEffect, createMemo, onCleanup, untrack } from "solid-js";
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
  // 外层按字段及修订重建，捕获本次读取的身份，禁止在途操作跟随下一修订。
  const { item, field, read } = untrack(() => ({
    item: props.drawer.item, field: { ...props.field }, read: props.drawer.readDetail,
  }));
  let viewport: HTMLPreElement | undefined;
  let lastScroll = 0;
  const reader = new DetailReader(field.status, async offset => {
    if (!item || !read) throw new Error("历史已过期");
    return read(item, field, offset);
  }, next => {
    const previous = untrack(view).segments;
    if (next.segments === previous) {
      setView(next);
      return;
    }
    // 滚动窗口最多两段。替换首尾时以重叠段定位，避免长段出窗导致跳动。
    const shared = next.segments.length > 1 && next.segments.find(part => previous.includes(part));
    const anchor = shared && viewport?.querySelector('[data-segment="' + shared.index + '"]');
    const before = anchor ? anchor.getBoundingClientRect().top : 0;
    const scroll = viewport?.scrollTop ?? 0;
    setView(next);
    if (viewport) {
      viewport.scrollTop = anchor ? scroll + anchor.getBoundingClientRect().top - before : 0;
      lastScroll = viewport.scrollTop;
    }
  });
  const [view, setView] = createSignal(reader.view);
  onCleanup(() => reader.dispose());
  const readable = () => props.drawer.readDetail &&
    !["source_missing", "write_gap", "unknown"].includes(field.status);
  const first = () => view().segments[0]?.index ?? -1;
  const last = () => view().segments.at(-1)?.index ?? -1;
  const scroll = () => {
    if (!viewport || !view().expanded || view().busy || view().failed) return;
    const direction = viewport.scrollTop - lastScroll;
    lastScroll = viewport.scrollTop;
    if (direction > 0 && last() + 1 < view().count &&
        viewport.scrollHeight - viewport.clientHeight - lastScroll < 160) {
      void reader.load(last() + 1, "forward");
    } else if (direction < 0 && first() > 0 && lastScroll < 160) {
      void reader.load(first() - 1, "backward");
    }
  };
  return (
    <section data-testid="history-detail" data-revision={field.revision}
      data-next-offset={view().nextOffset ?? "end"} data-index={view().index}
      aria-busy={view().busy || view().expanding}>
      <span aria-live="polite" data-testid="detail-status" data-status={view().failed ? "read_failed" : view().status}>
        {labels[field.field]} · {view().failed ? "读取失败" : statusText[view().status]}
        <Show when={view().count > 0}> · 已读 {view().count} 段</Show>
      </span>
      <Show when={view().expanding} fallback={
        <Show when={readable()}>
          <Show when={view().failed} fallback={
            <>
              <Show when={first() > 0}>
                <button type="button" class="desktop-button tl-btn-compact" disabled={view().busy}
                  onClick={() => void reader.load(first() - 1)}>上一段</button>
              </Show>
              <Show when={last() + 1 < view().count || view().nextOffset !== null}>
                <button type="button" class="desktop-button tl-btn-compact" disabled={view().busy}
                  onClick={() => void reader.load(last() + 1)}>
                  {last() + 1 < view().count ? "下一段" : view().count ? "加载下一段" : "读取详情"}
                </button>
              </Show>
              <Show when={!view().expanded && (view().nextOffset !== null || view().count > 1)}>
                <button type="button" class="desktop-button tl-btn-compact" disabled={view().busy}
                  onClick={() => void reader.expand()}>完整展开</button>
              </Show>
            </>
          }>
            <button type="button" class="desktop-button tl-btn-compact"
              onClick={() => void reader.retry()}>重试</button>
          </Show>
        </Show>
      }>
        <button type="button" class="desktop-button tl-btn-compact" onClick={() => reader.cancel()}>取消展开</button>
      </Show>
      <Show when={view().segments.length > 0}>
        <pre ref={viewport} class="tl-code-block scroll-region" data-testid="detail-window"
          style={{ "max-height": "min(45vh, 28rem)", "overflow-y": "auto", "overflow-anchor": "none" }}
          tabIndex={0} onScroll={scroll}>
          <For each={view().segments}>{part =>
            <span data-segment={part.index}>{part.body}</span>
          }</For>
        </pre>
      </Show>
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
            <For each={props.item?.details?.map(ref => ref.field)}>{name => {
              const field = () => props.item?.details?.find(ref => ref.field === name);
              return (
                <Show keyed when={JSON.stringify([props.item?.subagentSessionId, props.item?.itemKey,
                  props.item?.anchorSeq, name, field()?.revision, field()?.status])}>
                  {key => key && <Detail drawer={props} field={field()!} />}
                </Show>
              );
            }}</For>
          <pre class="tl-code-block scroll-region raw-inspector-pre" data-testid="raw-inspector-json">
            <code>{formattedJson()}</code>
          </pre>
          </div>
        </aside>
      </div>
    </Show>
  );
}
