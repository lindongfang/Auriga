<script setup lang="ts">
import { useAppearance } from "../models";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import CommandCenter from "./CommandCenter.vue";
import { Search, Settings, ArrowLeft, Archive, Files, Bot, ListChecks, Palette, Folder, PanelRight, MessageSquare, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import { ExternalBrowser, type Management } from "../features/sessions";
import type { DirectoryNode } from "../shared/directory";
import { TimelineReader } from "../features/timeline";
import { ComposerDock, RunOptions, ReviewDialog } from "../features/conversation";
import ModalFrame from "../ui/ModalFrame.vue";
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
const targetPath = ref<string | { path: string }>();
function locate(path: string, target: EventTarget | null) {
  showStage("文件", target);
  targetPath.value = path;
}
function cited() {
  closeStage();
  void nextTick(() => detail.value?.querySelector("textarea")?.focus());
}
const inspectKey = ref<string>();
const search = ref("");
const external = props.actions.external.state;
const reading = computed(() => !!s.selected || !!external.selected);
const side = computed(() => width.value >= 809 || !reading.value);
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
function showStage(name: string, target: EventTarget | null, key?: string) {
  if (!s.timeline || !s.selected || !s.history || s.selected.generation !== s.timeline.displayGeneration) return;
  if (target instanceof HTMLElement) origin = target;
  targetPath.value = undefined;
  inspectKey.value = key;
  page.value = name;
}
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index], closeStage, { flush: "sync" });
const pages = [{ name: "文件", icon: Folder }, { name: "任务", icon: ListChecks }, { name: "变更", icon: Files }, { name: "子代理", icon: Bot }];
watch(() => geometry.value.dockRight, docked => {
  if (!docked && page.value) void nextTick(() => root.value?.querySelector<HTMLElement>(".stage button")?.focus());
});
const rows = computed(() => (s.archived ? s.archives : props.node.sessions).filter(row =>
  (row.title || "未命名会话").toLowerCase().includes(search.value.trim().toLowerCase())));
