<script setup lang="ts">
import type { Message } from "../../models";
import type { ReadDetail } from "../../actions/management";
import DetailField from "./DetailField.vue";
defineProps<{ item: Message; read: ReadDetail }>();
</script>

<template>
  <section data-testid="raw-inspector-drawer">
    <DetailField v-for="field in item.details ?? []"
                 :key="JSON.stringify([item.subagentSessionId, item.itemKey, item.anchorSeq, field.field, field.revision])"
                 :field="field" :item="item" :read="read" />
    <pre data-testid="raw-inspector-json"><code>{{ JSON.stringify(item, null, 2) }}</code></pre>
  </section>
</template>

<style scoped>
pre { white-space: pre-wrap; overflow-wrap: anywhere; font-family: var(--font-mono); }
</style>
