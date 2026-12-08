/**
 * 对话区顶部唯一待介入聚合提醒条（Rank 3 画布容器）：
 * - 汇总主会话与嵌套子/孙会话全部待提问、待审批计数；
 * - 多于 1 项时提供 `◀ / ▶` 切换与 `i/N` 索引指示；
 * - 仅提供「定位处理」跳转按钮，严禁提供任何高危一键放行/盲批按钮。
 */

import { Show, createEffect, createMemo, createSignal } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import type {
  PendingAttentionItem,
  PendingAttentionSummary,
} from "./conversation-model.js";

export interface PendingAttentionBarProps {
  readonly summary: PendingAttentionSummary;
  readonly onLocateItem: (item: PendingAttentionItem) => void;
}

export function PendingAttentionBar(props: PendingAttentionBarProps) {
  const [focusIndex, setFocusIndex] = createSignal(0);

  createEffect(() => {
    const len = props.summary.items.length;
    if (len === 0) {
      setFocusIndex(0);
    } else if (focusIndex() >= len) {
      setFocusIndex(len - 1);
    }
  });

  const focusedItem = createMemo<PendingAttentionItem | undefined>(() => {
    const list = props.summary.items;
    if (list.length === 0) {
      return undefined;
    }
    const idx = Math.max(0, Math.min(list.length - 1, focusIndex()));
    return list[idx];
  });

  const countText = createMemo(() => {
    const parts: string[] = [];
    if (props.summary.elicitationCount > 0) {
      parts.push(`${props.summary.elicitationCount} 项待提问`);
    }
    if (props.summary.approvalCount > 0) {
      parts.push(`${props.summary.approvalCount} 项待审批`);
    }
    return parts.join(" · ");
  });

  const stepFocus = (delta: number) => {
    const len = props.summary.items.length;
    if (len <= 1) {
      return;
    }
    setFocusIndex((cur) => (cur + delta + len) % len);
  };

  return (
    <Show when={focusedItem()}>
      {(item) => {
        const tone = () => props.summary.tone;
        const barClass = () => {
          if (tone() === "rose") {
            return "conv-attention-bar conv-attention-high";
          }
          if (tone() === "cyan") {
            return "conv-attention-bar conv-attention-cyan";
          }
          return "conv-attention-bar conv-attention-amber";
        };
        const iconName = () => {
          if (tone() === "rose") {
            return "flame";
          }
          if (tone() === "cyan") {
            return "message-circle-question";
          }
          return "shield-alert";
        };
        return (
          <div
            class={barClass()}
            data-tone={tone()}
            role="region"
            aria-label="待介入事项提醒"
            data-testid="pending-attention-bar"
          >
            <div class="conv-attention-left">
              <span class="conv-attention-icon">
                <Icon name={iconName()} size={15} />
              </span>
            <span
              class="conv-attention-count tl-tabular"
              data-testid="pending-attention-count"
            >
              {countText()}
            </span>
            <span
              class="conv-attention-label"
              data-testid="pending-attention-label"
            >
              {item().label}
            </span>
            <Show when={item().subagentSessionId}>
              <span class="conv-attention-source">
                来源：{item().sourceLabel}
              </span>
            </Show>
          </div>

          <div class="conv-attention-right">
            <Show when={props.summary.totalCount > 1}>
              <div class="conv-attention-pager tl-tabular">
                <button
                  type="button"
                  class="conv-attention-step-btn"
                  data-testid="pending-attention-prev"
                  title="上一待处理项"
                  aria-label="上一待处理项"
                  onClick={() => stepFocus(-1)}
                >
                  ◀
                </button>
                <span data-testid="pending-attention-index">
                  {focusIndex() + 1}/{props.summary.totalCount}
                </span>
                <button
                  type="button"
                  class="conv-attention-step-btn"
                  data-testid="pending-attention-next"
                  title="下一待处理项"
                  aria-label="下一待处理项"
                  onClick={() => stepFocus(1)}
                >
                  ▶
                </button>
              </div>
            </Show>
            <button
              type="button"
              class="conv-attention-locate-btn"
              data-testid="pending-attention-locate"
              onClick={() => props.onLocateItem(item())}
            >
              定位处理
            </button>
          </div>
        </div>
        );
      }}
    </Show>
  );
}
