<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { toolDisplay, type Message } from "../../models";
import type { ToolOutput } from "../../actions/management";
import { isRunningOrErrorTimelineItem } from "../../../code/density";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ item: Message; expanded?: boolean | undefined; read?: ToolOutput | undefined }>();
const display = computed(() => toolDisplay(props.item.text));
const full = ref(false);
const active = ref("");
const output = ref("");
const status = ref("");
const loading = ref(false);
const more = ref(false);
let controller: AbortController | undefined;
let pages: ReturnType<ToolOutput> | undefined;

function reset() {
  controller?.abort();
  controller = undefined;
  pages = undefined;
  active.value = output.value = status.value = "";
  full.value = loading.value = more.value = false;
}
watch([() => props.item, () => props.read], reset, { flush: "sync" });
onBeforeUnmount(reset);

async function load(id: string, next = false) {
  if (loading.value || !props.read) return;
  if (!next) {
    reset();
    active.value = id;
    controller = new AbortController();
    pages = props.read(props.item, id, controller.signal);
  }
  if (!controller || !pages) return;
  const { signal } = controller;
  loading.value = true;
  more.value = false;
  status.value = "正在读取…";
  try {
    const result = await pages.next();
    if (signal.aborted) return;
    if (result.done) { reset(); return; }
    const part = result.value;
    output.value += part.text;
    more.value = part.more;
    status.value = part.capped ? "已达 256 KiB 展示上限，仍有内容未读取" :
      part.more ? "已读取 " + part.offset + " / " + part.total + " 字节" : "读取完成 · " + part.total + " 字节";
  } catch {
    if (!signal.aborted) status.value = "读取失败，请重新加载。";
  } finally {
    if (!signal.aborted) loading.value = false;
  }
}
</script>

<template>
  <details :open="expanded" class="tool-card"
           :class="{ 'is-running': !item.isComplete, 'is-error': item.isComplete && isRunningOrErrorTimelineItem(item) }">
    <summary>
      <span class="tool-spark"><WorkbenchIcon name="terminal" :size="12" /></span>
      <span class="tool-label"><span class="tool-tag">工具调用</span> · {{ display.name }}</span>
      <WorkbenchIcon name="chevron-right" :size="11" class="tool-caret" />
      <small v-if="!item.isComplete" class="running"> · 进行中</small>
      <small v-else-if="isRunningOrErrorTimelineItem(item)" class="warning"> · 可能失败</small>
      <small v-else class="done">已完成</small>
    </summary>
    <div class="tool-body">
      <pre>{{ full ? item.text : display.summary.previewText }}</pre>
      <div v-if="display.summary.isTruncated || (read && display.resources.length)" class="tool-controls">
        <button v-if="display.summary.isTruncated" :aria-expanded="full" @click="full = !full">
          {{ full ? "收起原文" : "展开原文" }} · {{ display.summary.totalLines }} 行
        </button>
        <template v-if="read">
          <button v-for="(id, i) of display.resources" :key="id" :disabled="loading" @click="load(id)">
            {{ active === id ? "重新加载" : "加载输出" }} {{ i + 1 }}
          </button>
        </template>
      </div>
      <template v-if="read">
        <pre v-if="output" class="chunk-out" aria-label="分段输出">{{ output }}</pre>
        <p v-if="status" role="status">{{ status }}</p>
        <button v-if="more" class="more-btn" @click="load(active, true)">继续读取</button>
      </template>
    </div>
  </details>
</template>

<style scoped>
.tool-card {
  border-radius: 7px;
  border: 0;
  background: transparent;
}

summary {
  list-style: none;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  cursor: pointer;
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--text-secondary);
  user-select: none;
  display: flex;
  align-items: center;
  gap: 7px;
  transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}
summary::-webkit-details-marker {
  display: none;
}
summary:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.tool-card.is-running > summary {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-primary);
}

.tool-card.is-error > summary {
  background: var(--rose-soft);
  border-color: var(--rose-border);
  color: var(--danger-text);
}

.tool-spark {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.tool-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tool-tag {
  font-family: var(--font-sans);
  font-weight: 550;
  color: var(--text-secondary);
}

.tool-name {
  color: var(--text-primary);
}

.tool-caret {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.tool-card[open] > summary .tool-caret {
  transform: rotate(90deg);
}

small {
  margin-left: auto;
  padding: 1px 6px;
  border-radius: 4px;
  font-family: var(--font-sans);
  font-size: 10.5px;
  font-weight: 550;
  flex-shrink: 0;
}
.running {
  color: var(--accent-text);
  background: var(--accent-soft);
}
.warning {
  color: var(--amber-text);
  background: var(--amber-soft);
}
.done {
  color: var(--text-muted);
  background: var(--bg-surface);
  font-weight: 450;
}

.tool-body {
  margin: 2px 4px 5px 22px;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--border-hairline);
  background: var(--bg-code);
}

pre {
  margin: 0;
  max-height: 176px;
  overflow: auto;
  padding: 0;
  border-radius: 0;
  background: transparent;
  border: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font: 11.5px/1.55 var(--font-mono);
  color: var(--text-secondary);
  user-select: text;
}

.chunk-out {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--border-hairline);
}

.tool-controls {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}

button {
  height: 25px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}
button:hover:not(:disabled) {
  background: var(--bg-surface-hover);
}

.more-btn {
  margin-top: 6px;
}

p {
  margin: 6px 0 0;
  font-size: 11.5px;
  color: var(--text-muted);
}
</style>
