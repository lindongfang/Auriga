/**
 * 基于 `@kobalte/core/alert-dialog` 的二次确认弹窗（无原生 `confirm()`、零 `innerHTML`）。
 */

import { AlertDialog } from "@kobalte/core/alert-dialog";

export interface ConfirmDialogProps {
  readonly open: boolean;
  readonly title: string;
  readonly description: string;
  readonly confirmLabel: string;
  readonly cancelLabel: string;
  readonly danger?: boolean | undefined;
  readonly busy?: boolean | undefined;
  readonly testId?: string | undefined;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}

export function ConfirmDialog(props: ConfirmDialogProps) {
  return (
    <AlertDialog
      open={props.open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !props.busy) {
          props.onCancel();
        }
      }}
    >
      <AlertDialog.Portal>
        <AlertDialog.Overlay class="kobalte-dialog-overlay" />
        <div class="kobalte-dialog-positioner">
          <AlertDialog.Content
            class="kobalte-dialog-content"
            data-testid={props.testId ?? "confirm-dialog"}
          >
            <AlertDialog.Title class="kobalte-dialog-title">
              {props.title}
            </AlertDialog.Title>
            <AlertDialog.Description class="kobalte-dialog-description selectable-content">
              {props.description}
            </AlertDialog.Description>
            <div class="kobalte-dialog-actions">
              <AlertDialog.CloseButton
                type="button"
                class="desktop-button"
                data-testid={props.testId ? `${props.testId}-cancel` : "confirm-dialog-cancel"}
                disabled={props.busy}
                onClick={() => props.onCancel()}
              >
                {props.cancelLabel}
              </AlertDialog.CloseButton>
              <button
                type="button"
                class={props.danger ? "desktop-button desktop-button-danger" : "desktop-button desktop-button-primary"}
                data-testid={props.testId ? `${props.testId}-confirm` : "confirm-dialog-confirm"}
                disabled={props.busy}
                onClick={() => props.onConfirm()}
              >
                {props.confirmLabel}
              </button>
            </div>
          </AlertDialog.Content>
        </div>
      </AlertDialog.Portal>
    </AlertDialog>
  );
}
