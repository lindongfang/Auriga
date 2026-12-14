/**
 * 输入坞状态栈与主卡片内嵌状态条：
 * 1. `ComposerStatusStack`：独立悬浮在 `.awc-surface` 上方的可原地展开本轮只读 `PlanChecklist` 进度条
 *    （全部完成且回合结束自动隐藏并复位折叠态）；
 * 2. `ComposerSurfaceBanners`：内嵌于 `.awc-surface` 顶缘的节点断连重连横幅与服务端托管只读排队展示条
 *    （严禁前端 `splice` 撤回）。
 */

import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";
import type { PlanChecklistPayload, RemoteDisconnectCategory } from "@auriga/contract-client";
import { Icon } from "../../components/ui/index.js";
import { formatDisconnectCategoryLabel } from "../pairing-helpers.js";
import {
  computePlanBarSummary,
  resolvePlanBarHeading,
  type QueuedPromptDisplayItem,
} from "./composer-model.js";

export interface ComposerStatusStackProps {
  /** 用于切换会话时自动复位任务进度条折叠态的作用域键。 */
  readonly scopeKey: string;
  readonly planChecklist: PlanChecklistPayload | null;
  readonly isActiveTurn: boolean;
}

export interface ComposerSurfaceBannersProps {
  readonly nodeConnected: boolean;
  readonly nodeLabel: string;
  readonly disconnectCategory?: RemoteDisconnectCategory | null | undefined;
  readonly disconnectReason?: string | null | undefined;
  readonly reconnecting?: boolean | undefined;
  readonly onReconnectNode?: (() => void) | undefined;
  /** 来自服务端 `SessionSummary.queuedInputs` 的权威排队总数。 */
  readonly queuedCount: number;
  /** 可选由上层透传的只读排队展示明细（严禁在组件内删改）。 */
  readonly queuedItems?: readonly QueuedPromptDisplayItem[] | undefined;
}

