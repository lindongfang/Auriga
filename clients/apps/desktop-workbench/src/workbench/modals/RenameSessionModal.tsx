/**
 * 会话重命名受控弹窗（基于 `@kobalte/core/dialog` + `EscapeStack`）。
 * 传入空白标题时提交 `null`，交由控制面恢复默认展示名。
 */

import { Dialog } from "@kobalte/core/dialog";
import { createEffect, createSignal, on, untrack } from "solid-js";
import type { SessionSummary } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";

export interface RenameSessionModalProps {
  readonly open: boolean;
  readonly nodeId: string | null;
  readonly session: SessionSummary | null;
  readonly busy?: boolean | undefined;
  readonly onClose: () => void;
  readonly onConfirm: (nodeId: string, sessionId: string, title: string | null) => void | Promise<void>;
}

export function RenameSessionModal(props: RenameSessionModalProps) {
  const [draftTitle, setDraftTitle] = createSignal("");
  let inputRef: HTMLInputElement | undefined;

  createEffect(
    on(
      () => [props.open, props.session?.sessionId] as const,
      ([open, sessionId]) => {
        if (!open || !sessionId) {
          return;
        }
        const initialTitle = untrack(() => props.session?.title ?? "");
        setDraftTitle(initialTitle);
        queueMicrotask(() => {
          inputRef?.focus();
          inputRef?.select();
        });
      },
    ),
  );

  useEscapeHandler(() =>
    props.open && !props.busy
      ? {
          id: "modal-rename-session",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const handleSubmit = (e: SubmitEvent) => {
    e.preventDefault();
    if (!props.nodeId || !props.session || props.busy) {
      return;
    }
    const trimmed = draftTitle().trim();
    void props.onConfirm(
      props.nodeId,
      props.session.sessionId,
      trimmed.length > 0 ? trimmed : null,
    );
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
            class="aw-modal-content is-compact"
            data-testid="modal-rename-session"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="pencil" size={15} />
                <Dialog.Title class="aw-modal-title">重命名会话</Dialog.Title>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="modal-rename-close"
                aria-label="关闭重命名弹窗"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <form onSubmit={handleSubmit}>
              <div class="aw-modal-body">
                <div class="aw-modal-field">
                  <label class="aw-modal-label" for="rename-session-input">
                    会话标题（留空可恢复默认标题）
                  </label>
                  <input
                    ref={(el) => {
                      inputRef = el;
                    }}
                    id="rename-session-input"
                    type="text"
                    class="aw-modal-input"
                    data-testid="rename-session-input"
                    value={draftTitle()}
                    placeholder="输入新会话标题…"
                    disabled={props.busy}
                    onInput={(e) => setDraftTitle(e.currentTarget.value)}
                  />
                </div>
              </div>

              <div class="aw-modal-footer">
                <button
                  type="button"
                  class="aw-modal-btn"
                  data-testid="rename-session-cancel"
                  disabled={props.busy}
                  onClick={() => props.onClose()}
                >
                  取消
                </button>
                <button
                  type="submit"
                  class="aw-modal-btn is-primary"
                  data-testid="rename-session-submit"
                  disabled={props.busy}
                >
                  <Icon name="check" size={13} />
                  <span>{props.busy ? "保存中…" : "保存"}</span>
                </button>
              </div>
            </form>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
