<script setup lang="ts">
import type { DetailAccess } from "../../actions/detail-access";
import { rowKey } from "../../shared/row";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { runningParents, type OpenCard } from "../../shared/cards";
import { isStepInProgress, isTimedStepKind } from "../../shared/timing";
import { useStepDurations } from "./useStepDurations";
import { display } from "./display";
import { isRunningOrErrorTimelineItem } from "../../../code/density";
import { useAppearance, type Timeline } from "../../models";
import { historyIdentity, type ReadingPositions } from "./reading-positions";
import { bindWindow, WINDOW_SIZE } from "./window";
import type { ToolOutput } from "../../actions/management";
import MessageRow from "./MessageRow.vue";
import GateCard from "./GateCard.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import type { Turn } from "../../actions/turn";
import type { ApprovalActions } from "../../actions/approval";

const props = defineProps<{
  timeline: Timeline;
  positions: ReadingPositions;
  sessionRunning?: boolean | undefined;
  openCard?: OpenCard;
  detail?: DetailAccess | undefined; readTool?: ToolOutput | undefined;
  canLocate?: boolean;
  turn?: Turn | undefined;
  model?: string | null | undefined;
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
const rawItems = computed(() => bound.value?.state.cells.map(cell => cell.item.value) ?? []);
const { itemDuration, groupDuration } = useStepDurations(rawItems, () => props.timeline.index);
const deferCompactTail = computed(() => {
  if (appearance.mode !== "compact") return false;
  const items = rawItems.value;
  if (!items.length) return false;
  let tailStart = 0;
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i]!;
    if (it.kind === "user_prompt" || (it.kind === "assistant_message" && it.isComplete && it.text.trim().length > 0)) {
      tailStart = i + 1;
      break;
    }
  }
  if (tailStart >= items.length) return false;
  const tail = items.slice(tailStart);
  if (!tail.some(it => isTimedStepKind(it.kind))) return false;
  return Boolean(props.sessionRunning) || tail.some(isStepInProgress);
});
const running = computed(() => {
  const history = props.timeline.history;
  void bound.value?.state.gates;
  return runningParents([...(history?.subagentIndex ?? []), ...props.timeline.index.delegations], history?.sessionId ?? "");
});
const entries = computed(() => {
  const state = bound.value?.state;
  if (!state) return [];
  const positions = new Map(state.cells.map((cell, i) => [cell.key, i]));
  return display(rawItems.value, appearance.mode, state.gates, deferCompactTail.value)
    .map(entry => ({
      key: JSON.stringify([entry.kind, entry.key, entry.kind === "item" ? entry.item.anchorSeq : entry.items[0]?.anchorSeq]),
      kind: entry.kind,
      rows: (entry.kind === "item" ? [entry.item] : entry.items).map(item => {
        const i = positions.get(rowKey(item))!;
        return { cell: state.cells[i]!, i };
      }),
    }));
});
type Entry = (typeof entries.value)[number];

const collapsedStacks = ref<Record<string, boolean>>({});
function toggleProcessStack(key: string) {
  collapsedStacks.value = { ...collapsedStacks.value, [key]: !collapsedStacks.value[key] };
}

function isProcessEntry(entry: Entry) {
  if (entry.kind !== "item") return true;
  const kind = entry.rows[0]?.cell.item.value.kind;
  return kind === "reasoning_block" || kind === "tool_call" || kind === "plan_checklist" || kind === "subagent_delegation";
}

function isLiveEntry(entry: Entry) {
  const gates = bound.value?.state.gates;
  return entry.rows.some(({ cell }) => {
    const item = cell.item.value;
    if (isRunningOrErrorTimelineItem(item)) return true;
    if (isStepInProgress(item)) return true;
    if (item.delegation) {
      const scope = item.delegation.subagentSessionId;
      if (item.delegation.status === "running" || running.value.has(scope)) return true;
      if (gates && (gates.pendingApprovalCountBySubagent[scope] || gates.pendingElicitationCountBySubagent[scope])) return true;
    }
    return false;
  });
}

