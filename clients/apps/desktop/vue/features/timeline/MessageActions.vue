<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { editable, messageTime } from "../../shared/messages";
import type { Message } from "../../models";
import type { Turn } from "../../actions/turn";
import ModalFrame from "../../ui/ModalFrame.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ item: Message; model?: string | null | undefined; turn?: Turn | undefined;
  revisionBlock?: string | null | undefined; forkable?: boolean; alignEnd?: boolean; interim?: boolean }>();
defineEmits<{ fork: [origin: EventTarget | null] }>();
const user = computed(() => props.item.kind === "user_prompt");
const stamp = computed(() => messageTime(props.item.createdAtMs));
const feedback = ref("");
let ticket = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
function reset() {
  ticket++;
  clearTimeout(timer);
  feedback.value = "";
}
watch(() => props.item, reset);
onBeforeUnmount(reset);
async function copy() {
  reset();
  const current = ticket;
  let notice = "已复制";
  try { await navigator.clipboard.writeText(props.item.text); }
  catch { notice = "复制失败，请手动选择正文"; }
  if (current !== ticket) return;
  feedback.value = notice;
  timer = setTimeout(reset, 2500);
}

const editing = ref(false);
const confirming = ref(false);
const draft = ref("");
const trigger = ref<HTMLButtonElement>();
let original: Message;
let generation = "";
function edit() {
  if (!props.turn || props.revisionBlock !== "") return;
  original = props.item;
  generation = props.turn.state.row.generation ?? "";
  draft.value = original.text;
  confirming.value = false;
  editing.value = true;
}
const blocked = computed(() => {
  if (!editing.value) return "";
  if (props.item !== original || props.turn?.state.row.generation !== generation) return "原消息已变化，请重新打开";
  return props.revisionBlock ?? "当前会话无法回退";
});
function submit() {
  if (blocked.value || !draft.value.trim() || !props.turn) return;
  if (!confirming.value) {
    confirming.value = true;
    return;
  }
  void props.turn.revision.send(original, generation, draft.value);
  editing.value = false;
}
</script>

<template>
  <div class="actions" :class="{ shown: feedback, 'is-end': alignEnd, 'is-interim': interim }">
    <time v-if="user && stamp" class="msg-meta mono" :title="item.createdAtMs ? new Date(item.createdAtMs).toLocaleString() : undefined">{{ stamp }}</time>
    <span v-if="!user && !interim && model" class="model-tag mono" :title="model">{{ model }}</span>
    <span class="action-btns">
      <button v-if="item.text" type="button" class="act-btn icon-only" aria-label="复制消息" title="复制消息" @click="copy">
        <WorkbenchIcon name="copy" :size="13" />
      </button>
      <button v-if="editable(item) && revisionBlock != null" ref="trigger" type="button" class="act-btn"
              aria-label="重新编辑" :title="revisionBlock || '回退该轮对话并重新编辑（不改动磁盘文件）'" :disabled="!!revisionBlock" @click="edit">
        <WorkbenchIcon name="edit" :size="12" /><span aria-hidden="true">编辑</span>
      </button>
      <button v-if="!user && forkable" type="button" class="act-btn"
              aria-label="派生当前会话" title="从当前会话末尾创建新会话" @click="$emit('fork', $event.currentTarget)">
        <WorkbenchIcon name="git-fork" :size="12" /><span aria-hidden="true">Fork</span>
      </button>
    </span>
    <time v-if="!user && stamp" class="msg-meta mono" :title="item.createdAtMs ? new Date(item.createdAtMs).toLocaleString() : undefined">{{ stamp }}</time>
    <span v-if="feedback" class="copy-toast" role="status">{{ feedback }}</span>
  </div>

  <ModalFrame v-if="editing" title="重新编辑消息" :return-to="trigger ?? null"
              @cancel="confirming ? confirming = false : editing = false">
    <textarea v-model="draft" class="edit-textarea" aria-label="编辑正文" rows="5" :readonly="confirming" />
    <div v-if="confirming" class="revert-warn">
      <WorkbenchIcon name="alert-triangle" :size="14" class="warn-ico" />
      <span>将回退本轮及后续对话，<strong>磁盘文件保持不变。</strong>只重发新正文，不附带历史附件或当前草稿。</span>
    </div>
    <p v-if="blocked" class="revert-alert" role="alert">{{ blocked }}</p>
    <footer>
      <button type="button" class="btn-secondary" @click="confirming ? confirming = false : editing = false">{{ confirming ? "返回编辑" : "取消" }}</button>
      <button :key="String(confirming)" type="button" class="btn-primary" :disabled="!draft.trim() || !!blocked" @click="submit">
        {{ confirming ? "确认重新发送" : "下一步" }}
      </button>
    </footer>
  </ModalFrame>
</template>

<style scoped>
.actions {
  min-height: 22px;
  max-width: 100%;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 8px;
  color: var(--text-muted);
  opacity: var(--msg-actions-opacity, 1);
  transition: opacity 120ms ease;
}

.actions:not(.is-end) {
  padding-inline: 6px;
}

.actions.shown {
  opacity: 1;
}

.actions.is-end {
  justify-content: flex-end;
}

.action-btns {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px;
}

.msg-meta {
  display: inline-flex;
  align-items: center;
  min-width: 0;
  max-width: 100%;
  font-size: 11.5px;
  white-space: nowrap;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.model-tag {
  max-width: 28ch;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: 11px;
  color: var(--text-muted);
}

.act-btn {
  min-width: 24px;
  height: 22px;
  padding: 0 5px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}
.act-btn.icon-only {
  width: 24px;
  padding: 0;
}
.act-btn:focus-visible:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}
.act-btn:disabled {
  opacity: 0.42;
  cursor: not-allowed;
}

@media (hover: hover) and (pointer: fine) {
  .act-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .act-btn:disabled:hover {
    color: var(--text-muted);
    background: transparent;
  }
}

.copy-toast {
  padding: 1px 7px;
  border-radius: var(--radius-pill);
  font-size: 11px;
  font-weight: 550;
  color: var(--emerald-text);
  background: var(--emerald-soft);
}

.edit-textarea {
  width: 100%;
  min-height: 112px;
  max-height: min(40vh, 420px);
  overflow-y: auto;
  resize: vertical;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 14px;
  line-height: 1.65;
  outline: none;
}
.edit-textarea:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.revert-warn,
.revert-alert {
  margin: 8px 0 0;
  padding: 7px 10px;
  border-radius: 8px;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
  display: flex;
  align-items: flex-start;
  gap: 6px;
}

.warn-ico {
  flex-shrink: 0;
  margin-top: 1px;
}

.revert-alert {
  color: var(--danger-text);
  background: var(--rose-soft);
  border-color: var(--rose-border);
}

footer {
  margin-top: 10px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 6px;
}
</style>
