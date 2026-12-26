<script setup lang="ts">
import { keyedFiles, rowKey } from "../../shared/row";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Management } from "../sessions";
import type { Message } from "../../models";
import { computeDiffStatBlocks, parseLineRefSpec } from "../../../code/diff-engine";
import { diffStats } from "../../shared/cards";
import { commandFile } from "../../shared/commands";
import { relativeFile } from "../../shared/review";
import { readDocument, workspaceLists, type CodeDocument, type Entry, type Snapshot } from "./files";
import CodeReview from "./CodeReview.vue";
import FileTreeNodes, { type ChangeTone, type TreeDirNode, type TreeFileNode, type TreeNode } from "./FileTreeNodes.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";

const props = defineProps<{
  actions: Management;
  session: string;
  blocked?: string | null | undefined;
  diffs?: readonly Message[] | undefined;
  history?: { files: Snapshot[]; index: number } | undefined;
  returnLabel?: string;
  target?: string | { path: string } | undefined;
}>();
const emit = defineEmits<{
  back: [];
  close: [];
  cited: [];
  openChange: [opened: boolean];
  review: [origin: EventTarget | null];
  snapshot: [event: Event, item: Message, index: number];
}>();

const rows = shallowRef<Entry[]>([]);
const query = ref("");
const fileFilter = ref<"all" | "changed">("all");
const collapsedDirs = ref<Record<string, boolean>>({});
const limit = ref(120);
const lists = workspaceLists(props.actions.review.files, props.session);
const listNote = ref("");
const noChanges = ref(false);
const listError = ref("");
const warning = ref("");
const opened = shallowRef<Entry>();
watch(opened, val => emit("openChange", !!val), { immediate: true });
const doc = shallowRef<CodeDocument>();
const root = ref<HTMLElement>();
const backButton = ref<HTMLButtonElement>();
const last = shallowRef<Entry>();
const clipboard = useClipboard();
const isLoading = ref(true);
const pathCopyState = ref<"idle" | "copied" | "failed">("idle");
let copyTicket = 0;
let copyTimer: ReturnType<typeof setTimeout> | undefined;
function resetPathCopy() {
  copyTicket++;
  clearTimeout(copyTimer);
  pathCopyState.value = "idle";
}

const exact = typeof props.target === "object" ? props.target.path : undefined;
const requested = typeof props.target === "string" ? parseLineRefSpec("@" + props.target) : undefined;

const docAdditions = computed(() => doc.value ? doc.value.pairs.filter(p => p.right?.type === "add").length : 0);
const docDeletions = computed(() => doc.value ? doc.value.pairs.filter(p => p.left?.type === "del").length : 0);
const docChanged = computed(() => docAdditions.value + docDeletions.value > 0);
const docStatBlocks = computed(() => computeDiffStatBlocks(docAdditions.value, docDeletions.value));

function entryTone(entry: Entry): ChangeTone {
  if ("snapshot" in entry) {
    const k = entry.snapshot.kind;
    if (k === "add") return "added";
    if (k === "delete") return "deleted";
    return "modified";
  }
  if (entry.changeKind === "added") return "added";
  if (entry.changeKind === "deleted") return "deleted";
  if (entry.changeKind === "modified") return "modified";
  return entry.changeKind == null ? "clean" : "unknown";
}

function entryCounts(entry: Entry) {
  if ("snapshot" in entry) return { additions: null, deletions: null };
  const count = (n: number | null | undefined) => n != null && Number.isSafeInteger(n) && n >= 0 ? n : null;
  return {
    additions: count(entry.additions),
    deletions: count(entry.deletions),
  };
}

const hasSessionDiffs = computed(() =>
  (props.diffs ?? []).some(row => (row.fileDiff?.files.length ?? 0) > 0));

function parsePatchLines(preview?: string | null) {
  if (!preview) return [];
  return preview.split(/\r\n?|\n/).map(text => {
    let tone = "";
    if (text.startsWith("@@")) tone = "is-hunk";
    else if (text.startsWith("+") && !text.startsWith("+++")) tone = "is-add";
    else if (text.startsWith("-") && !text.startsWith("---")) tone = "is-del";
    else if (text.startsWith("diff ") || text.startsWith("---") || text.startsWith("+++")) tone = "is-meta";
    return { text, tone };
  });
}

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  return rows.value.filter(entry => !q || entry.path.toLowerCase().includes(q));
});

