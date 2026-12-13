<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { Search } from "@lucide/vue";
import type { Management } from "../features/sessions";
import { modes, themes, useAppearance } from "../models";
import { commandFile, sessionCommands } from "../shared/commands";
import type { DirectoryNode, SessionRow } from "../shared/directory";
import { settingsSections } from "../shared/settings";
import ModalFrame from "../ui/ModalFrame.vue";

const props = defineProps<{ actions: Management; node: DirectoryNode; stage: boolean; forkable: boolean; blocked: string | null; ready: boolean }>();
const emit = defineEmits<{ cancel: []; fork: []; review: []; create: []; session: []; settings: [tab: string]; file: [path: string]; toggle: [] }>();
const appearance = useAppearance();
const scope = props.actions.commandSession();
const archived = shallowRef<readonly SessionRow[]>([]);
const paths = shallowRef<string[]>([]);
const archiveNote = ref("正在读取归档…");
const fileNote = ref("");
const warning = ref("");
const busy = ref(false);
const query = ref("");
const list = ref<HTMLElement>();
const selected = ref("");
const names = { daylight: "日光", obsidian: "黑曜石", slate: "岩灰" };
const aliases = { compact: "隐藏工具调用", zen: "极简对话", expanded: "", all: "" };

onMounted(() => {
  void scope.archives().then(rows => {
    archived.value = rows;
    archiveNote.value = "";
  }).catch(() => { archiveNote.value = "归档读取失败"; });
  if (!props.ready) return;
  fileNote.value = "正在读取文件…";
  void scope.files().then(result => {
    if (!result) return;
    paths.value = [...new Set(result.files.filter(commandFile).map(file => file.path))];
    fileNote.value = result.truncated ? "文件清单已截断" : "";
  }).catch(() => { fileNote.value = "文件清单读取失败"; });
});
onBeforeUnmount(scope.close);

async function jump(row: SessionRow, stored: boolean) {
  busy.value = true;
  try {
    if (await scope.jump(row, stored)) emit("session");
    else warning.value = "会话已变化，请重新搜索";
  } catch { warning.value = "无法核对会话，请重试"; }
  finally { busy.value = false; }
}
const commands = computed(() => [
  { id: "create", label: "新建项目会话", hint: "会话", run: () => emit("create") },
  ...(props.forkable ? [{ id: "fork", label: "派生会话", hint: "Fork · 独立工作树", run: () => emit("fork") }] : []),
  ...(props.blocked !== null ? [{ id: "review", label: "启动代码审查", hint: props.blocked || "当前会话",
    run: () => { if (!props.blocked) emit("review"); } }] : []),
  ...(props.ready ? [{ id: "stage", label: props.stage ? "关闭协作区" : "打开协作区", hint: "工作台", run: () => emit("toggle") }] : []),
  ...sessionCommands(props.node.sessions, archived.value).map(entry =>
    ({ ...entry, run: () => jump(entry.row, entry.archived) })),
  ...themes.map(theme => ({ id: theme, label: "主题 · " + names[theme], hint: theme,
    run() { appearance.selectTheme(theme); emit("cancel"); } })),
  ...modes.map(([mode, label]) => ({ id: mode, label: "对话过程 · " + label, hint: aliases[mode] || "密度",
    run() { appearance.selectMode(mode); emit("cancel"); } })),
  ...settingsSections(props.node.settings).flatMap(group => group.tabs.map(tab =>
    ({ id: "tab:" + tab, label: "打开设置：" + tab, hint: group.name, run: () => emit("settings", tab) }))),
  ...paths.value.map(path => ({ id: "file:" + path, label: path, hint: "工作区文件", run: () => emit("file", path) })),
]);
const matches = computed(() => {
  const word = query.value.trim().toLowerCase();
  return commands.value.filter(c => (c.label + " " + c.hint).toLowerCase().includes(word));
});
const index = computed(() => matches.value.findIndex(row => row.id === selected.value));
const start = ref(0);
const size = 80;
function reveal() {
  if (index.value < 0) return;
  start.value = Math.floor(index.value / size) * size;
  void nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }));
}
function select(position: number) {
  selected.value = matches.value[position]?.id ?? "";
  reveal();
}
watch(query, () => {
  selected.value = "";
  start.value = 0;
  warning.value = "";
  if (list.value) list.value.scrollTop = 0;
});
watch(matches, rows => {
  if (!selected.value && rows[0]) select(0);
  else if (selected.value && index.value < 0) {
    warning.value = "目标已变化，请重新选择";
    start.value = 0;
  } else reveal();
}, { immediate: true });
function execute(id: string) {
  if (busy.value) return;
  const command = matches.value.find(c => c.id === id);
  if (!command || !scope.valid()) { warning.value = "目标已变化，请重新打开命令中心"; return; }
  void command.run();
}
function keydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || busy.value || !matches.value.length) return;
  if (event.key === "Enter") {
    event.preventDefault();
    if (!event.repeat && selected.value) execute(selected.value);
    return;
  }
  if (!["ArrowUp", "ArrowDown"].includes(event.key)) return;
  event.preventDefault();
  const n = matches.value.length;
  select((index.value + (event.key === "ArrowDown" ? 1 : -1) + n) % n);
}
</script>

