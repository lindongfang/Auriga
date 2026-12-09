/**
 * 严格权限审批卡原语（支持命令/补丁双形态与子 Agent 冒泡来源跳转）：
 * - 原样逐个渲染控制面下发的全部 `PermissionOptionWire` 候选按钮（展示可读 `label`，协议 `kind` 用于语义色阶分层与无障碍元数据，不在按钮面平铺内部枚举字样）及显式「取消本轮」按钮；
 * - 严禁压扁为布尔开关（零 checkbox / switch）；
 * - 当携带结构化 Diff 或 `FileDiffPayload` 时以「补丁预览」形态渲染，否则以「命令操作」形态渲染；
 * - 清晰标注子 Agent 会话归属（`subagentSessionId`）并支持跳转查看子 Agent；
 * - 提交裁决期间立即锁定全部按钮防重，终态（`approved` / `cancelled`）即刻冻结。
 */

import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import {
  parseStructuredDiff,
  type ApprovalCardPayload,
  type FileDiffPayload,
  type PermissionDecisionInput,
  type StructuredDiffBlock,
} from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";
import { DiffView } from "./DiffView.js";
import {
  createApprovalSubmitGuard,
  formatPermissionOption,
  layoutApprovalOptions,
  resolvePermissionOptionHint,
  type LaidOutPermissionOption,
} from "./helpers.js";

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

/** 解析已裁决审批卡的面向用户可读选项标签（缺失时按 `kind` 兜底中文文案或 `optionId`）。 */
export function resolveApprovalSelectedLabel(
  approval: ApprovalCardPayload,
): string {
  const targetId = approval.selectedOptionId;
  if (!targetId) {
    return "已确认";
  }
  const matched = approval.options.find((opt) => opt.optionId === targetId);
  if (matched) {
    return formatPermissionOption(matched).label;
  }
  return targetId;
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
  const [moreAllowOpen, setMoreAllowOpen] = createSignal(false);
  const submitGuard = createApprovalSubmitGuard();

  const isPending = () => props.approval.status === "pending";
  const isDisabled = () =>
    !isPending() || submitting() || !props.canInteract || !props.onDecide;

  const optionLayout = createMemo(() => layoutApprovalOptions(props.approval.options));
  const payloadView = createMemo(() =>
    resolveApprovalPayloadView(props.approval, props.itemText, props.fileDiff),
  );

  createEffect(() => {
    if (!isPending() || optionLayout().overflowAllowAlways.length === 0) {
      setMoreAllowOpen(false);
    }
  });

  const submitDecision = async (decision: PermissionDecisionInput) => {
    if (isDisabled() || !props.onDecide || !submitGuard.tryBegin()) {
      return;
    }
    setMoreAllowOpen(false);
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

  const renderOptionButton = (opt: LaidOutPermissionOption, isMenuItem = false) => {
    const hint = resolvePermissionOptionHint(opt.kind);
    const titleText = hint && hint !== opt.label ? `${opt.label} — ${hint}` : opt.label;
    return (
      <button
        type="button"
        role={isMenuItem ? "menuitem" : undefined}
        class={
          isMenuItem
            ? `desktop-button tl-approval-btn tl-approval-btn-${opt.tone} tl-approval-more-item`
            : `desktop-button tl-approval-btn tl-approval-btn-${opt.tone}`
        }
        data-testid={`approval-option-${props.approval.approvalId}-${opt.optionId}`}
        data-option-kind={opt.kind ?? ""}
        data-approval-tone={opt.tone}
        title={titleText}
        disabled={isDisabled()}
        onClick={() =>
          void submitDecision({
            outcome: "selected",
            optionId: opt.optionId,
          })
        }
      >
        <span class="tl-approval-btn-label">{opt.label}</span>
      </button>
    );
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
          <span
            class={
              props.approval.status === "cancelled"
                ? "tl-role-badge tl-badge-danger"
                : props.approval.status === "approved"
                  ? "tl-role-badge tl-badge-ok"
                  : "tl-role-badge tl-badge-warn"
            }
          >
            <Show when={props.showIcons}>
              <Icon
                name={
                  props.approval.status === "approved"
                    ? "shield-check"
                    : props.approval.status === "cancelled"
                      ? "shield-x"
                      : payloadView().mode === "patch"
                        ? "file-diff"
                        : "shield-alert"
                }
                size={12}
              />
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
            class={`tl-approval-status is-${props.approval.status}`}
            data-testid={`approval-status-${props.approval.approvalId}`}
            data-selected-option-id={props.approval.selectedOptionId ?? undefined}
          >
            {props.approval.status === "pending"
              ? submitting()
                ? "提交裁决中…"
                : "等待审批"
              : props.approval.status === "approved"
                ? `已裁决 · ${resolveApprovalSelectedLabel(props.approval)}`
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
          onKeyDown={(e) => {
            if (e.key === "Escape" && moreAllowOpen()) {
              e.stopPropagation();
              setMoreAllowOpen(false);
            }
          }}
        >
          <For each={optionLayout().primaryBeforeMore}>
            {(opt) => renderOptionButton(opt)}
          </For>

          <Show when={optionLayout().overflowAllowAlways.length > 0}>
            <button
              type="button"
              class="desktop-button tl-approval-btn tl-approval-btn-allow_always tl-approval-more-trigger"
              data-testid={`approval-more-allow-${props.approval.approvalId}`}
              aria-expanded={moreAllowOpen()}
              aria-haspopup="menu"
              disabled={isDisabled()}
              onClick={() => setMoreAllowOpen((v) => !v)}
            >
              <span class="tl-approval-btn-label">
                更多允许 ({optionLayout().overflowAllowAlways.length}) {moreAllowOpen() ? "▴" : "▾"}
              </span>
            </button>
          </Show>

          <For each={optionLayout().primaryAfterMore}>
            {(opt) => renderOptionButton(opt)}
          </For>

          <button
            type="button"
            class="desktop-button desktop-button-danger tl-approval-btn tl-approval-btn-cancel"
            data-testid={`approval-cancel-${props.approval.approvalId}`}
            data-approval-tone="cancel"
            title="取消当前操作并中止本轮"
            disabled={isDisabled()}
            onClick={() => void submitDecision({ outcome: "cancelled" })}
          >
            取消本轮
          </button>
        </div>

        <Show when={moreAllowOpen() && optionLayout().overflowAllowAlways.length > 0}>
          <div
            class="tl-approval-more-menu"
            role="menu"
            aria-label="更多永久允许选项"
            data-testid={`approval-more-allow-menu-${props.approval.approvalId}`}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                setMoreAllowOpen(false);
              }
            }}
          >
            <For each={optionLayout().overflowAllowAlways}>
              {(opt) => renderOptionButton(opt, true)}
            </For>
          </div>
        </Show>
      </Show>

      <Show when={errorMsg()}>
        {(msg) => <div class="tl-error-note">{msg()}</div>}
      </Show>
    </article>
  );
}
