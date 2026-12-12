<script setup lang="ts">
import { computed, ref } from "vue";
import { ChevronDown, ChevronRight, Folder, GitBranch, MessageSquare, PanelLeft, Search } from "@lucide/vue";
import { keyOf, type Entry } from "../../shared/entry";

const props = defineProps<{ entries: readonly Entry[]; selected: Entry }>();
defineEmits<{ pick: [entry: Entry]; search: []; close: [] }>();
const filter = ref("全部");
const collapsed = ref(new Set<string>());
const group = (item: Entry) => item.node + "/" + item.project;
const nodes = computed(() => {
  const rows = props.entries.filter((item) => filter.value === "全部" || state(item) === filter.value);
  return [...new Set(rows.map((item) => item.node))].map((node) => {
    const items = rows.filter((item) => item.node === node);
    return { node, projects: [...new Set(items.map(group))].map((id) => ({
      id, items: items.filter((item) => group(item) === id),
    })) };
  });
});
function state(entry: Entry) {
  return entry.id === "1" ? "待处理" : entry.id === "2" ? "运行中" : "空闲";
}
function toggle(id: string) {
  if (!collapsed.value.delete(id)) collapsed.value.add(id);
}
</script>

<template>
  <header class="bar">
    <h2>目录</h2><small>全部节点</small>
    <button class="icon ml-auto" aria-label="收起会话栏" @click="$emit('close')"><PanelLeft /></button>
  </header>
  <button id="session-search" class="search" @click="$emit('search')">
    <Search /> 搜索会话… <kbd class="ml-auto">Ctrl + K</kbd>
  </button>
  <div class="filters">
    <button v-for="label in ['全部','待处理','运行中','空闲']" :key="label"
            :aria-pressed="filter === label" @click="filter = label">
      {{ label }} <small>{{ entries.filter((e) => label === '全部' || state(e) === label).length }}</small>
    </button>
  </div>
  <div class="scroll tree">
    <div v-for="{ node, projects } in nodes" :key="node" class="mb-5">
      <button class="tree-line font-semibold" :aria-expanded="!collapsed.has(node)" @click="toggle(node)">
        <component :is="collapsed.has(node) ? ChevronRight : ChevronDown" /><i class="dot" />{{ node }}
        <small v-if="node === entries[0]?.node" class="tag">本地</small>
      </button>
      <template v-if="!collapsed.has(node)">
        <div v-for="project in projects" :key="project.id" class="group-tree">
          <button class="tree-line" :aria-expanded="!collapsed.has(project.id)" @click="toggle(project.id)">
            <component :is="collapsed.has(project.id) ? ChevronRight : ChevronDown" />
            <Folder />{{ project.items[0]?.project }}
          </button>
          <div v-if="!collapsed.has(project.id)" class="group-tree">
            <button v-for="item in project.items" :key="keyOf(item)" class="session-row"
                    :aria-pressed="keyOf(item) === keyOf(selected)" @click="$emit('pick', item)">
              <span class="flex items-center gap-1"><MessageSquare /><b class="truncate">{{ item.title }}</b></span>
              <small class="flex items-center gap-1"><GitBranch /><span class="truncate">{{ item.branch }}</span>
                <span class="tag ml-auto shrink-0">{{ state(item) }}</span></small>
            </button>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
