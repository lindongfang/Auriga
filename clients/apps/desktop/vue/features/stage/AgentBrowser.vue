<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Message, Timeline } from "../../models";
import { agentStatus, reliableAgents, type CardTarget } from "../../shared/cards";
import { ChildTimeline } from "../timeline";
import type { Management } from "../sessions";
import type { Snapshot } from "./files";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

type Agent = NonNullable<Message["delegation"]>;
const props = defineProps<{
  initial?: Extract<CardTarget, { kind: "agent" }> | undefined;
  timeline: Timeline;
  live: readonly Agent[];
  actions: Management;
  harness?: string | null | undefined;
}>();
const emit = defineEmits<{
  close: [];
  detailChange: [opened: boolean];
  file: [event: Event, files: Snapshot[], index: number];
  select: [page: string];
}>();

const turnMap = shallowRef<ReadonlyMap<string, number>>(new Map());
const seqTurns = shallowRef<readonly { seq: number; turn: number }[]>([]);

function syncDelegationTurns() {
  const index = props.timeline.index;
  const map = new Map<string, number>();
  const anchors: { seq: number; turn: number }[] = [];
  const total = index.range(null, 0, 0).total;
  for (let i = 0; i < total; i += 128) {
    for (const row of index.range(null, i, 128).items) {
      const turn = typeof row.turnIndex === "number" && row.turnIndex > 0 ? row.turnIndex : 1;
      anchors.push({ seq: row.anchorSeq, turn });
      if (row.kind === "subagent_delegation" && row.delegation) {
        if (row.delegation.delegationId) map.set("d:" + row.delegation.delegationId, turn);
        if (row.delegation.subagentSessionId) map.set("s:" + row.delegation.subagentSessionId, turn);
      }
    }
  }
  turnMap.value = map;
  seqTurns.value = anchors;
}

syncDelegationTurns();
const stopTurns = props.timeline.index.subscribe(change => {
  if (change.kind === "reset" || change.scope === null) {
    syncDelegationTurns();
  }
});

function turnLabel(item: Agent & { parentAnchorSeq?: number | null }): string {
  const byDel = item.delegationId ? turnMap.value.get("d:" + item.delegationId) : undefined;
  if (byDel) return `第 ${byDel} 轮`;
  const byScope = item.subagentSessionId ? turnMap.value.get("s:" + item.subagentSessionId) : undefined;
  if (byScope) return `第 ${byScope} 轮`;
  const parentSeq = item.parentAnchorSeq;
  if (typeof parentSeq === "number" && seqTurns.value.length) {
    let best = 1;
    for (const entry of seqTurns.value) {
      if (entry.seq <= parentSeq) best = entry.turn;
      else break;
    }
    return `第 ${best} 轮`;
  }
  return "第 1 轮";
}

const summaries = computed(() => [...(props.timeline.history?.subagentIndex ?? []), ...props.live]);
const unavailable = computed(() => summaries.value.filter(a => !a.delegationId?.trim() || !a.subagentSessionId?.trim()));
const list = computed(() => reliableAgents(summaries.value, props.timeline.history?.sessionId ?? ""));
const selected = ref<{ id: string; scope: string }>();
const agent = computed(() => list.value.find(a => a.delegationId === selected.value?.id &&
  a.subagentSessionId === selected.value.scope));
watch(agent, val => emit("detailChange", !!val), { immediate: true });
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
onBeforeUnmount(() => {
  stopTurns();
  cancel();
});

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

watch([() => props.timeline, scope], ([timeline, id], _, cleanup) => {
  cancel();
  failed.value = false;
  if (!id) return;
  timeline.expandedScopes.add(id);
  cleanup(() => timeline.expandedScopes.delete(id));
  if (!history.value?.hasLoadedHistory) void load();
}, { flush: "sync" });
watch(() => props.timeline.mode, mode => {
  if (mode === "recovering") cancel();
  if (mode === "following" && scope.value && !history.value?.hasLoadedHistory) void load();
});

