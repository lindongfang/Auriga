<script setup lang="ts">
import { ref, watch } from "vue";
import type { MarkdownBlockNode } from "../../markdown/parser";

const props = defineProps<{ block: Extract<MarkdownBlockNode, { kind: "code" }> }>();
const label = ref("复制代码");
watch(() => props.block.code, () => { label.value = "复制代码"; });
async function copy() {
  const code = props.block.code;
  try {
    await navigator.clipboard.writeText(code);
    if (code === props.block.code) label.value = "已复制";
  } catch {
    if (code === props.block.code) label.value = "复制失败，请手动复制";
  }
}
</script>

<template>
  <div class="fence">
    <header>
      <span>{{ block.language || "代码" }}</span>
      <span v-if="block.unclosed">输出中…</span>
      <button type="button" aria-live="polite" @click="copy">{{ label }}</button>
    </header>
    <pre><code><template v-for="(line, i) in block.tokenizedLines" :key="i"><template v-if="i">{{ "\n" }}</template><span v-for="(token, j) in line" :key="j" :class="'tok-' + token.kind">{{ token.text }}</span></template></code></pre>
  </div>
</template>

<style scoped>
.fence { background: var(--bg-code); border-radius: 10px; overflow: hidden; }
header { display: flex; gap: 10px; align-items: center; color: var(--text-muted); font-size: 12px; padding: 6px 12px; border-bottom: 1px solid var(--divider); }
header span:first-child { min-width: 0; overflow-wrap: anywhere; }
button { margin-left: auto; color: var(--accent); padding: 4px; }
pre { overflow: auto; padding: 14px; font: 13px/1.65 var(--font-mono); white-space: pre; }
.tok-kw, .tok-prop { color: var(--accent); }
.tok-str { color: var(--positive); }
.tok-cmt { color: var(--text-muted); font-style: italic; }
.tok-fn, .tok-typ, .tok-num { color: var(--warning); }
</style>
