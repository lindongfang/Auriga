/**
 * 外部原生会话只读预览组件（纯受控 SolidJS 节点渲染，零 `innerHTML` 与危险链接注入）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层：
 * - 消息与思考类条目复用 `<MarkdownContent>` 进行受控块级 Markdown 与代码语法高亮渲染；
 * - 工具调用与协议/变更类条目使用高度封顶的等宽代码块滚动展示；
 * - 顶部提供节点徽标、驱动图标、会话标题与工作区路径上下文，以及青色只读预览横幅与「登记并接管」主操作。
 */

import { For, Show, createMemo } from "solid-js";
import type { ExternalPreviewItem } from "@auriga/contract-client";
import {
  formatExternalPreviewDriverLabel,
  resolveExternalPreviewActionState,
  resolveExternalPreviewItemMeta,
} from "./external-preview-model.js";
import { MarkdownContent } from "./markdown/MarkdownContent.js";
import { DriverIcon, Icon } from "./ui/Icon.js";

export interface ExternalPreviewListProps {
  readonly nativeSessionId: string;
  readonly items: readonly ExternalPreviewItem[];
  readonly loading?: boolean | undefined;
  readonly title?: string | null | undefined;
  readonly harnessId?: string | undefined;
  readonly workspacePath?: string | undefined;
  readonly nodeLabel?: string | undefined;
  readonly nodeKind?: "local" | "remote" | undefined;
  readonly nodeConnected?: boolean | undefined;
  readonly truncated?: boolean | undefined;
  readonly canWrite?: boolean | undefined;
  readonly registerBusy?: boolean | undefined;
  readonly onRegisterExternal?: (() => void) | undefined;
  readonly onLeavePreview?: (() => void) | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
}

