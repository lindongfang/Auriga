<script setup lang="ts">
import { computed, ref } from "vue";
import { Bot, CheckCircle2, ChevronDown, ChevronRight, File, Folder, Minus, Search } from "@lucide/vue";

import type { Workspace } from "../../models";

const props = defineProps<{ page: string; workspace: Workspace }>();
defineEmits<{ change: [page: string]; close: [] }>();
const query = ref("");
const folded = ref(new Set<string>());
const groups = computed(() => props.workspace.folders.map(([name, ...items]) => ({
  name, files: items.filter((file) => file.toLowerCase().includes(query.value.trim().toLowerCase())),
})).filter(({ files }) => files.length));
function toggle(name: string) {
  if (!folded.value.delete(name)) folded.value.add(name);
}
</script>

<template>
  <header class="bar"><h2>{{ page }}</h2>
    <button id="stage-close" class="icon ml-auto" aria-label="关闭协作区" @click="$emit('close')"><Minus /></button>
  </header>
  <div class="compact-tabs filters">
    <button v-for="name in ['文件','任务','子代理']" :key="name" :aria-pressed="page === name"
            @click="$emit('change', name)">{{ name }}</button>
  </div>
  <template v-if="page === '文件'">
    <label class="search"><Search /><input v-model="query" aria-label="搜索文件" placeholder="搜索文件…" /></label>
    <div class="scroll tree">
      <div v-for="{ name, files } in groups" :key="name" class="mb-2">
        <button class="tree-line" :aria-expanded="!folded.has(name)" @click="toggle(name)">
          <component :is="folded.has(name) ? ChevronRight : ChevronDown" /><Folder /><b class="truncate">{{ name }}</b>
        </button>
        <div v-if="!folded.has(name)" class="group-tree">
          <div v-for="file in files" :key="file" class="tree-line"><File />
            <span class="truncate" :title="file">{{ file }}</span>
          </div>
        </div>
      </div>
      <p v-if="!groups.length">没有匹配的文件</p>
    </div>
  </template>
  <div v-else-if="page === '任务'" class="scroll p-4">
    <h3>{{ workspace.title }}</h3>
    <p v-for="task in workspace.tasks" :key="task.name" class="tree-line">
      <CheckCircle2 v-if="task.complete" class="positive" />{{ task.name }}
    </p>
  </div>
  <div v-else class="scroll p-4"><h3>协作成员</h3>
    <p v-for="{ name, state } in workspace.agents" :key="name" class="tree-line">
      <Bot />{{ name }}<small class="ml-auto">{{ state }}</small>
    </p>
  </div>
</template>
