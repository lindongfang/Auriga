/**
 * D10b 只读诊断提示卡（`DiagnosticNoticeCard`）：
 * - 展示未知反向请求（`-32601`）与被拦截的危险外部认证 URL（`BlockedExternalUrlAuth`）的非阻断提示；
 * - 仅展示脱敏后方法名与安全摘要，不含原始请求正文、查询参数或任何交互按钮。
 */

import { Show } from "solid-js";
import type { DiagnosticNoticePayload } from "@auriga/contract-client";
import { Icon } from "../ui/Icon.js";

export interface DiagnosticNoticeCardProps {
  readonly itemKey: string;
  readonly notice: DiagnosticNoticePayload;
  readonly showIcons?: boolean | undefined;
}

export function DiagnosticNoticeCard(props: DiagnosticNoticeCardProps) {
  const isBlockedUrl = () => props.notice.kind === "blocked_external_url_auth";
  const titleText = () =>
    isBlockedUrl()
      ? "已拦截非安全外部网页授权请求"
      : "底层发出未支持的反向交互请求";

  return (
    <aside
      class={
        isBlockedUrl()
          ? "tl-card tl-card-diagnostic is-blocked"
          : "tl-card tl-card-diagnostic"
      }
      role="status"
      data-testid={`diagnostic-notice-${props.notice.noticeId}`}
      data-diagnostic-kind={props.notice.kind}
      data-item-key={props.itemKey}
    >
      <div class="tl-diag-header">
        <span class="tl-diag-title-group">
          <Show when={props.showIcons}>
            <Icon
              name={isBlockedUrl() ? "shield-alert" : "alert-triangle"}
              size={14}
            />
          </Show>
          <strong class="tl-diag-title">{titleText()}</strong>
        </span>
        <Show when={props.notice.method}>
          {(method) => (
            <code
              class="tl-diag-method"
              data-testid={`diagnostic-notice-method-${props.notice.noticeId}`}
            >
              {method()}
            </code>
          )}
        </Show>
      </div>
      <p class="tl-diag-summary selectable-content">{props.notice.summary}</p>
    </aside>
  );
}
