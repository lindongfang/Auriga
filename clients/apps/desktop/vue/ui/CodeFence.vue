<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import type { MarkdownBlockNode } from "../../markdown/parser";
import { useClipboard } from "./clipboard";

const props = defineProps<{ block: Extract<MarkdownBlockNode, { kind: "code" }> }>();
const clipboard = useClipboard();
const label = ref("复制代码");
let copyTicket = 0;
watch(() => props.block.code, () => {
  copyTicket++;
  label.value = "复制代码";
});
onBeforeUnmount(() => { copyTicket++; });
async function copy() {
  const code = props.block.code;
  const current = ++copyTicket;
  try {
    await clipboard.writeText(code);
    if (current === copyTicket && code === props.block.code) label.value = "已复制";
  } catch {
    if (current === copyTicket && code === props.block.code) label.value = "复制失败，请手动复制";
  }
}
</script>

<template>
  <div class="fence">
    <header>
      <span class="lang mono">{{ block.language || "代码" }}</span>
      <span v-if="block.unclosed" class="streaming">输出中…</span>
      <button type="button" aria-live="polite" @click="copy">{{ label }}</button>
    </header>
    <pre><code><template v-for="(line, i) in block.tokenizedLines" :key="i"><template v-if="i">{{ "\n" }}</template><span v-for="(token, j) in line" :key="j" :class="'tok-' + token.kind">{{ token.text }}</span></template></code></pre>
  </div>
</template>

<style scoped>
.fence {
  background: var(--bg-code);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  overflow: hidden;
}

header {
  display: flex;
  gap: 10px;
  align-items: center;
  color: var(--text-muted);
  background: var(--bg-chrome);
  font-size: 11.5px;
  padding: 5px 12px;
  border-bottom: 1px solid var(--border-hairline);
}

.lang {
  min-width: 0;
  overflow-wrap: anywhere;
  font-weight: 550;
  color: var(--text-secondary);
}

.streaming {
  color: var(--accent-text);
}

button {
  margin-left: auto;
  height: 22px;
  padding: 0 8px;
  border-radius: var(--radius-xs);
  font-size: var(--font-size-xs);
  font-weight: 550;
  color: var(--text-secondary);
}

@media (hover: hover) and (pointer: fine) {
  button:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
}

pre {
  margin: 0;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 12px 14px;
  font: 12.5px/1.65 var(--font-mono);
  white-space: pre;
  color: var(--text-primary);
}

.tok-kw,
.tok-prop {
  color: var(--tok-kw);
}
.tok-str {
  color: var(--tok-str);
}
.tok-cmt {
  color: var(--tok-cmt);
  font-style: italic;
}
.tok-fn,
.tok-typ {
  color: var(--tok-typ);
}
.tok-num {
  color: var(--tok-num);
}
</style>
