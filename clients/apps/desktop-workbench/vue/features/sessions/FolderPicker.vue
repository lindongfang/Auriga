<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Management } from "../../actions/management";
import { breadcrumbs, folderError, matchesFolder } from "../../shared/folders";
import ModalFrame from "../../ui/ModalFrame.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

type Folders = Management["folders"];

const props = withDefaults(defineProps<{
  folders: Folders;
  node: string;
  localNode?: boolean;
  recent?: readonly string[];
  initial: string;
  origin: HTMLElement | null;
}>(), {
  localNode: true,
  recent: () => [],
});

const emit = defineEmits<{ close: []; choose: [path: string] }>();

const listing = shallowRef<Awaited<ReturnType<Folders["list"]>>["data"]>();
const selectedPath = ref<string | null>(null);
const busy = ref(false);
const message = ref("");
const editing = ref(false);
const name = ref("");
const query = ref("");
const created = shallowRef<{ path: string; name: string }>();
const field = ref<HTMLInputElement>();
const add = ref<HTMLButtonElement>();
const list = ref<HTMLElement>();

const knownGitPaths = new Set<string>();
const entries = computed(() => listing.value?.entries.filter(entry => matchesFolder(entry.name, query.value)) ?? []);
const invalid = computed(() => folderError(name.value));
const crumbs = computed(() => listing.value ? breadcrumbs(listing.value.currentPath) : []);
const crumbSep = computed(() => listing.value?.currentPath.includes("\\") ? "\\" : "/");
const activeTarget = computed(() => selectedPath.value ?? listing.value?.currentPath ?? props.initial.trim());
const targetIsGit = computed(() => Boolean(activeTarget.value && knownGitPaths.has(activeTarget.value)));
const nodeBadgeText = computed(() => {
  if (props.localNode) {
    return props.node.includes("本机") || props.node.includes("本地") ? props.node : `${props.node} · 本机`;
  }
  return props.node.includes("远程") ? props.node : `${props.node} · 远程`;
});

watch(entries, currentEntries => {
  if (selectedPath.value && !currentEntries.some(e => e.path === selectedPath.value)) {
    selectedPath.value = null;
  }
});

let closed = false;
onBeforeUnmount(() => { closed = true; });
onMounted(() => load(props.initial.trim() || null));

/** 提取路径末尾简短目录名，用于左侧最近工作区展示。 */
function shortDirName(dirPath: string) {
  const parts = dirPath.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || dirPath;
}

/** 格式化磁盘根目录简洁展示名。 */
function rootLabel(root: string) {
  if (root === "/") return "根目录 (/)";
  const clean = root.replace(/[\\/]+$/, "");
  return `磁盘 (${clean || root})`;
}

function usable(path: string) {
  if (path && path.trim() === path && !/\p{Cc}/u.test(path)) return true;
  message.value = "此路径包含首尾空白或控制字符，无法准确传给宿主";
  return false;
}

function selectEntry(path: string) {
  if (busy.value || editing.value) return;
  selectedPath.value = path;
}

function choose(path: string) {
  if (!busy.value && !editing.value && usable(path)) emit("choose", path);
}

function confirmSelection() {
  const target = selectedPath.value ?? listing.value?.currentPath;
  if (target) choose(target);
}

