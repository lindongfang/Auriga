<script setup lang="ts">
import { computed } from "vue";
import { hasOptions } from "../../../shared/native-options";
import type { RunOptions } from "../../../shared/directory";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

const props = defineProps<{
  options: RunOptions;
  model?: string | null | undefined;
  permission?: string | null | undefined;
  effort?: string;
  disabled: boolean;
  creating?: boolean;
  effortDisabled?: boolean;
}>();
defineEmits<{ change: [field: "model" | "permissionMode", value: string]; strength: [value: string] }>();
const model = computed(() => props.model || (props.creating && props.options.defaultModel) || "");
const mode = computed(() => props.permission || (props.creating && props.options.defaultPermission) || "");
const selected = computed(() => props.options.permissions.find(item => item.id === mode.value));
</script>

<template>
  <details v-if="options.models.length || model || options.permissions.length || mode || (!creating && options.efforts.length) || hasOptions(options.descriptors, 'session')"
           class="run-opts" :class="{ 'is-creating': creating, 'is-danger': selected?.dangerous }">
    <summary>
      <span class="seg-chip">
        <WorkbenchIcon :name="model ? 'cpu' : 'sliders'" :size="12" class="opt-ico" />
        <span v-if="model" class="opt-model mono">{{ model }}</span>
        <span v-else class="opt-label">运行配置</span>
      </span>
      <template v-if="mode">
        <span class="seg-div" aria-hidden="true" />
        <span class="seg-chip" :class="{ 'is-warn': selected?.dangerous }">
          <WorkbenchIcon name="shield" :size="11.5" class="opt-ico" />
          <span class="opt-sub">{{ selected?.label || mode }}<b v-if="selected?.dangerous">（高危）</b></span>
        </span>
      </template>
      <template v-if="effort">
        <span class="seg-div" aria-hidden="true" />
        <span class="seg-chip">
          <WorkbenchIcon name="sparkles" :size="11.5" class="opt-ico" />
          <span class="opt-sub mono">{{ effort }}</span>
        </span>
      </template>
      <WorkbenchIcon name="chevron-down" :size="11" class="opt-caret" />
    </summary>
    <div class="settings">
      <fieldset v-if="options.models.length" :disabled="disabled">
        <legend><WorkbenchIcon name="cpu" :size="11.5" /><span>模型</span></legend>
        <div class="pill-list">
          <button v-if="creating" type="button" :aria-pressed="!props.model" @click="$emit('change', 'model', '')">
            <WorkbenchIcon v-if="!props.model" name="check" :size="11" />跟随驱动
          </button>
          <button v-for="id in options.models" :key="id" type="button" class="mono" :aria-pressed="id === props.model"
                  @click="$emit('change', 'model', id)">
            <WorkbenchIcon v-if="id === props.model" name="check" :size="11" />{{ id }}
          </button>
        </div>
      </fieldset>
      <fieldset v-if="options.permissions.length" :disabled="disabled">
        <legend><WorkbenchIcon name="shield" :size="11.5" /><span>权限模式</span></legend>
        <div class="pill-list">
          <button v-if="creating" type="button" :aria-pressed="!permission" @click="$emit('change', 'permissionMode', '')">
            <WorkbenchIcon v-if="!permission" name="check" :size="11" />跟随驱动
          </button>
          <button v-for="item in options.permissions" :key="item.id" type="button"
                  :class="{ 'is-danger-pill': item.dangerous }"
                  :aria-pressed="item.id === permission"
                  @click="$emit('change', 'permissionMode', item.id)">
            <WorkbenchIcon v-if="item.id === permission" name="check" :size="11" /><span>{{ item.label || item.id }}<b v-if="item.dangerous">（高危）</b></span>
          </button>
        </div>
      </fieldset>
      <fieldset v-if="!creating && options.efforts.length" :disabled="effortDisabled">
        <legend><WorkbenchIcon name="sparkles" :size="11.5" /><span>推理强度</span></legend>
        <div class="pill-list">
          <button type="button" :aria-pressed="!effort" @click="$emit('strength', '')">
            <WorkbenchIcon v-if="!effort" name="check" :size="11" />默认
          </button>
          <button v-for="value in options.efforts" :key="value" type="button" class="mono" :aria-pressed="value === effort"
                  @click="$emit('strength', value)">
            <WorkbenchIcon v-if="value === effort" name="check" :size="11" />{{ value }}
          </button>
        </div>
      </fieldset>
      <slot />
    </div>
  </details>
</template>

<style scoped>
.run-opts {
  min-width: 0;
  max-width: 100%;
  font-size: 12px;
}

.run-opts:not(.is-creating) {
  display: inline-flex;
  align-items: center;
}

summary {
  list-style: none;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  max-width: 100%;
  min-width: 0;
  padding: 0 8px;
  border-radius: 6px;
  cursor: pointer;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  user-select: none;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
summary::-webkit-details-marker {
  display: none;
}
.run-opts[open] > summary {
  background: var(--bg-surface-hover);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.run-opts.is-danger > summary {
  background: var(--amber-soft);
  border-color: var(--amber-border);
  color: var(--amber-text);
}

.opt-ico {
  flex-shrink: 0;
  opacity: 0.82;
}

.seg-chip {
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: 4.5px;
  overflow: hidden;
}

.seg-chip > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.seg-chip.is-warn {
  color: var(--amber-text);
}

.seg-div {
  width: 1px;
  height: 12px;
  background: var(--border-strong);
  flex-shrink: 0;
  opacity: 0.72;
}

.opt-caret {
  flex-shrink: 0;
  opacity: 0.72;
  margin-left: 1px;
  transition: transform 140ms ease;
}
.run-opts[open] > summary .opt-caret {
  transform: rotate(180deg);
}

.opt-model {
  font-weight: 560;
  color: var(--text-primary);
}
.run-opts.is-danger .opt-model {
  color: var(--amber-text);
}

.opt-label {
  font-weight: 500;
}

.opt-sub {
  color: var(--text-secondary);
}
.run-opts.is-danger .opt-sub {
  color: var(--amber-text);
}

.settings {
  padding: 10px 11px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
}

.run-opts:not(.is-creating) .settings {
  position: absolute;
  bottom: calc(100% + 8px);
  left: 0;
  z-index: var(--level-popover);
  width: min(380px, 100%);
  max-height: min(34dvh, 250px);
  overflow: auto;
  box-shadow: var(--shadow-popover);
}

.run-opts.is-creating .settings {
  margin-top: 6px;
  max-height: min(26dvh, 210px);
  overflow: auto;
  background: var(--bg-surface-subtle);
  border-color: var(--border-hairline);
}

fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
fieldset + fieldset {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--border-hairline);
}

legend {
  margin-bottom: 6px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.pill-list {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

button {
  max-width: 100%;
  min-height: 26px;
  padding: 3px 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 4.5px;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease, color var(--duration-fast) ease;
}
button[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 600;
}

@media (hover: hover) and (pointer: fine) {
  summary:hover,
  button:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }
}

b {
  color: var(--amber-text);
  font-weight: 600;
}
</style>
