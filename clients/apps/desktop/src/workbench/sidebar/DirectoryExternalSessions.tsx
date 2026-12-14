/**
 * 目录外部原生历史会话受控浏览弹窗（`@kobalte/core/dialog` + 全局 LIFO `EscapeStack`）：
 * - 仅由目录右侧「更多」菜单或目录右键菜单显式唤起，启动与切换节点绝不自动扫描；
 * - 状态按 `dirKey` 由父级 `WorkbenchSidebar` 持久持有，切回目录时无需丢失分页；
 * - 每次仅按用户选定的单一驱动调用 `external_sessions_list` 并支持游标「加载更多」与友好降级提示；
 * - 点击条目进入中栏只读预览并自动关闭弹窗，预览严格零落库。
 */

import { Dialog } from "@kobalte/core/dialog";
import { For, Show, createMemo } from "solid-js";
import type {
  ExternalNativeSessionSummary,
  SessionSummary,
} from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import { useEscapeHandler } from "../layout/escape-context.js";
import {
  filterUnadoptedExternalSessions,
  formatCanonicalHarnessName,
  type DirectoryExternalBrowserState,
} from "./sidebar-model.js";

export interface ExternalQueryHarnessOption {
  readonly harnessId: string;
  readonly displayName?: string | null | undefined;
  readonly supportsExternalSessions?: boolean | undefined;
}

export interface DirectoryExternalSessionsProps {
  readonly open: boolean;
  readonly nodeId: string;
  readonly nodeLabel: string;
  readonly dirKey: string;
  readonly workspacePath: string;
  readonly displayName: string;
  readonly connected: boolean;
  readonly canRead: boolean;
  readonly availableHarnesses?: readonly ExternalQueryHarnessOption[] | undefined;
  readonly browser: DirectoryExternalBrowserState;
  readonly nodeSessions: readonly SessionSummary[];
  readonly activeExternalKey: string | null;
  readonly adoptedNativeIds?: ReadonlySet<string> | undefined;
  readonly onQueryHarness: (harnessId: string, cursor: string | null, append: boolean) => void;
  readonly onClose: () => void;
  readonly onPreviewExternalSession: (
    nodeId: string,
    workspacePath: string,
    item: ExternalNativeSessionSummary,
  ) => void | Promise<void>;
}

