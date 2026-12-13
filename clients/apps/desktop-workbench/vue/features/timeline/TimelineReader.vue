<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Timeline } from "../../models";
import { bindWindow, WINDOW_SIZE } from "./window";
import MessageRow from "./MessageRow.vue";
import GateCard from "./GateCard.vue";
import type { ApprovalActions } from "../../actions/approval";

const props = defineProps<{ timeline: Timeline; approvals: ApprovalActions | undefined }>();
const emit = defineEmits<{ earlier: []; inspect: [key: string, origin: HTMLElement] }>();
const box = ref<HTMLElement>();
const content = ref<HTMLElement>();
const bound = shallowRef<ReturnType<typeof bindWindow>>();
const pinned = ref(false);
let anchor: { element: HTMLElement; offset: number; key: string | undefined } | undefined;
let updating = false;
let observer: ResizeObserver | undefined;
const live = () => props.timeline.mode === "following";

function capture() {
  const el = box.value;
  if (!el || updating) return;
  const top = el.getBoundingClientRect().top;
  const rows = Array.from(el.querySelectorAll<HTMLElement>("article"));
  const i = rows.findIndex(row => row.getBoundingClientRect().bottom > top);
  const element = rows[i];
  anchor = element ? { element, key: bound.value?.state.cells[i]?.key,
    offset: element.getBoundingClientRect().top - top } : undefined;
}
function scroll() {
  const el = box.value;
  const state = bound.value?.state;
  if (!el || !state || updating) return;
  pinned.value = live() && state.start + state.cells.length >= state.total &&
    el.scrollHeight - el.scrollTop - el.clientHeight < 4;
  capture();
}
function restore() {
  const el = box.value;
  if (!el) return;
  if (pinned.value) el.scrollTop = el.scrollHeight;
  else if (anchor && el.contains(anchor.element)) {
    el.scrollTop += anchor.element.getBoundingClientRect().top - el.getBoundingClientRect().top - anchor.offset;
  }
  updating = false;
  capture();
}
function before() {
  capture();
  updating = true;
  return { bottom: pinned.value, key: anchor?.key };
}
function after() { void nextTick(restore); }
function schedule(flush: () => void) {
  const token = requestAnimationFrame(flush);
  return () => cancelAnimationFrame(token);
}
watch(() => props.timeline.index, index => {
  bound.value?.dispose();
  anchor = undefined;
  updating = true;
  pinned.value = live() || props.timeline.mode === "recovering";
  bound.value = bindWindow(index, schedule, before, after);
}, { immediate: true });
watch(() => props.timeline.mode, mode => {
  if (mode === "following" && !anchor) pinned.value = true;
  if (mode === "snapshot") pinned.value = false;
  after();
});
function jump(start: number, bottom = false) {
  updating = true;
  anchor = undefined;
  pinned.value = bottom && live();
  bound.value?.show(start);
  void nextTick(() => {
    if (box.value) box.value.scrollTop = bottom ? box.value.scrollHeight : 0;
    updating = false;
    capture();
  });
}
const targets = computed(() => {
  const gates = bound.value?.state.gates;
  if (!gates) return [];
  return [...gates.pendingApprovals, ...gates.pendingElicitations].flatMap(entry => {
    const child = bound.value!.state.children.findIndex(item => item.itemKey === entry.itemKey &&
      item.subagentSessionId === entry.subagentSessionId);
    const position = props.timeline.index.position(null, entry.itemKey);
    if (child < 0 && position === undefined) return [];
    return [{ id: JSON.stringify([entry.subagentSessionId, entry.itemKey]), key: entry.itemKey, child, position }];
  });
});
let lastTarget: string | undefined;
async function locate() {
  const keys = targets.value;
  const target = keys[(keys.findIndex(t => t.id === lastTarget) + 1) % keys.length];
  if (!target) return;
  const { key, position, child } = target;
  lastTarget = target.id;
  if (child >= 0) {
    pinned.value = false;
    const el = box.value?.querySelectorAll<HTMLElement>(".child-gate")[child];
    el?.scrollIntoView({ block: "start" });
    el?.focus({ preventScroll: true });
    return;
  }
  if (position === undefined) return;
  jump(position);
  await nextTick();
  const i = bound.value?.state.cells.findIndex(c => c.key === key);
  if (i === undefined || i < 0) return;
  const row = box.value?.querySelectorAll("article")[i];
  row?.scrollIntoView({ block: "start" });
  row?.querySelector<HTMLElement>(".decision")?.focus({ preventScroll: true });
}
function earlier() {
  pinned.value = false;
  capture();
  emit("earlier");
}
onMounted(() => {
  observer = new ResizeObserver(() => { if (!updating) restore(); });
  if (content.value) observer.observe(content.value);
  restore();
});
onBeforeUnmount(() => {
  observer?.disconnect();
  bound.value?.dispose();
});
</script>

<template>
  <template v-if="bound">
    <div v-if="bound.state.gates.pendingApprovals.length || bound.state.gates.pendingElicitations.length" class="notice" role="status">
      待审批 {{ bound.state.gates.pendingApprovals.length }} · 待回答 {{ bound.state.gates.pendingElicitations.length }}
      <button v-if="targets.length" @click="locate">定位待办</button>
    </div>
    <div ref="box" class="reader" tabindex="0" aria-label="消息时间线" @scroll="scroll">
      <div ref="content">
        <button v-if="bound.state.start" @click="jump(bound.state.start - WINDOW_SIZE)">上一组消息</button>
        <button v-else-if="timeline.history && timeline.history.mainNextCursorTurn !== null"
                :disabled="timeline.reading || timeline.mode === 'recovering'" @click="earlier">加载更早消息</button>
        <p v-if="timeline.reading && !timeline.history" role="status">正在读取历史…</p>
        <p v-else-if="timeline.history && !bound.state.total">暂无历史消息</p>
        <MessageRow v-for="cell in bound.state.cells" :key="cell.key" :cell="cell"
                    :approvals="approvals" :gates="bound.state.gates"
                    @inspect="(key, origin) => emit('inspect', key, origin)" />
        <button v-if="bound.state.start + WINDOW_SIZE < bound.state.total" @click="jump(bound.state.start + WINDOW_SIZE)">下一组消息</button>
        <GateCard v-for="item in bound.state.children" :key="item.lastItemEventSeq" class="child-gate"
                  :item="item" :actions="approvals" :gates="bound.state.gates" />
      </div>
    </div>
    <button v-if="(live() && !pinned) || bound.state.start + WINDOW_SIZE < bound.state.total"
            class="latest" @click="jump(Infinity, true)">回到最新</button>
  </template>
</template>

<style scoped>
.reader { flex: 1; overflow: auto; overflow-anchor: none; padding: 12px clamp(4px, 4vw, 52px); }
.reader > div { display: flow-root; }
p, .notice { padding: 8px 4px; color: var(--text-muted); font-size: 13px; }
.notice { color: var(--warning); }
button { padding: 6px 12px; color: var(--accent); background: var(--bg-sidebar); border-radius: 8px; font-size: 13px; }
.latest { align-self: center; }
.child-gate { max-width: 760px; margin: 12px auto; overflow-wrap: anywhere; }
</style>
