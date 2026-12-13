/**
 * L2-2 基于 `@kobalte/core/select` 的无原生 `<select>` 桌面平台选择器。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层，只引用 `../styles/theme.js`。
 */

import { Select } from "@kobalte/core/select";
import type { DesktopPlatformTag } from "../styles/theme.js";

export interface PlatformOption {
  readonly value: DesktopPlatformTag;
  readonly label: string;
}

const DEFAULT_PLATFORM_OPTION: PlatformOption = {
  value: "tauri-windows",
  label: "Windows",
};

export const DESKTOP_PLATFORM_OPTIONS: readonly PlatformOption[] = [
  DEFAULT_PLATFORM_OPTION,
  { value: "tauri-macos", label: "macOS" },
  { value: "tauri-linux", label: "Linux" },
];

export interface PlatformSelectProps {
  readonly value: DesktopPlatformTag;
  readonly onChange: (next: DesktopPlatformTag) => void;
}

export function PlatformSelect(props: PlatformSelectProps) {
  const selected = (): PlatformOption =>
    DESKTOP_PLATFORM_OPTIONS.find((item) => item.value === props.value) ??
    DEFAULT_PLATFORM_OPTION;

  return (
    <Select<PlatformOption>
      multiple={false}
      options={[...DESKTOP_PLATFORM_OPTIONS]}
      optionValue="value"
      optionTextValue="label"
      value={selected()}
      onChange={(next) => {
        if (next) {
          props.onChange(next.value);
        }
      }}
      itemComponent={(itemProps) => (
        <Select.Item item={itemProps.item} class="kobalte-select-item">
          <Select.ItemLabel>{itemProps.item.rawValue.label}</Select.ItemLabel>
          <Select.ItemIndicator>✓</Select.ItemIndicator>
        </Select.Item>
      )}
    >
      <Select.Trigger class="kobalte-select-trigger" data-testid="platform-select-trigger">
        <Select.Value<PlatformOption>>
          {(state) => state.selectedOption().label}
        </Select.Value>
        <Select.Icon>▾</Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content class="kobalte-select-content" data-testid="platform-select-content">
          <Select.Listbox class="kobalte-select-listbox" />
        </Select.Content>
      </Select.Portal>
    </Select>
  );
}
