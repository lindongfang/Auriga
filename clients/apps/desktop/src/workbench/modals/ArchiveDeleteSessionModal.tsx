/**
 * 归档 / 彻底删除受控确认弹窗（基于 `@kobalte/core/dialog` + `checkbox`）：
 * - 严格区分可逆 `session_archive` 与不可逆 `session_delete_hard`；
 * - 防误删保护：每次打开或切换目标会话/模式时，强制将 `cleanupWorktree` 重置为 `false`（默认不勾选）。
 */

import { Checkbox } from "@kobalte/core/checkbox";
import { Dialog } from "@kobalte/core/dialog";
import { Show, createEffect, createMemo, createSignal, on } from "solid-js";
import type { SessionSummary } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import type { WorkbenchNodeEntry } from "../workbench-store.js";

export type ArchiveDeleteModalMode = "archive" | "delete_hard";

export interface ArchiveDeleteSessionModalProps {
  readonly open: boolean;
  readonly mode: ArchiveDeleteModalMode;
  readonly nodeId: string | null;
  readonly session: SessionSummary | null;
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly busy?: boolean | undefined;
  readonly onClose: () => void;
  readonly onConfirm: (params: {
    readonly mode: ArchiveDeleteModalMode;
    readonly nodeId: string;
    readonly sessionId: string;
    readonly cleanupWorktree: boolean;
  }) => void | Promise<void>;
}

export function ArchiveDeleteSessionModal(props: ArchiveDeleteSessionModalProps) {
  const [cleanupWorktree, setCleanupWorktree] = createSignal(false);

  // 每次打开或切换目标会话/模式时强制恢复为默认不勾选（false），不追踪会话对象内部刷新
  createEffect(
    on(
      () => [props.open, props.session?.sessionId, props.mode] as const,
      ([open, sessionId]) => {
        if (open && sessionId) {
          setCleanupWorktree(false);
        }
      },
    ),
  );

  useEscapeHandler(() =>
    props.open && !props.busy
      ? {
          id: "modal-archive-delete-session",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const isHardDelete = createMemo(() => props.mode === "delete_hard");
  const hasUncleanedWorktree = createMemo(
    () => Boolean(props.session?.isWorktree && !props.session?.worktreeCleaned),
  );
  const nodeLabel = createMemo(() =>
    props.nodeId ? (props.nodesById[props.nodeId]?.label ?? props.nodeId) : "",
  );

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
            data-testid="modal-archive-delete-session"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name={isHardDelete() ? "trash-2" : "archive"} size={16} />
                <Dialog.Title class="aw-modal-title">
                  {isHardDelete() ? "彻底删除会话" : "归档会话"}
                </Dialog.Title>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="archive-delete-close-btn"
                aria-label="关闭确认弹窗"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <div class="aw-modal-body scroll-region">
              <p class="aw-modal-label" style={{ margin: 0 }}>
                {isHardDelete()
                  ? "此操作不可逆，将从控制面永久擦除该会话元数据与时间线事件记录。"
                  : "归档操作可逆：会话将移入左侧「已归档」筛选视图，随时可取消归档恢复。"}
              </p>

              <Show when={props.session}>
                {(sess) => (
                  <div class="aw-modal-summary-card">
                    <div class="aw-modal-summary-row">
                      <span class="aw-modal-summary-key">会话标题</span>
                      <span class="aw-modal-summary-val">
                        {sess().title?.trim() || "未命名会话"}
                      </span>
                    </div>
                    <div class="aw-modal-summary-row">
                      <span class="aw-modal-summary-key">所属节点</span>
                      <span class="aw-modal-summary-val">{nodeLabel()}</span>
                    </div>
                    <div class="aw-modal-summary-row">
                      <span class="aw-modal-summary-key">项目目录</span>
                      <span class="aw-modal-summary-val is-mono">
                        {sess().workspacePath}
                      </span>
                    </div>
                  </div>
                )}
              </Show>

              <Show when={hasUncleanedWorktree()}>
                <Checkbox
                  class="aw-kobalte-checkbox"
                  checked={cleanupWorktree()}
                  onChange={(checked) => setCleanupWorktree(checked)}
                >
                  <Checkbox.Input data-testid="archive-cleanup-worktree-input" />
                  <Checkbox.Control
                    class="aw-kobalte-checkbox-control"
                    data-testid="archive-cleanup-worktree-checkbox"
                  >
                    <Checkbox.Indicator>
                      <Icon name="check" size={12} />
                    </Checkbox.Indicator>
                  </Checkbox.Control>
                  <div class="aw-kobalte-checkbox-copy">
                    <Checkbox.Label class="aw-kobalte-checkbox-title">
                      同时清理关联的独立 Git Worktree 目录（
                      {props.session?.worktreePath ?? props.session?.gitBranch ?? "worktree"}）
                    </Checkbox.Label>
                    <span class="aw-modal-hint">
                      防误删保护：默认强制不勾选，保留磁盘 Worktree 与未提交改动。
                    </span>
                  </div>
                </Checkbox>
              </Show>

              <Show when={props.session?.isRunning}>
                <div class="aw-modal-alert is-warn" data-testid="archive-running-warning">
                  <div class="aw-modal-alert-main">
                    <Icon name="alert-triangle" size={14} />
                    <span>该会话当前正在运行中，继续操作将先安全终止当前活跃回合。</span>
                  </div>
                </div>
              </Show>
            </div>

            <div class="aw-modal-footer">
              <button
                type="button"
                class="aw-modal-btn"
                data-testid="archive-delete-cancel-btn"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                取消
              </button>
              <button
                type="button"
                class={isHardDelete() ? "aw-modal-btn is-danger" : "aw-modal-btn is-primary"}
                data-testid="archive-delete-confirm-btn"
                disabled={props.busy || !props.session || !props.nodeId}
                onClick={() => {
                  if (!props.session || !props.nodeId || props.busy) {
                    return;
                  }
                  void props.onConfirm({
                    mode: props.mode,
                    nodeId: props.nodeId,
                    sessionId: props.session.sessionId,
                    cleanupWorktree: hasUncleanedWorktree() ? cleanupWorktree() : false,
                  });
                }}
              >
                <Icon name={isHardDelete() ? "trash-2" : "archive"} size={13} />
                <span>
                  {isHardDelete() ? "确认彻底删除" : "确认归档"}
                </span>
              </button>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
