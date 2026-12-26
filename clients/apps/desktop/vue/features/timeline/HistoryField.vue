<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from "vue";
import {
  DetailInvalidated, detailBlock, detailError, detailName, detailWindow, isRetainedMessage,
  type DetailDirection, type DetailRef, type ReadHistoryDetail,
} from "../../actions/history-detail";
import type { Message } from "../../models";

const props = defineProps<{ item: Message; reference: DetailRef; read?: ReadHistoryDetail | undefined }>();
const field = computed(() => detailName(props.reference.field) || "未知字段");
const retained = computed(() => isRetainedMessage(props.item, props.reference));
const block = computed(() => (!retained.value && detailBlock(props.reference)) || (!props.read ? "当前无法读取" : ""));
type Mode = DetailDirection | "all";
type Reader = ReturnType<typeof detailWindow>;

const view = shallowRef<ReturnType<Reader["view"]>>();
const body = ref<HTMLElement>();
const open = ref(false);
const loading = ref(false);
const error = ref("");
const progress = computed(() => {
  const count = view.value?.progress ?? 0;
  if (view.value?.done) return (retained.value ? "保留内容读取完成" : "读取完成") + " · " + count + " 字节";
  const total = props.reference.rawBytes;
  return "已读 " + count + (total == null ? " 字节 · 总长度未知" : " / " + total + " 字节");
});
let reader: Reader | undefined;
let controller: AbortController | undefined;
let retry: Mode = "next";
let lastTop = 0;

function stop() {
  if (controller && retry === "all") view.value = reader?.view();
  controller?.abort();
  controller = undefined;
  loading.value = false;
  error.value = "已取消读取。";
}

function reset() {
  stop();
  reader = undefined;
  view.value = undefined;
  open.value = false;
  error.value = "";
  lastTop = 0;
}

watch([() => props.item, () => props.reference, () => props.read], reset, { flush: "sync" });
onBeforeUnmount(reset);
onDeactivated(reset);

async function load(mode: Mode) {
  if (!props.read || block.value || loading.value) return;
  reader ??= detailWindow(props.item, props.reference, props.read);
  const session = reader;
  controller = new AbortController();
  const { signal } = controller;
  open.value = loading.value = true;
  error.value = "";
  retry = mode;
  let buffered = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  function publish() {
    clearTimeout(timer);
    buffered = 0;
    if (!signal.aborted) view.value = session.view();
  }
  try {
    do {
      const result = await session.move(mode === "previous" ? "previous" : "next", signal);
      if (signal.aborted) return;
      // 自动展开时避免每段都重排长行。满窗先渲染再取下一段，慢回执不阻塞已有内容。
      if (mode === "all" && result.pages.at(-1)?.more) {
        buffered++;
        if (buffered === 1) timer = setTimeout(publish, 120);
        if (buffered === result.pages.length) {
          publish();
          await nextTick();
        }
        continue;
      }
      // 换窗前后保持仍在窗口内的文本位置，避免前插或回收导致阅读位置跳动。
      const anchor = mode === "all" ? undefined :
        mode === "previous" ? body.value?.firstElementChild : body.value?.lastElementChild;
      const before = anchor?.getBoundingClientRect().top;
      view.value = result;
      await nextTick();
      if (signal.aborted) return;
      const el = body.value;
      if (el) {
        if (mode === "all" && result.earlier) el.scrollTop = el.scrollHeight;
        else if (before != null && anchor?.isConnected) el.scrollTop += anchor.getBoundingClientRect().top - before;
        lastTop = el.scrollTop;
      }
      break;
    } while (!signal.aborted);
  } catch (failure) {
    if (signal.aborted) return;
    if (failure instanceof DetailInvalidated) {
      reader = undefined;
      view.value = undefined;
      retry = "next";
    } else if (buffered) publish();
    error.value = detailError(failure);
  } finally {
    clearTimeout(timer);
    if (!signal.aborted) {
      loading.value = false;
      controller = undefined;
    }
  }
}

function scroll() {
  const el = body.value;
  if (!el || loading.value || error.value) return;
  const top = el.scrollTop;
  const previous = lastTop;
  lastTop = top;
  if (top < previous && top <= 32 && view.value?.earlier) void load("previous");
  if (top > previous && el.scrollHeight - top - el.clientHeight <= 32 && view.value?.later) void load("next");
}
</script>

<template>
  <section class="history-field" :class="{ expanded: open }" :aria-label="field + '详情'">
    <div class="controls">
      <span>{{ field }}预览</span>
      <span v-if="retained" class="field-warning">原文已裁剪 · 丢弃 {{ reference.discardedBytes }} 字节</span>
      <span v-if="block" class="field-warning">{{ block }}</span>
      <template v-else>
        <button type="button" :aria-expanded="open" @click="open ? reset() : load('next')">
          {{ (open ? "收起" : "展开") + (retained ? "保留正文" : field) }}
        </button>
        <span v-if="!open">{{ reference.rawBytes == null ? "总长度未知" : reference.rawBytes + " 字节" }}</span>
        <span v-else class="progress">{{ progress }}</span>
        <button v-if="loading" type="button" @click="stop">取消读取</button>
        <button v-else-if="error" type="button" @click="load(retry)">重试</button>
        <template v-else-if="open">
          <button v-if="view?.earlier" type="button" @click="load('previous')">上一段</button>
          <button v-if="view?.later" type="button" @click="load('next')">下一段</button>
          <button v-else-if="!view?.done" type="button" @click="load('next')">继续读取</button>
          <button v-if="!view?.done" type="button" @click="load('all')">
            {{ retained ? "展开全部保留内容" : "完整展开" }}
          </button>
        </template>
      </template>
    </div>
    <div v-if="loading || error" role="status" :class="{ 'field-warning': error }">{{ error || "正在读取…" }}</div>
    <pre v-if="view?.pages.length" ref="body" class="selectable-content" tabindex="0" :aria-label="retained ? '保留正文' : field + '原文'"
         @scroll.passive="scroll"><span v-for="page in view.pages" :key="page.position.offset">{{ page.text }}</span></pre>
    <span v-if="view?.done && view.progress === 0">原文为空</span>
  </section>
</template>

<style scoped>
.history-field {
  min-width: 0;
  min-height: 0;
  max-width: 100%;
  color: var(--text-secondary);
}
.history-field.expanded { width: 100%; }
.controls {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
  padding-inline: 6px;
}
.progress { font-variant-numeric: tabular-nums; }
.field-warning { color: var(--amber-text); }
button {
  padding: 4px 6px;
  border-radius: var(--radius-sm);
  color: var(--accent-text);
  font-weight: 550;
}
button:focus-visible, pre:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}
@media (hover: hover) and (pointer: fine) {
  button:hover { background: var(--bg-surface-hover); }
}
@media (pointer: coarse) {
  button { min-height: var(--control-height); }
}
pre {
  contain: inline-size;
  min-width: 0;
  min-height: 0;
  max-height: min(32vh, 18rem);
  margin: 4px 0;
  padding: 8px;
  overflow: auto;
  overflow-anchor: none;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  color: var(--text-primary);
  font: 12px/1.55 var(--font-mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  word-break: break-all;
  user-select: text;
}
</style>
