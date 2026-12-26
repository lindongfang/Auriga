<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { modes, useAppearance } from "../../models";
import type { SessionRow } from "../../shared/directory";
import {
  formatHarnessLabel,
  formatTokenExact,
  formatTokenShort,
  type SessionCacheMetrics,
  type SessionDiffSummary,
} from "../../shared/telemetry";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";

const props = defineProps<{
  row: SessionRow;
  driverNames?: Readonly<Record<string, string>> | undefined;
  forkable: boolean;
  nodeLabel?: string;
  nodeStatus?: string;
  nodeOffline?: boolean;
  localNode?: boolean;
  diffSummary?: SessionDiffSummary;
  showInlineDiff?: boolean;
  cacheMetrics?: SessionCacheMetrics | null;
  syncMode?: "snapshot" | "following" | "recovering" | "gap" | "interrupted" | undefined;
  canToggleFollow?: boolean;
  canReload?: boolean;
  syncDisabled?: boolean;
}>();
const emit = defineEmits<{
  fork: [origin: HTMLElement | undefined];
  toggleFollow: [];
  reload: [];
}>();

const syncLabels: Record<NonNullable<typeof props.syncMode>, string> = {
  snapshot: "历史快照",
  following: "实时跟随",
  recovering: "正在同步",
  gap: "历史快照 · 同步有缺口",
  interrupted: "跟随已中断",
};

const appearance = useAppearance();
const clipboard = useClipboard();
const open = ref(false);
const wrap = ref<HTMLElement>();
const trigger = ref<HTMLButtonElement>();
const cardEl = ref<HTMLElement>();
const copyState = ref<"idle" | "copied" | "failed">("idle");
let copyTicket = 0;
let copyTimer: ReturnType<typeof setTimeout> | undefined;
function resetCopy() {
  copyTicket++;
  clearTimeout(copyTimer);
  copyState.value = "idle";
}

const workspaceShort = computed(() => {
  if (props.row.gitBranch) return props.row.gitBranch;
  const raw = (props.row.workspacePath ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
  if (!raw) return "工作区";
  const idx = raw.lastIndexOf("/");
  return (idx >= 0 ? raw.slice(idx + 1) : raw) || raw;
});

const pillText = computed(() =>
  (props.nodeLabel ? props.nodeLabel + " · " : "") + workspaceShort.value);

function closeCard(restoreFocus = true) {
  if (!open.value) return;
  open.value = false;
  if (restoreFocus) {
    void nextTick(() => trigger.value?.focus());
  }
}

function toggleCard() {
  if (open.value) {
    closeCard(true);
    return;
  }
  open.value = true;
  void nextTick(() => {
    const firstBtn = cardEl.value?.querySelector<HTMLElement>("button:not(:disabled)");
    (firstBtn ?? cardEl.value)?.focus();
  });
}

function onWindowKeydown(event: KeyboardEvent) {
  if (!open.value || event.isComposing || event.key !== "Escape") return;
  event.preventDefault();
  event.stopImmediatePropagation();
  closeCard(true);
}

function onWindowPointerDown(event: PointerEvent) {
  if (!open.value) return;
  const target = event.target instanceof Node ? event.target : null;
  if (target && wrap.value?.contains(target)) return;
  open.value = false;
}

watch(open, active => {
  if (active) {
    window.addEventListener("keydown", onWindowKeydown, true);
    document.addEventListener("pointerdown", onWindowPointerDown);
  } else {
    window.removeEventListener("keydown", onWindowKeydown, true);
    document.removeEventListener("pointerdown", onWindowPointerDown);
  }
});

watch(() => [props.row.sessionId, props.row.workspacePath, open.value] as const, resetCopy);

async function copyPath() {
  const path = props.row.workspacePath;
  if (!path) return;
  const current = ++copyTicket;
  clearTimeout(copyTimer);
  copyState.value = "idle";
  try {
    await clipboard.writeText(path);
    if (current !== copyTicket || props.row.workspacePath !== path || !open.value) return;
    copyState.value = "copied";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) copyState.value = "idle";
    }, 2000);
  } catch {
    if (current !== copyTicket || props.row.workspacePath !== path || !open.value) return;
    copyState.value = "failed";
    copyTimer = setTimeout(() => {
      if (current === copyTicket) copyState.value = "idle";
    }, 3000);
  }
}

