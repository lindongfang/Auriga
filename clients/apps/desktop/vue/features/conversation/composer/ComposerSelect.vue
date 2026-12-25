<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import OptionPopover from "../../../ui/OptionPopover.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

const props = defineProps<{
  label: string;
  icon?: "sliders" | "shield";
  value?: string | null | undefined;
  fallback?: string | null;
  items: readonly { id: string; label: string; dangerous?: boolean; description?: string | null | undefined }[];
  disabled: boolean;
  configuring?: boolean;
  overridden?: boolean;
}>();
// 选择器连同焦点一起移除时，由输入坞决定是否还焦到原编辑器。
const emit = defineEmits<{ select: [id: string]; focusLost: [] }>();
const trigger = ref<HTMLButtonElement>();
const menu = ref<HTMLElement>();
const open = ref(false);

function dismissSelector() {
  const focused = document.activeElement;
  if (focused === trigger.value || menu.value?.contains(focused)) emit("focusLost");
  open.value = false;
}
watch(() => props.items.length, count => {
  if (!count) dismissSelector();
});
onBeforeUnmount(dismissSelector);
const current = computed(() => props.value || props.fallback || "");
const selected = computed(() => props.items.find(item => item.id === current.value));
const displayName = computed(() => selected.value?.label || current.value || "原生默认");
const caption = computed(() => displayName.value + (selected.value?.dangerous ? "（高危）" : ""));
const description = computed(() => {
  const source = props.overridden ? "已覆写" : props.value ? "" : props.fallback ? "报告的默认值" : "跟随原生";
  return [props.label, source, caption.value].filter(Boolean).join(" · ");
});

function optionNote(item: { description?: string | null | undefined; dangerous?: boolean }) {
  const raw = item.description?.trim() ?? "";
  if (!raw) return "";
  return item.dangerous ? raw.replace(/（高危）$/, "") : raw;
}

function pick(id: string) {
  if (props.disabled || !props.items.some(item => item.id === id)) return;
  open.value = false;
  emit("select", id);
}
</script>

<template>
  <OptionPopover v-if="items.length" v-model:open="open" :label="label">
    <template #trigger>
      <button ref="trigger" type="button" class="selector"
              :class="{ danger: selected?.dangerous, overridden, 'is-configuring': configuring && disabled }"
              :aria-label="label + ' · ' + caption" :title="description"
              :disabled="disabled">
        <WorkbenchIcon v-if="selected?.dangerous" name="alert-triangle" :size="12.5" class="warn-icon" />
        <WorkbenchIcon v-else-if="icon" :name="icon" :size="12" />
        <span class="selector-text">{{ displayName }}</span>
        <span v-if="selected?.dangerous" class="danger-pill" aria-hidden="true">高危</span>
        <WorkbenchIcon name="chevron-down" :size="11" />
      </button>
    </template>
    <div ref="menu" class="select-menu">
      <div class="select-head">{{ description }}</div>
      <button v-for="item in items" :key="item.id" type="button" :disabled="disabled"
              :aria-label="(item.label || item.id) + (item.dangerous ? '（高危）' : '')"
              :aria-pressed="item.id === current" :class="{ danger: item.dangerous }" @click="pick(item.id)">
        <span class="opt-main">
          <span class="opt-row">
            <WorkbenchIcon v-if="item.dangerous" name="alert-triangle" :size="12.5" class="warn-icon" />
            <span class="opt-label">{{ item.label || item.id }}</span>
            <span v-if="item.dangerous" class="danger-pill" aria-hidden="true">高危</span>
          </span>
          <span v-if="item.dangerous && optionNote(item)" class="opt-desc">{{ optionNote(item) }}</span>
        </span>
        <WorkbenchIcon v-if="item.id === current" name="check" :size="13" class="opt-check" />
      </button>
    </div>
  </OptionPopover>
  <span v-else-if="current" class="option-value" :title="description">
    {{ label }}{{ value ? "" : "（默认）" }} · {{ current }}
  </span>
</template>

<style scoped>
.option-value {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  color: var(--text-secondary);
}
.option-value:not(:last-child) {
  padding-inline-end: 5px;
}
.selector {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 100%;
  min-width: 0;
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  border: 1px solid var(--border-hairline);
  background: var(--bg-surface);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.selector-text {
  overflow: hidden;
  text-overflow: ellipsis;
}
.selector.overridden {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-primary);
  font-weight: 600;
}
.selector.danger {
  background: var(--rose-soft);
  border-color: var(--rose-border);
  color: var(--danger-text);
  font-weight: 600;
}
.selector.danger[data-state="open"] {
  background: var(--rose-soft);
  border-color: var(--rose);
  color: var(--danger-text);
}
.selector.is-configuring:disabled {
  opacity: 1;
  cursor: progress;
  transition: opacity 150ms ease 180ms, background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.selector[data-state="open"] {
  border-color: var(--border-strong);
  background: var(--bg-surface-hover);
}

.warn-icon {
  color: var(--rose);
  flex-shrink: 0;
}

.danger-pill {
  display: inline-flex;
  align-items: center;
  height: 16px;
  padding: 0 5px;
  border-radius: 4px;
  font-size: 10px;
  font-weight: 650;
  line-height: 1;
  letter-spacing: 0.02em;
  background: var(--rose-solid);
  color: var(--on-rose);
  flex-shrink: 0;
}

.select-menu {
  width: max-content;
  min-width: min(232px, 90vw);
  max-width: min(304px, 90vw);
  max-height: min(320px, var(--reka-popover-content-available-height, 50vh));
  overflow: auto;
  padding: 5px;
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  font-size: 12px;
  overflow-wrap: anywhere;
}
.select-head {
  padding: 4px 8px 5px;
  margin-bottom: 4px;
  border-bottom: 1px solid var(--border-hairline);
  font-size: 11px;
  color: var(--text-muted);
}
.select-menu button {
  width: 100%;
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: 6px;
  border: 1px solid transparent;
  font-size: 11.5px;
  text-align: left;
  transition: background 110ms ease, border-color 110ms ease, color 110ms ease;
}
.opt-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}
.opt-row {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.opt-label {
  overflow: hidden;
  text-overflow: ellipsis;
}
.opt-desc {
  font-size: 10.5px;
  line-height: 1.4;
  color: var(--danger-text);
  font-weight: 400;
  white-space: normal;
}
.opt-check {
  flex-shrink: 0;
}

@container composer (max-width: 560px) {
  .selector {
    max-width: 132px;
    padding-inline: 6px;
    gap: 4px;
  }
  .selector.danger {
    max-width: 168px;
  }
}
@container composer (max-width: 440px) {
  .selector {
    max-width: 120px;
    padding-inline: 5px;
    gap: 3px;
  }
  .selector.danger {
    max-width: 156px;
  }
}
@media (hover: hover) and (pointer: fine) {
  .selector:hover:not(:disabled):not(.danger), .select-menu button:hover:not(.danger) {
    background: var(--bg-surface-hover);
  }
  .selector.danger:hover:not(:disabled) {
    background: var(--rose-soft);
    border-color: var(--rose);
    color: var(--danger-text);
  }
  .select-menu button.danger:hover {
    background: var(--rose-soft);
    border-color: var(--rose);
  }
}
.select-menu button[aria-pressed="true"]:not(.danger) {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}
.select-menu button.danger {
  margin-top: 3px;
  background: var(--rose-soft);
  border-color: var(--rose-border);
  color: var(--danger-text);
  font-weight: 600;
}
.select-menu button.danger[aria-pressed="true"] {
  border-color: var(--rose);
  background: var(--rose-soft);
  color: var(--danger-text);
}
</style>
