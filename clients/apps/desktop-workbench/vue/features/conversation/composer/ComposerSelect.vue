<script setup lang="ts">
import { computed, ref } from "vue";
import OptionPopover from "../../../ui/OptionPopover.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

const props = defineProps<{
  label: string;
  icon?: "sliders" | "shield";
  value?: string | null | undefined;
  fallback?: string | null;
  items: readonly { id: string; label: string; dangerous?: boolean }[];
  disabled: boolean;
  overridden?: boolean;
}>();
const emit = defineEmits<{ select: [id: string] }>();
const open = ref(false);
const current = computed(() => props.value || props.fallback || "");
const selected = computed(() => props.items.find(item => item.id === current.value));
const caption = computed(() => (selected.value?.label || current.value || "原生默认") +
  (selected.value?.dangerous ? "（高危）" : ""));
const description = computed(() => {
  const source = props.overridden ? "已覆写" : props.value ? "" : props.fallback ? "报告的默认值" : "跟随原生";
  return [props.label, source, caption.value].filter(Boolean).join(" · ");
});

function pick(id: string) {
  if (props.disabled) return;
  open.value = false;
  emit("select", id);
}
</script>

<template>
  <OptionPopover v-if="items.length || current" v-model:open="open" :label="label">
    <template #trigger>
      <button type="button" class="selector" :class="{ danger: selected?.dangerous, overridden }"
              :aria-label="label + ' · ' + caption" :title="description"
              :disabled="disabled || !items.length">
        <WorkbenchIcon v-if="icon" :name="icon" :size="12" />
        <span>{{ caption }}</span>
        <WorkbenchIcon v-if="items.length" name="chevron-down" :size="11" />
      </button>
    </template>
    <div class="select-menu">
      <div class="select-head">{{ description }}</div>
      <button v-for="item in items" :key="item.id" type="button" :disabled="disabled"
              :aria-pressed="item.id === current" :class="{ danger: item.dangerous }" @click="pick(item.id)">
        <span>{{ item.label || item.id }}{{ item.dangerous ? "（高危）" : "" }}</span>
        <WorkbenchIcon v-if="item.id === current" name="check" :size="13" />
      </button>
    </div>
  </OptionPopover>
</template>

<style scoped>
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
}
.selector span {
  overflow: hidden;
  text-overflow: ellipsis;
}
.selector.overridden {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
}
.selector.danger {
  background: var(--amber-soft);
  border-color: var(--amber-border);
  color: var(--amber-text);
}
.selector[data-state="open"] {
  border-color: var(--border-strong);
  background: var(--bg-surface-hover);
}
.select-menu {
  width: max-content;
  min-width: min(224px, 90vw);
  max-width: min(290px, 90vw);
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
  padding: 7px 9px;
  border-radius: 6px;
  text-align: left;
}
@media (hover: hover) and (pointer: fine) {
  .selector:hover:not(:disabled), .select-menu button:hover {
    background: var(--bg-surface-hover);
  }
}
.select-menu button[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}
.select-menu button.danger { color: var(--amber-text); }
</style>
