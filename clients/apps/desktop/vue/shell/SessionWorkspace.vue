<script setup lang="ts">
import { rowKey } from "../shared/row";
import type { CardTarget } from "../shared/cards";
import { modeMeta, modes as displayModes, themes, themeNames, useAppearance, type Message } from "../models";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import CommandCenter from "./CommandCenter.vue";
import { filters } from "../shared/sidebar";
import { isMacPlatform } from "../shared/settings";
import { sidebar } from "./sidebar";
import { SessionContext, SessionEditor, ExternalBrowser, type Management } from "../features/sessions";
import type { DirectoryNode, SessionRow } from "../shared/directory";
import {
  computeContextUsage,
  computeSessionCacheMetrics,
  computeSessionDiffSummary,
  formatHarnessLabel,
  formatTokenExact,
  formatTokenShort,
  type ContextWindowMetrics,
  type SessionCacheMetrics,
  type SessionDiffSummary,
} from "../shared/telemetry";
import { readingPositions, TimelineReader } from "../features/timeline";
import { ComposerDock, ReviewDialog } from "../features/conversation";
import { canFork } from "../shared/worktree";
import { reliableAgents } from "../shared/cards";
import { SessionStage, projectStage } from "../features/stage";
import HarnessIcon from "../ui/HarnessIcon.vue";
import WorkbenchIcon, { type WorkbenchIconName } from "../ui/WorkbenchIcon.vue";
import NodeSwitcher from "./NodeSwitcher.vue";
import WorkbenchLayout from "./layout/WorkbenchLayout.vue";
import { defaultWidths, sizes } from "./layout/sizing";

