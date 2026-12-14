<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { messageReferences } from "../../shared/messageReferences";
import type { ToolOutput } from "../../actions/management";
import ToolCard from "./ToolCard.vue";
import { agentStatus, diffStats, progress, stepStatus, type OpenCard } from "../../shared/cards";
import { countPatchLines } from "../../shared/telemetry";
import type { Cell } from "./window";
import MarkdownText from "../../ui/MarkdownText.vue";
import type { ApprovalActions } from "../../actions/approval";
import type { Timeline } from "../../models";
import { isRunningOrErrorTimelineItem } from "../../../code/density";
import MessageActions from "./MessageActions.vue";
import type { Turn } from "../../actions/turn";
import GateCard from "./GateCard.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ cell: Cell; running?: ReadonlySet<string>; openCard?: OpenCard | undefined; readTool?: ToolOutput | undefined; canLocate?: boolean; forkable?: boolean; position?: number; model?: string | null | undefined; turn?: Turn | undefined; revisionBlock?: string | null | undefined; expanded?: boolean; readonlyDetail?: boolean; approvals: ApprovalActions | undefined; gates: Timeline["index"]["gates"] }>();
const item = computed(() => props.cell.item.value);
const agent = computed(() => item.value.delegation);
const scope = computed(() => agent.value?.subagentSessionId ?? "");
const stats = computed(() => diffStats(item.value.fileDiff?.files ?? []));
const patchTotals = computed(() => countPatchLines(item.value.fileDiff?.files ?? []));
const planRatio = computed(() => {
  const list = item.value.planChecklist?.items ?? [];
  if (!list.length) return 0;
  const done = list.filter(task => task.status === "completed").length;
  return Math.round((done / list.length) * 100);
});
const references = computed(() => props.canLocate && item.value.kind === "user_prompt" &&
  item.value.subagentSessionId == null ? messageReferences(item.value.text) : []);
const emit = defineEmits<{ locate: [path: string, origin: EventTarget | null]; fork: [origin: EventTarget | null]; inspect: [key: string, origin: HTMLElement] }>();
const source = ref<HTMLElement>();
const menu = ref<HTMLButtonElement>();
const open = ref(false);
function showMenu() {
  if (props.readonlyDetail) return;
  open.value = true;
  void nextTick(() => menu.value?.focus());
}
function closeMenu() {
  open.value = false;
  source.value?.focus();
}
function inspect() {
  if (source.value) emit("inspect", item.value.itemKey, source.value);
  open.value = false;
}
const kinds: Record<string, string> = {
  user_prompt: "你", assistant_message: "助手", reasoning_block: "思考", tool_call: "工具调用",
  subagent_delegation: "子会话", approval_card: "审批", file_diff: "文件变更",
  plan_checklist: "任务", elicitation_card: "提问", diagnostic_notice: "诊断",
};
</script>