const lastCompletedAssistantKey = computed(() => {
  const state = bound.value?.state;
  if (!state || state.start + state.cells.length < state.total) return "";
  for (let i = entries.value.length - 1; i >= 0; i--) {
    const entry = entries.value[i]!;
    if (entry.kind === "item") {
      const item = entry.rows[0]!.cell.item.value;
      if (item.kind === "assistant_message" && item.isComplete) return rowKey(item);
    }
  }
  return "";
});

const interimAssistantKeys = computed(() => {
  const list = entries.value;
  const set = new Set<string>();
  for (let i = 0; i < list.length; i++) {
    const cur = list[i]!;
    if (cur.kind !== "item") continue;
    const item = cur.rows[0]!.cell.item.value;
    if (item.kind !== "assistant_message") continue;
    for (let j = i + 1; j < list.length; j++) {
      const next = list[j]!;
      const nextItem = next.rows[0]!.cell.item.value;
      if (nextItem.turnIndex !== item.turnIndex) break;
      if (next.kind !== "item" || nextItem.kind === "assistant_message" || nextItem.kind === "tool_call" ||
          nextItem.kind === "reasoning_block" || nextItem.kind === "plan_checklist" || nextItem.kind === "subagent_delegation") {
        set.add(rowKey(item));
        break;
      }
    }
  }
  return set;
});

type Segment =
  | {
      kind: "process";
      key: string;
      entries: Entry[];
      stepKeys: string[];
      showSummary: boolean;
      readOnlyCount: number;
      toolCount: number;
      planText: string;
      hasDivider: boolean;
    }
  | { kind: "standalone"; key: string; entry: Entry };

