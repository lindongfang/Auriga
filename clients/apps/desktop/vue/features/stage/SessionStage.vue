<script setup lang="ts">
import { rowKey } from "../../shared/row";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { Message, Timeline } from "../../models";
import type { Management } from "../sessions";
import AgentBrowser from "./AgentBrowser.vue";
import FileBrowser from "./FileBrowser.vue";
import type { Snapshot } from "./files";
import type { CardTarget } from "../../shared/cards";
import { projectStage } from "./projection";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";

const props = defineProps<{
  card?: CardTarget | undefined;
  timeline: Timeline;
  page: string;
  blocked: string | null;
  session: string;
  harness?: string | null | undefined;
  actions: Management;
  target?: string | { path: string } | undefined;
  inspect?: string | undefined;
}>();
const emit = defineEmits<{
  close: [];
  cited: [];
  review: [origin: EventTarget | null];
  select: [page: string];
  codeStageChange: [active: boolean];
}>();

const { view, dispose } = projectStage(props.timeline.index, props.inspect);
const snapBrowser = ref<InstanceType<typeof FileBrowser>>();
const browser = ref<InstanceType<typeof FileBrowser>>();
const agents = ref<InstanceType<typeof AgentBrowser>>();
defineExpose({
  focusPanel,
  escape: () => {
    if (local.value === "stale") { back(); return true; }
    if (snapBrowser.value) return snapBrowser.value.escape();
    return browser.value ? browser.value.escape() : agents.value?.escape();
  },
});

const panelEl = ref<HTMLElement>();
const backBtn = ref<HTMLButtonElement>();
const close = ref<HTMLButtonElement>();
const local = shallowRef<"stale" | {
  owner: Timeline["index"];
  generation: Timeline["index"]["generation"];
  item: Message;
  files: Snapshot[];
  index: number;
}>();
const clipboard = useClipboard();
const returnButton = ref<HTMLButtonElement>();
const fileOpened = ref(false);
const agentOpened = ref(false);
const jsonCopyState = ref<"idle" | "copied" | "failed">("idle");
let copyTicket = 0;
let copyTimer: ReturnType<typeof setTimeout> | undefined;
function resetJsonCopy() {
  copyTicket++;
  clearTimeout(copyTimer);
  jsonCopyState.value = "idle";
}
watch(() => [props.inspect, props.timeline.index] as const, resetJsonCopy);

const snapshot = computed(() => {
  const target = props.card;
  if (target?.kind !== "file") {
    const opened = local.value;
    return opened && opened !== "stale" ? { files: opened.files, index: opened.index } : undefined;
  }
  const files = view.diffs.find(row => rowKey(row) === target.key &&
    row.lastItemEventSeq === target.sequence)?.fileDiff?.files;
  return files?.[target.index] ? { files, index: target.index } : undefined;
});

const isCodeReviewActive = computed(() =>
  props.inspect === undefined && (
    !!snapshot.value ||
    (props.page === "文件" && props.card?.kind !== "file" && fileOpened.value)
  ));

watch(isCodeReviewActive, active => emit("codeStageChange", active), { immediate: true });

const isDrilldown = computed(() =>
  local.value !== "stale" && props.inspect === undefined && (
    !!snapshot.value ||
    (props.page === "文件" && props.card?.kind !== "file" && fileOpened.value) ||
    (props.page === "子代理" && agentOpened.value)
  ));

const planMeta = computed(() => {
  const items = view.plan?.items ?? [];
  const total = items.length;
  if (!total) return { dot: "", statusText: "未开始", ratioText: "0/0", pct: 0, allDone: false };
  const done = items.filter(item => item.status === "completed").length;
  const active = items.some(item => item.status === "in_progress");
  const pct = Math.round((done / total) * 100);
  if (done === total) {
    return { dot: "is-done", statusText: "全部完成 · 100%", ratioText: `${done}/${total}`, pct: 100, allDone: true };
  }
  if (active || done > 0) {
    return { dot: "is-running", statusText: `会话进度 · ${pct}%`, ratioText: `${done}/${total}`, pct, allDone: false };
  }
  return { dot: "", statusText: "未开始", ratioText: `${done}/${total}`, pct: 0, allDone: false };
});

