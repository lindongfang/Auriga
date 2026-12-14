<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { toolDisplay, type Message } from "../../models";
import type { ToolOutput } from "../../actions/management";
import { isRunningOrErrorTimelineItem } from "../../../code/density";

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
  <details :open="expanded">
    <summary><span>工具调用</span> · {{ display.name }}
      <small v-if="!item.isComplete"> · 进行中</small>
      <small v-else-if="isRunningOrErrorTimelineItem(item)" class="warning"> · 可能失败</small>
      <small v-else>已完成</small>
    </summary>
    <template v-if="item.display">
      <p v-if="item.display.category || item.display.target">{{ item.display.category }} {{ item.display.target }}</p>
      <pre v-if="item.display.input != null" aria-label="工具输入">{{ item.display.input }}</pre>
      <pre v-if="item.display.output != null" aria-label="工具输出">{{ item.display.output }}</pre>
    </template>
    <pre>{{ full ? item.text : display.summary.previewText }}</pre>
    <button v-if="display.summary.isTruncated" :aria-expanded="full" @click="full = !full">
      {{ full ? "收起原文" : "展开原文" }} · {{ display.summary.totalLines }} 行
    </button>
    <template v-if="read">
      <button v-for="(id, i) of display.resources" :key="id" :disabled="loading" @click="load(id)">
        {{ active === id ? "重新加载" : "加载输出" }} {{ i + 1 }}
      </button>
      <pre v-if="output" aria-label="分段输出">{{ output }}</pre>
      <p v-if="status" role="status">{{ status }}</p>
      <button v-if="more" @click="load(active, true)">继续读取</button>
    </template>
  </details>
</template>

<style scoped>
details { border: 1px solid var(--divider); padding: 10px 14px; border-radius: 10px; }
summary { cursor: pointer; font-size: 13px; color: var(--text-muted); }
small { margin-inline-start: 6px; }
.warning { color: var(--warning); }
pre { margin-top: 8px; max-height: 196px; overflow: auto; white-space: pre-wrap;
  overflow-wrap: anywhere; font: 13px/1.65 var(--font-mono); user-select: text; }
button { padding: 5px 8px; margin: 6px 6px 0 0; border-radius: 6px; color: var(--accent); background: var(--row-selected); font-size: 13px; }
button:disabled { opacity: .55; }
p { font-size: 12px; margin-top: 6px; color: var(--text-muted); }
</style>