<template>
  <article ref="source" :aria-posinset="position === undefined ? undefined : position + 1" tabindex="0"
           :class="{ mine: item.kind === 'user_prompt', compact: item.kind !== 'user_prompt' && item.kind !== 'assistant_message' }"
           @contextmenu.prevent="showMenu" @keydown.shift.f10.self.prevent="showMenu" @keydown.context-menu.self.prevent="showMenu">
    <button v-if="open" ref="menu" class="inspect" @mousedown.prevent @click="inspect" @blur="open = false"
            @keydown.esc.stop.prevent="closeMenu">检查消息数据</button>

    <div v-if="item.kind === 'diagnostic_notice' || item.diagnosticNotice" class="diag-card">
      <small class="diag-tag">诊断</small>
      <div class="body">{{ item.diagnosticNotice?.summary || "暂无诊断摘要" }}</div>
    </div>

    <GateCard v-else-if="item.kind === 'approval_card' || item.kind === 'elicitation_card'"
              :open-card="openCard" :key="item.lastItemEventSeq" :item="item" :actions="approvals" :gates="gates" />

    <ToolCard v-else-if="item.kind === 'tool_call'" :item="item" :read="readTool" :expanded="expanded" />

    <details :open="expanded" v-else-if="item.kind === 'reasoning_block'" class="tl-card think-card"
             :class="{ 'is-running': item.isComplete === false, 'is-error': item.isComplete !== false && isRunningOrErrorTimelineItem(item) }">
      <summary>
        <span class="step-spark"><WorkbenchIcon name="sparkles" :size="12" /></span>
        <span class="step-title">{{ kinds[item.kind] }}<span v-if="item.isComplete === false"> · 进行中</span><span v-else-if="isRunningOrErrorTimelineItem(item)" class="gate"> · 可能失败</span></span>
        <WorkbenchIcon name="chevron-right" :size="11" class="step-caret" />
      </summary>
      <div class="card-body think-body">
        <MarkdownText :text="item.text" />
      </div>
    </details>

    <details v-else-if="item.fileDiff" :open="expanded" class="tl-card diff-card">
      <summary>
        <span class="step-spark"><WorkbenchIcon name="code" :size="12" /></span>
        <span class="step-title">文件变更 · {{ item.fileDiff.files.length }} · {{ stats }}</span>
        <span v-if="patchTotals.add || patchTotals.del" class="diff-pills mono" aria-hidden="true">
          <span v-if="patchTotals.add" class="pill-add">+{{ patchTotals.add }}</span>
          <span v-if="patchTotals.del" class="pill-del">-{{ patchTotals.del }}</span>
        </span>
        <WorkbenchIcon name="chevron-right" :size="11" class="step-caret" />
      </summary>
      <div class="card-body">
        <p v-if="item.text" class="body diff-note">{{ item.text }}</p>
        <div v-for="(file, i) in item.fileDiff.files" :key="i" class="diff-file">
          <div class="diff-file-head">
            <div class="diff-file-title">
              <WorkbenchIcon name="file" :size="12.5" class="diff-file-ico" />
              <button v-if="openCard" class="jump mono" @click="openCard({ kind: 'file', key: item.itemKey,
                sequence: item.lastItemEventSeq, index: i }, $event.currentTarget)">审阅快照 · {{ file.path || "本轮补丁" }}</button>
              <strong v-else class="mono">{{ file.path || "本轮补丁" }}</strong>
            </div>
            <div class="diff-file-right mono">
              <small v-if="item.fileDiff.files.length > 1" class="file-stat">{{ diffStats([file]) }}</small>
              <span v-if="countPatchLines([file]).add" class="pill-add" aria-hidden="true">+{{ countPatchLines([file]).add }}</span>
              <span v-if="countPatchLines([file]).del" class="pill-del" aria-hidden="true">-{{ countPatchLines([file]).del }}</span>
            </div>
          </div>
          <pre v-if="file.preview">{{ file.preview }}</pre>
        </div>
      </div>
    </details>

    <details v-else-if="item.planChecklist" :open="expanded" class="tl-card plan-card">
      <summary>
        <span class="step-spark"><WorkbenchIcon name="list-checks" :size="12" /></span>
        <span class="step-title">{{ item.planChecklist.title || "任务" }} · {{ progress(item.planChecklist.items) }}</span>
        <span v-if="item.planChecklist.items.length" class="plan-mini-meter" aria-hidden="true">
          <span class="plan-mini-fill" :style="{ width: planRatio + '%' }" />
        </span>
        <WorkbenchIcon name="chevron-right" :size="11" class="step-caret" />
      </summary>
      <div class="card-body plan-list">
        <p v-for="task in item.planChecklist.items" :key="task.id" class="plan-item" :class="'status-' + task.status">
          <span class="plan-badge" aria-hidden="true">
            <WorkbenchIcon v-if="task.status === 'completed'" name="check" :size="10.5" />
            <span v-else class="plan-dot" />
          </span>
          <span>{{ task.text }} · {{ stepStatus[task.status] || "未知" }}</span>
        </p>
      </div>
    </details>

    <details v-else-if="agent" :open="expanded" class="tl-card agent-card"
             :class="{ 'is-running': agent.status === 'running' || running?.has(scope) }">
      <summary>
        <span class="step-spark"><WorkbenchIcon name="bot" :size="12" /></span>
        <span class="step-title">{{ agent.title || "未命名子代理" }} · {{ agentStatus[agent.status] || "未知" }}
          <span v-if="running?.has(scope)"> · 下级运行中</span>
          <span v-if="gates.pendingApprovalCountBySubagent[scope]" class="gate"> · 待审批 {{ gates.pendingApprovalCountBySubagent[scope] }}</span>
          <span v-if="gates.pendingElicitationCountBySubagent[scope]" class="gate"> · 待回答 {{ gates.pendingElicitationCountBySubagent[scope] }}</span>
        </span>
        <WorkbenchIcon name="chevron-right" :size="11" class="step-caret" />
      </summary>
      <div class="card-body">
        <div class="agent-bar">
          <small v-if="!scope.trim() || !agent.delegationId?.trim()" class="muted-tag">标识不可用</small>
          <button v-else-if="openCard" class="jump agent-btn" @click="openCard({ kind: 'agent', scope, delegation: agent.delegationId }, $event.currentTarget)">查看子代理</button>
        </div>
        <div v-if="item.text" class="body">{{ item.text }}</div>
      </div>
    </details>

    <div v-else-if="item.kind === 'user_prompt'" class="user-wrap">
      <span v-if="item.promptStatus === 'cancelled_queued'" class="cancelled-pill">已取消（未派发）</span>
      <div v-if="references.length" class="references">
        <button v-for="path of references" :key="path" class="mono" :aria-label="'定位工作区文件 @' + path"
                @click="emit('locate', path, $event.currentTarget)">@{{ path }}</button>
      </div>
      <div class="user-bubble" :class="{ cancelled: item.promptStatus === 'cancelled_queued' }">
        <div class="body">{{ item.text }}</div>
      </div>
      <MessageActions :item="item" :turn="turn" :revision-block="revisionBlock" :model="model"
                      :forkable="forkable" align-end @fork="emit('fork', $event)" />
    </div>

    <div v-else class="assistant-wrap">
      <small v-if="item.kind !== 'assistant_message'" class="kind-label">{{ kinds[item.kind] ?? "其他记录" }}</small>
      <MarkdownText v-if="item.kind === 'assistant_message'" :text="item.text" />
      <div v-else class="body">{{ item.text }}</div>
      <MessageActions v-if="item.kind === 'assistant_message' && item.isComplete"
                      :item="item" :turn="turn" :revision-block="revisionBlock" :model="model"
                      :forkable="forkable" @fork="emit('fork', $event)" />
    </div>
  </article>
