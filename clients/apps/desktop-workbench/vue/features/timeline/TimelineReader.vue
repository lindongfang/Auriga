<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { runningParents, type OpenCard } from "../../shared/cards";
import { display } from "./display";
import { useAppearance, type Timeline } from "../../models";
import { bindWindow, WINDOW_SIZE } from "./window";
import type { ToolOutput } from "../../actions/management";
import MessageRow from "./MessageRow.vue";
import GateCard from "./GateCard.vue";
import type { Turn } from "../../actions/turn";
import type { ApprovalActions } from "../../actions/approval";

const props = defineProps<{ timeline: Timeline; openCard?: OpenCard; readTool?: ToolOutput | undefined; canLocate?: boolean; turn?: Turn | undefined; model?: string | null | undefined; revisionBlock?: string | null; forkable?: boolean; approvals: ApprovalActions | undefined }>();
const emit = defineEmits<{ locate: [path: string, origin: EventTarget | null]; earlier: []; fork: [origin: EventTarget | null]; inspect: [key: string, origin: HTMLElement, anchor: number] }>();
const box = ref<HTMLElement>();
const content = ref<HTMLElement>();
const bound = shallowRef<ReturnType<typeof bindWindow>>();
const pinned = ref(false);
const appearance = useAppearance();
const running = computed(() => {
  const history = props.timeline.history;
  void bound.value?.state.gates;
  return runningParents([...(history?.subagentIndex ?? []), ...props.timeline.index.delegations], history?.sessionId ?? "");
});
const entries = computed(() => {
  const state = bound.value?.state;
  if (!state) return [];
  const positions = new Map(state.cells.map((cell, i) => [cell.item.value, i]));
  return display(state.cells.map(cell => cell.item.value), appearance.mode, state.gates)
    .map(entry => ({
      key: JSON.stringify([entry.kind, entry.key, entry.kind === "item" ? entry.item.anchorSeq : null]),
      kind: entry.kind,
      usage: entry.kind === "item" ? entry.associatedTurnUsage : undefined,
      rows: (entry.kind === "item" ? [entry.item] : entry.items).map(item => {
        const i = positions.get(item)!;
        return { cell: state.cells[i]!, i };
      }),
    }));
});
function rowFor(key: string | undefined) {
  const i = bound.value?.state.cells.findIndex(c => c.key === key);
  return box.value?.querySelector<HTMLElement>(`article[aria-posinset="${(i ?? -1) + 1}"]`);
}
watch(() => [appearance.mode, appearance.width], () => { before(); after(); });
let anchor: { element: HTMLElement; offset: number; key: string | undefined } | undefined;
let updating = false;
let observer: ResizeObserver | undefined;
const live = () => props.timeline.mode === "following";

function capture() {
  const el = box.value;
  if (!el || updating) return;
  const top = el.getBoundingClientRect().top;
  const rows = Array.from(el.querySelectorAll<HTMLElement>("article[aria-posinset], summary[aria-posinset]"));
  const element = rows.find(row => {
    const rect = row.getBoundingClientRect();
    return rect.height > 0 && rect.bottom > top;
  });
  anchor = element ? { element, key: bound.value?.state.cells[Number(element.getAttribute("aria-posinset")) - 1]?.key,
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
  else if (anchor) {
    const element = el.contains(anchor.element) ? anchor.element : rowFor(anchor.key);
    const rect = element?.getBoundingClientRect();
    if (rect?.height) el.scrollTop += rect.top - el.getBoundingClientRect().top - anchor.offset;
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
  const row = rowFor(key);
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
        <button v-else-if="timeline.history && (timeline.restartEarlier || timeline.history.mainNextCursorTurn !== null || timeline.history.mainNextContinuation)"
                :disabled="timeline.reading || timeline.mode === 'recovering'" @click="earlier">加载更早消息</button>
        <p v-if="timeline.reading && !timeline.history" role="status">正在读取历史…</p>
        <p v-else-if="timeline.history && !bound.state.total">暂无历史消息</p>
        <template v-for="entry in entries" :key="entry.key">
          <MessageRow :running="running" :open-card="openCard" :read-tool="readTool" v-if="entry.kind === 'item'" :usage="entry.usage" :cell="entry.rows[0]!.cell" :position="entry.rows[0]!.i"
                      :can-locate="!!canLocate" @locate="(path, origin) => emit('locate', path, origin)"
                      :forkable="forkable" @fork="emit('fork', $event)" :model="model" :turn="turn" :revision-block="revisionBlock" :expanded="appearance.mode === 'expanded'"
                      :approvals="approvals" :gates="bound.state.gates"
                      @inspect="(key, origin, anchor) => emit('inspect', key, origin, anchor)" />
          <details v-else class="group">
            <summary :aria-posinset="entry.rows[0]!.i + 1">{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.rows.length + " 步工作流" : "只读探索 · " + entry.rows.length }}</summary>
            <MessageRow :running="running" :open-card="openCard" :read-tool="readTool" v-for="{ cell, i } in entry.rows" :key="JSON.stringify([cell.key, cell.item.value.anchorSeq])" :cell="cell" :position="i"
                        :approvals="approvals" :gates="bound.state.gates"
                        @inspect="(key, origin, anchor) => emit('inspect', key, origin, anchor)" />
          </details>
        </template>
        <button v-if="bound.state.start + WINDOW_SIZE < bound.state.total" @click="jump(bound.state.start + WINDOW_SIZE)">下一组消息</button>
        <GateCard :open-card="openCard" v-for="item in bound.state.children" :key="JSON.stringify([item.subagentSessionId, item.itemKey, item.lastItemEventSeq])" class="child-gate"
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
summary { cursor: pointer; color: var(--text-muted); font-size: 13px; }
.group, .child-gate { max-width: var(--reading-width); margin: 12px auto; overflow-wrap: anywhere; }
</style>
