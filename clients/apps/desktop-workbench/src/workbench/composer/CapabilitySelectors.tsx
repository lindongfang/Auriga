/**
 * 由 `HarnessCapabilities` 权威驱动的三类受控 `@kobalte/core/select` 选择器：
 * 1. 模型选择器（`capabilities.models.length > 0`）
 * 2. 推理强度选择器（`capabilities.supportsEffort && capabilities.supportedEfforts.length > 0`）
 * 3. 权限模式选择器（`capabilities.permissionModes.length > 0`，`dangerous: true` 显式警示）
 *
 * 严格零原生 `<select>`、零硬编码 CLI 标志。
 */

import { Select } from "@kobalte/core/select";
import { Show, createMemo } from "solid-js";
import type {
  HarnessCapabilities,
  HarnessPermissionModeWire,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/index.js";
import {
  canonicalHarnessLabel,
  formatEffortMeta,
  resolveCapabilityGateState,
} from "./composer-model.js";

interface ModelOptionItem {
  readonly value: string;
  readonly label: string;
}

interface EffortOptionItem {
  readonly id: string;
  readonly label: string;
  readonly description: string;
}

const DEFAULT_EFFORT_SENTINEL = "__default__";

export interface CapabilitySelectorsProps {
  readonly harnessId: string;
  readonly capabilities: HarnessCapabilities;
  readonly currentModel: string | null | undefined;
  readonly currentEffort: string | null | undefined;
  readonly currentPermissionModeId: string | null | undefined;
  readonly disabled: boolean;
  readonly onChangeModel: (nextModel: string) => void;
  readonly onChangeEffort: (nextEffort: string | null) => void;
  readonly onChangePermissionMode: (nextPermissionModeId: string) => void;
}

export function CapabilitySelectors(props: CapabilitySelectorsProps) {
  const gate = createMemo(() =>
    resolveCapabilityGateState(
      props.capabilities,
      props.currentModel,
      props.currentEffort,
      props.currentPermissionModeId,
    ),
  );

  const modelOptions = createMemo<ModelOptionItem[]>(() => {
    const base = props.capabilities.models.map((m) => ({ value: m, label: m }));
    const observed = gate().effectiveModel;
    if (observed && !props.capabilities.models.includes(observed)) {
      return [{ value: observed, label: observed }, ...base];
    }
    return base;
  });
  const selectedModel = createMemo<ModelOptionItem | null>(() => {
    const val = gate().effectiveModel;
    return val ? { value: val, label: val } : null;
  });

  const defaultEffortOption: EffortOptionItem = {
    id: DEFAULT_EFFORT_SENTINEL,
    label: "默认",
    description: "沿用驱动原生推理强度（不覆写）",
  };
  const effortOptions = createMemo<EffortOptionItem[]>(() => [
    defaultEffortOption,
    ...props.capabilities.supportedEfforts.map((ef) => formatEffortMeta(ef)),
  ]);
  const selectedEffort = createMemo<EffortOptionItem | null>(() => {
    const val = gate().effectiveEffort;
    return val ? formatEffortMeta(val) : defaultEffortOption;
  });

  const permOptions = createMemo<HarnessPermissionModeWire[]>(() => [
    ...props.capabilities.permissionModes,
  ]);
  const selectedPerm = createMemo<HarnessPermissionModeWire | null>(
    () => gate().effectivePermissionMode,
  );

  return (
    <>
      {/* 1. 动态模型选择器 */}
      <Show when={gate().showModelSelector}>
        <div class="awc-select-wrap" data-testid="composer-model-wrap">
          <Select<ModelOptionItem>
            multiple={false}
            disabled={props.disabled}
            options={modelOptions()}
            optionValue="value"
            optionTextValue="label"
            value={selectedModel()}
            onChange={(next) => {
              if (next && next.value !== gate().effectiveModel) {
                props.onChangeModel(next.value);
              }
            }}
            itemComponent={(itemProps) => (
              <Select.Item
                item={itemProps.item}
                class="awc-select-item"
                data-testid={`composer-model-option-${itemProps.item.rawValue.value}`}
              >
                <span class="awc-select-item-body">
                  <span class="awc-select-item-title">
                    <Select.ItemLabel>{itemProps.item.rawValue.label}</Select.ItemLabel>
                  </span>
                </span>
                <Select.ItemIndicator>
                  <Icon name="check" size={14} />
                </Select.ItemIndicator>
              </Select.Item>
            )}
          >
            <Select.Trigger
              class="awc-select-trigger"
              data-mono="true"
              aria-label="切换当前驱动模型"
              title="切换当前驱动模型"
              data-testid="composer-model-trigger"
            >
              <span class="awc-select-value-label">
                <Select.Value<ModelOptionItem>>
                  {(state) => state.selectedOption()?.label ?? "选择模型"}
                </Select.Value>
              </span>
              <Icon name="chevron-up" size={12} />
            </Select.Trigger>
            <Select.Portal>
              <Select.Content
                class="awc-select-content"
                data-testid="composer-model-content"
              >
                <div class="awc-select-header">
                  <span>{canonicalHarnessLabel(props.harnessId)} 可用模型</span>
                </div>
                <Select.Listbox class="awc-select-listbox" />
              </Select.Content>
            </Select.Portal>
          </Select>
        </div>
      </Show>

      {/* 2. 动态推理强度选择器（不支持或空列表时自动隐藏） */}
      <Show when={gate().showEffortSelector}>
        <div class="awc-select-wrap" data-testid="composer-effort-wrap">
          <Select<EffortOptionItem>
            multiple={false}
            disabled={props.disabled}
            options={effortOptions()}
            optionValue="id"
            optionTextValue="label"
            value={selectedEffort()}
            onChange={(next) => {
              if (!next) {
                return;
              }
              const nextEffort = next.id === DEFAULT_EFFORT_SENTINEL ? null : next.id;
              if (nextEffort !== gate().effectiveEffort) {
                props.onChangeEffort(nextEffort);
              }
            }}
            itemComponent={(itemProps) => (
              <Select.Item
                item={itemProps.item}
                class="awc-select-item"
                data-testid={`composer-effort-option-${itemProps.item.rawValue.id}`}
              >
                <span class="awc-select-item-body">
                  <span class="awc-select-item-text">
                    <span class="awc-select-item-title">
                      <Select.ItemLabel>{itemProps.item.rawValue.label}</Select.ItemLabel>
                    </span>
                    <span class="awc-select-item-desc">
                      {itemProps.item.rawValue.description}
                    </span>
                  </span>
                </span>
                <Select.ItemIndicator>
                  <Icon name="check" size={14} />
                </Select.ItemIndicator>
              </Select.Item>
            )}
          >
            <Select.Trigger
              class="awc-select-trigger"
              data-mono="true"
              aria-label="切换推理强度档位"
              title="切换推理强度档位"
              data-testid="composer-effort-trigger"
            >
              <Icon name="gauge" size={12} />
              <span class="awc-select-value-label">
                <Select.Value<EffortOptionItem>>
                  {(state) => state.selectedOption()?.label ?? "推理强度"}
                </Select.Value>
              </span>
              <Icon name="chevron-up" size={12} />
            </Select.Trigger>
            <Select.Portal>
              <Select.Content
                class="awc-select-content"
                data-testid="composer-effort-content"
              >
                <div class="awc-select-header">
                  <span>推理强度档位</span>
                </div>
                <Select.Listbox class="awc-select-listbox" />
              </Select.Content>
            </Select.Portal>
          </Select>
        </div>
      </Show>

      {/* 3. 动态权限模式选择器（由驱动权威上报，高危档位显式警示） */}
      <Show when={gate().showPermissionSelector}>
        <div class="awc-select-wrap" data-testid="composer-perm-wrap">
          <Select<HarnessPermissionModeWire>
            multiple={false}
            disabled={props.disabled}
            options={permOptions()}
            optionValue="id"
            optionTextValue="label"
            value={selectedPerm()}
            onChange={(next) => {
              if (next && next.id !== gate().effectivePermissionMode?.id) {
                props.onChangePermissionMode(next.id);
              }
            }}
            itemComponent={(itemProps) => {
              const mode = itemProps.item.rawValue;
              return (
                <Select.Item
                  item={itemProps.item}
                  class="awc-select-item"
                  data-danger={mode.dangerous ? "true" : "false"}
                  data-testid={`composer-perm-option-${mode.id}`}
                >
                  <span class="awc-select-item-body">
                    <Icon name={mode.dangerous ? "shield-alert" : "shield-check"} size={14} />
                    <span class="awc-select-item-text">
                      <span class="awc-select-item-title">
                        <Select.ItemLabel>{mode.label}</Select.ItemLabel>
                      </span>
                      <Show when={mode.description}>
                        {(desc) => <span class="awc-select-item-desc">{desc()}</span>}
                      </Show>
                    </span>
                  </span>
                  <Select.ItemIndicator>
                    <Icon name="check" size={14} />
                  </Select.ItemIndicator>
                </Select.Item>
              );
            }}
          >
            <Select.Trigger
              class="awc-select-trigger"
              data-danger={selectedPerm()?.dangerous ? "true" : "false"}
              aria-label="切换会话执行权限模式"
              title="切换会话执行权限模式"
              data-testid="composer-perm-trigger"
            >
              <Icon
                name={selectedPerm()?.dangerous ? "shield-alert" : "shield-check"}
                size={13}
              />
              <span class="awc-select-value-label">
                <Select.Value<HarnessPermissionModeWire>>
                  {(state) => state.selectedOption()?.label ?? "权限模式"}
                </Select.Value>
              </span>
              <Icon name="chevron-up" size={12} />
            </Select.Trigger>
            <Select.Portal>
              <Select.Content
                class="awc-select-content"
                data-testid="composer-perm-content"
              >
                <div class="awc-select-header">
                  <span>受控权限模式</span>
                  <span>{props.capabilities.driverTrack}</span>
                </div>
                <Select.Listbox class="awc-select-listbox" />
              </Select.Content>
            </Select.Portal>
          </Select>
        </div>
      </Show>
    </>
  );
}
