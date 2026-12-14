<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, shallowRef } from "vue";
import type { ReadDetail } from "../../actions/management";
import { DetailReader, type DetailView } from "./detail-reader";
type HistoryStatus = Parameters<ReadDetail>[1]["status"];
const props = defineProps<{ item: Parameters<ReadDetail>[0]; field: Parameters<ReadDetail>[1]; read: ReadDetail }>();
const statusText: Record<HistoryStatus, string> = {
  complete: "完整", available: "可续读", source_missing: "来源缺失", write_gap: "写入缺口",
  truncated: "已裁剪", compacted: "已精简", read_failed: "读取失败", unknown: "未知",
};
const labels = {
  message: "消息", reasoning: "公开推理", tool_input: "工具输入", tool_output: "工具输出", diff_text: "文件差异",
};
const { item, field, read } = { ...props };
const box = ref<HTMLPreElement>();
const view = shallowRef<DetailView>();
let lastScroll = 0;
const reader = new DetailReader(field.status, offset => read(item, field, offset), next => {
  const previous = view.value?.segments ?? [];
  view.value = next;
  if (next.segments === previous) return;
  const shared = next.segments.length > 1 && next.segments.find(part => previous.includes(part));
  const anchor = shared && box.value?.querySelector('[data-segment="' + shared.index + '"]');
  const before = anchor ? anchor.getBoundingClientRect().top : 0;
  const scroll = box.value?.scrollTop ?? 0;
  void nextTick(() => {
    if (!box.value || view.value?.segments !== next.segments) return;
    box.value.scrollTop = anchor ? scroll + anchor.getBoundingClientRect().top - before : 0;
    lastScroll = box.value.scrollTop;
  });
});
view.value = reader.view;
onBeforeUnmount(() => reader.dispose());
const readable = !["source_missing", "write_gap", "unknown"].includes(field.status);
const first = () => view.value?.segments[0]?.index ?? -1;
const last = () => view.value?.segments.at(-1)?.index ?? -1;
function scroll() {
  const el = box.value;
  if (!el || !view.value?.expanded || view.value.busy || view.value.failed) return;
  const direction = el.scrollTop - lastScroll;
  lastScroll = el.scrollTop;
  if (direction > 0 && last() + 1 < view.value.count && el.scrollHeight - el.clientHeight - lastScroll < 160) {
    void reader.load(last() + 1, "forward");
  } else if (direction < 0 && first() > 0 && lastScroll < 160) {
    void reader.load(first() - 1, "backward");
  }
}
</script>

<template>
  <section v-if="view" data-testid="history-detail" :data-revision="field.revision"
           :data-next-offset="view.nextOffset ?? 'end'" :data-index="view.index" :aria-busy="view.busy || view.expanding">
    <span aria-live="polite" data-testid="detail-status" :data-status="view.failed ? 'read_failed' : view.status">
      {{ labels[field.field] }} · {{ view.failed ? "读取失败" : statusText[view.status] }}
      <template v-if="view.count"> · 已读 {{ view.count }} 段</template>
    </span>
    <button v-if="view.expanding" @click="reader.cancel()">取消展开</button>
    <template v-else-if="readable">
      <button v-if="view.failed" @click="reader.retry()">重试</button>
      <template v-else>
        <button v-if="first() > 0" :disabled="view.busy" @click="reader.load(first() - 1)">上一段</button>
        <button v-if="last() + 1 < view.count || view.nextOffset !== null" :disabled="view.busy" @click="reader.load(last() + 1)">
          {{ last() + 1 < view.count ? "下一段" : view.count ? "加载下一段" : "读取详情" }}
        </button>
        <button v-if="!view.expanded && (view.nextOffset !== null || view.count > 1)" :disabled="view.busy" @click="reader.expand()">完整展开</button>
      </template>
    </template>
    <pre v-if="view.segments.length" ref="box" data-testid="detail-window" tabindex="0" @scroll="scroll"><span v-for="part in view.segments" :key="part.index" :data-segment="part.index">{{ part.body }}</span></pre>
  </section>
</template>

<style scoped>
section { margin-block: 12px; overflow-wrap: anywhere; }
button { color: var(--accent); padding: 6px; }
pre { white-space: pre-wrap; overflow: auto; max-height: min(45vh, 28rem); overflow-anchor: none; font-family: var(--font-mono); }
</style>
