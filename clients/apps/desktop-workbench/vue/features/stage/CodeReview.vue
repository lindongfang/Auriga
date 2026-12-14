<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef, watch } from "vue";
import type { Turn } from "../../actions/turn";
import { relativeFile } from "../../shared/review";
import { computeDiffStatBlocks, computeNextLineSelection, foldSplitContext, formatLineRangeRef,
  type ParsedLineRefSpec, type SplitViewSegment } from "../../../code/diff-engine";
import type { CodeDocument, Entry } from "./files";

const props = defineProps<{ fromCommand?: boolean; doc: CodeDocument; entry: Entry; turn: Turn | undefined; initial: ParsedLineRefSpec | null }>();
const emit = defineEmits<{ cited: [] }>();
const root = ref<HTMLElement>();
const search = ref<HTMLInputElement>();
const split = ref(!!props.fromCommand && props.doc.deleted);
const wrap = ref(false);
const expanded = ref(false);
const folds = ref<Record<string, boolean>>({});
const finding = ref(false);
const query = ref("");
const message = ref("");
const question = ref("");
const current = ref(-1);
const block = ref(-1);
const start = ref(0);
const take = 120;
const empty = { anchor: null, range: { start: null, end: null } };
const selection = shallowRef<ReturnType<typeof computeNextLineSelection>>(empty);
const selected = computed(() => selection.value.range);
const path = props.entry.path;
const lines = props.doc.lines;
const pairs = props.doc.pairs;
const additions = pairs.filter(p => p.right?.type === "add").length;
const deletions = pairs.filter(p => p.left?.type === "del").length;
const changed = additions + deletions > 0;
const stats = computeDiffStatBlocks(additions, deletions);
const rows = computed<readonly SplitViewSegment[]>(() => split.value
  ? foldSplitContext(pairs, { fileKey: path, expandAll: expanded.value, expandedHunkKeys: folds.value,
    searchActive: finding.value })
  : lines.map(line => ({ kind: "pair", pair: { left: null, right: { type: "ctx", text: line.text,
    newLineNumber: line.lineNumber, oldLineNumber: null }, changeBlockIdx: null,
    leftWordSegments: null, rightWordSegments: null } })));
const blocks = computed(() => {
  const result: number[] = [];
  let last: number | null = null;
  rows.value.forEach((row, i) => {
    if (row.kind !== "pair") return;
    const id = row.pair.changeBlockIdx;
    if (id !== null && id !== last) result.push(i);
    last = id;
  });
  return result;
});
const matches = computed(() => {
  const locations: { line: number; old: boolean; column: number }[] = [];
  const q = query.value.toLowerCase();
  if (!q) return locations;
  rows.value.forEach((row, i) => {
    if (row.kind !== "pair") return;
    for (const cell of [row.pair.left, row.pair.right]) {
      if (!cell) continue;
      const text = cell.text.toLowerCase();
      for (let n = text.indexOf(q); n !== -1; n = text.indexOf(q, n + q.length)) {
        locations.push({ line: i, old: cell === row.pair.left, column: n });
      }
    }
  });
  return locations;
});
const hits = computed(() => matches.value.map(hit => hit.line));
function mark(i: number, old: boolean) {
  const match = matches.value[current.value];
  return match && match.line === i && match.old === old ? match.column : -1;
}
function jump(i?: number) {
  if (i === undefined || i < 0) return;
  start.value = Math.max(0, Math.min(i - 12, rows.value.length - take));
  void nextTick(() => root.value?.querySelector("#review-line-" + i)?.scrollIntoView({ block: "nearest" }));
}
function step(delta: number, change = false) {
  const index = change ? block : current;
  const list = change ? blocks.value : hits.value;
  if (!list.length) return;
  index.value = (index.value < 0 ? (delta > 0 ? 0 : list.length - 1) : (index.value + delta + list.length) % list.length);
  jump(list[index.value]);
}
watch(query, () => { current.value = -1; step(1); });
watch(rows, () => { start.value = 0; block.value = -1; current.value = -1; if (query.value) step(1); });
function find() {
  finding.value = true;
  void nextTick(() => search.value?.focus());
}
function keydown(event: KeyboardEvent) {
  if (event.isComposing) return;
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
    event.preventDefault();
    find();
  }
}
function escape() {
  if (finding.value) { finding.value = false; query.value = ""; }
  else if (selection.value.anchor !== null) { selection.value = empty; question.value = ""; }
  else return false;
  root.value?.focus();
  return true;
}
defineExpose({ escape });
function choose(n: number, shift: boolean) {
  selection.value = computeNextLineSelection(selected.value, selection.value.anchor, n, shift);
  message.value = "";
}
const inRange = (n: number | null) => n != null && selected.value.start != null && selected.value.end != null &&
  n >= selected.value.start && n <= selected.value.end;
const picked = computed(() => lines.filter(line => inRange(line.lineNumber)));
const citation = computed(() => selected.value.start && selected.value.end && relativeFile(path)
  ? formatLineRangeRef(path, selected.value.start, selected.value.end) : "");
const canCite = computed(() => props.turn && !props.turn.state.locked && relativeFile(path) && !props.doc.deleted);
function cite(whole: boolean, ask = false) {
  const { start, end } = selected.value;
  if (!canCite.value || (!whole && (!start || !end || picked.value.length !== end - start + 1)) ||
      !props.turn?.cite(path, whole ? null : start, whole ? null : end, ask ? question.value : "")) {
    message.value = "引用不可用，请检查选区和会话状态。";
    return;
  }
  emit("cited");
}
async function copy(text: string) {
  try { await navigator.clipboard.writeText(text); message.value = "已复制"; }
  catch { message.value = "复制失败，请手动选择文本。"; }
}
onMounted(() => {
  root.value?.focus();
  const range = props.initial;
  if (range?.start && range.end) {
    const i = lines.findIndex(line => line.lineNumber === range.start);
    if (i >= 0 && lines.some(line => line.lineNumber === range.end)) {
      choose(range.start, false);
      if (range.start !== range.end) choose(range.end, true);
      jump(i);
    } else message.value = "引用行号已失效";
  }
});
</script>