interface MutableDir {
  name: string;
  path: string;
  dirs: Map<string, MutableDir>;
  files: TreeFileNode[];
}

function buildCompactTree(entries: readonly Entry[], ignoreCollapse: boolean): TreeNode[] {
  const rootDir: MutableDir = { name: "", path: "", dirs: new Map(), files: [] };
  for (const entry of entries) {
    const parts = (entry.path || "").split("/").filter(Boolean);
    if (!parts.length) {
      const counts = entryCounts(entry);
      rootDir.files.push({
        kind: "file",
        name: "本轮补丁",
        path: entry.path,
        entry,
        tone: entryTone(entry),
        ...counts,
      });
      continue;
    }
    let cur = rootDir;
    for (let i = 0; i < parts.length - 1; i++) {
      const seg = parts[i]!;
      const segPath = cur.path ? `${cur.path}/${seg}` : seg;
      let nextDir = cur.dirs.get(seg);
      if (!nextDir) {
        nextDir = { name: seg, path: segPath, dirs: new Map(), files: [] };
        cur.dirs.set(seg, nextDir);
      }
      cur = nextDir;
    }
    const counts = entryCounts(entry);
    cur.files.push({
      kind: "file",
      name: parts[parts.length - 1]!,
      path: entry.path,
      entry,
      tone: entryTone(entry),
      ...counts,
    });
  }

  const finalize = (dir: MutableDir): TreeDirNode => {
    const childDirs = [...dir.dirs.values()].map(finalize)
      .sort((a, b) => a.name.localeCompare(b.name));
    const childFiles = [...dir.files].sort((a, b) => a.name.localeCompare(b.name));
    let name = dir.name;
    let path = dir.path;
    let children: TreeNode[] = [...childDirs, ...childFiles];

    while (path && children.length === 1) {
      const only = children[0];
      if (!only || only.kind !== "dir") break;
      name = `${name}/${only.name}`;
      path = only.path;
      children = only.children;
    }

    let changedCount = 0;
    let hasAdded = false;
    let hasModified = false;
    let hasDeleted = false;
    for (const c of children) {
      if (c.kind === "file") {
        if (c.tone !== "clean") changedCount++;
        if (c.tone === "added") hasAdded = true;
        if (c.tone === "modified") hasModified = true;
        if (c.tone === "deleted") hasDeleted = true;
      } else {
        changedCount += c.changedCount;
        hasAdded ||= c.hasAdded;
        hasModified ||= c.hasModified;
        hasDeleted ||= c.hasDeleted;
      }
    }

    return {
      kind: "dir",
      name,
      path,
      children,
      collapsed: !ignoreCollapse && Boolean(collapsedDirs.value[path]),
      changedCount,
      hasAdded,
      hasModified,
      hasDeleted,
    };
  };

  return finalize(rootDir).children;
}

const treeNodes = computed<TreeNode[]>(() => {
  const sliced = filtered.value.slice(0, limit.value);
  if (props.history) {
    return sliced.map(entry => {
      const parts = (entry.path || "").split("/").filter(Boolean);
      const counts = entryCounts(entry);
      return {
        kind: "file",
        name: parts[parts.length - 1] || entry.path || "本轮补丁",
        path: entry.path,
        entry,
        tone: entryTone(entry),
        ...counts,
      };
    });
  }
  return buildCompactTree(sliced, Boolean(query.value.trim()));
});

function collectVisibleFiles(nodes: readonly TreeNode[]): Entry[] {
  const out: Entry[] = [];
  for (const node of nodes) {
    if (node.kind === "file") out.push(node.entry);
    else if (!node.collapsed) out.push(...collectVisibleFiles(node.children));
  }
  return out;
}

const visibleFileEntries = computed(() => collectVisibleFiles(treeNodes.value));

function toggleDir(path: string) {
  collapsedDirs.value = {
    ...collapsedDirs.value,
    [path]: !collapsedDirs.value[path],
  };
}