onBeforeUnmount(() => {
  resetCopy();
  window.removeEventListener("keydown", onWindowKeydown, true);
  document.removeEventListener("pointerdown", onWindowPointerDown);
});
</script>

<template>
  <div ref="wrap" class="topo-wrap">
    <button ref="trigger" type="button" class="chat-topology-pill"
            :class="{
              open,
              'is-offline': nodeOffline,
              'is-local': !nodeOffline && localNode !== false,
              'is-remote': !nodeOffline && localNode === false,
            }"
            aria-label="工作区详情"
            aria-haspopup="dialog"
            :aria-expanded="open"
            :title="(nodeLabel ? '节点 ' + nodeLabel + ' · ' : '') + (row.gitBranch || row.workspacePath || '点击查看工作区详情')"
            @click="toggleCard">
      <span class="chat-node-ico">
        <WorkbenchIcon :name="nodeOffline ? 'wifi-off' : (localNode === false ? 'server' : 'laptop')" :size="14" />
      </span>
      <span class="topo-label mono">{{ pillText }}</span>
      <span v-if="nodeOffline" class="topo-offline-tag">断连</span>
      <span v-if="showInlineDiff && diffSummary && (diffSummary.add > 0 || diffSummary.del > 0)" class="topo-diff mono" aria-hidden="true">
        <span v-if="diffSummary.add > 0" class="diff-add">+{{ diffSummary.add }}</span>
        <span v-if="diffSummary.del > 0" class="diff-del">-{{ diffSummary.del }}</span>
      </span>
      <WorkbenchIcon name="chevron-down" :size="11" class="topo-caret" />
    </button>

    <div v-if="open" ref="cardEl" tabindex="-1" class="chat-popover-card" role="dialog" aria-modal="false" aria-label="工作区详情">
      <div class="chat-pop-head">
        <span class="chat-pop-title">工作区详情</span>
        <div class="chat-pop-tags">
          <span v-if="syncMode" class="chat-pop-tag" :class="'sync-' + syncMode">{{ syncLabels[syncMode] }}</span>
          <span class="chat-pop-tag">{{ row.isWorktree ? "独立工作树" : "原目录" }}</span>
          <span v-if="row.harnessId?.trim()" class="chat-pop-tag is-accent">{{ formatHarnessLabel(row.harnessId, driverNames) }}</span>
        </div>
      </div>

      <dl class="chat-pop-dl">
        <template v-if="nodeLabel">
          <dt>所属节点</dt>
          <dd>{{ nodeLabel }}{{ nodeStatus ? " · " + nodeStatus : "" }}</dd>
        </template>
        <dt>当前分支</dt>
        <dd class="mono">{{ row.gitBranch || "未提供" }}</dd>
        <dt>目录路径</dt>
        <dd class="mono">{{ row.workspacePath || "未提供" }}</dd>
        <dt>工作树</dt>
        <dd class="mono">{{ row.worktreeCleaned ? "已清理" : row.isWorktree === false ? "未使用独立工作树" : row.worktreePath || "未提供" }}</dd>
        <dt>模型</dt>
        <dd class="mono">{{ row.model || row.options?.defaultModel || "未提供" }}</dd>
        <template v-if="diffSummary && diffSummary.fileCount > 0">
          <dt>工作区变更</dt>
          <dd class="mono">
            {{ diffSummary.fileCount }} 个文件（<span class="diff-add">+{{ diffSummary.add }}</span> / <span class="diff-del">-{{ diffSummary.del }}</span>）
          </dd>
        </template>
        <template v-if="cacheMetrics">
          <dt>缓存命中率</dt>
          <dd>
            {{ cacheMetrics.warmingOnly ? "最近一轮（预热）" : "连续对话 " + cacheMetrics.continuousTurnCount + " 轮" }} ·
            <strong class="mono">{{ cacheMetrics.continuousHitRate }}%</strong>
          </dd>
          <dt>会话累计复用</dt>
          <dd class="mono">{{ formatTokenExact(cacheMetrics.totalReusedTokens) }} tok（{{ formatTokenShort(cacheMetrics.totalReusedTokens) }}）</dd>
        </template>
      </dl>

      <div v-if="row.worktreeCleaned" class="chat-pop-note">关联工作树已清理，仅保留本地只读历史快照。</div>

      <div class="chat-pop-mode">
        <span class="pop-mode-label">执行过程密度</span>
        <div role="group" aria-label="展示模式" class="st-seg pop-seg">
          <button v-for="[id, label] of modes" :key="id" type="button" class="st-seg-btn"
                  :aria-pressed="appearance.mode === id" @click="appearance.selectMode(id)">{{ label }}</button>
        </div>
      </div>

      <p v-if="copyState !== 'idle'" class="chat-pop-copy-status" :class="{ 'is-error': copyState === 'failed' }" role="status">
        {{ copyState === "copied" ? "已复制路径" : "复制失败，请手动选择目录路径" }}
      </p>

      <div class="chat-pop-actions">
        <button v-if="row.workspacePath" type="button" class="chat-pop-btn copy-path-btn" @click="copyPath">
          <WorkbenchIcon :name="copyState === 'copied' ? 'check' : 'copy'" :size="12" />
          <span>{{ copyState === "copied" ? "已复制路径" : copyState === "failed" ? "复制失败" : "复制路径" }}</span>
        </button>
        <button v-if="canToggleFollow" type="button" class="chat-pop-btn"
                :class="{ 'is-active': syncMode === 'following' }"
                :disabled="syncDisabled" @click="emit('toggleFollow')">
          <WorkbenchIcon name="radio" :size="11.5" />
          <span>{{ syncMode === "following" ? "停止跟随" : "跟随" }}</span>
        </button>
        <button v-if="canReload" type="button" class="chat-pop-btn"
                :disabled="syncDisabled" @click="emit('reload')">
          <WorkbenchIcon name="refresh" :size="11.5" />
          <span>重新读取</span>
        </button>
        <button v-if="forkable" type="button" class="chat-pop-btn is-accent"
                @click="open = false; emit('fork', trigger)">
          <WorkbenchIcon name="git-fork" :size="11.5" />
          <span>派生会话</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.topo-wrap {
  position: static;
  display: inline-flex;
  min-width: 0;
  max-width: 100%;
}

