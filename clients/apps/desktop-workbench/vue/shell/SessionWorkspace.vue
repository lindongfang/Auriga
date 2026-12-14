<script setup lang="ts">
import type { CardTarget } from "../shared/cards";
import { useAppearance } from "../models";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import CommandCenter from "./CommandCenter.vue";
import { filters } from "../shared/sidebar";
import { sidebar } from "./sidebar";
import { Pin, ChevronDown, ChevronRight, Search, Settings, ArrowLeft, Archive, Files, Bot, ListChecks, Palette, Folder, PanelRight, MessageSquare, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import { SessionContext, SessionEditor, ExternalBrowser, type Management } from "../features/sessions";
import type { DirectoryNode } from "../shared/directory";
import { TimelineReader } from "../features/timeline";
import { ComposerDock, ReviewDialog } from "../features/conversation";
import { canFork } from "../shared/worktree";
import { SessionStage } from "../features/stage";
import WorkbenchLayout from "./layout/WorkbenchLayout.vue";
import { sizes } from "./layout/sizing";

const props = defineProps<{ node: DirectoryNode; actions: Management }>();
const emit = defineEmits<{ leave: []; settings: [node: DirectoryNode, origin: EventTarget | null, tab?: string] }>();
const { state: s } = props.actions;
const width = ref(window.innerWidth);
const root = ref<HTMLElement>();
const left = ref(264);
const right = ref(340);
const page = ref("");
const card = ref<CardTarget>();
function openCard(target: CardTarget, trigger: EventTarget | null) {
  if (!ready.value || props.node.status !== "ready" || s.readError || s.submitting || external.directory) return;
  showStage(target.kind === "file" ? "变更" : "子代理", trigger);
  card.value = target;
  navigation.value++;
}
const targetPath = ref<string | { path: string }>();
function locate(path: string, target: EventTarget | null) {
  if (!canLocate.value) return;
  navigation.value++;
  showStage("文件", target);
  targetPath.value = path;
}
function cited() {
  closeStage();
  void nextTick(() => detail.value?.querySelector("textarea")?.focus());
}
const inspectKey = ref<{ key: string; anchor: number }>();
const search = ref("");
const external = props.actions.external.state;
const reading = computed(() => !!s.selected || !!external.selected);
const folded = ref(false);
const side = computed(() => !reading.value || (width.value >= 809 && !folded.value));
watch(reading, active => { if (!active) folded.value = false; }, { flush: "sync" });
const geometry = computed(() => sizes(width.value, left.value, right.value, side.value, !!page.value));
const appearance = useAppearance();
function resize() { width.value = window.innerWidth; }
onMounted(() => window.addEventListener("resize", resize));
onBeforeUnmount(() => window.removeEventListener("resize", resize));
let origin: HTMLElement | undefined;
function closeStage() {
  if (!page.value) return;
  page.value = "";
  inspectKey.value = undefined;
  const target = origin;
  origin = undefined;
  void nextTick(() => {
    if (target?.isConnected && target.getClientRects().length) target.focus();
    else (detail.value ?? exit.value)?.focus();
  });
}
function showStage(name: string, target: EventTarget | null, key?: { key: string; anchor: number }) {
  if (!s.timeline || !s.selected || !s.history || s.selected.generation !== s.timeline.displayGeneration) return;
  if (target instanceof HTMLElement) origin = target;
  targetPath.value = undefined;
  card.value = undefined;
  inspectKey.value = key;
  page.value = name;
}
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index], closeStage, { flush: "sync" });
const pages = [{ name: "文件", icon: Folder }, { name: "任务", icon: ListChecks }, { name: "变更", icon: Files }, { name: "子代理", icon: Bot }];
watch(() => geometry.value.dockRight, docked => {
  if (!docked && page.value) void nextTick(() => root.value?.querySelector<HTMLElement>(".stage button")?.focus());
});
const { prefs, priority, filter, labels, groups, directories, collapsed, toggleAll, view, choose, select, reveal, showCurrent } =
  sidebar(() => props.node, props.actions, search);
