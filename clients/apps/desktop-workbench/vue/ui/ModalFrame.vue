<script setup lang="ts">
import { DialogRoot, DialogPortal, DialogOverlay, DialogContent, DialogTitle } from "reka-ui";
import { onBeforeMount } from "vue";

const props = defineProps<{
  title: string;
  nested?: boolean;
  medium?: boolean;
  browser?: boolean;
  wide?: boolean;
  flush?: boolean;
  returnTo?: HTMLElement | null;
}>();
defineEmits<{ cancel: [] }>();
let opener: HTMLElement | null;
function guardComposition(event: KeyboardEvent) {
  // 保留输入法取消候选词的默认行为，阻止事件到达窗口上的弹窗退出监听器。
  if (event.isComposing || event.keyCode === 229) event.stopPropagation();
}
function handleOpenFocus(event: Event) {
  if (props.browser) {
    event.preventDefault();
    if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  }
}
onBeforeMount(() => { opener = props.returnTo ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null); });
</script>

<template>
  <DialogRoot :open="true" @update:open="!$event && $emit('cancel')">
    <DialogPortal>
      <DialogOverlay class="backdrop" :class="{ nested }" />
      <DialogContent class="modal" :class="{ wide, browser, medium, flush, nested }" :aria-describedby="undefined"
                     tabindex="-1" @open-auto-focus="handleOpenFocus"
                     @close-auto-focus.prevent="opener?.focus()">
        <DialogTitle :class="{ 'sr-only': flush }">{{ title }}</DialogTitle>
        <div class="content" @keydown.esc="guardComposition"><slot /></div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style scoped>
.content {
  display: contents;
}

.backdrop {
  position: fixed;
  inset: 0;
  background: var(--modal-mask);
  z-index: var(--level-modal-shade);
  transition: opacity var(--duration-normal) ease;
}

.backdrop.nested {
  z-index: var(--level-modal);
}

.modal {
  position: fixed;
  top: calc(50% + var(--modal-safe-top) / 2);
  left: 50%;
  transform: translate(-50%, -50%);
  z-index: var(--level-modal);
  width: min(440px, calc(100vw - 24px));
  max-height: calc(100dvh - var(--modal-safe-top) - 24px);
  overflow: auto;
  overflow-wrap: anywhere;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-xl);
  padding: 20px 22px;
  box-shadow: var(--shadow-popover);
  outline: none;
}

.modal.nested {
  z-index: var(--level-nested);
}

.modal.medium {
  width: min(540px, calc(100vw - 24px));
}

.modal.browser {
  width: min(660px, calc(100vw - 24px));
}

.modal.wide {
  width: min(880px, calc(100vw - 24px));
  padding: clamp(12px, 2.5vw, 22px);
}

.modal.flush {
  padding: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

h2 {
  margin: 0 0 12px;
  font-size: var(--font-size-modal);
  font-weight: 650;
  color: var(--text-primary);
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>