async function load(path: string | null, refresh = false) {
  if (busy.value || closed || (path !== null && !usable(path))) return;
  busy.value = true;
  message.value = "";
  if (!refresh) {
    created.value = undefined;
    selectedPath.value = null;
  }
  const result = await props.folders.list(path);
  if (closed) return;
  busy.value = false;
  if (!result.data) {
    message.value = refresh ? "文件夹已创建，列表刷新失败，请手动刷新" : result.error;
    return;
  }
  for (const item of result.data.entries) {
    if (item.isGitRepo) knownGitPaths.add(item.path);
  }
  listing.value = result.data;
  query.value = "";
  if (refresh && created.value) {
    selectedPath.value = created.value.path;
  }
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
  <ModalFrame nested browser flush title="浏览文件夹" :return-to="origin" @cancel="cancel">
    <div class="ns-db-shell">
      <header class="ns-db-head">
        <div class="ns-db-head-left">
          <button type="button" class="stage-back-btn" title="返回" @click="emit('close')">
            <WorkbenchIcon name="chevron-left" :size="13" />
            <span>返回</span>
          </button>
          <span class="ns-db-node-pill" :class="localNode ? 'is-local' : 'is-remote'">
            <WorkbenchIcon :name="localNode ? 'laptop' : 'server'" :size="11" />
            <span class="node-pill-text">{{ nodeBadgeText }}</span>
          </span>
        </div>
        <button type="button" class="icon-btn" aria-label="关闭目录浏览" title="关闭" @click="emit('close')">
          <WorkbenchIcon name="x" :size="15" />
        </button>
      </header>

      <div class="ns-db-toolbar">
        <div class="ns-db-nav-acts">
          <button type="button" class="icon-btn" aria-label="上级" title="返回上一级"
                  :disabled="!listing?.parentPath || busy || editing" @click="load(listing?.parentPath ?? null)">
            <WorkbenchIcon name="arrow-up" :size="14" />
          </button>
          <button type="button" class="icon-btn" aria-label="刷新目录" title="刷新目录"
                  :disabled="busy || editing" @click="load(listing?.currentPath ?? (initial.trim() || null))">
            <WorkbenchIcon name="refresh" :size="13" />
          </button>
        </div>

        <nav v-if="listing" class="ns-db-crumbs mono" aria-label="目录路径">
          <template v-for="(step, idx) in crumbs" :key="step.path">
            <span v-if="idx > 0 && !/[\\/]$/.test(crumbs[idx - 1]!.label)" class="ns-crumb-sep" aria-hidden="true">{{ crumbSep }}</span>
            <button type="button" class="ns-crumb" :class="{ active: step.path === listing.currentPath }"
                    :disabled="busy || editing" :aria-current="step.path === listing.currentPath"
                    @click="load(step.path)">{{ step.label }}</button>
          </template>
        </nav>
        <div v-else class="ns-db-crumbs is-placeholder mono">
          <span>{{ busy ? "正在读取节点目录…" : "未加载有效路径" }}</span>
        </div>

        <div class="ns-db-filter-wrap">
          <WorkbenchIcon name="search" :size="12" class="filter-ico" />
          <input v-model="query" class="ns-db-filter" aria-label="过滤目录" placeholder="筛选当前目录…"
                 autocomplete="off" :disabled="!listing || editing || busy" />
        </div>
      </div>

      <div class="ns-db-split">
        <aside class="ns-db-side" aria-label="常用位置与最近工作区">
          <div class="side-group">
            <div class="ns-db-side-title">常用位置</div>
            <div class="side-items">
              <button type="button" class="ns-db-side-item"
                      aria-label="主目录" :title="listing?.homePath || '主目录'"
                      :disabled="busy || editing" @click="load(listing?.homePath ?? null)">
                <WorkbenchIcon :name="localNode ? 'laptop' : 'server'" :size="12" />
                <span class="side-item-text">主目录</span>
              </button>
              <button v-for="root in listing?.roots" :key="root" type="button" class="ns-db-side-item"
                      :aria-label="root" :title="root"
                      :disabled="busy || editing" @click="load(root)">
                <WorkbenchIcon name="hard-drive" :size="12" />
                <span class="side-item-text mono">{{ rootLabel(root) }}</span>
              </button>
            </div>
          </div>

          <div v-if="recent.length" class="side-group">
            <div class="ns-db-side-title">最近工作区</div>
            <div class="side-items">
              <button v-for="rp in recent" :key="rp" type="button" class="ns-db-side-item"
                      :aria-label="'最近工作区 · ' + rp" :title="rp"
                      :disabled="busy || editing" @click="load(rp)">
                <WorkbenchIcon name="folder" :size="12" />
                <span class="side-item-text">{{ shortDirName(rp) }}</span>
              </button>
            </div>
          </div>
        </aside>

        <div class="ns-db-main">
          <form v-if="editing" class="ns-db-create-box" @submit.prevent="create">
            <div class="ns-db-create">
              <input ref="field" v-model="name" class="ns-db-create-input" aria-label="文件夹名称"
                     autocomplete="off" placeholder="输入新建文件夹名称 (Enter 创建)"
                     :readonly="busy" @input="message = ''" />
              <button type="submit" class="btn-primary" :disabled="busy || !!invalid">创建</button>
              <button type="button" class="btn-secondary" @click="edit(false)">取消</button>
            </div>
            <p v-if="name && invalid" class="pk-alert" role="alert">
              <WorkbenchIcon name="shield" :size="12" />
              <span>{{ invalid }}</span>
            </p>
          </form>

          <div v-if="created" class="created-toast" role="status">
            <span class="created-info">
              <WorkbenchIcon name="check" :size="13" />
              <span>已创建 <strong class="mono">{{ created.name }}</strong></span>
            </span>
            <div class="created-acts">
              <button type="button" class="btn-secondary toast-act" :disabled="busy" @click="load(created.path)">进入目录</button>
              <button type="button" class="btn-primary toast-act" :disabled="busy" @click="choose(created.path)">直接选中</button>
            </div>
          </div>

          <p v-if="message" class="pk-alert" role="alert">
            <WorkbenchIcon name="shield" :size="13" />
            <span>{{ message }}</span>
          </p>

          <div v-if="listing" ref="list" class="ns-db-list" @click.self="selectedPath = null">
            <button v-for="entry in entries" :key="entry.path" type="button" class="ns-db-row"
                    :class="{ 'is-selected': selectedPath === entry.path, 'is-new': created?.path === entry.path }"
                    :aria-pressed="selectedPath === entry.path" :disabled="busy || editing"
                    :title="`单击选中，双击进入 ${entry.path}`"
                    @click="selectEntry(entry.path)" @dblclick="load(entry.path)">
              <span class="ns-db-folder-ico">
                <WorkbenchIcon name="folder" :size="14" />
              </span>
              <span class="ns-db-name mono">{{ entry.name }}</span>
              <small v-if="entry.isGitRepo" class="ns-tag git-tag">Git</small>
            </button>
            <p v-if="!entries.length && !busy" class="ns-menu-empty">
              {{ query ? "没有匹配的目录" : "无子目录，可直接选中当前目录" }}
            </p>
            <p v-if="listing.truncated" class="ns-menu-empty">目录较多，仅显示部分结果。</p>
          </div>
          <div v-else class="ns-db-empty-state">
            <p class="ns-menu-empty">{{ busy ? "正在读取目录…" : "请点击左侧「主目录」或根目录恢复浏览" }}</p>
          </div>
        </div>
      </div>

      <footer class="ns-db-foot">
        <div class="ns-db-target-bar">
          <span class="target-label">{{ selectedPath ? "已选目录" : "当前目录" }}</span>
          <span class="target-path mono" :title="activeTarget">{{ activeTarget || "未加载" }}</span>
          <span v-if="targetIsGit" class="ns-tag git-tag">Git 仓库</span>
        </div>
        <div class="ns-db-foot-actions">
          <button ref="add" type="button" class="btn-secondary ns-db-new-btn"
                  :aria-disabled="busy || editing || !listing"
                  @click="!busy && !editing && listing && edit(true)">
            <WorkbenchIcon name="plus" :size="12" />
            <span>新建文件夹</span>
          </button>
          <button type="button" class="btn-secondary" @click="cancel">{{ editing ? "收起新建" : "关闭" }}</button>
          <button type="button" class="btn-primary" :disabled="busy || editing || !listing"
                  :title="activeTarget" @click="confirmSelection">选中</button>
        </div>
      </footer>
    </div>
  </ModalFrame>
</template>

<style scoped>
/* 锁定弹窗整体固定尺寸，不随目录项长短、数量或加载态发生任何伸缩跳动 */
.ns-db-shell {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: min(496px, calc(100dvh - var(--modal-safe-top) - 24px));
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  font-size: var(--font-size-base);
}

/* 顶部返回与节点标识栏（固定高度） */
.ns-db-head {
  flex-shrink: 0;
  height: 46px;
  padding: 0 14px 0 10px;
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
  background: var(--bg-elevated);
}

.ns-db-head-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex: 1;
}