watch(() => s.navigation, () => { folded.value = false; reveal(); showCurrent(root.value); });
const menu = ref("");
let more: HTMLElement | undefined;
function optionsFor(path: string, event: Event) {
  if (!(event.currentTarget instanceof HTMLElement) || external.pending) return;
  more = event.currentTarget.querySelector<HTMLButtonElement>("button.more") ?? event.currentTarget;
  more.focus();
  menu.value = path;
  void nextTick(() => root.value?.querySelector<HTMLElement>(".import")?.focus());
}
function browse(path: string) {
  menu.value = "";
  more?.focus();
  void props.actions.browse(path);
}
watch(() => external.selected, async (row, previous) => {
  await nextTick();
  if (row) detail.value?.focus();
  else if (!s.selected) {
    const buttons = root.value?.querySelectorAll<HTMLElement>(".directory button");
    const trigger = Array.from(buttons ?? []).find(button => button.getAttribute("aria-label") === "目录更多 · " + previous?.workspacePath);
    (trigger ?? exit.value)?.focus();
  }
});
const reviewing = ref(false);
let reviewOrigin: HTMLElement | null = null;
const gateRevision = ref(0);
watch(() => s.timeline?.index, (index, _, cleanup) => {
  if (!index) return;
  let gates = index.gates;
  cleanup(index.subscribe(() => {
    if (gates !== index.gates) { gates = index.gates; gateRevision.value++; }
  }));
}, { immediate: true });
const revisionBlock = computed(() => {
  void gateRevision.value;
  if (!s.selected?.supportsRevert || s.archived || !s.timeline || !props.actions.turn ||
      props.node.status !== "ready" || external.directory) return null;
  if (s.editor || s.submitting || s.listing) return "请等待当前操作完成";
  return props.actions.turn.revision.reason();
});
const reviewBlock = computed(() => {
  void gateRevision.value;
  if (!s.selected?.supportsReview || s.archived || !s.timeline || !props.actions.turn ||
      props.node.status !== "ready" || external.directory) return null;
  return props.actions.turn.reviewBlock();
});
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index,
  () => reviewBlock.value === null], () => { reviewing.value = false; });
function startReview(trigger: EventTarget | null) {
  if (reviewBlock.value !== "") return;
  commands.value = false;
  reviewOrigin = trigger instanceof HTMLElement ? trigger : null;
  reviewOrigin?.focus();
  reviewing.value = true;
}
const commands = ref(false);
const shortcut = /Macintosh|Mac OS X/.test(navigator.userAgent) ? "⌘K" : "Ctrl+K";
const canOpen = computed(() => !s.listing && !s.submitting && !s.editor && !external.directory && !external.pending);
const ready = computed(() => !!s.history && !!s.selected && s.selected.generation === s.timeline?.displayGeneration);
let commandOrigin: HTMLElement | null = null;
function openCommands(event: Event) {
  if (!canOpen.value || commands.value || document.querySelector('[role="dialog"]')) return;
  event.preventDefault();
  menu.value = "";
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  commandOrigin = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  commands.value = true;
}
function shortcutKey(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || event.repeat || event.altKey ||
      event.shiftKey || !(event.ctrlKey || event.metaKey)) return;
  const key = event.key.toLowerCase();
  if (key === "k") return openCommands(event);
  if (!canOpen.value || !s.selected || document.querySelector('[role="dialog"]')) return;
  if (key === "b" && geometry.value.dockLeft && (!page.value || geometry.value.dockRight)) {
    event.preventDefault();
    const restore = !folded.value && root.value?.querySelector(".sidebar")?.contains(document.activeElement);
    folded.value = !folded.value;
    menu.value = "";
    if (restore) void nextTick(() => detail.value?.focus());
  } else if (key === "j" && (page.value || ready.value)) {
    event.preventDefault();
    if (page.value) closeStage();
    else showStage("任务", document.activeElement);
  }
}
onMounted(() => window.addEventListener("keydown", shortcutKey));
onBeforeUnmount(() => window.removeEventListener("keydown", shortcutKey));
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index, canOpen],
  () => { commands.value = false; });