function canQuote(entry: Entry): boolean {
  if (props.history || "snapshot" in entry) return false;
  if (!props.actions.turn || props.actions.turn.state.locked) return false;
  if (entry.changeKind === "deleted" || !relativeFile(entry.path)) return false;
  return true;
}

function quoteWholeFile(path: string) {
  if (!props.actions.turn || props.actions.turn.state.locked) return;
  if (props.actions.turn.cite(path, null, null, "")) {
    emit("cited");
  }
}

let current: AbortController | undefined;
let disposed = false;
function cancel() {
  current?.abort();
  current = undefined;
}
onBeforeUnmount(() => {
  disposed = true;
  lists.clear();
  resetPathCopy();
  cancel();
});

function selectFilter(filter: "all" | "changed") {
  if (fileFilter.value === filter) return;
  fileFilter.value = filter;
  void loadWorkspaceFiles();
}

async function loadWorkspaceFiles(initialOpen = false, refresh = false) {
  if (props.history) return;
  const filter = fileFilter.value;
  isLoading.value = true;
  rows.value = [];
  listError.value = listNote.value = "";
  noChanges.value = false;
  const result = await lists.load(filter === "changed", refresh);
  if (disposed || !result || filter !== fileFilter.value) return;
  isLoading.value = false;
  if ("error" in result) {
    listError.value = result.error;
    return;
  }
  rows.value = result.files;
  listNote.value = result.note;
  noChanges.value = result.empty;
  if (initialOpen && (requested || exact)) {
    const entry = rows.value.find(file => file.path === (exact ?? requested?.path) && (!exact || commandFile(file)));
    if (entry) void open(entry, { fromListLoad: true });
    else listError.value = "引用文件不在当前清单中";
  }
}

onMounted(async () => {
  if (props.history) {
    isLoading.value = false;
    rows.value = props.history.files.map(snapshot => ({ snapshot, path: snapshot.path }));
    const entry = rows.value[props.history.index];
    if (entry) void open(entry);
    return;
  }
  await loadWorkspaceFiles(true);
});

async function open(entry: Entry, { fromListLoad = false } = {}) {
  cancel();
  current = new AbortController();
  const { signal } = current;
  last.value = entry;
  opened.value = entry;
  doc.value = undefined;
  warning.value = "";
  resetPathCopy();
  void nextTick(() => {
    if (signal.aborted) return;
    const active = document.activeElement;
    if (fromListLoad && active && active !== document.body && !root.value?.contains(active)) return;
    (review.value ?? root.value)?.focus();
  });
  try {
    const result = await readDocument(props.actions.review, props.session, entry, signal);
    if (signal.aborted) return;
    if ("warning" in result) warning.value = result.warning;
    else doc.value = result;
  } catch {
    if (!signal.aborted) warning.value = "读取失败，请重新选择文件";
  }
}

function back() {
  cancel();
  resetPathCopy();
  opened.value = undefined;
  doc.value = undefined;
  if (props.history) emit("back");
  else void nextTick(() => {
    const button = root.value?.querySelector<HTMLElement>("[aria-current=true]");
    (button ?? root.value)?.focus();
  });
}

async function copyOpenedPath() {
  const target = opened.value;
  if (!target?.path) return;
  const current = ++copyTicket;
  clearTimeout(copyTimer);
  pathCopyState.value = "idle";
  try {
    await clipboard.writeText(target.path);
    if (disposed || current !== copyTicket || opened.value !== target) return;
    pathCopyState.value = "copied";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) pathCopyState.value = "idle";
    }, 1800);
  } catch {
    if (disposed || current !== copyTicket || opened.value !== target) return;
    pathCopyState.value = "failed";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) pathCopyState.value = "idle";
    }, 3000);
  }
}

const review = ref<InstanceType<typeof CodeReview>>();
watch(review, viewer => {
  if (document.activeElement === root.value) viewer?.focus();
}, { flush: "post" });
function escape() {
  if (!opened.value) return false;
  if (!review.value?.escape()) back();
  return true;
}
defineExpose({ escape, backButton });