<template>
  <ModalFrame title="命令中心" @cancel="emit('cancel')">
    <label><Search :size="17" />
      <input v-model="query" aria-label="搜索命令" role="combobox" aria-expanded="true" aria-controls="commands"
             :aria-activedescendant="index >= 0 ? 'cmd-' + index : undefined"
             placeholder="搜索会话、分支、文件或设置" autocomplete="off" @keydown="keydown" />
    </label>
    <p v-if="warning" role="alert">{{ warning }}</p>
    <p v-if="archiveNote || fileNote" role="status">{{ archiveNote }} {{ fileNote }}</p>
    <div id="commands" ref="list" role="listbox" aria-label="命令结果">
      <button v-for="(item, i) in matches.slice(start, start + size)" :id="'cmd-' + (i + start)" :key="item.id"
              role="option" tabindex="-1" :aria-selected="i + start === index" :disabled="busy || (item.id === 'review' && !!blocked)"
              @mousedown.prevent @click="execute(item.id)">
        <span>{{ item.label }}</span><small>{{ item.hint }}</small>
      </button>
    </div>
    <div v-if="matches.length > size" class="pages">
      <button :disabled="start === 0" @mousedown.prevent @click="select(start - size)">上一页</button>
      <span>{{ start + 1 }} – {{ Math.min(matches.length, start + size) }}</span>
      <button :disabled="start + size >= matches.length" @mousedown.prevent @click="select(start + size)">下一页</button>
    </div>
    <p v-if="!matches.length">没有匹配的命令</p>
    <footer>{{ busy ? "正在核对会话…" : matches.length + " 项" }} · ↑ ↓ 选择 · Enter 确认 · Esc 关闭</footer>
  </ModalFrame>
</template>

<style scoped>
label, button { display: flex; align-items: center; gap: 10px; padding: 9px 10px; border-radius: 8px; }
label { border: 1px solid var(--divider); }
input { flex: 1; min-width: 0; }
[role="listbox"] { max-height: 45dvh; overflow-y: auto; margin-block: 10px; }
button { text-align: left; width: 100%; font-size: 14px; }
button:hover { background: var(--row-hover); }
button[aria-selected="true"] { color: var(--accent); background: var(--accent-soft); }
span { flex: 1; min-width: 0; }
.pages { display: flex; align-items: center; text-align: center; font-size: 13px; }
.pages button { width: auto; color: var(--accent); }
.pages button:disabled { opacity: .45; }
small { max-width: 48%; }
small, footer, p { font-size: 12px; color: var(--text-muted); }
p { margin-top: 8px; }
</style>
