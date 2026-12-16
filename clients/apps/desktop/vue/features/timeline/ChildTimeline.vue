<script setup lang="ts">
import type { DetailAccess } from "../../actions/detail-access";
import { rowKey } from "../../shared/row";
import { computed, onBeforeUnmount, ref, shallowRef, watchEffect } from "vue";
import type { Timeline, Message } from "../../models";
import { modes, useAppearance } from "../../models";
import { runningParents } from "../../shared/cards";
import {
  computeStepDurations,
  formatStepDuration,
  isStepInProgress,
  isTimedStepKind,
  sumStepDurations,
  syncLiveStepTimings,
  type StepTimingRecord,
} from "../../shared/timing";
import { display } from "./display";
import type { ToolOutput } from "../../actions/management";
import MessageRow from "./MessageRow.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { WINDOW_SIZE } from "./window";

const props = defineProps<{ timeline: Timeline; detail?: DetailAccess | undefined; readTool?: ToolOutput | undefined; scope: string }>();
const emit = defineEmits<{ file: [event: Event, files: NonNullable<Message["fileDiff"]>["files"], index: number] }>();
const index = props.timeline.index;
const mode = ref(useAppearance().mode);
const gates = shallowRef(index.gates);
const running = computed(() => {
  const history = props.timeline.history;
  void gates.value;
  return runningParents([...(history?.subagentIndex ?? []), ...index.delegations], history?.sessionId ?? "");
});
const message = ref("");
const limit = ref(WINDOW_SIZE);
const items = shallowRef<readonly Message[]>([]);
function refresh() {
  const total = index.range(props.scope, 0, 0).total;
  items.value = index.range(props.scope, Math.max(0, total - limit.value), limit.value).items;
  hidden.value = Math.max(0, total - limit.value);
}
const hidden = ref(0);
const stepTimings = new Map<string, StepTimingRecord>();
const nowMs = ref(Date.now());
let tickTimer: ReturnType<typeof setInterval> | undefined;
function stopStepTicker() {
  if (tickTimer !== undefined) {
    clearInterval(tickTimer);
    tickTimer = undefined;
  }
}
watchEffect(() => {
  const hasLive = syncLiveStepTimings(items.value, stepTimings, Date.now());
  if (hasLive) {
    tickTimer ??= setInterval(() => { nowMs.value = Date.now(); }, 100);
  } else {
    stopStepTicker();
    nowMs.value = Date.now();
  }
});
const stepDurations = computed(() => computeStepDurations(items.value, stepTimings, nowMs.value));
function itemDuration(key: string): string {
  return formatStepDuration(stepDurations.value.get(key)?.ms);
}
function groupDuration(keys: readonly string[]): string {
  return formatStepDuration(sumStepDurations(keys, stepDurations.value)?.ms);
}
const deferCompactTail = computed(() => {
  if (mode.value !== "compact") return false;
  const list = items.value;
  if (!list.length) return false;
  let tailStart = 0;
  for (let i = list.length - 1; i >= 0; i--) {
    const it = list[i]!;
    if (it.kind === "user_prompt" || (it.kind === "assistant_message" && it.isComplete && it.text.trim().length > 0)) {
      tailStart = i + 1;
      break;
    }
  }
  if (tailStart >= list.length) return false;
  const tail = list.slice(tailStart);
  return tail.some(it => isTimedStepKind(it.kind)) && tail.some(isStepInProgress);
});
let frame: number | undefined;
const stop = index.subscribe(change => {
  gates.value = index.gates;
  if (change.kind === "reset") refresh();
  else if (change.scope === props.scope) frame ??= requestAnimationFrame(() => {
    frame = undefined;
    refresh();
  });
});
onBeforeUnmount(() => {
  stopStepTicker();
  stop();
  if (frame !== undefined) cancelAnimationFrame(frame);
});
const pendingOutside = computed(() => {
  const visible = new Set(items.value.map(rowKey));
  const { pendingApprovals, pendingElicitations } = gates.value;
  return [...pendingApprovals, ...pendingElicitations].flatMap(entry => {
    if (entry.subagentSessionId !== props.scope || visible.has(rowKey(entry))) return [];
    const item = index.read(props.scope, entry.itemKey, entry.anchorSeq).item;
    return item && ("approvalCard" in entry ? entry.approvalCard === item.approvalCard :
      entry.elicitationCard === item.elicitationCard) ? [item] : [];
  });
});
const entries = computed(() => display(items.value, mode.value, gates.value, deferCompactTail.value));
const cell = (item: Message) => ({ key: rowKey(item), item: shallowRef(item) });
async function copy() {
  const all = index.range(props.scope, 0, index.range(props.scope, 0, 0).total).items;
  try {
    await navigator.clipboard.writeText(all.map(item => item.text).filter(Boolean).join("\n\n"));
    message.value = "已复制已载入正文";
  } catch { message.value = "复制失败，请手动选择正文"; }
}
</script>

