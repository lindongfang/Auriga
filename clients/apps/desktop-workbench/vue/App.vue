<script setup lang="ts">
import { onBeforeUnmount } from "vue";
import { desktopBridge } from "./backend/desktop";
import { startDirectory } from "./app/runtime/directory";
import SessionDirectory from "./shell/SessionDirectory.vue";

const { nodes, error, dispose } = startDirectory(desktopBridge());
onBeforeUnmount(dispose);
</script>

<template>
  <SessionDirectory :nodes="nodes" :error="error" />
</template>
