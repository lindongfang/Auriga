<script setup lang="ts">
import type { DetailAccess } from "../../actions/detail-access";
import { keyedFiles, rowKey } from "../../shared/row";
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import type { Timeline, Message } from "../../models";
import { modes, useAppearance } from "../../models";
import { runningParents } from "../../shared/cards";
import { isStepInProgress, isTimedStepKind, timingKey } from "../../shared/timing";
import { useStepDurations } from "./useStepDurations";
import { display } from "./display";
import type { ToolOutput } from "../../actions/management";
import MessageRow from "./MessageRow.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";
import { bindWindow } from "./window";

const props = defineProps<{ timeline: Timeline; detail?: DetailAccess | undefined; readTool?: ToolOutput | undefined; scope: string }>();
const emit = defineEmits<{ file: [event: Event, item: Message, index: number] }>();
function review(event: Event, item: Message, index: number) {
  if (item.subagentSessionId === props.scope) emit("file", event, item, index);
}
function bind() {
  return bindWindow(props.timeline.index, flush => {
    const token = requestAnimationFrame(flush);
    return () => cancelAnimationFrame(token);
  }, () => ({ bottom: true }), () => {}, props.scope);
}
const view = shallowRef(bind());
const clipboard = useClipboard();
const message = ref("");
const messageError = ref(false);
let copyTicket = 0;
function resetCopy() {
  copyTicket++;
  message.value = "";
  messageError.value = false;
}
watch([() => props.timeline.index, () => props.scope], () => {
  resetCopy();
  view.value.dispose();
  view.value = bind();
});
onBeforeUnmount(() => {
  resetCopy();
  view.value.dispose();
});
const mode = ref(useAppearance().mode);
const gates = computed(() => view.value.state.gates);
const running = computed(() => {
  const history = props.timeline.history;
  void gates.value;
  return runningParents([...(history?.subagentIndex ?? []), ...props.timeline.index.delegations], history?.sessionId ?? "");
});
const hidden = computed(() => view.value.state.start);
const items = computed(() => view.value.state.cells.map(cell => cell.item.value));
const visible = computed(() => new Map(view.value.state.cells.map(cell => [cell.key, cell])));
const cell = (item: Message) => visible.value.get(rowKey(item))!;
const { itemDuration, groupDuration } = useStepDurations(items, () => props.timeline.index);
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
const pendingOutside = computed(() => {
  const { pendingApprovals, pendingElicitations } = gates.value;
  return [...pendingApprovals, ...pendingElicitations].flatMap(entry => {
    const key = rowKey(entry);
    if (entry.subagentSessionId !== props.scope || visible.value.has(key)) return [];
    const item = props.timeline.index.read(props.scope, entry.itemKey, entry.anchorSeq).item;
    return item && ("approvalCard" in entry ? entry.approvalCard === item.approvalCard :
      entry.elicitationCard === item.elicitationCard) ? [{ key, item: shallowRef(item) }] : [];
  });
});
const entries = computed(() => display(items.value, mode.value, gates.value, deferCompactTail.value));
async function copy() {
  const index = props.timeline.index;
  const scope = props.scope;
  const current = ++copyTicket;
  message.value = "";
  messageError.value = false;
  const all = index.range(scope, 0, index.range(scope, 0, 0).total).items;
  try {
    await clipboard.writeText(all.map(item => item.text).filter(Boolean).join("\n\n"));
    if (current === copyTicket && props.timeline.index === index && props.scope === scope) {
      messageError.value = false;
      message.value = "已复制已载入正文";
    }
  } catch {
    if (current === copyTicket && props.timeline.index === index && props.scope === scope) {
      messageError.value = true;
      message.value = "复制失败，请手动选择正文";
    }
  }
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
  <p v-if="message" class="copy-status" :class="{ 'is-error': messageError }" role="status">{{ message }}</p>
  <aside v-if="pendingOutside.length" class="outside-gates" aria-label="更早的待办">
    <MessageRow :detail="detail" v-for="pending in pendingOutside" :key="pending.key" :cell="pending" readonly-detail
                :approvals="undefined" :gates="gates" />
  </aside>
  <button v-if="hidden" class="earlier-btn" @click="view.showEarlier()">显示更早记录（剩余 {{ hidden }} 条）</button>
  <section aria-label="子代理对话">
    <template v-for="entry in entries" :key="JSON.stringify([entry.kind, entry.key, entry.kind === 'item' ? entry.item.anchorSeq : entry.items[0]?.anchorSeq])">
      <template v-if="entry.kind === 'item'">
        <MessageRow :detail="detail" :running="running" :read-tool="readTool" :review-file="review" :cell="cell(entry.item)" readonly-detail
                    :expanded="mode === 'expanded'" :mode="mode" :duration="itemDuration(timingKey(entry.item))"
                    :approvals="undefined" :gates="gates" />
        <button v-for="{ file, index: i, key } in keyedFiles(entry.item.fileDiff?.files)" :key="key" class="file mono"
                @click="review($event, entry.item, i)">{{ file.path }}</button>
      </template>
      <details v-else :open="mode === 'expanded'" class="child-fold">
        <summary>
          <span class="fold-spark">
            <WorkbenchIcon :name="entry.kind === 'compact_work_fold' ? 'layers' : 'search'" :size="12" />
          </span>
          <span>{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.items.length + " 步工作流" : "只读探索 · " + entry.items.length }}</span>
          <WorkbenchIcon name="chevron-right" :size="11" class="fold-caret" />
          <span v-if="groupDuration(entry.items.map(timingKey))" class="fold-dur mono">{{ groupDuration(entry.items.map(timingKey)) }}</span>
        </summary>
        <div class="child-fold-body">
          <MessageRow :detail="detail" :running="running" :read-tool="readTool" :review-file="review" v-for="item in entry.items" :key="rowKey(item)" :cell="cell(item)" readonly-detail
                      :expanded="mode === 'expanded'" :mode="mode" :duration="itemDuration(timingKey(item))"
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
.copy-status.is-error {
  color: var(--danger-text);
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
