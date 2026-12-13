<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { X } from "@lucide/vue";
import type { Timeline } from "../../models";
import type { Management } from "../sessions";
import FileBrowser from "./FileBrowser.vue";
import type { Snapshot } from "./files";
import { projectStage } from "./projection";

const props = defineProps<{ timeline: Timeline; page: string; session: string; actions: Management; target?: string | undefined; inspect?: string | undefined }>();
defineEmits<{ close: []; cited: []; select: [page: string] }>();
const { view, dispose } = projectStage(props.timeline.index, props.inspect);
const browser = ref<InstanceType<typeof FileBrowser>>();
defineExpose({ escape: () => browser.value?.escape() });
const close = ref<HTMLButtonElement>();
const snapshot = shallowRef<{ files: Snapshot[]; index: number }>();
let source: HTMLElement | undefined;
function review(event: Event, files: Snapshot[], index: number) {
  if (event.currentTarget instanceof HTMLElement) source = event.currentTarget;
  snapshot.value = { files, index };
}
function back() {
  snapshot.value = undefined;
  void nextTick(() => source?.focus());
}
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
      <nav v-if="!snapshot">
        <button v-for="tab in ['文件','任务','变更','子代理']" :key="tab" :aria-pressed="page === tab"
                @click="$emit('select', tab)">{{ tab }}</button>
      </nav>
      <FileBrowser ref="browser" v-if="page === '文件' || (page === '变更' && snapshot)" :session="session" :actions="actions"
                   :history="page === '变更' ? snapshot : undefined" :target="target" @back="back" @cited="$emit('cited')" />
      <div v-if="page !== '文件'" v-show="!snapshot">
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
            <button v-if="row.fileDiff" @click="review($event, row.fileDiff.files, i)">审阅快照</button>
          </details>
        </div>
      </template>
      <template v-else>
        <p v-if="!timeline.history?.subagentIndex.length">暂无子代理记录</p>
        <div v-for="agent in timeline.history?.subagentIndex" :key="agent.delegationId" class="entry">
          {{ agent.title || "未命名子代理" }}<small>{{ agent.status || "未知" }}</small>
        </div>
      </template>
      </div>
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
