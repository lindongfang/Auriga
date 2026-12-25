<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Turn } from "../../actions/turn";
import { relativeFile } from "../../shared/review";
import {
  computeNextLineSelection,
  foldSplitContext,
  formatLineRangeRef,
  type ParsedLineRefSpec,
  type SplitViewSegment,
} from "../../../code/diff-engine";
import { tokenizeCodeLine } from "../../../markdown/highlight";
import type { CodeDocument, Entry } from "./files";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";

const props = defineProps<{
  fromCommand?: boolean;
  doc: CodeDocument;
  entry: Entry;
  turn: Turn | undefined;
  initial: ParsedLineRefSpec | null;
}>();
const emit = defineEmits<{ cited: [] }>();

const root = ref<HTMLElement>();
const search = ref<HTMLInputElement>();
const split = ref(!!props.fromCommand && props.doc.deleted);
const wrap = ref(false);
const expanded = ref(false);
const folds = ref<Record<string, boolean>>({});
const finding = ref(false);
const query = ref("");
const clipboard = useClipboard();
const message = ref("");
const messageError = ref(false);
let copyTicket = 0;
onBeforeUnmount(() => { copyTicket++; });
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

const ext = computed(() => {
  const m = /\.([a-zA-Z0-9]+)$/.exec(path || "");
  return m ? m[1]!.toLowerCase() : "";
});
const langLabel = computed(() => ext.value ? ext.value.toUpperCase() : "TEXT");

const isAddedFile = computed(() => {
  if (props.doc.deleted) return false;
  if ("changeKind" in props.entry && props.entry.changeKind === "added") return true;
  if ("snapshot" in props.entry && props.entry.snapshot.kind === "add") return true;
  return pairs.length > 0 && pairs.every(p => p.left === null);
});

const splitLeftTitle = computed(() =>
  props.doc.deleted ? "删除前" : (isAddedFile.value ? "原文件不存在" : "变更前"));
const splitRightTitle = computed(() =>
  props.doc.deleted ? "已删除" : (isAddedFile.value ? "新增内容" : "变更后"));

const rows = computed<readonly SplitViewSegment[]>(() => split.value
  ? foldSplitContext(pairs, {
      fileKey: path,
      expandAll: expanded.value,
      expandedHunkKeys: folds.value,
      searchActive: finding.value,
    })
  : lines.map(line => ({
      kind: "pair",
      pair: {
        left: null,
        right: { type: "ctx", text: line.text, newLineNumber: line.lineNumber, oldLineNumber: null },
        changeBlockIdx: null,
        leftWordSegments: null,
        rightWordSegments: null,
      },
    })));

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
defineExpose({ escape, focus: () => root.value?.focus() });

function choose(n: number, shift: boolean) {
  copyTicket++;
  selection.value = computeNextLineSelection(selected.value, selection.value.anchor, n, shift);
  message.value = "";
  messageError.value = false;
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
    messageError.value = true;
    message.value = "引用不可用，请检查选区和会话状态。";
    return;
  }
  emit("cited");
}

async function copy(text: string) {
  const current = ++copyTicket;
  message.value = "";
  messageError.value = false;
  try {
    await clipboard.writeText(text);
    if (current === copyTicket) {
      messageError.value = false;
      message.value = "已复制";
    }
  } catch {
    if (current === copyTicket) {
      messageError.value = true;
      message.value = "复制失败，请手动选择文本。";
    }
  }
}

