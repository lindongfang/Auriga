<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { ArrowUp, AtSign, ListPlus, Paperclip, Square, X } from "@lucide/vue";
import RunOptions from "./RunOptions.vue";
import type { Turn } from "../../../actions/turn";

const props = defineProps<{ turn: Turn; ready: boolean }>();
defineEmits<{ locate: [path: string, target: EventTarget | null] }>();
const s = props.turn.state;
const input = ref<HTMLTextAreaElement>();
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

function insert() {
  const box = input.value!;
  box.focus();
  box.setRangeText(box.selectionStart && !/\s/.test(box.value[box.selectionStart - 1]!) ? " @" : "@",
    box.selectionStart, box.selectionEnd, "end");
  props.turn.edit(box.value);
  search();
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
  <div class="dock" role="group" aria-label="消息输入区">
    <RunOptions v-if="s.row.options" :options="s.row.options" :model="s.row.model" :permission="s.row.permissionMode"
                :effort="s.effort" :disabled="!ready || !turn.configurable()" :effort-disabled="!ready || s.locked"
                @change="turn.configure" @strength="turn.effort" />
    <div v-if="query" class="choices">
      <p v-if="!matches.length">{{ s.loading ? "正在查找文件…" : "没有匹配的文件" }}</p>
      <button v-for="(path, i) in matches" :key="path" :aria-pressed="i === index"
              @mousedown.prevent @click="choose(path)">{{ path }}</button>
    </div>
    <div v-if="s.attachments.length || s.references.length" class="chips">
      <template v-for="path in s.references" :key="path">
        <button v-if="/:L\d+/.test(path)" :disabled="s.locked" @click="$emit('locate', path, $event.currentTarget)">
          <span>@{{ path }}</span>
        </button>
        <button :disabled="s.locked" @click="turn.removeRef(path)">
          <span v-if="!/:L\d+/.test(path)">@{{ path }}</span><X aria-label="移除引用" />
        </button>
      </template>
      <button v-for="a in s.attachments" :key="a.blobId" :disabled="s.locked" @click="turn.remove(a.blobId)">
        <span>{{ a.name }}</span><X aria-label="移除附件" />
      </button>
    </div>
    <details v-if="s.revisionText && !s.reverting">
      <summary>查看上次编辑的正文</summary>
      <textarea data-testid="unsent-edit" aria-label="保留的编辑正文" readonly :value="s.revisionText" />
      <button :disabled="s.locked" @click="turn.clearRevision">清除这份副本</button>
    </details>
    <textarea data-testid="composer-input" ref="input" rows="2" aria-label="消息正文" placeholder="输入消息，@ 引用工作区文件" :value="s.text"
              :readonly="s.locked && !s.reverting" @input="turn.edit(input!.value); search()" @click="search" @paste="paste"
              @keydown="keydown" @compositionstart="composing = true; query = undefined"
              @compositionend="composing = false" @blur="query = undefined" />
    <div class="tools">
      <input ref="picker" type="file" multiple hidden aria-label="选择附件"
             @change="add(picker?.files); picker!.value = ''" />
      <button aria-label="添加附件" title="添加附件" :disabled="s.locked" @click="picker?.click()"><Paperclip /></button>
      <button aria-label="引用文件" title="引用文件" :disabled="s.locked" @click="insert"><AtSign /></button>
      <span v-if="running || s.row.queuedInputs">排队 {{ s.row.queuedInputs ?? 0 }}/3</span>
      <button v-if="s.uncertain" @click="turn.checked">已核对</button>
      <button class="main" :class="{ stop }" :disabled="blocked" @click="submit">
        <Square v-if="stop" /><ListPlus v-else-if="running" /><ArrowUp v-else />
        {{ stop ? "停止" : running ? "排队" : "发送" }}
      </button>
    </div>
    <p role="status">{{ s.uploading ? "正在上传…" : s.notice || (s.full && s.filled ? "排队已满，草稿已保留" : "") }}</p>
  </div>
</template>

<style scoped>
.dock { position: relative; margin: 8px auto 0; width: min(100%, var(--reading-width)); background: var(--bg-elevated);
  border: 1px solid var(--divider); border-radius: 16px; padding: 10px; box-shadow: 0 4px 18px var(--border-subtle); }
.dock:focus-within { border-color: var(--accent); }
textarea { display: block; width: 100%; resize: none; padding: 4px 6px; line-height: 1.6; user-select: text; }
textarea:focus { outline: none; }
.tools, .chips, button { display: flex; align-items: center; flex-wrap: wrap; gap: 4px; }
.tools, p { font-size: 12px; color: var(--text-muted); }
button { min-height: 32px; padding: 6px 8px; border-radius: 9px; cursor: pointer; }
button:hover, button[aria-pressed=true] { color: var(--accent); background: var(--row-selected); }
button:disabled { opacity: .55; cursor: default; }
svg { width: 16px; height: 16px; flex-shrink: 0; }
.main svg { color: inherit; }
.main { margin-left: auto; padding-inline: 14px; font-size: 13px; background: var(--accent); color: var(--on-accent); }
.main.stop { background: var(--warning); }
.chips { max-height: 72px; overflow: auto; }
.chips button { flex-wrap: nowrap; max-width: 100%; background: var(--bg-input); font-size: 12px; }
.chips span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.choices { position: absolute; bottom: 100%; inset-inline: 0; max-height: 32dvh; overflow: auto;
  background: var(--bg-elevated); border: 1px solid var(--divider); border-radius: 12px; padding: 6px; }
.choices button { width: 100%; text-align: left; overflow-wrap: anywhere; font-size: 13px; }
p:not(:empty) { padding: 4px 6px 0; }
</style>
