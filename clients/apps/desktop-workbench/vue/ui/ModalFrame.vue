<script setup lang="ts">
import { DialogRoot, DialogPortal, DialogOverlay, DialogContent, DialogTitle } from "reka-ui";
import { onBeforeMount } from "vue";

const props = defineProps<{ title: string; nested?: boolean; wide?: boolean; returnTo?: HTMLElement | null }>();
defineEmits<{ cancel: [] }>();
let opener: HTMLElement | null;
function guardComposition(event: KeyboardEvent) {
  // 保留输入法取消候选词的默认行为，阻止事件到达窗口上的弹窗退出监听器。
  if (event.isComposing || event.keyCode === 229) event.stopPropagation();
}
onBeforeMount(() => { opener = props.returnTo ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null); });
</script>

<template>
  <DialogRoot :open="true" @update:open="!$event && $emit('cancel')">
    <DialogPortal>
      <DialogOverlay class="backdrop" :class="{ nested }" />
      <DialogContent class="modal" :class="{ wide }" :aria-describedby="undefined"
                     @close-auto-focus.prevent="opener?.focus()">
        <DialogTitle>{{ title }}</DialogTitle>
        <div class="content" @keydown.esc="guardComposition"><slot /></div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style scoped>
.content { display: contents; }
.backdrop { position: fixed; inset: 0; background: var(--mask); z-index: var(--level-shade); }
.modal {
  position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%);
  z-index: var(--level-modal); width: min(430px, calc(100vw - 32px)); max-height: calc(100dvh - 40px);
  overflow: auto; overflow-wrap: anywhere; background: var(--bg-elevated);
  border-radius: 16px; padding: 24px; box-shadow: 0 16px 52px var(--border-subtle);
}
.backdrop.nested { z-index: var(--level-modal); }
.wide { width: min(900px, calc(100vw - 24px)); padding: clamp(12px, 3vw, 24px); }
h2 { font-size: 18px; font-weight: 600; margin-bottom: 12px; }
</style>
