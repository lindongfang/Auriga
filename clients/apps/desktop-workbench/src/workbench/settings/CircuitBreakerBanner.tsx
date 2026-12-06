/**
 * 工作台主顶栏下方脱敏风控熔断告警横幅。
 *
 * 仅当任一已启用 Harness 处于 `circuitState === "open"` 时渲染，严禁泄露敏感凭据。
 */

import { Show, createMemo } from "solid-js";
import type { HarnessRuntimeConfigItem } from "@auriga/contract-client";
import { Icon } from "../../components/ui/Icon.js";
import { getOpenCircuitHarnesses } from "./settings-helpers.js";

export interface CircuitBreakerBannerProps {
  readonly harnesses: readonly HarnessRuntimeConfigItem[];
  readonly canManage: boolean;
  readonly resettingHarnessId?: string | null | undefined;
  readonly onOpenHarnessSettings: (harnessId: string) => void;
  readonly onResetCircuit: (harnessId: string) => void;
}

function formatCircuitReasonLabel(reason: string): string {
  switch (reason) {
    case "auth_required":
      return "需要重新登录宿主机 CLI 授权";
    case "tos_restricted":
      return "触发上游服务条款保护限制";
    case "quota_exhausted":
      return "触发上游配额或频率限制";
    default:
      return "触发上游风控熔断保护";
  }
}

export function CircuitBreakerBanner(props: CircuitBreakerBannerProps) {
  const openItems = createMemo(() => getOpenCircuitHarnesses(props.harnesses));
  const primaryItem = createMemo(() => openItems()[0] ?? null);

  return (
    <Show when={primaryItem()}>
      {(first) => (
        <div
          class="aw-circuit-banner"
          role="alert"
          data-testid="circuit-breaker-banner"
          data-harness-id={first().harnessId}
        >
          <div class="aw-circuit-banner-main">
            <Icon name="alert-triangle" size={15} class="aw-circuit-banner-icon" />
            <span>
              <strong>风控熔断已开启</strong>：{first().harnessId}（
              {formatCircuitReasonLabel(first().circuitReason)}
              {openItems().length > 1 ? `，另有 ${openItems().length - 1} 个已启用驱动熔断` : ""}）
            </span>
          </div>
          <div class="aw-circuit-banner-actions">
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="circuit-banner-open-settings"
              onClick={() => props.onOpenHarnessSettings(first().harnessId)}
            >
              查看驱动配置
            </button>
            <Show when={props.canManage}>
              <button
                type="button"
                class="aw-settings-btn aw-settings-btn-danger"
                data-testid="circuit-banner-reset"
                disabled={props.resettingHarnessId === first().harnessId}
                onClick={() => props.onResetCircuit(first().harnessId)}
              >
                {props.resettingHarnessId === first().harnessId
                  ? "重置中..."
                  : "手动重置熔断"}
              </button>
            </Show>
          </div>
        </div>
      )}
    </Show>
  );
}
