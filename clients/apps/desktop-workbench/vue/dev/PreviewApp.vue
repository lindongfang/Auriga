<script setup lang="ts">
import { nextTick, ref } from "vue";
import { Search } from "@lucide/vue";
import SessionPicker from "./SessionPicker.vue";

const sessions = [
  { title: "工作台布局与焦点恢复", project: "Auriga", time: "刚刚" },
  { title: "检查流式消息渲染", project: "Auriga", time: "12 分钟前" },
  { title: "整理设计变量", project: "Design System", time: "昨天" },
];
const open = ref(true);
const trigger = ref<HTMLButtonElement>();
const selected = ref("");
const events = new EventTarget();

async function close(title?: string) {
  if (title) selected.value = title;
  open.value = false;
  await nextTick();
  trigger.value?.focus();
}
</script>

<template>
  <SessionPicker v-if="open" :sessions="sessions" :events="events" @choose="close" @dismiss="close()" />
  <section v-else class="text-center">
    <h1 class="mb-5 text-lg font-semibold">{{ selected || "Auriga" }}</h1>
    <button ref="trigger" class="inline-flex items-center gap-2 rounded-lg px-4 py-2" @click="open = true">
      <Search :size="16" aria-hidden="true" />搜索会话
    </button>
  </section>
</template>
