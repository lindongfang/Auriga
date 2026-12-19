<script setup lang="ts">
import { ref } from "vue";

const props = defineProps<{ side: "left" | "right"; width: number; resetWidth: number; max: number; inert?: boolean }>();
const emit = defineEmits<{ change: [width: number] }>();
const drag = ref<{ id: number; x: number; width: number }>();
function begin(event: PointerEvent) {
  if (event.button || !(event.currentTarget instanceof HTMLElement)) return;
  event.currentTarget.setPointerCapture(event.pointerId);
  drag.value = { id: event.pointerId, x: event.clientX, width: props.width };
}
function move(event: PointerEvent) {
  const origin = drag.value;
  if (origin?.id === event.pointerId) change(origin.width, event.clientX - origin.x);
}
function change(width: number, dx: number) {
  const min = props.side === "left" ? 240 : 260;
  emit("change", Math.max(min, Math.min(props.max, width + (props.side === "left" ? 1 : -1) * Math.round(dx))));
}
</script>

<template>
  <div role="separator" tabindex="0" aria-orientation="vertical" class="divider" :inert="inert"
       :aria-label="side === 'left' ? '调整会话栏' : '调整协作区'"
       :aria-valuenow="width" :aria-valuemin="side === 'left' ? 240 : 260" :aria-valuemax="max"
       @dblclick.stop.prevent="$emit('change', resetWidth)"
       @keydown.left.prevent="change(width, -8)" @keydown.right.prevent="change(width, 8)"
       @pointerdown.prevent="begin" @pointermove="move" @pointerup="drag = undefined"
       @pointercancel="drag = undefined" @lostpointercapture="drag = undefined" />
</template>
