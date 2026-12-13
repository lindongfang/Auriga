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
a { color: var(--accent); text-decoration: underline; }
code { background: var(--bg-code); font: .92em var(--font-mono); padding: 2px 4px; border-radius: 4px; }
</style>
