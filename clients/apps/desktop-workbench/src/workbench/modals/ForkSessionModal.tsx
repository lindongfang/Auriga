/**
 * Fork 会话受控弹窗（基于 `@kobalte/core/dialog` + `EscapeStack`）：
 * - 外部只读预览会话强锁定不可分叉；
 * - 同驱动且 `supportsFork == true` 走原生 `session_fork`；
 * - 异构驱动或不支持原生分叉时自动引导在新建独立 Worktree 启动全新空白会话（`session_create`）；
 * - 按规则生成 `fork/<slug>-<harness>-f<seq>` 分支建议，并拦截非法或同目录重名分支。
 */

import { Dialog } from "@kobalte/core/dialog";
import { For, Show, createEffect, createMemo, createSignal, on, untrack } from "solid-js";
import type { HarnessRuntimeConfigItem, SessionSummary } from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  formatCanonicalHarnessName,
  normalizeDirectoryPath,
} from "../sidebar/sidebar-model.js";
import type { WorkbenchNodeEntry } from "../workbench-store.js";
import {
  buildDefaultForkTitle,
  formatForkWorktreePreviewPath,
  resolveForkExecutionMode,
  resolveNodeHarnessOptions,
  suggestForkBranchName,
  validateForkBranchName,
} from "./session-modals-model.js";

export type ForkSessionSubmitPayload =
  | {
      readonly kind: "native_fork";
      readonly nodeId: string;
      readonly sourceSessionId: string;
      readonly baseBranch: string | null;
      readonly newBranch: string;
    }
  | {
      readonly kind: "fresh_worktree_fallback";
      readonly nodeId: string;
      readonly workspacePath: string;
      readonly harnessId: string;
      readonly title: string | null;
      readonly baseBranch: string | null;
      readonly newBranch: string;
    };

export interface ForkSessionModalProps {
  readonly open: boolean;
  readonly nodeId: string | null;
  readonly sourceSession: SessionSummary | null;
  readonly initialHarnessId?: string | null | undefined;
  readonly nodesById: Readonly<Record<string, WorkbenchNodeEntry>>;
  readonly harnessConfigsByNode?:
    | Readonly<Record<string, readonly HarnessRuntimeConfigItem[]>>
    | undefined;
  readonly isExternalPreviewLocked: boolean;
  readonly busy?: boolean | undefined;
  readonly onClose: () => void;
  readonly onProbeNode?: ((nodeId: string) => void | Promise<void>) | undefined;
  readonly onOpenHarnessSettings?: (() => void) | undefined;
  readonly onSubmit: (payload: ForkSessionSubmitPayload) => void | Promise<void>;
}

