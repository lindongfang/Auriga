/**
 * 设置 → Harness 标签页（驱动独立配置）：
 * 1) 驱动名称与单色图标；
 * 2) 启用/停用开关；
 * 3) 环境变量 `PATH` 自动识别状态（未检测到时提供只读官方终端安装命令复制框，严禁内置安装/更新按钮或自定义凭证输入）；
 * 4) 自定义原生可执行路径 `customProgram` 覆写（内联拦截 Windows `.cmd` / `.bat` 与控制字符）；
 * 5) 按该驱动真实声明的 `capabilities.permissionModes` 独立配置默认权限模式（无可用档位时不展示）。
 */

import { For, Show, createEffect, createSignal, untrack } from "solid-js";
import type { HarnessRuntimeConfigItem } from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import {
  resolveOfficialHarnessInstallHint,
  validateCustomProgramPath,
  validateHarnessDefaultPermissionMode,
} from "./settings-helpers.js";

export interface HarnessesTabProps {
  readonly harnesses: readonly HarnessRuntimeConfigItem[];
  readonly busy: boolean;
  readonly focusHarnessId?: string | null | undefined;
  readonly onUpdateHarnessConfig: (input: {
    readonly harnessId: string;
    readonly enabled: boolean;
    readonly customProgram: string | null;
    readonly defaultPermissionMode: string | null;
  }) => Promise<void>;
}

