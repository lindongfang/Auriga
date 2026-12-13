<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { Copy, Pencil } from "@lucide/vue";
import { editable, messageTime } from "../../shared/messages";
import type { Message } from "../../models";
import type { Turn } from "../../actions/turn";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ item: Message; model?: string | null | undefined; turn?: Turn | undefined;
  revisionBlock?: string | null | undefined; forkable?: boolean }>();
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
  <div class="actions" :class="{ shown: feedback }">
    <time v-if="user && stamp">{{ stamp }}</time>
    <span v-if="!user && model">{{ model }}</span>
    <button v-if="item.text" aria-label="复制消息" title="复制消息" @click="copy"><Copy /></button>
    <button v-if="turn && user && item.subagentSessionId == null && item.promptStatus === 'cancelled_queued' && item.text.trim()"
            :disabled="!turn.canRefill(item)" aria-label="重新编辑未发送消息" @click="turn.refill(item)">
      <Pencil />放回输入框
    </button>
    <button v-if="editable(item) && revisionBlock != null" ref="trigger"
            :title="revisionBlock || '重新编辑'" :disabled="!!revisionBlock" @click="edit"><Pencil />重新编辑</button>
    <button v-if="!user && forkable" @click="$emit('fork', $event.currentTarget)">派生当前会话</button>
    <time v-if="!user && stamp">{{ stamp }}</time>
    <span v-if="feedback" role="status">{{ feedback }}</span>
  </div>
  <ModalFrame v-if="editing" title="重新编辑消息" :return-to="trigger ?? null"
              @cancel="confirming ? confirming = false : editing = false">
    <textarea v-model="draft" aria-label="编辑正文" rows="6" :readonly="confirming" />
    <p v-if="confirming">将回退本轮及后续对话，磁盘文件保持不变。只重发新正文，不附带历史附件或当前草稿。</p>
    <p v-if="blocked" role="alert">{{ blocked }}</p>
    <footer>
      <button @click="confirming ? confirming = false : editing = false">{{ confirming ? "返回编辑" : "取消" }}</button>
      <button :key="String(confirming)" class="primary" :disabled="!draft.trim() || !!blocked" @click="submit">
        {{ confirming ? "确认重新发送" : "下一步" }}
      </button>
    </footer>
  </ModalFrame>
</template>

<style scoped>
.actions, footer, button { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
.actions { margin-top: 4px; font-size: 12px; color: var(--text-muted); }
time { font-variant-numeric: tabular-nums; }
button { padding: 6px; border-radius: 6px; font-size: 13px; }
button svg { width: 14px; height: 14px; }
button:hover { background: var(--row-selected); color: var(--accent); }
button:disabled { opacity: .55; }
textarea { width: 100%; resize: vertical; max-height: 40dvh; border: 1px solid var(--divider); padding: 8px; border-radius: 8px; }
footer { margin-top: 14px; justify-content: flex-end; }
p { margin-top: 8px; font-size: 14px; color: var(--warning); }
.primary { background: var(--accent); color: var(--on-accent); padding-inline: 12px; }
</style>