const segments = computed<Segment[]>(() => {
  const list = entries.value;
  const out: Segment[] = [];
  let i = 0;
  while (i < list.length) {
    const cur = list[i]!;
    if (!isProcessEntry(cur)) {
      out.push({ kind: "standalone", key: cur.key, entry: cur });
      i += 1;
      continue;
    }
    const batch: Entry[] = [cur];
    let j = i + 1;
    while (j < list.length && isProcessEntry(list[j]!)) {
      batch.push(list[j]!);
      j += 1;
    }
    let readOnlyCount = 0;
    let toolCount = 0;
    let planText = "";
    let hasCompactFold = false;
    const stepKeys: string[] = [];
    for (const e of batch) {
      for (const row of e.rows) stepKeys.push(row.cell.key);
      if (e.kind === "compact_work_fold") {
        hasCompactFold = true;
      } else if (e.kind === "readonly_tool_group") {
        readOnlyCount += e.rows.length;
      } else {
        const item = e.rows[0]!.cell.item.value;
        if (item.kind === "tool_call") toolCount += 1;
        else if (item.planChecklist && item.planChecklist.items.length) {
          const done = item.planChecklist.items.filter(t => t.status === "completed").length;
          planText = done + "/" + item.planChecklist.items.length;
        }
      }
    }
    const next = list[j];
    const nextKind = next?.kind === "item" ? next.rows[0]?.cell.item.value.kind : undefined;
    const hasDivider = nextKind === "assistant_message" || nextKind === "file_diff";
    out.push({
      kind: "process",
      key: "proc:" + batch[0]!.key,
      entries: batch,
      stepKeys,
      showSummary: appearance.mode === "all" && batch.length > 1 && !hasCompactFold,
      readOnlyCount,
      toolCount,
      planText,
      hasDivider,
    });
    i = j;
  }
  return out;
});
function rowFor(key: string | undefined) {
  const i = bound.value?.state.cells.findIndex(c => c.key === key);
  if (i === undefined || i < 0) return;
  return box.value?.querySelector<HTMLElement>(`:is(article,summary)[aria-posinset="${i + 1}"]`);
}
watch(() => [appearance.mode, appearance.width], () => { before(); after(); });
let identity: string | undefined;
let anchor: { element?: HTMLElement; offset: number; key: string | undefined; restoredTop?: number } | undefined;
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
  const key = element && bound.value?.state.cells[Number(element.getAttribute("aria-posinset")) - 1]?.key;
  // 浏览器会取整 scrollTop。自身还原产生的滚动事件不能反复改写原始小数偏移。
  if (!pinned.value && element && anchor?.element === element && key === anchor.key &&
      anchor.restoredTop === el.scrollTop) return;
  anchor = element ? { element, key, offset: element.getBoundingClientRect().top - top } : undefined;
}
let followed: { element: HTMLElement; top: number; height: number } | undefined;
function followBottom(el: HTMLElement) {
  el.scrollTop = el.scrollHeight;
  followed = { element: el, top: el.scrollTop, height: el.clientHeight };
}
function scroll() {
  const el = box.value;
  const state = bound.value?.state;
  if (!el || !state || updating) return;
  const atTail = state.start + state.cells.length >= state.total;
  // 增高时收回越界滚距的通知可能在下次缩短后才到。位置未动就让尺寸回调继续跟随。
  if (pinned.value && atTail && followed?.element === el &&
    el.scrollTop === followed.top && el.clientHeight < followed.height) return;
  followed = undefined;
  pinned.value = atTail && el.scrollHeight - el.scrollTop - el.clientHeight < 28;
  capture();
}
function restore() {
  const el = box.value;
  if (!el) return;
  if (pinned.value) followBottom(el);
  else if (anchor) {
    const element = anchor.element && el.contains(anchor.element) ? anchor.element : rowFor(anchor.key);
    const rect = element?.getBoundingClientRect();
    if (element && rect?.height) {
      const target = el.scrollTop + rect.top - el.getBoundingClientRect().top - anchor.offset;
      el.scrollTop = target;
      if (Math.abs(el.scrollTop - target) < 1) {
        anchor.element = element;
        anchor.restoredTop = el.scrollTop;
      } else {
        anchor = undefined;
      }
    }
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
  collapsedStacks.value = {};
  followed = undefined;
  anchor = undefined;
  updating = true;
  identity = undefined;
  pinned.value = true;
  bound.value = bindWindow(index, schedule, before, after);
}, { immediate: true });
watch(() => props.timeline.history, history => {
  const key = historyIdentity(history);
  const view = bound.value;
  if (!view || !key || key === identity) return;
  identity = key;
  const saved = props.positions.get(key);
  if (!saved) return;
  const position = props.timeline.index.position(null, saved.itemKey, saved.anchorSeq);
  // 冷历史不自动补页。旧行已淘汰或代际不同，就按当前有效快照打开。
  if (position === undefined) return;
  updating = true;
  pinned.value = false;
  view.show(Math.max(0, position - Math.floor(WINDOW_SIZE / 2)));
  anchor = { key: rowKey(saved), offset: saved.offset };
  after();
}, { immediate: true });
watch(() => props.timeline.mode, mode => {
  if (mode === "following" && !anchor) pinned.value = true;
  after();
});
function jump(start: number, bottom = false) {
  updating = true;
  anchor = undefined;
  followed = undefined;
  pinned.value = bottom;
  bound.value?.show(start);
  void nextTick(() => {
    const el = box.value;
    if (el && bottom) followBottom(el);
    else if (el) el.scrollTop = 0;
    updating = false;
    capture();
  });
}
const targets = computed(() => {
  const gates = bound.value?.state.gates;
  if (!gates) return [];
  return [...gates.pendingApprovals, ...gates.pendingElicitations].flatMap(entry => {
    const child = bound.value!.state.children.findIndex(item => rowKey(item) === rowKey(entry) &&
      item.subagentSessionId === entry.subagentSessionId);
    const position = entry.subagentSessionId == null ? props.timeline.index.position(null, entry.itemKey, entry.anchorSeq) : undefined;
    if (child < 0 && position === undefined) return [];
    return [{ id: JSON.stringify([entry.subagentSessionId, rowKey(entry)]), key: rowKey(entry), child, position }];
  });
});
const gateCursor = ref(0);
let lastTarget: string | undefined;
let flashTimer: ReturnType<typeof setTimeout> | undefined;
let flashedCard: HTMLElement | undefined;

