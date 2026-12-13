<script setup lang="ts">
import { computed } from "vue";
import type { Cell } from "./window";
import MarkdownText from "../../ui/MarkdownText.vue";

const props = defineProps<{ cell: Cell }>();
const item = computed(() => props.cell.item.value);
const kinds: Record<string, string> = {
  user_prompt: "你", assistant_message: "助手", reasoning_block: "思考", tool_call: "工具调用",
  subagent_delegation: "子会话", approval_card: "审批", file_diff: "文件变更", turn_usage: "用量",
  plan_checklist: "任务", elicitation_card: "提问", diagnostic_notice: "诊断",
};
</script>

<template>
  <article :class="{ mine: item.kind === 'user_prompt' }">
    <details v-if="item.kind === 'tool_call' || item.kind === 'reasoning_block'">
      <summary>{{ kinds[item.kind] }}<span v-if="item.isComplete === false"> · 进行中</span></summary>
      <pre v-if="item.kind === 'tool_call'">{{ item.text }}</pre>
      <MarkdownText v-else :text="item.text" />
    </details>
    <template v-else>
      <small>{{ kinds[item.kind] ?? "其他记录" }}
        <span v-if="item.promptStatus === 'cancelled_queued'" class="gate">已取消（未派发）</span>
      </small>
      <MarkdownText v-if="item.kind === 'assistant_message'" :text="item.text" />
      <div v-else class="body">{{ item.text }}</div>
    </template>
    <p v-if="item.approvalCard?.status === 'pending'" class="gate">待审批 · {{ item.approvalCard.toolName }}</p>
    <p v-if="item.elicitationCard?.status === 'pending'" class="gate">待回答 · {{ item.elicitationCard.questions.length }} 个问题</p>
  </article>
</template>

<style scoped>
article { margin: 16px auto 26px; max-width: 760px; overflow-wrap: anywhere; }
small { display: block; font-weight: 600; margin-bottom: 6px; }
.body { white-space: pre-wrap; line-height: 1.75; }
.mine .body { background: var(--accent-soft); padding: 12px 16px; border-radius: 14px 4px 14px 14px; }
details { border: 1px solid var(--divider); padding: 10px 14px; border-radius: 10px; }
summary { cursor: pointer; font-size: 13px; color: var(--text-muted); }
details[open] summary { margin-bottom: 10px; }
pre { max-height: 196px; overflow: auto; white-space: pre-wrap; font: 13px/1.65 var(--font-mono); }
.gate { color: var(--warning); margin-block: 6px; }
</style>