.stage-back-btn {
  height: 28px;
  padding: 0 9px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
  background: transparent;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.ns-db-node-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 9px;
  height: 23px;
  border-radius: var(--radius-pill);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  font-size: 11px;
  font-weight: 550;
  color: var(--text-secondary);
  min-width: 0;
  max-width: 220px;
}
.ns-db-node-pill.is-local {
  color: var(--emerald-text);
}
.ns-db-node-pill.is-remote {
  color: var(--cyan);
}
.node-pill-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 路径面包屑与目录筛选工具栏（固定高度） */
.ns-db-toolbar {
  flex-shrink: 0;
  height: 46px;
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  padding: 0 14px;
  border-bottom: 1px solid var(--border-hairline);
  background: var(--bg-chrome);
}

.ns-db-nav-acts {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}

.ns-db-crumbs {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  overflow-x: auto;
  scrollbar-width: none;
  gap: 2px;
  font-size: var(--font-size-xs);
  min-width: 0;
  min-height: 0;
  flex: 1;
  height: 28px;
  padding: 0 6px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}
.ns-db-crumbs::-webkit-scrollbar {
  display: none;
}
.ns-db-crumbs.is-placeholder {
  color: var(--text-muted);
  padding: 0 9px;
}

.ns-crumb {
  padding: 2px 6px;
  border-radius: var(--radius-xs);
  color: var(--text-secondary);
  white-space: nowrap;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.ns-crumb.active {
  color: var(--text-primary);
  font-weight: 600;
}
.ns-crumb-sep {
  color: var(--text-muted);
  flex-shrink: 0;
  padding: 0 1px;
}

.ns-db-filter-wrap {
  position: relative;
  width: 162px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
}

.filter-ico {
  position: absolute;
  left: 8px;
  color: var(--text-muted);
  pointer-events: none;
}

.ns-db-filter {
  width: 100%;
  min-width: 0;
  height: 28px;
  padding: 0 9px 0 26px;
  border-radius: 7px;
  border: 1px solid var(--border-default);
  background: var(--bg-input);
  color: var(--text-primary);
  font-size: 11.5px;
  outline: none;
}
.ns-db-filter:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}
.ns-db-filter:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