<template>
  <div class="toolbar">
    <div class="st-seg compact-modes">
      <button v-for="[id, title] in modes" :key="id" type="button" class="st-seg-btn" :aria-pressed="mode === id" @click="mode = id">{{ title }}</button>
    </div>
    <button type="button" class="copy-all" aria-label="复制已载入对话" title="复制已载入对话" :disabled="!items.length" @click="copy">
      <WorkbenchIcon name="copy" :size="12" />
    </button>
  </div>
  <p v-if="message" class="copy-status" role="status">{{ message }}</p>
  <aside v-if="pendingOutside.length" class="outside-gates" aria-label="更早的待办">
    <MessageRow :detail="detail" v-for="item in pendingOutside" :key="rowKey(item)" :cell="cell(item)" readonly-detail
                :approvals="undefined" :gates="gates" />
  </aside>
  <button v-if="hidden" class="earlier-btn" @click="limit += WINDOW_SIZE; refresh()">显示更早记录（剩余 {{ hidden }} 条）</button>
  <section aria-label="子代理对话">
    <template v-for="entry in entries" :key="JSON.stringify([entry.kind, entry.key, entry.kind === 'item' ? entry.item.anchorSeq : entry.items[0]?.anchorSeq])">
      <template v-if="entry.kind === 'item'">
        <MessageRow :detail="detail" :running="running" :read-tool="readTool" :cell="cell(entry.item)" readonly-detail
                    :expanded="mode === 'expanded'" :mode="mode" :duration="itemDuration(rowKey(entry.item))"
                    :approvals="undefined" :gates="gates" />
        <button v-for="(file, i) in entry.item.fileDiff?.files" :key="i" class="file mono"
                @click="entry.item.fileDiff && emit('file', $event, entry.item.fileDiff.files, i)">{{ file.path }}</button>
      </template>
      <details v-else :open="mode === 'expanded'" class="child-fold">
        <summary>
          <span class="fold-spark">
            <WorkbenchIcon :name="entry.kind === 'compact_work_fold' ? 'layers' : 'search'" :size="12" />
          </span>
          <span>{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.items.length + " 步工作流" : "只读探索 · " + entry.items.length }}</span>
          <WorkbenchIcon name="chevron-right" :size="11" class="fold-caret" />
          <span v-if="groupDuration(entry.items.map(rowKey))" class="fold-dur mono">{{ groupDuration(entry.items.map(rowKey)) }}</span>
        </summary>
        <div class="child-fold-body">
          <MessageRow :detail="detail" :running="running" :read-tool="readTool" v-for="item in entry.items" :key="rowKey(item)" :cell="cell(item)" readonly-detail
                      :expanded="mode === 'expanded'" :mode="mode" :duration="itemDuration(rowKey(item))"
                      :approvals="undefined" :gates="gates" />
        </div>
      </details>
    </template>
  </section>
</template>

<style scoped>
.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  margin-block: 2px 6px;
}

.compact-modes {
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 0;
}

.compact-modes .st-seg-btn {
  height: 22px;
  padding: 0 7px;
  border-radius: 5px;
  font-size: 11px;
}

.copy-all {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.copy-status {
  margin: 0 0 8px;
  font-size: 11.5px;
  color: var(--emerald-text);
}

.earlier-btn {
  width: 100%;
  height: 28px;
  margin-bottom: 8px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-default);
}

.file {
  display: inline-flex;
  align-items: center;
  height: 24px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 11.5px;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent-text);
  max-width: 100%;
  overflow-wrap: anywhere;
  margin: 0 6px 6px 0;
}

.child-fold {
  margin-block: 4px;
}
.child-fold > summary {
  list-style: none;
  width: 100%;
  text-align: left;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  font-size: 12px;
  font-weight: 550;
  color: var(--text-secondary);
  cursor: pointer;
  user-select: none;
  display: flex;
  align-items: center;
  gap: 7px;
}
.child-fold > summary::-webkit-details-marker {
  display: none;
}

@media (hover: hover) and (pointer: fine) {
  .copy-all:hover:not(:disabled),
  .earlier-btn:hover,
  .child-fold > summary:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .file:hover {
    background: var(--bg-surface-hover);
  }
}
.fold-spark {
  color: var(--accent);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}
.fold-caret {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.child-fold[open] > summary .fold-caret {
  transform: rotate(90deg);
}
.fold-dur {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.child-fold-body {
  margin: 2px 0 2px;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

section {
  min-width: 0;
  user-select: text;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
</style>
