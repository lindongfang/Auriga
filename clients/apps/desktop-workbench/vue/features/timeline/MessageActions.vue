<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { editable, messageTime } from "../../shared/messages";
import type { Message } from "../../models";
import type { Turn } from "../../actions/turn";
import ModalFrame from "../../ui/ModalFrame.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ item: Message; model?: string | null | undefined; turn?: Turn | undefined;
  revisionBlock?: string | null | undefined; forkable?: boolean; alignEnd?: boolean }>();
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
  <div class="actions" :class="{ shown: feedback, 'is-end': alignEnd }">
    <time v-if="user && stamp" class="mono" :title="item.createdAtMs ? new Date(item.createdAtMs).toLocaleString() : undefined">{{ stamp }}</time>
    <span v-if="!user && model" class="model-tag mono" :title="model">{{ model }}</span>
    <span class="action-btns">
      <button v-if="item.text" class="act-btn icon-only" aria-label="复制消息" title="复制消息" @click="copy">
        <WorkbenchIcon name="copy" :size="13" />
      </button>
      <button v-if="turn && user && item.subagentSessionId == null && item.promptStatus === 'cancelled_queued' && item.text.trim()"
              class="act-btn" :disabled="!turn.canRefill(item)" aria-label="重新编辑未发送消息" @click="turn.refill(item)">
        <WorkbenchIcon name="rotate-ccw" :size="11.5" />放回输入框
      </button>
      <button v-if="editable(item) && revisionBlock != null" ref="trigger" class="act-btn"
              :title="revisionBlock || '重新编辑'" :disabled="!!revisionBlock" @click="edit">
        <WorkbenchIcon name="edit" :size="12" />重新编辑
      </button>
      <button v-if="!user && forkable" class="act-btn" @click="$emit('fork', $event.currentTarget)">
        <WorkbenchIcon name="git-fork" :size="12" />派生当前会话
      </button>
    </span>
    <time v-if="!user && stamp" class="mono" :title="item.createdAtMs ? new Date(item.createdAtMs).toLocaleString() : undefined">{{ stamp }}</time>
    <span v-if="feedback" class="copy-toast" role="status">{{ feedback }}</span>
  </div>

  <ModalFrame v-if="editing" title="重新编辑消息" :return-to="trigger ?? null"
              @cancel="confirming ? confirming = false : editing = false">
    <textarea v-model="draft" class="edit-textarea" aria-label="编辑正文" rows="6" :readonly="confirming" />
    <p v-if="confirming" class="revert-warn">将回退本轮及后续对话，磁盘文件保持不变。只重发新正文，不附带历史附件或当前草稿。</p>
    <p v-if="blocked" class="revert-alert" role="alert">{{ blocked }}</p>
    <footer>
      <button class="btn-secondary" @click="confirming ? confirming = false : editing = false">{{ confirming ? "返回编辑" : "取消" }}</button>
      <button :key="String(confirming)" class="btn-primary" :disabled="!draft.trim() || !!blocked" @click="submit">
        {{ confirming ? "确认重新发送" : "下一步" }}
      </button>
    </footer>
  </ModalFrame>
</template>

<style scoped>
.actions {
  margin-top: 2px;
  min-height: 24px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 8px;
  font-size: 11.5px;
  color: var(--text-muted);
  transition: opacity 120ms ease;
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

time {
  font-size: 11.5px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.model-tag {
  max-width: 24ch;
  height: 20px;
  padding: 0 6px;
  border-radius: 5px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: 11px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
}

.act-btn {
  min-width: 24px;
  height: 24px;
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
.act-btn:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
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
  resize: vertical;
  max-height: 40dvh;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 13px;
  line-height: 1.6;
  outline: none;
}
.edit-textarea:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.revert-warn,
.revert-alert {
  margin: 10px 0 0;
  padding: 9px 11px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.revert-alert {
  color: var(--danger-text);
  background: var(--rose-soft);
  border-color: var(--rose-border);
}

footer {
  margin-top: 14px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
