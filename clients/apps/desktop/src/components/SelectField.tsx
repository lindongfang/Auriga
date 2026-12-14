/**
 * 基于 `@kobalte/core/select` 的通用无原生 `<select>` 下拉选择器。
 */

import { Select } from "@kobalte/core/select";

export interface SelectFieldOption {
  readonly value: string;
  readonly label: string;
  readonly description?: string | undefined;
}

export interface SelectFieldProps {
  readonly options: readonly SelectFieldOption[];
  readonly value: string;
  readonly onChange: (nextValue: string) => void;
  readonly placeholder?: string | undefined;
  readonly disabled?: boolean | undefined;
  readonly ariaLabel?: string | undefined;
  readonly testId?: string | undefined;
}

export function SelectField(props: SelectFieldProps) {
  const selectedOption = (): SelectFieldOption | undefined =>
    props.options.find((item) => item.value === props.value);

  return (
    <Select<SelectFieldOption>
      multiple={false}
      disabled={props.disabled ?? false}
      options={[...props.options]}
      optionValue="value"
      optionTextValue="label"
      value={selectedOption() ?? null}
      placeholder={props.placeholder ?? "请选择"}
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
      <Select.Trigger
        class="kobalte-select-trigger"
        aria-label={props.ariaLabel}
        data-testid={props.testId ? `${props.testId}-trigger` : "select-field-trigger"}
      >
        <Select.Value<SelectFieldOption>>
          {(state) => state.selectedOption()?.label ?? props.placeholder ?? "请选择"}
        </Select.Value>
        <Select.Icon>▾</Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content
          class="kobalte-select-content"
          data-testid={props.testId ? `${props.testId}-content` : "select-field-content"}
        >
          <Select.Listbox class="kobalte-select-listbox" />
        </Select.Content>
      </Select.Portal>
    </Select>
  );
}
