<script setup lang="ts">
import { computed, nextTick, ref, watch, watchPostEffect } from "vue";
import ComposerSelect from "./ComposerSelect.vue";
import AttachmentPreview from "./AttachmentPreview.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";
import type { Turn } from "../../../actions/turn";
import { formatTokenExact, formatTokenShort, type ContextWindowMetrics } from "../../../shared/telemetry";

const props = defineProps<{ turn: Turn; ready: boolean; contextUsage?: ContextWindowMetrics }>();
defineEmits<{ locate: [path: string, target: EventTarget | null] }>();
const RING_CIRCUMFERENCE = 56.55;
const contextTipOpen = ref(false);
const ringOffset = computed(() => {
  const pct = props.contextUsage?.known ? Math.max(0, Math.min(100, props.contextUsage.percent)) : 0;
  return Number((RING_CIRCUMFERENCE * (1 - pct / 100)).toFixed(2));
});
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
  const observer = new ResizeObserver(([entry]) => {
    if (!entry || entry.contentRect.width === width) return;
    width = entry.contentRect.width;
    fitDraft();
  });
  observer.observe(box);
  onCleanup(() => observer.disconnect());
});
watch(() => s.refillCount, () => input.value?.focus(), { flush: "post" });
const picker = ref<HTMLInputElement>();
const query = ref<{ start: number; end: number; value: string }>();
const index = ref(0);
const composing = ref(false);
const matches = computed(() => (s.paths ?? []).filter(p =>
  p.toLowerCase().includes(query.value?.value.toLowerCase() ?? "")).slice(0, 20));
const running = computed(() => s.row.isRunning);
const stop = computed(() => running.value && !s.filled);
const blocked = computed(() => !props.ready || s.locked || !!s.uploading || (!stop.value && (!s.filled || s.full)));