export function ExternalPreviewList(props: ExternalPreviewListProps) {
  const resolvedTitle = createMemo(() => {
    const trimmed = props.title?.trim();
    return trimmed && trimmed.length > 0 ? trimmed : props.nativeSessionId;
  });

  const resolvedNodeLabel = createMemo(() => {
    const trimmed = props.nodeLabel?.trim();
    return trimmed && trimmed.length > 0 ? trimmed : "本机节点";
  });

  const isNodeConnected = () => props.nodeConnected ?? true;
  const driverLabel = createMemo(() =>
    formatExternalPreviewDriverLabel(props.harnessId ?? ""),
  );

  const actionState = createMemo(() =>
    resolveExternalPreviewActionState({
      canWrite: props.canWrite ?? false,
      nodeConnected: isNodeConnected(),
      registerBusy: props.registerBusy ?? false,
      hasRegisterHandler: Boolean(props.onRegisterExternal),
    }),
  );

  return (
    <div class="ext-preview-container">
      <header
        class="conv-header ext-preview-topbar"
        data-testid="external-preview-header"
      >
        <div class="conv-header-left">
          <span
            class={
              isNodeConnected()
                ? "conv-node-pill conv-node-connected"
                : "conv-node-pill conv-node-disconnected"
            }
            data-testid="external-preview-node-pill"
          >
            <span class="conv-node-dot" aria-hidden="true" />
            <Icon
              name={props.nodeKind === "remote" ? "server" : "laptop"}
              size={13}
            />
            <span>{resolvedNodeLabel()}</span>
          </span>

          <span class="conv-title-group">
            <Show
              when={props.harnessId}
              fallback={<Icon name="history" size={14} />}
            >
              {(hid) => <DriverIcon providerId={hid()} size={14} />}
            </Show>
            <h2
              class="conv-title"
              data-testid="external-preview-title"
              title={resolvedTitle()}
            >
              {resolvedTitle()}
            </h2>
          </span>

          <Show when={props.workspacePath}>
            {(wsPath) => (
              <span
                class="ext-preview-workspace-pill"
                data-testid="external-preview-workspace"
                title={wsPath()}
              >
                <Icon name="folder" size={12} />
                <span class="ext-preview-workspace-path">{wsPath()}</span>
              </span>
            )}
          </Show>
        </div>

        <div class="conv-header-right">
          <span class="ext-preview-mode-chip">
            <Icon name="eye" size={12} />
            <span>只读预览</span>
          </span>
        </div>
      </header>

      <div
        class="ext-preview-viewport scroll-region"
        data-testid="external-preview-list"
      >
        <section
          class="ext-preview-banner"
          data-testid="external-preview-banner"
        >
          <div class="ext-preview-banner-top">
            <span class="ext-preview-banner-title">
              <Icon name="eye" size={15} class="ext-preview-banner-eye" />
              <span>
                外部历史会话 · 只读预览（{driverLabel()} ·{" "}
                {props.nativeSessionId}）
              </span>
            </span>

            <div class="ext-preview-banner-actions">
              <span class="ext-preview-stat-chip">
                共 {props.items.length} 条 · 未写入本地会话树
              </span>

              <Show when={actionState().readOnlyBadgeLabel}>
                {(badge) => (
                  <span
                    class="ext-preview-readonly-chip"
                    data-testid="external-preview-readonly-badge"
                  >
                    <Icon name="lock" size={12} />
                    <span>{badge()}</span>
                  </span>
                )}
              </Show>

              <Show when={props.onLeavePreview}>
                {(leave) => (
                  <button
                    type="button"
                    class="ext-preview-btn ext-preview-btn-surface"
                    data-testid="leave-external-preview-btn"
                    onClick={() => leave()()}
                  >
                    <span>返回常规会话</span>
                  </button>
                )}
              </Show>

              <Show when={actionState().showRegisterButton}>
                <button
                  type="button"
                  class="ext-preview-btn ext-preview-btn-cyan"
                  data-testid="external-preview-register-btn"
                  title="登记并接管为工作台正式会话"
                  disabled={actionState().registerDisabled}
                  onClick={() => props.onRegisterExternal?.()}
                >
                  <Icon name="check-circle-2" size={13} />
                  <span>{actionState().registerLabel}</span>
                </button>
              </Show>
            </div>
          </div>

          <div class="ext-preview-banner-desc">
            {props.canWrite
              ? "切走后预览态立即释放，零写入 control.db / transcript.db；可点击上方「登记并接管」，或在下方输入首条消息发送并完成接管。"
              : "切走后预览态立即释放，零写入 control.db / transcript.db；当前连接为只读权限，仅支持浏览外部历史记录。"}
          </div>

          <Show when={props.truncated}>
            <div
              class="ext-preview-truncated-row"
              data-testid="external-preview-truncated-notice"
            >
              <Icon name="alert-triangle" size={13} />
              <span>
                部分超长历史或正文已按体积预算截断；登记或接管后可继续完整会话。
              </span>
            </div>
          </Show>
        </section>

        <Show when={props.loading}>
          <div class="tl-meta-muted" data-testid="external-preview-loading">
            正在只读加载外部原生会话重放…
          </div>
        </Show>

        <Show when={!props.loading && props.items.length === 0}>
          <div class="tl-meta-muted" data-testid="external-preview-empty">
            该外部原生会话暂无可预览条目。
          </div>
        </Show>

        <div class="ext-preview-items">
          <For each={props.items}>
            {(item, index) => {
              const meta = resolveExternalPreviewItemMeta(item.kind);
              return (
                <article
                  class={meta.cardClass}
                  data-testid={`external-preview-item-${index()}`}
                  data-preview-kind={item.kind}
                  data-render-mode={meta.renderMode}
                >
                  <div class="tl-card-header">
                    <span class="tl-header-badges">
                      <Show
                        when={
                          item.kind === "assistant_message" && props.harnessId
                        }
                        fallback={
                          <Show when={meta.icon}>
                            {(iconName) => <Icon name={iconName()} size={13} />}
                          </Show>
                        }
                      >
                        {(hid) => <DriverIcon providerId={hid()} size={13} />}
                      </Show>
                      <span
                        class={meta.badgeClass}
                        data-testid={`external-preview-badge-${index()}`}
                      >
                        {meta.label}
                      </span>
                      <Show when={item.subagentSessionId}>
                        {(subId) => (
                          <span class="tl-subagent-tag">子会话 {subId()}</span>
                        )}
                      </Show>
                    </span>
                    <span class="tl-meta-muted">
                      {item.isComplete ? "已完成" : "进行中"}
                    </span>
                  </div>

                  <Show
                    when={meta.renderMode === "markdown"}
                    fallback={
                      <pre
                        class="ext-preview-code-output scroll-region selectable-content"
                        data-testid={`external-preview-code-${index()}`}
                      >
                        {item.text}
                      </pre>
                    }
                  >
                    <MarkdownContent
                      text={item.text}
                      class="selectable-content"
                      showIcons={true}
                      onCopyCode={props.onCopyCode}
                    />
                  </Show>
                </article>
              );
            }}
          </For>
        </div>
      </div>
    </div>
  );
}