const props = defineProps<{ node: DirectoryNode; nodes: readonly DirectoryNode[]; remoteError?: boolean; platform?: string | undefined; actions: Management }>();
const nodeMenuOpen = defineModel<boolean>("nodeMenuOpen", { default: false });
const emit = defineEmits<{ selectNode: [node: DirectoryNode]; settings: [node: DirectoryNode, origin: EventTarget | null, tab?: string] }>();
const { state: s } = props.actions;
const positions = readingPositions();
const width = ref(window.innerWidth);
const root = ref<HTMLElement>();
const chatHeader = ref<HTMLElement>();
watch(chatHeader, (header, _, onCleanup) => {
  const host = header?.closest<HTMLElement>("#workbench");
  if (!header || !host || document.documentElement.dataset.platform !== "tauri-windows") return;
  const observer = new ResizeObserver(([entry]) => {
    const height = entry?.borderBoxSize[0]?.blockSize;
    if (height) host.style.setProperty("--chat-header-height", height + "px");
  });
  observer.observe(header, { box: "border-box" });
  onCleanup(() => {
    observer.disconnect();
    host.style.removeProperty("--chat-header-height");
  });
}, { flush: "post" });
const left = ref<number>(defaultWidths.sidebar);
const right = ref<number>(defaultWidths.stage);
const codeRight = ref<number>(defaultWidths.review);
const codeStage = ref(false);
const autoFoldedLeft = ref(false);
const page = ref("");
const card = ref<CardTarget>();
function openCard(target: CardTarget, trigger: EventTarget | null) {
  if (!ready.value || props.node.status !== "ready" || s.readError || s.submitting || external.directory) return;
  showStage(target.kind === "file" ? "文件" : "子代理", trigger);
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
const inspectKey = ref<string>();
const search = ref("");
const external = props.actions.external.state;
const reading = computed(() => !!s.selected || !!external.selected);
const folded = ref(false);
const side = computed(() => (width.value < 809 && !reading.value) || (width.value >= 809 && !folded.value));
watch(reading, active => { if (!active) { folded.value = false; autoFoldedLeft.value = false; } }, { flush: "sync" });
const geometry = computed(() => sizes(width.value, left.value, codeStage.value ? codeRight.value : right.value, side.value, !!page.value));
const appearance = useAppearance();
function resize() { width.value = window.innerWidth; }
onMounted(() => window.addEventListener("resize", resize));
onBeforeUnmount(() => window.removeEventListener("resize", resize));
const stageToggle = ref<HTMLButtonElement>();
const stageNavigation = ref<HTMLElement>();
let origin: { element: HTMLElement; launcher: boolean } | undefined;
function onCodeStageChange(active: boolean) {
  codeStage.value = active;
  if (active) {
    if (width.value >= 1140 && width.value < 1500 && !folded.value) {
      folded.value = true;
      autoFoldedLeft.value = true;
    }
  } else if (autoFoldedLeft.value) {
    folded.value = false;
    autoFoldedLeft.value = false;
  }
}
function closeStage() {
  if (!page.value) return;
  page.value = "";
  inspectKey.value = undefined;
  codeStage.value = false;
  if (autoFoldedLeft.value) {
    folded.value = false;
    autoFoldedLeft.value = false;
  }
  const source = origin;
  origin = undefined;
  void nextTick(() => {
    const target = source?.element;
    if (target?.isConnected && target.getClientRects().length && !target.matches(":disabled")) target.focus();
    else if (source?.launcher && stageToggle.value?.getClientRects().length && !stageToggle.value.disabled) {
      stageToggle.value.focus();
    } else if (detail.value) detail.value.focus();
    else switcher.value?.focus();
  });
}
function showStage(name: string, target: EventTarget | null, key?: string) {
  if (key !== undefined) {
    if (!s.timeline || !s.selected || !s.history || s.selected.generation !== s.timeline.displayGeneration) return;
  } else if (s.selected && (!s.timeline || (!s.history && !s.reading && !s.readError))) {
    return;
  }
  if (target instanceof HTMLElement) {
    origin = { element: target, launcher: target === stageToggle.value || !!stageNavigation.value?.contains(target) };
  }
  targetPath.value = undefined;
  card.value = undefined;
  inspectKey.value = key;
  page.value = name;
}
watch([() => s.selected?.sessionId, () => s.selected?.generation, () => s.timeline?.index], closeStage, { flush: "sync" });
const pages: readonly { name: string; icon: WorkbenchIconName }[] = [
  { name: "文件", icon: "folder" },
  { name: "任务", icon: "list-checks" },
  { name: "子代理", icon: "bot" },
];
type ThemeName = (typeof themes)[number];
const themeIcons: Record<ThemeName, WorkbenchIconName> = {
  daylight: "theme-daylight",
  obsidian: "theme-obsidian",
  slate: "theme-slate",
};
const isMac = computed(() =>
  isMacPlatform(props.platform || document.documentElement.dataset.platform, navigator.userAgent));
const modHint = computed(() => (isMac.value ? "⌘ + " : "Ctrl + "));
const stage = ref<InstanceType<typeof SessionStage>>();
const standbyPanel = ref<HTMLElement>();
watch(standbyPanel, panel => {
  if (panel && !geometry.value.dockRight && !document.activeElement?.closest('[role="dialog"]')) panel.focus();
}, { flush: "post" });
watch([() => geometry.value.dockRight, () => width.value < 640], ([docked], [, wasCompact]) => {
  if (!page.value || (docked && !wasCompact)) return;
  const active = document.activeElement;
  if (active?.closest('[role="dialog"]')) return;
  // 关闭按钮与紧凑页签在 640px 隐藏。若焦点仍在可用控件上，保留它。
  if (active && active !== document.body && active.getClientRects().length && (docked || active.closest(".stage"))) return;
  if (stage.value) stage.value.focusPanel();
  else standbyPanel.value?.focus();
}, { flush: "post" });
const { prefs, priority, filter, counts, railStats, labels, groups, directories, collapsed, filteredOut, toggleAll, view, choose, select, reveal, showCurrent } =
  sidebar(() => props.node, props.actions, search);
const nodeFolded = ref(false);
const streamFolded = ref<Record<string, boolean>>({});
const nodeTotalCount = computed(() => groups.value.reduce((sum, g) => sum + g.total, 0));
const currentStreamFolded = computed(() => {
  if (!priority.value || search.value.trim() || !s.selected) return false;
  const g = groups.value.find(group => group.visible.some(r => r.sessionId === s.selected?.sessionId));
  return Boolean(g && streamFolded.value[g.name]);
});
const allSectionsCollapsed = computed(() =>
  priority.value
    ? groups.value.length > 0 && groups.value.every(g => !!streamFolded.value[g.name])
    : collapsed.value);
function toggleAllSections() {
  if (priority.value) {
    const next = !allSectionsCollapsed.value;
    const updated: Record<string, boolean> = {};
    for (const g of groups.value) updated[g.name] = next;
    streamFolded.value = updated;
    return;
  }
  toggleAll();
}
watch([() => props.node.nodeId, () => s.archived], () => {
  nodeFolded.value = false;
  rowMenuId.value = "";
  menu.value = "";
});
const activeMode = computed<"tree" | "priority" | "archive">(() =>
  s.archived ? "archive" : priority.value ? "priority" : "tree");
function selectMode(mode: "tree" | "priority" | "archive") {
  if (s.submitting || s.listing) return;
  rowMenuId.value = "";
  if (!geometry.value.dockLeft && reading.value) {
    if (mode !== activeMode.value) view(mode);
    props.actions.back();
    return;
  }
  if (folded.value) {
    folded.value = false;
    autoFoldedLeft.value = false;
    if (mode !== activeMode.value) view(mode);
    return;
  }
  if (mode === activeMode.value) {
    if (geometry.value.dockLeft) {
      folded.value = true;
      autoFoldedLeft.value = false;
      menu.value = "";
    }
    return;
  }
  view(mode);
}
function locateCurrentSession() {
  nodeFolded.value = false;
  streamFolded.value = {};
  reveal();
  showCurrent(root.value);
}
watch(() => s.navigation, () => { folded.value = false; nodeFolded.value = false; reveal(); showCurrent(root.value); });
const menu = ref("");
const rowMenuId = ref("");
const rowMenuUp = ref(false);
let more: HTMLElement | undefined;
let rowMore: HTMLElement | undefined;
function optionsFor(path: string, event: Event) {
  if (!(event.currentTarget instanceof HTMLElement) || external.pending) return;
  rowMenuId.value = "";
  more = event.currentTarget.querySelector<HTMLButtonElement>("button.more") ?? event.currentTarget;
  more.focus();
  menu.value = menu.value === path ? "" : path;
  if (menu.value) void nextTick(() => root.value?.querySelector<HTMLElement>(".import")?.focus());
}
function browse(path: string) {
  menu.value = "";
  more?.focus();
  void props.actions.browse(path);
}
function openRowMenu(row: SessionRow, event: Event) {
  if (s.submitting || external.pending) return;
  menu.value = "";
  if (event.currentTarget instanceof HTMLElement) {
    rowMore = event.currentTarget.classList.contains("row-more-btn")
      ? event.currentTarget
      : (event.currentTarget.querySelector<HTMLElement>(".row-more-btn") ?? event.currentTarget);
    rowMore.focus();
  }
  if (rowMenuId.value === row.sessionId) {
    rowMenuId.value = "";
    return;
  }
  const scroller = rowMore?.closest(".sidebar-list");
  if (rowMore && scroller) {
    const ar = rowMore.getBoundingClientRect();
    const sr = scroller.getBoundingClientRect();
    rowMenuUp.value = sr.bottom - ar.bottom < 148 && ar.top - sr.top > 148;
  } else {
    rowMenuUp.value = false;
  }
  rowMenuId.value = row.sessionId;
  void nextTick(() => root.value?.querySelector<HTMLElement>(".session-popover .pop-item:not(:disabled)")?.focus());
}
function sessionTipFor(row: SessionRow & { timeText?: string }): string {
  const title = row.title || "未命名会话";
  const driver = formatHarnessLabel(row.harnessId, props.node.driverNames);
  const ws = row.workspacePath || "未指定目录";
  const model = row.model || row.options?.defaultModel || "默认模型";
  const lines = [
    title,
    `驱动：${driver} · ${props.node.label}`,
    `目录：${ws}`,
  ];
  if (row.gitBranch) {
    const wt = row.isWorktree ? (row.worktreeCleaned ? "（独立工作树 · 已清理）" : "（独立工作树）") : "";
    lines.push(`分支：${row.gitBranch}${wt}`);
  }
  if (priority.value && row.timeText) {
    lines.push(`最近活动：${row.timeText}`);
  }
  lines.push(`模型：${model}`);
  return lines.join("\n");
}
watch(() => external.selected, async (row, previous) => {
  await nextTick();
  if (row) detail.value?.focus();
  else if (!s.selected) {
    const buttons = root.value?.querySelectorAll<HTMLElement>(".directory button");
    const trigger = Array.from(buttons ?? []).find(button => button.getAttribute("aria-label") === "目录更多 · " + previous?.workspacePath);
    if (trigger) trigger.focus();
    else switcher.value?.focus();
  }
});
const reviewing = ref(false);
let reviewOrigin: HTMLElement | null = null;
const stageView = shallowRef<ReturnType<typeof projectStage>["view"]>();
const completedSteps = computed(() => stageView.value?.plan?.items.filter(item => item.status === "completed").length ?? 0);
const stageSummary = ref({ hasDiffs: false, planIncomplete: false, planDone: 0, planTotal: 0 });
// 首次载入时索引重置通知先于历史快照赋值，不能只在时间线通知内读取子代理侧表。
const agentSummary = computed(() => {
  const history = s.history;
  const agents = reliableAgents([...(history?.subagentIndex ?? []), ...(stageView.value?.agents ?? [])],
    history?.sessionId ?? "");
  return { total: agents.length, running: agents.filter(item => item.status === "running").length };
});
const cacheMetrics = ref<SessionCacheMetrics | null>(null);
const contextMetrics = ref<ContextWindowMetrics>(computeContextUsage([]));
const diffSummary = ref<SessionDiffSummary>({ fileCount: 0, add: 0, del: 0 });
const lastUsageModel = ref<string | null>(null);
const cacheTipOpen = ref(false);
const gateRevision = ref(0);
watch(() => s.timeline?.index, (index, _, cleanup) => {
  cacheTipOpen.value = false;
  if (!index) {
    stageView.value = undefined;
    stageSummary.value = { hasDiffs: false, planIncomplete: false, planDone: 0, planTotal: 0 };
    cacheMetrics.value = null;
    contextMetrics.value = computeContextUsage([]);
    diffSummary.value = { fileCount: 0, add: 0, del: 0 };
    lastUsageModel.value = null;
    return;
  }
  const projected = projectStage(index);
  stageView.value = projected.view;
  const usageEntries = new Map<string, Message>();
  let latestUsageToken: unknown = undefined;
  const collectUsage = (item: Message | null | undefined, key: string) => {
    if (item && item.subagentSessionId == null && item.turnUsage) {
      usageEntries.set(key, item);
    } else {
      usageEntries.delete(key);
    }
  };
  const scanAllUsages = () => {
    usageEntries.clear();
    const count = index.range(null, 0, 0).total;
    for (let i = 0; i < count; i += 128) {
      for (const item of index.range(null, i, 128).items) collectUsage(item, rowKey(item));
    }
  };
  const syncStageSummary = () => {
    const hasDiffs = projected.view.diffs.some(row => row.fileDiff?.files.length);
    const planDone = completedSteps.value;
    const planTotal = projected.view.plan?.items.length ?? 0;
    const planIncomplete = planDone < planTotal;
    stageSummary.value = { hasDiffs, planIncomplete, planDone, planTotal };
    diffSummary.value = computeSessionDiffSummary(projected.view.diffs);

    const orderedUsages = [...usageEntries.values()].sort((a, b) =>
      (index.position(null, a.itemKey, a.anchorSeq) ?? 0) - (index.position(null, b.itemKey, b.anchorSeq) ?? 0));
    const tailUsage = orderedUsages.at(-1)?.turnUsage;
    if (tailUsage !== latestUsageToken) {
      latestUsageToken = tailUsage;
      lastUsageModel.value = s.selected?.model ?? null;
    }
    cacheMetrics.value = computeSessionCacheMetrics(orderedUsages);
    contextMetrics.value = computeContextUsage(orderedUsages, false);
  };
  let gates = index.gates;
  scanAllUsages();
  syncStageSummary();
  const stop = index.subscribe(change => {
    if (gates !== index.gates) { gates = index.gates; gateRevision.value++; }
    if (change.kind === "reset") {
      scanAllUsages();
    } else if (change.scope === null) {
      collectUsage(index.read(null, change.key, change.anchorSeq).item, rowKey({ itemKey: change.key, anchorSeq: change.anchorSeq }));
    }
    syncStageSummary();
  });
  cleanup(() => {
    stop();
    projected.dispose();
  });
}, { immediate: true });
const activeContextMetrics = computed<ContextWindowMetrics>(() => {
  const switched = Boolean(s.selected?.model && lastUsageModel.value && s.selected.model !== lastUsageModel.value);
  return switched ? computeContextUsage([], true) : contextMetrics.value;
});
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
const shortcut = computed(() => (isMac.value ? "⌘K" : "Ctrl+K"));
const canOpen = computed(() => !s.listing && !s.submitting && !s.editor && !external.directory && !external.pending);
const ready = computed(() => !!s.history && !!s.selected && s.selected.generation === s.timeline?.displayGeneration);
let commandOrigin: HTMLElement | null = null;
function openCommands(event: Event) {
  if (!canOpen.value || commands.value || document.querySelector('[role="dialog"], .node-popover')) return;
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
  if (!canOpen.value || document.querySelector('[role="dialog"], .node-popover')) return;
  if (key === "b" && geometry.value.dockLeft && (!page.value || geometry.value.dockRight)) {
    event.preventDefault();
    const restore = !folded.value && root.value?.querySelector(".sidebar")?.contains(document.activeElement);
    folded.value = !folded.value;
    autoFoldedLeft.value = false;
    menu.value = "";
    if (restore) void nextTick(() => detail.value?.focus());
  } else if (s.selected && key === "j" && (page.value || ready.value)) {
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
function openEditor(kind: Parameters<Management["edit"]>[0], origin: EventTarget | null, path = "", explicitRow?: SessionRow | null) {
  editorOrigin = origin instanceof HTMLElement ? origin : null;
  editorOrigin?.focus();
  commands.value = false;
  menu.value = "";
  rowMenuId.value = "";
  void props.actions.edit(kind, path, explicitRow);
}
const switcher = ref<InstanceType<typeof NodeSwitcher>>();
const detail = ref<HTMLElement>();
onMounted(() => switcher.value?.focus());
watch(() => s.selected?.sessionId, async id => {
  await nextTick();
  if (id) detail.value?.focus();
  else switcher.value?.focus();
});
type DisplayModeId = (typeof displayModes)[number][0];
const displayIcons: Record<DisplayModeId, WorkbenchIconName> = {
  expanded: "unfold",
  all: "layers",
  compact: "fold",
  zen: "sparkles",
};
const densityOpen = ref(false);
const densityWrap = ref<HTMLElement>();
const densityBtn = ref<HTMLButtonElement>();
const currentModeLabel = computed(() => displayModes.find(([id]) => id === appearance.mode)?.[1] ?? "标准");
function pickDensity(id: DisplayModeId) {
  appearance.selectMode(id);
  densityOpen.value = false;
  void nextTick(() => densityBtn.value?.focus());
}
function closeOutsideDensity(event: PointerEvent) {
  const target = event.target instanceof Element ? event.target : null;
  if (densityOpen.value && (!target || !densityWrap.value?.contains(target))) {
    densityOpen.value = false;
  }
  if (menu.value && (!target || !target.closest(".dir-popover, .directory .more"))) {
    menu.value = "";
  }
  if (rowMenuId.value && (!target || !target.closest(".session-popover, .row-more-btn"))) {
    rowMenuId.value = "";
  }
}
onMounted(() => document.addEventListener("pointerdown", closeOutsideDensity));
onBeforeUnmount(() => document.removeEventListener("pointerdown", closeOutsideDensity));

function back() {
  if (s.editor || s.submitting) return;
  if (densityOpen.value) { densityOpen.value = false; densityBtn.value?.focus(); return; }
  if (rowMenuId.value) { rowMenuId.value = ""; rowMore?.focus(); return; }
  if (menu.value) { menu.value = ""; more?.focus(); return; }
  if (external.directory) return props.actions.external.close();
  if (page.value) {
    if (!stage.value?.escape()) closeStage();
    return;
  }
  if (search.value && !s.selected) { search.value = ""; return; }
  // 空栈下若焦点位于输入框或可编辑区，Esc 仅令当前输入控件失焦而不误退出会话或中断运行回合（WKBN-020）。
  const active = document.activeElement;
  if (active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement || (active instanceof HTMLElement && active.isContentEditable)) {
    active.blur();
    return;
  }
  if (s.selected) props.actions.back();
}
function edit(event: Event, kind: Parameters<Management["edit"]>[0]) {
  openEditor(kind, event.currentTarget);
}
function dotTone(group: string) {
  if (group === "运行中") return "online pulse";
  if (group === "待处理") return "warn pulse";
  return "muted";
}
function rowDotTone(kind: string) {
  if (kind === "running") return "online pulse";
  if (kind === "question") return "question pulse";
  if (kind === "approval") return "warn pulse";
  return "muted";
}
function streamTone(group: string) {
  if (group === "待处理") return "is-attention";
  if (group === "运行中") return "is-running";
  return "";
}
const hasPendingGates = computed(() => {
  void gateRevision.value;
  const gates = s.timeline?.index.gates;
  if (!gates) return (s.selected?.pendingApprovals ?? 0) > 0;
  return gates.pendingApprovals.length + gates.pendingElicitations.length > 0;
});
const chatStatusDot = computed(() => {
  if (!s.selected) return "muted";
  if (props.node.status !== "ready" || (!s.archived && hasPendingGates.value)) return "warn pulse";
  if (!s.archived && s.selected.isRunning) return "online pulse";
  return "muted";
});
</script>

<template>
  <div ref="root" class="workspace" :class="{ reading }" @keydown.esc.stop="!$event.isComposing && back()">
    <WorkbenchLayout modal-stage :review="codeStage" :geometry="geometry" :sidebar="side" :stage="!!page" :list-only="!geometry.dockLeft && !reading"
                     @left="left = $event" @right="codeStage ? (codeRight = $event) : (right = $event)" @dismiss="closeStage">
      <template #rail>
        <div class="brand-anchor" aria-label="Auriga"
             :data-rail-tip="'Auriga · ' + node.label + '（在线）'">
          <HarnessIcon brand :size="18" />
          <span class="brand-online-dot" :class="'status-' + node.status" aria-hidden="true" />
        </div>
        <div class="rail-divider" aria-hidden="true" />
        <div class="rail-group">
          <button class="icon" aria-label="目录"
                  data-rail-tip="目录视图（目录 → 会话）" :data-rail-kbd="modHint + 'B'"
                  :aria-pressed="activeMode === 'tree'" :class="{ 'is-active': side && activeMode === 'tree' }"
                  :disabled="s.submitting || s.listing" @click="selectMode('tree')">
            <WorkbenchIcon name="folders" :size="17" />
          </button>
          <button class="icon" aria-label="会话"
                  :data-rail-tip="railStats.attention > 0 ? '会话视图（' + railStats.attention + ' 个待处理 · 按状态分组）' : '会话视图（按待处理 / 运行中 / 空闲分组）'"
                  :aria-pressed="activeMode === 'priority'" :class="{ 'is-active': side && activeMode === 'priority' }"
                  :disabled="s.submitting || s.listing" @click="selectMode('priority')">
            <WorkbenchIcon name="messages" :size="17" />
            <span v-if="railStats.attention > 0" class="rail-badge" aria-hidden="true">{{ railStats.attention > 99 ? "99+" : railStats.attention }}</span>
            <span v-else-if="railStats.running > 0" class="rail-live-dot" aria-hidden="true" />
          </button>
          <div class="rail-sub-divider" aria-hidden="true" />
          <button class="icon" aria-label="归档"
                  data-rail-tip="归档箱（只读历史快照）"
                  :aria-pressed="activeMode === 'archive'" :class="{ 'is-active': side && activeMode === 'archive' }"
                  :disabled="s.submitting || s.listing" @click="selectMode('archive')">
            <WorkbenchIcon name="archive" :size="16" />
          </button>
        </div>

        <div class="rail-spacer" data-tauri-drag-region aria-hidden="true" />

        <div class="rail-group">
          <button class="icon" :aria-label="'切换主题 · ' + appearance.theme"
                  :data-rail-tip="'切换主题 · ' + themeNames[appearance.theme]"
                  @click="appearance.cycleTheme">
            <WorkbenchIcon :name="themeIcons[appearance.theme]" :size="16" />
          </button>
          <button v-if="node.settings" class="icon" aria-label="设置"
                  data-rail-tip="设置" :data-rail-kbd="modHint + ','"
                  @click="emit('settings', node, $event.currentTarget)">
            <WorkbenchIcon name="settings" :size="16" />
          </button>
        </div>
      </template>

      <template #sidebar>
        <aside>
          <div class="sidebar-head" :class="{ 'is-archived': s.archived || priority }">
            <header class="sidebar-top" data-tauri-drag-region>
              <div class="sidebar-heading" data-tauri-drag-region>
                <span class="sidebar-title" data-tauri-drag-region>{{ activeMode === "archive" ? "归档" : activeMode === "priority" ? "会话" : "目录" }}</span>
                <NodeSwitcher ref="switcher" v-model:open="nodeMenuOpen" :current="node" :nodes="nodes" :remote-error="remoteError"
                              :disabled="s.submitting" @select="emit('selectNode', $event)"
                              @settings="(target, trigger) => emit('settings', target, trigger)" />
              </div>
              <div class="sidebar-actions">
                <button v-if="(priority ? groups.length : directories.length) && !search.trim()" class="icon-btn"
                        :aria-label="allSectionsCollapsed ? '全部展开' : '全部收合'"
                        :title="allSectionsCollapsed ? (priority ? '展开全部分组' : '展开全部目录') : (priority ? '收合全部分组' : '收合全部目录')"
                        @click="toggleAllSections">
                  <WorkbenchIcon :name="allSectionsCollapsed ? 'unfold' : 'fold'" :size="14" />
                </button>
                <button class="icon-btn" aria-label="新建会话" title="新建会话" :disabled="s.listing || s.submitting"
                        @click="edit($event, 'create')"><WorkbenchIcon name="plus" :size="15" /></button>
                <button v-if="geometry.dockLeft" class="icon-btn" aria-label="收起会话栏" title="收起会话栏"
                        @click="folded = true; autoFoldedLeft = false; menu = ''"><WorkbenchIcon name="panel-left" :size="14" /></button>
              </div>
            </header>

            <div class="search-wrap">
              <WorkbenchIcon name="search" :size="13" class="search-icon" />
              <input v-model="search" type="search" :placeholder="s.archived ? '搜索归档…' : '搜索会话…'" aria-label="搜索当前节点"
                     @keydown.esc.stop="!$event.isComposing && (search ? search = '' : back())" />
              <button v-if="search" type="button" class="search-clear" aria-label="清空搜索" title="清空搜索" @click="search = ''"><WorkbenchIcon name="x" :size="12" /></button>
              <button v-else type="button" class="search-kbd" aria-label="命令中心"
                      :title="'打开命令中心 (' + shortcut + ')'" :disabled="!canOpen" @click="openCommands">{{ shortcut }}</button>
            </div>

            <nav v-if="!s.archived && !priority" aria-label="会话筛选" class="views filters">
              <button v-for="item in filters" :key="item" :aria-label="item" :aria-pressed="filter === item" @click="choose(item)">
                <span>{{ item }}</span>
                <span class="status-tab-num" :class="{ 'is-att': item === '待处理' && counts[item] > 0 }" aria-hidden="true">{{ counts[item] }}</span>
              </button>
            </nav>

            <button v-if="(filteredOut || currentStreamFolded) && s.selected" type="button" class="sidebar-locate" @click="locateCurrentSession">
              <WorkbenchIcon name="locate" :size="12.5" />
              <span>定位当前会话</span>
            </button>
          </div>

          <div class="sidebar-list">
            <p v-if="s.warning" class="side-alert" role="alert">{{ s.warning }}</p>
            <p v-if="s.feedback" class="side-status" role="status">{{ s.feedback }}</p>
            <p v-if="s.listing" class="side-empty">正在读取列表…</p>
            <p v-else-if="!groups.length && (search || (!priority && filter !== '全部'))" class="side-empty">没有匹配的会话</p>
            <p v-else-if="!groups.length && !s.warning" class="side-empty">{{ s.archived ? "暂无归档会话" : (priority ? "暂无活跃会话" : "暂无会话") }}</p>

            <div v-if="!priority && groups.length" class="tree-node-head">
              <button type="button" class="tree-node-toggle"
                      aria-label="展开或收合环境树"
                      :aria-expanded="!nodeFolded || !!search.trim()"
                      :disabled="!!search.trim()"
                      @click="nodeFolded = !nodeFolded">
                <WorkbenchIcon :name="(!nodeFolded || !!search.trim()) ? 'chevron-down' : 'chevron-right'" :size="10.5" class="node-chevron" />
                <span class="status-dot small" :class="node.status === 'ready' ? 'online' : 'warn'" aria-hidden="true" />
                <WorkbenchIcon :name="node.local ? 'laptop' : 'server'" :size="12.5" class="node-kind-ico" />
                <span class="node-tree-name">{{ node.label }}</span>
                <span v-if="node.local" class="tree-local-tag">本地</span>
              </button>
              <span v-if="nodeFolded && !search.trim()" class="tree-count" aria-hidden="true">{{ nodeTotalCount }}</span>
              <button v-if="!s.archived" type="button" class="node-plus-btn"
                      aria-label="环境快捷创建" title="在当前节点新建会话"
                      :disabled="s.listing || s.submitting" @click="edit($event, 'create')">
                <WorkbenchIcon name="plus" :size="12.5" />
              </button>
            </div>

            <div v-if="priority || !nodeFolded || !!search.trim()"
                 :class="{ 'tree-node-children': !priority && groups.length }">
              <div v-for="group in groups" :key="group.name" class="group-block" :class="{ 'stream-section': priority }">
                <h3 v-if="priority" class="stream-heading">
                  <button type="button" class="stream-section-head"
                          :aria-expanded="!(streamFolded[group.name] && !search.trim())"
                          :disabled="!!search.trim()"
                          @click="!search.trim() && (streamFolded[group.name] = !streamFolded[group.name])">
                    <span class="stream-head-left">
                      <WorkbenchIcon :name="(streamFolded[group.name] && !search.trim()) ? 'chevron-right' : 'chevron-down'" :size="11" class="stream-chevron" />
                      <span class="status-dot" :class="dotTone(group.name)" aria-hidden="true" />
                      <span>{{ group.label }}</span>
                    </span>
                    <span class="sr-sep"> · </span>
                    <span class="stream-count-pill" :class="streamTone(group.name)">{{ group.total }}</span>
                  </button>
                </h3>
                <div v-else-if="group.name" class="directory" @contextmenu.prevent="!s.archived && optionsFor(group.name, $event)">
                  <button :title="group.name" class="folder" :aria-expanded="!group.folded" :disabled="!!search.trim()"
                          @click="prefs.folded.set(group.name, !group.folded)">
                    <WorkbenchIcon :name="group.folded ? 'chevron-right' : 'chevron-down'" :size="11" class="tree-chevron" />
                    <WorkbenchIcon name="folder" :size="13" class="tree-folder-ico" />
                    <strong>{{ group.label }}</strong>
                  </button>
                  <span v-if="prefs.pinned.has(group.name)" class="pin-mark" aria-hidden="true"><WorkbenchIcon name="pin" :size="10.5" /></span>
                  <span v-if="!s.archived && group.attention > 0" class="tree-attn-badge" aria-hidden="true">{{ group.attention }}</span>
                  <span v-else-if="group.folded" class="tree-count" aria-hidden="true">{{ group.total }}</span>
                  <div class="dir-actions" :class="{ 'is-open': menu === group.name }">
                    <button class="dir-act" :aria-label="'置顶目录 · ' + group.name" :aria-pressed="prefs.pinned.has(group.name)"
                            @click="prefs.pinned.set(group.name, !prefs.pinned.has(group.name))"><WorkbenchIcon name="pin" :size="12.5" /></button>
                    <button v-if="!s.archived" class="dir-act" :aria-label="'在此新建会话 · ' + group.name" :disabled="s.submitting || external.pending"
                            @click="openEditor('create', $event.currentTarget, group.name)"><WorkbenchIcon name="plus" :size="12.5" /></button>
                    <button v-if="!s.archived" class="dir-act more" :aria-label="'目录更多 · ' + group.name" :aria-expanded="menu === group.name"
                            :disabled="s.submitting || external.pending" @click="optionsFor(group.name, $event)"><WorkbenchIcon name="more" :size="13" /></button>
                  </div>
                </div>
                <div v-if="!priority && menu === group.name && group.name && !s.archived" class="dir-popover" role="menu">
                  <button type="button" class="pop-item" @mousedown.prevent
                          @click="prefs.pinned.set(group.name, !prefs.pinned.has(group.name)); menu = ''">
                    <WorkbenchIcon name="pin" :size="12" />
                    <span>{{ prefs.pinned.has(group.name) ? "取消置顶此目录" : "置顶此目录" }}</span>
                  </button>
                  <button type="button" class="pop-item" @mousedown.prevent
                          @click="openEditor('create', more ?? null, group.name)">
                    <WorkbenchIcon name="plus" :size="12" />
                    <span>在此目录新建会话</span>
                  </button>
                  <div class="pop-sep" aria-hidden="true" />
                  <button type="button" class="pop-item import" @mousedown.prevent @click="browse(group.name)">
                    <WorkbenchIcon name="folder" :size="12" />
                    <span>浏览 / 导入外部会话…</span>
                  </button>
                </div>

                <div v-if="!(priority && streamFolded[group.name] && !search.trim()) && (group.visible.length || (!priority && group.name && !group.folded && !search.trim() && group.total > 3))"
                     class="group-children"
                     :class="[
                       priority ? 'is-stream-children ' + streamTone(group.name) : (group.name ? 'is-tree-children' : ''),
                     ]">
                  <div v-for="row in group.visible" :key="row.sessionId" class="tree-leaf"
                       :class="{ 'menu-open': rowMenuId === row.sessionId, 'stream-session': priority }"
                       :data-session-tip="sessionTipFor(row)"
                       @contextmenu.prevent="openRowMenu(row, $event)">
                    <button class="row"
                            :class="{ 'is-live': !s.archived && row.activity.group !== '空闲' }"
                            :aria-label="row.title || '未命名会话'"
                            :aria-current="s.selected?.sessionId === row.sessionId" :disabled="s.submitting" @click="select(row.sessionId)">
                      <span class="leaf-r1">
                        <span class="leaf-dot-slot" aria-hidden="true">
                          <span v-if="!s.archived && row.activity.group !== '空闲'" class="status-dot small" :class="rowDotTone(row.activity.kind)" />
                          <span v-else class="leaf-dot-idle" />
                        </span>
                        <HarnessIcon v-if="row.harnessId" :harness="row.harnessId" :size="13" class="leaf-harness" />
                        <WorkbenchIcon v-else name="bot" :size="13" class="leaf-harness" />
                        <span class="row-title">{{ row.title || "未命名会话" }}</span>
                      </span>
                      <span class="leaf-r2">
                        <span v-if="priority" class="s-stream-location" :title="row.workspacePath || undefined">
                          {{ labels.get(row.workspacePath ?? "") || "未指定目录" }}
                        </span>
                        <span v-else class="leaf-branch" :class="{ 'is-empty': !row.gitBranch }"
                              :title="row.gitBranch ? ('分支：' + row.gitBranch + (row.isWorktree ? '（独立工作树）' : '')) : '非 Git 目录'">
                          <span class="branch-ico-slot" aria-hidden="true">
                            <WorkbenchIcon :name="row.gitBranch && row.isWorktree ? 'git-fork' : 'git-branch'" :size="12" class="branch-ico" />
                          </span>
                          <span class="branch-name mono">{{ row.gitBranch || "—" }}</span>
                          <span v-if="s.archived && row.isWorktree && row.worktreeCleaned" class="wt-cleaned">· 已清理</span>
                        </span>
                        <span v-if="!s.archived && (row.badgeText || (priority && row.timeText))" class="session-meta-tail">
                          <small v-if="row.badgeText" class="row-badge"
                                 :class="{
                                   'is-running': row.activity.group === '运行中',
                                   'is-attention': row.activity.group === '待处理',
                                   'is-quiet': row.activity.group === '空闲',
                                 }">{{ row.badgeText }}</small>
                          <span v-if="priority && row.timeText" class="s-time mono">{{ row.timeText }}</span>
                        </span>
                      </span>
                    </button>

                    <button type="button" class="row-more-btn"
                            aria-label="会话行快捷菜单"
                            :aria-expanded="rowMenuId === row.sessionId"
                            :disabled="s.submitting"
                            @click.stop="openRowMenu(row, $event)">
                      <WorkbenchIcon name="more" :size="12.5" />
                    </button>

                    <div v-if="rowMenuId === row.sessionId" class="session-popover" :class="{ 'is-up': rowMenuUp }" role="menu">
                      <template v-if="!s.archived">
                        <button type="button" class="pop-item" :disabled="actions.turn?.state.reverting"
                                @click="openEditor('rename', rowMore ?? null, '', row)">
                          <WorkbenchIcon name="edit" :size="12" /><span>重命名</span>
                        </button>
                        <button type="button" class="pop-item"
                                :disabled="!canFork(row, false) || !!external.directory || !!actions.turn?.state.reverting"
                                @click="openEditor('fork', rowMore ?? null, '', row)">
                          <WorkbenchIcon name="git-fork" :size="12" /><span>Fork</span>
                        </button>
                        <button type="button" class="pop-item" :disabled="actions.turn?.state.reverting"
                                @click="openEditor('archive', rowMore ?? null, '', row)">
                          <WorkbenchIcon name="archive" :size="12" /><span>归档</span>
                        </button>
                      </template>
                      <button v-else type="button" class="pop-item"
                              @click="openEditor('restore', rowMore ?? null, '', row)">
                        <WorkbenchIcon name="rotate-ccw" :size="12" /><span>恢复会话</span>
                      </button>
                      <div class="pop-sep" aria-hidden="true" />
                      <button type="button" class="pop-item is-danger" :disabled="actions.turn?.state.reverting"
                              @click="openEditor('delete', rowMore ?? null, '', row)">
                        <WorkbenchIcon name="trash" :size="12" /><span>彻底删除</span>
                      </button>
                    </div>
                  </div>

                  <button v-if="!priority && group.name && !group.folded && !search.trim() && group.total > 3" class="disclosure more-rows"
                          :aria-expanded="group.expanded" @click="prefs.expanded.set(group.name, !group.expanded)">
                    {{ group.expanded ? "收起" : "再显示 " + (group.total - 3) + " 条" }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </aside>
      </template>

      <section ref="detail" tabindex="-1" class="chat-pane" aria-label="会话详情">
        <ExternalBrowser v-if="external.directory" :actions="actions.external" />
        <template v-else-if="s.selected">
          <header ref="chatHeader" class="chat-header" :class="{ 'is-sidebar-closed': !side }" data-tauri-drag-region>
            <button v-if="geometry.dockLeft" type="button" class="skip-back-btn" aria-label="返回列表"
                    :disabled="s.submitting" @click="actions.back">返回列表</button>
            <div class="chat-header-left" data-tauri-drag-region>
              <button v-if="!geometry.dockLeft" type="button" class="icon-btn" aria-label="返回列表" title="返回会话列表"
                      :disabled="s.submitting" @click="actions.back"><WorkbenchIcon name="arrow-left" :size="15" /></button>
              <button v-else-if="!side" type="button" class="icon-btn" aria-label="展开会话栏" title="展开会话列表"
                      @click="folded = false; autoFoldedLeft = false"><WorkbenchIcon name="panel-left" :size="15" /></button>
              <div class="chat-title-col" data-tauri-drag-region>
                <span class="status-dot" :class="chatStatusDot" aria-hidden="true" />
                <HarnessIcon v-if="s.selected.harnessId" :harness="s.selected.harnessId" :size="16" />
                <WorkbenchIcon v-else name="bot" :size="16" />
                <div class="chat-title-line" data-tauri-drag-region>
                  <strong class="chat-title" :title="s.selected.title || '未命名会话'" data-tauri-drag-region>{{ s.selected.title || "未命名会话" }}</strong>
                  <span v-if="s.archived" class="archive-readonly-pill">
                    <WorkbenchIcon name="archive" :size="11" /><span>已归档（只读）</span>
                  </span>
                </div>
                <div class="chat-meta-line">
                  <SessionContext :key="JSON.stringify([s.selected.sessionId, s.selected.generation])" :row="s.selected"
                                  :driver-names="node.driverNames"
                                  :node-label="node.label" :node-status="node.status === 'ready' ? '在线' : '连接异常'"
                                  :node-offline="node.status !== 'ready'" :local-node="node.local"
                                  :diff-summary="diffSummary" :show-inline-diff="!page"
                                  :cache-metrics="cacheMetrics" :forkable="forkable"
                                  :sync-mode="s.timeline?.mode"
                                  :can-toggle-follow="!s.archived && !!s.history && !!s.timeline && ['snapshot', 'following'].includes(s.timeline.mode)"
                                  :can-reload="!!s.timeline"
                                  :sync-disabled="!!actions.turn?.state.reverting"
                                  @toggle-follow="actions.toggle"
                                  @reload="actions.reload"
                                  @fork="openEditor('fork', $event ?? null)" />
                  <span v-if="!s.archived && s.timeline" class="chat-resume-hint"
                        :title="s.selected.supportsNativeResume ? '工具声明支持原生恢复，能否续聊以实际发送结果为准' : '恢复能力未知，临时会话回收或退出后可能需新建'">
                    {{ s.selected.supportsNativeResume ? "支持原生续聊" : "原生上下文可能无法恢复" }}
                    <span class="sr-only">{{ s.selected.supportsNativeResume ? " · 工具声明支持原生恢复" : " · 恢复能力未知" }}</span>
                  </span>
                </div>
              </div>
            </div>

            <div class="chat-header-right">
              <div v-if="cacheMetrics" class="chat-cache-wrap"
                   @mouseenter="cacheTipOpen = true" @mouseleave="cacheTipOpen = false"
                   @focusin="cacheTipOpen = true" @focusout="cacheTipOpen = false">
                <button type="button" class="chat-cache-pill"
                        :class="{ 'is-healthy': cacheMetrics.isHealthy, 'is-warming': cacheMetrics.warmingOnly }"
                        :aria-label="'Prompt 缓存命中率 ' + cacheMetrics.continuousHitRate + '%'">
                  <WorkbenchIcon name="zap" :size="11" class="cache-ico" />
                  <span class="cache-label">缓存命中</span>
                  <span class="cache-rate mono">{{ cacheMetrics.continuousHitRate }}%</span>
                </button>
                <div v-if="cacheTipOpen" class="chat-metric-tip" role="tooltip">
                  <div class="metric-tip-head">
                    <span class="metric-tip-title">{{ cacheMetrics.warmingOnly ? "最近一轮命中率（预热）" : "连续对话命中率" }}<span class="sr-only"> · Prompt 缓存命中率</span></span>
                    <span class="metric-tip-rate mono" :class="{ 'is-ok': cacheMetrics.isHealthy }">{{ cacheMetrics.continuousHitRate }}%</span>
                  </div>
                  <dl class="metric-tip-dl">
                    <template v-if="!cacheMetrics.warmingOnly">
                      <dt>统计轮次</dt>
                      <dd>{{ cacheMetrics.continuousTurnCount }} 轮</dd>
                    </template>
                    <dt>会话累计复用</dt>
                    <dd class="mono">{{ formatTokenExact(cacheMetrics.totalReusedTokens) }} tok</dd>
                    <template v-if="!cacheMetrics.warmingOnly">
                      <dt>最近一轮命中率</dt>
                      <dd class="mono">{{ cacheMetrics.latestHitRate }}%</dd>
                    </template>
                    <dt>最近一轮复用 / 输入</dt>
                    <dd class="mono">{{ formatTokenShort(cacheMetrics.latestCached) }} / {{ formatTokenShort(cacheMetrics.latestInput) }} tok</dd>
                  </dl>
                  <p class="metric-tip-note">{{ cacheMetrics.note }}</p>
                </div>
              </div>

              <div ref="densityWrap" class="chat-density-wrap">
                <button ref="densityBtn" type="button" class="chat-density-btn" :class="{ open: densityOpen }"
                        :aria-label="'显示模式：' + currentModeLabel" :title="'执行过程显示模式：' + currentModeLabel"
                        aria-haspopup="menu" :aria-expanded="densityOpen" @click="densityOpen = !densityOpen">
                  <WorkbenchIcon :name="displayIcons[appearance.mode]" :size="13" />
                  <span class="chat-density-label">{{ currentModeLabel }}</span>
                  <WorkbenchIcon name="chevron-down" :size="11" />
                </button>
                <div v-if="densityOpen" class="chat-density-menu" role="menu" aria-label="执行过程显示模式">
                  <button v-for="[id, label] of displayModes" :key="id" type="button" role="menuitemradio"
                          class="density-item" :class="{ active: appearance.mode === id }"
                          :title="modeMeta[id].label + '：' + modeMeta[id].desc"
                          :aria-checked="appearance.mode === id" @click="pickDensity(id)">
                    <WorkbenchIcon :name="displayIcons[id]" :size="13" />
                    <span>{{ label }}</span>
                  </button>
                </div>
              </div>

              <button v-if="width < 640" ref="stageToggle" type="button" class="icon-btn" aria-label="打开协作区" @click="showStage('任务', $event.currentTarget)">
                <WorkbenchIcon name="panel-right" :size="14" />
              </button>
              <button v-else ref="stageToggle" type="button" class="icon-btn" :class="{ 'is-open': !!page }"
                      :aria-label="page ? '关闭协作区' : '打开协作区'"
                      :title="(page ? '收起' : '展开') + '右侧面板（' + modHint + 'J）'"
                      :disabled="!s.history"
                      @click="page ? closeStage() : showStage('任务', $event.currentTarget)">
                <WorkbenchIcon name="panel-right" :size="14" />
              </button>
            </div>
          </header>

          <p v-if="s.warning" class="detail-warning banner-alert" role="alert">{{ s.warning }}</p>
          <template v-if="s.timeline">
            <div v-if="s.readError" class="banner-alert is-action-banner" role="alert">
              <span>历史读取失败或版本已变化，请重新读取。</span>
              <button type="button" class="banner-reload-btn" :disabled="actions.turn?.state.reverting" @click="actions.reload">
                <WorkbenchIcon name="refresh" :size="11.5" /><span>重新读取</span>
              </button>
            </div>
            <div v-else-if="!s.history?.hasWriteGap && (s.timeline.mode === 'gap' || s.timeline.mode === 'interrupted')" class="banner-alert is-action-banner" role="alert">
              <span>{{ s.timeline.recoveryNotice || "时间线同步中断，内容可能不完整，请重新读取。" }}</span>
              <button type="button" class="banner-reload-btn" :disabled="actions.turn?.state.reverting" @click="actions.reload">
                <WorkbenchIcon name="refresh" :size="11.5" /><span>重新读取</span>
              </button>
            </div>
            <p v-else-if="s.timeline.mode === 'recovering' && s.timeline.recoveryBatches" class="banner-alert" role="status">
              正在补齐历史，已读取 {{ s.timeline.recoveryBatches * 3 }} 页，尚未恢复订阅。
            </p>
            <p v-else-if="s.history?.hasWriteGap" class="banner-alert" role="alert">历史存在写入缺口，部分内容可能缺失，已暂停同步。</p>
            <p v-if="actions.turn && s.selected.isRunning && s.selected.idleSecs != null" class="idle" role="status">
              <span class="idle-left"><WorkbenchIcon name="clock" :size="13" /><span>已 {{ s.selected.idleSecs }} 秒无响应</span></span>
              <button type="button" :disabled="!actions.turn.canInterrupt()" @click="actions.turn.submit(true)">中断本轮</button>
            </p>
            <TimelineReader :positions="positions" :open-card="openCard" :read-tool="actions.review.toolOutput" :detail="actions.review.detail" :can-locate="canLocate" @locate="locate" :turn="actions.turn" :revision-block="revisionBlock" :model="s.selected.model"
                            :session-running="s.selected.isRunning"
                            :forkable="forkable && !!s.selected.supportsFork" @fork="openEditor('fork', $event)" :key="s.selected.sessionId" :timeline="s.timeline" :approvals="actions.approvals"
                            @inspect="(key, origin) => showStage('消息数据', origin, key)" @earlier="actions.read(s.selected, true)" />
            <ComposerDock v-if="actions.turn" :key="'input-' + s.selected.sessionId" :turn="actions.turn" @locate="locate"
                          :plan="ready ? stageView?.currentPlan ?? null : null" :plan-key="stageView?.currentPlanKey ?? null"
                          :plan-done="stageSummary.planDone"
                          :forkable="forkable" @fork="openEditor('fork', $event)"
                          :context-usage="activeContextMetrics"
                          :ready="ready && ['snapshot', 'following'].includes(s.timeline.mode)" />
            <div v-else-if="s.archived" class="archived-dock-wrap">
              <div class="composer-archived-guard">
                <div class="composer-archived-info">
                  <WorkbenchIcon name="lock" :size="14" />
                  <span>会话已归档（只读）</span>
                </div>
                <button type="button" class="btn-primary archived-restore-btn" @click="edit($event, 'restore')">
                  <WorkbenchIcon name="rotate-ccw" :size="12" />
                  <span>恢复会话</span>
                </button>
              </div>
            </div>
          </template>
        </template>
        <template v-else>
          <header ref="chatHeader" class="chat-header is-empty-header" :class="{ 'is-sidebar-closed': !side }" data-tauri-drag-region>
            <div class="chat-header-left" data-tauri-drag-region>
              <button v-if="!side && geometry.dockLeft" type="button" class="icon-btn" aria-label="展开会话栏" title="展开会话列表"
                      @click="folded = false; autoFoldedLeft = false"><WorkbenchIcon name="panel-left" :size="15" /></button>
              <span class="empty-header-node" data-tauri-drag-region>
                <span class="status-dot small" :class="node.status === 'ready' ? 'online' : 'warn'" aria-hidden="true" />
                <span data-tauri-drag-region>{{ node.label }} · 工作台就绪</span>
              </span>
            </div>
            <div class="chat-header-right">
              <div ref="densityWrap" class="chat-density-wrap">
                <button ref="densityBtn" type="button" class="chat-density-btn" :class="{ open: densityOpen }"
                        :aria-label="'显示模式：' + currentModeLabel" :title="'执行过程显示模式：' + currentModeLabel"
                        aria-haspopup="menu" :aria-expanded="densityOpen" @click="densityOpen = !densityOpen">
                  <WorkbenchIcon :name="displayIcons[appearance.mode]" :size="13" />
                  <span class="chat-density-label">{{ currentModeLabel }}</span>
                  <WorkbenchIcon name="chevron-down" :size="11" />
                </button>
                <div v-if="densityOpen" class="chat-density-menu" role="menu" aria-label="执行过程显示模式">
                  <button v-for="[id, label] of displayModes" :key="id" type="button" role="menuitemradio"
                          class="density-item" :class="{ active: appearance.mode === id }"
                          :title="modeMeta[id].label + '：' + modeMeta[id].desc"
                          :aria-checked="appearance.mode === id" @click="pickDensity(id)">
                    <WorkbenchIcon :name="displayIcons[id]" :size="13" />
                    <span>{{ label }}</span>
                  </button>
                </div>
              </div>
            </div>
          </header>
          <div class="empty">
            <div class="empty-glyph" aria-hidden="true"><HarnessIcon brand :size="26" /></div>
            <div class="empty-title">选择会话查看历史快照</div>
            <div class="empty-hint">可从左侧选择工作区会话，或按 {{ shortcut }} 打开命令中心</div>
          </div>
        </template>
      </section>

      <template #stage>
        <SessionStage v-if="page && ready && s.timeline && s.selected" :card="card" ref="stage"
                      :key="JSON.stringify([page, inspectKey, targetPath, navigation])"
                      :target="targetPath" :blocked="reviewBlock" @review="startReview"
                      :session="s.selected.sessionId" :harness="s.selected.harnessId" :actions="actions"
                      @cited="cited" @code-stage-change="onCodeStageChange"
                      :page="page" :inspect="inspectKey" :timeline="s.timeline" @close="closeStage"
                      @select="card = undefined; targetPath = undefined; page = $event" />
        <div v-else-if="page" ref="standbyPanel" class="stage-standby-panel" tabindex="-1">
          <div class="stage-standby-chrome">
            <header class="stage-top" data-tauri-drag-region>
              <strong class="stage-standby-title" data-tauri-drag-region>{{ page }}</strong>
              <div class="stage-standby-actions">
                <nav class="stage-standby-tabs" aria-label="切换右侧面板">
                  <button v-for="tab in pages" :key="tab.name" type="button"
                          class="stage-standby-tab" :aria-pressed="page === tab.name"
                          @click="page = tab.name">
                    <span>{{ tab.name }}</span>
                  </button>
                  <button type="button" class="icon-btn stage-standby-close" aria-label="关闭协作区" title="关闭协作区" @click="closeStage">
                    <WorkbenchIcon name="x" :size="14" />
                  </button>
                </nav>
              </div>
            </header>
          </div>
          <div class="stage-standby-body">
            <div class="stage-standby-card">
              <WorkbenchIcon :name="page === '文件' ? 'folder' : page === '子代理' ? 'bot' : 'list-checks'" :size="20" class="standby-card-ico" />
              <span class="standby-card-title">{{ !s.selected ? "尚未选择会话" : (s.reading ? "正在读取会话记录…" : "会话历史暂不可用") }}</span>
              <span class="standby-card-hint">{{ !s.selected ? "请先从左侧选择或新建一个会话，即可在此查看工作区文件、任务进度与子代理。" : (s.reading ? "历史快照加载完成后将自动同步显示。" : "请在中间对话区点击重新读取后再试。") }}</span>
            </div>
          </div>
        </div>
      </template>

      <template #right>
        <div ref="stageNavigation" class="rail-group">
          <button v-for="tab in pages" :key="tab.name" class="icon" :aria-label="tab.name"
                  :data-rail-tip="tab.name === '子代理' && s.history
                    ? (agentSummary.running > 0 ? '子代理（' + agentSummary.running + ' 个运行中，共 ' + agentSummary.total + ' 个）' : '子代理（共 ' + agentSummary.total + ' 个）')
                    : (tab.name === '任务' && s.history && stageSummary.planTotal > 0
                      ? '任务（' + stageSummary.planDone + '/' + stageSummary.planTotal + '）'
                      : tab.name)"
                  :data-rail-kbd="tab.name === '文件' ? modHint + 'J' : undefined"
                  :aria-pressed="page === tab.name" :disabled="s.submitting"
                  @click="page === tab.name && !(tab.name === '文件' && card?.kind === 'file') ? closeStage() : showStage(tab.name, $event.currentTarget)">
            <WorkbenchIcon :name="tab.icon" :size="16" />
            <span v-if="s.history && tab.name === '文件' && node.status === 'ready' && stageSummary.hasDiffs" class="rail-live-dot is-amber" aria-hidden="true" />
            <span v-else-if="s.history && tab.name === '任务' && stageSummary.planIncomplete" class="rail-live-dot" aria-hidden="true" />
            <span v-else-if="s.history && tab.name === '子代理' && agentSummary.running > 0" class="rail-run-badge" aria-hidden="true">{{ agentSummary.running }}</span>
            <span v-else-if="s.history && tab.name === '子代理' && agentSummary.total > 0" class="rail-run-badge muted" aria-hidden="true">{{ agentSummary.total }}</span>
          </button>
        </div>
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
aside,
section {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow-wrap: anywhere;
}

aside {
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border-hairline);
  overflow: hidden;
}

section.chat-pane {
  background: var(--bg-canvas);
  outline: none;
  overflow: hidden;
  container-type: inline-size;
  container-name: conversation;
}

/* ==================== 侧栏头部与搜索筛选区（对齐原型极简三行架构） ==================== */
.sidebar-head {
  position: relative;
  z-index: var(--level-popover);
  padding: 10px 10px 0;
  display: flex;
  flex-direction: column;
  gap: 7px;
  flex-shrink: 0;
}
.sidebar-head.is-archived {
  padding-bottom: 8px;
  border-bottom: 1px solid var(--border-hairline);
}

.sidebar-top {
  position: relative;
  z-index: var(--level-popover);
  min-height: 26px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
}

.sidebar-heading {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  flex: 1;
}

.sidebar-title {
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
  white-space: nowrap;
  flex-shrink: 0;
}

.sidebar-actions {
  display: flex;
  align-items: center;
  gap: 1px;
  flex-shrink: 0;
}

.sidebar-actions .icon-btn {
  width: 24px;
  height: 24px;
  border-radius: 6px;
}

.sidebar-actions .icon-btn svg {
  width: 14px;
  height: 14px;
}

.search-wrap {
  position: relative;
  display: flex;
  align-items: center;
}

.search-icon {
  position: absolute;
  left: 9px;
  width: 13px;
  height: 13px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-wrap input {
  width: 100%;
  height: 29px;
  padding: 0 54px 0 28px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid transparent;
  color: var(--text-primary);
  font-size: 11.5px;
  outline: none;
  transition: border-color 130ms ease, background 130ms ease, box-shadow 130ms ease;
}
.search-wrap input::-webkit-search-cancel-button {
  -webkit-appearance: none;
  display: none;
}
.search-wrap input::placeholder {
  color: var(--text-muted);
}
.search-wrap input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
  background: var(--bg-input);
}

.search-kbd {
  position: absolute;
  right: 3px;
  min-width: 34px;
  height: 23px;
  padding: 0 6px;
  border-radius: 5px;
  font-family: var(--font-mono);
  font-size: 10.5px;
  color: var(--text-muted);
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.search-kbd.is-hint {
  pointer-events: none;
  opacity: 0.78;
}

.search-clear {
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
.search-clear svg {
  width: 12px;
  height: 12px;
}

.filters {
  width: 100%;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  padding: 0 2px;
  border-bottom: 1px solid var(--border-hairline);
}
.filters button {
  height: 100%;
  padding: 0 2px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-muted);
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 3.5px;
  white-space: nowrap;
  transition: color var(--duration-fast) ease;
}
.filters button[aria-pressed="true"] {
  color: var(--text-primary);
  font-weight: 650;
}
.filters button[aria-pressed="true"]::after {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  bottom: -1px;
  height: 2px;
  border-radius: 2px;
  background: var(--accent);
}

.status-tab-num {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}
.status-tab-num.is-att {
  padding: 0 5px;
  height: 16px;
  border-radius: 999px;
  background: var(--amber-soft);
  color: var(--amber-text);
  font-weight: 700;
  display: inline-flex;
  align-items: center;
}

.sidebar-locate {
  width: 100%;
  height: 26px;
  margin-bottom: 6px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease;
}

/* ==================== 侧栏会话滚动列表（树状垂直引导线与双行叶子） ==================== */
.sidebar-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 8px 8px 16px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.side-alert,
.side-status,
.side-empty {
  margin: 4px 2px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
}
.side-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.side-status {
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}
.side-empty {
  color: var(--text-muted);
  text-align: center;
  padding: 28px 12px;
}

.disclosure {
  display: inline-flex;
  align-items: center;
  height: 24px;
  padding: 0 7px;
  border-radius: 5px;
  font-size: 11px;
  color: var(--text-muted);
  align-self: flex-start;
}
.more-rows {
  margin: 1px 0 2px 4px;
}

.group-block {
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.group-block + .group-block {
  margin-top: 3px;
}

/* 第一级环境节点树头（对齐原型 .tree-node-head「节点 → 目录 → 会话」三级树） */
.tree-node-head {
  height: 27px;
  padding: 0 4px 0 2px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  gap: 4px;
  color: var(--text-secondary);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.tree-node-toggle {
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0 3px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  gap: 5.5px;
  text-align: left;
  color: inherit;
}

.node-chevron {
  color: var(--text-muted);
  opacity: 0.72;
  flex-shrink: 0;
}

.node-kind-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}

.node-tree-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.01em;
  color: var(--text-secondary);
}

.tree-local-tag {
  flex-shrink: 0;
  height: 16px;
  padding: 0 5px;
  border-radius: 4px;
  font-size: 10px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
}

.node-plus-btn {
  width: 22px;
  height: 22px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  color: var(--text-muted);
  opacity: 0;
  transition: opacity var(--duration-fast) ease, background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.tree-node-head:focus-within .node-plus-btn {
  opacity: 1;
}

.tree-node-children {
  margin-left: 7px;
  padding-left: 6px;
  border-left: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 2px;
}

/* 状态优先级分组头（Mode 2 会话 · 对齐原型 .stream-section / .stream-section-head） */
.group-block.stream-section {
  gap: 3px;
  margin-bottom: 6px;
}
.group-block.stream-section + .group-block.stream-section {
  margin-top: 0;
}
.stream-heading {
  margin: 0;
  font-size: inherit;
}
.stream-section-head {
  width: 100%;
  padding: 5px 9px 5px 6px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
  font-weight: 650;
  color: var(--text-secondary);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.stream-section-head:disabled {
  opacity: 1;
  cursor: default;
}
.stream-chevron {
  color: var(--text-muted);
  opacity: 0.76;
  flex-shrink: 0;
}
.stream-head-left {
  display: inline-flex;
  align-items: center;
  gap: 5.5px;
}
.sr-sep {
  font-size: 0;
  width: 0;
  overflow: hidden;
}
.stream-count-pill {
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  padding: 0 6px;
  height: 18px;
  border-radius: 999px;
  background: var(--bg-surface);
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
}
.stream-count-pill.is-attention {
  background: var(--amber-soft);
  color: var(--amber-text);
  font-weight: 700;
}
.stream-count-pill.is-running {
  background: var(--emerald-soft);
  color: var(--emerald-text);
  font-weight: 700;
}

/* 目录行（Mode 1 目录 / Mode 3 归档） */
.directory {
  position: relative;
  height: 28px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 5px;
  border-radius: 6px;
  color: var(--text-secondary);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.folder {
  flex: 1;
  min-width: 0;
  height: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 0 2px;
  border-radius: 5px;
  text-align: left;
  color: inherit;
}
.folder .tree-chevron {
  width: 11.5px;
  height: 11.5px;
  color: var(--text-muted);
  opacity: 0.72;
  flex-shrink: 0;
}
.folder .tree-folder-ico {
  width: 13px;
  height: 13px;
  color: var(--text-secondary);
  opacity: 0.85;
  flex-shrink: 0;
}
.folder strong {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  font-weight: 560;
  color: var(--text-primary);
}

.pin-mark {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}
.pin-mark svg {
  width: 10.5px;
  height: 10.5px;
}

.tree-attn-badge {
  flex-shrink: 0;
  min-width: 18px;
  height: 17px;
  padding: 0 5px;
  border-radius: 999px;
  font: 700 10.5px/15px var(--font-mono);
  text-align: center;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.tree-count {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
  padding-right: 2px;
}

.dir-actions {
  position: absolute;
  right: 3px;
  top: 50%;
  transform: translateY(-50%);
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding-left: 14px;
  background: var(--dir-actions-bg);
  opacity: 0;
  transition: opacity 110ms ease;
}
.directory:focus-within .dir-actions,
.dir-actions.is-open {
  opacity: 1;
  background: var(--dir-actions-hover-bg);
}
@media (hover: none) {
  .dir-actions {
    opacity: 1;
    position: static;
    transform: none;
    padding-left: 0;
    background: transparent;
  }
  .node-plus-btn,
  .row-more-btn {
    opacity: 1;
  }
  .tree-leaf .leaf-r2 {
    padding-right: 28px;
  }
}

.dir-act {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  font-size: 11px;
  color: var(--text-secondary);
}
.dir-act svg {
  width: 12.5px;
  height: 12.5px;
}
.dir-act[aria-pressed="true"],
.dir-act[aria-expanded="true"] {
  color: var(--accent-text);
  background: var(--accent-soft);
}

/* 目录与会话结构化弹出菜单 */
.dir-popover,
.session-popover {
  padding: 4px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-popover);
  display: flex;
  flex-direction: column;
  gap: 1px;
  z-index: var(--level-popover);
}

.dir-popover {
  margin: 2px 2px 5px 14px;
}

.session-popover {
  position: absolute;
  top: calc(100% + 2px);
  right: 2px;
  min-width: 136px;
  max-width: calc(100% - 4px);
}
.session-popover.is-up {
  top: auto;
  bottom: calc(100% + 2px);
}

.pop-item {
  width: 100%;
  min-height: 27px;
  padding: 4px 8px;
  border-radius: 5px;
  text-align: left;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-primary);
  background: transparent;
  display: flex;
  align-items: center;
  gap: 7px;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}
.pop-item.is-danger {
  color: var(--danger-text);
}

.pop-sep {
  height: 1px;
  margin: 3px 4px;
  background: var(--border-hairline);
}

/* 层级垂直引导线容器 */
.group-children {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.group-children.is-tree-children {
  margin: 1px 0 5px 16px;
  padding-left: 8px;
  border-left: 1px solid var(--border-hairline);
}
.group-children.is-stream-children {
  margin: 1px 0 6px 11px;
  padding-left: 8px;
  border-left: 1px solid var(--border-hairline);
}
.group-children.is-stream-children.is-attention {
  border-left-color: var(--amber-border);
}
.group-children.is-stream-children.is-running {
  border-left-color: var(--emerald-border);
}

/* 双行会话叶子外层与行级更多操作按钮（对齐原型 .tree-leaf） */
.tree-leaf {
  position: relative;
  display: flex;
  align-items: stretch;
}

.row {
  width: 100%;
  padding: 5px 7px;
  border-radius: 6px;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 2px;
  text-align: left;
  position: relative;
  transition: background 110ms ease;
}
.tree-leaf.menu-open .row:not([aria-current="true"]) {
  background: var(--bg-surface-hover);
}
.row[aria-current="true"] {
  background: var(--accent-soft);
}
.row[aria-current="true"]::before {
  content: "";
  position: absolute;
  left: -9px;
  top: 7px;
  bottom: 7px;
  width: 2px;
  border-radius: 2px;
  background: var(--accent);
}
.group-children:not(.is-tree-children):not(.is-stream-children) .row[aria-current="true"]::before {
  left: 1px;
}

.row-more-btn {
  position: absolute;
  right: 4px;
  bottom: 4px;
  width: 24px;
  height: 20px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  opacity: 0;
  transition: opacity 110ms ease, background 110ms ease, color 110ms ease;
}
.tree-leaf:focus-within .row-more-btn,
.tree-leaf.menu-open .row-more-btn {
  opacity: 1;
}
.row-more-btn[aria-expanded="true"] {
  background: var(--bg-surface-active);
  border-color: var(--border-strong);
  color: var(--text-primary);
}
.tree-leaf:focus-within .leaf-r2,
.tree-leaf.menu-open .leaf-r2 {
  padding-right: 28px;
}

.leaf-r1 {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.leaf-dot-slot {
  width: 7px;
  height: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.leaf-dot-idle {
  width: 4.5px;
  height: 4.5px;
  border-radius: 50%;
  background: var(--text-muted);
  opacity: 0.38;
}

.leaf-harness {
  color: var(--text-secondary);
  flex-shrink: 0;
}

.row-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.32;
  color: var(--text-secondary);
}
.row.is-live .row-title,
.row:hover:not(:disabled) .row-title {
  color: var(--text-primary);
  font-weight: 530;
}
.row[aria-current="true"] .row-title {
  color: var(--text-primary);
  font-weight: 600;
}

/* 第二行从驱动图标列起对齐，固定保留两行节奏 */
.leaf-r2 {
  padding-left: 13px;
  min-height: 18px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}
.stream-session .leaf-r2 {
  gap: 4px;
}

.leaf-branch,
.s-stream-location {
  flex: 1;
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-muted);
}

.leaf-branch.is-empty {
  opacity: 0.72;
}

.s-stream-location {
  display: block;
}

.row[aria-current="true"] .leaf-branch,
.row[aria-current="true"] .s-stream-location {
  color: var(--text-secondary);
}
.row[aria-current="true"] .leaf-branch.is-empty {
  opacity: 0.85;
}

.session-meta-tail {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.s-time {
  font-size: 11px;
  color: var(--text-muted);
  flex-shrink: 0;
}

.branch-ico-slot {
  display: inline-flex;
  flex: 0 0 13px;
  align-items: center;
  justify-content: center;
}

.branch-ico {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
  color: currentColor;
  opacity: 0.85;
}

.branch-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
}

.wt-cleaned {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.row-badge {
  flex-shrink: 0;
  padding: 1px 5px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 500;
  line-height: 1.3;
  white-space: nowrap;
  color: var(--text-muted);
  background: var(--bg-chrome);
}
.row-badge.is-running {
  color: var(--emerald-text);
  background: var(--emerald-soft);
}
.row-badge.is-attention {
  color: var(--amber-text);
  background: var(--amber-soft);
}
.row-badge.is-quiet {
  padding: 0;
  background: transparent;
  color: var(--text-muted);
  font-weight: 450;
  opacity: 0.82;
}

/* ==================== 主对话单层极简顶栏（像素级对齐原型 .chat-header） ==================== */
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

.skip-back-btn {
  position: absolute;
  left: 10px;
  top: 2px;
  width: 2px;
  height: 2px;
  padding: 0;
  overflow: hidden;
  opacity: 0.001;
  white-space: nowrap;
}
.skip-back-btn:focus-visible {
  width: auto;
  height: 26px;
  padding: 0 9px;
  opacity: 1;
  border-radius: 6px;
  background: var(--bg-elevated);
  border: 1px solid var(--accent-border);
  color: var(--accent-text);
  font-size: 11.5px;
  font-weight: 600;
  z-index: var(--level-popover);
}

.chat-header {
  min-height: 58px;
  padding: 7px 14px;
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
  background: var(--bg-canvas);
  position: relative;
  z-index: var(--level-float);
}

.chat-header-left {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  flex: 1;
}

.chat-title-col {
  --icon-track: 16px;
  --track-gap: 6px;
  display: grid;
  grid-template-columns: 7px var(--icon-track) minmax(0, 1fr);
  gap: 3px var(--track-gap);
  align-items: center;
  min-width: 0;
  flex: 1;
}

.chat-title-line {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.chat-title {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}

.archive-readonly-pill {
  flex-shrink: 0;
  height: 20px;
  padding: 0 7px;
  border-radius: var(--radius-pill);
  font-size: 11px;
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.chat-meta-line {
  grid-column: 2 / -1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}

.chat-resume-hint {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  color: var(--text-muted);
}

.chat-header-right {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.chat-header-left > .icon-btn,
.chat-header-right > .icon-btn {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  border: 1px solid transparent;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}

.chat-header-right .icon-btn.is-open {
  background: var(--bg-surface-hover);
  border-color: var(--border-hairline);
  color: var(--text-primary);
}

/* 顶栏 Prompt 缓存命中率透明轻盈胶囊与悬停详情卡（对齐原型 .chat-cache-pill） */
.chat-cache-wrap {
  position: relative;
  display: flex;
  align-items: center;
}

.chat-cache-pill {
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  border: 1px solid transparent;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.chat-cache-pill:focus-visible {
  background: var(--bg-surface-hover);
  border-color: var(--border-hairline);
  color: var(--text-primary);
}
.chat-cache-pill.is-healthy .cache-ico {
  color: var(--emerald-text);
}

.cache-rate {
  font-variant-numeric: tabular-nums;
}

@container conversation (max-width: 680px) {
  .cache-label {
    display: none;
  }
}

@container conversation (max-width: 470px) {
  .chat-density-label {
    display: none;
  }
  .chat-cache-pill {
    padding-inline: 3px;
  }
  .chat-header {
    gap: 6px;
  }
  .chat-meta-line {
    flex-wrap: wrap;
    row-gap: 2px;
  }
  .chat-resume-hint {
    flex-shrink: 0;
  }
}

@container conversation (max-width: 335px) {
  .chat-header-left,
  .chat-title-line {
    gap: 4px;
  }
  .chat-header-right {
    display: grid;
    grid-template-columns: auto auto;
    gap: 0 4px;
  }
  .chat-header-right > .icon-btn,
  .chat-density-btn {
    width: 26px;
    height: 26px;
    padding: 0;
    justify-content: center;
  }
  .chat-density-btn > svg:last-child {
    display: none;
  }
  .chat-title-col {
    --track-gap: 4px;
  }
  .chat-cache-wrap {
    grid-row: 2;
    grid-column: 1 / -1;
    justify-self: center;
  }
  .chat-cache-pill {
    height: 22px;
  }
}

.chat-metric-tip {
  position: absolute;
  top: calc(100% + 3px);
  right: 0;
  width: min(296px, calc(100vw - 24px));
  padding: 12px 14px;
  border-radius: 12px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
  color: var(--text-secondary);
}

.metric-tip-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 8px;
  margin-bottom: 8px;
  border-bottom: 1px solid var(--border-hairline);
}

.metric-tip-title {
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
}

.metric-tip-rate {
  font-size: 16px;
  font-weight: 650;
  color: var(--text-primary);
}
.metric-tip-rate.is-ok {
  color: var(--emerald-text);
}

.metric-tip-dl {
  margin: 0;
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 8px;
  font-size: 11.5px;
}
.metric-tip-dl dt {
  color: var(--text-muted);
  font-weight: 500;
}
.metric-tip-dl dd {
  margin: 0;
  color: var(--text-primary);
  text-align: right;
  word-break: normal;
  overflow-wrap: anywhere;
  min-width: 0;
}

.metric-tip-note {
  margin: 10px 0 0;
  font-size: 11px;
  line-height: 1.5;
  color: var(--text-muted);
}

.chat-density-wrap {
  position: relative;
  display: inline-flex;
}

.chat-density-btn {
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  background: transparent;
  border: 1px solid transparent;
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.chat-density-btn.open {
  background: var(--bg-surface-hover);
  border-color: var(--border-hairline);
  color: var(--text-primary);
}

.chat-density-label {
  display: inline-block;
  min-width: 2em;
  text-align: center;
}

.chat-density-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  width: 100%;
  min-width: 76px;
  padding: 4px;
  border-radius: 9px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
  display: flex;
  flex-direction: column;
}

.density-item {
  width: 100%;
  padding: 6px 4px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--text-primary);
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 5px;
  white-space: nowrap;
}
.density-item svg {
  flex-shrink: 0;
}
.density-item.active {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}

.banner-alert {
  margin: 0;
  padding: 6px 16px;
  font-size: 12px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border-bottom: 1px solid var(--amber-border);
  flex-shrink: 0;
}

.banner-alert.is-action-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.banner-reload-btn {
  height: 24px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--amber-text);
  background: var(--bg-elevated);
  border: 1px solid var(--amber-border);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  flex-shrink: 0;
}

.idle {
  margin: 0;
  padding: 6px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 11.5px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-hairline);
  flex-shrink: 0;
}
.idle-left {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}
.idle button {
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--text-primary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease;
}

@media (hover: hover) and (pointer: fine) {
  button.search-kbd:hover:not(:disabled),
  .search-clear:hover,
  .disclosure:hover,
  .tree-node-head:hover,
  .stream-section-head:hover:not(:disabled),
  .directory:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .filters button:hover,
  .tree-node-head:hover .node-tree-name {
    color: var(--text-primary);
  }
  .sidebar-locate:hover {
    background: var(--bg-surface-hover);
    border-color: var(--accent);
  }
  .tree-node-head:hover .node-plus-btn,
  .tree-leaf:hover .row-more-btn {
    opacity: 1;
  }
  .node-plus-btn:hover:not(:disabled),
  .dir-act:hover:not(:disabled) {
    background: var(--bg-surface-active);
    color: var(--text-primary);
  }
  .directory:hover .dir-actions {
    opacity: 1;
    background: var(--dir-actions-hover-bg);
  }
  .pop-item:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .pop-item.is-danger:hover:not(:disabled) {
    background: var(--rose-soft);
    color: var(--danger-text);
  }
  .tree-leaf:hover .row:not(:disabled):not([aria-current="true"]),
  .row:hover:not(:disabled):not([aria-current="true"]),
  .density-item:hover {
    background: var(--bg-surface-hover);
  }
  .row-more-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }
  .tree-leaf:hover .leaf-r2 {
    padding-right: 28px;
  }
  .chat-header-right > .icon-btn:hover:not(:disabled),
  .chat-cache-pill:hover,
  .chat-density-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-hairline);
    color: var(--text-primary);
  }
  .banner-reload-btn:hover:not(:disabled) {
    background: var(--amber-soft);
  }
  .idle button:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-strong);
  }
}

.archived-dock-wrap {
  flex-shrink: 0;
  padding: 8px 16px 14px;
  background: var(--bg-canvas);
}

.composer-archived-guard {
  max-width: var(--reading-width);
  margin: 0 auto;
  border-radius: 12px;
  background: var(--bg-surface);
  border: 1px dashed var(--border-strong);
  padding: 10px 13px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.composer-archived-info {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-secondary);
  min-width: 0;
}

.archived-restore-btn {
  flex-shrink: 0;
}

@media (max-width: 767px) {
  .chat-header {
    padding-left: 10px;
    gap: 6px;
    flex-wrap: nowrap;
  }
  .archived-dock-wrap {
    padding: 6px 10px 10px;
  }
}

@media (max-width: 639px) {
  .chat-density-label,
  .cache-label {
    display: none;
  }
}

.chat-header.is-empty-header {
  min-height: 58px;
  padding: 7px 14px;
}

.empty-header-node {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-muted);
}