export function DirectoryExternalSessions(props: DirectoryExternalSessionsProps) {
  const visibleItems = createMemo(() =>
    filterUnadoptedExternalSessions(
      props.browser.items,
      props.nodeSessions,
      props.adoptedNativeIds,
    ),
  );

  const availableHarnesses = createMemo<readonly ExternalQueryHarnessOption[]>(
    () => props.availableHarnesses ?? [],
  );
  const hasAvailableHarnesses = createMemo(() => availableHarnesses().length > 0);
  const activeHarnessLabel = createMemo(() => {
    const matched = availableHarnesses().find((h) => h.harnessId === props.browser.harnessId);
    return matched?.displayName?.trim() || formatCanonicalHarnessName(props.browser.harnessId);
  });

  const canQuery = () => props.connected && props.canRead && hasAvailableHarnesses();
  const activeHarnessOption = createMemo(() =>
    availableHarnesses().find((h) => h.harnessId === props.browser.harnessId),
  );

  useEscapeHandler(() =>
    props.open
      ? {
          id: "modal-external-sessions",
          tier: "modal",
          onEscape: () => props.onClose(),
        }
      : null,
  );

  return (
    <Dialog
      open={props.open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) {
          props.onClose();
        }
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay class="aw-modal-overlay" />
        <div class="aw-modal-positioner">
          <Dialog.Content
            class="aw-modal-content aw-ext-modal-content"
            data-testid="modal-external-sessions"
            onEscapeKeyDown={(e) => e.preventDefault()}
          >
            <div class="aw-modal-header">
              <div class="aw-modal-title-group">
                <Icon name="history" size={15} />
                <Dialog.Title class="aw-modal-title">外部历史会话</Dialog.Title>
                <span class="aw-modal-badge">{props.nodeLabel}</span>
              </div>
              <Dialog.CloseButton
                type="button"
                class="aw-modal-close-btn"
                data-testid="external-sessions-modal-close"
                aria-label="关闭外部历史会话弹窗"
                onClick={() => props.onClose()}
              >
                <Icon name="x" size={15} />
              </Dialog.CloseButton>
            </div>

            <div
              class="aw-modal-body aw-ext-modal-body"
              data-testid={`dir-external-panel-${props.dirKey}`}
            >
              <div class="aw-ext-modal-path-row">
                <Icon name="folder-open" size={13} />
                <span class="aw-ext-modal-path" title={props.workspacePath}>
                  {props.workspacePath}
                </span>
              </div>

              <div class="aw-ext-modal-lead">
                选择驱动查看该目录下的历史会话。点击条目可只读预览，确认接管后才会纳入工作台。
              </div>

              <div class="aw-ext-toolbar">
                <div class="aw-ext-driver-pills">
                  <For each={availableHarnesses()}>
                    {(item) => {
                      const isSelected = () => props.browser.harnessId === item.harnessId;
                      const label = () =>
                        item.displayName?.trim() || formatCanonicalHarnessName(item.harnessId);
                      const isDeclaredUnsupported = () => item.supportsExternalSessions === false;
                      return (
                        <button
                          type="button"
                          class={
                            isSelected()
                              ? "aw-ext-driver-pill is-active"
                              : "aw-ext-driver-pill"
                          }
                          data-testid={`dir-external-driver-${props.dirKey}-${item.harnessId}`}
                          data-capability-supported={isDeclaredUnsupported() ? "false" : "true"}
                          title={
                            isDeclaredUnsupported()
                              ? "该驱动未声明支持外部历史会话列举，点击仍可按需尝试探测"
                              : undefined
                          }
                          aria-pressed={isSelected()}
                          disabled={!canQuery()}
                          onClick={() => props.onQueryHarness(item.harnessId, null, false)}
                        >
                          <DriverIcon providerId={item.harnessId} size={12} />
                          <span>{label()}</span>
                          <Show when={isDeclaredUnsupported()}>
                            <span
                              class="aw-ext-driver-cap-badge"
                              data-testid={`dir-external-driver-unsupported-${props.dirKey}-${item.harnessId}`}
                            >
                              未声明支持
                            </span>
                          </Show>
                        </button>
                      );
                    }}
                  </For>
                </div>

                <button
                  type="button"
                  class="aw-modal-inline-action"
                  data-testid={`dir-external-refresh-${props.dirKey}`}
                  disabled={!canQuery() || props.browser.loading}
                  onClick={() =>
                    props.onQueryHarness(props.browser.harnessId, null, false)
                  }
                >
                  <Icon
                    name="refresh-cw"
                    size={12}
                    spin={props.browser.loading}
                  />
                  <span>刷新</span>
                </button>
              </div>

              <Show
                when={
                  hasAvailableHarnesses() &&
                  props.connected &&
                  props.canRead &&
                  activeHarnessOption()?.supportsExternalSessions === false
                }
              >
                <div
                  class="aw-ext-status-box"
                  data-testid={`dir-external-cap-hint-${props.dirKey}`}
                >
                  <Icon name="info" size={13} />
                  <span>
                    {activeHarnessLabel()} 未声明支持外部历史列表，仍可点击上方按钮或刷新尝试按需探测。
                  </span>
                </div>
              </Show>

              <Show when={!hasAvailableHarnesses()}>
                <div
                  class="aw-ext-status-box is-warn"
                  data-testid={`dir-external-no-harness-${props.dirKey}`}
                >
                  <Icon name="info" size={13} />
                  <span>当前环境节点尚未启用可用 Harness 驱动，请先在「设置 → Harness」添加或启用驱动。</span>
                </div>
              </Show>

              <Show when={hasAvailableHarnesses() && (!props.connected || !props.canRead)}>
                <div
                  class="aw-ext-status-box is-warn"
                  data-testid={`dir-external-unavailable-${props.dirKey}`}
                >
                  <Icon name="info" size={13} />
                  <span>
                    {!props.connected
                      ? "当前环境节点已离线，无法查询外部历史会话。"
                      : "当前授权范围无会话读取权限。"}
                  </span>
                </div>
              </Show>

              <div class="aw-ext-modal-list scroll-region">
                <Show when={props.browser.loading}>
                  <div
                    class="aw-ext-status-box"
                    data-testid={`dir-external-loading-${props.dirKey}`}
                  >
                    <Icon name="loader-2" size={13} spin />
                    <span>
                      正在读取 {activeHarnessLabel()} 历史会话…
                    </span>
                  </div>
                </Show>

                <Show when={!props.browser.loading && props.browser.unsupportedMessage}>
                  {(msg) => (
                    <div
                      class="aw-ext-status-box is-warn"
                      data-testid={`dir-external-unsupported-${props.dirKey}`}
                    >
                      <Icon name="info" size={13} />
                      <span>{msg()}</span>
                    </div>
                  )}
                </Show>

                <Show when={!props.browser.loading && props.browser.errorMessage}>
                  {(msg) => (
                    <div
                      class="aw-ext-status-box is-error"
                      data-testid={`dir-external-error-${props.dirKey}`}
                    >
                      <Icon name="alert-triangle" size={13} />
                      <span>{msg()}</span>
                    </div>
                  )}
                </Show>

                <Show
                  when={
                    canQuery() &&
                    !props.browser.loading &&
                    !props.browser.unsupportedMessage &&
                    !props.browser.errorMessage
                  }
                >
                  <Show
                    when={visibleItems().length > 0}
                    fallback={
                      <div
                        class="aw-ext-status-box"
                        data-testid={`dir-external-empty-${props.dirKey}`}
                      >
                        <span>
                          该目录下未发现 {activeHarnessLabel()} 未导入的历史会话
                        </span>
                      </div>
                    }
                  >
                    <For each={visibleItems()}>
                      {(item) => {
                        const extKey = () =>
                          `ext::${props.nodeId}::${item.harnessId}::${item.nativeSessionId}`;
                        const isActive = () => props.activeExternalKey === extKey();
                        return (
                          <button
                            type="button"
                            class={
                              isActive()
                                ? "aw-ext-item-btn is-active"
                                : "aw-ext-item-btn"
                            }
                            data-testid={`dir-external-item-${item.nativeSessionId}`}
                            onClick={() => {
                              const nodeId = props.nodeId;
                              const workspacePath = props.workspacePath;
                              const preview = props.onPreviewExternalSession;
                              props.onClose();
                              void preview(nodeId, workspacePath, item);
                            }}
                          >
                            <div class="aw-ext-item-top">
                              <span class="aw-ext-item-title">
                                {item.title?.trim() || item.nativeSessionId}
                              </span>
                              <span class="aw-ext-readonly-badge">只读预览</span>
                            </div>
                            <div class="aw-ext-item-sub">
                              <span class="aw-ext-item-branch">
                                {item.nativeSessionId}
                              </span>
                              <span>
                                {formatCanonicalHarnessName(item.harnessId)}
                              </span>
                            </div>
                          </button>
                        );
                      }}
                    </For>
                  </Show>

                  <Show when={props.browser.nextCursor}>
                    {(cursor) => (
                      <button
                        type="button"
                        class="aw-tree-more-btn"
                        data-testid={`dir-external-more-${props.dirKey}`}
                        disabled={props.browser.loadingMore || !canQuery()}
                        onClick={() =>
                          props.onQueryHarness(
                            props.browser.harnessId,
                            cursor(),
                            true,
                          )
                        }
                      >
                        <Icon
                          name={
                            props.browser.loadingMore
                              ? "loader-2"
                              : "chevron-down"
                          }
                          size={12}
                          spin={props.browser.loadingMore}
                        />
                        <span>
                          {props.browser.loadingMore ? "加载中…" : "加载更多"}
                        </span>
                      </button>
                    )}
                  </Show>
                </Show>
              </div>
            </div>

            <div class="aw-modal-footer aw-ext-modal-footer">
              <span class="aw-ext-modal-footer-note">
                只读预览不会写入本地工作台记录
              </span>
              <button
                type="button"
                class="aw-modal-btn"
                data-testid="external-sessions-modal-cancel"
                onClick={() => props.onClose()}
              >
                关闭
              </button>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}

export { DirectoryExternalSessions as DirectoryExternalSessionsModal };