let source: { button: HTMLElement; offset?: number } | undefined;
function review(event: Event, item: Message, index: number) {
  const files = item.fileDiff?.files;
  if (!files?.[index]) return;
  const button = event.currentTarget;
  const box = agents.value?.detailScroll;
  source = button instanceof HTMLElement ? { button } : undefined;
  if (source && box?.contains(source.button)) {
    source.offset = source.button.getBoundingClientRect().top - box.getBoundingClientRect().top;
  }
  const owner = props.timeline.index;
  local.value = { owner, generation: owner.generation, item, files, index };
}

// 只观察打开时的条目。换代或替换后卸载审阅页，迟到的补丁不能进入新的快照。
watch([local, () => props.timeline.index], ([target, owner], _, cleanup) => {
  if (!target || target === "stale") return;
  const { item } = target;
  const scope = item.subagentSessionId ?? null;
  cleanup(owner.subscribe(change => {
    if (local.value !== target) return;
    if (change.kind !== "reset" && (change.scope !== scope ||
        change.key !== item.itemKey || change.anchorSeq !== item.anchorSeq)) return;
    const row = owner.read(scope, item.itemKey, item.anchorSeq).item;
    if (owner === target.owner && owner.generation === target.generation &&
        row?.lastItemEventSeq === item.lastItemEventSeq && row.fileDiff?.files[target.index]) return;
    local.value = "stale";
    void nextTick(() => returnButton.value?.focus());
  }));
});

function back() {
  if (props.card?.kind === "file") return emit("close");
  const origin = source;
  source = undefined;
  local.value = undefined;
  void nextTick(() => {
    if (local.value || !panelEl.value?.isConnected) return;
    const button = origin?.button;
    if (!button?.isConnected || !button.getClientRects().length) return focusPanel();
    const box = agents.value?.detailScroll;
    if (origin?.offset === undefined || !box?.contains(button)) return button.focus();
    // 审阅期间可能有新条目入窗。以仍存活的触发项为准，窗口变小时保留按钮可见。
    const rect = button.getBoundingClientRect();
    const top = Math.max(0, Math.min(origin.offset, box.clientHeight - rect.height));
    box.scrollTop += rect.top - box.getBoundingClientRect().top - top;
    button.focus({ preventScroll: true });
  });
}

async function copyInspectJson() {
  const item = view.item;
  if (!item) return;
  const current = ++copyTicket;
  clearTimeout(copyTimer);
  jsonCopyState.value = "idle";
  try {
    await clipboard.writeText(JSON.stringify(item, null, 2));
    if (current !== copyTicket || view.item !== item) return;
    jsonCopyState.value = "copied";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) jsonCopyState.value = "idle";
    }, 1800);
  } catch {
    if (current !== copyTicket || view.item !== item) return;
    jsonCopyState.value = "failed";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) jsonCopyState.value = "idle";
    }, 3000);
  }
}

function focusPanel() {
  if (returnButton.value) returnButton.value.focus();
  else if (close.value?.getClientRects().length) close.value.focus();
  else if (backBtn.value?.getClientRects().length) backBtn.value.focus();
  else {
    const detail = snapBrowser.value ?? browser.value ?? agents.value;
    (detail?.backButton ?? panelEl.value)?.focus();
  }
}
onMounted(focusPanel);
onBeforeUnmount(() => {
  emit("codeStageChange", false);
  resetJsonCopy();
  dispose();
});
</script>