function flashGate(el: HTMLElement | null | undefined) {
  if (!el) return;
  clearTimeout(flashTimer);
  flashedCard?.classList.remove("highlight-flash");
  flashedCard = el;
  el.classList.add("highlight-flash");
  flashTimer = setTimeout(() => {
    el.classList.remove("highlight-flash");
    if (flashedCard === el) flashedCard = undefined;
  }, 1400);
}

watch(() => targets.value.length, count => {
  if (count <= 0) {
    gateCursor.value = 0;
    lastTarget = undefined;
  } else if (gateCursor.value >= count) {
    gateCursor.value = 0;
  }
});

async function focusTarget(target: (typeof targets.value)[number], idx: number) {
  gateCursor.value = idx;
  lastTarget = target.id;
  const { key, position, child } = target;
  if (child >= 0) {
    pinned.value = false;
    const el = box.value?.querySelectorAll<HTMLElement>(".child-gate")[child];
    el?.scrollIntoView({ block: "start" });
    el?.focus({ preventScroll: true });
    flashGate(el);
    return;
  }
  if (position === undefined) return;
  jump(position);
  await nextTick();
  const row = rowFor(key);
  row?.scrollIntoView({ block: "start" });
  const card = row?.querySelector<HTMLElement>(".decision");
  card?.focus({ preventScroll: true });
  flashGate(card);
}

async function locate() {
  const keys = targets.value;
  if (!keys.length) return;
  const idx = (keys.findIndex(t => t.id === lastTarget) + 1) % keys.length;
  await focusTarget(keys[idx]!, idx);
}

async function stepGate(delta: -1 | 1) {
  const keys = targets.value;
  if (!keys.length) return;
  const idx = (gateCursor.value + delta + keys.length) % keys.length;
  await focusTarget(keys[idx]!, idx);
}

const showLatest = computed(() =>
  Boolean(bound.value) && ((live() && !pinned.value) || bound.value!.state.start + WINDOW_SIZE < bound.value!.state.total));
function earlier() {
  pinned.value = false;
  capture();
  emit("earlier");
}
onMounted(() => {
  observer = new ResizeObserver(() => { if (!updating) restore(); });
  // 工具栏、输入区或窗口高度变化可以只改变视口，不改变消息内容高度。
  if (box.value) observer.observe(box.value);
  if (content.value) observer.observe(content.value);
  restore();
});
onBeforeUnmount(() => {
  if (identity) {
    const item = bound.value?.state.cells.find(cell => cell.key === anchor?.key)?.item.value;
    props.positions.remember(identity, !pinned.value && item && anchor
      ? { itemKey: item.itemKey, anchorSeq: item.anchorSeq, offset: anchor.offset } : undefined);
  }
  clearTimeout(flashTimer);
  flashedCard?.classList.remove("highlight-flash");
  observer?.disconnect();
  bound.value?.dispose();
});
</script>