const canLocate = computed(() => ready.value && !!props.actions.turn && !s.archived &&
  props.node.status === "ready" && !external.directory && !s.readError && !s.submitting &&
  ["snapshot", "following"].includes(s.timeline?.mode ?? ""));
const navigation = ref(0);
function openFile(path: string) {
  navigation.value++;
  commands.value = false;
  showStage("文件", commandOrigin);
  targetPath.value = { path };
}
function switchStage() {
  commands.value = false;
  if (page.value) closeStage();
  else showStage("任务", commandOrigin);
}
function activated() {
  commands.value = false;
  reveal();
  closeStage();
  void nextTick(() => detail.value?.focus());
}
const forkable = computed(() => canFork(s.selected, s.archived) && !external.directory && !props.actions.turn?.state.reverting);
let editorOrigin: HTMLElement | null = null;
function openEditor(kind: Parameters<Management["edit"]>[0], origin: EventTarget | null, path = "") {
  editorOrigin = origin instanceof HTMLElement ? origin : null;
  editorOrigin?.focus();
  commands.value = false;
  void props.actions.edit(kind, path);
}
const exit = ref<HTMLButtonElement>();
const detail = ref<HTMLElement>();
onMounted(() => exit.value?.focus());
watch(() => s.selected?.sessionId, async id => {
  await nextTick();
  if (id) detail.value?.focus();
  else exit.value?.focus();
});
const stage = ref<InstanceType<typeof SessionStage>>();
function back() {
  if (s.editor || s.submitting) return;
  if (menu.value) { menu.value = ""; more?.focus(); return; }
  if (external.directory) return props.actions.external.close();
  if (page.value) {
    if (!stage.value?.escape()) closeStage();
    return;
  }
  if (search.value && !s.selected) { search.value = ""; return; }
  if (s.selected) props.actions.back();
  else emit("leave");
}
function edit(event: Event, kind: Parameters<Management["edit"]>[0]) {
  openEditor(kind, event.currentTarget);
}
const modes = { snapshot: "历史快照", following: "实时跟随", recovering: "正在同步", gap: "同步有缺口", interrupted: "跟随已中断" };
</script>