<template>
  <div ref="panelEl" tabindex="-1" class="panel" :class="{ 'is-code-stage': isCodeReviewActive || inspect !== undefined }">
    <div v-if="!isDrilldown" class="stage-chrome"
         :class="{ 'is-merged-files': page === '文件' && !snapshot && inspect === undefined && card?.kind !== 'file' }">
      <header class="stage-top" data-tauri-drag-region>
        <div class="stage-heading" data-tauri-drag-region>
          <template v-if="inspect !== undefined">
            <button ref="backBtn" type="button" class="stage-back-btn" @click="$emit('close')">
              <WorkbenchIcon name="chevron-left" :size="13.5" />
              <span>返回</span>
            </button>
            <span class="stage-tab-sep" aria-hidden="true" />
            <strong class="stage-sub-title" data-tauri-drag-region>消息数据</strong>
          </template>
          <strong v-else class="stage-title" data-tauri-drag-region>{{ page }}</strong>
        </div>
        <div class="stage-top-actions">
          <button v-if="inspect !== undefined && view.item" type="button" class="stage-icon-act"
                  :aria-label="jsonCopyState === 'copied' ? '已复制 JSON' : '复制原始 JSON'"
                  :title="jsonCopyState === 'copied' ? '已复制' : jsonCopyState === 'failed' ? '复制失败，请手动选择内容' : '复制投影 JSON'"
                  @click="copyInspectJson">
            <WorkbenchIcon :name="jsonCopyState === 'copied' ? 'check' : 'copy'" :size="13" />
          </button>
          <nav v-if="inspect === undefined && !(card?.kind === 'file' && !snapshot)"
               class="stage-compact-tabs" aria-label="切换右侧面板">
            <button v-for="tab in ['文件', '任务', '子代理']" :key="tab" type="button"
                    class="compact-tab-btn" :aria-pressed="page === tab"
                    @click="$emit('select', tab)">
              <span>{{ tab }}</span>
            </button>
            <button ref="close" type="button" class="icon-btn stage-close" aria-label="关闭协作区" title="关闭协作区" @click="$emit('close')">
              <WorkbenchIcon name="x" :size="14" />
            </button>
          </nav>
          <button v-else ref="close" type="button" class="icon-btn stage-close stage-mobile-only" aria-label="关闭协作区" title="关闭协作区" @click="$emit('close')">
            <WorkbenchIcon name="x" :size="14" />
          </button>
        </div>
      </header>
    </div>

    <div class="stage-body" :class="{ 'is-flex-body': page === '文件' || !!snapshot || (page === '子代理' && agentOpened) }">
      <template v-if="inspect !== undefined">
        <div class="inspect-wrap">
          <p class="stage-note">仅显示已投影字段，未提供完整原始载荷。</p>
          <p v-if="jsonCopyState !== 'idle'" class="inspect-copy-status" :class="{ 'is-error': jsonCopyState === 'failed' }" role="status">
            {{ jsonCopyState === "copied" ? "已复制投影 JSON" : "复制失败，请手动选择内容" }}
          </p>
          <pre v-if="view.item" class="inspect-json"><code>{{ JSON.stringify(view.item, null, 2) }}</code></pre>
          <p v-else class="stage-empty">当前记录不可用</p>
        </div>
      </template>

      <div v-else-if="card?.kind === 'file' && !snapshot" class="stage-pad">
        <p class="stage-alert" role="alert">原文件变更已更新，请返回消息重新打开</p>
      </div>

      <template v-else>
        <div v-if="local === 'stale'" class="stage-pad">
          <p class="stage-alert" role="alert">原文件变更已更新，请返回后重新打开</p>
          <button ref="returnButton" type="button" class="stage-back-btn" @click="back">
            {{ page === "子代理" ? "返回子代理" : "返回文件列表" }}
          </button>
        </div>
        <FileBrowser v-else-if="snapshot" ref="snapBrowser" key="snapshot" :session="session" :actions="actions"
                     :blocked="null" :history="snapshot"
                     :return-label="card?.kind === 'file' ? '消息' : page === '子代理' ? '子代理' : '文件列表'"
                     @back="back" @close="$emit('close')" @cited="$emit('cited')" @review="$emit('review', $event)" />

        <FileBrowser v-if="page === '文件' && card?.kind !== 'file'" v-show="!snapshot && local !== 'stale'" ref="browser"
                     :session="session" :actions="actions" :blocked="blocked" :diffs="view.diffs"
                     :target="target" @open-change="fileOpened = $event" @snapshot="review"
                     @back="back" @close="$emit('close')" @cited="$emit('cited')" @review="$emit('review', $event)" />

        <div v-if="page !== '文件'" v-show="!snapshot && local !== 'stale'" class="stage-content"
             :class="{ 'is-sub-list': page === '子代理' && !agentOpened, 'is-sub-detail': page === '子代理' && agentOpened }">
          <template v-if="page === '任务'">
            <div v-if="!view.plan?.items.length" class="task-empty-card">
              <WorkbenchIcon name="list-checks" :size="20" class="empty-ico" />
              <span class="empty-label">暂无任务<span class="sr-only">清单</span></span>
              <span class="empty-hint">当主会话生成执行计划后，步骤进度将实时在此同步。</span>
            </div>
            <template v-else>
              <div class="task-hero">
                <div class="task-hero-top">
                  <span class="task-hero-status">
                    <span class="task-hero-dot" :class="planMeta.dot" aria-hidden="true" />
                    <span class="task-hero-title">{{ planMeta.statusText }}</span>
                  </span>
                  <span class="task-summary mono"><span class="sr-only">完成 </span>{{ planMeta.ratioText }}</span>
                </div>
                <div v-if="view.plan.items.length <= 12" class="task-meter" aria-hidden="true">
                  <span v-for="task in view.plan.items" :key="task.id" class="meter-seg" :class="'status-' + task.status" />
                </div>
                <div v-else class="task-progress-track" aria-hidden="true">
                  <div class="task-progress-fill" :class="{ 'is-done': planMeta.allDone }" :style="{ width: planMeta.pct + '%' }" />
                </div>
                <div v-if="view.plan.title" class="task-explanation">{{ view.plan.title }}</div>
              </div>

              <div class="task-timeline">
                <div v-for="(task, idx) in view.plan.items" :key="task.id" class="task-step-row" :class="'status-' + task.status">
                  <div class="task-rail-col" aria-hidden="true">
                    <span class="task-node">
                      <WorkbenchIcon v-if="task.status === 'completed'" name="check" :size="11" />
                      <span v-else-if="task.status === 'in_progress'" class="node-run-dot" />
                      <span v-else-if="task.status === 'pending'">{{ idx + 1 }}</span>
                      <span v-else class="node-unk-dot" />
                    </span>
                    <span class="task-rail-line" />
                  </div>
                  <div class="task-step-body">
                    <div v-if="task.status === 'in_progress'" class="task-step-card">
                      <span class="step-text">{{ task.text }}</span>
                      <div class="step-meta">
                        <span class="step-running-label">进行中</span>
                        <span class="step-idx mono">#{{ idx + 1 }}</span>
                      </div>
                    </div>
                    <div v-else class="task-step-plain">
                      <span class="step-text">{{ task.text }}</span>
                    </div>
                  </div>
                </div>
              </div>
            </template>
          </template>

          <AgentBrowser v-else ref="agents" :harness="harness" :initial="card?.kind === 'agent' ? card : undefined"
                        @detail-change="agentOpened = $event" @close="emit('close')" @select="emit('select', $event)"
                        :actions="actions" :timeline="timeline" :live="view.agents" @file="review" />
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.panel {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  overflow-wrap: anywhere;
  background: var(--bg-sidebar);
}