function keydown(event: KeyboardEvent) {
  if (event.isComposing || !opened.value) return;
  if (!(event.target instanceof HTMLInputElement) && ["[", "]"].includes(event.key)) {
    event.preventDefault();
    const pool = visibleFileEntries.value.length ? visibleFileEntries.value : filtered.value;
    const index = pool.indexOf(opened.value);
    if (index < 0) return;
    const next = pool[index + (event.key === "[" ? -1 : 1)];
    if (next) void open(next);
  }
}

function splitPath(path: string) {
  if (!path) return { dir: "", name: "本轮补丁" };
  const idx = path.lastIndexOf("/");
  return idx === -1 ? { dir: "", name: path } : { dir: path.slice(0, idx + 1), name: path.slice(idx + 1) };
}
</script>

<template>
  <div ref="root" tabindex="-1" class="browser focus-frame" @keydown="keydown">
    <div v-if="!history && !opened" class="browser-chrome">
      <div class="file-search-wrap">
        <WorkbenchIcon name="search" :size="13" class="file-search-ico" />
        <input v-model="query" class="filter-input" type="search" aria-label="筛选文件" placeholder="搜索文件…" />
        <button v-if="query" type="button" class="file-search-clear" aria-label="清除搜索" title="清除搜索" @click="query = ''">
          <WorkbenchIcon name="x" :size="12" />
        </button>
      </div>

      <div class="stage-filter-bar">
        <div class="stage-filter-tabs" role="tablist" aria-label="文件筛选">
          <button type="button" role="tab" class="stage-filter-btn" :class="{ active: fileFilter === 'all' }"
                  :aria-selected="fileFilter === 'all'" @click="selectFilter('all')">全部</button>
          <button type="button" role="tab" class="stage-filter-btn" :class="{ active: fileFilter === 'changed' }"
                  :aria-selected="fileFilter === 'changed'" @click="selectFilter('changed')">变更</button>
          <button v-if="blocked !== null && blocked !== undefined" type="button" class="stage-filter-btn"
                  aria-label="启动代码审查" :disabled="!!blocked" :title="blocked || '发起原生代码审查'"
                  @click="$emit('review', $event.currentTarget)">代码审查</button>
        </div>

        <button type="button" class="stage-refresh-btn" aria-label="刷新文件清单" title="刷新文件清单"
                :disabled="isLoading" @click="loadWorkspaceFiles(false, true)">
          <WorkbenchIcon name="refresh" :size="13" />
        </button>
      </div>
    </div>

    <template v-if="opened">
      <div class="opened-top-chrome" :class="{ 'has-doc': !!doc && !warning }">
        <header class="opened-head stage-top" data-tauri-drag-region>
          <div class="opened-head-left">
            <button ref="backButton" type="button" class="back-btn"
                    :aria-label="history ? '返回' + returnLabel : '返回文件列表'"
                    @click="back">
              <WorkbenchIcon name="chevron-left" :size="13.5" />
              <span>{{ history ? returnLabel : "文件" }}</span>
            </button>
            <span class="head-sep" aria-hidden="true" />
            <span class="opened-path mono" :title="opened.path">
              <span v-if="splitPath(opened.path).dir" class="opened-dir">{{ splitPath(opened.path).dir }}</span>
              <strong class="opened-name">{{ splitPath(opened.path).name }}</strong>
            </span>
            <button v-if="opened.path" type="button" class="copy-path-ico"
                    aria-label="复制文件路径"
                    :title="pathCopyState === 'copied' ? '已复制路径' : pathCopyState === 'failed' ? '复制路径失败，请手动复制' : '复制文件路径'"
                    @click="copyOpenedPath">
              <WorkbenchIcon :name="pathCopyState === 'copied' ? 'check' : 'copy'" :size="12" />
            </button>
            <span v-if="pathCopyState === 'copied'" class="sr-only" role="status">已复制路径</span>
            <span class="opened-mode">
              {{ history ? "历史快照 · 只读" : "实时文件" }}
              <span class="sr-only">{{ history ? " 历史轮次快照" : " 实时工作区 · 只读" }}</span>
            </span>
            <span v-if="doc && !warning && docChanged" class="opened-diff-stat mono">
              <span v-if="docAdditions > 0" class="stat-add">+{{ docAdditions }}</span>
              <span v-if="docDeletions > 0" class="stat-del">-{{ docDeletions }}</span>
              <span class="diff-stat-meter" aria-hidden="true">
                <i v-for="(kind, si) in docStatBlocks" :key="si" :class="kind" />
              </span>
            </span>
          </div>
          <button type="button" class="icon-btn opened-mobile-close" aria-label="关闭协作区" title="关闭协作区" @click="$emit('close')">
            <WorkbenchIcon name="x" :size="14" />
          </button>
        </header>
        <p v-if="pathCopyState === 'failed'" class="copy-path-alert" role="status">复制路径失败，请手动复制</p>
      </div>
    </template>

    <p v-if="!opened && listNote" class="stage-scope-note" role="status">{{ listNote }}</p>
    <p v-if="!opened && fileFilter === 'changed' && noChanges && !query.trim()" class="stage-scope-note">
      当前工作区暂无变更文件
    </p>
    <p v-if="listError" class="list-alert" role="alert">{{ listError }}</p>
    <p v-if="isLoading" class="list-hint">正在读取清单…</p>
    <div v-else-if="!opened && !filtered.length && (fileFilter === 'all' || query.trim()) && !listError" class="file-empty-card">
      <WorkbenchIcon name="folder" :size="20" class="empty-ico" />
      <span>没有匹配的文件</span>
    </div>

    <div v-if="filtered.length || (!history && !opened && fileFilter === 'changed' && hasSessionDiffs && !query.trim())"
         class="files" :class="{ compact: opened, 'is-seamless': opened && !!doc && !warning }">
      <template v-if="opened">
        <button v-for="(entry, ei) in filtered.slice(0, limit)" :key="(entry.path || 'patch') + ':' + ei"
                type="button" class="compact-file-pill"
                :class="{ 'is-active': entry === last }"
                :aria-label="entry.path || '本轮补丁'"
                :aria-current="entry === last"
                :title="entry.path || '本轮补丁'"
                @click="open(entry)">
          {{ splitPath(entry.path).name }}
        </button>
      </template>
      <template v-else>
        <FileTreeNodes :nodes="treeNodes" :active-entry="last" :history="!!history" :can-quote="canQuote"
                       @toggle-dir="toggleDir" @open-file="open" @quote-file="quoteWholeFile" />

        <button v-if="filtered.length > limit" type="button" class="more-files" @click="limit += 120">更多文件</button>

        <div v-if="!history && fileFilter === 'changed' && hasSessionDiffs && !query.trim()" class="session-diffs-wrap">
          <div class="stage-group-label">会话补丁快照</div>
          <div v-for="row in diffs" :key="rowKey(row)" class="diff-group">
            <details v-for="{ file, index: i, key } in keyedFiles(row.fileDiff?.files)" :key="key" class="diff-item">
              <summary :title="file.path || '本轮补丁'">
                <WorkbenchIcon name="file-code" :size="13.5" class="diff-file-ico"
                               :class="{ 'is-add': file.kind === 'add', 'is-del': file.kind === 'delete' }" />
                <span class="diff-path">
                  <span class="diff-name">{{ splitPath(file.path || "").name }}</span>
                  <span v-if="splitPath(file.path || '').dir" class="diff-dir">{{ splitPath(file.path || "").dir }}</span>
                </span>
                <small class="diff-stat mono">{{ diffStats([file]) }}</small>
              </summary>
              <div class="diff-item-body">
                <pre v-if="file.preview" class="diff-patch"><div v-for="(ln, li) in parsePatchLines(file.preview)" :key="li" class="patch-line" :class="ln.tone">{{ ln.text }}</div></pre>
                <pre v-else class="diff-patch is-empty">暂无预览</pre>
                <div v-if="row.fileDiff" class="diff-foot">
                  <button type="button" class="snap-btn" @click="$emit('snapshot', $event, row, i)">
                    <WorkbenchIcon name="code" :size="12" />
                    <span>审阅快照</span>
                  </button>
                </div>
              </div>
            </details>
          </div>
        </div>
      </template>
    </div>

    <template v-if="opened">
      <p v-if="warning" class="list-alert" role="alert">{{ warning }}</p>
      <CodeReview ref="review" v-else-if="doc" :key="rows.indexOf(opened)" :doc="doc" :entry="opened" :turn="actions.turn"
                  :from-command="exact === opened.path" :initial="requested?.path === opened.path ? requested : null" @cited="emit('cited')" />
      <p v-else class="list-hint">正在读取文件…</p>
    </template>
  </div>