.empty {
  margin: auto;
  padding: 24px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  text-align: center;
}
.empty-glyph {
  width: 48px;
  height: 48px;
  border-radius: 14px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-surface);
  border: 1px solid var(--border-default);
  color: var(--accent-text);
  margin-bottom: 4px;
}
.empty-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}
.empty-hint {
  font-size: 12px;
  color: var(--text-muted);
}

.detail-warning {
  display: none;
}

/* 未选会话或加载中时的右侧协作引导空态面板 */
.stage-standby-panel {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg-sidebar);
}

.stage-standby-panel:focus-visible {
  outline-offset: -2px;
}

.stage-standby-chrome {
  padding: 10px 10px 8px 12px;
  border-bottom: 1px solid var(--border-hairline);
  flex-shrink: 0;
}

.stage-standby-chrome .stage-top {
  min-height: 26px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.stage-standby-title {
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}

.stage-standby-actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.stage-standby-tabs {
  display: none;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}

@media (max-width: 639px) {
  .stage-standby-tabs {
    display: inline-flex;
  }
}

.stage-standby-tab {
  height: 22px;
  padding: 0 8px;
  border-radius: 5px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-muted);
}
.stage-standby-tab[aria-pressed="true"] {
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-seg);
}

.stage-standby-close {
  width: 24px;
  height: 24px;
  border-radius: 6px;
}

.stage-standby-body {
  flex: 1;
  min-height: 0;
  padding: 14px 12px;
  overflow-y: auto;
}

.stage-standby-card {
  margin: 6px 0;
  padding: 28px 18px;
  border-radius: 10px;
  border: 1px dashed var(--border-strong);
  background: var(--bg-surface-subtle);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
  color: var(--text-muted);
}

.standby-card-ico {
  opacity: 0.76;
}

.standby-card-title {
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.standby-card-hint {
  font-size: 11.5px;
  line-height: 1.48;
  color: var(--text-muted);
  max-width: 236px;
}

@media (max-width: 808px) {
  aside,
  section {
    height: 100%;
  }
  .reading aside,
  .workspace:not(.reading) section {
    display: none;
  }
  .detail-warning {
    display: block;
  }
}
</style>
