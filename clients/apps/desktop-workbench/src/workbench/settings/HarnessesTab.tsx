/**
 * 设置 → Harness 标签页：
 * - 顶部「全局并发进程池」卡片：`X / globalMax`、`4 / 8 / 12 / 16` 预设与 `1..=16` 步进器保存；
 * - 驱动列表回显环境变量 `PATH` 自动识别路径，未检测到时提供只读官方终端安装命令复制框；
 * - 严禁内置安装/更新按钮或自定义凭证输入；
 * - 展开区仅保留 `customProgram` 路径配置并内联拦截 Windows `.cmd` / `.bat`；
 * - 网关开启时在 `Antigravity (agy)` 行展示单租户合规提醒；
 * - 仅当启用驱动 `circuitState === "open"` 时行内展示脱敏熔断态与手动重置按钮。
 */

import { For, Show, createEffect, createSignal, untrack } from "solid-js";
import type { HarnessRuntimeConfigItem } from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import {
  GLOBAL_CONCURRENCY_MAX,
  GLOBAL_CONCURRENCY_MIN,
  GLOBAL_CONCURRENCY_PRESETS,
  clampGlobalConcurrencyLimit,
  resolveOfficialHarnessInstallHint,
  validateCustomProgramPath,
  validateGlobalConcurrencyLimit,
} from "./settings-helpers.js";

export interface HarnessesTabProps {
  readonly harnesses: readonly HarnessRuntimeConfigItem[];
  readonly globalMaxConcurrentProcesses: number;
  readonly activeRootProcesses: number;
  readonly remoteGatewayEnabled: boolean;
  readonly busy: boolean;
  readonly resettingHarnessId?: string | null | undefined;
  readonly focusHarnessId?: string | null | undefined;
  readonly onSaveGlobalConcurrency: (nextLimit: number) => Promise<void>;
  readonly onUpdateHarnessConfig: (input: {
    readonly harnessId: string;
    readonly enabled: boolean;
    readonly customProgram: string | null;
  }) => Promise<void>;
  readonly onResetCircuit: (harnessId: string) => Promise<void>;
}

