/**
 * 严格权限审批卡原语（支持命令/补丁双形态与子 Agent 冒泡来源跳转）：
 * - 原样逐个渲染控制面下发的全部 `PermissionOptionWire` 候选按钮（含 `label ?? optionId` 与 `kind`）及显式「取消本轮」按钮；
 * - 严禁压扁为布尔开关（零 checkbox / switch）；
 * - 当携带结构化 Diff 或 `FileDiffPayload` 时以「补丁预览」形态渲染，否则以「命令操作」形态渲染；
 * - 清晰标注子 Agent 会话归属（`subagentSessionId`）并支持跳转查看子 Agent；
 * - 提交裁决期间立即锁定全部按钮防重，终态（`approved` / `cancelled`）即刻冻结。
 */

import { For, Show, createMemo, createSignal } from "solid-js";
import {
  parseStructuredDiff,
  type ApprovalCardPayload,
  type FileDiffPayload,
  type PermissionDecisionInput,
  type StructuredDiffBlock,
} from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { DiffView } from "./DiffView.js";
import { createApprovalSubmitGuard, formatPermissionOption } from "./helpers.js";

export type ApprovalPayloadMode = "command" | "patch";

export interface ApprovalPayloadView {
  readonly mode: ApprovalPayloadMode;
  readonly commandPreview: string;
  readonly diffBlocks: readonly StructuredDiffBlock[];
}

/** 识别审批卡的命令或补丁双形态展示模型（纯函数，便于单元测试覆盖）。 */
export function resolveApprovalPayloadView(
  approval: ApprovalCardPayload,
  itemText?: string | null,
  fileDiff?: FileDiffPayload | null,
): ApprovalPayloadView {
  const fromText = itemText ? parseStructuredDiff(itemText) : [];
  if (fromText.length > 0) {
    return {
      mode: "patch",
      commandPreview: itemText?.trim() || approval.toolName,
      diffBlocks: fromText,
    };
  }
  if (fileDiff && fileDiff.files.length > 0) {
    const blocks: StructuredDiffBlock[] = [];
    for (const f of fileDiff.files) {
      const parsed = parseStructuredDiff(f.preview);
      if (parsed.length > 0) {
        blocks.push(...parsed);
      } else if (f.preview.trim().length > 0) {
        blocks.push({
          header: f.movePath ? `${f.path} -> ${f.movePath}` : f.path,
          lines: f.preview
            .replace(/\r\n?/g, "\n")
            .split("\n")
            .map((line) => ({
              type: line.startsWith("+")
                ? ("add" as const)
                : line.startsWith("-")
                  ? ("del" as const)
                  : line.startsWith("@@")
                    ? ("hunk" as const)
                    : ("context" as const),
              oldLineNumber: null,
              newLineNumber: null,
              content:
                line.startsWith("+") || line.startsWith("-")
                  ? line.slice(1)
                  : line,
            })),
        });
      }
    }
    if (blocks.length > 0) {
      return {
        mode: "patch",
        commandPreview: itemText?.trim() || approval.toolName,
        diffBlocks: blocks,
      };
    }
  }
  return {
    mode: "command",
    commandPreview: itemText?.trim() || approval.toolName,
    diffBlocks: [],
  };
}

export interface ApprovalCardProps {
  readonly itemKey: string;
  readonly approval: ApprovalCardPayload;
  readonly canInteract: boolean;
  readonly showIcons?: boolean | undefined;
  readonly itemText?: string | undefined;
  readonly fileDiff?: FileDiffPayload | null | undefined;
  readonly onDecide?:
    | ((approvalId: string, decision: PermissionDecisionInput) => Promise<void>)
    | undefined;
  readonly onJumpToSubagent?: ((subagentSessionId: string) => void) | undefined;
}

export function ApprovalCard(props: ApprovalCardProps) {
  const [submitting, setSubmitting] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [patchExpanded, setPatchExpanded] = createSignal(true);
  const submitGuard = createApprovalSubmitGuard();

  const isPending = () => props.approval.status === "pending";
  const isDisabled = () =>
    !isPending() || submitting() || !props.canInteract || !props.onDecide;

  const formattedOptions = () => props.approval.options.map(formatPermissionOption);
  const payloadView = createMemo(() =>
    resolveApprovalPayloadView(props.approval, props.itemText, props.fileDiff),
  );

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
      data-approval-mode={payloadView().mode}
    >
      <header class="tl-card-header">
        <div class="tl-approval-title-row">
          <span class="tl-role-badge tl-badge-warn">
            <Show when={props.showIcons}>
              <Icon name="shield-alert" size={12} />
            </Show>
            <span>{payloadView().mode === "patch" ? "补丁审批" : "权限审批"}</span>
          </span>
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
        <div class="tl-approval-header-right">
          <Show when={props.approval.subagentSessionId && props.onJumpToSubagent}>
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid={`approval-jump-subagent-${props.approval.approvalId}`}
              onClick={() => {
                const sid = props.approval.subagentSessionId;
                if (sid) {
                  props.onJumpToSubagent?.(sid);
                }
              }}
            >
              查看子 Agent
            </button>
          </Show>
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
        </div>
      </header>

      <Show
        when={payloadView().mode === "patch"}
        fallback={
          <Show when={props.itemText && props.itemText.trim().length > 0}>
            <pre
              class="tl-approval-command selectable-content scroll-region"
              data-testid={`approval-command-${props.approval.approvalId}`}
            >
              {payloadView().commandPreview}
            </pre>
          </Show>
        }
      >
        <div
          class="tl-approval-patch-wrap"
          data-testid={`approval-patch-${props.approval.approvalId}`}
        >
          <button
            type="button"
            class="tl-collapse-trigger tl-approval-patch-toggle"
            aria-expanded={patchExpanded()}
            onClick={() => setPatchExpanded((v) => !v)}
          >
            <span>
              {patchExpanded() ? "▾" : "▸"} 补丁差异预览（{payloadView().diffBlocks.length} 个区块）
            </span>
            <span class="tl-meta-muted">
              {patchExpanded() ? "收起补丁" : "展开补丁"}
            </span>
          </button>
          <Show when={patchExpanded()}>
            <DiffView blocks={payloadView().diffBlocks} />
          </Show>
        </div>
      </Show>

      <Show when={!props.canInteract && isPending()}>
        <div
          class="tl-meta-muted"
          data-testid={`approval-readonly-${props.approval.approvalId}`}
        >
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
            取消本轮
          </button>
        </div>
      </Show>

      <Show when={errorMsg()}>
        {(msg) => <div class="tl-error-note">{msg()}</div>}
      </Show>
    </article>
  );
}
