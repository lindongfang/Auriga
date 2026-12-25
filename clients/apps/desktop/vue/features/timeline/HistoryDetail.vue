<script setup lang="ts">
import { computed } from "vue";
import type { Message } from "../../models";
import { detailBlock, type DetailRef, type ReadHistoryDetail } from "../../actions/history-detail";
import HistoryField from "./HistoryField.vue";

const props = defineProps<{ item: Message; read?: ReadHistoryDetail | undefined }>();

const source = computed(() => {
  const origin = props.item.display?.reasoningSource;
  if (!origin && props.item.kind !== "reasoning_block") return "";
  return origin === "text" ? "公开推理原文" : origin === "summary" ? "公开推理摘要" : "公开推理来源未知";
});

function loss(ref: DetailRef | null | undefined) {
  if (!ref) return;
  const bytes = ref.discardedBytes == null ? "" : " · 丢弃 " + ref.discardedBytes + " 字节";
  const range = ref.discardedFrom == null || ref.discardedThrough == null ? "" :
    "（字节 " + ref.discardedFrom + "–" + ref.discardedThrough + "）";
  return (detailBlock(ref) || "可读取") + bytes + range;
}

const facts = computed(() => {
  const { display: d, details } = props.item;
  if (!d) return [];
  const inputPreview = d.inputLoss || details?.some(ref => ref.field === "tool_input");
  const outputPreview = d.outputLoss || details?.some(ref => ref.field === "tool_output");
  const rows: [string, string | number | undefined | null][] = [
    ["块序号", d.blockIndex], ["格式", d.format], ["调用标识", d.callId],
    ["类别", d.category], ["目标", d.target], ["状态", d.status], ["退出码", d.exitCode],
    ["开始时间（毫秒）", d.startedAtMs], ["首次输出（毫秒）", d.firstOutputAtMs], ["结束时间（毫秒）", d.endedAtMs],
    ["大小", d.sizeDecimal], ["指纹", d.fingerprint], ["模型", d.model], ["推理强度", d.effort],
    ["测试数量", d.testCount], ["失败项", d.failureNames?.join("\n")], ["文件", d.files?.join("\n")],
    [inputPreview ? "工具输入预览" : "工具输入", d.input], ["输入完整性", loss(d.inputLoss)],
    [outputPreview ? "工具输出预览" : "工具输出", d.output], ["输出完整性", loss(d.outputLoss)],
  ];
  return rows.filter(([, value]) => value != null);
});
</script>

<template>
  <div v-if="item.details?.length || source || facts.length" class="history-detail" :class="{ mine: item.kind === 'user_prompt' }">
    <span v-if="source" class="source">{{ source }}</span>
    <details v-if="facts.length" class="facts">
      <summary>展示信息</summary>
      <dl>
        <template v-for="[name, value] in facts" :key="name">
          <dt>{{ name }}</dt>
          <dd>{{ value === "" ? "（空）" : value }}</dd>
        </template>
      </dl>
    </details>
    <HistoryField v-for="(reference, i) in item.details" :key="JSON.stringify([reference.field, reference.revision, i])"
                  :item="item" :reference="reference" :read="read" />
  </div>
</template>

<style scoped>
.history-detail {
  display: grid;
  gap: 4px;
  min-width: 0;
  min-height: 0;
  margin: 4px 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}

.history-detail.mine { justify-items: end; }
.source { padding-inline: 6px; }
.facts { max-width: 100%; min-width: 0; }
.facts summary {
  width: fit-content;
  padding: 4px 6px;
  border-radius: var(--radius-sm);
  color: var(--accent-text);
  cursor: pointer;
}
.facts summary:focus-visible { outline: 2px solid var(--focus-ring); }
@media (hover: hover) and (pointer: fine) {
  .facts summary:hover { background: var(--bg-surface-hover); }
}
.facts dl {
  display: grid;
  grid-template-columns: minmax(0, min(36%, 9em)) minmax(0, 1fr);
  gap: 6px 8px;
  min-width: 0;
  min-height: 0;
  max-height: 18rem;
  margin: 0;
  padding: 8px;
  overflow: auto;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
}
.facts dd {
  margin: 0;
  white-space: pre-wrap;
  font-family: var(--font-mono);
  color: var(--text-primary);
  user-select: text;
}
</style>