</template>

<style scoped>
@media (hover: hover) and (pointer: fine) {
  article:not(:hover):not(:focus-within) .actions:not(.shown) {
    opacity: 0;
  }
}

article {
  width: 100%;
  max-width: var(--reading-width);
  margin: 10px auto 12px;
  overflow-wrap: anywhere;
  outline: none;
}

article.compact {
  margin-block: 3px;
}

article:focus-visible {
  border-radius: var(--radius-md);
  outline: 2px solid var(--focus-ring);
  outline-offset: 3px;
}

.inspect {
  position: sticky;
  top: 4px;
  z-index: var(--level-popover);
  margin-bottom: 6px;
  height: 30px;
  padding: 0 12px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-popover);
}

.body {
  font-size: 14px;
  line-height: 1.65;
  white-space: pre-wrap;
  user-select: text;
}

/* ==================== 用户消息气泡（对齐原型右对齐气泡） ==================== */
.user-wrap {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 3px;
}

.user-bubble {
  max-width: min(78%, 560px);
  padding: 10px 14px;
  border-radius: 12px 12px 4px 12px;
  background: var(--msg-user-bg);
  border: 1px solid var(--msg-user-border);
  color: var(--text-primary);
}

.user-bubble.cancelled {
  background: var(--bg-surface-subtle);
  border: 1.5px dashed var(--border-strong);
  color: var(--text-secondary);
}

.cancelled-pill {
  padding: 1px 8px;
  border-radius: var(--radius-pill);
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-surface-subtle);
  border: 1px dashed var(--border-strong);
}

.references {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 5px;
  max-width: min(78%, 560px);
  margin-bottom: 2px;
}
.references button {
  min-height: 24px;
  padding: 2px 8px;
  border-radius: 6px;
  font-size: 11px;
  color: var(--accent-text);
  background: var(--bg-chrome);
  border: 1px solid var(--border-strong);
  max-width: 100%;
  overflow-wrap: anywhere;
  text-align: left;
  transition: border-color 120ms ease, background 120ms ease;
}
.references button:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
}

