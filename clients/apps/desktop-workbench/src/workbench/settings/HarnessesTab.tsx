/**
 * 设置 → Harness 标签页（按需集成、路径与环境重载管理）：
 * 1) 驱动名称与单色图标（支持按需目录添加与声明式自定义驱动接入/移除）；
 * 2) 本机专属「重载环境并平滑重启」按钮（多节点切换至远程节点时自动隐藏并提示仅支持本机重载）；
 * 3) 启用/停用开关；
 * 4) 环境变量与 PATH 自动识别状态（未检测到时提供只读官方终端安装命令复制框，严禁内置安装/更新按钮或自定义凭证输入）；
 * 5) 自定义原生可执行路径与启动参数覆写（内联拦截 Windows `.cmd` / `.bat` 与控制字符）；
 * 6) 按该驱动真实声明的 `capabilities.permissionModes` 独立配置默认权限模式（无可用档位时不展示）。
 */

import { For, Show, createEffect, createMemo, createSignal, untrack } from "solid-js";
import type {
  AccessScope,
  HarnessCatalogEntry,
  HarnessReloadEnvResult,
  HarnessRuntimeConfigItem,
} from "@auriga/contract-client";
import { DriverIcon, Icon } from "../../components/ui/Icon.js";
import { selectFirstEnabledHarnessId } from "../../components/harness-presentation.js";
import type { SettingsEnvironmentNode } from "./EnvironmentsTab.js";
import {
  type HarnessConfigUpdateInput,
  buildHarnessToggleUpdatePayload,
  formatHarnessReloadSummary,
  parseCustomArgsInput,
  resolveEffectivePermissionModeForHarness,
  resolveHarnessEnvReloadPolicy,
  resolveHarnessesTabActivePermissionMode,
  resolveHarnessesTabSubmittedPermissionMode,
  resolveOfficialHarnessInstallHint,
  validateCustomProgramPath,
  validateDeclarativeHarnessId,
  validateHarnessDefaultPermissionMode,
} from "./settings-helpers.js";

export type { HarnessConfigUpdateInput } from "./settings-helpers.js";

export interface HarnessesTabProps {
  readonly harnesses: readonly HarnessRuntimeConfigItem[];
  readonly availableCatalog?: readonly HarnessCatalogEntry[] | undefined;
  readonly grantedScope?: AccessScope | undefined;
  readonly nodes?: readonly SettingsEnvironmentNode[] | undefined;
  readonly activeHarnessNodeId?: string | undefined;
  readonly onSelectHarnessNode?: ((nodeId: string) => void) | undefined;
  readonly targetNodeKind?: "local" | "remote" | undefined;
  readonly busy: boolean;
  readonly reloadEnvBusy?: boolean | undefined;
  readonly reloadEnvResult?: HarnessReloadEnvResult | null | undefined;
  readonly reloadEnvError?: string | null | undefined;
  readonly focusHarnessId?: string | null | undefined;
  readonly onUpdateHarnessConfig: (input: HarnessConfigUpdateInput) => Promise<void>;
  readonly onRemoveHarnessConfig?: ((harnessId: string) => Promise<void>) | undefined;
  readonly onReloadHarnessEnv?: (() => Promise<void>) | undefined;
}

