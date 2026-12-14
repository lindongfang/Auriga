<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { ArrowUp, Folder, Home, RefreshCw, FolderPlus } from "@lucide/vue";
import type { Management } from "../../actions/management";
import { breadcrumbs, folderError, matchesFolder } from "../../shared/folders";
import ModalFrame from "../../ui/ModalFrame.vue";

type Folders = Management["folders"];
const props = defineProps<{ folders: Folders; node: string; initial: string; origin: HTMLElement | null }>();
const emit = defineEmits<{ close: []; choose: [path: string] }>();
const listing = shallowRef<Awaited<ReturnType<Folders["list"]>>["data"]>();
const busy = ref(false);
const message = ref("");
const editing = ref(false);
const name = ref("");
const query = ref("");
const created = shallowRef<{ path: string; name: string }>();
const field = ref<HTMLInputElement>();
const add = ref<HTMLButtonElement>();
const list = ref<HTMLElement>();
const entries = computed(() => listing.value?.entries.filter(entry => matchesFolder(entry.name, query.value)) ?? []);
const invalid = computed(() => folderError(name.value));
let closed = false;
onBeforeUnmount(() => { closed = true; });
onMounted(() => load(props.initial.trim() || null));

function usable(path: string) {
  if (path && path.trim() === path && !/\p{Cc}/u.test(path)) return true;
  message.value = "此路径包含首尾空白或控制字符，无法准确传给宿主";
  return false;
}
function choose(path: string) {
  if (!busy.value && !editing.value && usable(path)) emit("choose", path);
}

async function load(path: string | null, refresh = false) {
  if (busy.value || closed || (path !== null && !usable(path))) return;
  busy.value = true;
  message.value = "";
  if (!refresh) created.value = undefined;
  const result = await props.folders.list(path);
  if (closed) return;
  busy.value = false;
  if (!result.data) {
    message.value = refresh ? "文件夹已创建，列表刷新失败，请手动刷新" : result.error;
    return;
  }
  listing.value = result.data;
  query.value = "";
  if (list.value) list.value.scrollTop = 0;
}

function edit(active: boolean) {
  editing.value = active;
  name.value = "";
  message.value = "";
  created.value = undefined;
  void nextTick(() => (active ? field : add).value?.focus());
}
function cancel() {
  if (editing.value) edit(false);
  else emit("close");
}
async function create() {
  const parent = listing.value?.currentPath;
  if (!parent || !editing.value || busy.value || invalid.value) return;
  busy.value = true;
  message.value = "";
  const result = await props.folders.create(parent, name.value);
  if (closed) return;
  busy.value = false;
  if (!result.data) {
    message.value = result.error;
    await nextTick();
    field.value?.focus();
    return;
  }
  editing.value = false;
  created.value = result.data;
  await load(parent, true);
  await nextTick();
  add.value?.focus();
}
</script>

<template>
  <ModalFrame nested title="浏览文件夹" :return-to="origin" @cancel="cancel">
    <div class="picker">
      <strong>{{ node }}</strong>
      <fieldset :disabled="busy || editing">
        <button @click="load(listing?.homePath ?? null)"><Home />主目录</button>
        <button :disabled="!listing?.parentPath" @click="load(listing?.parentPath ?? null)"><ArrowUp />上级</button>
        <button aria-label="刷新目录" @click="load(listing?.currentPath ?? (initial.trim() || null))"><RefreshCw /></button>
        <button v-for="root in listing?.roots" :key="root" @click="load(root)">{{ root }}</button>
      </fieldset>
      <nav v-if="listing" aria-label="目录路径">
        <button v-for="step in breadcrumbs(listing.currentPath)" :key="step.path" :disabled="busy || editing"
                :aria-current="step.path === listing.currentPath" @click="load(step.path)">{{ step.label }}</button>
      </nav>
      <div v-if="listing" class="bar">
        <input v-model="query" aria-label="过滤目录" placeholder="过滤目录" :disabled="editing || busy" />
        <button ref="add" :aria-disabled="busy || editing" @click="!busy && !editing && edit(true)"><FolderPlus />新建文件夹</button>
      </div>
      <form v-if="editing" @submit.prevent="create">
        <div class="bar">
          <input ref="field" v-model="name" aria-label="文件夹名称" autocomplete="off" placeholder="文件夹名称"
                 :readonly="busy" @input="message = ''" />
          <button type="button" @click="edit(false)">取消</button>
          <button class="primary" :disabled="busy || !!invalid">创建</button>
        </div>
        <p v-if="name && invalid" role="alert">{{ invalid }}</p>
      </form>
      <div v-if="created" role="status">
        已创建 {{ created.name }}
        <button :disabled="busy" @click="load(created.path)">进入目录</button>
        <button :disabled="busy" @click="choose(created.path)">直接选中</button>
      </div>
      <p v-if="message" role="alert">{{ message }}</p>
      <p v-if="busy" role="status">正在处理…</p>
      <div v-if="listing" ref="list" class="entries">
        <div v-for="entry in entries" :key="entry.path" class="bar">
          <button class="entry" :disabled="busy || editing" @click="load(entry.path)">
            <Folder /><span>{{ entry.name }}</span><small v-if="entry.isGitRepo">Git</small>
          </button>
          <button :disabled="busy || editing" :aria-label="'选中 · ' + entry.name" @click="choose(entry.path)">选中</button>
        </div>
        <p v-if="!entries.length && !busy">{{ query ? "没有匹配的目录" : "暂无子目录" }}</p>
        <p v-if="listing.truncated">目录较多，仅显示部分结果。</p>
      </div>
      <footer>
        <button @click="cancel">{{ editing ? "收起新建" : "关闭" }}</button>
        <button class="primary" :disabled="busy || editing || !listing" @click="listing && choose(listing.currentPath)">选择当前目录</button>
      </footer>
    </div>
  </ModalFrame>
</template>

<style scoped>
.picker { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; font-size: 14px; }
fieldset, nav, footer, .bar { display: flex; align-items: center; gap: 4px; min-width: 0; }
fieldset, nav { flex-wrap: wrap; }
button { display: inline-flex; align-items: center; gap: 5px; min-width: 0; max-width: 100%; padding: 7px 9px; border-radius: 7px; }
button:hover, button[aria-current="true"] { background: var(--row-selected); color: var(--accent); }
button:disabled, button[aria-disabled="true"] { opacity: .55; }
button svg { width: 16px; height: 16px; flex: none; }
nav, .entries { border-block-end: 1px solid var(--divider); }
.entries { overflow: auto; max-height: min(32dvh, 300px); }
.entry { text-align: left; flex: 1; }
.entry span { min-width: 0; }
small { color: var(--accent); }
input { min-width: 0; flex: 1; padding: 7px; border: 1px solid var(--divider); border-radius: 7px; }
.primary, .primary:hover { background: var(--accent); color: var(--on-accent); }
footer { justify-content: flex-end; }
p { color: var(--text-muted); padding-block: 6px; }
[role="alert"] { color: var(--warning); }
</style>
