<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from "vue";
import type { Timeline, Message } from "../../models";
import { modes, useAppearance } from "../../models";
import { runningParents } from "../../shared/cards";
import { display } from "./display";
import type { ReadDetail, ToolOutput } from "../../actions/management";
import MessageInspector from "./MessageInspector.vue";
import MessageRow from "./MessageRow.vue";
import { WINDOW_SIZE } from "./window";

const props = defineProps<{ timeline: Timeline; readDetail: ReadDetail; readTool?: ToolOutput | undefined; scope: string }>();
const emit = defineEmits<{ file: [event: Event, files: NonNullable<Message["fileDiff"]>["files"], index: number] }>();
const index = props.timeline.index;
const mode = ref(useAppearance().mode);
const gates = shallowRef(index.gates);
const running = computed(() => {
  const history = props.timeline.history;
  void gates.value;
  return runningParents([...(history?.subagentIndex ?? []), ...index.delegations], history?.sessionId ?? "");
});
const inspected = ref<{ key: string; anchor: number }>();
const selected = computed(() => {
  void items.value;
  return inspected.value ? index.read(props.scope, inspected.value.key, inspected.value.anchor).item : undefined;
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
  stop();
  if (frame !== undefined) cancelAnimationFrame(frame);
});
const pendingOutside = computed(() => {
  const visible = new Set(items.value.map(item => item.itemKey));
  const { pendingApprovals, pendingElicitations } = gates.value;
  return [...pendingApprovals, ...pendingElicitations].flatMap(entry => {
    if (entry.subagentSessionId !== props.scope || visible.has(entry.itemKey)) return [];
    const item = index.read(props.scope, entry.itemKey).item;
    return item && ("approvalCard" in entry ? entry.approvalCard === item.approvalCard :
      entry.elicitationCard === item.elicitationCard) ? [item] : [];
  });
});
const entries = computed(() => display(items.value, mode.value, gates.value));
const cell = (item: Message) => ({ key: item.itemKey, item: shallowRef(item) });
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
    <button v-for="[id, title] in modes" :key="id" :aria-pressed="mode === id" @click="mode = id">{{ title }}</button>
    <button :disabled="!items.length" @click="copy">复制已载入对话</button>
  </div>
  <p v-if="message" role="status">{{ message }}</p>
  <aside v-if="pendingOutside.length" aria-label="更早的待办">
    <MessageRow v-for="item in pendingOutside" :key="JSON.stringify([item.itemKey, item.anchorSeq])" @inspect="(key, _, anchor) => inspected = { key, anchor }" :cell="cell(item)" readonly-detail
                :approvals="undefined" :gates="gates" />
  </aside>
  <button v-if="hidden" @click="limit += WINDOW_SIZE; refresh()">显示更早记录（剩余 {{ hidden }} 条）</button>
  <section aria-label="子代理对话" :data-testid="'subagent-modal-timeline-' + scope">
    <template v-if="selected">
      <button @click="inspected = undefined">关闭消息数据</button>
      <MessageInspector :item="selected" :read="readDetail" />
    </template>
    <template v-for="entry in entries" :key="JSON.stringify([entry.kind, entry.key, entry.kind === 'item' ? entry.item.anchorSeq : null])">
      <template v-if="entry.kind === 'item'">
        <MessageRow :running="running" :read-tool="readTool" @inspect="(key, _, anchor) => inspected = { key, anchor }" :usage="entry.associatedTurnUsage" :cell="cell(entry.item)" readonly-detail :expanded="mode === 'expanded'" :approvals="undefined" :gates="gates" />
        <button v-for="(file, i) in entry.item.fileDiff?.files" :key="i" class="file"
                @click="entry.item.fileDiff && emit('file', $event, entry.item.fileDiff.files, i)">{{ file.path }}</button>
      </template>
      <details v-else :open="mode === 'expanded'">
        <summary>{{ entry.kind === "compact_work_fold" ? "已执行 " + entry.items.length + " 步工作流" : "只读探索 · " + entry.items.length }}</summary>
        <MessageRow :running="running" :read-tool="readTool" v-for="item in entry.items" :key="item.itemKey" @inspect="(key, _, anchor) => inspected = { key, anchor }" :cell="cell(item)" readonly-detail
                    :expanded="mode === 'expanded'" :approvals="undefined" :gates="gates" />
      </details>
    </template>
  </section>
</template>

<style scoped>
.toolbar { display: flex; flex-wrap: wrap; gap: 4px; margin-block: 10px; }
button, summary { padding: 6px 9px; border-radius: 7px; background: var(--bg-input); cursor: pointer; }
button[aria-pressed=true], .file { background: var(--accent-soft); color: var(--accent); }
button:disabled { opacity: .55; }
.file { max-width: 100%; overflow-wrap: anywhere; margin: 0 6px 6px 0; }
section { min-width: 0; user-select: text; }
</style>
