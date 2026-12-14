<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Management } from "../sessions";
import { parseLineRefSpec } from "../../../code/diff-engine";
import { commandFile } from "../../shared/commands";
import { relativeFile } from "../../shared/review";
import { readDocument, type CodeDocument, type Entry, type Snapshot } from "./files";
import { createWorkspaceFilesLoader } from "../../shared/workspace-files-loader";
import CodeReview from "./CodeReview.vue";

const props = defineProps<{ actions: Management; session: string;
  history?: { files: Snapshot[]; index: number } | undefined; returnLabel?: string; target?: string | { path: string } | undefined }>();
const emit = defineEmits<{ back: []; cited: [] }>();
const rows = shallowRef<Entry[]>([]);
const query = ref("");
const limit = ref(100);
const truncated = ref(false);
const totalCount = ref<number | null>(null);
const changesAvailable = ref<boolean>();
const changesOnly = ref(false);
const changes = computed(() => rows.value.filter(file => !("snapshot" in file) && file.changeKind != null));
const listError = ref("");
const warning = ref("");
const opened = shallowRef<Entry>();
const doc = shallowRef<CodeDocument>();
const root = ref<HTMLElement>();
const last = shallowRef<Entry>();
const isLoading = ref(true);
const exact = typeof props.target === "object" ? props.target.path : undefined;
const requested = typeof props.target === "string" ? parseLineRefSpec("@" + props.target) : undefined;
const filtered = computed(() => (changesOnly.value ? changes.value : rows.value).filter(entry => entry.path.toLowerCase().includes(query.value.toLowerCase())));
let current: AbortController | undefined;

function cancel() {
  current?.abort();
  current = undefined;
}
type FileList = Awaited<ReturnType<Management["review"]["files"]>>;
const loader = createWorkspaceFilesLoader<FileList>(
  () => props.actions.review.fileContext(),
  (result, error) => {
    listError.value = error ?? "";
    rows.value = result?.files.filter(file => relativeFile(file.path)) ?? [];
    truncated.value = result?.truncated ?? false;
    totalCount.value = result?.totalCount ?? null;
    changesAvailable.value = result?.changesAvailable;
    if (!result) {
      cancel();
      opened.value = doc.value = last.value = undefined;
      warning.value = "";
      return;
    }
    if (requested || exact) {
      const entry = rows.value.find(file => file.path === (exact ?? requested?.path) && (!exact || commandFile(file)));
      if (entry) void open(entry);
      else listError.value = "引用文件不在当前清单中";
    }
  },
  busy => { isLoading.value = busy; },
);
function refresh() {
  loader.clear();
  const { nodeId } = props.actions.review.fileContext();
  void loader.load(nodeId, props.session, () => props.actions.review.files(props.session));
}
watch(() => props.actions.review.fileContext(), () => {
  if (!props.history) loader.sync();
}, { flush: "sync" });
onBeforeUnmount(() => { loader.dispose(); cancel(); });
onMounted(() => {
  if (!props.history) {
    refresh();
    return;
  }
  isLoading.value = false;
  rows.value = props.history.files.map(snapshot => ({ snapshot, path: snapshot.path }));
  const entry = rows.value[props.history.index];
  if (entry) void open(entry);
});

async function open(entry: Entry) {
  cancel();
  current = new AbortController();
  const { signal } = current;
  last.value = entry;
  opened.value = entry;
  doc.value = undefined;
  warning.value = "";
  void nextTick(() => root.value?.focus());
  try {
    const result = await readDocument(props.actions.review, props.session, entry, signal);
    if (signal.aborted) return;
    if ("warning" in result) warning.value = result.warning;
    else doc.value = result;
  } catch { if (!signal.aborted) warning.value = "读取失败，请重新选择文件"; }
}
function back() {
  cancel();
  opened.value = undefined;
  doc.value = undefined;
  if (props.history) emit("back");
  else void nextTick(() => {
    const button = root.value?.querySelector<HTMLElement>("[aria-current=true]");
    (button ?? root.value)?.focus();
  });
}
const review = ref<InstanceType<typeof CodeReview>>();
function escape() {
  if (!opened.value) return false;
  if (!review.value?.escape()) back();
  return true;
}
defineExpose({ escape });
function keydown(event: KeyboardEvent) {
  if (event.isComposing || !opened.value) return;
  if (!(event.target instanceof HTMLInputElement) && ["[", "]"].includes(event.key)) {
    event.preventDefault();
    const index = filtered.value.indexOf(opened.value);
    if (index < 0) return;
    const next = filtered.value[index + (event.key === "[" ? -1 : 1)];
    if (next) void open(next);
  }
}
</script>

<template>
  <div ref="root" tabindex="-1" class="browser" @keydown="keydown">
    <p>{{ history ? "历史轮次快照 · 只读" : "实时工作区 · 只读" }}</p>
    <input v-if="!history" v-model="query" type="search" aria-label="筛选文件" placeholder="筛选文件" />
    <template v-if="!history">
      <button :aria-pressed="changesOnly" @click="changesOnly = !changesOnly">仅看变更</button>
      <button @click="refresh">刷新清单</button>
      <p v-if="truncated">清单已截断，已列出 {{ rows.length }} 项<span v-if="totalCount != null">，共 {{ totalCount }} 项</span></p>
      <template v-if="!isLoading && !listError">
        <p v-if="changesAvailable === false">无法列出变更文件，仍可浏览工作区文件。</p>
        <p v-else-if="changesAvailable === undefined">变更状态未知</p>
        <p v-else-if="changes.length">已列出 {{ changes.length }} 个变更文件</p>
        <p v-else-if="!truncated">当前工作区无变化</p>
      </template>
    </template>
    <p v-if="listError" role="alert">{{ listError }}</p>
    <p v-if="isLoading">正在读取清单…</p>
    <p v-else-if="!filtered.length && !listError && (!changesOnly || changes.length)">没有匹配的文件</p>
    <div class="files" :class="{ compact: opened }">
      <button v-for="(file, i) in filtered.slice(0, limit)" :key="i" :aria-current="file === last"
              @click="open(file)">{{ file.path || "本轮补丁" }}</button>
      <button v-if="filtered.length > limit" @click="limit += 100">更多文件</button>
    </div>
    <template v-if="opened">
      <button @click="back">返回{{ history ? returnLabel : "文件列表" }}</button>
      <strong>{{ opened.path }}</strong>
      <p v-if="warning" role="alert">{{ warning }}</p>
      <CodeReview ref="review" v-else-if="doc" :key="rows.indexOf(opened)" :doc="doc" :entry="opened" :turn="actions.turn"
                  :from-command="exact === opened.path" :initial="requested?.path === opened.path ? requested : null" @cited="emit('cited')" />
      <p v-else>正在读取文件…</p>
    </template>
  </div>
</template>

<style scoped>
.browser { overflow-wrap: anywhere; }
input { background: var(--bg-input); border-radius: 7px; width: 100%; padding: 7px; }
p { color: var(--text-muted); margin-block: 8px; }
button { padding: 6px; color: var(--accent); }
.files { margin-block: 8px; }
.files.compact { max-height: 88px; overflow: auto; }
.files button { display: block; text-align: left; width: 100%; color: inherit; }
button:hover, button[aria-current=true] { background: var(--row-selected); }
</style>
