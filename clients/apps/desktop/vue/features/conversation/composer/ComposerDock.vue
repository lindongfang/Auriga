<script setup lang="ts">
import PromptOptions from "./PromptOptions.vue";
import { computed, nextTick, ref, watch, watchPostEffect } from "vue";
import ComposerSelect from "./ComposerSelect.vue";
import SessionActions from "./SessionActions.vue";
import TaskProgress from "./TaskProgress.vue";
import AttachmentPreview from "./AttachmentPreview.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";
import { attachmentAccept } from "../../../shared/external";
import type { Turn } from "../../../actions/turn";
import type { Message } from "../../../models";
import { formatTokenExact, type ContextWindowMetrics } from "../../../shared/telemetry";

const props = defineProps<{
  turn: Turn; ready: boolean; contextUsage?: ContextWindowMetrics;
  plan: Message["planChecklist"]; planKey: string | null; planDone: number; forkable: boolean;
}>();
defineEmits<{ locate: [path: string, target: EventTarget | null]; fork: [origin: HTMLElement] }>();
const contextTipOpen = ref(false);
const contextPercent = computed(() =>
  props.contextUsage?.known ? Math.max(0, Math.min(100, props.contextUsage.percent)) : 0);
const s = props.turn.state;
const previewId = ref<string>();
const preview = computed(() => s.attachments.find(item => item.blobId === previewId.value));
function previewAttachment(event: MouseEvent, id: string) {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  previewId.value = id;
}
const input = ref<HTMLTextAreaElement>();
const models = computed(() => s.row.options?.models.map(id => ({ id, label: id })) ?? []);
const efforts = computed(() => [
  { id: "", label: "默认" },
  ...(s.row.options?.efforts.map(id => ({ id, label: id })) ?? []),
]);

async function restoreInputFocus() {
  const target = input.value;
  await nextTick();
  if (target?.isConnected && target === input.value && document.activeElement === document.body) {
    target.focus({ preventScroll: true });
  }
}

function fitDraft() {
  const box = input.value;
  if (!box) return;
  const scroll = box.scrollTop;
  box.style.height = "auto";
  box.style.height = box.scrollHeight + "px";
  box.scrollTop = scroll;
}

watch(() => s.text, fitDraft, { flush: "post" });
watchPostEffect(onCleanup => {
  const box = input.value;
  if (!box) return;
  let width = 0;
  let frame: number | undefined;
  const observer = new ResizeObserver(([entry]) => {
    if (!entry || entry.contentRect.width === width) return;
    width = entry.contentRect.width;
    if (frame !== undefined) cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      frame = undefined;
      fitDraft();
    });
  });
  observer.observe(box);
  onCleanup(() => {
    if (frame !== undefined) cancelAnimationFrame(frame);
    observer.disconnect();
  });
});
watch(() => s.refillCount, () => input.value?.focus(), { flush: "post" });
const picker = ref<HTMLInputElement>();
const query = ref<{ start: number; end: number; value: string }>();
const index = ref(0);
const composing = ref(false);
const matches = computed(() => (s.paths ?? []).filter(p =>
  p.toLowerCase().includes(query.value?.value.toLowerCase() ?? "")).slice(0, 20));
const running = computed(() => s.row.isRunning);
// 节点和会话已由上层挂载键隔离。重读期间短暂没有清单，保留同一轮的结束标记。
const endedPlanKey = ref<string | null>(null);
watch([() => props.planKey, () => props.plan, () => props.planDone, running], ([key, plan, done, active]) => {
  if (!key || !plan?.items.length) return;
  if (done !== plan.items.length) endedPlanKey.value = null;
  else if (!active) endedPlanKey.value = key;
}, { immediate: true });
const visiblePlan = computed(() =>
  props.plan?.items.length && props.planKey !== endedPlanKey.value ? props.plan : null);
const stop = computed(() => running.value && !s.filled);
const blocked = computed(() => !props.ready || s.locked || !!s.uploading || s.needsReselection || (!stop.value && (!s.filled || s.full)));
const configuringOnlyBlocked = computed(() =>
  s.configuring && props.ready && !s.draftLocked && !s.uploading && (stop.value || (s.filled && !s.full)));

function search() {
  const box = input.value!;
  const end = box.selectionStart;
  const match = box.value.slice(0, end).match(/(?:^|\s)@([^\s@]*)$/);
  query.value = undefined;
  if (!match || composing.value || s.draftLocked) return;
  const value = match[1] ?? "";
  query.value = { start: end - value.length - 1, end, value };
  index.value = 0;
  void props.turn.files();
}

