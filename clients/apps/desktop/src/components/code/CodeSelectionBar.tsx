/**
 * 纯受控代码选区底部胶囊条（Rank 2，零 `workbench/*` 导入）。
 *
 * 仅在存在有效新版行号选区时呈现，提供：
 * - 展示精确 `@relative/path:Lstart-Lend` 引用标签与所选行数；
 * - 复制选中代码片段；
 * - 一键注入 `@relative/path:Lstart-Lend` 引用芯片至主对话输入框；
 * - 展开轻量追问输入并将选区与问题一并填入主对话输入坞草稿（不直接发送）。
 */

import { Show, createEffect, createSignal } from "solid-js";
import { Icon } from "../ui/Icon.js";

export interface CodeSelectionBarProps {
  readonly refSpec: string;
  readonly lineCount: number;
  readonly askOpen: boolean;
  readonly composerBusy?: boolean | undefined;
  readonly onToggleAsk: (open: boolean) => void;
  readonly onCopySelection: () => void;
  readonly onAttachMention: () => void;
  readonly onSubmitAsk: (question: string) => void;
  readonly onClearSelection: () => void;
}

export function CodeSelectionBar(props: CodeSelectionBarProps) {
  const [questionDraft, setQuestionDraft] = createSignal("");
  let askInputRef: HTMLInputElement | undefined;

  createEffect(() => {
    if (props.askOpen) {
      queueMicrotask(() => {
        askInputRef?.focus();
      });
    }
  });

  const handleAskSubmit = (e: SubmitEvent) => {
    e.preventDefault();
    if (props.composerBusy) return;
    const q = questionDraft().trim();
    props.onSubmitAsk(q);
    setQuestionDraft("");
    props.onToggleAsk(false);
  };

  return (
    <div
      class="insp-selection-capsule"
      data-testid="code-selection-capsule"
      role="region"
      aria-label="已选代码行操作栏"
    >
      <div class="insp-selection-row">
        <span class="insp-selection-ref" data-testid="code-selection-ref">
          {props.refSpec}
        </span>
        <span style={{ color: "var(--text-secondary)", "font-size": "11px" }}>
          已选 {props.lineCount} 行
        </span>
        <button
          type="button"
          class="insp-capsule-btn"
          data-testid="code-selection-copy-btn"
          onClick={() => props.onCopySelection()}
        >
          <Icon name="copy" size={12} />
          <span>复制选区</span>
        </button>
        <button
          type="button"
          class="insp-capsule-btn"
          data-testid="code-selection-ask-toggle-btn"
          onClick={() => props.onToggleAsk(!props.askOpen)}
        >
          <Icon name="message-circle-question" size={12} />
          <span>追问选区</span>
        </button>
        <button
          type="button"
          class="insp-capsule-btn is-primary"
          data-testid="code-selection-attach-btn"
          disabled={props.composerBusy}
          onClick={() => props.onAttachMention()}
        >
          <Icon name="at-sign" size={12} />
          <span>引用回对话</span>
        </button>
        <button
          type="button"
          class="insp-icon-btn"
          data-testid="code-selection-clear-btn"
          title="清除行选区"
          onClick={() => props.onClearSelection()}
        >
          <Icon name="x" size={13} />
        </button>
      </div>

      <Show when={props.askOpen}>
        <form
          class="insp-ask-form"
          data-testid="code-selection-ask-form"
          onSubmit={handleAskSubmit}
        >
          <input
            ref={(el) => {
              askInputRef = el;
            }}
            type="text"
            class="insp-ask-input"
            data-testid="code-selection-ask-input"
            placeholder={`针对 ${props.refSpec} 输入修改意见或问题（回车填入对话输入框）…`}
            value={questionDraft()}
            onInput={(e) => setQuestionDraft(e.currentTarget.value)}
          />
          <button
            type="submit"
            class="insp-capsule-btn is-primary"
            data-testid="code-selection-ask-submit-btn"
            disabled={props.composerBusy}
          >
            带选区填入对话
          </button>
        </form>
      </Show>
    </div>
  );
}