function escape() {
  if (direct.value) { emit("close"); return true; }
  if (!selected.value) return false;
  const index = list.value.findIndex(a => a === agent.value);
  selected.value = undefined;
  void nextTick(() => (root.value?.querySelectorAll<HTMLElement>("button.agent")[index] ?? trigger)?.focus());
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

function statusTone(status?: string) {
  if (status === "running") return "is-running";
  if (status === "completed") return "is-done";
  if (status === "failed") return "is-failed";
  return "";
}

function statusLabel(status?: string) {
  if (!status) return "未知";
  return (agentStatus as Record<string, string>)[status] ?? status;
}
</script>

<template>
  <section ref="root" class="agent-browser" :class="{ 'is-list': !agent }" @keydown="step">
    <template v-if="!agent">
      <p v-if="direct || selected" class="agent-alert" role="alert">子代理来源不可用，请返回核对</p>
      <div v-if="!summaries.length" class="agent-empty-card">
        <WorkbenchIcon name="bot" :size="20" class="empty-ico" />
        <span class="empty-title">暂无子代理记录</span>
        <span class="empty-hint">当主会话委派并行子代理任务后，执行状态与独立对话将在此呈现。</span>
      </div>

      <button v-for="item in list" :key="item.delegationId" type="button" class="agent"
              :class="{ 'is-running': item.status === 'running' }"
              :aria-label="(item.title || '未命名子代理') + ' · ' + (item.status || '未知')"
              @click="select(item, $event.currentTarget)">
        <span class="agent-top">
          <span class="agent-status-group">
            <span class="sub-dot" :class="statusTone(item.status)" aria-hidden="true" />
            <span class="sub-state" :class="statusTone(item.status)">{{ statusLabel(item.status) }}</span>
          </span>
          <span class="sub-turn">{{ turnLabel(item) }}</span>
        </span>
        <span class="agent-title-row">
          <HarnessIcon v-if="harness" :harness="harness" :size="13" class="sub-harness-ico" />
          <WorkbenchIcon v-else name="bot" :size="13" class="sub-harness-ico" />
          <span class="agent-title">{{ item.title || "未命名子代理" }}</span>
        </span>
      </button>

      <div v-for="(item, i) in unavailable" :key="'unavail:' + i" class="agent is-unavailable">
        <div class="agent-top">
          <span class="agent-status-group">
            <span class="sub-dot" :class="statusTone(item.status)" aria-hidden="true" />
            <span class="sub-state" :class="statusTone(item.status)">{{ statusLabel(item.status) }}</span>
          </span>
          <span class="sub-turn">{{ turnLabel(item) }}<span class="sr-only"> · 标识不可用</span></span>
        </div>
        <div class="agent-title-row">
          <HarnessIcon v-if="harness" :harness="harness" :size="13" class="sub-harness-ico" />
          <WorkbenchIcon v-else name="bot" :size="13" class="sub-harness-ico" />
          <span class="agent-title">{{ item.title || "未命名子代理" }}</span>
        </div>
        <div class="agent-foot">仅有委派记录，暂无对话</div>
      </div>
    </template>

    <template v-else>
      <div class="detail-top-chrome">
        <header class="detail-head stage-top" data-tauri-drag-region>
          <div class="detail-head-left" data-tauri-drag-region>
            <button type="button" class="back-btn" aria-label="返回子代理列表" @click="direct = false; escape()">
              <WorkbenchIcon name="chevron-left" :size="13.5" />
              <span>子代理</span>
            </button>
            <span class="detail-sep" aria-hidden="true" />
            <h3 ref="title" tabindex="-1" class="detail-inline-title" :title="agent.title || '未命名子代理'">
              <HarnessIcon v-if="harness" :harness="harness" :size="13.5" class="hero-bot-ico" />
              <WorkbenchIcon v-else name="bot" :size="13.5" class="hero-bot-ico" />
              <span class="detail-title-text">{{ agent.title || "未命名子代理" }}</span>
              <span class="sr-only"> · {{ agent.status || "未知" }}</span>
            </h3>
          </div>
          <nav class="detail-mobile-tabs" aria-label="切换右侧面板">
            <button v-for="tab in ['文件', '任务', '子代理']" :key="tab" type="button"
                    class="detail-mobile-tab" :aria-pressed="tab === '子代理'"
                    @click="tab === '子代理' ? (direct = false, escape()) : $emit('select', tab)">
              <span>{{ tab }}</span>
            </button>
            <button type="button" class="icon-btn detail-mobile-close" aria-label="关闭协作区" title="关闭协作区" @click="$emit('close')">
              <WorkbenchIcon name="x" :size="14" />
            </button>
          </nav>
        </header>
      </div>

      <div class="detail-scroll">
        <div class="sub-detail-card">
          <div class="sub-detail-top">
            <span class="agent-status-group">
              <span class="sub-dot" :class="statusTone(agent.status)" aria-hidden="true" />
              <span class="sub-state" :class="statusTone(agent.status)">{{ statusLabel(agent.status) }}</span>
              <span v-if="agent.status === 'running'" class="sr-only"> · 随主回合统一取消</span>
            </span>
            <span class="sub-turn">{{ turnLabel(agent) }}</span>
          </div>
          <div class="sub-detail-title">
            <HarnessIcon v-if="harness" :harness="harness" :size="15" class="detail-card-ico" />
            <WorkbenchIcon v-else name="bot" :size="15" class="detail-card-ico" />
            <span class="sub-detail-title-text">{{ agent.title || "未命名子代理" }}</span>
          </div>
        </div>

        <p v-if="history?.hasWriteGap" class="agent-alert" role="alert">子代理历史存在写入缺口</p>
        <p v-if="failed" class="agent-alert" role="alert">子代理历史读取失败</p>
        <p v-if="busy" class="agent-status" role="status">正在读取子代理历史…</p>
        <button v-else-if="failed || history?.nextCursorTurn != null || history?.nextContinuation" type="button" class="load-btn" @click="load">
          {{ failed ? "重试" : "加载后续消息" }}
        </button>
        <ChildTimeline :read-tool="actions.review.toolOutput" :detail="actions.review.detail" :key="agent.subagentSessionId" :timeline="timeline" :scope="agent.subagentSessionId"
                       @file="(event, files, i) => emit('file', event, files, i)" />
      </div>
    </template>
  </section>
</template>

<style scoped>
.agent-browser {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.agent-browser.is-list {
  gap: 0;
}

.detail-top-chrome {
  padding: 10px 12px 8px;
  border-bottom: 1px solid var(--border-hairline);
  background: var(--bg-sidebar);
  flex-shrink: 0;
}

.detail-head {
  min-height: 26px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.detail-head-left {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}

.detail-sep {
  width: 1px;
  height: 14px;
  background: var(--border-hairline);
  flex-shrink: 0;
}

.detail-inline-title {
  margin: 0;
  font-size: 14.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
  outline: none;
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}

.detail-title-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.detail-mobile-tabs {
  display: none;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
  flex-shrink: 0;
}

.detail-mobile-tab {
  height: 22px;
  padding: 0 7px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 500;
  color: var(--text-muted);
  white-space: nowrap;
}
.detail-mobile-tab[aria-pressed="true"] {
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-seg);
}

.detail-mobile-close {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  flex-shrink: 0;
}

@media (max-width: 639px) {
  .detail-mobile-tabs {
    display: inline-flex;
  }
}

.detail-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 12px 12px 20px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.agent-empty-card {
  margin: 6px 0;
  padding: 28px 18px;
  border-radius: 10px;
  border: 1px dashed var(--border-strong);
  background: var(--bg-surface-subtle);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  color: var(--text-muted);
}

.empty-ico {
  opacity: 0.78;
}

.empty-title {
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.empty-hint {
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-muted);
  max-width: 240px;
}

.agent-alert {
  margin: 0 0 6px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

/* ==================== 子代理列表项（Daylight 分割线列表 / 暗色圆角微浮起卡片） ==================== */
.agent {
  width: 100%;
  padding: 11px var(--sub-item-pad-x);
  border-radius: var(--sub-item-radius);
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
  text-align: left;
  overflow-wrap: anywhere;
  background: var(--sub-item-bg);
  border: 1px solid var(--sub-item-border);
  border-bottom-color: var(--sub-item-divider);
  transition: background 115ms ease, border-color 115ms ease;
}
.agent + .agent {
  margin-top: var(--sub-item-gap, 0px);
}
.agent.is-unavailable {
  opacity: 0.72;
  cursor: default;
}

.agent-top,
.sub-detail-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.agent-status-group {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.sub-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-muted);
  flex-shrink: 0;
}
.sub-dot.is-running {
  background: var(--emerald);
  box-shadow: 0 0 0 3px var(--emerald-soft);
}
.sub-dot.is-done {
  background: var(--emerald);
}
.sub-dot.is-failed {
  background: var(--rose);
}

.sub-state {
  font-size: 11px;
  font-weight: 550;
  color: var(--text-muted);
}
.sub-state.is-running,
.sub-state.is-done {
  color: var(--emerald-text);
}
.sub-state.is-failed {
  color: var(--danger-text);
}

.sub-turn {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.agent-title-row {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 6px;
  align-items: start;
}

.sub-harness-ico {
  margin-top: 3px;
  color: var(--text-primary);
}

.agent-title {
  font-size: 13px;
  font-weight: 500;
  line-height: 1.45;
  color: var(--text-primary);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.agent-foot {
  font-size: 11px;
  color: var(--text-muted);
}

/* ==================== 子代理详情摘要卡片（对齐原型 .sub-detail-card） ==================== */
.sub-detail-card {
  padding: 12px;
  border-radius: 10px;
  background: var(--stage-card-bg);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex-shrink: 0;
}

.sub-detail-title {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 7px;
  align-items: start;
}

.detail-card-ico {
  margin-top: 3px;
  color: var(--text-primary);
}

.sub-detail-title-text {
  font-size: 14.5px;
  font-weight: 600;
  line-height: 1.45;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}

.back-btn {
  height: 26px;
  padding: 0 8px 0 5px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
  background: transparent;
  flex-shrink: 0;
  transition: background 110ms ease, color 110ms ease;
}

.load-btn {
  height: 26px;
  padding: 0 10px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  align-self: flex-start;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

@media (hover: hover) and (pointer: fine) {
  button.agent:hover {
    background: var(--bg-surface-hover);
  }
  .back-btn:hover,
  .load-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
}

.hero-bot-ico {
  color: var(--text-primary);
  flex-shrink: 0;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

.agent-status {
  margin: 0;
  font-size: 11px;
  color: var(--text-muted);
}
</style>