.chat-topology-pill {
  height: 24px;
  max-width: 100%;
  min-width: 0;
  padding: 0 4px 0 0;
  border-radius: var(--radius-sm);
  background: transparent;
  border: 0;
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 400;
  display: inline-flex;
  align-items: center;
  gap: var(--track-gap, 6px);
  transition: background var(--duration-fast) ease, box-shadow var(--duration-fast) ease, color var(--duration-fast) ease;
}
.chat-topology-pill.open {
  background: var(--bg-surface-hover);
  box-shadow: inset 0 0 0 1px var(--border-strong);
  color: var(--text-primary);
}
.chat-topology-pill.is-offline {
  box-shadow: inset 0 0 0 1px var(--border-strong);
}

.chat-node-ico {
  width: var(--icon-track, 16px);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.chat-topology-pill.is-local .chat-node-ico {
  color: var(--emerald);
}
.chat-topology-pill.is-remote .chat-node-ico {
  color: var(--cyan);
}
.chat-topology-pill.is-offline .chat-node-ico {
  color: var(--amber);
}

.topo-label {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  min-width: 0;
  font-size: 12px;
}

.topo-offline-tag {
  font-size: 11px;
  font-weight: 600;
  color: var(--amber);
  flex-shrink: 0;
}

.topo-diff {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  font-weight: 600;
  flex-shrink: 0;
  padding-left: 2px;
}
@container conversation (max-width: 470px) {
  .topo-diff {
    display: none;
  }
}
.diff-add {
  color: var(--diff-add-text);
}
.diff-del {
  color: var(--diff-del-text);
}
.topo-caret {
  flex-shrink: 0;
  opacity: 0.72;
}

/* 顶栏左下方悬浮工作区详情卡（对齐原型 .chat-popover-card.align-left） */
.chat-popover-card {
  position: absolute;
  top: calc(100% + 4px);
  left: 14px;
  width: min(320px, calc(100% - 20px));
  max-height: min(440px, calc(100dvh - 76px));
  overflow-y: auto;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
  outline: none;
}

.chat-pop-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  padding-bottom: 8px;
  margin-bottom: 8px;
  border-bottom: 1px solid var(--border-hairline);
}