export function HarnessesTab(props: HarnessesTabProps) {
  const [poolDraft, setPoolDraft] = createSignal(
    untrack(() => props.globalMaxConcurrentProcesses),
  );
  const [poolError, setPoolError] = createSignal<string | null>(null);
  const [expandedHarnessId, setExpandedHarnessId] = createSignal<string | null>(
    untrack(() => props.focusHarnessId ?? "codex"),
  );
  const [programDrafts, setProgramDrafts] = createSignal<Record<string, string>>({});
  const [programErrors, setProgramErrors] = createSignal<Record<string, string | null>>({});
  const [copiedCmdId, setCopiedCmdId] = createSignal<string | null>(null);

  createEffect(() => {
    setPoolDraft(props.globalMaxConcurrentProcesses);
  });

  createEffect(() => {
    if (props.focusHarnessId) {
      setExpandedHarnessId(props.focusHarnessId);
    }
  });

  const getDraftProgram = (item: HarnessRuntimeConfigItem): string => {
    const map = programDrafts();
    if (Object.prototype.hasOwnProperty.call(map, item.harnessId)) {
      return map[item.harnessId] ?? "";
    }
    return item.customProgram ?? "";
  };

  const setDraftProgram = (harnessId: string, value: string) => {
    setProgramDrafts((prev) => ({ ...prev, [harnessId]: value }));
    const check = validateCustomProgramPath(value);
    setProgramErrors((prev) => ({
      ...prev,
      [harnessId]: check.ok ? null : check.message,
    }));
  };

  const handleSavePool = async () => {
    const check = validateGlobalConcurrencyLimit(poolDraft());
    if (!check.ok) {
      setPoolError(check.message);
      return;
    }
    setPoolError(null);
    await props.onSaveGlobalConcurrency(check.limit);
  };

  const handleSaveProgram = async (item: HarnessRuntimeConfigItem) => {
    const raw = getDraftProgram(item);
    const check = validateCustomProgramPath(raw);
    if (!check.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: check.message }));
      return;
    }
    setProgramErrors((prev) => ({ ...prev, [item.harnessId]: null }));
    await props.onUpdateHarnessConfig({
      harnessId: item.harnessId,
      enabled: item.enabled,
      customProgram: check.customProgram,
    });
  };

  const handleToggleEnabled = async (item: HarnessRuntimeConfigItem) => {
    const raw = getDraftProgram(item);
    const check = validateCustomProgramPath(raw);
    const safeCustom = check.ok ? check.customProgram : item.customProgram ?? null;
    await props.onUpdateHarnessConfig({
      harnessId: item.harnessId,
      enabled: !item.enabled,
      customProgram: safeCustom,
    });
  };

  const handleCopyCommand = async (harnessId: string, command: string) => {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(command);
        setCopiedCmdId(harnessId);
      }
    } catch {
      setCopiedCmdId(null);
    }
  };

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-harnesses">
      <div>
        <h3 class="aw-settings-h3">Harness 驱动与并发池</h3>
        <p class="aw-settings-desc">
          宿主直接复用本机官方 CLI 登录态，仅提供可执行路径探测与只读终端指引，不内置自动安装或凭证代理。
        </p>
      </div>

      {/* 全局并发进程池卡片 */}
      <div class="aw-settings-card" data-testid="global-concurrency-card">
        <div class="aw-settings-row">
          <div>
            <strong>全局并发进程池</strong>
            <div class="aw-settings-desc">
              单棵会话树共享 1 个受管进程组槽位；当前活跃{" "}
              <span class="aw-mono-code" data-testid="global-pool-usage">
                {props.activeRootProcesses} / {props.globalMaxConcurrentProcesses}
              </span>
            </div>
          </div>

          <div class="aw-settings-actions">
            <For each={GLOBAL_CONCURRENCY_PRESETS}>
              {(preset) => (
                <button
                  type="button"
                  class="aw-settings-btn"
                  data-active={poolDraft() === preset ? "true" : "false"}
                  data-testid={`pool-preset-${preset}`}
                  onClick={() => {
                    setPoolDraft(preset);
                    setPoolError(null);
                  }}
                >
                  {preset}
                  {preset === 8 ? " (默认)" : ""}
                </button>
              )}
            </For>
          </div>
        </div>

        <div class="aw-settings-row">
          <div class="aw-stepper" data-testid="pool-stepper">
            <button
              type="button"
              class="aw-stepper-btn"
              aria-label="减少并发上限"
              data-testid="pool-stepper-dec"
              disabled={poolDraft() <= GLOBAL_CONCURRENCY_MIN}
              onClick={() => setPoolDraft((v) => clampGlobalConcurrencyLimit(v - 1))}
            >
              -
            </button>
            <span class="aw-stepper-value" data-testid="pool-stepper-value">
              {poolDraft()}
            </span>
            <button
              type="button"
              class="aw-stepper-btn"
              aria-label="增加并发上限"
              data-testid="pool-stepper-inc"
              disabled={poolDraft() >= GLOBAL_CONCURRENCY_MAX}
              onClick={() => setPoolDraft((v) => clampGlobalConcurrencyLimit(v + 1))}
            >
              +
            </button>
          </div>

          <button
            type="button"
            class="aw-settings-btn aw-settings-btn-primary"
            data-testid="pool-save-btn"
            disabled={props.busy || poolDraft() === props.globalMaxConcurrentProcesses}
            onClick={() => void handleSavePool()}
          >
            保存全局上限
          </button>
        </div>

        <Show when={poolError()}>
          {(err) => (
            <div class="aw-settings-alert" data-tone="danger">
              {err()}
            </div>
          )}
        </Show>
      </div>

      {/* 受管 Harness 列表 */}
      <For each={props.harnesses}>
        {(item) => {
          const hint = () => resolveOfficialHarnessInstallHint(item.harnessId);
          const isOpen = () => item.enabled && item.circuitState === "open";
          const isExpanded = () => expandedHarnessId() === item.harnessId;
          const isAgy = () => item.harnessId === "agy";
          const showAgyAdvisory = () =>
            isAgy() &&
            (props.remoteGatewayEnabled ||
              item.deploymentAdvisory === "remote_headless_byok_recommended");
          const pathErr = () => programErrors()[item.harnessId] ?? null;

          return (
            <div class="aw-settings-card" data-testid={`harness-card-${item.harnessId}`}>
              <div class="aw-settings-row">
                <div style={{ display: "flex", "align-items": "center", gap: "10px", "min-width": "0" }}>
                  <DriverIcon providerId={item.harnessId} size={18} />
                  <div style={{ "min-width": "0" }}>
                    <div style={{ display: "flex", "align-items": "center", gap: "6px", "flex-wrap": "wrap" }}>
                      <strong>{hint().displayName}</strong>
                      <span class="aw-settings-badge" data-tone={item.enabled ? "ok" : undefined}>
                        {item.enabled ? "已启用" : "已停用"}
                      </span>
                      <Show when={item.detectedProgram} fallback={<span class="aw-settings-badge" data-tone="warn">未检测到 PATH</span>}>
                        <span class="aw-settings-badge" data-tone="ok">PATH 已就绪</span>
                      </Show>
                      <Show when={isOpen()}>
                        <span class="aw-settings-badge" data-tone="danger" data-testid={`harness-circuit-badge-${item.harnessId}`}>
                          风控熔断已开启
                        </span>
                      </Show>
                    </div>
                    <div class="aw-settings-desc aw-mono-code" data-testid={`harness-detected-${item.harnessId}`}>
                      {item.detectedProgram
                        ? `PATH 自动识别：${item.detectedProgram}`
                        : "未在环境变量 PATH 中检测到官方 CLI"}
                    </div>
                  </div>
                </div>

                <div class="aw-settings-actions">
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid={`harness-toggle-${item.harnessId}`}
                    disabled={props.busy}
                    onClick={() => void handleToggleEnabled(item)}
                  >
                    {item.enabled ? "停用" : "启用"}
                  </button>
                  <button
                    type="button"
                    class="aw-settings-btn"
                    data-testid={`harness-expand-${item.harnessId}`}
                    onClick={() =>
                      setExpandedHarnessId((cur) =>
                        cur === item.harnessId ? null : item.harnessId,
                      )
                    }
                  >
                    <span>配置路径</span>
                    <Icon name={isExpanded() ? "chevron-up" : "chevron-down"} size={13} />
                  </button>
                </div>
              </div>

              {/* 未检测到二进制时展示只读官方终端安装指引 */}
              <Show when={!item.detectedProgram}>
                <div class="aw-settings-card-sub" data-testid={`harness-install-guide-${item.harnessId}`}>
                  <div class="aw-settings-row">
                    <span class="aw-settings-desc">只读官方终端安装指引（请在系统终端执行）：</span>
                    <button
                      type="button"
                      class="aw-settings-btn"
                      data-testid={`harness-copy-install-${item.harnessId}`}
                      onClick={() => void handleCopyCommand(item.harnessId, hint().command)}
                    >
                      <Icon name="copy" size={12} />
                      <span>{copiedCmdId() === item.harnessId ? "已复制" : "复制命令"}</span>
                    </button>
                  </div>
                  <code class="aw-settings-code-box">{hint().command}</code>
                </div>
              </Show>

              {/* 开启远程网关时在 Antigravity 行展示单租户合规提醒 */}
              <Show when={showAgyAdvisory()}>
                <div
                  class="aw-settings-alert"
                  data-tone="warn"
                  data-testid="agy-single-tenant-advisory"
                >
                  单租户合规提醒：开启本机远程网关后，Antigravity (agy) 仅限本人单租户远程操作，请勿作为多用户代理或共享托管服务对外提供。
                </div>
              </Show>

              {/* 仅当启用驱动 circuitState === "open" 时在行内展示熔断重置 */}
              <Show when={isOpen()}>
                <div
                  class="aw-settings-alert"
                  data-tone="danger"
                  data-testid={`harness-inline-circuit-${item.harnessId}`}
                >
                  <div class="aw-settings-row">
                    <span>
                      风控熔断阻断中（原因：<span class="aw-mono-code">{item.circuitReason}</span>）。
                      {item.circuitDetail ?? "请在确认宿主机 CLI 登录与额度正常后手动重置。"}
                    </span>
                    <button
                      type="button"
                      class="aw-settings-btn aw-settings-btn-danger"
                      data-testid={`harness-inline-reset-${item.harnessId}`}
                      disabled={props.resettingHarnessId === item.harnessId}
                      onClick={() => void props.onResetCircuit(item.harnessId)}
                    >
                      {props.resettingHarnessId === item.harnessId
                        ? "重置中..."
                        : "手动重置熔断"}
                    </button>
                  </div>
                </div>
              </Show>

              {/* 展开区仅保留 customProgram 配置与 .cmd/.bat 防护 */}
              <Show when={isExpanded()}>
                <div class="aw-settings-card-sub" data-testid={`harness-config-panel-${item.harnessId}`}>
                  <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                    <span>自定义原生可执行文件路径（customProgram，留空则自动使用 PATH）</span>
                    <input
                      type="text"
                      class="aw-settings-input aw-settings-input-mono"
                      placeholder="例如 C:\tools\codex.exe 或 /usr/local/bin/agy"
                      data-testid={`harness-custom-program-${item.harnessId}`}
                      value={getDraftProgram(item)}
                      onInput={(e) => setDraftProgram(item.harnessId, e.currentTarget.value)}
                    />
                  </label>
                  <Show when={pathErr()}>
                    {(err) => (
                      <div
                        class="aw-settings-alert"
                        data-tone="danger"
                        data-testid={`harness-program-error-${item.harnessId}`}
                      >
                        {err()}
                      </div>
                    )}
                  </Show>
                  <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                    <button
                      type="button"
                      class="aw-settings-btn aw-settings-btn-primary"
                      data-testid={`harness-save-program-${item.harnessId}`}
                      disabled={props.busy || pathErr() !== null}
                      onClick={() => void handleSaveProgram(item)}
                    >
                      保存驱动配置
                    </button>
                  </div>
                </div>
              </Show>
            </div>
          );
        }}
      </For>
    </div>
  );
}