</template>

<style scoped>
.browser {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow-wrap: anywhere;
}

.browser-chrome {
  padding: 8px 12px 8px;
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex-shrink: 0;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  border: 0;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
}

.file-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
}

.file-search-ico {
  position: absolute;
  left: 9px;
  color: var(--text-muted);
  pointer-events: none;
}

.filter-input {
  width: 100%;
  height: 30px;
  padding: 0 28px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid transparent;
  color: var(--text-primary);
  font-size: 12.5px;
  outline: none;
  transition: border-color 120ms ease, background 120ms ease, box-shadow 120ms ease;
}
.filter-input::-webkit-search-cancel-button {
  -webkit-appearance: none;
  display: none;
}
.filter-input::placeholder {
  color: var(--text-muted);
}
.filter-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
  background: var(--bg-input);
}

.file-search-clear {
  position: absolute;
  right: 3px;
  width: 24px;
  height: 24px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
}

.stage-filter-bar {
  width: 100%;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.stage-filter-tabs {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
  min-width: 0;
}

.stage-filter-btn {
  height: 24px;
  padding: 0 12px;
  border-radius: 5.5px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  white-space: nowrap;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease, box-shadow var(--duration-fast) ease;
}
.stage-filter-btn.active {
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-seg);
}

.stage-refresh-btn {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.stage-scope-note {
  margin: 6px 10px 0;
  padding: 6px 9px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  font-size: 11px;
  color: var(--text-muted);
  line-height: 1.4;
  flex-shrink: 0;
}

.list-hint {
  margin: 12px;
  font-size: 12px;
  color: var(--text-muted);
}

.list-alert {
  margin: 8px 12px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
  flex-shrink: 0;
}

.copy-path-alert {
  margin: 0 10px 6px;
  padding: 4px 8px;
  border-radius: var(--radius-xs);
  font-size: 11px;
  color: var(--danger-text);
  background: var(--rose-soft);
  border: 1px solid var(--rose-border);
}

.file-empty-card {
  margin: 12px;
  padding: 28px 16px;
  border-radius: 10px;
  border: 1px dashed var(--border-strong);
  background: var(--bg-surface-subtle);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-muted);
}
.empty-ico {
  opacity: 0.78;
}