.chat-pop-title {
  font-size: 12px;
  font-weight: 650;
  color: var(--text-primary);
}

.chat-pop-tags {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}

.chat-pop-tag {
  font-size: 11px;
  font-weight: 600;
  padding: 1px 6px;
  border-radius: 5px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  color: var(--text-secondary);
  white-space: nowrap;
}
.chat-pop-tag.is-accent {
  color: var(--accent-text);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}
.chat-pop-tag.sync-following {
  color: var(--emerald-text);
  background: var(--emerald-soft);
  border-color: var(--emerald-border);
}
.chat-pop-tag.sync-gap,
.chat-pop-tag.sync-interrupted {
  color: var(--amber-text);
  background: var(--amber-soft);
  border-color: var(--amber-border);
}

.chat-pop-dl {
  margin: 0;
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 5px 10px;
  font-size: 11.5px;
}
.chat-pop-dl dt {
  color: var(--text-muted);
  font-weight: 500;
}
.chat-pop-dl dd {
  margin: 0;
  color: var(--text-primary);
  overflow-wrap: anywhere;
  min-width: 0;
  user-select: text;
}

.chat-pop-note {
  margin-top: 8px;
  padding: 7px 9px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  font-size: 11px;
  line-height: 1.48;
  color: var(--text-secondary);
}

.chat-pop-mode {
  margin-top: 9px;
  padding-top: 8px;
  border-top: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
}

.pop-mode-label {
  font-size: 11.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.pop-seg {
  padding: 2px;
}
.pop-seg .st-seg-btn {
  height: 22px;
  padding: 0 7px;
  font-size: 11px;
}

.chat-pop-copy-status {
  margin: 8px 0 0;
  padding: 5px 8px;
  border-radius: 6px;
  font-size: 11px;
  color: var(--emerald-text);
  background: var(--emerald-soft);
  border: 1px solid var(--emerald-border);
}
.chat-pop-copy-status.is-error {
  color: var(--danger-text);
  background: var(--rose-soft);
  border-color: var(--rose-border);
}

.chat-pop-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--border-hairline);
}

.copy-path-btn {
  margin-right: auto;
}

.chat-pop-btn {
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  color: var(--text-primary);
  font-size: 11.5px;
  font-weight: 550;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease, color var(--duration-fast) ease;
}
.chat-pop-btn.is-active,
.chat-pop-btn.is-accent {
  color: var(--accent-text);
  background: var(--accent-soft);
  border-color: var(--accent-border);
}

@media (hover: hover) and (pointer: fine) {
  .chat-topology-pill:hover {
    background: var(--bg-surface-hover);
    box-shadow: inset 0 0 0 1px var(--border-strong);
    color: var(--text-primary);
  }
  .chat-pop-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-strong);
  }
}
</style>
