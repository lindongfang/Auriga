<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { ArrowUp, Bot, ChevronDown, GitBranch, Laptop, PanelRight, Terminal } from "@lucide/vue";
import type { Entry, Update } from "../../shared/entry";

const props = defineProps<{ entry: Entry; draft: string; messages: readonly Update[] }>();
const emit = defineEmits<{ edit: [text: string]; send: []; panel: []; tasks: [] }>();
const text = computed({ get: () => props.draft, set: (value) => emit("edit", value) });
const log = ref<HTMLElement>();
const question = ref<HTMLElement>();
const original = computed(() => props.entry.id === "1" && props.entry.node === "Jack-MacBook");
const choices = [
  ["暂停并等待确认（推荐）", "仅恢复只读分析"],
  ["先核对环境差异", "等待手动排查"],
];
const step = ref(0);
const answers = ref(["", ""]);
const done = ref(0);
function locate() {
  question.value?.scrollIntoView({ block: "nearest" });
}
onMounted(locate);
watch(() => [props.entry, props.messages.length], async () => {
  await nextTick();
  if (log.value) log.value.scrollTop = log.value.scrollHeight;
});
function enter(event: KeyboardEvent) {
  if (event.isComposing || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return;
  event.preventDefault();
  emit("send");
}
</script>

<template>
  <header class="bar chat-header">
    <div class="min-w-0 flex-1">
      <h1 class="flex items-center gap-1"><Terminal /><span class="truncate">{{ entry.title }}</span></h1>
      <small class="flex items-center gap-1"><Laptop />{{ entry.node }}<GitBranch />
        <span class="truncate">{{ entry.branch }}</span></small>
    </div>
    <span class="tag">示例数据</span>
    <button id="stage-toggle" class="icon" aria-label="切换协作区" @click="$emit('panel')"><PanelRight /></button>
  </header>
  <button v-if="original && done < 2" class="notice" @click="locate">
    <span>● {{ 2 - done }} 个问题待回答</span><span>定位问题 ↓</span>
  </button>
  <div ref="log" class="scroll messages">
    <div class="bubble"><code v-if="entry.id === '1'">＠DesktopWorkbenchApp.tsx · L9–15</code>
      <p>{{ entry.question }}</p>
    </div>
    <div class="activity">
      <Terminal /> 执行过程 <small>只读操作 4 次</small>
      <button @click="$emit('tasks')">本轮任务 2/3 <ChevronDown /></button>
      <Bot class="ml-auto" /><small>4 个子代理</small>
    </div>
    <p>{{ entry.answer }}</p>
    <div v-if="original" ref="question" class="decision">
      <h2>请确认恢复策略 <small>已确认 {{ done }}/2</small></h2>
      <template v-if="done < 2">
        <div class="flex gap-2 mt-2">
          <span class="tag" :class="{ highlight: !step }">1. 断连恢复</span>
          <span class="tag" :class="{ highlight: step }">2. 排查策略</span>
        </div>
        <p class="my-2 font-medium">{{ step ? '出现环境差异时，优先采取哪种排查方式？' : '远程节点重连后，默认如何处理暂停的回合？' }}</p>
        <button v-for="(option,i) in choices[step]" :key="option"
                :aria-pressed="(answers[step] || choices[step]?.[0]) === option" @click="answers[step] = option">
          <b>{{ option }}</b>
          <small v-if="!step" class="block">{{ i ? '允许继续读取，写入操作或执行命令前等待。' : '保留待处理的问题和审批，不自动重复执行操作。' }}</small>
        </button>
        <div class="flex items-center justify-between mt-2">
          <small>仅在示例中确认</small>
          <button class="confirm" @click="done++; step = 1">{{ step ? '完成示例' : '确认并继续  ›' }}</button>
        </div>
      </template>
      <p v-else role="status">示例已确认，未向宿主发送操作。</p>
    </div>
    <p v-for="(message,index) in messages" :key="index" :class="{ bubble: message.mine }">{{ message.text }}</p>
  </div>
  <div class="composer">
    <code v-if="original" class="tag highlight">＠DesktopWorkbenchApp.tsx · L9–15</code>
    <textarea v-model="text" rows="2" aria-label="消息草稿" placeholder="输入消息，在示例会话中预览…"
              @keydown.enter="enter" />
    <div class="flex items-center gap-2">
      <small class="tag">本地预览</small><small>不会发送到宿主</small>
      <button class="icon ml-auto send" :disabled="!draft.trim()" aria-label="发送示例消息" @click="$emit('send')">
        <ArrowUp />
      </button>
    </div>
  </div>
</template>
