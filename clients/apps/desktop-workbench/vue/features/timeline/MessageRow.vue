<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { messageReferences } from "../../shared/messageReferences";
import type { ToolOutput } from "../../actions/management";
import ToolCard from "./ToolCard.vue";
import { agentStatus, diffStats, progress, stepStatus, type OpenCard } from "../../shared/cards";
import type { Cell } from "./window";
import MarkdownText from "../../ui/MarkdownText.vue";
import type { ApprovalActions } from "../../actions/approval";
import type { Message, Timeline } from "../../models";
import { isRunningOrErrorTimelineItem } from "../../../code/density";
import MessageActions from "./MessageActions.vue";
import type { Turn } from "../../actions/turn";
import GateCard from "./GateCard.vue";

const props = defineProps<{ cell: Cell; usage?: Message["turnUsage"] | undefined; running?: ReadonlySet<string>; openCard?: OpenCard | undefined; readTool?: ToolOutput | undefined; canLocate?: boolean; forkable?: boolean; position?: number; model?: string | null | undefined; turn?: Turn | undefined; revisionBlock?: string | null | undefined; expanded?: boolean; readonlyDetail?: boolean; approvals: ApprovalActions | undefined; gates: Timeline["index"]["gates"] }>();
const item = computed(() => props.cell.item.value);
const usage = computed(() => props.usage ?? item.value.turnUsage);
const agent = computed(() => item.value.delegation);
const scope = computed(() => agent.value?.subagentSessionId ?? "");
const stats = computed(() => diffStats(item.value.fileDiff?.files ?? []));
const references = computed(() => props.canLocate && item.value.kind === "user_prompt" &&
  item.value.subagentSessionId == null ? messageReferences(item.value.text) : []);
const emit = defineEmits<{ locate: [path: string, origin: EventTarget | null]; fork: [origin: EventTarget | null]; inspect: [key: string, origin: HTMLElement, anchor: number] }>();
const source = ref<HTMLElement>();
const menu = ref<HTMLButtonElement>();
const open = ref(false);
function showMenu() {
  if (props.readonlyDetail && !item.value.details?.length) return;
  open.value = true;
  void nextTick(() => menu.value?.focus());
}
function closeMenu() {
  open.value = false;
  source.value?.focus();
}
function inspect() {
  if (source.value) emit("inspect", item.value.itemKey, source.value, item.value.anchorSeq);
  open.value = false;
}
const kinds: Record<string, string> = {
  user_prompt: "你", assistant_message: "助手", reasoning_block: "思考", tool_call: "工具调用",
  subagent_delegation: "子会话", approval_card: "审批", file_diff: "文件变更", turn_usage: "用量",
  plan_checklist: "任务", elicitation_card: "提问", diagnostic_notice: "诊断",
};
</script>

