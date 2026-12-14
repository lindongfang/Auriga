<script setup lang="ts">
import { computed } from "vue";
import type { RunOptions } from "../../../shared/directory";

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
  <details v-if="options.models.length || model || options.permissions.length || mode || (!creating && options.efforts.length)">
    <summary>
      <span v-if="model">{{ model }}</span><span v-else>运行配置</span>
      <span v-if="mode"> · {{ selected?.label || mode }}<b v-if="selected?.dangerous">（高危）</b></span>
      <span v-if="effort"> · {{ effort }}</span>
    </summary>
    <div class="settings">
      <fieldset v-if="options.models.length" :disabled="disabled">
        <legend>模型</legend>
        <button v-if="creating" type="button" :aria-pressed="!props.model" @click="$emit('change', 'model', '')">跟随驱动</button>
        <button v-for="id in options.models" :key="id" type="button" :aria-pressed="id === props.model"
                @click="$emit('change', 'model', id)">{{ id }}</button>
      </fieldset>
      <fieldset v-if="options.permissions.length" :disabled="disabled">
        <legend>权限模式</legend>
        <button v-if="creating" type="button" :aria-pressed="!permission" @click="$emit('change', 'permissionMode', '')">跟随驱动</button>
        <button v-for="item in options.permissions" :key="item.id" type="button" :aria-pressed="item.id === permission"
                @click="$emit('change', 'permissionMode', item.id)">
          {{ item.label || item.id }}<b v-if="item.dangerous">（高危）</b>
        </button>
      </fieldset>
      <fieldset v-if="!creating && options.efforts.length" :disabled="effortDisabled">
        <legend>推理强度</legend>
        <button type="button" :aria-pressed="!effort" @click="$emit('strength', '')">默认</button>
        <button v-for="value in options.efforts" :key="value" type="button" :aria-pressed="value === effort"
                @click="$emit('strength', value)">{{ value }}</button>
      </fieldset>
    </div>
  </details>
</template>

<style scoped>
details { min-width: 0; font-size: 13px; overflow-wrap: anywhere; }
summary { cursor: pointer; color: var(--text-muted); padding: 5px; }
.settings { max-height: min(24dvh, 200px); overflow: auto; padding: 4px; }
fieldset { min-width: 0; margin-bottom: 6px; }
legend { color: var(--text-muted); }
button { max-width: 100%; padding: 6px 9px; border-radius: 8px; cursor: pointer; }
button:hover, button[aria-pressed=true] { background: var(--row-selected); color: var(--accent); }
button:disabled { cursor: default; opacity: .65; }
b { color: var(--warning); }
</style>