async function choose(path: string) {
  const q = query.value;
  if (!q) return;
  props.turn.mention(path, s.text.slice(0, q.start) + s.text.slice(q.end));
  query.value = undefined;
  await nextTick();
  input.value?.focus();
  input.value?.setSelectionRange(q.start, q.start);
}

function submit() {
  query.value = undefined;
  if (!blocked.value && !composing.value) void props.turn.submit();
}

function keydown(event: KeyboardEvent) {
  if (event.isComposing || composing.value || event.keyCode === 229) {
    event.stopPropagation();
    return;
  }
  if (query.value && event.key === "Escape") {
    event.stopPropagation();
    event.preventDefault();
    query.value = undefined;
    return;
  }
  if (event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey &&
      event.key.toLowerCase() === "c" && stop.value && !blocked.value &&
      !window.getSelection()?.toString() && input.value?.selectionStart === input.value?.selectionEnd) {
    event.preventDefault();
    if (!event.repeat) submit();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  if (query.value && matches.value.length && ["ArrowDown", "ArrowUp"].includes(event.key)) {
    event.preventDefault();
    const n = matches.value.length;
    index.value = (index.value + (event.key === "ArrowDown" ? 1 : -1) + n) % n;
    input.value?.parentElement?.querySelectorAll(".choices button")[index.value]?.scrollIntoView({ block: "nearest" });
  }
  if (event.key !== "Enter") return;
  event.preventDefault();
  if (event.repeat) return;
  const choice = matches.value[index.value];
  if (query.value && choice) void choose(choice);
  else if (s.filled) submit();
}

function add(files?: FileList | null) {
  for (const file of Array.from(files ?? [])) void props.turn.attach(file);
}

function paste(event: ClipboardEvent) {
  if (!event.clipboardData?.files.length) return;
  event.preventDefault();
  add(event.clipboardData.files);
}
</script>

<template>
  <div class="dock-area">
    <div class="dock" :class="{ 'has-progress': visiblePlan }" role="group" aria-label="消息输入区">
      <TaskProgress v-if="visiblePlan && planKey" :key="planKey" :plan="visiblePlan" :done="planDone" />
      <div v-if="query" class="choices">
        <p v-if="!matches.length" class="choice-empty">{{ s.loading ? "正在查找文件…" : "没有匹配的文件" }}</p>
        <button v-for="(path, i) in matches" :key="path" class="mono" :aria-pressed="i === index"
                @mousedown.prevent @click="choose(path)">{{ path }}</button>
      </div>

      <div v-if="s.attachments.length || s.references.length" class="chips">
        <div v-for="path in s.references" :key="path" class="chip-pair">
          <button class="chip-jump mono" :title="'预览引用 · ' + path" :disabled="!ready || s.draftLocked"
                  @click="$emit('locate', path, $event.currentTarget)">
            <span>@{{ path }}</span>
          </button>
          <button class="chip-close" :aria-label="'移除引用 @' + path" :disabled="s.draftLocked" @click="turn.removeRef(path)">
            <WorkbenchIcon name="x" :size="11.5" />
          </button>
        </div>
        <div v-for="a in s.attachments" :key="a.blobId" class="chip-pair">
          <button class="chip-jump mono" :aria-label="'预览附件 ' + a.name + (a.lease === 'unconfirmed' ? ' · 需重新选择' : '')"
                  :title="'预览附件 · ' + a.name"
                  @click="previewAttachment($event, a.blobId)">
            <WorkbenchIcon name="paperclip" :size="11.5" />
            <span>{{ a.lease === 'unconfirmed' ? '需重新选择 · ' : '' }}{{ a.name }}</span>
          </button>
          <button class="chip-close" :aria-label="a.name + ' 移除附件'" :disabled="s.draftLocked" @click="turn.remove(a.blobId)">
            <WorkbenchIcon name="x" :size="11.5" />
          </button>
        </div>
      </div>
      <AttachmentPreview v-if="preview" :key="preview.blobId" :file="preview.file" :image="preview.image"
                         @close="previewId = undefined" />

      <details v-if="s.revisionText && !s.reverting" class="revision-backup">
        <summary>查看上次编辑的正文</summary>
        <textarea aria-label="保留的编辑正文" readonly :value="s.revisionText" />
        <button class="clear-rev" :disabled="s.draftLocked" @click="turn.clearRevision">清除这份副本</button>
      </details>

      <PromptOptions :turn="turn" :ready="ready" />
      <textarea ref="input" class="composer-input" rows="1" aria-label="消息正文" :placeholder="s.attachmentSummary && !s.references.length ? '将发送「' + s.attachmentSummary + '」' : '输入消息，@ 引用文件'"
                :value="s.text"
                :readonly="s.textLocked" @input="turn.edit(input!.value); search()" @click="search" @paste="paste"
                @keydown="keydown" @compositionstart="composing = true; query = undefined"
                @compositionend="composing = false" @blur="query = undefined" />

      <div class="tools">
        <div class="left-tools">
          <input ref="picker" type="file" multiple hidden aria-label="选择附件" :accept="attachmentAccept(s.row.images)"
                 @change="add(picker?.files); picker!.value = ''" />
          <button class="tool-btn plus-btn" aria-label="添加附件" title="添加附件" :disabled="s.draftLocked" @click="picker?.click()">
            <WorkbenchIcon name="plus" :size="15" />
          </button>
          <SessionActions v-if="s.row.harnessId" :key="JSON.stringify([s.row.generation, s.row.harnessId])"
                          :driver="s.row.harnessId" :forkable="forkable && ready" @fork="$emit('fork', $event)" />
          <template v-if="s.row.options">
            <ComposerSelect label="模型" :items="models" :value="s.row.model" :fallback="s.row.options.defaultModel"
                            :disabled="!ready || !turn.configurable()" :configuring="s.configuring"
                            @focus-lost="restoreInputFocus" @select="turn.configure('model', $event)" />
            <ComposerSelect v-if="s.row.options.efforts.length" label="推理强度" icon="sliders" :items="efforts"
                            :value="s.effort" :disabled="!ready || s.locked" :configuring="s.configuring"
                            :overridden="!!s.effort" @focus-lost="restoreInputFocus" @select="turn.effort" />
            <ComposerSelect label="权限模式" icon="shield" :items="s.row.options.permissions" :value="s.row.permissionMode"
                            :fallback="s.row.options.defaultPermission" :disabled="!ready || !turn.configurable()"
                            :configuring="s.configuring" @focus-lost="restoreInputFocus" @select="turn.configure('permissionMode', $event)" />
          </template>
        </div>

        <div class="right-tools">
          <button v-if="s.uncertain" class="verify-btn" @click="turn.checked">已核对</button>
          <div v-if="contextUsage" class="composer-context" :class="[contextUsage.level, { 'is-known': contextUsage.known }]"
               tabindex="0" :aria-label="'上下文窗口占用 ' + contextUsage.label"
               @mouseenter="contextTipOpen = true" @mouseleave="contextTipOpen = false"
               @keydown.esc="if (contextTipOpen) { $event.stopPropagation(); contextTipOpen = false }"
               @focus="contextTipOpen = true" @blur="contextTipOpen = false">
            <svg class="ctx-ring" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke-width="2" aria-hidden="true">
              <circle class="ctx-track" cx="8" cy="8" r="6.7" :stroke-dasharray="contextUsage.known ? undefined : '3 2'" />
              <circle v-if="contextUsage.known" class="ctx-fill" cx="8" cy="8" r="6.7" pathLength="100"
                      :stroke-dasharray="contextPercent + ' 100'" />
            </svg>
            <span class="ctx-pct">{{ contextUsage.label }}</span>
            <div v-if="contextTipOpen" class="composer-context-tip" role="tooltip">
              <div class="ctx-tip-head">
                <span>上下文窗口</span>
                <strong class="mono">{{ contextUsage.label }}</strong>
              </div>
              <template v-if="contextUsage.known">
                <dl class="ctx-tip-dl">
                  <dt>最近输入</dt>
                  <dd class="mono">{{ formatTokenExact(contextUsage.used) }} tok</dd>
                  <dt>窗口上限</dt>
                  <dd class="mono">{{ formatTokenExact(contextUsage.capacity) }} tok</dd>
                  <dt>预计剩余</dt>
                  <dd class="mono">{{ formatTokenExact(contextUsage.remaining) }} tok</dd>
                </dl>
                <p class="ctx-tip-note">按最近一次输入估算，未计入当前草稿。</p>
              </template>
              <p v-else class="ctx-tip-note">{{ contextUsage.note }}</p>
            </div>
          </div>
          <button class="main" :class="{ stop, 'is-configuring': configuringOnlyBlocked }"
                  :aria-label="stop ? '停止' : running ? '排队' : '发送'"
                  :title="stop ? '停止生成 (Ctrl+C)' : running ? '加入排队队列' : '发送消息 (Enter)'"
                  :disabled="blocked" @click="submit">
            <span v-if="stop" class="stop-sq" aria-hidden="true" />
            <WorkbenchIcon v-else-if="running" name="list-plus" :size="15" />
            <WorkbenchIcon v-else name="arrow-up" :size="16" />
          </button>
        </div>
      </div>

      <div class="dock-feedback">
        <span v-if="(s.row.queuedInputs ?? 0) > 0" class="queue-count" aria-live="polite">排队中 {{ s.row.queuedInputs }} 条</span>
        <p class="dock-status" role="status">{{ s.uploading ? "正在上传…" : s.notice || (s.full && s.filled ? "排队已满，草稿已保留" : "") }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.dock-area {
  flex-shrink: 0;
  padding: 8px 16px 14px;
  background: var(--bg-canvas);
}

@media (max-width: 767px) {
  .dock-area {
    padding: 6px 10px 10px;
  }
}

.dock {
  position: relative;
  margin: 0 auto;
  width: 100%;
  max-width: var(--reading-width);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 14px;
  display: flex;
  flex-direction: column;
  transition: border-color 140ms ease, box-shadow 140ms ease;
}

.dock:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.dock.has-progress {
  max-height: max(320px, 57dvh);
}

.has-progress .chips {
  min-height: 32px;
  max-height: 62px;
  margin-bottom: 8px;
}

.composer-input {
  display: block;
  width: 100%;
  min-height: 42px;
  max-height: 148px;
  overflow-y: auto;
  resize: none;
  padding: 10px 13px 6px;
  font-size: 14px;
  line-height: 1.52;
  color: var(--text-primary);
  background: transparent;
  border: 0;
  user-select: text;
}
.composer-input::placeholder {
  color: var(--text-muted);
}
.composer-input:focus {
  outline: none;
}

.choices {
  position: absolute;
  bottom: calc(100% + 6px);
  inset-inline: 0;
  z-index: var(--level-popover);
  max-height: 32dvh;
  overflow: auto;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  padding: 5px;
  box-shadow: var(--shadow-popover);
}

.choice-empty {
  margin: 0;
  padding: 8px 10px;
  font-size: 12px;
  color: var(--text-muted);
}

.choices button {
  width: 100%;
  min-height: 29px;
  padding: 5px 10px;
  border-radius: 6px;
  text-align: left;
  overflow-wrap: anywhere;
  font-size: 12px;
  color: var(--text-primary);
  display: flex;
  align-items: center;
}
.choices button[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent-text);
}

.chips {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  max-height: 80px;
  overflow: auto;
  padding: 8px 10px 0;
}

.chip-pair {
  display: inline-flex;
  align-items: center;
  max-width: min(280px, 100%);
  min-width: 0;
  height: 24px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}

.chip-jump {
  gap: 4px;
  height: 22px;
  padding: 0 6px;
  max-width: 100%;
  min-width: 0;
  display: inline-flex;
  align-items: center;
  color: var(--accent-text);
}
.chip-close {
  width: 20px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  border-left: 1px solid var(--border-hairline);
  flex-shrink: 0;
}

.chips span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.revision-backup {
  margin: 8px 10px 0;
  padding: 6px 9px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
}
.revision-backup summary {
  cursor: pointer;
  color: var(--text-secondary);
  font-weight: 550;
}
.revision-backup textarea {
  width: 100%;
  margin-top: 6px;
  padding: 6px 8px;
  border-radius: 6px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  resize: vertical;
}
.clear-rev {
  margin-top: 5px;
  height: 24px;
  padding: 0 8px;
  border-radius: 5px;
  font-size: 11.5px;
  color: var(--text-secondary);
  background: var(--bg-chrome);
}

.tools {
  container: composer / inline-size;
  display: flex;
  flex-shrink: 0;
  align-items: flex-end;
  justify-content: space-between;
  flex-wrap: nowrap;
  gap: 8px;
  padding: 5px 9px 8px;
  min-width: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.left-tools {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px 5px;
  min-width: 0;
  min-height: 30px;
  padding-block: 2px;
  flex: 1 1 0%;
}

.right-tools {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
  flex-wrap: nowrap;
  justify-content: flex-end;
  flex-shrink: 0;
}

.tool-btn {
  width: 26px;
  height: 26px;
  border-radius: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease, color var(--duration-fast) ease;
}

.verify-btn {
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

/* 对齐原型右下角上下文窗口环形占用指示器 */
.composer-context {
  position: relative;
  height: 28px;
  padding: 0 5px;
  border-radius: var(--radius-sm);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--context-tone);
  cursor: default;
  user-select: none;
  transition: background 120ms ease, color 120ms ease;
}
.composer-context.is-high {
  color: var(--context-tone-high);
}
.composer-context.is-critical {
  color: var(--context-tone-critical);
}
.composer-context:focus-visible {
  background: var(--bg-surface-hover);
}

.ctx-ring {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  transform: rotate(-90deg);
}

.ctx-track {
  stroke: var(--border-default);
}

.ctx-fill {
  stroke: currentColor;
}

.ctx-pct {
  font-variant-numeric: tabular-nums;
  line-height: 1;
}

.composer-context-tip {
  position: absolute;
  bottom: calc(100% + 8px);
  right: -28px;
  width: min(260px, calc(100cqi - 12px));
  padding: 12px 14px;
  border-radius: 12px;
  border: 1px solid var(--border-default);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
  font-size: 11.5px;
  font-weight: 400;
  color: var(--text-secondary);
}

.composer-context-tip::before {
  content: "";
  position: absolute;
  inset: 100% 0 auto;
  height: 10px;
}

.composer-context:has(.composer-context-tip)::after {
  content: "";
  position: absolute;
  z-index: var(--level-popover);
  left: 50%;
  bottom: calc(100% + 8px);
  width: 9px;
  height: 9px;
  background: var(--bg-elevated);
  border-right: 1px solid var(--border-default);
  border-bottom: 1px solid var(--border-default);
  transform: translate(-50%, 50%) rotate(45deg);
  pointer-events: none;
}

.ctx-tip-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 8px;
  margin-bottom: 8px;
  border-bottom: 1px solid var(--border-hairline);
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
}
.ctx-tip-head strong {
  color: var(--context-tone);
}
.composer-context.is-high .ctx-tip-head strong {
  color: var(--context-tone-high);
}
.composer-context.is-critical .ctx-tip-head strong {
  color: var(--context-tone-critical);
}

.ctx-tip-dl {
  margin: 0;
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 8px;
  font-size: 11.5px;
}
.ctx-tip-dl dt {
  color: var(--text-muted);
  font-weight: 500;
}
.ctx-tip-dl dd {
  margin: 0;
  color: var(--text-primary);
  text-align: right;
  word-break: normal;
  overflow-wrap: anywhere;
  min-width: 0;
}

.ctx-tip-note {
  margin: 10px 0 0;
  font-size: 11px;
  line-height: 1.5;
  color: var(--text-muted);
}

@container composer (max-width: 560px) {
  .left-tools {
    gap: 5px 4px;
  }
  .right-tools {
    gap: 5px;
  }
  .composer-context {
    padding-inline: 3px;
    gap: 4px;
    font-size: 12px;
  }
}

@container conversation (max-width: 520px) {
  .left-tools {
    gap: 5px 3px;
  }
  .tools {
    padding-inline: 6px;
    gap: 5px 4px;
  }
}

.main {
  width: 30px;
  height: 30px;
  padding: 0;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--accent-solid);
  color: var(--on-accent);
  transition: transform var(--duration-fast) ease, background var(--duration-fast) ease, opacity var(--duration-fast) ease;
}
.main:disabled {
  opacity: 0.38;
  cursor: not-allowed;
  transform: none;
}
.main.is-configuring:disabled {
  opacity: 1;
  cursor: progress;
  transition: opacity 150ms ease 180ms, transform 120ms ease, background 120ms ease;
}
.main.stop {
  background: var(--rose-solid);
  color: var(--on-rose);
}

.stop-sq {
  width: 10px;
  height: 10px;
  border-radius: 2px;
  background: currentColor;
}

.dock-feedback {
  display: flex;
  flex-shrink: 0;
  align-items: baseline;
  flex-wrap: wrap;
  min-width: 0;
}
.queue-count {
  padding: 0 0 8px 12px;
  color: var(--text-secondary);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.dock-status {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.4;
  color: var(--amber-text);
}
.dock-status:empty {
  display: none;
}
.dock-status:not(:empty) {
  padding: 0 12px 8px;
}

@media (hover: hover) and (pointer: fine) {
  .choices button:hover {
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  .chip-jump:hover:not(:disabled),
  .chip-close:hover:not(:disabled),
  .clear-rev:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .tool-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }
  .composer-context:hover {
    background: var(--bg-surface-hover);
  }
  .main:not(.stop):hover:not(:disabled) {
    background: var(--accent-solid-hover);
    transform: translateY(-1px);
  }
}
</style>