onMounted(() => {
  const range = props.initial;
  if (range?.start && range.end) {
    split.value = false;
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
  <section ref="root" tabindex="-1" aria-label="代码审阅" class="code-viewer focus-frame" @keydown="keydown">
    <div class="tools top-tools">
      <div class="st-seg mode-seg">
        <button type="button" class="st-seg-btn" :aria-pressed="!split" @click="split = false">源码</button>
        <button type="button" class="st-seg-btn" aria-label="Split" :aria-pressed="split"
                :disabled="!changed && !doc.deleted" @click="split = true">Diff</button>
      </div>

      <template v-if="split">
        <div class="hunk-acts">
          <button type="button" class="tool-ico-btn" aria-label="上一处变更" title="上一处变更"
                  :disabled="!blocks.length" @click="step(-1, true)">
            <WorkbenchIcon name="chevron-up" :size="13" />
          </button>
          <span class="mono count-label">{{ blocks.length ? (block >= 0 ? block + 1 : 1) + "/" + blocks.length : "0/0" }}</span>
          <button type="button" class="tool-ico-btn" aria-label="下一处变更" title="下一处变更"
                  :disabled="!blocks.length" @click="step(1, true)">
            <WorkbenchIcon name="chevron-down" :size="13" />
          </button>
          <button type="button" class="tool-ico-btn"
                  :aria-label="expanded ? '折叠上下文' : '展开上下文'"
                  :title="expanded ? '收起未变更上下文' : '展开所有行'"
                  :aria-pressed="expanded"
                  @click="expanded = !expanded; folds = {}">
            <WorkbenchIcon :name="expanded ? 'fold' : 'unfold'" :size="13" />
          </button>
        </div>
      </template>

      <div class="tool-acts">
        <button type="button" class="tool-ico-btn" aria-label="换行" :aria-pressed="wrap" title="自动换行" @click="wrap = !wrap">
          <WorkbenchIcon name="wrap-text" :size="13" />
        </button>
        <button type="button" class="tool-ico-btn" aria-label="页内搜索" :aria-pressed="finding" title="文件内查找 (Ctrl+F)" @click="find">
          <WorkbenchIcon name="search" :size="13" />
        </button>
      </div>
    </div>

    <div v-if="finding" class="tools search-bar">
      <WorkbenchIcon name="search" :size="12" class="search-inline-ico" />
      <input ref="search" v-model="query" class="find-input" aria-label="查找代码" placeholder="在代码中查找…"
             @keydown.enter.prevent="step($event.shiftKey ? -1 : 1)" />
      <span class="mono count-label">{{ hits.length ? (current + 1) + "/" + hits.length : "0/0" }}</span>
      <button type="button" class="tool-ico-btn" title="关闭查找" @click="finding = false; query = ''">
        <WorkbenchIcon name="x" :size="12" />
      </button>
    </div>

    <button v-if="doc.deleted && !split" type="button" class="deleted-banner" @click="split = true">文件已删除，查看旧版差异</button>
    <button v-if="start" type="button" class="page-btn" @click="start = Math.max(0, start - take)">上一页</button>

    <div class="code" :class="{ split, wrap }">
      <div v-if="split" class="split-head" aria-hidden="true">
        <div class="split-col-head is-left">{{ splitLeftTitle }}</div>
        <div class="split-col-head">{{ splitRightTitle }}</div>
      </div>

      <template v-for="(row, i) in rows.slice(start, start + take)" :key="i + start">
        <button v-if="row.kind === 'hunk_fold'" type="button" class="fold-bar" @click="folds[row.key] = !row.expanded">
          <WorkbenchIcon :name="row.expanded ? 'fold' : 'unfold'" :size="11" />
          <span>{{ row.expanded ? "折叠" : "展开" }} {{ row.hiddenCount }} 行</span>
        </button>
        <div v-else :id="'review-line-' + (start + i)" class="line"
             :class="{ hit: hits[current] === start + i || blocks[block] === start + i }">
          <div v-if="split" :class="[row.pair.left?.type, { 'is-empty-cell': !row.pair.left }]">
            <span class="gutter-num">{{ row.pair.left?.oldLineNumber }}</span>
            <i class="line-sign" aria-hidden="true">{{ row.pair.left?.type === "del" ? "-" : "" }}</i>
            <code v-if="row.pair.left && mark(start + i, true) >= 0">{{ row.pair.left.text.slice(0, mark(start + i, true)) }}<mark>{{ row.pair.left.text.slice(mark(start + i, true), mark(start + i, true) + query.length) }}</mark>{{ row.pair.left.text.slice(mark(start + i, true) + query.length) }}</code>
            <code v-else-if="row.pair.left"><span v-for="(tok, ti) in tokenizeCodeLine(row.pair.left.text, ext)" :key="ti" :class="tok.kind !== 'plain' ? 'tok-' + tok.kind : undefined">{{ tok.text }}</span></code>
            <code v-else />
          </div>
          <div :class="[row.pair.right?.type, { chosen: inRange(row.pair.right?.newLineNumber ?? null), 'is-empty-cell': split && !row.pair.right }]">
            <button v-if="row.pair.right?.newLineNumber" type="button" class="gutter-num"
                    :aria-label="'新版第 ' + row.pair.right.newLineNumber + ' 行'"
                    @click="choose(row.pair.right.newLineNumber, $event.shiftKey)">{{ row.pair.right.newLineNumber }}</button>
            <span v-else class="gutter-num" />
            <i v-if="split" class="line-sign" aria-hidden="true">{{ row.pair.right?.type === "add" ? "+" : "" }}</i>
            <code v-if="row.pair.right && mark(start + i, false) >= 0">{{ row.pair.right.text.slice(0, mark(start + i, false)) }}<mark>{{ row.pair.right.text.slice(mark(start + i, false), mark(start + i, false) + query.length) }}</mark>{{ row.pair.right.text.slice(mark(start + i, false) + query.length) }}</code>
            <code v-else-if="row.pair.right"><span v-for="(tok, ti) in tokenizeCodeLine(row.pair.right.text, ext)" :key="ti" :class="tok.kind !== 'plain' ? 'tok-' + tok.kind : undefined">{{ tok.text }}</span></code>
            <code v-else />
          </div>
        </div>
      </template>
    </div>

    <button v-if="start + take < rows.length" type="button" class="page-btn" @click="start += take">下一页</button>

    <div v-if="citation" class="cite-card">
      <div class="cite-head">
        <strong class="cite-range mono">{{ citation }} · {{ picked.length }} 行</strong>
        <div class="cite-head-acts">
          <button type="button" class="bar-btn" @click="copy(picked.map(line => line.text).join('\n'))">
            <WorkbenchIcon name="copy" :size="11.5" /><span>复制选区</span>
          </button>
          <button type="button" class="bar-btn accent" :disabled="!canCite" @click="cite(false)">
            <WorkbenchIcon name="at-sign" :size="11.5" /><span>引用回对话</span>
          </button>
        </div>
      </div>
      <div class="cite-ask-row">
        <input v-model="question" class="ask-input" aria-label="追问问题" placeholder="输入关于选区的问题…"
               @keydown.enter.prevent="canCite && question.trim() && cite(false, true)" />
        <button type="button" class="btn-primary ask-btn" :disabled="!canCite || !question.trim()" @click="cite(false, true)">追问选区</button>
      </div>
    </div>

    <footer class="tools foot-tools">
      <span class="mono foot-meta">{{ langLabel }} · {{ lines.length }} 行 · UTF-8</span>
      <div class="foot-acts">
        <button type="button" class="foot-btn" @click="copy(doc.source)">
          <WorkbenchIcon name="copy" :size="11.5" /><span>复制全文</span>
        </button>
        <button type="button" class="foot-btn is-cite" aria-label="引用整份文件" :disabled="!canCite" @click="cite(true)">
          <WorkbenchIcon name="at-sign" :size="11.5" /><span>引用文件</span>
        </button>
      </div>
    </footer>

    <p class="status-note" :class="{ 'is-error': messageError }" role="status">{{ message }}</p>
  </section>
</template>

<style scoped>
.code-viewer {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
}

.tools {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
  padding: 5px 10px 7px;
  flex-shrink: 0;
}

.top-tools {
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--border-hairline);
}

.mode-seg {
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 0;
}

.mode-seg .st-seg-btn {
  height: 23px;
  padding: 0 10px;
  border-radius: 5.5px;
  font-size: 12px;
}

.tool-acts,
.hunk-acts,
.foot-acts,
.cite-head-acts {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}

.foot-acts {
  margin-left: auto;
  gap: 6px;
}

.tool-ico-btn {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  background: transparent;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.tool-ico-btn[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent-text);
}

.bar-btn {
  height: 24px;
  padding: 0 8px;
  border-radius: 5.5px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.bar-btn.accent {
  color: var(--accent-text);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}

.count-label {
  font-size: 11.5px;
  color: var(--text-secondary);
  padding: 0 2px;
}

.search-bar {
  background: var(--bg-surface-subtle);
  border-bottom: 1px solid var(--border-hairline);
  flex-wrap: nowrap;
  padding: 5px 10px;
}

.search-inline-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}

.find-input,
.ask-input {
  flex: 1;
  min-width: 90px;
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  background: var(--bg-input);
  border: 1px solid var(--border-default);
  color: var(--text-primary);
  font-size: 11.5px;
  outline: none;
}
.find-input:focus,
.ask-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.deleted-banner,
.page-btn {
  margin: 4px 10px;
  height: 26px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  flex-shrink: 0;
}

.code {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 0 0 18px;
  background: var(--bg-canvas);
  font: 12.5px/1.65 var(--font-mono);
  user-select: text;
}
.code:not(.split) {
  padding-top: 8px;
}

.split-head {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  position: sticky;
  top: 0;
  z-index: var(--level-float);
  background: var(--bg-canvas);
  border-bottom: 1px solid var(--border-hairline);
}

.split-col-head {
  padding: 7px 12px;
  font: 500 12px/1.3 var(--font-sans);
  color: var(--text-muted);
}
.split-col-head.is-left {
  border-right: 1px solid var(--border-hairline);
}

.fold-bar {
  width: 100%;
  padding: 3px 12px;
  text-align: left;
  font-size: 11px;
  color: var(--accent-text);
  background: var(--bg-surface-subtle);
  border-block: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.line {
  display: grid;
  min-width: 100%;
  width: max-content;
}
.split .line {
  grid-template-columns: repeat(2, minmax(0, 1fr));
  width: 100%;
}
.wrap .line {
  width: 100%;
}
.line > div {
  display: flex;
  min-width: 0;
}
.split .line > div:first-child {
  border-right: 1px solid var(--border-hairline);
}
.is-empty-cell {
  background: var(--split-empty-bg);
}

.gutter-num {
  color: var(--text-muted);
  min-width: 44px;
  padding: 0 8px 0 6px;
  text-align: right;
  font-size: 11.5px;
  border-right: 1px solid var(--border-hairline);
  border-radius: 0;
  background: transparent;
  user-select: none;
  flex-shrink: 0;
}
.split .gutter-num {
  min-width: 38px;
  padding: 0 6px 0 4px;
  border-right: 0;
}
.code:not(.split):not(.wrap) .gutter-num {
  position: sticky;
  left: 0;
  background: var(--bg-canvas);
}

.line-sign {
  width: 17px;
  flex-shrink: 0;
  text-align: center;
  font-style: normal;
  user-select: none;
  color: var(--text-muted);
}
.add .line-sign {
  color: var(--diff-add-text);
  font-weight: 700;
}
.del .line-sign {
  color: var(--diff-del-text);
  font-weight: 700;
}

code {
  white-space: pre;
  padding: 0 14px 0 8px;
}
.split code {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  padding: 0 10px 0 3px;
  min-width: 0;
  flex: 1;
}
.wrap code {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

/* 词法着色映射（复用 theme.css 语义色） */
.tok-kw { color: var(--tok-kw); }
.tok-str { color: var(--tok-str); }
.tok-cmt { color: var(--tok-cmt); }
.tok-typ { color: var(--tok-typ); }
.tok-num { color: var(--tok-num); }
.tok-fn { color: var(--accent-text); }
.tok-prop { color: var(--cyan); }

.add {
  background: var(--diff-add-bg);
}
.del {
  background: var(--diff-del-bg);
}
.chosen {
  background: var(--line-sel-bg);
  box-shadow: inset 2px 0 0 var(--accent);
}
.chosen button.gutter-num {
  color: var(--accent-text);
  background: var(--line-sel-bg);
  font-weight: 700;
}

mark {
  color: var(--text-primary);
  background: var(--code-search-bg);
  box-shadow: var(--code-search-ring);
  border-radius: 2px;
}

.hit {
  background: var(--accent-soft);
  box-shadow: inset 3px 0 0 var(--amber);
}

.cite-card {
  margin: 6px 10px;
  padding: 8px 10px;
  border-radius: 9px;
  background: var(--bg-elevated);
  border: 1px solid var(--accent-border);
  box-shadow: var(--shadow-card);
  display: flex;
  flex-direction: column;
  gap: 7px;
  flex-shrink: 0;
}

.cite-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
}

.cite-range {
  font-size: 11.5px;
  color: var(--accent-text);
}

.cite-ask-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.ask-btn {
  height: 26px;
  padding: 0 10px;
  font-size: 11.5px;
  flex-shrink: 0;
}

.foot-tools {
  padding: 6px 12px;
  border-top: 1px solid var(--border-hairline);
  background: var(--bg-canvas);
}

.foot-meta {
  font-size: 11px;
  color: var(--text-muted);
  letter-spacing: 0.01em;
}

.foot-btn {
  height: 24px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-secondary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease, border-color var(--duration-fast) ease;
}
.foot-btn.is-cite {
  color: var(--accent-text);
}

@media (hover: hover) and (pointer: fine) {
  .tool-ico-btn:hover:not(:disabled),
  .bar-btn:hover:not(:disabled),
  .foot-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .fold-bar:hover {
    background: var(--bg-surface-hover);
  }
  button.gutter-num:hover {
    color: var(--accent-text);
    background: var(--accent-soft);
  }
}

.status-note {
  margin: 0;
  padding: 0 12px 4px;
  background: var(--bg-canvas);
  font-size: 11px;
  color: var(--accent-text);
}
.status-note.is-error {
  color: var(--danger-text);
}
.status-note:empty {
  display: none;
}
</style>