<template>
  <div ref="root" class="workspace" :class="{ reading }" @keydown.esc.stop="!$event.isComposing && back()">
    <WorkbenchLayout modal-stage :geometry="geometry" :sidebar="side" :stage="!!page" :list-only="!geometry.dockLeft && !reading"
                     @left="left = $event" @right="right = $event" @dismiss="closeStage">
      <template #rail>
        <div class="brand" aria-label="Auriga" />
        <button class="icon" aria-label="会话列表" @click="actions.back"><MessageSquare /></button>
        <button class="icon mt-auto" aria-label="设置" @click="emit('settings', node, $event.currentTarget)"><Settings /></button>
        <button class="icon" :aria-label="'切换主题 · ' + appearance.theme" @click="appearance.cycleTheme"><Palette /></button>
      </template>
      <template #sidebar>
        <aside>
          <header>
            <button ref="exit" aria-label="返回摘要" :disabled="s.submitting" @click="emit('leave')"><ArrowLeft /></button>
            <strong>{{ node.label }}</strong>
            <button v-if="!s.selected && !external.directory" aria-label="命令中心" :title="shortcut" :disabled="!canOpen" @click="openCommands"><Search />{{ shortcut }}</button>
            <button aria-label="刷新列表" :disabled="s.listing || s.submitting" @click="actions.list(s.archived)"><RefreshCw /></button>
          </header>
          <button class="primary new" :disabled="s.listing || s.submitting" @click="edit($event, 'create')"><Plus />新建会话</button>
          <input v-model="search" type="search" placeholder="搜索当前节点" aria-label="搜索当前节点"
                 @keydown.esc.stop="!$event.isComposing && (search ? search = '' : back())" />
          <nav aria-label="侧栏视图" class="views">
            <button :aria-pressed="!s.archived && !priority" @click="view('tree')">层级树</button>
            <button :aria-pressed="priority" @click="view('priority')">状态优先级</button>
            <button :aria-pressed="s.archived" @click="view('archive')"><Archive />已归档</button>
          </nav>
          <nav v-if="!s.archived" aria-label="会话筛选" class="views filters">
            <button v-for="item in filters" :key="item" :aria-pressed="filter === item" @click="choose(item)">{{ item }}</button>
          </nav>
          <p v-if="s.warning" role="alert">{{ s.warning }}</p>
          <p v-if="s.feedback" role="status">{{ s.feedback }}</p>
          <p v-if="s.listing">正在读取列表…</p>
          <p v-else-if="!groups.length && (search || filter !== '全部')">没有匹配的会话</p>
          <p v-else-if="!groups.length && !s.warning">{{ s.archived ? "暂无归档会话" : "暂无会话" }}</p>
          <button v-if="!priority && directories.length && !search.trim()" class="disclosure" @click="toggleAll">
            {{ collapsed ? "全部展开" : "全部收合" }}
          </button>
          <div v-for="group in groups" :key="group.name">
            <h3 v-if="priority">{{ group.label }} · {{ group.total }}</h3>
            <div v-else-if="group.name" class="directory" @contextmenu.prevent="!s.archived && optionsFor(group.name, $event)">
              <button :title="group.name" class="folder" :aria-expanded="!group.folded" :disabled="!!search.trim()"
                      @click="prefs.folded.set(group.name, !group.folded)">
                <ChevronRight v-if="group.folded" /><ChevronDown v-else /><strong>{{ group.label }}</strong>
              </button>
              <button :aria-label="'置顶目录 · ' + group.name" :aria-pressed="prefs.pinned.has(group.name)"
                      @click="prefs.pinned.set(group.name, !prefs.pinned.has(group.name))"><Pin /></button>
              <button v-if="!s.archived" :aria-label="'在此新建会话 · ' + group.name" :disabled="s.submitting || external.pending"
                      @click="openEditor('create', $event.currentTarget, group.name)"><Plus /></button>
              <button v-if="!s.archived" class="more" :aria-label="'目录更多 · ' + group.name" :aria-expanded="menu === group.name"
                      :disabled="s.submitting || external.pending" @click="optionsFor(group.name, $event)">•••</button>
            </div>
            <button v-if="!priority && menu === group.name && group.name && !s.archived" class="import" @mousedown.prevent
                    @blur="menu = ''" @click="browse(group.name)">浏览 / 导入外部会话…</button>
            <button v-for="row in group.visible" :key="row.sessionId" class="row" :aria-label="row.title || '未命名会话'"
                    :aria-current="s.selected?.sessionId === row.sessionId" :disabled="s.submitting" @click="select(row.sessionId)">
              <span>{{ row.title || "未命名会话" }}</span>
              <small v-if="!s.archived">{{ row.activity.text }}</small>
              <span v-if="priority || row.harnessId" class="context">
                <span v-if="priority">{{ node.label }} · {{ labels.get(row.workspacePath ?? "") || "未指定目录" }}</span>
                <small>{{ row.harnessId }}</small>
              </span>
            </button>
            <button v-if="!priority && group.name && !group.folded && !search.trim() && group.total > 3" class="disclosure"
                    :aria-expanded="group.expanded" @click="prefs.expanded.set(group.name, !group.expanded)">
              {{ group.expanded ? "收起" : "再显示 " + (group.total - 3) + " 条" }}
            </button>
          </div>
        </aside>
      </template>
      <section ref="detail" tabindex="-1" aria-label="会话详情">
        <ExternalBrowser v-if="external.directory" :actions="actions.external" />
        <template v-else-if="s.selected">
          <header>
            <button aria-label="返回列表" :disabled="s.submitting" @click="actions.back"><ArrowLeft /></button>
            <SessionContext :key="JSON.stringify([s.selected.sessionId, s.selected.generation])" :row="s.selected"
                            :forkable="forkable" @fork="openEditor('fork', $event ?? null)" />
            <strong>{{ s.selected.title || "未命名会话" }}</strong>
            <button aria-label="命令中心" :title="shortcut" :disabled="!canOpen" @click="openCommands"><Search />{{ shortcut }}</button>
            <button v-if="width < 640" aria-label="打开协作区" @click="showStage('任务', $event.currentTarget)"><PanelRight /></button>
          </header>
          <nav aria-label="会话操作">
            <button v-if="!s.archived" :disabled="actions.turn?.state.reverting" @click="edit($event, 'rename')">重命名</button>
            <button v-if="forkable" @click="edit($event, 'fork')">派生会话</button>
            <button v-if="!s.archived" :disabled="actions.turn?.state.reverting" @click="edit($event, 'archive')">归档</button>
            <button v-else @click="edit($event, 'restore')">恢复会话</button>
            <button class="danger" :disabled="actions.turn?.state.reverting" @click="edit($event, 'delete')"><Trash2 />彻底删除</button>
          </nav>
          <p v-if="s.warning" class="detail-warning" role="alert">{{ s.warning }}</p>
          <template v-if="s.timeline">
            <div class="meta">
              <span>{{ modes[s.timeline.mode] }} · 子会话 {{ s.history?.subagentIndex.length ?? "—" }}</span>
              <button v-if="!s.archived && s.history && !s.history.hasWriteGap && ['snapshot', 'following'].includes(s.timeline.mode)"
                      :disabled="actions.turn?.state.reverting" @click="actions.toggle">{{ s.timeline.mode === "following" ? "停止跟随" : "跟随" }}</button>
              <button :disabled="actions.turn?.state.reverting" @click="actions.reload">重新读取</button>
            </div>
            <p v-if="s.timeline.notice" data-testid="workbench-banner" role="alert">{{ s.timeline.notice }}</p>
            <p v-if="s.readError" role="alert">历史读取失败或版本已变化，请重新读取。</p>
            <p v-else-if="!s.timeline.notice && (s.timeline.mode === 'gap' || s.timeline.mode === 'interrupted')" role="alert">时间线同步中断，内容可能不完整，请重新读取。</p>
            <p v-if="s.history?.hasWriteGap && !s.timeline.notice" role="alert">历史存在写入缺口，部分内容可能缺失。</p>
            <p v-if="!s.archived" class="recovery">{{ s.selected.supportsNativeResume ?
              "工具声明支持原生恢复" : "恢复能力未知，临时会话回收或退出后可能需新建" }}</p>
            <p v-if="actions.turn && s.selected.isRunning && s.selected.idleSecs != null" class="idle" role="status">
              已 {{ s.selected.idleSecs }} 秒无响应
              <button :disabled="!actions.turn.canInterrupt()" @click="actions.turn.submit(true)">中断本轮</button>
            </p>
            <TimelineReader :open-card="openCard" :read-tool="actions.review.toolOutput" :can-locate="canLocate" @locate="locate" :turn="actions.turn" :revision-block="revisionBlock" :model="s.selected.model"
                            :forkable="forkable && !!s.selected.supportsFork" @fork="openEditor('fork', $event)" :key="s.selected.sessionId" :timeline="s.timeline" :approvals="actions.approvals"
                            @inspect="(key, origin, anchor) => showStage('消息数据', origin, { key, anchor })" @earlier="actions.read(s.selected, true)" />
            <ComposerDock v-if="actions.turn" :key="'input-' + s.selected.sessionId" :turn="actions.turn" @locate="locate"
                          :ready="ready && ['snapshot', 'following'].includes(s.timeline.mode)" />
          </template>
        </template>
        <div v-else class="empty"><MessageSquare :size="28" />选择会话查看历史快照</div>
      </section>
      <template #stage>
        <SessionStage :card="card" ref="stage" v-if="page && s.timeline && s.selected" :key="JSON.stringify([s.selected.sessionId, s.selected.generation, page, inspectKey, targetPath, navigation])"
                      :target="targetPath" :blocked="reviewBlock" @review="startReview" :session="s.selected.sessionId" :actions="actions" @cited="cited"
                      :page="page" :inspect="inspectKey" :timeline="s.timeline" @close="closeStage" @select="card = undefined; targetPath = undefined; page = $event" />
      </template>
      <template #right>
        <button v-for="tab in pages" :key="tab.name" class="icon" :aria-label="tab.name" :title="tab.name"
                :aria-pressed="page === tab.name" :disabled="!s.history"
                @click="page === tab.name ? closeStage() : showStage(tab.name, $event.currentTarget)">
          <component :is="tab.icon" />
        </button>
      </template>
    </WorkbenchLayout>
    <ReviewDialog v-if="reviewing && actions.turn && reviewBlock !== null" :turn="actions.turn"
                  :origin="reviewOrigin" :blocked="reviewBlock" @close="reviewing = false" />
    <CommandCenter v-if="commands" :blocked="reviewBlock" @review="startReview(commandOrigin)" :actions="actions" :node="node" :stage="!!page" :ready="ready"
                   @cancel="commands = false" @session="activated" @file="openFile" @toggle="switchStage"
                   @create="openEditor('create', commandOrigin)" :forkable="forkable" @fork="openEditor('fork', commandOrigin)"
                   @settings="tab => { commands = false; emit('settings', node, commandOrigin, tab); }" />
    <SessionEditor v-if="s.editor" :node="node" :actions="actions" :origin="editorOrigin" />
  </div>
