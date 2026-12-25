<script setup lang="ts">
import { computed, useId } from "vue";
import {
  optionIssue, optionText, scopedOptions, validOptionValue,
  type NativeOption, type OptionScope, type OptionValues,
} from "../shared/native-options";
import WorkbenchIcon from "./WorkbenchIcon.vue";

const props = defineProps<{
  descriptors?: readonly NativeOption[] | undefined;
  scope: OptionScope;
  modelValue: Readonly<OptionValues>;
  invalidated?: ReadonlySet<string>;
  observed?: Readonly<OptionValues> | undefined;
  disabled: boolean;
  label: string;
}>();
const emit = defineEmits<{ "update:modelValue": [values: OptionValues, selectedKey?: string] }>();
const id = useId();
const issue = computed(() => optionIssue(props.descriptors, props.scope));
const options = computed(() => scopedOptions(props.descriptors, props.scope));

function read(option: NativeOption, values: Readonly<OptionValues> | undefined) {
  if (!values || !Object.hasOwn(values, option.key)) return;
  const value = values[option.key];
  if (validOptionValue(option, value)) return option.choices.length ? optionText(value) : value;
}

function describe(option: NativeOption, value: string | null | undefined) {
  if (value == null) return "未声明";
  return option.choices.length ? option.choices.find(choice => choice.value === value)?.label : value;
}

function remove(keys: ReadonlySet<string>) {
  if (props.disabled) return;
  const values = Object.entries(props.modelValue).filter(([key]) => !keys.has(key));
  emit("update:modelValue", Object.fromEntries(values));
}

function choose(option: NativeOption, value: string) {
  if (props.disabled) return;
  if (!value) return remove(new Set([option.key]));
  emit("update:modelValue", { ...props.modelValue, [option.key]: value }, option.key);
}

const fields = computed(() => options.value.map((option, index) => {
  const selected = computed(() => props.invalidated?.has(option.key) ? undefined : read(option, props.modelValue));
  // 只有本次输入、且仍由外层持有的无效草稿可回显纠正。声明变化后不会回显旧值。
  let typed = "";
  return {
    option,
    name: props.label + " · " + option.label,
    hint: id + "-" + index,
    observed: read(option, props.observed),
    get invalid() {
      return !!typed && selected.value === undefined && Object.hasOwn(props.modelValue, option.key)
        && props.modelValue[option.key] === typed;
    },
    get value() { return selected.value ?? (this.invalid ? typed : ""); },
    set value(value: string) {
      typed = value;
      choose(option, value);
    },
  };
}));

const stale = computed(() => {
  const keys = new Set(Object.keys(props.modelValue));
  for (const field of fields.value) {
    if (field.value) keys.delete(field.option.key);
  }
  return keys;
});

function guardInput(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) event.stopPropagation();
  else if (event.key === "Enter") {
    event.stopPropagation();
    event.preventDefault();
  }
}
</script>

<template>
  <div v-if="fields.length || issue || stale.size" class="native-options">
    <p v-if="issue" role="status" class="ui-alert">{{ issue }}</p>
    <div v-if="stale.size" class="ui-alert row">
      <span role="status">有选项已失效，请移除后再继续。</span>
      <button type="button" :disabled="disabled" @click="remove(stale)">移除失效选项</button>
    </div>
    <fieldset v-for="field in fields" :key="scope + '/' + field.option.key" :disabled="disabled"
              :aria-label="field.name" :aria-describedby="field.hint">
      <legend>{{ field.option.label }}</legend>
      <div :id="field.hint" class="hint">
        <div v-if="field.option.description">{{ field.option.description }}</div>
        <div class="row">
          <span>默认值 · {{ describe(field.option, field.option.defaultValue) }}</span>
          <span v-if="field.observed !== undefined">当前值 · {{ describe(field.option, field.observed) }}</span>
        </div>
        <div v-if="field.invalid" role="status" class="error">请填写非空值，不能包含控制字符或超过 512 字节。</div>
      </div>
      <div v-if="field.option.choices.length" class="row">
        <button v-for="(choice, i) in field.option.choices" :key="choice.value" type="button"
                :aria-label="choice.label" :aria-pressed="field.value === choice.value"
                :aria-describedby="choice.description ? field.hint + '-' + i : undefined"
                @click="choose(field.option, choice.value)">
          <WorkbenchIcon v-if="field.value === choice.value" name="check" :size="12" />
          <span>{{ choice.label }}<small v-if="choice.description" :id="field.hint + '-' + i">{{ choice.description }}</small></span>
        </button>
      </div>
      <input v-else v-model="field.value" type="text" class="ui-input" autocomplete="off" spellcheck="false"
             :aria-label="field.name" :aria-describedby="field.hint" :aria-invalid="field.invalid" @keydown="guardInput" />
      <div v-if="field.option.defaultValue != null || field.value" class="row actions">
        <button v-if="field.option.defaultValue != null" type="button" :aria-label="'恢复默认 · ' + field.option.label"
                @click="choose(field.option, field.option.defaultValue)">恢复默认</button>
        <button v-if="field.value" type="button" :aria-label="'取消选择 · ' + field.option.label"
                @click="choose(field.option, '')">取消选择</button>
      </div>
    </fieldset>
  </div>
</template>

<style scoped>
.native-options {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  gap: 10px;
  font-size: var(--font-size-sm);
  color: var(--text-primary);
  overflow-wrap: anywhere;
  white-space: normal;
}
.ui-alert,
fieldset {
  min-width: 0;
  margin: 0;
}
fieldset {
  border: 0;
  padding: 0;
}
legend {
  max-width: 100%;
  font-weight: 600;
  padding: 0;
}
.hint {
  margin: 3px 0 6px;
  color: var(--text-secondary);
}
.error {
  color: var(--danger-text);
}
.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px 8px;
}
.actions {
  margin-top: 5px;
}
button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: 100%;
  min-height: var(--control-height-sm);
  padding: 3px 9px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-hairline);
  background: var(--bg-surface);
  color: var(--text-secondary);
  white-space: normal;
}
small {
  display: block;
  font-size: inherit;
}
button[aria-pressed="true"] {
  border-color: var(--accent-border);
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}
@media (hover: hover) and (pointer: fine) {
  button:hover:not(:disabled) {
    border-color: var(--border-strong);
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
}
@media (forced-colors: active) {
  .ui-input:focus-visible {
    outline: 2px solid currentColor;
  }
  button[aria-pressed="true"] {
    border-color: currentColor;
    border-style: double;
    border-width: 3px;
  }
}
</style>