export function HarnessesTab(props: HarnessesTabProps) {
  const [expandedHarnessId, setExpandedHarnessId] = createSignal<string | null>(
    untrack(() => props.focusHarnessId ?? "codex"),
  );
  const [programDrafts, setProgramDrafts] = createSignal<Record<string, string>>({});
  const [programErrors, setProgramErrors] = createSignal<Record<string, string | null>>({});
  const [permissionDrafts, setPermissionDrafts] = createSignal<Record<string, string | null>>({});
  const [copiedCmdId, setCopiedCmdId] = createSignal<string | null>(null);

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

  const getDraftPermissionMode = (item: HarnessRuntimeConfigItem): string | null => {
    const modes = item.capabilities.permissionModes;
    if (modes.length === 0) {
      return null;
    }
    const map = permissionDrafts();
    if (Object.prototype.hasOwnProperty.call(map, item.harnessId)) {
      const draft = map[item.harnessId] ?? null;
      if (draft === null || modes.some((m) => m.id === draft)) {
        return draft;
      }
    }
    const persisted = item.defaultPermissionMode ?? null;
    return persisted && modes.some((m) => m.id === persisted) ? persisted : null;
  };

  const setDraftPermissionMode = (harnessId: string, modeId: string | null) => {
    setPermissionDrafts((prev) => ({ ...prev, [harnessId]: modeId }));
  };

  const resolveSafePersistedPermissionMode = (item: HarnessRuntimeConfigItem): string | null => {
    const check = validateHarnessDefaultPermissionMode(
      item.defaultPermissionMode ?? null,
      item.capabilities,
    );
    return check.ok ? check.defaultPermissionMode : null;
  };

  const handleSaveProgram = async (item: HarnessRuntimeConfigItem) => {
    const raw = getDraftProgram(item);
    const check = validateCustomProgramPath(raw);
    if (!check.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: check.message }));
      return;
    }
    const permCheck = validateHarnessDefaultPermissionMode(
      getDraftPermissionMode(item),
      item.capabilities,
    );
    if (!permCheck.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: permCheck.message }));
      return;
    }
    setProgramErrors((prev) => ({ ...prev, [item.harnessId]: null }));
    await props.onUpdateHarnessConfig({
      harnessId: item.harnessId,
      enabled: item.enabled,
      customProgram: check.customProgram,
      defaultPermissionMode: permCheck.defaultPermissionMode,
    });
    setProgramDrafts((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, item.harnessId)) {
        return prev;
      }
      const next = { ...prev };
      delete next[item.harnessId];
      return next;
    });
    setPermissionDrafts((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, item.harnessId)) {
        return prev;
      }
      const next = { ...prev };
      delete next[item.harnessId];
      return next;
    });
  };

  const handleToggleEnabled = async (item: HarnessRuntimeConfigItem) => {
    const raw = getDraftProgram(item);
    const check = validateCustomProgramPath(raw);
    const safeCustom = check.ok ? check.customProgram : item.customProgram ?? null;
    const draftPermCheck = validateHarnessDefaultPermissionMode(
      getDraftPermissionMode(item),
      item.capabilities,
    );
    const safePerm = draftPermCheck.ok
      ? draftPermCheck.defaultPermissionMode
      : resolveSafePersistedPermissionMode(item);
    await props.onUpdateHarnessConfig({
      harnessId: item.harnessId,
      enabled: !item.enabled,
      customProgram: safeCustom,
      defaultPermissionMode: safePerm,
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
        <h3 class="aw-settings-h3">Harness 驱动</h3>
        <p class="aw-settings-desc">
          宿主直接复用本机官方 CLI 登录态，仅提供可执行路径探测与只读终端指引，不内置自动安装或凭证代理。
        </p>
      </div>

      <For each={props.harnesses}>
        {(item) => {
          const hint = () => resolveOfficialHarnessInstallHint(item.harnessId);
          const isExpanded = () => expandedHarnessId() === item.harnessId;
          const pathErr = () => programErrors()[item.harnessId] ?? null;
          const permissionModes = () => item.capabilities.permissionModes;
          const draftPerm = () => getDraftPermissionMode(item);
          const persistedPermMode = () => {
            const pid = item.defaultPermissionMode?.trim();
            if (!pid) return null;
            return permissionModes().find((m) => m.id === pid) ?? null;
          };
          const driverDefaultMode = () => {
            const did = item.capabilities.defaultPermissionMode?.trim();
            if (!did) return null;
            return permissionModes().find((m) => m.id === did) ?? null;
          };

          return (
            <div class="aw-settings-card" data-testid={`harness-card-${item.harnessId}`}>
              <div class="aw-settings-row">
                <div style={{ display: "flex", "align-items": "center", gap: "10px", "min-width": "0" }}>
                  <DriverIcon providerId={item.harnessId} size={18} />
                  <div style={{ "min-width": "0" }}>
                    <div style={{ display: "flex", "align-items": "center", gap: "6px", "flex-wrap": "wrap" }}>
                      <strong class="aw-settings-card-title">{hint().displayName}</strong>
                      <span class="aw-settings-badge" data-tone={item.enabled ? "ok" : undefined}>
                        {item.enabled ? "已启用" : "已停用"}
                      </span>
                      <Show
                        when={item.detectedProgram}
                        fallback={<span class="aw-settings-badge" data-tone="warn">未检测到 PATH</span>}
                      >
                        <span class="aw-settings-badge" data-tone="ok">PATH 已就绪</span>
                      </Show>
                      <Show when={persistedPermMode()}>
                        {(mode) => (
                          <span
                            class="aw-settings-badge"
                            data-tone={mode().dangerous ? "warn" : undefined}
                            data-testid={`harness-default-perm-badge-${item.harnessId}`}
                          >
                            默认权限：{mode().label}
                          </span>
                        )}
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
                    <span>{isExpanded() ? "收起配置" : "展开配置"}</span>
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

              {/* 展开区：自定义二进制路径与按驱动真实能力的默认权限模式配置 */}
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
                  <Show when={permissionModes().length > 0}>
                    <div
                      style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}
                      data-testid={`harness-permission-section-${item.harnessId}`}
                    >
                      <span>新建会话默认权限模式（按该驱动实际支持档位独立配置）</span>
                      <div class="aw-settings-grid-2">
                        <button
                          type="button"
                          class="aw-settings-choice-card"
                          data-active={draftPerm() === null ? "true" : "false"}
                          data-testid={`harness-permission-option-${item.harnessId}-default`}
                          disabled={props.busy}
                          onClick={() => setDraftPermissionMode(item.harnessId, null)}
                        >
                          <div class="aw-settings-row" style={{ width: "100%" }}>
                            <strong>跟随驱动默认</strong>
                            <span class="aw-mono-code aw-settings-desc">
                              {driverDefaultMode()?.label ??
                                item.capabilities.defaultPermissionMode ??
                                "auto"}
                            </span>
                          </div>
                          <span class="aw-settings-desc">
                            未指定覆写，新建会话时自动采用该驱动自身默认权限档位
                          </span>
                        </button>
                        <For each={permissionModes()}>
                          {(mode) => (
                            <button
                              type="button"
                              class="aw-settings-choice-card"
                              data-active={draftPerm() === mode.id ? "true" : "false"}
                              data-testid={`harness-permission-option-${item.harnessId}-${mode.id}`}
                              disabled={props.busy}
                              onClick={() => setDraftPermissionMode(item.harnessId, mode.id)}
                            >
                              <div class="aw-settings-row" style={{ width: "100%" }}>
                                <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
                                  <strong>{mode.label}</strong>
                                  <Show when={mode.dangerous}>
                                    <span class="aw-settings-badge" data-tone="warn">
                                      高危
                                    </span>
                                  </Show>
                                </div>
                                <span class="aw-mono-code aw-settings-desc">{mode.id}</span>
                              </div>
                              <Show when={mode.description}>
                                {(desc) => <span class="aw-settings-desc">{desc()}</span>}
                              </Show>
                            </button>
                          )}
                        </For>
                      </div>
                    </div>
                  </Show>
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
