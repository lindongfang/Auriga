<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { Bot, CheckCheck, Folder, Folders, Moon, Search, Sun } from "@lucide/vue";
import { SessionTree } from "../features/sidebar";
import { ConversationView } from "../features/conversation";
import { StagePanel } from "../features/stage";
import type { Entry, Update, Workspace } from "../models";
import SearchOverlay from "../ui/SearchOverlay.vue";
import WorkbenchLayout from "./layout/WorkbenchLayout.vue";
import { sizes } from "./layout/sizing";

const props = defineProps<{
  workspace: Workspace;
  entries: [Entry, ...Entry[]];
  initialTheme: string;
  queries: { draft: (entry: Entry) => string; messages: (entry: Entry) => readonly Update[] };
}>();
const emit = defineEmits<{ send: [entry: Entry, text: string]; edit: [entry: Entry, text: string] }>();
const current = ref(props.entries[0]);
const width = ref(window.innerWidth);
const left = ref(264);
const right = ref(340);
const pinnedLeft = ref(true);
const pinnedRight = ref(true);
const drawer = ref<"left" | "right">();
const sidebar = computed(() => width.value >= 809 ? pinnedLeft.value : drawer.value === "left");
const stage = computed(() => width.value >= 1140 ? pinnedRight.value : drawer.value === "right");
const geometry = computed(() => sizes(width.value, left.value, right.value, sidebar.value, stage.value));
const page = ref("文件");
const pages = { 文件: Folder, 任务: CheckCheck, 子代理: Bot };
const searching = ref(false);
const themeNames = ["daylight", "obsidian", "slate"] as const;
const theme = ref(themeNames.find((name) => name === props.initialTheme) ?? "daylight");
const draft = computed(() => props.queries.draft(current.value));
let searchOrigin = "";
let drawerOrigin = "";

function applyTheme(next: typeof theme.value) {
  theme.value = next;
  document.documentElement.dataset.theme = next;
}
function focus(id: string) {
  void nextTick(() => {
    const target = id === "keyboard-origin"
      ? document.querySelector<HTMLElement>("[data-search-origin]")
      : document.getElementById(id);
    target?.removeAttribute("data-search-origin");
    (target?.getClientRects().length && !target.closest("[inert]") ? target : document.getElementById("sidebar-toggle"))?.focus();
  });
}
function closeDrawer() {
  if (!drawer.value) return;
  drawer.value = undefined;
  focus(drawerOrigin);
}
function toggle(side: "left" | "right", origin: string) {
  if (side === "left" && geometry.value.dockLeft) {
    pinnedLeft.value = !pinnedLeft.value;
    if (!pinnedLeft.value) focus(origin);
  } else if (side === "right" && geometry.value.dockRight) {
    pinnedRight.value = !pinnedRight.value;
    if (!pinnedRight.value) focus(origin);
  } else if (drawer.value === side) closeDrawer();
  else {
    drawerOrigin = origin;
    drawer.value = side;
    focus(side === "left" ? "session-search" : "stage-close");
  }
}
function changePage(name: string, origin = "stage-toggle") {
  page.value = name;
  if (!stage.value) toggle("right", origin);
}
function openSearch(origin: string) {
  searchOrigin = origin;
  searching.value = true;
}
function closeSearch() {
  searching.value = false;
  focus(searchOrigin);
}
function choose(entry: Entry) {
  current.value = entry;
  if (searching.value) closeSearch();
  if (drawer.value === "left") closeDrawer();
}
function send() {
  if (!draft.value.trim()) return;
  emit("send", current.value, draft.value);
}
function resize() {
  const next = window.innerWidth;
  if ((next >= 809) !== (width.value >= 809) || (next >= 1140) !== (width.value >= 1140)) {
    drawer.value = undefined;
  }
  width.value = next;
}
function shortcut(event: KeyboardEvent) {
  if (event.isComposing || searching.value || event.defaultPrevented) return;
  if (event.key === "Escape") closeDrawer();
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) {
      document.activeElement.setAttribute("data-search-origin", "");
      openSearch("keyboard-origin");
    } else openSearch("rail-search");
  }
}
onMounted(() => {
  applyTheme(theme.value);
  window.addEventListener("resize", resize);
  window.addEventListener("keydown", shortcut);
});
onUnmounted(() => {
  window.removeEventListener("resize", resize);
  window.removeEventListener("keydown", shortcut);
});
</script>

<template>
  <WorkbenchLayout :geometry="geometry" :sidebar="sidebar" :stage="stage"
                   @left="left = $event" @right="right = $event" @dismiss="closeDrawer">
    <template #rail>
      <span class="brand" role="img" aria-label="Auriga" />
      <button id="sidebar-toggle" class="icon" aria-label="切换会话栏" :aria-expanded="sidebar"
              @click="toggle('left','sidebar-toggle')"><Folders /></button>
      <button id="rail-search" class="icon" aria-label="全局搜索" @click="openSearch('rail-search')"><Search /></button>
      <button class="icon mt-auto" :aria-label="'切换主题 · ' + theme"
              @click="applyTheme(themeNames[(themeNames.indexOf(theme) + 1) % 3] ?? 'daylight')">
        <Sun v-if="theme === 'daylight'" /><Moon v-else />
      </button>
    </template>
    <template #sidebar>
      <SessionTree :entries="entries" :selected="current" @pick="choose" @search="openSearch('session-search')"
                   @close="toggle('left','sidebar-toggle')" />
    </template>
    <ConversationView :entry="current" :draft="draft" :messages="queries.messages(current)"
                      @edit="emit('edit', current, $event)" @send="send" @panel="toggle('right','stage-toggle')"
                      @tasks="changePage('任务', 'activity-tasks')" />
    <template #stage>
      <StagePanel :workspace="workspace" :page="page" @change="changePage" @close="toggle('right','stage-toggle')" />
    </template>
    <template #right>
      <button v-for="(icon, name) in pages" :id="'rail-' + name" :key="name" class="icon" :aria-label="name"
              :aria-pressed="stage && page === name" @click="changePage(name, 'rail-' + name)">
        <component :is="icon" />
      </button>
    </template>
  </WorkbenchLayout>
  <SearchOverlay v-if="searching" @dismiss="closeSearch">
    <slot name="picker" :choose="choose" :dismiss="closeSearch" />
  </SearchOverlay>
</template>
