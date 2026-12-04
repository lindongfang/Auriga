/**
 * 严格权限审批卡原语：
 * - 原样逐个渲染控制面下发的全部 `PermissionOptionWire` 候选按钮（含 `label ?? optionId` 与 `kind`）及显式“取消”按钮；
 * - 严禁压扁为布尔开关（零 checkbox / switch）；
 * - 清晰标注子 Agent 会话归属（`subagentSessionId`）；
 * - 提交裁决期间立即锁定全部按钮防重，终态（`approved` / `cancelled`）即刻冻结。
 */

import { For, Show, createSignal } from "solid-js";
import type { ApprovalCardPayload, PermissionDecisionInput } from "@auriga/contract-client";
import { createApprovalSubmitGuard, formatPermissionOption } from "./helpers.js";

export interface ApprovalCardProps {
  readonly itemKey: string;
  readonly approval: ApprovalCardPayload;
  readonly canInteract: boolean;
  readonly onDecide?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
}

export function ApprovalCard(props: ApprovalCardProps) {
  const [submitting, setSubmitting] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const submitGuard = createApprovalSubmitGuard();

  const isPending = () => props.approval.status === "pending";
  const isDisabled = () => !isPending() || submitting() || !props.canInteract || !props.onDecide;

  const formattedOptions = () => props.approval.options.map(formatPermissionOption);

  const submitDecision = async (decision: PermissionDecisionInput) => {
    if (isDisabled() || !props.onDecide || !submitGuard.tryBegin()) {
      return;
    }
    setSubmitting(true);
    setErrorMsg(null);
    try {
      await props.onDecide(props.approval.approvalId, decision);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      submitGuard.finish();
      setSubmitting(false);
    }
  };

  return (
    <article
      class="tl-card tl-card-approval"
      data-testid={`approval-card-${props.approval.approvalId}`}
      data-approval-status={props.approval.status}
    >
      <header class="tl-card-header">
        <div class="tl-approval-title-row">
          <span class="tl-role-badge tl-badge-warn">权限审批</span>
          <strong class="tl-approval-tool">{props.approval.toolName}</strong>
          <Show when={props.approval.subagentSessionId}>
            {(subId) => (
              <span
                class="tl-subagent-tag"
                data-testid={`approval-subagent-${props.approval.approvalId}`}
              >
                子会话: {subId()}
              </span>
            )}
          </Show>
        </div>
        <span
          class="tl-approval-status"
          data-testid={`approval-status-${props.approval.approvalId}`}
        >
          {props.approval.status === "pending"
            ? submitting()
              ? "提交裁决中…"
              : "等待审批"
            : props.approval.status === "approved"
              ? `已裁决 (${props.approval.selectedOptionId ?? "selected"})`
              : props.approval.status === "cancelled"
                ? "已取消"
                : "未知状态"}
        </span>
      </header>

      <Show when={!props.canInteract && isPending()}>
        <div class="tl-meta-muted" data-testid={`approval-readonly-${props.approval.approvalId}`}>
          当前连接权限为只读视图，仅本机所有者可提交审批裁决。
        </div>
      </Show>

      <Show when={isPending() && props.canInteract}>
        <div
          class="tl-approval-options"
          data-testid={`approval-options-${props.approval.approvalId}`}
        >
          <For each={formattedOptions()}>
            {(opt) => (
              <button
                type="button"
                class="desktop-button tl-approval-btn"
                data-testid={`approval-option-${props.approval.approvalId}-${opt.optionId}`}
                disabled={isDisabled()}
                onClick={() =>
                  void submitDecision({
                    outcome: "selected",
                    optionId: opt.optionId,
                  })
                }
              >
                <span>{opt.label}</span>
                <Show when={opt.kind}>
                  {(kind) => <span class="tl-option-kind">{kind()}</span>}
                </Show>
              </button>
            )}
          </For>
          <button
            type="button"
            class="desktop-button desktop-button-danger tl-approval-btn"
            data-testid={`approval-cancel-${props.approval.approvalId}`}
            disabled={isDisabled()}
            onClick={() => void submitDecision({ outcome: "cancelled" })}
          >
            取消
          </button>
        </div>
      </Show>

      <Show when={errorMsg()}>
        {(msg) => <div class="tl-error-note">{msg()}</div>}
      </Show>
    </article>
  );
}
