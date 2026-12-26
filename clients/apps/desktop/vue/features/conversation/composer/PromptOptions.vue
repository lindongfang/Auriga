<script setup lang="ts">
import { computed } from "vue";
import type { Turn } from "../../../actions/turn";
import { scopedOptions } from "../../../shared/native-options";
import NativeOptions from "../../../ui/NativeOptions.vue";

const props = defineProps<{ turn: Turn; ready: boolean }>();
const state = computed(() => props.turn.state);
const descriptors = computed(() => state.value.row.options?.descriptors);
const changed = computed(() => Object.keys(state.value.sessionOptions).length);
const selected = computed(() => Object.keys(state.value.turnOptions).length);
</script>

<template>
  <details v-if="descriptors || changed || selected" class="extensions">
    <summary>扩展选项<span v-if="selected"> · 本轮已选 {{ selected }} 项</span><span v-if="changed"> · 会话设置待应用</span></summary>
    <NativeOptions :model-value="state.sessionOptions" :descriptors="descriptors" scope="session" label="会话选项"
                   :observed="state.row.sessionOptions" :disabled="!ready || !turn.configurable()"
                   @update:model-value="turn.pickOption('session', $event)" />
    <button v-if="changed" type="button" class="btn-secondary" :disabled="!ready || !turn.configurable()"
            @click="turn.configureNative">应用会话选项</button>
    <NativeOptions :model-value="state.turnOptions" :descriptors="descriptors" scope="turn" label="单轮选项"
                   :disabled="!ready || state.locked" @update:model-value="turn.pickOption('turn', $event)" />
    <p v-if="scopedOptions(descriptors, 'turn').length">单轮选项仅用于下一条普通消息。</p>
  </details>
</template>

<style scoped>
.extensions {
  margin: 4px 12px 0;
  max-height: min(24vh, 220px);
  overflow-y: auto;
  overscroll-behavior: contain;
  font-size: var(--font-size-sm);
  color: var(--text-secondary);
}

summary {
  cursor: pointer;
  padding-block: 5px;
  overflow-wrap: anywhere;
}

p {
  margin: 4px 0;
}
</style>