</template>

<style scoped>
.views { flex-wrap: nowrap; gap: 2px; }
.views button { flex: 1 0 auto; padding: 6px 3px; font-size: 12px; gap: 3px; }
.filters { margin-top: 0; }
.directory { gap: 0; margin-top: 8px; }
.directory button { padding: 6px 5px; }
.folder { flex: 1; min-width: 0; text-align: left; }
.disclosure, .row .context { color: var(--text-muted); font-size: 12px; }
.row { flex-wrap: wrap; row-gap: 2px; }
.row > span { flex: 1; min-width: 0; }
.row .context { display: flex; flex-basis: 100%; }
.context small { flex: none; margin-left: auto; max-width: 48%; overflow: hidden; text-overflow: ellipsis; }
.row > small { color: var(--accent); }
h3 { padding: 12px 8px 4px; color: var(--text-muted); }
aside, section { flex: 1; }
aside, section { min-width: 0; min-height: 0; overflow-wrap: anywhere; padding: 14px; }
aside { background: var(--bg-sidebar); overflow: auto; border-right: 1px solid var(--divider); }
section { display: flex; flex-direction: column; outline: none; }
.directory, header, nav, footer, .meta, button { display: flex; align-items: center; gap: 6px; }
header { min-height: 42px; }
strong { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
nav, footer { flex-wrap: wrap; }
nav { margin-block: 8px; }
button { justify-content: center; padding: 7px 10px; border-radius: 8px; font-size: 13px; max-width: 100%; }
button:disabled { cursor: default; opacity: .55; }
button svg { flex-shrink: 0; width: 16px; height: 16px; color: currentColor; }
button[aria-pressed="true"], button[aria-current="true"] { background: var(--row-selected); color: var(--accent); }
.primary { background: var(--accent); color: var(--on-accent); }
.primary:hover { filter: brightness(.94); }
.new, .row { width: 100%; }
.new { margin-block: 12px; }
.row { justify-content: flex-start; text-align: left; }
.row span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
p, .meta, .empty { color: var(--text-muted); font-size: 13px; }
p { padding: 8px 4px; }
.danger, [role="alert"] { color: var(--warning); }
.meta { flex-wrap: wrap; justify-content: space-between; border-bottom: 1px solid var(--divider); }
.empty { display: grid; margin: auto; justify-items: center; gap: 12px; }
input { display: block; width: 100%; margin-top: 6px; border: 1px solid var(--divider); border-radius: 6px; padding: 8px; }
.recovery { font-size: 12px; }
.idle { display: flex; align-items: center; color: var(--warning); }
.idle button { text-decoration: underline; }
.detail-warning { display: none; }
@media (max-width: 808px) {
  .workspace { display: block; }
  aside, section { height: 100%; }
  .reading aside, .workspace:not(.reading) section { display: none; }
  .detail-warning { display: block; }
}
</style>