<template>
  <article :data-testid="'timeline-item-' + item.itemKey" ref="source" :aria-posinset="position === undefined ? undefined : position + 1" tabindex="0" :class="{ mine: item.kind === 'user_prompt' }"
           @contextmenu.prevent="showMenu" @keydown.shift.f10.self.prevent="showMenu" @keydown.context-menu.self.prevent="showMenu">
    <small v-if="item.details?.length">正文预览 · 右键检查消息数据可读取详情</small>
    <button :data-testid="'inspect-raw-' + item.itemKey" v-if="open" ref="menu" class="inspect" @mousedown.prevent @click="inspect" @blur="open = false"
            @keydown.esc.stop.prevent="closeMenu">检查消息数据</button>
    <template v-if="item.kind === 'diagnostic_notice' || item.diagnosticNotice">
      <small>诊断</small><div class="body">{{ item.diagnosticNotice?.summary || "暂无诊断摘要" }}</div>
    </template>
    <GateCard v-else-if="item.kind === 'approval_card' || item.kind === 'elicitation_card'"
              :open-card="openCard" :key="item.lastItemEventSeq" :item="item" :actions="approvals" :gates="gates" />
    <ToolCard v-else-if="item.kind === 'tool_call'" :item="item" :read="readTool" :expanded="expanded" />
    <details :open="expanded" v-else-if="item.kind === 'reasoning_block'">
      <summary>{{ kinds[item.kind] }}
        <span v-if="item.display?.reasoningSource"> · {{ item.display.reasoningSource === "summary" ? "公开摘要" :
          item.display.reasoningSource === "text" ? "公开文本" : "来源未知" }}</span>
        <span v-if="item.isComplete === false"> · 进行中</span>
        <span v-else-if="isRunningOrErrorTimelineItem(item)" class="gate"> · 可能失败</span></summary>
      <MarkdownText :text="item.text" />
    </details>
    <details v-else-if="item.fileDiff" :open="expanded">
      <summary>文件变更 · {{ item.fileDiff.files.length }} · {{ stats }}</summary>
      <p v-if="item.text" class="body">{{ item.text }}</p>
      <div v-for="(file, i) in item.fileDiff.files" :key="i">
        <button v-if="openCard" class="jump" @click="openCard({ kind: 'file', key: item.itemKey,
          sequence: item.lastItemEventSeq, index: i }, $event.currentTarget)">审阅快照 · {{ file.path || "本轮补丁" }}</button>
        <strong v-else>{{ file.path || "本轮补丁" }}</strong>
        <small v-if="item.fileDiff.files.length > 1">{{ diffStats([file]) }}</small>
        <pre>{{ file.preview }}</pre>
      </div>
    </details>
    <details v-else-if="item.planChecklist" :open="expanded">
      <summary>{{ item.planChecklist.title || "任务" }} · {{ progress(item.planChecklist.items) }}</summary>
      <p v-for="task in item.planChecklist.items" :key="task.id">{{ task.text }} · {{ stepStatus[task.status] || "未知" }}</p>
    </details>
    <details v-else-if="agent" :open="expanded">
      <summary>{{ agent.title || "未命名子代理" }} · {{ agentStatus[agent.status] || "未知" }}
        <span v-if="running?.has(scope)"> · 下级运行中</span>
        <span v-if="gates.pendingApprovalCountBySubagent[scope]" class="gate"> · 待审批 {{ gates.pendingApprovalCountBySubagent[scope] }}</span>
        <span v-if="gates.pendingElicitationCountBySubagent[scope]" class="gate"> · 待回答 {{ gates.pendingElicitationCountBySubagent[scope] }}</span>
      </summary>
      <small v-if="!scope.trim() || !agent.delegationId?.trim()">标识不可用</small>
      <button :data-testid="'subagent-toggle-' + scope" v-else-if="openCard" class="jump" @click="openCard({ kind: 'agent', scope, delegation: agent.delegationId }, $event.currentTarget)">查看子代理</button>
      <div class="body">{{ item.text }}</div>
    </details>
    <template v-else>
      <small>{{ kinds[item.kind] ?? "其他记录" }}
        <span v-if="item.promptStatus === 'cancelled_queued'" class="gate">已取消（未派发）</span>
      </small>
      <div v-if="references.length" class="references">
        <button v-for="path of references" :key="path" :aria-label="'定位工作区文件 @' + path"
                @click="emit('locate', path, $event.currentTarget)">@{{ path }}</button>
      </div>
      <MarkdownText v-if="item.kind === 'assistant_message'" :text="item.text" />
      <div v-else class="body">{{ item.text }}</div>
    </template>
    <small v-if="usage?.last" aria-label="本轮用量">本轮输入 {{ usage.last.inputTokens }} · 缓存命中 {{ usage.last.cachedInputTokens }}
      · 输出 {{ usage.last.outputTokens }} · 推理 {{ usage.last.reasoningOutputTokens }}</small>
    <MessageActions v-if="item.kind === 'user_prompt' || (item.kind === 'assistant_message' && item.isComplete)"
                    :item="item" :turn="turn" :revision-block="revisionBlock" :model="model"
                    :forkable="forkable" @fork="emit('fork', $event)" />
  </article>
</template>

<style scoped>
@media (hover: hover) and (pointer: fine) {
  article:not(:hover):not(:focus-within) .actions:not(.shown) { opacity: 0; }
}
.inspect { position: sticky; top: 0; background: var(--bg-elevated); border: 1px solid var(--divider);
  padding: 8px 12px; border-radius: 8px; color: var(--accent); }
article { margin: 16px auto 26px; max-width: var(--reading-width); overflow-wrap: anywhere; }
small { display: block; font-weight: 600; margin-bottom: 6px; }
.body, .prose { font-size: 14px; line-height: 1.65; }
.body { white-space: pre-wrap; }
.references { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 6px; }
.references button { color: var(--accent); background: var(--row-selected); border-radius: 8px; padding: 5px 8px;
  font-size: 13px; max-width: 100%; overflow-wrap: anywhere; text-align: left; }
.mine .body { background: var(--accent-soft); padding: 12px 16px; border-radius: 14px 4px 14px 14px; }
details { border: 1px solid var(--divider); padding: 10px 14px; border-radius: 10px; }
summary { cursor: pointer; font-size: 13px; color: var(--text-muted); }
details[open] summary { margin-bottom: 10px; }
pre { max-height: 196px; overflow: auto; white-space: pre-wrap; font: 13px/1.65 var(--font-mono); }
.jump { color: var(--accent); padding-block: 6px; text-align: left; max-width: 100%; overflow-wrap: anywhere; }
.gate { color: var(--warning); margin-block: 6px; }
</style>