<template>
  <template v-if="bound">
    <div v-if="bound.state.gates.pendingApprovals.length || bound.state.gates.pendingElicitations.length" class="notice" role="status">
      <div class="notice-text">
        <span class="status-dot warn pulse" aria-hidden="true" />
        <template v-if="bound.state.gates.pendingApprovals.length === 0 && bound.state.gates.pendingElicitations.length > 0">
          <span class="notice-label">{{ (bound.state.gates.pendingElicitations.length === 1 && bound.state.gates.pendingElicitations[0]?.elicitationCard.questions?.length)
            ? bound.state.gates.pendingElicitations[0].elicitationCard.questions.length + " 个问题待回答"
            : bound.state.gates.pendingElicitations.length + " 个问题待回答" }}{{ targets.length > 1 ? "（" + (gateCursor + 1) + "/" + targets.length + "）" : "" }}</span>
          <span class="sr-only"> · 待审批 0 · 待回答 {{ bound.state.gates.pendingElicitations.length }}</span>
        </template>
        <template v-else-if="bound.state.gates.pendingElicitations.length === 0 && bound.state.gates.pendingApprovals.length > 0">
          <span class="notice-label">{{ bound.state.gates.pendingApprovals.length === 1 ? "命令执行待审批" : bound.state.gates.pendingApprovals.length + " 项权限待审批" }}{{ targets.length > 1 ? "（" + (gateCursor + 1) + "/" + targets.length + "）" : "" }}</span>
          <span class="sr-only"> · 待审批 {{ bound.state.gates.pendingApprovals.length }} · 待回答 0</span>
        </template>
        <span v-else class="notice-label">待审批 {{ bound.state.gates.pendingApprovals.length }} · 待回答 {{ bound.state.gates.pendingElicitations.length }}{{ targets.length > 1 ? "（" + (gateCursor + 1) + "/" + targets.length + "）" : "" }}</span>
      </div>
      <div v-if="targets.length" class="notice-actions">
        <template v-if="targets.length > 1">
          <button type="button" class="attention-nav-btn" aria-label="上一项待办" title="上一项待办" @click="stepGate(-1)">
            <WorkbenchIcon name="chevron-left" :size="12" />
          </button>
          <button type="button" class="attention-nav-btn" aria-label="下一项待办" title="下一项待办" @click="stepGate(1)">
            <WorkbenchIcon name="chevron-right" :size="12" />
          </button>
        </template>
        <button type="button" class="locate-btn" aria-label="定位待办" @click="locate">
          <span>{{ bound.state.gates.pendingApprovals.length === 0 ? "定位问题" : (bound.state.gates.pendingElicitations.length === 0 ? "定位审批" : "定位待办") }}</span>
          <WorkbenchIcon name="arrow-down" :size="12" />
        </button>
      </div>
    </div>

    <div class="reader-stage">
      <div ref="box" class="reader" :class="{ 'reserve-latest': targets.length }"
           tabindex="0" aria-label="消息时间线" @scroll="scroll">
        <div ref="content" class="timeline-inner">
          <div v-if="bound.state.start || (timeline.history && (timeline.history.mainNextCursorTurn !== null || timeline.history.mainNextContinuation))"
               class="timeline-history" :class="{ 'is-loading': timeline.reading }" role="status">
            <button v-if="bound.state.start" type="button" @click="jump(bound.state.start - WINDOW_SIZE)">
              <WorkbenchIcon name="chevron-up" :size="13" /><span>上一组消息</span>
            </button>
            <button v-else-if="timeline.history && (timeline.history.mainNextCursorTurn !== null || timeline.history.mainNextContinuation)" type="button"
                    :disabled="timeline.reading || timeline.mode === 'recovering'" @click="earlier">
              <WorkbenchIcon v-if="!timeline.reading" name="chevron-up" :size="13" />
              <span>{{ timeline.reading ? "正在加载历史消息…" : "加载更早消息" }}</span>
            </button>
          </div>
          <p v-if="timeline.reading && !timeline.history" class="tl-empty" role="status">正在读取历史…</p>
          <p v-else-if="timeline.history && !bound.state.total" class="tl-empty">暂无历史消息</p>
          <template v-for="seg in segments" :key="seg.key">
            <div v-if="seg.kind === 'process'" class="tl-process-stack" :class="{ 'has-divider': seg.hasDivider }">
              <div v-if="seg.showSummary" class="tl-process-summary">
                <button type="button" class="tl-process-toggle" :aria-expanded="!collapsedStacks[seg.key]"
                        @click="toggleProcessStack(seg.key)">
                  <WorkbenchIcon :name="collapsedStacks[seg.key] ? 'chevron-right' : 'chevron-down'" :size="12" />
                  <span>执行过程</span>
                  <span v-if="seg.readOnlyCount" class="tl-process-stat">只读操作 {{ seg.readOnlyCount }} 次</span>
                  <span v-if="seg.toolCount" class="tl-process-stat">工具 {{ seg.toolCount }} 次</span>
                  <span v-if="seg.planText" class="tl-process-stat">本轮任务 {{ seg.planText }}</span>
                </button>
                <span v-if="groupDuration(seg.stepKeys)" class="tl-process-dur mono">{{ groupDuration(seg.stepKeys) }}</span>
              </div>
              <template v-for="entry in seg.entries" :key="entry.key">
                <MessageRow :detail="detail" v-if="entry.kind === 'item'" v-show="!collapsedStacks[seg.key] || isLiveEntry(entry)"
                            :running="running" :open-card="openCard" :read-tool="readTool"
                            :cell="entry.rows[0]!.cell" :position="entry.rows[0]!.i"
                            :can-locate="!!canLocate" @locate="(path, origin) => emit('locate', path, origin)"
                            :forkable="false" @fork="emit('fork', $event)" :model="model" :turn="turn" :revision-block="revisionBlock"
                            :expanded="appearance.mode === 'expanded'" :mode="appearance.mode" :duration="itemDuration(entry.rows[0]!.cell.key)"
                            :approvals="approvals" :gates="bound.state.gates"
                            @inspect="(key, origin) => emit('inspect', key, origin)" />
                <details v-else v-show="!collapsedStacks[seg.key] || isLiveEntry(entry)" class="group">
                  <summary :aria-posinset="entry.rows[0]!.i + 1">
                    <span class="group-spark">
                      <WorkbenchIcon :name="entry.kind === 'compact_work_fold' ? 'layers' : 'search'" :size="12" />
                    </span>
                    <span>{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.rows.length + " 步工作流" : "只读探索 · " + entry.rows.length }}</span>
                    <WorkbenchIcon name="chevron-right" :size="11" class="group-caret" />
                    <span v-if="groupDuration(entry.rows.map(r => r.cell.key))" class="group-dur mono">{{ groupDuration(entry.rows.map(r => r.cell.key)) }}</span>
                  </summary>
                  <div class="group-body">
                    <MessageRow :detail="detail" :running="running" :open-card="openCard" :read-tool="readTool"
                                v-for="{ cell, i } in entry.rows" :key="cell.key" :cell="cell" :position="i"
                                :mode="appearance.mode" :duration="itemDuration(cell.key)"
                                :approvals="approvals" :gates="bound.state.gates"
                                @inspect="(key, origin) => emit('inspect', key, origin)" />
                  </div>
                </details>
              </template>
            </div>
            <MessageRow :detail="detail" v-else :running="running" :open-card="openCard" :read-tool="readTool"
                        :cell="seg.entry.rows[0]!.cell" :position="seg.entry.rows[0]!.i"
                        :can-locate="!!canLocate" @locate="(path, origin) => emit('locate', path, origin)"
                        :forkable="Boolean(forkable && seg.entry.rows[0]!.cell.key === lastCompletedAssistantKey)"
                        :interim="interimAssistantKeys.has(seg.entry.rows[0]!.cell.key)"
                        @fork="emit('fork', $event)" :model="model" :turn="turn" :revision-block="revisionBlock"
                        :expanded="appearance.mode === 'expanded'" :mode="appearance.mode" :duration="itemDuration(seg.entry.rows[0]!.cell.key)"
                        :approvals="approvals" :gates="bound.state.gates"
                        @inspect="(key, origin) => emit('inspect', key, origin)" />
          </template>
          <div v-if="bound.state.start + WINDOW_SIZE < bound.state.total" class="timeline-history">
            <button type="button" @click="jump(bound.state.start + WINDOW_SIZE)">
              <WorkbenchIcon name="arrow-down" :size="12" /><span>下一组消息</span>
            </button>
          </div>
          <GateCard :open-card="openCard" v-for="item in bound.state.children" :key="JSON.stringify([item.subagentSessionId, rowKey(item), item.lastItemEventSeq])" class="child-gate"
                    :item="item" :actions="approvals" :gates="bound.state.gates" />
        </div>
      </div>

      <div v-if="showLatest" class="timeline-bottom-fade" aria-hidden="true" />
      <button v-if="showLatest" type="button" class="latest" @click="jump(Infinity, true)">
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
  gap: 10px;
  font-size: 12px;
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
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--amber-text);
  font-weight: 550;
  min-width: 0;
}