/* 双栏主视图（自适应填满剩余固定空间，内部独立滚动） */
.ns-db-split {
  display: grid;
  grid-template-columns: 172px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}

.ns-db-side {
  border-right: 1px solid var(--border-hairline);
  background: var(--bg-sidebar);
  padding: 10px 8px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  min-height: 0;
}

.side-group {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.side-items {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.ns-db-side-title {
  font-size: 11px;
  font-weight: 650;
  color: var(--text-muted);
  padding: 0 6px 3px;
  letter-spacing: 0.02em;
}

.ns-db-side-item {
  width: 100%;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  height: 28px;
  padding: 0 7px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--text-secondary);
  text-align: left;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.side-item-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 右侧子目录列表与内联创建区 */
.ns-db-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  padding: 8px 10px;
  gap: 7px;
  background: var(--bg-elevated);
}

.ns-db-create-box {
  display: flex;
  flex-direction: column;
  gap: 6px;
  flex-shrink: 0;
}

.ns-db-create {
  display: flex;
  gap: 6px;
  align-items: center;
  min-width: 0;
}

.ns-db-create-input {
  flex: 1;
  min-width: 0;
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 12px;
  outline: none;
}
.ns-db-create-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.created-toast {
  flex-shrink: 0;
  padding: 7px 10px;
  border-radius: 7px;
  background: var(--emerald-soft);
  border: 1px solid var(--emerald-border);
  color: var(--emerald-text);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 12px;
}

.created-info {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.created-acts {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.toast-act {
  height: 26px;
  padding: 0 9px;
  font-size: 11.5px;
}

.pk-alert {
  flex-shrink: 0;
  margin: 0;
  padding: 7px 10px;
  border-radius: 7px;
  font-size: 11.5px;
  display: flex;
  align-items: center;
  gap: 6px;
  line-height: 1.45;
  color: var(--danger-text);
  background: var(--rose-soft);
  border: 1px solid var(--rose-border);
}

.ns-db-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding-right: 2px;
}

.ns-db-empty-state {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}

.ns-db-row {
  width: 100%;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 32px;
  padding: 0 9px;
  border-radius: 7px;
  border: 1px solid transparent;
  font-size: 12px;
  color: var(--text-primary);
  text-align: left;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease;
}
.ns-db-row.is-selected {
  background: var(--accent-soft);
  border-color: var(--accent-border);
}
.ns-db-row.is-new {
  box-shadow: inset 2px 0 0 var(--emerald);
}

.ns-db-folder-ico {
  display: inline-flex;
  color: var(--text-muted);
  flex-shrink: 0;
}
.ns-db-row.is-selected .ns-db-folder-ico {
  color: var(--accent-text);
}

@media (hover: hover) and (pointer: fine) {
  .stage-back-btn:hover,
  .ns-crumb:hover:not(:disabled),
  .ns-db-side-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .ns-db-row:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }
  .ns-db-row:hover .ns-db-folder-ico {
    color: var(--accent-text);
  }
}

.ns-db-name {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ns-tag {
  flex-shrink: 0;
  padding: 0 6px;
  height: 18px;
  line-height: 16px;
  border-radius: 4px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}

.ns-tag.git-tag {
  color: var(--emerald-text);
  background: var(--emerald-soft);
  border-color: var(--emerald-border);
}

.ns-menu-empty {
  margin: 0;
  padding: 20px 10px;
  font-size: 12px;
  color: var(--text-muted);
  text-align: center;
}

/* 底部目录预览与动作栏（固定间距） */
.ns-db-foot {
  flex-shrink: 0;
  padding: 10px 14px;
  border-top: 1px solid var(--border-hairline);
  background: var(--bg-chrome);
  display: flex;
  flex-direction: column;
  gap: 9px;
  min-width: 0;
}

.ns-db-target-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 29px;
  padding: 0 9px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  font-size: 11.5px;
  min-width: 0;
}

.target-label {
  color: var(--text-muted);
  flex-shrink: 0;
}

.target-path {
  color: var(--text-primary);
  font-weight: 550;
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ns-db-foot-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
}

.ns-db-new-btn {
  margin-right: auto;
}
.ns-db-new-btn[aria-disabled="true"] {
  opacity: 0.45;
  cursor: not-allowed;
}

@media (max-width: 580px) {
  .ns-db-shell {
    height: min(476px, calc(100dvh - 36px));
  }
  .ns-db-head {
    height: 42px;
    padding: 0 12px 0 8px;
  }
  .ns-db-toolbar {
    height: auto;
    flex-wrap: wrap;
    padding: 7px 12px;
    gap: 6px;
  }
  .ns-db-filter-wrap {
    width: 100%;
    flex: 1 1 100%;
  }
  .ns-db-split {
    display: flex;
    flex-direction: column;
  }
  .ns-db-side {
    flex-shrink: 0;
    border-right: 0;
    border-bottom: 1px solid var(--border-hairline);
    max-height: 78px;
    padding: 6px 10px;
    gap: 6px;
  }
  .side-items {
    flex-direction: row;
    flex-wrap: wrap;
    gap: 4px;
  }
  .ns-db-side-item {
    width: auto;
    max-width: 100%;
    height: 24px;
    padding: 0 7px;
  }
  .ns-db-main {
    flex: 1;
    min-height: 110px;
    padding: 6px 10px;
  }
  .ns-db-foot {
    padding: 8px 12px;
    gap: 7px;
  }
  .ns-db-foot-actions .btn-primary,
  .ns-db-foot-actions .btn-secondary {
    padding: 0 9px;
    font-size: 12px;
  }
}
</style>
