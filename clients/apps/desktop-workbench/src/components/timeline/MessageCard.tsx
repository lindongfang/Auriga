/**
 * 受控安全对话消息卡片（零 `innerHTML`，支持结构化段落、代码块与安全链接降级）。
 */

import { For, Show } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { parseMessageBlocks, type InlineSegment } from "./helpers.js";

export interface MessageCardProps {
  readonly item: ProjectedTimelineItem;
}

function renderSegment(seg: InlineSegment) {
  if (seg.kind === "link") {
    return (
      <a
        class="tl-safe-link"
        href={seg.href}
        target="_blank"
        rel="noopener noreferrer"
      >
        {seg.label}
      </a>
    );
  }
  return <span>{seg.text}</span>;
}

export function MessageCard(props: MessageCardProps) {
  const isUser = () => props.item.kind === "user_prompt";
  const isCancelledQueued = () =>
    isUser() && props.item.promptStatus === "cancelled_queued";
  const blocks = () => parseMessageBlocks(props.item.text);

  return (
    <article
      class={[
        "tl-card",
        isUser() ? "tl-card-user" : "tl-card-assistant",
        isCancelledQueued() ? "tl-card-cancelled-queued" : "",
      ]
        .filter(Boolean)
        .join(" ")}
      data-testid={`timeline-item-${props.item.itemKey}`}
      data-kind={props.item.kind}
      data-prompt-status={props.item.promptStatus ?? undefined}
    >
      <header class="tl-card-header">
        <span class="tl-header-badges">
          <span class="tl-role-badge">
            {isUser() ? "用户提示" : "助手回复"}
          </span>
          <Show when={isCancelledQueued()}>
            <span
              class="tl-status-cancelled-queued"
              data-testid={`timeline-prompt-status-${props.item.itemKey}`}
            >
              已取消（未派发）
            </span>
          </Show>
        </span>
        <span class="tl-meta-muted">
          #{props.item.anchorSeq} · {props.item.isComplete ? "已完成" : "生成中…"}
        </span>
      </header>
      <div class="tl-card-body selectable-content">
        <For each={blocks()}>
          {(block) =>
            block.kind === "code" ? (
              <pre class="tl-code-block scroll-region">
                <code data-language={block.language || undefined}>{block.code}</code>
              </pre>
            ) : (
              <p class="tl-paragraph">
                <For each={block.lines}>
                  {(lineSegs, lineIdx) => (
                    <>
                      {lineIdx() > 0 ? <br /> : null}
                      <For each={lineSegs}>{(seg) => renderSegment(seg)}</For>
                    </>
                  )}
                </For>
              </p>
            )
          }
        </For>
      </div>
    </article>
  );
}