.notice-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.notice-actions {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.attention-nav-btn {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  border: 1px solid var(--amber-border);
  color: var(--amber-text);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition: background var(--duration-fast) ease;
}

.locate-btn {
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-control);
  font-size: var(--font-size-sm);
  font-weight: 600;
  color: var(--amber-text);
  background: transparent;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, opacity var(--duration-fast) ease;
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
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  overflow-anchor: none;
  overscroll-behavior-y: contain;
  padding: 12px 16px 44px;
  user-select: text;
  outline: none;
}

/* 有待办就把底部留白移到滚动区外，首次上滚显示浮条时不再缩短阅读区。 */
.reader.reserve-latest {
  /* 浮条含悬停位移占 39px。下缘仅露出半个待办按钮时，另一半也不会点到浮条。 */
  margin-bottom: calc(40px + var(--control-height) / 2);
  padding-bottom: 0;
}

@container conversation (max-width: 420px) {
  .reader {
    padding-inline: 10px;
  }
}

.timeline-inner {
  width: 100%;
  max-width: var(--reading-width);
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.timeline-history {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 24px;
  color: var(--text-muted);
  font-size: 11px;
  font-weight: 400;
  gap: 5px;
}
.timeline-history.is-loading::before {
  content: "";
  width: 13px;
  height: 13px;
  border: 2px solid var(--border-default);
  border-top-color: var(--accent-hover);
  border-radius: 50%;
  animation: history-spin 750ms linear infinite;
}
@keyframes history-spin {
  to {
    transform: rotate(1turn);
  }
}
.timeline-history button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px 10px;
  color: var(--text-muted);
  border-radius: var(--radius-pill);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.timeline-history button:focus-visible:not(:disabled) {
  background: var(--bg-surface);
  color: var(--text-primary);
}

.tl-empty {
  margin: 28px auto;
  text-align: center;
  color: var(--text-muted);
  font-size: 12px;
}

.tl-process-stack {
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 3px;
  padding: 4px 0;
}
.tl-process-stack.has-divider {
  border-bottom: 1px solid var(--border-hairline);
  margin-bottom: 2px;
}

.tl-process-summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 2px 8px;
}

