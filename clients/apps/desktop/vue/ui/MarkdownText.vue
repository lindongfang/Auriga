<script setup lang="ts">
import { computed } from "vue";
import { streamingMarkdown } from "../../markdown/parser";
import CodeFence from "./CodeFence.vue";
import InlineText from "./InlineText.vue";

const props = defineProps<{ text: string; compact?: boolean }>();
const parse = streamingMarkdown();
const blocks = computed(() => parse(props.text));
</script>

<template>
  <div class="prose" :class="{ 'is-compact': compact }">
    <template v-if="blocks">
      <template v-for="(block, i) in blocks" :key="i">
        <CodeFence v-if="block.kind === 'code'" :block="block" />
        <component :is="'h' + block.level" v-else-if="block.kind === 'heading'"><InlineText :nodes="block.children" /></component>
        <component :is="block.ordered ? 'ol' : 'ul'" v-else-if="block.kind === 'list'">
          <li v-for="(item, j) in block.items" :key="j"><InlineText :nodes="item" /></li>
        </component>
        <div v-else-if="block.kind === 'table'" class="table-wrap">
          <table>
            <thead><tr><th v-for="(cell, j) in block.headers" :key="j" :class="block.alignments[j]"><InlineText :nodes="cell" /></th></tr></thead>
            <tbody><tr v-for="(row, n) in block.rows" :key="n">
              <td v-for="(cell, j) in row" :key="j" :class="block.alignments[j]"><InlineText :nodes="cell" /></td>
            </tr></tbody>
          </table>
        </div>
        <component :is="block.kind === 'blockquote' ? 'blockquote' : 'p'" v-else>
          <template v-for="(line, j) in block.lines" :key="j"><br v-if="j"><InlineText :nodes="line" /></template>
        </component>
      </template>
    </template>
    <span v-else>{{ text }}</span>
  </div>
</template>

<style scoped>
.prose {
  font-size: var(--font-size-body);
  line-height: 1.65;
  overflow-wrap: anywhere;
  user-select: text;
}
.prose.is-compact {
  font-size: 12px;
  line-height: 1.55;
}
.prose > * {
  margin: 0;
}
.prose > * + * {
  margin-top: 10px;
}
p,
blockquote,
span {
  white-space: pre-wrap;
}
h1,
h2,
h3,
h4,
h5,
h6,
th {
  font-weight: 650;
  color: var(--text-primary);
}
h1 {
  font-size: 1.32em;
}
h2 {
  font-size: 1.18em;
}
h3 {
  font-size: 1.06em;
}
blockquote {
  border-left: 3px solid var(--accent-border);
  color: var(--text-muted);
  background: var(--bg-surface-subtle);
  padding: 6px 12px;
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
}
ul,
ol {
  padding-left: 20px;
  list-style: disc;
}
ol {
  list-style: decimal;
}
li + li {
  margin-top: 3px;
}
.table-wrap {
  min-width: 0;
  min-height: 0;
  overflow: auto;
  border-radius: var(--radius-sm);
  border: 1px solid var(--divider);
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
th {
  background: var(--bg-chrome);
}
td,
th {
  border-bottom: 1px solid var(--border-hairline);
  border-right: 1px solid var(--border-hairline);
  padding: 6px 10px;
}
td:last-child,
th:last-child {
  border-right: 0;
}
tbody tr:last-child td {
  border-bottom: 0;
}
.left {
  text-align: left;
}
.center {
  text-align: center;
}
.right {
  text-align: right;
}
</style>