.panel:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: -2px;
}

.panel.is-code-stage {
  background: var(--bg-canvas);
}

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

/* ==================== 第四栏对称单行头部（对齐原型 .stage-files-top） ==================== */
.stage-chrome {
  padding: 10px 12px 8px;
  border-bottom: 1px solid var(--border-hairline);
  background: var(--bg-sidebar);
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
}
.stage-chrome.is-merged-files {
  padding-bottom: 0;
  border-bottom: 0;
}

.stage-top {
  min-height: 26px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
}

.stage-heading {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1;
}

.stage-title {
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
  white-space: nowrap;
  flex-shrink: 0;
}

.stage-sub-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stage-back-btn {
  height: 26px;
  padding: 0 8px 0 5px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.stage-tab-sep {
  width: 1px;
  height: 14px;
  background: var(--border-hairline);
  flex-shrink: 0;
}

.stage-top-actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.stage-icon-act {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

/* 仅在 < 640px 隐藏最右侧三图标导航轨时内联显示面板切换胶囊与关闭按钮 */
.stage-compact-tabs,
.stage-mobile-only {
  display: none;
}

.stage-compact-tabs {
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 7px;
  background: var(--bg-surface);
}

@media (max-width: 639px) {
  .stage-compact-tabs,
  .stage-mobile-only {
    display: inline-flex;
  }
}

.compact-tab-btn {
  height: 22px;
  padding: 0 8px;
  border-radius: 5px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--text-muted);
  white-space: nowrap;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease, box-shadow var(--duration-fast) ease;
}
.compact-tab-btn:focus-visible {
  z-index: var(--level-float);
}

.compact-tab-btn[aria-pressed="true"] {
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-weight: 600;
  box-shadow: var(--shadow-seg);
}

@media (hover: hover) and (pointer: fine) {
  .stage-back-btn:hover,
  .stage-icon-act:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .compact-tab-btn:hover {
    color: var(--text-primary);
  }
}

.stage-close {
  width: 24px;
  height: 24px;
  border-radius: 6px;
}

/* ==================== 主体滚动区 ==================== */
.stage-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
}