.tl-process-toggle {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 7px;
  min-height: 26px;
  padding: 3px 5px;
  border-radius: 7px;
  font-size: 12px;
  font-weight: 550;
  color: var(--text-secondary);
  transition: background 120ms ease, color 120ms ease;
}
.tl-process-toggle > span {
  white-space: nowrap;
}

.tl-process-stat {
  color: var(--text-muted);
  font-weight: 400;
  font-variant-numeric: tabular-nums;
}
.tl-process-stat::before {
  content: "·";
  margin-right: 7px;
}

.group,
.child-gate {
  width: 100%;
  overflow-wrap: anywhere;
}

.group > summary {
  list-style: none;
  width: 100%;
  text-align: left;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  border: 1px solid transparent;
  cursor: pointer;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  user-select: none;
  display: flex;
  align-items: center;
  gap: 7px;
  transition: background 120ms ease, color 120ms ease;
}
.group > summary::-webkit-details-marker {
  display: none;
}

.group-spark {
  color: var(--accent);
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

.tl-process-dur,
.group-dur {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
  padding-right: 4px;
}

.group-body {
  margin: 2px 0 2px;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.timeline-bottom-fade {
  position: absolute;
  left: 0;
  right: 10px;
  bottom: 0;
  height: 34px;
  background: var(--timeline-fade-bg);
  pointer-events: none;
  z-index: var(--level-fade);
}

.latest {
  position: absolute;
  right: 18px;
  bottom: 10px;
  z-index: var(--level-float);
  height: 28px;
  padding: 0 12px;
  border-radius: var(--radius-pill);
  font-size: var(--font-size-xs);
  font-weight: 600;
  color: var(--text-primary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-popover);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  transition: transform var(--duration-fast) ease, border-color var(--duration-fast) ease;
}

@media (hover: hover) and (pointer: fine) {
  .attention-nav-btn:hover,
  .locate-btn:hover {
    background: var(--amber-soft);
  }
  .timeline-history button:hover:not(:disabled) {
    background: var(--bg-surface);
    color: var(--text-primary);
  }
  .tl-process-toggle:hover,
  .group > summary:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .latest:hover {
    border-color: var(--accent);
    transform: translateY(-1px);
  }
}
</style>
