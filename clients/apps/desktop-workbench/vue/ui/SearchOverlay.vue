<script setup lang="ts">
import { DialogRoot, DialogPortal, DialogOverlay, DialogContent, DialogTitle } from "reka-ui";

defineEmits<{ dismiss: [] }>();
</script>

<template>
  <DialogRoot :open="true" @update:open="!$event && $emit('dismiss')">
    <DialogPortal>
      <DialogOverlay class="dialog-mask" />
      <DialogContent class="dialog-content" :aria-describedby="undefined"
                     @escape-key-down.prevent @close-auto-focus.prevent>
        <DialogTitle class="sr-only">搜索会话</DialogTitle>
        <slot />
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
