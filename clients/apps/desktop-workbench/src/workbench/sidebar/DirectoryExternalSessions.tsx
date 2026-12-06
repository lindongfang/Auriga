/**
 * 目录内防脉冲单驱动外部原生会话懒加载器：
 * - 初始完全收起且绝不在工作台启动或切换节点时自动扫描；
 * - 状态按 `dirKey` 由父级 `WorkbenchSidebar` 持久持有，避免 `sessions_summary` 刷新重建节点时丢失展开与分页状态；
 * - 仅在用户显式点击后按单一选定驱动调用 `external_sessions_list` 并支持游标「加载更多」与 `capability_unsupported` 友好降级。
 */

import { For, Show, createMemo } from "solid-js";
import type {
  ExternalNativeSessionSummary,
  SessionSummary,
} from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import {
  EXTERNAL_QUERY_HARNESS_IDS,
  filterUnadoptedExternalSessions,
  formatCanonicalHarnessName,
  type DirectoryExternalBrowserState,
} from "./sidebar-model.js";

export interface DirectoryExternalSessionsProps {
  readonly nodeId: string;
  readonly dirKey: string;
  readonly workspacePath: string;
  readonly defaultHarnessId: string;
  readonly browser: DirectoryExternalBrowserState;
  readonly nodeSessions: readonly SessionSummary[];
  readonly activeExternalKey: string | null;
  readonly adoptedNativeIds?: ReadonlySet<string> | undefined;
  readonly onQueryHarness: (harnessId: string, cursor: string | null, append: boolean) => void;
  readonly onCollapse: () => void;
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

  return (
    <Show
      when={props.browser.open}
      fallback={
        <button
          type="button"
          class="aw-tree-more-btn"
          data-testid={`dir-load-external-${props.dirKey}`}
          title="按单个驱动按需读取外部原生历史会话"
          onClick={() => props.onQueryHarness(props.defaultHarnessId || "codex", null, false)}
        >
          <Icon name="history" size={12} />
          <span>加载外部历史会话</span>
        </button>
      }
    >
      <div class="aw-ext-panel" data-testid={`dir-external-panel-${props.dirKey}`}>
        <div class="aw-ext-header">
          <span title="每次仅查询单个驱动历史，防止并发脉冲触发限流">单驱动查询</span>
          <button
            type="button"
            class="aw-ext-collapse-btn"
            data-testid={`dir-external-collapse-${props.dirKey}`}
            onClick={() => props.onCollapse()}
          >
            收起
          </button>
        </div>

        <div class="aw-ext-driver-pills">
          <For each={EXTERNAL_QUERY_HARNESS_IDS}>
            {(hid) => {
              const isSelected = () => props.browser.harnessId === hid;
              return (
                <button
                  type="button"
                  class={isSelected() ? "aw-ext-driver-pill is-active" : "aw-ext-driver-pill"}
                  data-testid={`dir-external-driver-${props.dirKey}-${hid}`}
                  aria-pressed={isSelected()}
                  onClick={() => props.onQueryHarness(hid, null, false)}
                >
                  <DriverIcon providerId={hid} size={12} />
                  <span>{formatCanonicalHarnessName(hid)}</span>
                </button>
              );
            }}
          </For>
        </div>

        <Show when={props.browser.loading}>
          <div class="aw-ext-status-box" data-testid={`dir-external-loading-${props.dirKey}`}>
            <Icon name="loader-2" size={13} spin />
            <span>
              正在读取 {formatCanonicalHarnessName(props.browser.harnessId)} 历史会话…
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
            !props.browser.loading &&
            !props.browser.unsupportedMessage &&
            !props.browser.errorMessage
          }
        >
          <Show
            when={visibleItems().length > 0}
            fallback={
              <div class="aw-ext-status-box" data-testid={`dir-external-empty-${props.dirKey}`}>
                <span>
                  该目录下未发现 {formatCanonicalHarnessName(props.browser.harnessId)} 未登记会话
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
                    class={isActive() ? "aw-ext-item-btn is-active" : "aw-ext-item-btn"}
                    data-testid={`dir-external-item-${item.nativeSessionId}`}
                    onClick={() => {
                      void props.onPreviewExternalSession(
                        props.nodeId,
                        props.workspacePath,
                        item,
                      );
                    }}
                  >
                    <div class="aw-ext-item-top">
                      <span class="aw-ext-item-title">
                        {item.title?.trim() || item.nativeSessionId}
                      </span>
                      <span class="aw-ext-readonly-badge">只读预览</span>
                    </div>
                    <div class="aw-ext-item-sub">
                      <span class="aw-ext-item-branch">{item.nativeSessionId}</span>
                      <span>{formatCanonicalHarnessName(item.harnessId)}</span>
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
                disabled={props.browser.loadingMore}
                onClick={() =>
                  props.onQueryHarness(props.browser.harnessId, cursor(), true)
                }
              >
                <Icon
                  name={props.browser.loadingMore ? "loader-2" : "chevron-down"}
                  size={12}
                  spin={props.browser.loadingMore}
                />
                <span>{props.browser.loadingMore ? "加载中…" : "加载更多"}</span>
              </button>
            )}
          </Show>
        </Show>
      </div>
    </Show>
  );
}