.stage-body.is-flex-body {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.stage-content,
.inspect-wrap,
.stage-pad {
  padding: 12px 12px 20px;
}

.stage-content.is-sub-list {
  padding: 6px 12px 20px;
}

.stage-content.is-sub-detail {
  flex: 1;
  min-height: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.stage-note {
  margin: 0 0 10px;
  font-size: 11.5px;
  color: var(--text-muted);
}

.inspect-copy-status {
  margin: 0 0 8px;
  padding: 5px 8px;
  border-radius: var(--radius-xs);
  font-size: 11.5px;
  color: var(--emerald-text);
  background: var(--emerald-soft);
  border: 1px solid var(--emerald-border);
}
.inspect-copy-status.is-error {
  color: var(--danger-text);
  background: var(--rose-soft);
  border-color: var(--rose-border);
}

.stage-empty {
  margin: 24px 0;
  text-align: center;
  font-size: 12.5px;
  color: var(--text-muted);
}

.task-empty-card {
  margin: 6px 0;
  padding: 28px 18px;
  border-radius: 10px;
  border: 1px dashed var(--border-strong);
  background: var(--bg-surface-subtle);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  color: var(--text-muted);
}

.empty-ico {
  opacity: 0.76;
}

.empty-label {
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.empty-hint {
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-muted);
  max-width: 240px;
}

.stage-alert {
  margin: 0;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.inspect-json {
  margin: 0;
  padding: 12px 14px;
  border-radius: var(--radius-md);
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font: 12px/1.6 var(--font-mono);
  white-space: pre-wrap;
  user-select: text;
}

/* ==================== 任务进度英雄卡与垂直轴时间线（对齐原型 Plan Stage） ==================== */
@keyframes stage-task-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.6; transform: scale(0.92); }
}

.task-hero {
  padding: 12px 13px;
  border-radius: 10px;
  background: var(--stage-card-bg);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 9px;
  margin-bottom: 14px;
}

.task-hero-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.task-hero-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
  min-width: 0;
}

