/**
 * 单向只读任务规划清单卡片（`PlanChecklistPayload`）：
 * - 展示清单标题、完成计数、进度百分比条及步骤状态；
 * - 严禁渲染任何 `<input type="checkbox">` 或可点击修改状态的假勾选交互。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type {
  PlanChecklistItemStatus,
  PlanChecklistPayload,
} from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";

export interface PlanChecklistCardProps {
  readonly itemKey: string;
  readonly checklist: PlanChecklistPayload;
  readonly defaultExpanded?: boolean | undefined;
  readonly showIcons?: boolean | undefined;
}

function statusLabel(status: PlanChecklistItemStatus): string {
  switch (status) {
    case "completed":
      return "已完成";
    case "in_progress":
      return "进行中";
    case "pending":
      return "待执行";
    case "unknown":
    default:
      return "未知状态";
  }
}

export function PlanChecklistCard(props: PlanChecklistCardProps) {
  const [expanded, setExpanded] = createSignal(Boolean(props.defaultExpanded ?? true));

  createEffect(() => {
    if (props.defaultExpanded !== undefined) {
      setExpanded(props.defaultExpanded);
    }
  });

  const totalCount = createMemo(() => props.checklist.items.length);
  const doneCount = createMemo(
    () => props.checklist.items.filter((it) => it.status === "completed").length,
  );
  const progressPct = createMemo(() => {
    const total = totalCount();
    return total > 0 ? Math.round((doneCount() / total) * 100) : 0;
  });
  const titleText = createMemo(() => {
    const t = props.checklist.title?.trim();
    return t && t.length > 0 ? t : "本轮任务规划清单";
  });

  return (
    <section
      class="tl-card tl-card-plan"
      data-testid={`plan-checklist-card-${props.itemKey}`}
      data-readonly="true"
    >
      <button
        type="button"
        class="tl-collapse-trigger tl-plan-header"
        data-testid={`plan-checklist-toggle-${props.itemKey}`}
        aria-expanded={expanded()}
        onClick={() => setExpanded((prev) => !prev)}
      >
        <div class="tl-plan-title-group">
          <Show when={props.showIcons}>
            <span class="tl-plan-icon-badge" aria-hidden="true">
              <Icon name="list-todo" size={14} />
            </span>
          </Show>
          <strong class="tl-plan-title">{titleText()}</strong>
          <span
            class="tl-plan-count-pill"
            data-testid={`plan-checklist-count-${props.itemKey}`}
          >
            {doneCount()}/{totalCount()}
          </span>
          <span class="tl-plan-readonly-tag">只读快照</span>
        </div>
        <div class="tl-plan-progress-group">
          <div class="tl-plan-progress-track" aria-hidden="true">
            <div
              class={
                progressPct() === 100
                  ? "tl-plan-progress-fill tl-plan-progress-complete"
                  : "tl-plan-progress-fill"
              }
              style={{ width: `${progressPct()}%` }}
            />
          </div>
          <span class="tl-meta-muted tl-tabular">{progressPct()}%</span>
          <Show
            when={props.showIcons}
            fallback={<span>{expanded() ? "▾" : "▸"}</span>}
          >
            <Icon name={expanded() ? "chevron-up" : "chevron-down"} size={14} />
          </Show>
        </div>
      </button>

      <Show when={expanded()}>
        <ul
          class="tl-plan-list"
          data-testid={`plan-checklist-items-${props.itemKey}`}
        >
          <For each={props.checklist.items}>
            {(step) => (
              <li
                class={`tl-plan-step tl-plan-step-${step.status}`}
                data-testid={`plan-step-${props.itemKey}-${step.id}`}
                data-step-status={step.status}
              >
                <span
                  class="tl-plan-step-indicator"
                  aria-label={statusLabel(step.status)}
                >
                  <Show
                    when={props.showIcons}
                    fallback={
                      <span>
                        {step.status === "completed"
                          ? "✓"
                          : step.status === "in_progress"
                            ? "…"
                            : "·"}
                      </span>
                    }
                  >
                    <Show
                      when={step.status === "completed"}
                      fallback={
                        <Show
                          when={step.status === "in_progress"}
                          fallback={<span class="tl-plan-dot" aria-hidden="true" />}
                        >
                          <Icon name="loader-2" size={13} spin />
                        </Show>
                      }
                    >
                      <Icon name="check-circle-2" size={13} />
                    </Show>
                  </Show>
                </span>
                <span class="tl-plan-step-text selectable-content">{step.text}</span>
                <span class="tl-plan-step-status">{statusLabel(step.status)}</span>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </section>
  );
}
