/**
 * 首次启动模式二选一居中引导弹窗（「本机 + 远程宿主」 vs 「纯远程客户端」）。
 *
 * 严格遵循零 `innerHTML`、零 props 解构与受控居中对话框语义。
 */

import { Dialog } from "@kobalte/core/dialog";
import { Show } from "solid-js";

export interface StartupModeDialogProps {
  readonly open: boolean;
  readonly busy: boolean;
  readonly errorMessage: string | null;
  readonly onSelectMode: (mode: "local_host" | "remote_only") => void;
}

export function StartupModeDialog(props: StartupModeDialogProps) {
  return (
    <Dialog open={props.open} modal={true} onOpenChange={() => {}}>
      <Dialog.Portal>
        <Dialog.Overlay class="kobalte-dialog-overlay" />
        <div class="kobalte-dialog-positioner">
          <Dialog.Content
            class="kobalte-dialog-content wb-startup-dialog"
            data-testid="startup-mode-dialog"
            onEscapeKeyDown={(e) => e.preventDefault()}
            onPointerDownOutside={(e) => e.preventDefault()}
            onInteractOutside={(e) => e.preventDefault()}
          >
            <Dialog.Title class="kobalte-dialog-title">
              选择 Auriga 工作台启动模式
            </Dialog.Title>
            <Dialog.Description class="kobalte-dialog-description">
              检测到当前工作目录尚未配置本机节点或运行偏好，请选择适合当前设备的工作方式（可随时切换）：
            </Dialog.Description>

            <div class="wb-mode-choice-grid">
              <div class="wb-mode-card">
                <div class="wb-mode-card-title">本机 + 远程宿主</div>
                <p class="wb-mode-card-desc">
                  在当前设备初始化并附着本机 Auriga 守护进程，管理本地工作区与远程接入，同时支持连接其他远程节点。
                </p>
                <button
                  type="button"
                  class="desktop-button desktop-button-primary"
                  data-testid="startup-choose-local-host-btn"
                  disabled={props.busy}
                  onClick={() => props.onSelectMode("local_host")}
                >
                  {props.busy ? "准备中…" : "启用本机 + 远程宿主"}
                </button>
              </div>

              <div class="wb-mode-card">
                <div class="wb-mode-card-title">纯远程客户端</div>
                <p class="wb-mode-card-desc">
                  零本机进程、零本地数据库与锁文件，仅作为跨平台轻量级多节点控制台直连远端无头宿主或工作站。
                </p>
                <button
                  type="button"
                  class="desktop-button"
                  data-testid="startup-choose-remote-only-btn"
                  disabled={props.busy}
                  onClick={() => props.onSelectMode("remote_only")}
                >
                  {props.busy ? "准备中…" : "仅以纯远程模式启动"}
                </button>
              </div>
            </div>

            <Show when={props.errorMessage}>
              {(err) => (
                <div class="tl-error-note" data-testid="startup-mode-error">
                  {err()}
                </div>
              )}
            </Show>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