.task-hero-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.task-hero-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-muted);
  flex-shrink: 0;
}
.task-hero-dot.is-running {
  background: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  animation: stage-task-pulse 1.8s ease-in-out infinite;
}
.task-hero-dot.is-done {
  background: var(--emerald);
  box-shadow: 0 0 0 3px var(--emerald-soft);
}

.task-summary {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.task-meter {
  display: flex;
  gap: 4px;
  height: 4px;
  width: 100%;
}
.meter-seg {
  flex: 1;
  border-radius: var(--radius-pill);
  background: var(--bg-surface-active);
  transition: background 180ms ease;
}
.meter-seg.status-completed {
  background: var(--emerald);
  opacity: 0.85;
}
.meter-seg.status-in_progress {
  background: var(--accent);
  animation: stage-task-pulse 1.8s ease-in-out infinite;
}

.task-progress-track {
  width: 100%;
  height: 4px;
  border-radius: var(--radius-pill);
  background: var(--bg-surface-active);
  overflow: hidden;
}
.task-progress-fill {
  height: 100%;
  border-radius: var(--radius-pill);
  background: var(--accent);
  transition: width 180ms ease;
}
.task-progress-fill.is-done {
  background: var(--emerald);
}

.task-explanation {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  padding-top: 2px;
}

.task-timeline {
  display: flex;
  flex-direction: column;
  padding: 2px 2px 0;
}

.task-step-row {
  display: flex;
  align-items: stretch;
  gap: 10px;
}

.task-rail-col {
  width: 22px;
  display: flex;
  flex-direction: column;
  align-items: center;
  flex-shrink: 0;
}

.task-node {
  width: 18px;
  height: 18px;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  margin-top: 2px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  font: 500 11px/1 var(--font-mono);
  color: var(--text-muted);
}

.task-step-row.status-pending .task-node {
  background: var(--bg-sidebar);
  border-color: var(--border-strong);
}

.task-step-row.status-completed .task-node {
  background: var(--emerald-soft);
  border-color: transparent;
  color: var(--emerald);
}

.task-step-row.status-in_progress .task-node {
  margin-top: 10px;
  background: var(--accent-soft);
  border-color: var(--accent-border);
}

.node-run-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--accent);
  animation: stage-task-pulse 1.8s ease-in-out infinite;
}

.node-unk-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--text-muted);
}

.task-rail-line {
  flex: 1;
  width: 1.5px;
  min-height: 12px;
  margin: 3px 0 1px;
  background: var(--border-hairline);
  border-radius: var(--radius-pill);
}
.task-step-row.status-completed .task-rail-line {
  background: var(--emerald-border);
}
.task-step-row:last-child .task-rail-line {
  display: none;
}

.task-step-body {
  flex: 1;
  min-width: 0;
  padding: 1px 0 15px;
}
.task-step-row.status-in_progress .task-step-body {
  padding-top: 0;
  padding-bottom: 12px;
}
.task-step-row:last-child .task-step-body,
.task-step-row.status-in_progress:last-child .task-step-body {
  padding-bottom: 4px;
}

.task-step-plain {
  display: flex;
  align-items: flex-start;
}

.task-step-card {
  padding: 9px 11px;
  border-radius: 9px;
  background: var(--stage-step-card-bg);
  border: 1px solid var(--stage-step-card-border);
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.step-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
}

.step-running-label {
  font-size: 11px;
  font-weight: 550;
  color: var(--accent-text);
}

.step-idx {
  font-size: 11px;
  font-weight: 500;
  color: var(--text-muted);
}

.step-text {
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-secondary);
}
.task-step-row.status-completed .step-text {
  opacity: 0.78;
}
.task-step-card .step-text {
  color: var(--text-primary);
  font-weight: 550;
}
</style>