const groups = computed(() => {
  const map = new Map<string, (typeof rows.value)[number][]>();
  for (const row of rows.value) {
    const path = row.workspacePath ?? "";
    if (!map.has(path)) map.set(path, []);
    map.get(path)!.push(row);
  }
  return [...map];
});
const menu = ref("");
let more: HTMLElement | undefined;
function optionsFor(path: string, event: Event) {
  if (!(event.currentTarget instanceof HTMLElement) || external.pending) return;
  more = event.currentTarget.querySelector("button") ?? event.currentTarget;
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
      event.shiftKey || !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "k") return;
  openCommands(event);
}
onMounted(() => window.addEventListener("keydown", shortcutKey));
onBeforeUnmount(() => window.removeEventListener("keydown", shortcutKey));
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index, canOpen],
  () => { commands.value = false; });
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
  search.value = "";
  closeStage();
  void nextTick(() => detail.value?.focus());
}
const titles = { create: "新建会话", rename: "重命名", archive: "归档会话", restore: "恢复会话", delete: "彻底删除" };
const form = ref({ title: "", path: "", driver: "", model: "", permissionMode: "" });
const options = computed(() => s.editor?.drivers?.find(d => d.id === form.value.driver)?.options);
function selectDriver(driver: string) {
  if (form.value.driver !== driver) Object.assign(form.value, { driver, model: "", permissionMode: "" });
}
const exit = ref<HTMLButtonElement>();
const detail = ref<HTMLElement>();
onMounted(() => exit.value?.focus());
watch(() => s.editor?.kind, () => {
  form.value = { title: s.editor?.target?.title ?? "", path: "", driver: "", model: "", permissionMode: "" };
});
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
  // WebKit 的鼠标点击不会自动聚焦按钮，弹窗挂载前先确定返回目标。
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  void props.actions.edit(kind);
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
          <nav aria-label="会话筛选">
            <button :aria-pressed="!s.archived" @click="actions.list(false)">进行中</button>
            <button :aria-pressed="s.archived" @click="actions.list(true)"><Archive />已归档</button>
          </nav>
          <p v-if="s.warning" role="alert">{{ s.warning }}</p>
          <p v-if="s.feedback" role="status">{{ s.feedback }}</p>
          <p v-if="s.listing">正在读取列表…</p>
          <p v-else-if="!rows.length && search">没有匹配的会话</p>
          <p v-else-if="!rows.length && !s.warning">{{ s.archived ? "暂无归档会话" : "暂无会话" }}</p>
          <div v-for="[path, sessions] in groups" :key="path">
            <div v-if="path" class="directory" @contextmenu.prevent="!s.archived && optionsFor(path, $event)">
              <strong :title="path">{{ path }}</strong>
              <button v-if="!s.archived" :aria-label="'目录更多 · ' + path" :aria-expanded="menu === path"
                      :disabled="s.submitting || external.pending" @click="optionsFor(path, $event)">•••</button>
            </div>
            <button v-if="menu === path && path && !s.archived" class="import" @mousedown.prevent
                    @blur="menu = ''" @click="browse(path)">浏览 / 导入外部会话…</button>
          <button v-for="row in sessions" :key="row.sessionId" class="row" :aria-label="row.title || '未命名会话'" :aria-current="s.selected?.sessionId === row.sessionId"
                  :disabled="s.submitting" @click="actions.read(row)">
            <MessageSquare /><span>{{ row.title || "未命名会话" }}</span>
            <small v-if="row.pendingApprovals">待审批 {{ row.pendingApprovals }}</small>
            <small v-else-if="row.isRunning">运行中</small>
          </button>
          </div>
        </aside>
      </template>
      <section ref="detail" tabindex="-1" aria-label="会话详情">
        <ExternalBrowser v-if="external.directory" :actions="actions.external" />
        <template v-else-if="s.selected">
          <header>
            <button aria-label="返回列表" :disabled="s.submitting" @click="actions.back"><ArrowLeft /></button>
            <strong>{{ s.selected.title || "未命名会话" }}</strong>
            <button aria-label="命令中心" :title="shortcut" :disabled="!canOpen" @click="openCommands"><Search />{{ shortcut }}</button>
            <button v-if="width < 640" aria-label="打开协作区" @click="showStage('任务', $event.currentTarget)"><PanelRight /></button>
          </header>
          <nav aria-label="会话操作">
            <button v-if="!s.archived" @click="edit($event, 'rename')">重命名</button>
            <button v-if="!s.archived" @click="edit($event, 'archive')">归档</button>
            <button v-else @click="edit($event, 'restore')">恢复会话</button>
            <button class="danger" @click="edit($event, 'delete')"><Trash2 />彻底删除</button>
          </nav>
          <p v-if="s.warning" class="detail-warning" role="alert">{{ s.warning }}</p>
          <template v-if="s.timeline">
            <div class="meta">
              <span>{{ modes[s.timeline.mode] }} · 子会话 {{ s.history?.subagentIndex.length ?? "—" }}</span>
              <button v-if="!s.archived && s.history && ['snapshot', 'following'].includes(s.timeline.mode)"
                      @click="actions.toggle">{{ s.timeline.mode === "following" ? "停止跟随" : "跟随" }}</button>
              <button @click="actions.reload">重新读取</button>
            </div>
            <p v-if="s.readError" role="alert">历史读取失败或版本已变化，请重新读取。</p>
            <p v-else-if="s.timeline.mode === 'gap' || s.timeline.mode === 'interrupted'" role="alert">时间线同步中断，内容可能不完整，请重新读取。</p>
            <p v-if="s.history?.hasWriteGap" role="alert">历史存在写入缺口，部分内容可能缺失。</p>
            <TimelineReader :key="s.selected.sessionId" :timeline="s.timeline" :approvals="actions.approvals"
                            @inspect="(key, origin) => showStage('消息数据', origin, key)" @earlier="actions.read(s.selected, true)" />
            <ComposerDock v-if="actions.turn" :key="'input-' + s.selected.sessionId" :turn="actions.turn" @locate="locate"
                          :ready="!!s.history && ['snapshot', 'following'].includes(s.timeline.mode)" />
          </template>
        </template>
        <div v-else class="empty"><MessageSquare :size="28" />选择会话查看历史快照</div>
      </section>
      <template #stage>
        <SessionStage ref="stage" v-if="page && s.timeline && s.selected" :key="JSON.stringify([page, inspectKey, targetPath, navigation])"
                      :target="targetPath" :blocked="reviewBlock" @review="startReview" :session="s.selected.sessionId" :actions="actions" @cited="cited"
                      :page="page" :inspect="inspectKey" :timeline="s.timeline" @close="closeStage" @select="targetPath = undefined; page = $event" />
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
                   @create="commands = false; actions.edit('create')"
                   @settings="tab => { commands = false; emit('settings', node, commandOrigin, tab); }" />
    <ModalFrame v-if="s.editor" :title="titles[s.editor.kind]" @cancel="actions.cancel">
      <form @submit.prevent="actions.submit(form)">
        <p>{{ node.label }}<template v-if="s.editor.target"> · {{ s.editor.target.title || "未命名会话" }}（{{ s.editor.target.sessionId }}）</template></p>
        <template v-if="s.editor.kind === 'create'">
          <label>工作目录<input v-model="form.path" required autocomplete="off" :disabled="s.submitting" /></label>
          <fieldset :disabled="s.submitting">
            <legend>驱动</legend>
            <p v-if="s.editor.error" role="alert">{{ s.editor.error }}</p>
            <p v-else-if="!s.editor.drivers">正在读取配置…</p>
            <p v-else-if="!s.editor.drivers.length">此节点没有已启用的驱动。</p>
            <button v-for="driver in s.editor.drivers" :key="driver.id" type="button"
                    :aria-pressed="form.driver === driver.id" @click="selectDriver(driver.id)">{{ driver.name }}</button>
          </fieldset>
          <RunOptions v-if="options" :key="form.driver" creating :options="options" :disabled="s.submitting"
                      :model="form.model" :permission="form.permissionMode" @change="(key, value) => form[key] = value" />
        </template>
        <label v-if="s.editor.kind === 'create' || s.editor.kind === 'rename'">会话标题<input v-model="form.title" :disabled="s.submitting" /></label>
        <p v-if="s.editor.kind === 'delete'" class="danger">此操作不可撤销，可能同时删除原生会话记录。保留工作树。</p>
        <p v-if="s.editor.kind === 'archive'">归档后可从已归档列表恢复。保留工作树。</p>
        <footer>
          <button type="button" :disabled="s.submitting" @click="actions.cancel">取消</button>
          <button type="submit" class="primary" :disabled="s.submitting ||
            (s.editor.kind === 'rename' && !form.title.trim()) ||
            (s.editor.kind === 'create' && (!form.path.trim() || !form.driver))">
            {{ s.submitting ? "提交中…" : "确认" + titles[s.editor.kind] }}
          </button>
        </footer>
      </form>
    </ModalFrame>
  </div>
</template>

<style scoped>
.row small { flex: none; margin-left: auto; color: var(--accent); }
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
form { display: grid; gap: 16px; }
input { display: block; width: 100%; margin-top: 6px; border: 1px solid var(--divider); border-radius: 6px; padding: 8px; }
fieldset button { display: inline-flex; background: var(--bg-sidebar); margin: 4px; }
footer { justify-content: end; }
.detail-warning { display: none; }
@media (max-width: 808px) {
  .workspace { display: block; }
  aside, section { height: 100%; }
  .reading aside, .workspace:not(.reading) section { display: none; }
  .detail-warning { display: block; }
}
</style>
