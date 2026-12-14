/**
 * 右下角状态自适应动作按钮组：
 * - 归档态：「取消归档后继续」
 * - 离线/无写权限：「节点离线 / 只读锁定」
 * - 活跃回合无草稿：「停止 / 取消本轮」（提示 Ctrl+C）
 * - 活跃回合有草稿：「取消本轮」 + 「加入排队 (Enter)」 + 仅 `supportsSteer` 时显示「转向纠偏」
 * - 外部只读预览：「登记并接管」或「发送并接管」
 * - 空闲常规态：「发送」
 */

import { Match, Show, Switch, createMemo } from "solid-js";
import { Icon } from "../../components/ui/index.js";
import { formatShortcutHint, type DesktopPlatformTag } from "../../styles/theme.js";
import { resolveComposerActionState } from "./composer-model.js";

export interface ComposerActionGroupProps {
  readonly platform: DesktopPlatformTag;
  readonly archived: boolean;
  readonly nodeConnected: boolean;
  readonly canWrite: boolean;
  readonly activeTurn: boolean;
  readonly blockedOnUser: boolean;
  readonly isRunning?: boolean | undefined;
  readonly isExternalPreview: boolean;
  readonly hasDraft: boolean;
  readonly supportsSteer: boolean;
  readonly busy?: boolean | undefined;
  readonly onUnarchive: () => void;
  readonly onCancelRun: () => void;
  readonly onSubmitPrimary: () => void;
  readonly onSubmitSteer: () => void;
  readonly onRegisterExternal: () => void;
}

export function ComposerActionGroup(props: ComposerActionGroupProps) {
  const actionState = createMemo(() =>
    resolveComposerActionState({
      archived: props.archived,
      nodeConnected: props.nodeConnected,
      canWrite: props.canWrite,
      activeTurn: props.activeTurn,
      blockedOnUser: props.blockedOnUser,
      isRunning: props.isRunning,
      isExternalPreview: props.isExternalPreview,
      hasDraft: props.hasDraft,
      supportsSteer: props.supportsSteer,
    }),
  );

  const steerShortcutLabel = createMemo(() => formatShortcutHint(props.platform, "Enter"));

  return (
    <div class="awc-action-group" data-testid="composer-action-group">
      <Switch>
        <Match when={actionState().mode === "archived"}>
          <button
            type="button"
            class="awc-btn awc-btn-surface"
            data-testid="composer-unarchive-btn"
            disabled={!actionState().canSubmit || (props.busy ?? false)}
            onClick={() => props.onUnarchive()}
          >
            <Icon name="archive-restore" size={14} />
            <span>取消归档后继续</span>
          </button>
        </Match>

        <Match when={actionState().mode === "offline"}>
          <button
            type="button"
            class="awc-btn awc-btn-muted"
            data-testid="composer-offline-lock-btn"
            disabled={true}
          >
            <Icon name="lock" size={13} />
            <span>{props.nodeConnected ? "只读权限" : "节点离线"}</span>
          </button>
        </Match>

        <Match when={actionState().mode === "active_stop_only"}>
          <button
            type="button"
            class="awc-btn awc-btn-danger-solid"
            data-testid="composer-stop-btn"
            title="中断当前运行回合 (Ctrl+C)"
            disabled={props.busy ?? false}
            onClick={() => props.onCancelRun()}
          >
            <Icon name="square" size={12} />
            <span>{actionState().stopLabel}</span>
          </button>
        </Match>

        <Match when={actionState().mode === "active_with_draft"}>
          <>
            <button
              type="button"
              class="awc-btn awc-btn-danger-soft"
              data-testid="composer-stop-btn"
              title="取消当前运行回合"
              disabled={props.busy ?? false}
              onClick={() => props.onCancelRun()}
            >
              <Icon name="square" size={11} />
              <span>{actionState().stopLabel}</span>
            </button>
            <button
              type="button"
              class="awc-btn awc-btn-surface"
              data-testid="composer-queue-btn"
              title="加入当前会话待执行队列 (Enter)"
              disabled={props.busy ?? false}
              onClick={() => props.onSubmitPrimary()}
            >
              <Icon name="layers" size={13} />
              <span>加入排队</span>
            </button>
            <Show when={actionState().canSteer}>
              <button
                type="button"
                class="awc-btn awc-btn-primary"
                data-testid="composer-steer-btn"
                title={`向运行中的任务实时补充纠偏指令 (${steerShortcutLabel()})`}
                disabled={props.busy ?? false}
                onClick={() => props.onSubmitSteer()}
              >
                <Icon name="corner-down-right" size={13} />
                <span>转向纠偏</span>
              </button>
            </Show>
          </>
        </Match>

        <Match when={actionState().mode === "external_register"}>
          <button
            type="button"
            class="awc-btn awc-btn-cyan"
            data-testid="composer-register-external-btn"
            title="登记并接管为工作台正式会话"
            disabled={props.busy ?? false}
            onClick={() => props.onRegisterExternal()}
          >
            <Icon name="check-circle-2" size={14} />
            <span>登记并接管</span>
          </button>
        </Match>

        <Match when={actionState().mode === "external_send"}>
          <button
            type="button"
            class="awc-btn awc-btn-primary"
            data-testid="composer-send-btn"
            title="发送首条消息并接管为正式会话"
            disabled={props.busy ?? false}
            onClick={() => props.onSubmitPrimary()}
          >
            <span>发送并接管</span>
            <Icon name="arrow-up" size={14} />
          </button>
        </Match>

        <Match when={actionState().mode === "idle_send"}>
          <button
            type="button"
            class="awc-btn awc-btn-primary"
            data-testid="composer-send-btn"
            disabled={!actionState().canSubmit || (props.busy ?? false)}
            onClick={() => props.onSubmitPrimary()}
          >
            <span>发送</span>
            <Icon name="arrow-up" size={14} />
          </button>
        </Match>
      </Switch>
    </div>
  );
}
