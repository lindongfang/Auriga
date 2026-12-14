<script setup lang="ts">
import { computed, nextTick, onMounted, onBeforeUnmount, ref, watch } from "vue";
import type { Message, Timeline } from "../../models";
import { reliableAgents, type CardTarget } from "../../shared/cards";
import { ChildTimeline } from "../timeline";
import type { Management } from "../sessions";
import type { Snapshot } from "./files";

type Agent = NonNullable<Message["delegation"]>;
const props = defineProps<{ initial?: Extract<CardTarget, { kind: "agent" }> | undefined; timeline: Timeline; live: readonly Agent[]; actions: Management }>();
const emit = defineEmits<{ close: []; file: [event: Event, files: Snapshot[], index: number] }>();
const summaries = computed(() => [...(props.timeline.history?.subagentIndex ?? []), ...props.live]);
const unavailable = computed(() => summaries.value.filter(a => !a.delegationId?.trim() || !a.subagentSessionId?.trim()));
const list = computed(() => reliableAgents(summaries.value, props.timeline.history?.sessionId ?? ""));
const selected = ref<{ id: string; scope: string }>();
const agent = computed(() => list.value.find(a => a.delegationId === selected.value?.id &&
  a.subagentSessionId === selected.value.scope));
const direct = ref(!!props.initial);
onMounted(() => {
  const target = props.initial;
  if (!target) return;
  const match = list.value.find(a => a.subagentSessionId === target.scope &&
    (!target.delegation || a.delegationId === target.delegation));
  if (match) select(match);
});
const scope = computed(() => agent.value?.subagentSessionId);
const history = computed(() => {
  const records = props.timeline.history?.subagentTimelines;
  return records && scope.value && Object.hasOwn(records, scope.value) ? records[scope.value] : undefined;
});
const root = ref<HTMLElement>();
const title = ref<HTMLElement>();
const busy = ref(false);
const failed = ref(false);
let request: AbortController | undefined;
let trigger: HTMLElement | undefined;
function cancel() {
  request?.abort();
  request = undefined;
  busy.value = false;
}
onBeforeUnmount(cancel);
async function load() {
  if (!scope.value || busy.value) return;
  const current = new AbortController();
  request = current;
  busy.value = true;
  failed.value = false;
  const ok = await props.actions.review.child(scope.value, current.signal);
  if (request !== current) return;
  failed.value = !ok;
  busy.value = false;
  request = undefined;
}
function select(item: Agent, origin?: EventTarget | null) {
  if (origin instanceof HTMLElement) trigger = origin;
  selected.value = { id: item.delegationId, scope: item.subagentSessionId };
  void nextTick(() => title.value?.focus());
}
watch(() => props.timeline.childEpoch, () => {
  if (!busy.value) return;
  cancel();
  failed.value = true;
}, { flush: "sync" });
watch(scope, (id, _, cleanup) => {
  if (id) cleanup(props.actions.review.expand(id));
  cancel();
  failed.value = false;
  if (id && !history.value?.hasLoadedHistory) void load();
}, { flush: "sync" });
function escape() {
  if (direct.value) { emit("close"); return true; }
  if (!selected.value) return false;
  const index = list.value.findIndex(a => a === agent.value);
  selected.value = undefined;
  void nextTick(() => (root.value?.querySelectorAll<HTMLElement>(".agent")[index] ?? trigger)?.focus());
  return true;
}
defineExpose({ escape });
function step(e: KeyboardEvent) {
  if (!agent.value || e.isComposing || e.altKey || e.ctrlKey || e.metaKey ||
      !(e.target instanceof HTMLElement) || e.target.closest("input,textarea,[contenteditable]") ||
      !["[", "]"].includes(e.key)) return;
  e.preventDefault();
  const next = list.value[list.value.indexOf(agent.value) + (e.key === "[" ? -1 : 1)];
  if (next) select(next);
}
</script>

<template>
  <section ref="root" @keydown="step">
    <template v-if="!agent">
      <p v-if="direct || selected" role="alert">子代理来源不可用，请返回核对</p>
      <p v-if="!summaries.length">暂无子代理记录</p>
      <p v-for="(item, i) in unavailable" :key="i">{{ item.title || "未命名子代理" }} · {{ item.status }} · 标识不可用</p>
      <button v-for="item in list" :key="item.delegationId" class="agent" @click="select(item, $event.currentTarget)">
        {{ item.title || "未命名子代理" }} · {{ item.status || "未知" }}
      </button>
    </template>
    <template v-else>
      <button @click="direct = false; escape()">返回子代理列表</button>
      <h3 ref="title" tabindex="-1">{{ agent.title || "未命名子代理" }} · {{ agent.status || "未知" }}</h3>
      <small>{{ agent.subagentSessionId }} · [ / ] 切换</small>
      <p v-if="agent.status === 'running'">随主回合统一取消</p>
      <p v-if="history?.hasWriteGap" role="alert">子代理历史存在写入缺口</p>
      <p v-if="failed" role="alert">子代理历史读取失败</p>
      <p v-if="busy" role="status">正在读取子代理历史…</p>
      <button data-testid="subagent-modal-load-more" :disabled="timeline.mode === 'recovering'" v-else-if="failed || history?.nextCursorTurn != null || history?.nextContinuation" @click="load">{{ failed ? "重试" : "加载更多消息" }}</button>
      <ChildTimeline :read-detail="actions.review.detail" :read-tool="actions.review.toolOutput" :key="agent.subagentSessionId" :timeline="timeline" :scope="agent.subagentSessionId"
                     @file="(event, files, i) => emit('file', event, files, i)" />
    </template>
  </section>
</template>

<style scoped>
button { padding: 7px 10px; background: var(--bg-input); border-radius: 8px; margin-block: 4px; }
.agent { display: block; width: 100%; text-align: left; overflow-wrap: anywhere; }
button:hover { background: var(--bg-surface-hover); }
small { color: var(--text-muted); }
[role=alert] { color: var(--warning); }
</style>
