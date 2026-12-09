/**
 * 受控安全对话消息卡片（零 `innerHTML`）：
 * - 用户消息采用右对齐气泡排版，从前缀安全提取可点击 `@path:Lstart-Lend` 工作区文件芯片；
 * - 用户气泡保留 `cancelled_queued`「已取消（未派发）」徽章，并按 `supportsRevert` 门控「重新编辑」二次确认；
 * - 助手消息采用无外框流式文档排版，头部展示单色驱动图标与规范驱动显示名；
 * - 已完成助手消息展示模型、`TurnUsage` 缓存与 Token 统计（及可选运行时耗时）、按 `supportsFork` 门控单条 `Fork` 及 `RawInspector` 入口。
 */

import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import type { ProjectedTimelineItem, TurnUsagePayload } from "@auriga/contract-client";
import { MarkdownContent } from "../markdown/MarkdownContent.js";
import { DriverIcon, Icon } from "../ui/Icon.js";
import {
  formatCanonicalHarnessName,
  formatTurnUsageSummary,
  parseUserPromptMessage,
} from "./helpers.js";

export interface MessageCardProps {
  readonly item: ProjectedTimelineItem;
  readonly showIcons?: boolean | undefined;
  readonly providerId?: string | undefined;
  readonly modelLabel?: string | undefined;
  readonly durationLabel?: string | undefined;
  readonly turnUsage?: TurnUsagePayload | null | undefined;
  readonly isSubagent?: boolean | undefined;
  readonly isReadOnly?: boolean | undefined;
  readonly supportsFork?: boolean | undefined;
  readonly supportsRevert?: boolean | undefined;
  readonly onCopyMessage?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onCopyCode?: ((code: string) => void) | undefined;
  readonly onForkFromItem?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onRevertMessage?:
    | ((item: ProjectedTimelineItem, nextText: string) => Promise<void> | void)
    | undefined;
  readonly onInspectRaw?: ((item: ProjectedTimelineItem) => void) | undefined;
  readonly onOpenFileRef?: ((refSpec: string) => void) | undefined;
}