/* ==================== IDE 紧凑目录文件树 ==================== */
.files {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  padding: 8px 8px 18px;
  background: var(--bg-sidebar);
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.files.compact {
  flex: none;
  min-width: 0;
  min-height: 0;
  flex-direction: row;
  align-items: center;
  gap: 3px;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
  padding: 2px 10px 3px;
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--border-hairline);
}
.files.compact::-webkit-scrollbar {
  display: none;
}
.files.compact.is-seamless {
  border-bottom: 0;
  padding-bottom: 1px;
}

.compact-file-pill {
  height: 21px;
  padding: 0 7px;
  border-radius: var(--radius-xs);
  font-size: var(--font-size-xs);
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  white-space: nowrap;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.compact-file-pill.is-active {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}

.more-files {
  margin-top: 4px;
  height: 28px;
  border-radius: var(--radius-control);
  text-align: center;
  font-size: var(--font-size-sm);
  color: var(--accent-text);
  font-weight: 550;
}

/* ==================== 会话轮次补丁快照分组 ==================== */
.session-diffs-wrap {
  margin-top: 6px;
  padding: 2px 2px 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.stage-group-label {
  padding: 6px 8px 3px;
  border-top: 1px solid var(--border-hairline);
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
}

.diff-group + .diff-group {
  margin-top: 2px;
}

.diff-item {
  margin-bottom: 5px;
  border-radius: 8px;
  background: var(--stage-card-bg);
  border: 1px solid var(--border-hairline);
  overflow: hidden;
}

.diff-item > summary {
  padding: 7px 9px;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-primary);
  user-select: none;
  list-style: none;
  transition: background 110ms ease;
}
.diff-item > summary::-webkit-details-marker {
  display: none;
}

.diff-file-ico {
  color: var(--amber);
  flex-shrink: 0;
}
.diff-file-ico.is-add {
  color: var(--amber);
}
.diff-file-ico.is-del {
  color: var(--rose);
}

.diff-path {
  flex: 1;
  min-width: 0;
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  overflow: hidden;
  white-space: nowrap;
}

.diff-name {
  color: var(--text-primary);
  font-weight: 600;
  flex-shrink: 0;
}

.diff-dir {
  color: var(--text-muted);
  font-size: 11.5px;
  font-weight: 450;
  overflow: hidden;
  text-overflow: ellipsis;
}

.diff-stat {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--text-muted);
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}

