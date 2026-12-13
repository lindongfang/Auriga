<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { X } from "@lucide/vue";
import type { Timeline } from "../../models";
import { projectStage } from "./projection";

const props = defineProps<{ timeline: Timeline; page: string; inspect?: string | undefined }>();
defineEmits<{ close: []; select: [page: string] }>();
const { view, dispose } = projectStage(props.timeline.index, props.inspect);
const close = ref<HTMLButtonElement>();
const status = { completed: "完成", in_progress: "进行中", pending: "待处理", unknown: "未知" };
onMounted(() => close.value?.focus());
onBeforeUnmount(dispose);
</script>

<template>
  <div class="panel">
    <header><strong>{{ page }}</strong>
      <button ref="close" aria-label="关闭协作区" @click="$emit('close')"><X /></button>
    </header>
    <template v-if="inspect !== undefined">
      <p>仅显示已投影字段，未提供完整原始载荷。</p>
      <pre v-if="view.item"><code>{{ JSON.stringify(view.item, null, 2) }}</code></pre>
      <p v-else>当前记录不可用</p>
    </template>
    <template v-else>
      <nav>
        <button v-for="tab in ['任务','变更','子代理']" :key="tab" :aria-pressed="page === tab"
                @click="$emit('select', tab)">{{ tab }}</button>
      </nav>
      <p>仅显示已载入的会话记录</p>
      <template v-if="page === '任务'">
        <h3>{{ view.plan?.title }}</h3>
        <p v-if="!view.plan?.items.length">暂无任务清单</p>
        <div v-for="task in view.plan?.items" :key="task.id" class="entry">
          <small>{{ status[task.status] || "未知" }}</small>{{ task.text }}
        </div>
      </template>
      <template v-else-if="page === '变更'">
        <p v-if="!view.diffs.some(row => row.fileDiff?.files.length)">暂无文件变更</p>
        <div v-for="row in view.diffs" :key="row.itemKey">
          <details v-for="(file, i) in row.fileDiff?.files" :key="i">
            <summary>{{ file.path }}<small v-if="file.truncated">预览已截断</small></summary>
            <pre>{{ file.preview || "暂无预览" }}</pre>
          </details>
        </div>
      </template>
      <template v-else>
        <p v-if="!timeline.history?.subagentIndex.length">暂无子代理记录</p>
        <div v-for="agent in timeline.history?.subagentIndex" :key="agent.delegationId" class="entry">
          {{ agent.title || "未命名子代理" }}<small>{{ agent.status || "未知" }}</small>
        </div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.panel { min-height: 0; overflow: auto; padding: 12px; overflow-wrap: anywhere; }
header, nav, .entry { display: flex; align-items: center; gap: 8px; }
header { justify-content: space-between; font-weight: 600; }
button { padding: 7px 10px; }
nav { margin-block: 12px; }
button:hover { background: var(--bg-surface-hover); }
small { flex: none; color: var(--accent); }
p { color: var(--text-muted); margin: 12px 0; }
.entry, details { padding-block: 10px; border-top: 1px solid var(--divider); }
summary { cursor: pointer; }
pre { font: 12px/1.6 var(--font-mono); white-space: pre-wrap; user-select: text; }
</style>