export function MessageCard(props: MessageCardProps) {
  const [copied, setCopied] = createSignal(false);
  const [editing, setEditing] = createSignal(false);
  const [editDraft, setEditDraft] = createSignal("");
  const [confirmingRevert, setConfirmingRevert] = createSignal(false);
  const [reverting, setReverting] = createSignal(false);
  const [revertError, setRevertError] = createSignal<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  onCleanup(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });

  const isUser = () => props.item.kind === "user_prompt";
  const isAssistant = () => props.item.kind === "assistant_message";
  const isCancelledQueued = () =>
    isUser() && props.item.promptStatus === "cancelled_queued";

  const parsedUser = createMemo(() =>
    isUser()
      ? parseUserPromptMessage(props.item.text)
      : { fileRefs: [], bodyText: props.item.text },
  );

  const driverLabel = createMemo(() =>
    formatCanonicalHarnessName(props.providerId),
  );

  const canRevert = () =>
    isUser() &&
    !props.isSubagent &&
    !props.isReadOnly &&
    !isCancelledQueued() &&
    Boolean(props.supportsRevert) &&
    Boolean(props.onRevertMessage);

  const canFork = () =>
    isAssistant() &&
    props.item.isComplete &&
    !props.isSubagent &&
    !props.isReadOnly &&
    Boolean(props.supportsFork) &&
    Boolean(props.onForkFromItem);

  const usageSummaryText = createMemo(() =>
    props.turnUsage ? formatTurnUsageSummary(props.turnUsage) : null,
  );

  const handleCopyMessage = async () => {
    if (props.onCopyMessage) {
      props.onCopyMessage(props.item);
    } else if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(props.item.text);
      } catch {
        // 剪贴板受限时仅保留局部状态反馈。
      }
    }
    setCopied(true);
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => setCopied(false), 1500);
  };

  const handleStartEdit = () => {
    setEditDraft(props.item.text);
    setConfirmingRevert(false);
    setRevertError(null);
    setEditing(true);
  };

  const handleCancelEdit = () => {
    setEditing(false);
    setConfirmingRevert(false);
    setRevertError(null);
  };

  const handleConfirmRevert = async () => {
    if (!props.onRevertMessage || reverting()) {
      return;
    }
    const nextText = editDraft().trim();
    if (!nextText) {
      setRevertError("重发内容不能为空");
      return;
    }
    setReverting(true);
    setRevertError(null);
    try {
      await props.onRevertMessage(props.item, nextText);
      setEditing(false);
      setConfirmingRevert(false);
    } catch (err) {
      setRevertError(err instanceof Error ? err.message : String(err));
    } finally {
      setReverting(false);
    }
  };

  const renderEditBox = () => (
    <div
      class="tl-message-edit-box"
      data-testid={`message-edit-box-${props.item.itemKey}`}
    >
      <textarea
        class="tl-message-edit-textarea"
        rows={3}
        data-testid={`message-edit-textarea-${props.item.itemKey}`}
        value={editDraft()}
        disabled={reverting()}
        onInput={(ev) => setEditDraft(ev.currentTarget.value)}
      />
      <Show when={revertError()}>
        {(msg) => <div class="tl-error-note">{msg()}</div>}
      </Show>
      <Show
        when={confirmingRevert()}
        fallback={
          <div class="tl-message-edit-actions">
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              data-testid={`message-edit-cancel-${props.item.itemKey}`}
              disabled={reverting()}
              onClick={handleCancelEdit}
            >
              取消
            </button>
            <button
              type="button"
              class="desktop-button tl-btn-primary"
              data-testid={`message-edit-next-${props.item.itemKey}`}
              disabled={reverting() || !editDraft().trim()}
              onClick={() => setConfirmingRevert(true)}
            >
              重新发送…
            </button>
          </div>
        }
      >
        <div
          class="tl-revert-confirm-box"
          data-testid={`message-revert-confirm-${props.item.itemKey}`}
        >
          <div class="tl-revert-confirm-text">
            <Show when={props.showIcons}>
              <Icon name="alert-triangle" size={14} />
            </Show>
            <span>
              确认从此处回退对话并重发吗？仅回退后续对话记录，工作区磁盘文件保持不变。
            </span>
          </div>
          <div class="tl-message-edit-actions">
            <button
              type="button"
              class="desktop-button tl-btn-compact"
              disabled={reverting()}
              onClick={handleCancelEdit}
            >
              取消
            </button>
            <button
              type="button"
              class="desktop-button tl-btn-warn"
              data-testid={`message-revert-confirm-btn-${props.item.itemKey}`}
              disabled={reverting()}
              onClick={() => void handleConfirmRevert()}
            >
              {reverting() ? "回退中…" : "确认回退对话并重发"}
            </button>
          </div>
        </div>
      </Show>
    </div>
  );

  return (
    <Show
      when={isUser()}
      fallback={
        <Show
          when={isAssistant()}
          fallback={
            <article
              class="tl-card tl-card-assistant"
              data-testid={`timeline-item-${props.item.itemKey}`}
              data-kind={props.item.kind}
              data-prompt-status={props.item.promptStatus ?? undefined}
            >
              <header class="tl-card-header">
                <span class="tl-header-badges">
                  <span class="tl-role-badge">事件摘要</span>
                </span>
                <span class="tl-meta-muted tl-tabular">
                  #{props.item.anchorSeq} ·{" "}
                  {props.item.isComplete ? "已完成" : "生成中…"}
                </span>
              </header>
              <div class="tl-card-body selectable-content">
                <MarkdownContent
                  text={props.item.text}
                  showIcons={props.showIcons}
                  onCopyCode={props.onCopyCode}
                />
              </div>
              <Show when={props.onInspectRaw}>
                <footer class="tl-message-footer">
                  <div class="tl-message-actions">
                    <button
                      type="button"
                      class="tl-action-link tl-raw-icon-btn"
                      data-testid={`inspect-raw-${props.item.itemKey}`}
                      aria-label="查看原始载荷"
                      title="查看原始载荷"
                      onClick={() => props.onInspectRaw?.(props.item)}
                    >
                      <Show
                        when={props.showIcons !== false}
                        fallback={
                          <span class="tl-raw-glyph" aria-hidden="true">
                            &lt;/&gt;
                          </span>
                        }
                      >
                        <Icon name="code-2" size={12} />
                      </Show>
                    </button>
                  </div>
                </footer>
              </Show>
            </article>
          }
        >
          <article
            class="tl-msg-assistant tl-card-assistant"
            data-testid={`timeline-item-${props.item.itemKey}`}
            data-kind={props.item.kind}
          >
            <header class="tl-assistant-header">
              <span class="tl-header-badges">
                <Show when={props.providerId}>
                  {(pid) => <DriverIcon providerId={pid()} size={14} />}
                </Show>
                <span
                  class="tl-assistant-driver-name"
                  data-testid={`message-driver-${props.item.itemKey}`}
                >
                  {driverLabel()}
                </span>
                <Show when={props.modelLabel}>
                  {(model) => (
                    <span
                      class="tl-model-badge"
                      data-testid={`message-model-${props.item.itemKey}`}
                    >
                      {model()}
                    </span>
                  )}
                </Show>
                <Show when={!props.item.isComplete}>
                  <span class="tl-assistant-streaming-pill">
                    <span class="tl-streaming-dot" aria-hidden="true" />
                    <span>生成中…</span>
                  </span>
                </Show>
              </span>
              <span class="tl-meta-muted tl-tabular">
                #{props.item.anchorSeq}
              </span>
            </header>

            <div class="tl-card-body selectable-content">
              <MarkdownContent
                text={props.item.text}
                showIcons={props.showIcons}
                onCopyCode={props.onCopyCode}
              />
            </div>

            <Show when={props.item.isComplete}>
              <footer class="tl-assistant-footer">
                <div class="tl-message-telemetry tl-tabular">
                  <Show when={props.durationLabel}>
                    {(dur) => (
                      <span class="tl-meta-muted">耗时 {dur()}</span>
                    )}
                  </Show>
                  <Show when={usageSummaryText()}>
                    {(usage) => (
                      <span
                        class="tl-usage-badge"
                        data-testid={`message-usage-${props.item.itemKey}`}
                      >
                        {usage()}
                      </span>
                    )}
                  </Show>
                </div>
                <div class="tl-message-actions">
                  <button
                    type="button"
                    class="tl-action-link"
                    data-testid={`message-copy-${props.item.itemKey}`}
                    onClick={() => void handleCopyMessage()}
                  >
                    <Show when={props.showIcons !== false}>
                      <Icon name={copied() ? "check" : "copy"} size={12} />
                    </Show>
                    <span>{copied() ? "已复制" : "复制"}</span>
                  </button>
                  <Show when={canFork()}>
                    <button
                      type="button"
                      class="tl-action-link"
                      data-testid={`message-fork-${props.item.itemKey}`}
                      onClick={() => props.onForkFromItem?.(props.item)}
                    >
                      <Show when={props.showIcons !== false}>
                        <Icon name="git-fork" size={12} />
                      </Show>
                      <span>Fork</span>
                    </button>
                  </Show>
                  <Show when={props.onInspectRaw}>
                    <button
                      type="button"
                      class="tl-action-link tl-raw-icon-btn"
                      data-testid={`inspect-raw-${props.item.itemKey}`}
                      aria-label="查看原始载荷"
                      title="查看原始载荷"
                      onClick={() => props.onInspectRaw?.(props.item)}
                    >
                      <Show
                        when={props.showIcons !== false}
                        fallback={
                          <span class="tl-raw-glyph" aria-hidden="true">
                            &lt;/&gt;
                          </span>
                        }
                      >
                        <Icon name="code-2" size={12} />
                      </Show>
                    </button>
                  </Show>
                </div>
              </footer>
            </Show>
          </article>
        </Show>
      }
    >
      <article
        class={[
          "tl-msg-user-wrap",
          editing() ? "tl-msg-user-editing" : "",
        ]
          .filter(Boolean)
          .join(" ")}
        data-testid={`timeline-item-${props.item.itemKey}`}
        data-kind={props.item.kind}
        data-prompt-status={props.item.promptStatus ?? undefined}
      >
        <div
          class={
            isCancelledQueued()
              ? "tl-user-bubble tl-user-bubble-cancelled"
              : "tl-user-bubble"
          }
        >
          <Show when={isCancelledQueued()}>
            <div class="tl-user-status-row">
              <span
                class="tl-status-cancelled-queued"
                data-testid={`timeline-prompt-status-${props.item.itemKey}`}
              >
                已取消（未派发）
              </span>
            </div>
          </Show>

          <Show when={!editing() && parsedUser().fileRefs.length > 0}>
            <div
              class={
                parsedUser().bodyText
                  ? "tl-user-refs-bar tl-user-refs-bar-bordered"
                  : "tl-user-refs-bar"
              }
            >
              <For each={parsedUser().fileRefs}>
                {(ref, idx) => (
                  <button
                    type="button"
                    class="tl-user-ref-chip"
                    data-testid={`user-ref-chip-${props.item.itemKey}-${idx()}`}
                    data-ref-spec={ref.raw}
                    title={ref.raw}
                    onClick={() => props.onOpenFileRef?.(ref.raw)}
                  >
                    <Icon name="file-code-2" size={12} />
                    <span>{ref.displayLabel}</span>
                  </button>
                )}
              </For>
            </div>
          </Show>

          <div class="tl-card-body selectable-content">
            <Show
              when={editing()}
              fallback={
                <Show when={parsedUser().bodyText}>
                  {(body) => (
                    <MarkdownContent
                      text={body()}
                      showIcons={props.showIcons}
                      onCopyCode={props.onCopyCode}
                    />
                  )}
                </Show>
              }
            >
              {renderEditBox()}
            </Show>
          </div>
        </div>

        <Show when={!editing()}>
          <footer class="tl-user-actions-bar">
            <span class="tl-meta-muted tl-tabular">
              #{props.item.anchorSeq}
            </span>
            <button
              type="button"
              class="tl-action-link"
              data-testid={`message-copy-${props.item.itemKey}`}
              onClick={() => void handleCopyMessage()}
            >
              <Show when={props.showIcons !== false}>
                <Icon name={copied() ? "check" : "copy"} size={12} />
              </Show>
              <span>{copied() ? "已复制" : "复制"}</span>
            </button>
            <Show when={canRevert()}>
              <button
                type="button"
                class="tl-action-link"
                data-testid={`message-revert-${props.item.itemKey}`}
                onClick={handleStartEdit}
              >
                <Show when={props.showIcons !== false}>
                  <Icon name="pencil" size={12} />
                </Show>
                <span>重新编辑</span>
              </button>
            </Show>
            <Show when={props.onInspectRaw}>
              <button
                type="button"
                class="tl-action-link tl-raw-icon-btn"
                data-testid={`inspect-raw-${props.item.itemKey}`}
                aria-label="查看原始载荷"
                title="查看原始载荷"
                onClick={() => props.onInspectRaw?.(props.item)}
              >
                <Show
                  when={props.showIcons !== false}
                  fallback={
                    <span class="tl-raw-glyph" aria-hidden="true">
                      &lt;/&gt;
                    </span>
                  }
                >
                  <Icon name="code-2" size={12} />
                </Show>
              </button>
            </Show>
          </footer>
        </Show>
      </article>
    </Show>
  );
}