.diff-item-body {
  padding: 8px 9px;
  border-top: 1px solid var(--border-hairline);
  background: var(--bg-canvas);
}

.diff-patch {
  margin: 0;
  max-height: 190px;
  overflow: auto;
  padding: 5px 0;
  border-radius: 6px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font: 11.5px/1.58 var(--font-mono);
  white-space: pre-wrap;
  user-select: text;
}
.diff-patch.is-empty {
  padding: 8px 10px;
  color: var(--text-muted);
}

.patch-line {
  padding: 0 9px;
}
.patch-line.is-add {
  background: var(--diff-add-bg);
  color: var(--diff-add-text);
}
.patch-line.is-del {
  background: var(--diff-del-bg);
  color: var(--diff-del-text);
}
.patch-line.is-hunk {
  color: var(--accent-text);
  background: var(--accent-soft);
}
.patch-line.is-meta {
  color: var(--text-muted);
}

.diff-foot {
  margin-top: 7px;
  display: flex;
  justify-content: flex-end;
}

.snap-btn {
  height: 25px;
  padding: 0 9px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  transition: background var(--duration-fast) ease;
}

/* ==================== 打开文件的一体化审阅顶栏（对齐原型 .file-stage-topbar） ==================== */
.opened-top-chrome {
  padding: 8px 10px 6px;
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--border-hairline);
  flex-shrink: 0;
}
.opened-top-chrome.has-doc {
  padding-bottom: 2px;
  border-bottom: 0;
}

.opened-head {
  min-height: 28px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
}

.opened-head-left {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}

.opened-mobile-close {
  display: none;
  width: 24px;
  height: 24px;
  border-radius: 6px;
  flex-shrink: 0;
}

@media (max-width: 639px) {
  .opened-mobile-close {
    display: inline-flex;
  }
}

.back-btn {
  height: 28px;
  padding: 0 9px 0 6px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
  font-weight: 550;
  color: var(--text-secondary);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.head-sep {
  width: 1px;
  height: 14px;
  background: var(--border-hairline);
  flex-shrink: 0;
}

.opened-path {
  display: inline-flex;
  flex: 1 1 4em;
  max-width: max-content;
  align-items: baseline;
  min-width: 0;
  overflow: hidden;
  font-size: 12.5px;
}

.opened-dir {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 450;
  color: var(--text-muted);
}

.opened-name {
  flex-shrink: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
  color: var(--text-primary);
}

.copy-path-ico {
  width: 22px;
  height: 22px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

@media (hover: hover) and (pointer: fine) {
  .file-search-clear:hover,
  .stage-refresh-btn:hover:not(:disabled),
  .compact-file-pill:hover,
  .back-btn:hover,
  .copy-path-ico:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .stage-filter-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }
  .more-files:hover,
  .diff-item > summary:hover,
  .snap-btn:hover {
    background: var(--bg-surface-hover);
  }
}

.opened-mode {
  font-size: 11.5px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.opened-diff-stat {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  flex-shrink: 0;
}

.stat-add {
  color: var(--diff-add-text);
  font-weight: 600;
}

.stat-del {
  color: var(--diff-del-text);
  font-weight: 600;
}

.diff-stat-meter {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.diff-stat-meter i {
  display: inline-block;
  width: 6px;
  height: 6px;
  border-radius: 1.5px;
  background: var(--border-strong);
}
.diff-stat-meter i.add {
  background: var(--diff-add-text);
}
.diff-stat-meter i.del {
  background: var(--diff-del-text);
}
</style>