export function ForkSessionModal(props: ForkSessionModalProps) {
  const [targetHarnessId, setTargetHarnessId] = createSignal("");
  const [branchName, setBranchName] = createSignal("");
  const [branchCustomized, setBranchCustomized] = createSignal(false);
  const [title, setTitle] = createSignal("");

  const sourceNode = createMemo<WorkbenchNodeEntry | null>(() =>
    props.nodeId ? (props.nodesById[props.nodeId] ?? null) : null,
  );

  const isNodeOnline = createMemo(() => sourceNode()?.connected === true);

  const nodeHarnessResolution = createMemo(() =>
    resolveNodeHarnessOptions(
      props.nodeId ?? "",
      sourceNode(),
      props.harnessConfigsByNode,
      targetHarnessId(),
    ),
  );
  const enabledHarnessOptions = createMemo(() => nodeHarnessResolution().options);
  const harnessLabelFor = (hid: string): string => {
    const matched = enabledHarnessOptions().find((opt) => opt.harnessId === hid);
    return matched?.displayName?.trim() || formatCanonicalHarnessName(hid);
  };

  const existingBranchesInSameDir = createMemo<string[]>(() => {
    const node = sourceNode();
    const src = props.sourceSession;
    if (!node || !src) {
      return [];
    }
    const targetDirKey = normalizeDirectoryPath(src.workspacePath);
    const out: string[] = [];
    for (const s of node.sessions) {
      if (normalizeDirectoryPath(s.workspacePath) === targetDirKey && s.gitBranch) {
        out.push(s.gitBranch);
      }
    }
    return out;
  });

  const suggestedBranch = createMemo(() => {
    const src = props.sourceSession;
    if (!src) {
      return "fork/work-codex-f1";
    }
    return suggestForkBranchName(
      src.gitBranch?.trim() || src.workspacePath,
      targetHarnessId(),
      existingBranchesInSameDir(),
    );
  });

  createEffect(
    on(
      () =>
        [
          props.open,
          props.nodeId,
          props.sourceSession?.sessionId,
          props.initialHarnessId ?? null,
        ] as const,
      ([open, , sessionId, preferredHarness]) => {
        if (!open || !sessionId) {
          return;
        }
        untrack(() => {
          const src = props.sourceSession;
          if (!src) {
            return;
          }
          const optionsResolution = resolveNodeHarnessOptions(
            props.nodeId ?? "",
            sourceNode(),
            props.harnessConfigsByNode,
            preferredHarness?.trim() || src.harnessId,
          );
          const initialHarness = optionsResolution.defaultHarnessId ?? "";
          setTargetHarnessId(initialHarness);
          setBranchCustomized(false);
          const suggestion = suggestForkBranchName(
            src.gitBranch?.trim() || src.workspacePath,
            initialHarness || src.harnessId,
            existingBranchesInSameDir(),
          );
          setBranchName(suggestion);
          setTitle(
            initialHarness
              ? buildDefaultForkTitle(
                  src.title,
                  src.harnessId,
                  initialHarness,
                  harnessLabelFor(initialHarness),
                )
              : "",
          );
        });
      },
    ),
  );

  useEscapeHandler(() =>
    props.open && !props.busy
      ? {
          id: "modal-fork-session",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  const resolution = createMemo(() =>
    resolveForkExecutionMode(props.sourceSession, targetHarnessId(), {
      isExternalPreview: props.isExternalPreviewLocked,
    }),
  );

  const branchValidation = createMemo(() =>
    validateForkBranchName(branchName(), existingBranchesInSameDir()),
  );

  const worktreePreviewPath = createMemo(() =>
    formatForkWorktreePreviewPath(
      props.sourceSession?.workspacePath ?? "~/projects/Auriga",
      branchName() || suggestedBranch(),
    ),
  );

  const hasSelectedHarness = createMemo(() =>
    enabledHarnessOptions().some((opt) => opt.harnessId === targetHarnessId()),
  );

  const canSubmit = createMemo(
    () =>
      !props.busy &&
      isNodeOnline() &&
      hasSelectedHarness() &&
      resolution().mode !== "locked_external_preview" &&
      branchValidation().valid,
  );

  const handleHarnessSwitch = (nextHarness: string) => {
    setTargetHarnessId(nextHarness);
    const src = props.sourceSession;
    if (!src) {
      return;
    }
    if (!branchCustomized()) {
      setBranchName(
        suggestForkBranchName(
          src.gitBranch?.trim() || src.workspacePath,
          nextHarness,
          existingBranchesInSameDir(),
        ),
      );
    }
    setTitle(
      buildDefaultForkTitle(
        src.title,
        src.harnessId,
        nextHarness,
        harnessLabelFor(nextHarness),
      ),
    );
  };

  const handleSubmit = (e: SubmitEvent) => {
    e.preventDefault();
    const src = props.sourceSession;
    const nid = props.nodeId;
    if (!src || !nid || !canSubmit()) {
      return;
    }
    const mode = resolution().mode;
    const cleanBranch = branchName().trim();
    const baseBranch = src.gitBranch?.trim() || "main";
    if (mode === "native_fork") {
      void props.onSubmit({
        kind: "native_fork",
        nodeId: nid,
        sourceSessionId: src.sessionId,
        baseBranch,
        newBranch: cleanBranch,
      });
      return;
    }
    if (mode === "fresh_worktree_fallback") {
      const cleanTitle = title().trim();
      void props.onSubmit({
        kind: "fresh_worktree_fallback",
        nodeId: nid,
        workspacePath: src.workspacePath,
        harnessId: targetHarnessId(),
        title: cleanTitle.length > 0 ? cleanTitle : null,
        baseBranch,
        newBranch: cleanBranch,
      });
    }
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
            data-testid="modal-fork-session"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="git-fork" size={16} />
                <Dialog.Title class="aw-modal-title">Fork 会话</Dialog.Title>
                <span class="aw-modal-badge" data-testid="fork-mode-badge">
                  {resolution().mode === "locked_external_preview"
                    ? "外部预览已锁定"
                    : resolution().mode === "native_fork"
                      ? "原生分叉（继承上下文）"
                      : "独立 Worktree 全新会话"}
                </span>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="modal-fork-close"
                aria-label="关闭 Fork 弹窗"
                disabled={props.busy}
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <form onSubmit={handleSubmit}>
              <div class="aw-modal-body scroll-region">
                <Show when={props.sourceSession}>
                  {(src) => (
                    <div class="aw-modal-summary-card">
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">环境节点</span>
                        <span class="aw-modal-summary-val">
                          {sourceNode()?.label ?? props.nodeId}
                        </span>
                      </div>
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">项目目录</span>
                        <span class="aw-modal-summary-val is-mono">
                          {src().workspacePath}
                        </span>
                      </div>
                      <div class="aw-modal-summary-row">
                        <span class="aw-modal-summary-key">基线分支</span>
                        <span class="aw-modal-summary-val is-mono">
                          {src().gitBranch ?? "main"}
                        </span>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={resolution().mode === "locked_external_preview"}>
                  <div
                    class="aw-modal-alert is-warn"
                    data-testid="fork-external-locked-alert"
                  >
                    <div class="aw-modal-alert-main">
                      <Icon name="lock" size={14} />
                      <span>{resolution().reason}</span>
                    </div>
                  </div>
                </Show>

                <Show when={!isNodeOnline() && sourceNode()}>
                  {(node) => (
                    <div
                      class="aw-modal-alert is-danger"
                      data-testid="fork-offline-alert"
                    >
                      <div class="aw-modal-alert-main">
                        <Icon name="wifi-off" size={14} />
                        <span>节点离线，请先重连后再执行 git worktree 分叉。</span>
                      </div>
                      <Show when={props.onProbeNode}>
                        {(probe) => (
                          <button
                            type="button"
                            class="aw-modal-inline-action"
                            onClick={() => {
                              void probe()(node().nodeId);
                            }}
                          >
                            立即重连
                          </button>
                        )}
                      </Show>
                    </div>
                  )}
                </Show>

                <div class="aw-modal-field">
                  <span class="aw-modal-label">目标 Harness</span>
                  <Show
                    when={enabledHarnessOptions().length > 0}
                    fallback={
                      <div class="aw-modal-alert is-warn" data-testid="fork-no-harness-alert">
                        <div class="aw-modal-alert-main">
                          <Icon name="info" size={14} />
                          <span>当前环境节点尚未启用可用 Harness 驱动，请先在设置中集成并启用至少一个驱动。</span>
                        </div>
                        <Show when={props.onOpenHarnessSettings}>
                          {(openSettings) => (
                            <button
                              type="button"
                              class="aw-modal-inline-action"
                              data-testid="fork-open-harness-settings-btn"
                              onClick={() => openSettings()()}
                            >
                              前往设置
                            </button>
                          )}
                        </Show>
                      </div>
                    }
                  >
                    <div class="aw-modal-chips">
                      <For each={enabledHarnessOptions()}>
                        {(opt) => {
                          const active = () => targetHarnessId() === opt.harnessId;
                          const label = () => opt.displayName?.trim() || formatCanonicalHarnessName(opt.harnessId);
                          return (
                            <button
                              type="button"
                              class={active() ? "aw-modal-chip is-active" : "aw-modal-chip"}
                              data-testid={`fork-harness-${opt.harnessId}`}
                              onClick={() => handleHarnessSwitch(opt.harnessId)}
                            >
                              <DriverIcon providerId={opt.harnessId} size={13} />
                              <span>{label()}</span>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </Show>
                  <span class="aw-modal-hint" data-testid="fork-mode-description">
                    {resolution().reason}
                  </span>
                </div>

                <div class="aw-modal-field">
                  <div class="aw-modal-label-row">
                    <label class="aw-modal-label" for="fork-branch-input">
                      Worktree 隔离分支名
                    </label>
                    <Show when={branchCustomized()}>
                      <button
                        type="button"
                        class="aw-link-btn"
                        data-testid="fork-reset-branch-btn"
                        onClick={() => {
                          setBranchCustomized(false);
                          setBranchName(suggestedBranch());
                        }}
                      >
                        <Icon name="sparkles" size={12} />
                        <span>恢复规则建议</span>
                      </button>
                    </Show>
                  </div>
                  <input
                    id="fork-branch-input"
                    type="text"
                    class={
                      branchValidation().valid
                        ? "aw-modal-input is-mono"
                        : "aw-modal-input is-mono is-invalid"
                    }
                    data-testid="fork-branch-input"
                    value={branchName()}
                    placeholder={suggestedBranch()}
                    disabled={props.busy}
                    onInput={(e) => {
                      setBranchCustomized(true);
                      setBranchName(e.currentTarget.value);
                    }}
                  />
                  <span class="aw-modal-hint" data-testid="fork-worktree-path-preview">
                    隔离目录预览：{worktreePreviewPath()}
                  </span>
                  <Show when={branchValidation().error}>
                    {(errMsg) => (
                      <div
                        class="aw-modal-alert is-danger"
                        data-testid="fork-branch-error"
                      >
                        <div class="aw-modal-alert-main">
                          <Icon name="alert-triangle" size={14} />
                          <span>{errMsg()}</span>
                        </div>
                      </div>
                    )}
                  </Show>
                </div>

                <Show when={resolution().mode === "fresh_worktree_fallback"}>
                  <div class="aw-modal-field">
                    <label class="aw-modal-label" for="fork-title-input">
                      新空白会话标题（可选）
                    </label>
                    <input
                      id="fork-title-input"
                      type="text"
                      class="aw-modal-input"
                      data-testid="fork-title-input"
                      value={title()}
                      placeholder="输入新会话标题…"
                      disabled={props.busy}
                      onInput={(e) => setTitle(e.currentTarget.value)}
                    />
                  </div>
                </Show>
              </div>

              <div class="aw-modal-footer">
                <button
                  type="button"
                  class="aw-modal-btn"
                  data-testid="fork-cancel-btn"
                  disabled={props.busy}
                  onClick={() => props.onClose()}
                >
                  取消
                </button>
                <button
                  type="submit"
                  class="aw-modal-btn is-primary"
                  data-testid="fork-submit-btn"
                  disabled={!canSubmit()}
                >
                  <Icon name="git-fork" size={13} />
                  <span>
                    {resolution().mode === "native_fork"
                      ? "确认原生 Fork"
                      : "在独立 Worktree 新建会话"}
                  </span>
                </button>
              </div>
            </form>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