<template>
  <section ref="root" tabindex="-1" aria-label="代码审阅" @keydown="keydown">
    <div class="tools">
      <button :aria-pressed="!split" @click="split = false">源码</button>
      <button :aria-pressed="split" :disabled="!changed && !doc.deleted" @click="split = true">Split</button>
      <span v-if="changed">+{{ additions }} −{{ deletions }} <i v-for="(kind, i) in stats" :key="i" :class="kind" /></span>
      <button :aria-pressed="wrap" @click="wrap = !wrap">换行</button>
      <button @click="find">页内搜索</button>
      <template v-if="split">
        <button @click="step(-1, true)">上一处变更</button>{{ block + 1 }}/{{ blocks.length }}
        <button @click="step(1, true)">下一处变更</button>
        <button @click="expanded = !expanded; folds = {}">{{ expanded ? "折叠上下文" : "展开上下文" }}</button>
      </template>
    </div>
    <div v-if="finding" class="tools">
      <input ref="search" v-model="query" aria-label="查找代码" @keydown.enter.prevent="step($event.shiftKey ? -1 : 1)" />
      <span>{{ current + 1 }}/{{ hits.length }}</span>
    </div>
    <button v-if="doc.deleted && !split" @click="split = true">文件已删除，查看旧版差异</button>
    <button v-if="start" @click="start = Math.max(0, start - take)">上一页</button>
    <div class="code" :class="{ split, wrap }">
      <template v-for="(row, i) in rows.slice(start, start + take)" :key="i + start">
        <button v-if="row.kind === 'hunk_fold'" @click="folds[row.key] = !row.expanded">
          {{ row.expanded ? "折叠" : "展开" }} {{ row.hiddenCount }} 行
        </button>
        <div v-else :id="'review-line-' + (start + i)" class="line"
             :class="{ hit: hits[current] === start + i || blocks[block] === start + i }">
          <div v-if="split" :class="row.pair.left?.type">
            <span>{{ row.pair.left?.oldLineNumber }}</span><code v-if="row.pair.left && mark(start + i, true) >= 0">{{ row.pair.left.text.slice(0, mark(start + i, true)) }}<mark>{{ row.pair.left.text.slice(mark(start + i, true), mark(start + i, true) + query.length) }}</mark>{{ row.pair.left.text.slice(mark(start + i, true) + query.length) }}</code>
            <code v-else>{{ row.pair.left?.text }}</code>
          </div>
          <div :class="[row.pair.right?.type, { chosen: inRange(row.pair.right?.newLineNumber ?? null) }]">
            <button v-if="row.pair.right?.newLineNumber" :aria-label="'新版第 ' + row.pair.right.newLineNumber + ' 行'"
                    @click="choose(row.pair.right.newLineNumber, $event.shiftKey)">{{ row.pair.right.newLineNumber }}</button>
            <code v-if="row.pair.right && mark(start + i, false) >= 0">{{ row.pair.right.text.slice(0, mark(start + i, false)) }}<mark>{{ row.pair.right.text.slice(mark(start + i, false), mark(start + i, false) + query.length) }}</mark>{{ row.pair.right.text.slice(mark(start + i, false) + query.length) }}</code>
            <code v-else>{{ row.pair.right?.text }}</code>
          </div>
        </div>
      </template>
    </div>
    <button v-if="start + take < rows.length" @click="start += take">下一页</button>
    <div v-if="citation" class="tools">
      <strong>{{ citation }} · {{ picked.length }} 行</strong>
      <button @click="copy(picked.map(line => line.text).join('\n'))">复制选区</button>
      <button :disabled="!canCite" @click="cite(false)">引用回对话</button>
      <input v-model="question" aria-label="追问问题" placeholder="输入关于选区的问题" />
      <button :disabled="!canCite || !question.trim()" @click="cite(false, true)">追问选区</button>
    </div>
    <footer class="tools">{{ lines.length }} lines
      <button @click="copy(doc.source)">复制全文</button>
      <button :disabled="!canCite" @click="cite(true)">引用整份文件</button>
    </footer>
    <p role="status">{{ message }}</p>
  </section>
</template>

<style scoped>
.tools { display: flex; flex-wrap: wrap; gap: 5px; align-items: center; margin-block: 8px; }
button, input { border-radius: 6px; padding: 5px; background: var(--bg-input); max-width: 100%; }
button:hover { color: var(--accent); }
i { display: inline-block; width: 5px; height: 10px; margin-inline: 1px; }
i.add { background: var(--accent); }
i.del { background: var(--warning); }
.code { max-height: 45dvh; overflow: auto; background: var(--bg-code); font: 12px/1.6 var(--font-mono); user-select: text; }
.line { display: grid; min-width: 100%; width: max-content; }
.split .line { grid-template-columns: repeat(2, 1fr); }
.wrap .line { width: 100%; }
.line > div { display: flex; min-width: 0; }
.line span, .line button { color: var(--text-muted); min-width: 36px; padding: 0 4px; text-align: right; margin-right: 6px; }
code { white-space: pre; }
.wrap code { white-space: pre-wrap; overflow-wrap: anywhere; }
.add, .chosen { background: var(--accent-soft); }
.del { background: var(--review-delete); }
mark { color: var(--on-accent); background: var(--accent); }
.hit { outline: 2px solid var(--accent); outline-offset: -2px; }
</style>
