<script setup lang="ts">
import { FocusScope } from "reka-ui";

defineProps<{ active: boolean }>();
</script>

<template>
  <FocusScope as-child :loop="active" :present="active" @mount-auto-focus.prevent @unmount-auto-focus.prevent>
    <slot />
  </FocusScope>
</template>
