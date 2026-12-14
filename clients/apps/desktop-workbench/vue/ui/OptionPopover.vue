<script setup lang="ts">
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";

defineProps<{ label: string }>();
const open = defineModel<boolean>("open", { required: true });
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger as-child>
      <slot name="trigger" />
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent side="top" align="start" :side-offset="6" :collision-padding="8"
                      style="z-index: var(--level-popover)" :aria-label="label">
        <slot />
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