export function HarnessesTab(props: HarnessesTabProps) {
  const [expandedHarnessId, setExpandedHarnessId] = createSignal<string | null>(
    untrack(
      () =>
        props.focusHarnessId ??
        (selectFirstEnabledHarnessId(props.harnesses) || props.harnesses[0]?.harnessId || null),
    ),
  );
  const [programDrafts, setProgramDrafts] = createSignal<Record<string, string>>({});
  const [argsDrafts, setArgsDrafts] = createSignal<Record<string, string>>({});
  const [programErrors, setProgramErrors] = createSignal<Record<string, string | null>>({});
  const [permissionDrafts, setPermissionDrafts] = createSignal<Record<string, string>>({});
  const [copiedCmdId, setCopiedCmdId] = createSignal<string | null>(null);

  const [addCustomOpen, setAddCustomOpen] = createSignal(false);
  const [customIdDraft, setCustomIdDraft] = createSignal("");
  const [customNameDraft, setCustomNameDraft] = createSignal("");
  const [customProgramDraft, setCustomProgramDraft] = createSignal("");
  const [customArgsDraft, setCustomArgsDraft] = createSignal("");
  const [customAddError, setCustomAddError] = createSignal<string | null>(null);

  createEffect(() => {
    if (props.focusHarnessId) {
      setExpandedHarnessId(props.focusHarnessId);
    }
  });

  const connectedNodes = createMemo(() =>
    (props.nodes ?? []).filter((n) => n.connected && n.grantedScope !== "remote_notifier"),
  );

  const currentNode = createMemo<SettingsEnvironmentNode | null>(() => {
    const list = connectedNodes();
    if (list.length === 0) return null;
    if (props.activeHarnessNodeId) {
      const matched = list.find((n) => n.nodeId === props.activeHarnessNodeId);
      if (matched) return matched;
    }
    return list.find((n) => n.kind === "local") ?? list[0] ?? null;
  });

  const effectiveTargetNodeKind = createMemo<"local" | "remote">(() => {
    if (props.targetNodeKind) {
      return props.targetNodeKind;
    }
    return currentNode()?.kind ?? "local";
  });

  const reloadPolicy = createMemo(() =>
    resolveHarnessEnvReloadPolicy({
      grantedScope: props.grantedScope ?? "local_owner",
      targetNodeKind: effectiveTargetNodeKind(),
    }),
  );

  const isLocalEditable = () => reloadPolicy().allowed;

  const unintegratedCatalog = createMemo(() =>
    (props.availableCatalog ?? []).filter((entry) => !entry.integrated),
  );

  const getDraftProgram = (item: HarnessRuntimeConfigItem): string => {
    const map = programDrafts();
    if (Object.prototype.hasOwnProperty.call(map, item.harnessId)) {
      return map[item.harnessId] ?? "";
    }
    return item.customProgram ?? "";
  };

  const getDraftArgs = (item: HarnessRuntimeConfigItem): string => {
    const map = argsDrafts();
    if (Object.prototype.hasOwnProperty.call(map, item.harnessId)) {
      return map[item.harnessId] ?? "";
    }
    return (item.customArgs ?? []).join(" ");
  };

  const setDraftProgram = (harnessId: string, value: string) => {
    setProgramDrafts((prev) => ({ ...prev, [harnessId]: value }));
    const check = validateCustomProgramPath(value);
    setProgramErrors((prev) => ({
      ...prev,
      [harnessId]: check.ok ? null : check.message,
    }));
  };

  const setDraftArgs = (harnessId: string, value: string) => {
    setArgsDrafts((prev) => ({ ...prev, [harnessId]: value }));
    const check = parseCustomArgsInput(value);
    setProgramErrors((prev) => ({
      ...prev,
      [harnessId]: check.ok ? null : check.message,
    }));
  };

  const getActivePermissionMode = (item: HarnessRuntimeConfigItem): string | null => {
    const map = permissionDrafts();
    const hasDraft = Object.prototype.hasOwnProperty.call(map, item.harnessId);
    return resolveHarnessesTabActivePermissionMode(
      item,
      hasDraft,
      hasDraft ? map[item.harnessId] : null,
    );
  };

  const getSubmittedPermissionMode = (item: HarnessRuntimeConfigItem): string | null => {
    const map = permissionDrafts();
    const hasDraft = Object.prototype.hasOwnProperty.call(map, item.harnessId);
    return resolveHarnessesTabSubmittedPermissionMode(
      item,
      hasDraft,
      hasDraft ? map[item.harnessId] : null,
    );
  };

  const setDraftPermissionMode = (harnessId: string, modeId: string) => {
    setPermissionDrafts((prev) => ({ ...prev, [harnessId]: modeId }));
  };

  const handleSaveProgram = async (item: HarnessRuntimeConfigItem) => {
    if (!isLocalEditable()) return;
    const raw = getDraftProgram(item);
    const check = validateCustomProgramPath(raw);
    if (!check.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: check.message }));
      return;
    }
    const permCheck = validateHarnessDefaultPermissionMode(
      getSubmittedPermissionMode(item),
      item.capabilities,
    );
    if (!permCheck.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: permCheck.message }));
      return;
    }
    const hasArgsDraft = Object.prototype.hasOwnProperty.call(argsDrafts(), item.harnessId);
    const argsCheck = hasArgsDraft
      ? parseCustomArgsInput(argsDrafts()[item.harnessId] ?? "")
      : null;
    if (argsCheck && !argsCheck.ok) {
      setProgramErrors((prev) => ({ ...prev, [item.harnessId]: argsCheck.message }));
      return;
    }
    setProgramErrors((prev) => ({ ...prev, [item.harnessId]: null }));

    const basePayload: HarnessConfigUpdateInput = {
      harnessId: item.harnessId,
      enabled: item.enabled,
      customProgram: check.customProgram,
      defaultPermissionMode: permCheck.defaultPermissionMode,
      ...(argsCheck && argsCheck.ok ? { customArgs: [...argsCheck.args] } : {}),
    };
    await props.onUpdateHarnessConfig(basePayload);
    setProgramDrafts((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, item.harnessId)) {
        return prev;
      }
      const next = { ...prev };
      delete next[item.harnessId];
      return next;
    });
    setArgsDrafts((prev) => {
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
    if (!isLocalEditable()) return;
    await props.onUpdateHarnessConfig(buildHarnessToggleUpdatePayload(item));
  };

  const handleAddCatalogEntry = async (entry: HarnessCatalogEntry) => {
    if (!isLocalEditable()) return;
    await props.onUpdateHarnessConfig({
      harnessId: entry.harnessId,
      enabled: true,
      customProgram: null,
      defaultPermissionMode: null,
      displayName: entry.displayName,
      customArgs: entry.defaultArgs ? [...entry.defaultArgs] : [],
      source: entry.driverTrack === "native" ? "builtin_plugin" : "declarative_acp",
    });
  };

  const handleAddCustomHarness = async (e: SubmitEvent) => {
    e.preventDefault();
    if (!isLocalEditable() || props.busy) return;
    const existingIds = [
      ...props.harnesses.map((h) => h.harnessId),
      ...(props.availableCatalog ?? []).map((c) => c.harnessId),
    ];
    const idCheck = validateDeclarativeHarnessId(customIdDraft(), existingIds);
    if (!idCheck.ok) {
      setCustomAddError(idCheck.message);
      return;
    }
    const programCheck = validateCustomProgramPath(customProgramDraft());
    if (!programCheck.ok) {
      setCustomAddError(programCheck.message);
      return;
    }
    const argsCheck = parseCustomArgsInput(customArgsDraft());
    if (!argsCheck.ok) {
      setCustomAddError(argsCheck.message);
      return;
    }
    const displayName = customNameDraft().trim() || idCheck.harnessId;
    setCustomAddError(null);
    await props.onUpdateHarnessConfig({
      harnessId: idCheck.harnessId,
      enabled: true,
      customProgram: programCheck.customProgram,
      defaultPermissionMode: null,
      displayName,
      customArgs: [...argsCheck.args],
      source: "declarative_acp",
    });
    setCustomIdDraft("");
    setCustomNameDraft("");
    setCustomProgramDraft("");
    setCustomArgsDraft("");
    setAddCustomOpen(false);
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
      <div class="aw-settings-section-head">
        <div>
          <h3 class="aw-settings-h3">Harness 驱动</h3>
          <p class="aw-settings-desc">
            按本机环境按需接入受管驱动并复用官方 CLI 登录态，仅提供可执行路径探测与只读终端指引。
          </p>
        </div>

        <Show when={reloadPolicy().allowed && props.onReloadHarnessEnv}>
          <button
            type="button"
            class="aw-settings-btn"
            data-testid="harness-reload-env-btn"
            disabled={props.busy || Boolean(props.reloadEnvBusy)}
            onClick={() => void props.onReloadHarnessEnv?.()}
          >
            <Icon name="refresh-cw" size={13} />
            <span>{props.reloadEnvBusy ? "正在重载环境…" : "重载环境并平滑重启"}</span>
          </button>
        </Show>
      </div>

      {/* 多节点查看切换栏（切换至远端节点时自动隐藏本机专属环境重载按钮） */}
      <Show when={connectedNodes().length > 1 && props.onSelectHarnessNode}>
        <div class="aw-settings-actions" data-testid="harness-node-switcher">
          <span class="aw-settings-desc">目标节点：</span>
          <For each={connectedNodes()}>
            {(node) => (
              <button
                type="button"
                class="aw-settings-btn"
                data-active={currentNode()?.nodeId === node.nodeId ? "true" : "false"}
                data-testid={`harness-node-tab-${node.nodeId}`}
                onClick={() => props.onSelectHarnessNode?.(node.nodeId)}
              >
                {node.label}
              </button>
            )}
          </For>
        </div>
      </Show>

      {/* 远端节点保护提示：绝不渲染会触发 Unauthorized 的环境重载按钮 */}
      <Show when={!reloadPolicy().allowed}>
        <div
          class="aw-settings-alert"
          data-tone="info"
          data-testid="harness-reload-env-remote-notice"
        >
          <span>{reloadPolicy().reason ?? "仅支持在本机节点重载环境"}</span>
        </div>
      </Show>

      {/* 本机环境重载反馈 */}
      <Show when={reloadPolicy().allowed && props.reloadEnvResult}>
        {(res) => (
          <div
            class="aw-settings-alert"
            data-tone="ok"
            data-testid="harness-reload-env-result"
          >
            <span>{formatHarnessReloadSummary(res())}</span>
          </div>
        )}
      </Show>

      <Show when={reloadPolicy().allowed && props.reloadEnvError}>
        {(err) => (
          <div
            class="aw-settings-alert"
            data-tone="danger"
            data-testid="harness-reload-env-error"
          >
            <span>{err()}</span>
          </div>
        )}
      </Show>

      <Show
        when={props.harnesses.length > 0}
        fallback={
          <div class="aw-settings-card-sub" data-testid="harness-empty-state">
            <span class="aw-settings-desc">
              当前节点暂无已接入的 Harness 驱动，可在下方按需添加。
            </span>
          </div>
        }
      >
        <For each={props.harnesses}>
          {(item) => {
            const hint = () => resolveOfficialHarnessInstallHint(item.harnessId);
            const displayTitle = () => item.displayName?.trim() || hint().displayName;
            const isExpanded = () => expandedHarnessId() === item.harnessId;
            const pathErr = () => programErrors()[item.harnessId] ?? null;
            const permissionModes = () => item.capabilities.permissionModes;
            const activePerm = () => getActivePermissionMode(item);
            const showArgsField = () =>
              item.source === "declarative_acp" || (item.customArgs?.length ?? 0) > 0;
            const effectivePermMode = () => {
              const eid = resolveEffectivePermissionModeForHarness(
                item.defaultPermissionMode,
                item.capabilities,
              );
              if (!eid) return null;
              return permissionModes().find((m) => m.id === eid) ?? null;
            };

            return (
              <div class="aw-settings-card" data-testid={`harness-card-${item.harnessId}`}>
                <div class="aw-settings-row">
                  <div style={{ display: "flex", "align-items": "center", gap: "10px", "min-width": "0" }}>
                    <DriverIcon providerId={item.harnessId} size={18} />
                    <div style={{ "min-width": "0" }}>
                      <div style={{ display: "flex", "align-items": "center", gap: "6px", "flex-wrap": "wrap" }}>
                        <strong class="aw-settings-card-title">{displayTitle()}</strong>
                        <span class="aw-settings-badge" data-tone={item.enabled ? "ok" : undefined}>
                          {item.enabled ? "已启用" : "已停用"}
                        </span>
                        <Show when={item.source === "declarative_acp"}>
                          <span class="aw-settings-badge">自定义接入</span>
                        </Show>
                        <Show
                          when={item.detectedProgram}
                          fallback={<span class="aw-settings-badge" data-tone="warn">未检测到 PATH</span>}
                        >
                          <span class="aw-settings-badge" data-tone="ok">PATH 已就绪</span>
                        </Show>
                        <Show when={effectivePermMode()}>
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
                          : effectiveTargetNodeKind() === "remote"
                            ? "远端节点路径已按安全策略脱敏隐藏"
                            : "未在环境变量 PATH 中检测到官方 CLI"}
                      </div>
                    </div>
                  </div>

                  <div class="aw-settings-actions">
                    <Show when={isLocalEditable()}>
                      <button
                        type="button"
                        class="aw-settings-btn"
                        data-testid={`harness-toggle-${item.harnessId}`}
                        disabled={props.busy}
                        onClick={() => void handleToggleEnabled(item)}
                      >
                        {item.enabled ? "停用" : "启用"}
                      </button>
                    </Show>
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

                {/* 未检测到二进制时展示只读官方终端安装指引（仅本机视图，避免误导远端脱敏空路径） */}
                <Show when={isLocalEditable() && !item.detectedProgram && item.source !== "declarative_acp"}>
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

                {/* 展开区：自定义可执行路径、启动参数与按驱动真实能力的默认权限模式配置 */}
                <Show when={isExpanded()}>
                  <div class="aw-settings-card-sub" data-testid={`harness-config-panel-${item.harnessId}`}>
                    <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                      <span>自定义可执行文件路径（留空则自动使用系统 PATH）</span>
                      <input
                        type="text"
                        class="aw-settings-input aw-settings-input-mono"
                        placeholder="例如 C:\tools\agent.exe 或 /usr/local/bin/agent"
                        data-testid={`harness-custom-program-${item.harnessId}`}
                        disabled={!isLocalEditable() || props.busy}
                        value={getDraftProgram(item)}
                        onInput={(e) => setDraftProgram(item.harnessId, e.currentTarget.value)}
                      />
                    </label>

                    <Show when={showArgsField()}>
                      <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                        <span>启动参数（空格分隔）</span>
                        <input
                          type="text"
                          class="aw-settings-input aw-settings-input-mono"
                          placeholder="例如 --stdio"
                          data-testid={`harness-custom-args-${item.harnessId}`}
                          disabled={!isLocalEditable() || props.busy}
                          value={getDraftArgs(item)}
                          onInput={(e) => setDraftArgs(item.harnessId, e.currentTarget.value)}
                        />
                      </label>
                    </Show>

                    <Show when={permissionModes().length > 0}>
                      <div
                        style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}
                        data-testid={`harness-permission-section-${item.harnessId}`}
                      >
                        <span>新建会话默认权限模式（按该驱动原生支持档位独立配置）</span>
                        <div class="aw-settings-grid-2">
                          <For each={permissionModes()}>
                            {(mode) => (
                              <button
                                type="button"
                                class="aw-settings-choice-card"
                                data-active={activePerm() === mode.id ? "true" : "false"}
                                data-testid={`harness-permission-option-${item.harnessId}-${mode.id}`}
                                disabled={!isLocalEditable() || props.busy}
                                onClick={() => setDraftPermissionMode(item.harnessId, mode.id)}
                              >
                                <div class="aw-settings-row" style={{ width: "100%" }}>
                                  <div style={{ display: "flex", "align-items": "center", gap: "6px" }}>
                                    <strong class={mode.label === mode.id ? "aw-mono-code" : undefined}>
                                      {mode.label}
                                    </strong>
                                    <Show when={mode.dangerous}>
                                      <span class="aw-settings-badge" data-tone="warn">
                                        高危
                                      </span>
                                    </Show>
                                  </div>
                                  <Show when={mode.label !== mode.id}>
                                    <span class="aw-mono-code aw-settings-desc">{mode.id}</span>
                                  </Show>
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
                    <Show when={isLocalEditable()}>
                      <div class="aw-settings-actions" style={{ "justify-content": "space-between" }}>
                        <div>
                          <Show when={item.removable === true && props.onRemoveHarnessConfig}>
                            <button
                              type="button"
                              class="aw-settings-btn aw-settings-btn-danger"
                              data-testid={`harness-remove-${item.harnessId}`}
                              disabled={props.busy}
                              onClick={() => void props.onRemoveHarnessConfig?.(item.harnessId)}
                            >
                              <Icon name="trash-2" size={12} />
                              <span>移除集成</span>
                            </button>
                          </Show>
                        </div>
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
                    </Show>
                  </div>
                </Show>
              </div>
            );
          }}
        </For>
      </Show>

      {/* 按需添加集成目录与声明式自定义驱动（仅本机管理员展示） */}
      <Show when={isLocalEditable()}>
        <Show when={unintegratedCatalog().length > 0}>
          <div class="aw-settings-card" data-testid="harness-catalog-section">
            <div class="aw-settings-row">
              <div>
                <strong class="aw-settings-card-title">按需接入驱动目录</strong>
                <p class="aw-settings-desc">仅按需要添加到当前工作台，不预设强行接入未安装工具。</p>
              </div>
            </div>
            <div style={{ display: "flex", "flex-direction": "column", gap: "8px" }}>
              <For each={unintegratedCatalog()}>
                {(entry) => (
                  <div
                    class="aw-settings-card-sub"
                    data-testid={`harness-catalog-entry-${entry.harnessId}`}
                  >
                    <div class="aw-settings-row">
                      <div style={{ display: "flex", "align-items": "center", gap: "8px", "min-width": "0" }}>
                        <DriverIcon providerId={entry.harnessId} size={16} />
                        <strong class="aw-settings-card-title">{entry.displayName}</strong>
                        <span
                          class="aw-settings-badge"
                          data-tone={entry.installed ? "ok" : undefined}
                        >
                          {entry.installed ? "本机已检测到" : "未检测到"}
                        </span>
                      </div>
                      <button
                        type="button"
                        class="aw-settings-btn"
                        data-testid={`harness-catalog-add-${entry.harnessId}`}
                        disabled={props.busy}
                        onClick={() => void handleAddCatalogEntry(entry)}
                      >
                        <Icon name="plus" size={12} />
                        <span>添加集成</span>
                      </button>
                    </div>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>

        <div class="aw-settings-card" data-testid="harness-custom-integration-card">
          <div class="aw-settings-row">
            <div>
              <strong class="aw-settings-card-title">自定义标准驱动接入</strong>
              <p class="aw-settings-desc">按需接入本地支持标准通信协议的终端代理。</p>
            </div>
            <button
              type="button"
              class="aw-settings-btn"
              data-testid="harness-add-custom-toggle"
              aria-expanded={addCustomOpen()}
              onClick={() => {
                setAddCustomOpen((v) => !v);
                setCustomAddError(null);
              }}
            >
              <Icon name={addCustomOpen() ? "chevron-up" : "plus"} size={12} />
              <span>{addCustomOpen() ? "收起表单" : "添加自定义驱动"}</span>
            </button>
          </div>

          <Show when={addCustomOpen()}>
            <form
              class="aw-settings-card-sub"
              data-testid="harness-add-custom-form"
              onSubmit={(e) => void handleAddCustomHarness(e)}
            >
              <div class="aw-settings-grid-2">
                <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                  <span>驱动标识</span>
                  <input
                    type="text"
                    class="aw-settings-input aw-settings-input-mono"
                    placeholder="例如 my-agent"
                    data-testid="harness-add-id-input"
                    value={customIdDraft()}
                    onInput={(e) => {
                      setCustomIdDraft(e.currentTarget.value);
                      setCustomAddError(null);
                    }}
                  />
                </label>
                <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                  <span>显示名称（可选）</span>
                  <input
                    type="text"
                    class="aw-settings-input"
                    placeholder="例如 My Agent"
                    data-testid="harness-add-name-input"
                    value={customNameDraft()}
                    onInput={(e) => setCustomNameDraft(e.currentTarget.value)}
                  />
                </label>
              </div>

              <div class="aw-settings-grid-2">
                <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                  <span>可执行文件路径（可选）</span>
                  <input
                    type="text"
                    class="aw-settings-input aw-settings-input-mono"
                    placeholder="留空则从 PATH 查找同名程序"
                    data-testid="harness-add-program-input"
                    value={customProgramDraft()}
                    onInput={(e) => {
                      setCustomProgramDraft(e.currentTarget.value);
                      setCustomAddError(null);
                    }}
                  />
                </label>
                <label style={{ display: "flex", "flex-direction": "column", gap: "6px", "font-size": "12px" }}>
                  <span>启动参数（空格分隔，可选）</span>
                  <input
                    type="text"
                    class="aw-settings-input aw-settings-input-mono"
                    placeholder="例如 --acp --stdio"
                    data-testid="harness-add-args-input"
                    value={customArgsDraft()}
                    onInput={(e) => {
                      setCustomArgsDraft(e.currentTarget.value);
                      setCustomAddError(null);
                    }}
                  />
                </label>
              </div>

              <Show when={customAddError()}>
                {(err) => (
                  <div
                    class="aw-settings-alert"
                    data-tone="danger"
                    data-testid="harness-add-custom-error"
                  >
                    {err()}
                  </div>
                )}
              </Show>

              <div class="aw-settings-actions" style={{ "justify-content": "flex-end" }}>
                <button
                  type="submit"
                  class="aw-settings-btn aw-settings-btn-primary"
                  data-testid="harness-add-submit-btn"
                  disabled={props.busy}
                >
                  确认添加
                </button>
              </div>
            </form>
          </Show>
        </div>
      </Show>
    </div>
  );
}
