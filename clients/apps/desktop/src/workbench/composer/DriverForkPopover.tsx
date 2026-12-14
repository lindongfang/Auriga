/**
 * 会话锁定驱动徽章与同驱动上下文分叉 / 跨驱动新 Worktree 引导二级菜单。
 *
 * 接入全局 LIFO `EscapeStack`（`tier: "floating_menu"`）。
 */

import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { DriverIcon, Icon } from "../../components/ui/index.js";
import { useEscapeHandler } from "../layout/index.js";
import {
  canonicalHarnessLabel,
  type EnabledHarnessOption,
} from "./composer-model.js";

export interface DriverForkPopoverProps {
  readonly harnessId: string;
  readonly supportsFork: boolean;
  readonly isExternalPreview: boolean;
  readonly archived: boolean;
  readonly disabled?: boolean | undefined;
  readonly disabledTitle?: string | undefined;
  readonly isRemoteNode: boolean;
  readonly enabledHarnesses: readonly EnabledHarnessOption[];
  readonly open: boolean;
  readonly onToggleOpen: () => void;
  readonly onClose: () => void;
  readonly onForkSameDriver?: (() => void) | undefined;
  readonly onLaunchCrossDriverWorktree?: ((targetHarnessId: string) => void) | undefined;
  readonly onOpenHarnessSettings?: (() => void) | undefined;
}

export function DriverForkPopover(props: DriverForkPopoverProps) {
  let rootRef: HTMLDivElement | undefined;

  const isForkButtonDisabled = createMemo(
    () => Boolean(props.disabled) || props.archived || props.isExternalPreview,
  );
  const otherHarnesses = createMemo(() =>
    props.enabledHarnesses.filter((h) => h.harnessId !== props.harnessId),
  );

  useEscapeHandler(() =>
    props.open
      ? {
          id: "composer-driver-fork-popover",
          tier: "floating_menu",
          onEscape: () => {
            props.onClose();
          },
        }
      : null,
  );

  createEffect(() => {
    if (!props.open || typeof document === "undefined") {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (rootRef && target instanceof Node && !rootRef.contains(target)) {
        props.onClose();
      }
    };
    document.addEventListener("pointerdown", handlePointerDown);
    onCleanup(() => {
      document.removeEventListener("pointerdown", handlePointerDown);
    });
  });

  return (
    <div ref={rootRef} class="awc-driver-group" data-testid="composer-driver-group">
      <div
        class="awc-driver-badge"
        title="当前会话已锁定驱动（共享会话上下文与 Prompt Cache）"
        data-testid="composer-locked-driver-badge"
      >
        <DriverIcon providerId={props.harnessId} size={13} />
        <span>{canonicalHarnessLabel(props.harnessId)}</span>
        <Icon name="lock" size={11} class="awc-driver-lock-icon" />
      </div>

      <button
        type="button"
        class="awc-driver-fork-btn"
        data-testid="composer-driver-fork-btn"
        aria-label="跨 Harness 分叉或新建 Worktree 会话"
        aria-expanded={props.open}
        disabled={isForkButtonDisabled()}
        title={
          props.disabled && props.disabledTitle
            ? props.disabledTitle
            : props.isExternalPreview
              ? "外部历史会话只读预览中，请先点击「登记并接管」后再分叉"
              : props.archived
                ? "已归档会话锁定中"
                : "同驱动分叉或跨驱动新建独立 Worktree 会话"
        }
        onClick={(e) => {
          e.stopPropagation();
          props.onToggleOpen();
        }}
      >
        <Icon name="git-fork" size={12} />
      </button>

      <Show when={props.open && !isForkButtonDisabled()}>
        <div class="awc-popover" data-testid="composer-driver-popover">
          <div class="awc-popover-head">
            <div class="awc-popover-title-row">
              <span>当前绑定：{canonicalHarnessLabel(props.harnessId)}</span>
              <Show when={!props.isRemoteNode && props.onOpenHarnessSettings}>
                <button
                  type="button"
                  class="awc-popover-link"
                  data-testid="composer-open-harness-settings-btn"
                  onClick={() => {
                    props.onClose();
                    props.onOpenHarnessSettings?.();
                  }}
                >
                  本机驱动设置
                </button>
              </Show>
            </div>
            <div class="awc-popover-desc">
              异构 Harness 不共享底层原生会话与缓存；切换驱动将在新建独立 Worktree 中启动全新空白会话：
            </div>
          </div>

          <div class="awc-popover-list">
            <Show when={props.supportsFork && !props.isExternalPreview}>
              <button
                type="button"
                class="awc-popover-item"
                data-testid="composer-fork-same-driver-btn"
                onClick={() => {
                  props.onClose();
                  props.onForkSameDriver?.();
                }}
              >
                <span class="awc-popover-item-main">
                  <DriverIcon providerId={props.harnessId} size={15} />
                  <span class="awc-popover-item-text">
                    <span class="awc-popover-item-title">
                      同驱动上下文分叉 ({canonicalHarnessLabel(props.harnessId)})
                    </span>
                    <span class="awc-popover-item-sub">
                      继承当前原生上下文并隔离至新 Worktree
                    </span>
                  </span>
                </span>
                <Icon name="git-fork" size={14} />
              </button>
            </Show>

            <Show
              when={otherHarnesses().length > 0}
              fallback={
                <div class="awc-popover-empty" data-testid="composer-no-other-harnesses">
                  当前节点暂无其他已启用驱动
                </div>
              }
            >
              <For each={otherHarnesses()}>
                {(h) => (
                  <button
                    type="button"
                    class="awc-popover-item"
                    data-testid={`composer-launch-worktree-${h.harnessId}`}
                    onClick={() => {
                      props.onClose();
                      props.onLaunchCrossDriverWorktree?.(h.harnessId);
                    }}
                  >
                    <span class="awc-popover-item-main">
                      <DriverIcon providerId={h.harnessId} size={15} />
                      <span class="awc-popover-item-text">
                        <span class="awc-popover-item-title">
                          在独立 Worktree 启动全新{" "}
                          {canonicalHarnessLabel(h.label ?? h.harnessId)} 会话
                        </span>
                        <span class="awc-popover-item-sub">
                          全新空白上下文
                          {h.defaultModel ? ` · 默认模型 ${h.defaultModel}` : ""}
                        </span>
                      </span>
                    </span>
                    <Icon name="plus" size={14} />
                  </button>
                )}
              </For>
            </Show>
          </div>
        </div>
      </Show>
    </div>
  );
}
