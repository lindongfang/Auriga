/**
 * 外部原生会话只读预览条目列表（纯文本安全节点渲染，零 `innerHTML` 与危险链接注入）。
 */

import { For, Show } from "solid-js";
import type { ExternalPreviewItem } from "@auriga/contract-client";

export interface ExternalPreviewListProps {
  readonly nativeSessionId: string;
  readonly items: readonly ExternalPreviewItem[];
  readonly loading?: boolean | undefined;
}

export function ExternalPreviewList(props: ExternalPreviewListProps) {
  return (
    <div class="ext-preview-container" data-testid="external-preview-list">
      <div class="ext-preview-header">
        <strong>只读预览：{props.nativeSessionId}</strong>
        <span class="tl-meta-muted">共 {props.items.length} 条（未写入本地控制库/快照库）</span>
      </div>

      <Show when={props.loading}>
        <div class="tl-meta-muted" data-testid="external-preview-loading">
          正在只读加载外部原生会话重放…
        </div>
      </Show>

      <Show when={!props.loading && props.items.length === 0}>
        <div class="tl-meta-muted" data-testid="external-preview-empty">
          该外部原生会话暂无可预览条目。
        </div>
      </Show>

      <div class="ext-preview-items scroll-region">
        <For each={props.items}>
          {(item, index) => (
            <article class="tl-card" data-testid={`external-preview-item-${index()}`}>
              <div class="tl-card-header">
                <span class="tl-role-badge">{item.kind}</span>
                <span class="tl-meta-muted">
                  {item.subagentSessionId ? `子会话 ${item.subagentSessionId} · ` : ""}
                  {item.isComplete ? "已完成" : "进行中"}
                </span>
              </div>
              <pre class="tl-code-block selectable-content">{item.text}</pre>
            </article>
          )}
        </For>
      </div>
    </div>
  );
}