function search() {
  const box = input.value!;
  const end = box.selectionStart;
  const match = box.value.slice(0, end).match(/(?:^|\s)@([^\s@]*)$/);
  query.value = undefined;
  if (!match || composing.value || s.locked) return;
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
    <div class="dock" role="group" aria-label="消息输入区">
      <div v-if="query" class="choices">
        <p v-if="!matches.length" class="choice-empty">{{ s.loading ? "正在查找文件…" : "没有匹配的文件" }}</p>
        <button v-for="(path, i) in matches" :key="path" class="mono" :aria-pressed="i === index"
                @mousedown.prevent @click="choose(path)">{{ path }}</button>
      </div>

      <div v-if="s.attachments.length || s.references.length" class="chips">
        <div v-for="path in s.references" :key="path" class="chip-pair">
          <button class="chip-jump mono" :title="'预览引用 · ' + path" :disabled="!ready || s.locked"
                  @click="$emit('locate', path, $event.currentTarget)">
            <span>@{{ path }}</span>
          </button>
          <button class="chip-close" :aria-label="'移除引用 @' + path" :disabled="s.locked" @click="turn.removeRef(path)">
            <WorkbenchIcon name="x" :size="11.5" />
          </button>
        </div>
        <div v-for="a in s.attachments" :key="a.blobId" class="chip-pair">
          <button class="chip-jump mono" :aria-label="'预览附件 ' + a.name" :title="'预览附件 · ' + a.name"
                  @click="previewAttachment($event, a.blobId)">
            <WorkbenchIcon name="paperclip" :size="11.5" />
            <span>{{ a.name }}</span>
          </button>
          <button class="chip-close" :aria-label="a.name + ' 移除附件'" :disabled="s.locked" @click="turn.remove(a.blobId)">
            <WorkbenchIcon name="x" :size="11.5" />
          </button>
        </div>
      </div>
      <AttachmentPreview v-if="preview" :key="preview.blobId" :file="preview.file" :image="preview.image"
                         @close="previewId = undefined" />

      <details v-if="s.revisionText && !s.reverting" class="revision-backup">
        <summary>查看上次编辑的正文</summary>
        <textarea aria-label="保留的编辑正文" readonly :value="s.revisionText" />
        <button class="clear-rev" :disabled="s.locked" @click="turn.clearRevision">清除这份副本</button>
      </details>

      <textarea ref="input" class="composer-input" rows="1" aria-label="消息正文" placeholder="输入消息，@ 引用文件" :value="s.text"
                :readonly="s.locked" @input="turn.edit(input!.value); search()" @click="search" @paste="paste"
                @keydown="keydown" @compositionstart="composing = true; query = undefined"
                @compositionend="composing = false" @blur="query = undefined" />

      <div class="tools">
        <div class="left-tools">
          <input ref="picker" type="file" multiple hidden aria-label="选择附件"
                 @change="add(picker?.files); picker!.value = ''" />
          <button class="tool-btn plus-btn" aria-label="添加附件" title="添加附件" :disabled="s.locked" @click="picker?.click()">
            <WorkbenchIcon name="plus" :size="15" />
          </button>
          <template v-if="s.row.options">
            <ComposerSelect label="模型" :items="models" :value="s.row.model" :fallback="s.row.options.defaultModel"
                            :disabled="!ready || !turn.configurable()" @select="turn.configure('model', $event)" />
            <ComposerSelect v-if="s.row.options.efforts.length" label="推理强度" icon="sliders" :items="efforts"
                            :value="s.effort" :disabled="!ready || s.locked" :overridden="!!s.effort" @select="turn.effort" />
            <ComposerSelect label="权限模式" icon="shield" :items="s.row.options.permissions" :value="s.row.permissionMode"
                            :fallback="s.row.options.defaultPermission" :disabled="!ready || !turn.configurable()"
                            @select="turn.configure('permissionMode', $event)" />
          </template>
        </div>

        <div class="right-tools">
          <span v-if="running || s.row.queuedInputs" class="queue-pill mono">排队 {{ s.row.queuedInputs ?? 0 }}/3</span>
          <button v-if="s.uncertain" class="verify-btn" @click="turn.checked">已核对</button>
          <div v-if="contextUsage" class="composer-context" :class="[contextUsage.level, { 'is-known': contextUsage.known }]"
               tabindex="0" :aria-label="'上下文窗口占用 ' + contextUsage.label"
               @mouseenter="contextTipOpen = true" @mouseleave="contextTipOpen = false"
               @keydown.esc="if (contextTipOpen) { $event.stopPropagation(); contextTipOpen = false }"
               @focus="contextTipOpen = true" @blur="contextTipOpen = false">
            <svg class="ctx-ring" viewBox="0 0 24 24" width="15" height="15" aria-hidden="true">
              <circle class="ctx-track" cx="12" cy="12" r="9" fill="none" stroke-width="2.7" />
              <circle v-if="contextUsage.known" class="ctx-fill" cx="12" cy="12" r="9" fill="none" stroke-width="2.7"
                      stroke-linecap="round" :stroke-dasharray="RING_CIRCUMFERENCE" :stroke-dashoffset="ringOffset" />
            </svg>
            <span class="ctx-pct">{{ contextUsage.label }}</span>
            <div v-if="contextTipOpen" class="composer-context-tip" role="tooltip">
              <div class="ctx-tip-head">
                <span>上下文窗口</span>
                <b class="mono">{{ contextUsage.known ? contextUsage.label : "待上报" }}</b>
              </div>
              <template v-if="contextUsage.known">
                <div class="ctx-bar-track" aria-hidden="true">
                  <span class="ctx-bar-fill" :class="contextUsage.level" :style="{ width: Math.min(100, contextUsage.percent) + '%' }" />
                </div>
                <div class="ctx-tip-row">
                  <span>最近输入</span>
                  <b class="mono">{{ formatTokenExact(contextUsage.used) }} tok</b>
                </div>
                <div class="ctx-tip-row">
                  <span>窗口上限</span>
                  <b class="mono">{{ formatTokenShort(contextUsage.capacity) }} ({{ formatTokenExact(contextUsage.capacity) }})</b>
                </div>
                <div class="ctx-tip-row">
                  <span>预计剩余</span>
                  <b class="mono">{{ formatTokenShort(contextUsage.remaining) }} tok</b>
                </div>
              </template>
              <p v-else class="ctx-tip-note">{{ contextUsage.note }}</p>
            </div>
          </div>
          <button class="main" :class="{ stop }"
                  :aria-label="stop ? '停止' : running ? '排队' : '发送'"
                  :title="stop ? '停止生成 (Ctrl+C)' : running ? '加入排队队列' : '发送消息 (Enter)'"
                  :disabled="blocked" @click="submit">
            <span v-if="stop" class="stop-sq" aria-hidden="true" />
            <WorkbenchIcon v-else-if="running" name="list-plus" :size="15" />
            <WorkbenchIcon v-else name="arrow-up" :size="16" />
          </button>
        </div>
      </div>

      <p class="dock-status" role="status">{{ s.uploading ? "正在上传…" : s.notice || (s.full && s.filled ? "排队已满，草稿已保留" : "") }}</p>
    </div>
  </div>
</template>

<style scoped>
.dock-area {
  flex-shrink: 0;
  padding: 8px 16px 14px;
  background: var(--bg-canvas);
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
.choices button:hover,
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
.chip-jump:hover:not(:disabled),
.chip-close:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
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
.clear-rev:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.tools {
  container: composer / inline-size;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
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
  gap: 5px;
  min-width: 0;
  flex: 1;
}

.right-tools {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 100%;
  flex-wrap: wrap;
  justify-content: flex-end;
  flex-shrink: 0;
  margin-left: auto;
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
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.tool-btn:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.queue-pill {
  height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-pill);
  display: inline-flex;
  align-items: center;
  font-size: 11px;
  font-weight: 550;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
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
  color: var(--text-muted);
  cursor: default;
  user-select: none;
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.composer-context.is-known {
  color: var(--context-tone);
}
.composer-context.is-high {
  color: var(--context-tone-high);
}
.composer-context.is-critical {
  color: var(--context-tone-critical);
}
.composer-context:hover,
.composer-context:focus-visible {
  background: var(--bg-surface-hover);
}

.ctx-ring {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
}

.ctx-track {
  stroke: var(--border-strong);
  opacity: 0.55;
}

.ctx-fill {
  stroke: currentColor;
  transform: rotate(-90deg);
  transform-origin: 50% 50%;
  transition: stroke-dashoffset 220ms ease;
}

.ctx-pct {
  font-variant-numeric: tabular-nums;
  line-height: 1;
}
.composer-context.is-high .ctx-pct {
  color: var(--amber-text);
  font-weight: 650;
}
.composer-context.is-critical .ctx-pct {
  color: var(--danger-text);
  font-weight: 650;
}

.composer-context-tip {
  position: absolute;
  bottom: calc(100% + 8px);
  right: -28px;
  width: min(260px, calc(100cqi - 12px));
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
  display: flex;
  flex-direction: column;
  gap: 6px;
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
  font-size: 12px;
  font-weight: 650;
  color: var(--text-primary);
}

.ctx-bar-track {
  width: 100%;
  height: 5px;
  border-radius: 999px;
  background: var(--bg-chrome);
  overflow: hidden;
}

.ctx-bar-fill {
  display: block;
  height: 100%;
  border-radius: 999px;
  background: var(--context-tone);
  transition: width 200ms ease;
}
.ctx-bar-fill.is-high {
  background: var(--context-tone-high);
}
.ctx-bar-fill.is-critical {
  background: var(--context-tone-critical);
}

.ctx-tip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.ctx-tip-row b {
  font-weight: 600;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.ctx-tip-note {
  margin: 0;
  font-size: 11px;
  line-height: 1.45;
  color: var(--text-muted);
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
  transition: transform 120ms ease, background 120ms ease, opacity 120ms ease;
}
.main:not(.stop):hover:not(:disabled) {
  background: var(--accent-solid-hover);
  transform: translateY(-1px);
}
.main:disabled {
  opacity: 0.38;
  cursor: not-allowed;
  transform: none;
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
</style>