export function ComposerStatusStack(props: ComposerStatusStackProps) {
  const [expanded, setExpanded] = createSignal(false);

  const planSummary = createMemo(() =>
    computePlanBarSummary(props.planChecklist, props.isActiveTurn),
  );

  // 切换会话或任务进度全部完成且回合结束时自动复位折叠态
  createEffect(
    on(
      () => props.scopeKey,
      () => {
        setExpanded(false);
      },
    ),
  );

  createEffect(() => {
    if (planSummary().shouldHide) {
      setExpanded(false);
    }
  });

  const hasPlanBar = createMemo(
    () => planSummary().total > 0 && !planSummary().shouldHide,
  );
  const planHeading = createMemo(() =>
    resolvePlanBarHeading(props.planChecklist?.title),
  );

  return (
    <Show when={hasPlanBar()}>
      <div class="awc-status-stack" data-testid="composer-status-stack">
        {/* 本轮只读任务进度条 */}
        <div class="awc-plan-bar" data-testid="composer-plan-bar">
          <button
            type="button"
            class="awc-plan-toggle"
            data-testid="composer-plan-toggle"
            aria-expanded={expanded()}
            onClick={() => setExpanded((prev) => !prev)}
          >
            <span class="awc-plan-summary-left">
              <Icon
                name="list-todo"
                size={14}
                class={planSummary().allCompleted ? "awc-chip-att-icon" : "awc-chip-ref-icon"}
              />
              <span class="awc-plan-title" data-testid="composer-plan-title">
                {planHeading().title}
              </span>
              <Show when={planHeading().subtitle}>
                {(sub) => (
                  <span
                    class="awc-plan-subtitle"
                    data-testid="composer-plan-subtitle"
                    title={sub()}
                  >
                    {sub()}
                  </span>
                )}
              </Show>
              <span class="awc-plan-badge" data-testid="composer-plan-count">
                {planSummary().completed}/{planSummary().total}
              </span>
              <span class="awc-plan-progress-track" aria-hidden="true">
                <span
                  class="awc-plan-progress-fill"
                  data-complete={planSummary().allCompleted ? "true" : "false"}
                  style={{ width: `${planSummary().percent}%` }}
                />
              </span>
              <span class="awc-plan-current-text">
                {planSummary().currentItem?.text ?? ""}
              </span>
            </span>
            <span class="awc-plan-toggle-hint">
              <span>{expanded() ? "收起事项" : "展开事项"}</span>
              <Icon name={expanded() ? "chevron-down" : "chevron-up"} size={14} />
            </span>
          </button>

          <Show when={expanded()}>
            <div class="awc-plan-items" data-testid="composer-plan-items">
              <For each={props.planChecklist?.items ?? []}>
                {(item) => {
                  const statusText = () =>
                    item.status === "completed"
                      ? "已完成"
                      : item.status === "in_progress"
                        ? "进行中"
                        : "待执行";
                  return (
                    <div class="awc-plan-item" data-testid={`composer-plan-item-${item.id}`}>
                      <span class="awc-plan-item-main">
                        <span class="awc-plan-dot" data-status={item.status}>
                          <Show when={item.status === "completed"}>
                            <Icon name="check" size={11} />
                          </Show>
                          <Show when={item.status === "in_progress"}>
                            <Icon name="activity" size={10} />
                          </Show>
                        </span>
                        <span class="awc-plan-item-text" data-status={item.status}>
                          {item.text}
                        </span>
                      </span>
                      <span class="awc-plan-item-status" data-status={item.status}>
                        {statusText()}
                      </span>
                    </div>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>
      </div>
    </Show>
  );
}

/** 内嵌于 `.awc-surface` 内部顶缘的断连重连横幅与服务端托管只读排队状态栏。 */
export function ComposerSurfaceBanners(props: ComposerSurfaceBannersProps) {
  const hasOfflineBanner = createMemo(() => !props.nodeConnected);
  const hasQueueBar = createMemo(
    () => props.queuedCount > 0 || (props.queuedItems?.length ?? 0) > 0,
  );
  const disconnectDetail = createMemo(() => {
    if (props.disconnectCategory) {
      return formatDisconnectCategoryLabel(props.disconnectCategory);
    }
    const reason = props.disconnectReason?.trim();
    return reason || formatDisconnectCategoryLabel(null);
  });

  return (
    <>
      {/* 1. 内嵌于卡片顶缘的离线/断连重连横幅 */}
      <Show when={hasOfflineBanner()}>
        <div class="awc-offline-banner" data-testid="composer-offline-banner">
          <span class="awc-offline-info">
            <Icon name="wifi-off" size={14} class="awc-offline-icon" />
            <span class="awc-offline-text">
              节点 {props.nodeLabel} 连接中断（{disconnectDetail()}）
            </span>
          </span>
          <Show when={props.onReconnectNode}>
            <button
              type="button"
              class="awc-reconnect-btn"
              data-testid="composer-reconnect-btn"
              disabled={props.reconnecting ?? false}
              onClick={() => props.onReconnectNode?.()}
            >
              {props.reconnecting ? "重连中..." : "立即重连"}
            </button>
          </Show>
        </div>
      </Show>

      {/* 2. 内嵌于卡片顶缘的服务端托管只读排队列表/摘要 */}
      <Show when={hasQueueBar()}>
        <div class="awc-queue-bar" data-testid="composer-queue-bar">
          <Show
            when={(props.queuedItems?.length ?? 0) > 0}
            fallback={
              <div class="awc-queue-row" data-testid="composer-queue-summary">
                <span class="awc-queue-left">
                  <Icon name="layers" size={14} class="awc-queue-icon" />
                  <span class="awc-queue-pill">已入队 {props.queuedCount}</span>
                  <span class="awc-queue-text">服务端托管排队中</span>
                </span>
                <span class="awc-queue-hint">本轮结束后自动按序执行</span>
              </div>
            }
          >
            <For each={props.queuedItems ?? []}>
              {(qItem, idx) => (
                <div class="awc-queue-row" data-testid={`composer-queue-item-${qItem.id}`}>
                  <span class="awc-queue-left">
                    <Icon name="layers" size={14} class="awc-queue-icon" />
                    <span class="awc-queue-pill">已入队 #{idx() + 1}</span>
                    <span class="awc-queue-text">{qItem.text}</span>
                  </span>
                  <span class="awc-queue-hint">排队等待中 · 自动执行</span>
                </div>
              )}
            </For>
          </Show>
        </div>
      </Show>
    </>
  );
}
