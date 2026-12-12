<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { CornerDownLeft, MessageSquare, Search, X } from "@lucide/vue";

interface Session {
  title: string;
  project: string;
  time: string;
}

const props = defineProps<{ sessions: readonly Session[]; events: EventTarget }>();
const emit = defineEmits<{ choose: [title: string, index: number]; dismiss: [] }>();
const query = ref("");
const input = ref<HTMLInputElement>();
const results = computed(() => props.sessions.filter(({ title, project }) =>
  (title + " " + project).toLowerCase().includes(query.value.trim().toLowerCase()),
));

function clearSearch() {
  query.value = "";
  input.value?.focus();
}

function shortcut(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === "Escape") {
    if (query.value) clearSearch();
    else emit("dismiss");
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    input.value?.focus();
  }
}

const events = props.events;
onMounted(() => {
  events.addEventListener("reset-search", clearSearch);
  window.addEventListener("keydown", shortcut);
});
onUnmounted(() => {
  events.removeEventListener("reset-search", clearSearch);
  window.removeEventListener("keydown", shortcut);
});
</script>

<template>
  <section aria-label="会话搜索" class="picker flex min-h-0 w-full flex-col overflow-hidden rounded-2xl">
    <header class="flex items-center gap-3 px-4 py-3">
      <Search :size="19" aria-hidden="true" />
      <input ref="input" v-model="query" class="min-w-0 flex-1 rounded px-1 py-1 text-base"
             aria-label="搜索会话" placeholder="搜索会话或项目…" autocomplete="off" />
      <button class="rounded-md p-1.5" aria-label="关闭" @click="emit('dismiss')">
        <X :size="16" aria-hidden="true" />
      </button>
    </header>
    <h1 class="px-5 pt-4 pb-2 text-xs font-medium">最近会话</h1>
    <div class="min-h-0 overflow-y-auto px-2 pb-3">
      <button v-for="item in results" :key="sessions.indexOf(item)"
              class="flex w-full items-center gap-3 rounded-lg px-3 py-2.5 text-left"
              @click="emit('choose', item.title, sessions.indexOf(item))">
        <MessageSquare class="shrink-0" :size="16" aria-hidden="true" />
        <span class="min-w-0 flex-1">
          <strong class="block truncate font-medium">{{ item.title }}</strong>
          <small>{{ item.project }}</small>
        </span>
        <small class="shrink-0">{{ item.time }}</small>
      </button>
      <p v-if="!results.length" role="status" class="p-6 text-center">没有匹配的会话</p>
    </div>
    <footer class="flex items-center gap-2 px-5 py-3 text-xs">
      <span class="mr-auto">Auriga · 示例数据</span>
      <kbd>Tab</kbd> 切换 <CornerDownLeft :size="13" aria-hidden="true" /> 选择
    </footer>
  </section>
</template>
