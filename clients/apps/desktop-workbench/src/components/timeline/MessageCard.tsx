/**
 * 受控安全对话消息卡片（零 `innerHTML`，支持结构化段落、代码块与安全链接降级）。
 */

import { For } from "solid-js";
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
  const blocks = () => parseMessageBlocks(props.item.text);

  return (
    <article
      class={isUser() ? "tl-card tl-card-user" : "tl-card tl-card-assistant"}
      data-testid={`timeline-item-${props.item.itemKey}`}
      data-kind={props.item.kind}
    >
      <header class="tl-card-header">
        <span class="tl-role-badge">
          {isUser() ? "用户提示" : "助手回复"}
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
