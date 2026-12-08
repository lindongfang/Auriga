/**
 * Codex 超集 `session_review`（原生内联代码审查）受控弹窗：
 * - 基于 `@kobalte/core/dialog` 与全局 LIFO `EscapeStack`（`tier: "modal"`）；
 * - 使用受控 `radiogroup` 胶囊切换四类 `ReviewTargetWire`，严禁原生 `<select>`；
 * - 遵守五道跨 WebView 样式防线，严禁 `innerHTML` 与 `props` 解构；
 * - 打开或切换 `sessionId` 时复位表单，不持久化任何输入参数。
 */

import { Dialog } from "@kobalte/core/dialog";
import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, untrack } from "solid-js";
import type { ReviewTargetWire, SessionSummary } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  REVIEW_BASE_BRANCH_PRESETS,
  REVIEW_TARGET_OPTIONS,
  buildReviewTargetPayload,
  type ReviewTargetKind,
  type SessionReviewGateState,
} from "./session-review-model.js";

export interface SessionReviewModalProps {
  readonly open: boolean;
  readonly nodeLabel: string;
  readonly session: SessionSummary | null;
  readonly gate: SessionReviewGateState;
  readonly busy?: boolean | undefined;
  readonly submitError?: string | null | undefined;
  readonly onClose: () => void;
  readonly onSubmit: (target: ReviewTargetWire) => void | Promise<void>;
}

