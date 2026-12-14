<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { runningParents, type OpenCard } from "../../shared/cards";
import { display } from "./display";
import { useAppearance, type Timeline } from "../../models";
import { bindWindow, WINDOW_SIZE } from "./window";
import type { ToolOutput } from "../../actions/management";
import MessageRow from "./MessageRow.vue";
import GateCard from "./GateCard.vue";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import type { Turn } from "../../actions/turn";
import type { ApprovalActions } from "../../actions/approval";
import type { SessionRow } from "../../shared/directory";
import { formatHarnessLabel } from "../../shared/telemetry";

const props = defineProps<{
  timeline: Timeline;
  openCard?: OpenCard;
  readTool?: ToolOutput | undefined;
  canLocate?: boolean;
  turn?: Turn | undefined;
  model?: string | null | undefined;
  sessionRow?: SessionRow | null | undefined;
  nodeLabel?: string | undefined;
  archived?: boolean | undefined;
  revisionBlock?: string | null;
  forkable?: boolean;
  approvals: ApprovalActions | undefined;
}>();
const emit = defineEmits<{ locate: [path: string, origin: EventTarget | null]; earlier: []; fork: [origin: EventTarget | null]; inspect: [key: string, origin: HTMLElement] }>();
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
  const positions = new Map(state.cells.map((cell, i) => [cell.key, i]));
  return display(state.cells.map(cell => cell.item.value), appearance.mode, state.gates)
    .map(entry => ({
      key: JSON.stringify([entry.kind, entry.key]),
      kind: entry.kind,
      rows: (entry.kind === "item" ? [entry.item] : entry.items).map(item => {
        const i = positions.get(item.itemKey)!;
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
      <span class="notice-text">
        <span class="status-dot warn pulse" aria-hidden="true" />
        <template v-if="bound.state.gates.pendingApprovals.length === 0 && bound.state.gates.pendingElicitations.length > 0">
          <span>{{ (bound.state.gates.pendingElicitations.length === 1 && bound.state.gates.pendingElicitations[0]?.elicitationCard.questions?.length)
            ? bound.state.gates.pendingElicitations[0].elicitationCard.questions.length + " 个问题待回答"
            : bound.state.gates.pendingElicitations.length + " 个问题待回答" }}</span>
          <span class="sr-only"> · 待审批 0 · 待回答 {{ bound.state.gates.pendingElicitations.length }}</span>
        </template>
        <template v-else-if="bound.state.gates.pendingElicitations.length === 0 && bound.state.gates.pendingApprovals.length > 0">
          <span>{{ bound.state.gates.pendingApprovals.length === 1 ? "命令执行待审批" : bound.state.gates.pendingApprovals.length + " 项权限待审批" }}</span>
          <span class="sr-only"> · 待审批 {{ bound.state.gates.pendingApprovals.length }} · 待回答 0</span>
        </template>
        <span v-else>待审批 {{ bound.state.gates.pendingApprovals.length }} · 待回答 {{ bound.state.gates.pendingElicitations.length }}</span>
      </span>
      <button v-if="targets.length" type="button" class="locate-btn" aria-label="定位待办" @click="locate">
        <span>{{ bound.state.gates.pendingApprovals.length === 0 ? "定位问题" : (bound.state.gates.pendingElicitations.length === 0 ? "定位审批" : "定位待办") }}</span>
        <WorkbenchIcon name="arrow-down" :size="12" />
      </button>
    </div>

    <div class="reader-stage">
      <div ref="box" class="reader" tabindex="0" aria-label="消息时间线" @scroll="scroll">
        <div ref="content">
          <div v-if="bound.state.start || (timeline.history && timeline.history.mainNextCursorTurn !== null)" class="pager-row">
            <button v-if="bound.state.start" class="pager-pill" @click="jump(bound.state.start - WINDOW_SIZE)">
              <WorkbenchIcon name="chevron-up" :size="13" /><span>上一组消息</span>
            </button>
            <button v-else-if="timeline.history && timeline.history.mainNextCursorTurn !== null" class="pager-pill"
                    :disabled="timeline.reading || timeline.mode === 'recovering'" @click="earlier">
              <WorkbenchIcon name="chevron-up" :size="13" /><span>加载更早消息</span>
            </button>
          </div>
          <p v-if="timeline.reading && !timeline.history" class="tl-empty" role="status">正在读取历史…</p>
          <div v-else-if="timeline.history && !bound.state.total" class="tl-welcome">
            <div class="tl-welcome-head">
              <span class="tl-welcome-icon">
                <HarnessIcon v-if="sessionRow?.harnessId" :harness="sessionRow.harnessId" :size="20" />
                <WorkbenchIcon v-else name="bot" :size="20" />
              </span>
              <div class="tl-welcome-titles">
                <p class="tl-welcome-title">{{ sessionRow?.title || "新会话已就绪" }}</p>
                <p class="tl-welcome-empty">暂无历史消息</p>
              </div>
            </div>
            <div v-if="sessionRow" class="tl-welcome-meta">
              <span v-if="sessionRow.harnessId" class="welcome-chip is-accent">
                {{ formatHarnessLabel(sessionRow.harnessId) }}
              </span>
              <span v-if="nodeLabel" class="welcome-chip">
                <WorkbenchIcon name="laptop" :size="11.5" /><span>{{ nodeLabel }}</span>
              </span>
              <span v-if="sessionRow.gitBranch" class="welcome-chip mono">
                <WorkbenchIcon :name="sessionRow.isWorktree ? 'git-fork' : 'git-branch'" :size="11.5" />
                <span>{{ sessionRow.gitBranch }}</span>
              </span>
              <span v-if="sessionRow.model || sessionRow.options?.defaultModel" class="welcome-chip mono">
                <WorkbenchIcon name="cpu" :size="11.5" />
                <span>{{ sessionRow.model || sessionRow.options?.defaultModel }}</span>
              </span>
            </div>
            <p v-if="sessionRow?.workspacePath" class="tl-welcome-path mono">{{ sessionRow.workspacePath }}</p>
            <p v-if="!archived" class="tl-welcome-hint">在下方输入任务指令开始对话，输入 <kbd class="mono">@</kbd> 可引用当前工作区文件。</p>
          </div>
          <template v-for="entry in entries" :key="entry.key">
            <MessageRow :running="running" :open-card="openCard" :read-tool="readTool" v-if="entry.kind === 'item'" :cell="entry.rows[0]!.cell" :position="entry.rows[0]!.i"
                        :can-locate="!!canLocate" @locate="(path, origin) => emit('locate', path, origin)"
                        :forkable="forkable" @fork="emit('fork', $event)" :model="model" :turn="turn" :revision-block="revisionBlock" :expanded="appearance.mode === 'expanded'"
                        :approvals="approvals" :gates="bound.state.gates"
                        @inspect="(key, origin) => emit('inspect', key, origin)" />
            <details v-else class="group">
              <summary :aria-posinset="entry.rows[0]!.i + 1">
                <span class="group-spark">
                  <WorkbenchIcon :name="entry.kind === 'compact_work_fold' ? 'layers' : 'search'" :size="12" />
                </span>
                <span>{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.rows.length + " 步工作流" : "只读探索 · " + entry.rows.length }}</span>
                <WorkbenchIcon name="chevron-right" :size="11.5" class="group-caret" />
              </summary>
              <div class="group-body">
                <MessageRow :running="running" :open-card="openCard" :read-tool="readTool" v-for="{ cell, i } in entry.rows" :key="cell.key" :cell="cell" :position="i"
                            :approvals="approvals" :gates="bound.state.gates"
                            @inspect="(key, origin) => emit('inspect', key, origin)" />
              </div>
            </details>
          </template>
          <div v-if="bound.state.start + WINDOW_SIZE < bound.state.total" class="pager-row">
            <button class="pager-pill" @click="jump(bound.state.start + WINDOW_SIZE)">
              <WorkbenchIcon name="arrow-down" :size="12" /><span>下一组消息</span>
            </button>
          </div>
          <GateCard :open-card="openCard" v-for="item in bound.state.children" :key="JSON.stringify([item.subagentSessionId, item.itemKey, item.lastItemEventSeq])" class="child-gate"
                    :item="item" :actions="approvals" :gates="bound.state.gates" />
        </div>
      </div>

      <button v-if="(live() && !pinned) || bound.state.start + WINDOW_SIZE < bound.state.total"
              class="latest" @click="jump(Infinity, true)">
        <WorkbenchIcon name="arrow-down" :size="12" /><span>回到最新</span>
      </button>
    </div>
  </template>
</template>

<style scoped>
.notice {
  padding: 5px 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  font-size: 12px;
  font-weight: 550;
  color: var(--amber-text);
  background: var(--amber-soft);
  border-bottom: 1px solid var(--amber-border);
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

.notice-text {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.locate-btn {
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--amber-text);
  background: transparent;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  transition: background 120ms ease;
}
.locate-btn:hover {
  background: var(--amber-soft);
}

.reader-stage {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  position: relative;
}

.reader {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  overflow-anchor: none;
  padding: 12px clamp(12px, 4vw, 52px) 20px;
  outline: none;
}

.reader > div {
  display: flow-root;
}

.pager-row {
  max-width: var(--reading-width);
  margin: 4px auto 8px;
  display: flex;
  justify-content: center;
}

.pager-pill {
  height: 26px;
  padding: 0 11px;
  border-radius: var(--radius-pill);
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  transition: background 120ms ease, color 120ms ease;
}
.pager-pill:hover:not(:disabled) {
  background: var(--bg-surface);
  color: var(--text-primary);
}

.tl-empty {
  max-width: var(--reading-width);
  margin: 32px auto;
  text-align: center;
  color: var(--text-muted);
  font-size: 13px;
}

.tl-welcome {
  max-width: min(520px, var(--reading-width));
  margin: 36px auto 20px;
  padding: 16px 18px;
  border-radius: 12px;
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.tl-welcome-head {
  display: flex;
  align-items: center;
  gap: 11px;
}

.tl-welcome-icon {
  width: 38px;
  height: 38px;
  border-radius: 10px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  color: var(--text-primary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.tl-welcome-titles {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.tl-welcome-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tl-welcome-empty {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.tl-welcome-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.welcome-chip {
  height: 22px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 11px;
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 4.5px;
}
.welcome-chip.is-accent {
  color: var(--accent-text);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}

.tl-welcome-path {
  margin: 0;
  padding: 6px 9px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--text-secondary);
  background: var(--bg-chrome);
  overflow-wrap: anywhere;
}

.tl-welcome-hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}
.tl-welcome-hint kbd {
  padding: 1px 5px;
  border-radius: 4px;
  font-size: 11px;
  color: var(--text-primary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
}

.group,
.child-gate {
  width: 100%;
  max-width: var(--reading-width);
  margin: 4px auto;
  overflow-wrap: anywhere;
}

.child-gate {
  margin: 10px auto;
}

.group > summary {
  list-style: none;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  cursor: pointer;
  font-size: 12px;
  font-weight: 550;
  color: var(--text-secondary);
  user-select: none;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  max-width: 100%;
  transition: background 120ms ease, color 120ms ease;
}
.group > summary::-webkit-details-marker {
  display: none;
}
.group > summary:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.group-spark {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.group-caret {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.group[open] > summary .group-caret {
  transform: rotate(90deg);
}

.group-body {
  margin: 2px 0 4px 13px;
  padding: 2px 0 4px 10px;
  border-left: 1px solid var(--border-hairline);
}

.latest {
  position: absolute;
  left: 50%;
  bottom: 14px;
  transform: translateX(-50%);
  z-index: var(--level-float);
  height: 28px;
  padding: 0 13px;
  border-radius: var(--radius-pill);
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-primary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-popover);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  transition: transform 120ms ease, border-color 120ms ease, color 120ms ease;
}
.latest:hover {
  border-color: var(--accent);
  color: var(--accent-text);
  transform: translate(-50%, -1px);
}
</style>
