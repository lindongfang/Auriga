<script setup lang="ts">
import { computed } from "vue";
import { streamingMarkdown } from "../../markdown/parser";
import CodeFence from "./CodeFence.vue";
import InlineText from "./InlineText.vue";

const props = defineProps<{ text: string }>();
const parse = streamingMarkdown();
const blocks = computed(() => parse(props.text));
</script>

<template>
  <div class="prose">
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
.prose { line-height: 1.75; overflow-wrap: anywhere; }
.prose > * + * { margin-top: 12px; }
p, blockquote, span { white-space: pre-wrap; }
h1, h2, h3, h4, h5, h6, th { font-weight: 600; }
h1 { font-size: 1.4em; }
h2 { font-size: 1.2em; }
blockquote { border-left: 3px solid var(--divider); color: var(--text-muted); padding-left: 14px; }
ul, ol { padding-left: 22px; list-style: disc; }
ol { list-style: decimal; }
.table-wrap { overflow: auto; }
td, th { border: 1px solid var(--divider); padding: 6px 12px; }
.left { text-align: left; }
.center { text-align: center; }
.right { text-align: right; }
</style>