export function SessionReviewModal(props: SessionReviewModalProps) {
  const [targetKind, setTargetKind] = createSignal<ReviewTargetKind>("uncommittedChanges");
  const [baseBranch, setBaseBranch] = createSignal("main");
  const [commitSha, setCommitSha] = createSignal("");
  const [commitTitle, setCommitTitle] = createSignal("");
  const [customInstructions, setCustomInstructions] = createSignal("");
  const [validationVisible, setValidationVisible] = createSignal(false);

  createEffect(
    on(
      () => [props.open, props.session?.sessionId] as const,
      ([open]) => {
        if (!open) {
          return;
        }
        untrack(() => {
          setTargetKind("uncommittedChanges");
          setBaseBranch("main");
          setCommitSha("");
          setCommitTitle("");
          setCustomInstructions("");
          setValidationVisible(false);
        });
      },
    ),
  );

  useEscapeHandler(() =>
    props.open && !props.busy
      ? {
          id: "modal-session-review",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const payloadCheck = createMemo(() =>
    buildReviewTargetPayload({
      kind: targetKind(),
      baseBranch: baseBranch(),
      commitSha: commitSha(),
      commitTitle: commitTitle(),
      customInstructions: customInstructions(),
    }),
  );

  const canInteractForm = createMemo(() => !props.busy && props.gate.enabled);

  const handleSelectKind = (kind: ReviewTargetKind) => {
    if (props.busy) return;
    setTargetKind(kind);
    setValidationVisible(false);
  };

  const handleSubmit = (event: SubmitEvent) => {
    event.preventDefault();
    if (!canInteractForm()) {
      return;
    }
    const result = payloadCheck();
    if (!result.valid) {
      setValidationVisible(true);
      return;
    }
    void props.onSubmit(result.target);
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !props.busy) {
          props.onClose();
        }
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay class="aw-modal-overlay" />
        <div class="aw-modal-positioner">
          <Dialog.Content
            class="aw-modal-content"
            data-testid="modal-session-review"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="file-diff" size={16} />
                <Dialog.Title class="aw-modal-title">启动原生代码审查</Dialog.Title>
                <span class="aw-modal-badge" data-testid="review-mode-badge">
                  session_review
                </span>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="modal-review-close"
                aria-label="关闭代码审查弹窗"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <form class="aw-modal-form" onSubmit={handleSubmit}>
              <div class="aw-modal-body scroll-region">
                <Show when={props.session}>
                  {(sess) => (
                    <div class="aw-modal-summary-card">
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">环境节点</span>
                        <span class="aw-modal-summary-val">{props.nodeLabel}</span>
                      </div>
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">当前会话</span>
                        <span class="aw-modal-summary-val">
                          {sess().title?.trim() || sess().sessionId}
                        </span>
                      </div>
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">工作区目录</span>
                        <span class="aw-modal-summary-val is-mono">{sess().workspacePath}</span>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={props.gate.disabledMessage}>
                  {(msg) => (
                    <div class="aw-modal-alert is-warn" data-testid="review-gate-warning">
                      <div class="aw-modal-alert-main">
                        <Icon name="alert-triangle" size={14} />
                        <span>{msg()}</span>
                      </div>
                    </div>
                  )}
                </Show>

                <div class="aw-modal-field">
                  <span class="aw-modal-label">选择审查目标（ReviewTarget）</span>
                  <div
                    class="aw-modal-chips"
                    role="radiogroup"
                    aria-label="代码审查目标类型"
                  >
                    <For each={REVIEW_TARGET_OPTIONS}>
                      {(opt) => {
                        const selected = () => targetKind() === opt.kind;
                        return (
                          <button
                            type="button"
                            role="radio"
                            aria-checked={selected()}
                            class={selected() ? "aw-modal-chip is-active" : "aw-modal-chip"}
                            data-testid={`review-target-${opt.kind}`}
                            disabled={props.busy}
                            onClick={() => handleSelectKind(opt.kind)}
                          >
                            <span class="aw-modal-chip-text">{opt.label}</span>
                          </button>
                        );
                      }}
                    </For>
                  </div>
                  <span class="aw-modal-hint" data-testid="review-target-description">
                    {REVIEW_TARGET_OPTIONS.find((o) => o.kind === targetKind())?.description}
                  </span>
                </div>

                <Switch>
                  <Match when={targetKind() === "uncommittedChanges"}>
                    <div
                      class="aw-modal-summary-card"
                      data-testid="review-uncommitted-info"
                    >
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">审查范围</span>
                        <span class="aw-modal-summary-val">
                          工作区全部未提交变更（暂存、未暂存与未跟踪文件）
                        </span>
                      </div>
                    </div>
                  </Match>

                  <Match when={targetKind() === "baseBranch"}>
                    <div class="aw-modal-field">
                      <label class="aw-modal-label" for="review-base-branch-input">
                        对比基准分支名
                      </label>
                      <input
                        id="review-base-branch-input"
                        type="text"
                        class={
                          validationVisible() && !payloadCheck().valid
                            ? "aw-modal-input is-mono is-invalid"
                            : "aw-modal-input is-mono"
                        }
                        data-testid="review-base-branch-input"
                        value={baseBranch()}
                        placeholder="例如 main"
                        disabled={props.busy}
                        onInput={(e) => {
                          setValidationVisible(true);
                          setBaseBranch(e.currentTarget.value);
                        }}
                      />
                      <div class="aw-modal-chips">
                        <For each={REVIEW_BASE_BRANCH_PRESETS}>
                          {(preset) => (
                            <button
                              type="button"
                              class={
                                baseBranch().trim() === preset
                                  ? "aw-modal-chip is-mono is-active"
                                  : "aw-modal-chip is-mono"
                              }
                              data-testid={`review-branch-preset-${preset}`}
                              disabled={props.busy}
                              onClick={() => {
                                setValidationVisible(true);
                                setBaseBranch(preset);
                              }}
                            >
                              {preset}
                            </button>
                          )}
                        </For>
                      </div>
                    </div>
                  </Match>

                  <Match when={targetKind() === "commit"}>
                    <div class="aw-modal-field">
                      <label class="aw-modal-label" for="review-commit-sha-input">
                        提交哈希（SHA）
                      </label>
                      <input
                        id="review-commit-sha-input"
                        type="text"
                        class={
                          validationVisible() && !payloadCheck().valid
                            ? "aw-modal-input is-mono is-invalid"
                            : "aw-modal-input is-mono"
                        }
                        data-testid="review-commit-sha-input"
                        value={commitSha()}
                        placeholder="例如 a1b2c3d4"
                        disabled={props.busy}
                        onInput={(e) => {
                          setValidationVisible(true);
                          setCommitSha(e.currentTarget.value);
                        }}
                      />
                    </div>
                    <div class="aw-modal-field">
                      <label class="aw-modal-label" for="review-commit-title-input">
                        展示标题（可选）
                      </label>
                      <input
                        id="review-commit-title-input"
                        type="text"
                        class="aw-modal-input"
                        data-testid="review-commit-title-input"
                        value={commitTitle()}
                        placeholder="可选：为此次提交审查补充简短说明…"
                        disabled={props.busy}
                        onInput={(e) => setCommitTitle(e.currentTarget.value)}
                      />
                    </div>
                  </Match>

                  <Match when={targetKind() === "custom"}>
                    <div class="aw-modal-field">
                      <label class="aw-modal-label" for="review-custom-instructions-input">
                        自定义审查指令（instructions）
                      </label>
                      <textarea
                        id="review-custom-instructions-input"
                        class={
                          validationVisible() && !payloadCheck().valid
                            ? "aw-modal-textarea is-invalid"
                            : "aw-modal-textarea"
                        }
                        data-testid="review-custom-instructions-input"
                        rows={4}
                        value={customInstructions()}
                        placeholder="例如：重点审查控制面并发边界、潜在空指针与异常处理遗漏…"
                        disabled={props.busy}
                        onInput={(e) => {
                          setValidationVisible(true);
                          setCustomInstructions(e.currentTarget.value);
                        }}
                      />
                    </div>
                  </Match>
                </Switch>

                <Show when={validationVisible() && !payloadCheck().valid && payloadCheck().error}>
                  {(errMsg) => (
                    <div class="aw-modal-alert is-danger" data-testid="review-validation-error">
                      <div class="aw-modal-alert-main">
                        <Icon name="alert-triangle" size={14} />
                        <span>{errMsg()}</span>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={props.submitError}>
                  {(errMsg) => (
                    <div class="aw-modal-alert is-danger" data-testid="review-submit-error">
                      <div class="aw-modal-alert-main">
                        <Icon name="alert-triangle" size={14} />
                        <span>{errMsg()}</span>
                      </div>
                    </div>
                  )}
                </Show>
              </div>

              <div class="aw-modal-footer">
                <button
                  type="button"
                  class="aw-modal-btn"
                  data-testid="review-cancel-btn"
                  disabled={props.busy}
                  onClick={() => props.onClose()}
                >
                  取消
                </button>
                <button
                  type="submit"
                  class="aw-modal-btn is-primary"
                  data-testid="review-submit-btn"
                  disabled={!canInteractForm()}
                >
                  <Icon name="file-diff" size={13} />
                  <span>{props.busy ? "正在启动审查…" : "开始代码审查"}</span>
                </button>
              </div>
            </form>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
