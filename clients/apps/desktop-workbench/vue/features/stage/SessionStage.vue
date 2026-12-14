<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { X } from "@lucide/vue";
import type { Timeline } from "../../models";
import type { Management } from "../sessions";
import { MessageInspector } from "../timeline";
import AgentBrowser from "./AgentBrowser.vue";
import FileBrowser from "./FileBrowser.vue";
import type { Snapshot } from "./files";
import { diffStats, progress, stepStatus, type CardTarget } from "../../shared/cards";
import { projectStage } from "./projection";

const props = defineProps<{ card?: CardTarget | undefined; timeline: Timeline; page: string; blocked: string | null; session: string; actions: Management; target?: string | { path: string } | undefined; inspect?: { key: string; anchor: number } | undefined }>();
const emit = defineEmits<{ close: []; cited: []; review: [origin: EventTarget | null]; select: [page: string] }>();
const { view, dispose } = projectStage(props.timeline.index, props.inspect?.key, props.inspect?.anchor);
const browser = ref<InstanceType<typeof FileBrowser>>();
const agents = ref<InstanceType<typeof AgentBrowser>>();
defineExpose({ escape: () => browser.value ? browser.value.escape() : agents.value?.escape() });
const close = ref<HTMLButtonElement>();
const local = shallowRef<{ files: Snapshot[]; index: number }>();
const snapshot = computed(() => {
  const target = props.card;
  if (target?.kind !== "file") return local.value;
  const files = view.diffs.find(row => row.itemKey === target.key &&
    row.lastItemEventSeq === target.sequence)?.fileDiff?.files;
  return files?.[target.index] ? { files, index: target.index } : undefined;
});
let source: HTMLElement | undefined;
function review(event: Event, files: Snapshot[], index: number) {
  if (event.currentTarget instanceof HTMLElement) source = event.currentTarget;
  local.value = { files, index };
}
function back() {
  if (props.card?.kind === "file") return emit("close");
  local.value = undefined;
  void nextTick(() => (source?.isConnected && source.getClientRects().length ? source : close.value)?.focus());
}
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
      <MessageInspector v-if="view.item" :item="view.item" :read="actions.review.detail" />
      <p v-else>当前记录不可用</p>
    </template>
    <p v-else-if="card?.kind === 'file' && !snapshot" role="alert">原文件变更已更新，请返回消息重新打开</p>
    <template v-else>
      <nav v-if="!snapshot">
        <button v-for="tab in ['文件','任务','变更','子代理']" :key="tab" :aria-pressed="page === tab"
                @click="$emit('select', tab)">{{ tab }}</button>
      </nav>
      <div v-if="page === '文件' && blocked !== null">
        <button :disabled="!!blocked" @click="$emit('review', $event.currentTarget)">启动代码审查</button>
        <p v-if="blocked">{{ blocked }}</p>
      </div>
      <FileBrowser ref="browser" v-if="page === '文件' || snapshot" :session="session" :actions="actions"
                   :history="snapshot" :return-label="card?.kind === 'file' ? '消息' : page === '子代理' ? '子代理' : '变更'" :target="target" @back="back" @cited="$emit('cited')" />
      <div v-if="page !== '文件'" v-show="!snapshot">
      <p>仅显示已载入的会话记录</p>
      <template v-if="page === '任务'">
        <h3>{{ view.plan?.title }}</h3>
        <p v-if="!view.plan?.items.length">暂无任务清单</p>
        <p v-else>完成 {{ progress(view.plan.items) }}</p>
        <div v-for="task in view.plan?.items" :key="task.id" class="entry">
          <small>{{ stepStatus[task.status] || "未知" }}</small>{{ task.text }}
        </div>
      </template>
      <template v-else-if="page === '变更'">
        <p v-if="!view.diffs.some(row => row.fileDiff?.files.length)">暂无文件变更</p>
        <div v-for="row in view.diffs" :key="row.itemKey">
          <details v-for="(file, i) in row.fileDiff?.files" :key="i">
            <summary>{{ file.path || "本轮补丁" }} · <small>{{ diffStats([file]) }}</small></summary>
            <pre>{{ file.preview || "暂无预览" }}</pre>
            <button v-if="row.fileDiff" @click="review($event, row.fileDiff.files, i)">审阅快照</button>
          </details>
        </div>
      </template>
      <AgentBrowser v-else ref="agents" :initial="card?.kind === 'agent' ? card : undefined" @close="emit('close')" :actions="actions" :timeline="timeline" :live="view.agents" @file="review" />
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