/* ==================== 助手正文流与诊断块 ==================== */
.assistant-wrap {
  padding: 4px 2px;
  color: var(--text-primary);
}

.kind-label {
  display: inline-block;
  margin-bottom: 4px;
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-chrome);
}

.diag-card {
  padding: 10px 14px;
  border-radius: var(--radius-md);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
  color: var(--text-primary);
}
.diag-tag {
  display: inline-block;
  margin-bottom: 4px;
  font-size: 11px;
  font-weight: 650;
  color: var(--amber-text);
}

/* ==================== 时间线极简无框过程步骤条（对齐原型 .tl-step-btn） ==================== */
.tl-card {
  border-radius: 7px;
  border: 0;
  background: transparent;
}

.tl-card > summary {
  list-style: none;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  cursor: pointer;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  user-select: none;
  display: flex;
  align-items: center;
  gap: 7px;
  transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}
.tl-card > summary::-webkit-details-marker {
  display: none;
}
.tl-card > summary:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.tl-card.is-running > summary {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-primary);
}

.tl-card.is-error > summary {
  background: var(--rose-soft);
  border-color: var(--rose-border);
  color: var(--danger-text);
}

.step-spark {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.step-title {
  min-width: 0;
  overflow-wrap: anywhere;
}

.step-caret {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.tl-card[open] > summary .step-caret {
  transform: rotate(90deg);
}

.card-body {
  margin: 2px 4px 5px 22px;
  padding: 8px 11px;
  border-radius: 8px;
  border: 1px solid var(--border-hairline);
  background: var(--bg-chrome);
}

.think-body {
  color: var(--text-secondary);
  font-size: 12px;
}

.diff-pills {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  font-weight: 650;
  flex-shrink: 0;
}

.pill-add {
  padding: 0 5px;
  border-radius: 4px;
  color: var(--diff-add-text);
  background: var(--diff-add-bg);
}

.pill-del {
  padding: 0 5px;
  border-radius: 4px;
  color: var(--diff-del-text);
  background: var(--diff-del-bg);
}

.diff-note {
  margin: 0 0 8px;
  color: var(--text-secondary);
}

.diff-file + .diff-file {
  margin-top: 10px;
}

.diff-file-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 5px;
}

.diff-file-title {
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: 5.5px;
}

.diff-file-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}

.diff-file-right {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
}

.diff-file-head strong {
  font-size: 12px;
  color: var(--text-primary);
}

.file-stat {
  font-size: 11px;
  color: var(--text-muted);
}

pre {
  margin: 0;
  max-height: 196px;
  overflow: auto;
  padding: 9px 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  white-space: pre-wrap;
  font: 12px/1.6 var(--font-mono);
  user-select: text;
}

.plan-mini-meter {
  width: 44px;
  height: 4px;
  border-radius: 999px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  overflow: hidden;
  flex-shrink: 0;
}

.plan-mini-fill {
  display: block;
  height: 100%;
  border-radius: 999px;
  background: var(--emerald);
  transition: width 180ms ease;
}

.plan-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.plan-item {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  color: var(--text-secondary);
}
.plan-item.status-completed {
  color: var(--text-muted);
}
.plan-item.status-in_progress {
  color: var(--text-primary);
  font-weight: 530;
}

.plan-badge {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  color: var(--text-muted);
}
.plan-item.status-completed .plan-badge {
  background: var(--emerald-soft);
  border-color: var(--emerald-border);
  color: var(--emerald-text);
}
.plan-item.status-in_progress .plan-badge {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
}

.plan-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-muted);
}
.plan-item.status-in_progress .plan-dot {
  background: var(--accent);
}

.agent-bar {
  margin-bottom: 6px;
}

.muted-tag {
  font-size: 11.5px;
  color: var(--text-muted);
}

.jump {
  font-size: 12px;
  font-weight: 550;
  color: var(--accent-text);
  text-align: left;
  max-width: 100%;
  overflow-wrap: anywhere;
}
.jump:hover {
  text-decoration: underline;
}

.agent-btn {
  height: 26px;
  padding: 0 10px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}
.agent-btn:hover {
  text-decoration: none;
  background: var(--bg-surface-hover);
}

.gate {
  color: var(--amber-text);
  font-weight: 600;
}
</style>
