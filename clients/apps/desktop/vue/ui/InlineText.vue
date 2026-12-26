<script setup lang="ts">
import type { MarkdownInlineNode } from "../../markdown/parser";
defineProps<{ nodes: readonly MarkdownInlineNode[] }>();
</script>

<template>
  <template v-for="(node, i) in nodes" :key="i">
    <a v-if="node.kind === 'link'" :href="node.href" target="_blank" rel="noopener noreferrer">{{ node.label }}</a>
    <code v-else-if="node.kind === 'code'">{{ node.text }}</code>
    <strong v-else-if="node.kind === 'strong'">{{ node.text }}</strong>
    <em v-else-if="node.kind === 'em'">{{ node.text }}</em>
    <template v-else>{{ node.text }}</template>
  </template>
</template>

<style scoped>
a {
  color: var(--accent-text);
  text-decoration: underline;
  text-underline-offset: 2px;
}
code {
  background: var(--bg-surface);
  border: 1px solid transparent;
  font-family: var(--font-mono);
  font-size: 12.5px;
  padding: 1px 5px;
  border-radius: 4px;
  color: var(--text-primary);
}
</style>
