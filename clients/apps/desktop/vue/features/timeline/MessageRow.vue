<script setup lang="ts">
import { messageReference } from "../../actions/history-detail";
import type { DetailAccess } from "../../actions/detail-access";
import { keyedFiles, rowKey } from "../../shared/row";
import { computed, nextTick, ref, watch } from "vue";
import { messageReferences } from "../../shared/messageReferences";
import type { ToolOutput } from "../../actions/management";
import ToolCard from "./ToolCard.vue";
import { agentStatus, diffStats, progress, stepStatus, type OpenCard } from "../../shared/cards";
import { countPatchLines } from "../../shared/telemetry";
import type { Cell } from "./window";
import MarkdownText from "../../ui/MarkdownText.vue";
import type { ApprovalActions } from "../../actions/approval";
import type { DisplayMode, Message, Timeline } from "../../models";
import { isRunningOrErrorTimelineItem } from "../../../code/density";
import MessageActions from "./MessageActions.vue";
import HistoryDetail from "./HistoryDetail.vue";
import type { Turn } from "../../actions/turn";
import GateCard from "./GateCard.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ cell: Cell; running?: ReadonlySet<string>; openCard?: OpenCard | undefined; reviewFile?: (event: Event, item: Message, index: number) => void; detail?: DetailAccess | undefined; readTool?: ToolOutput | undefined; canLocate?: boolean; forkable?: boolean; interim?: boolean; position?: number; model?: string | null | undefined; turn?: Turn | undefined; revisionBlock?: string | null | undefined; expanded?: boolean; mode?: DisplayMode | undefined; duration?: string | undefined; readonlyDetail?: boolean; approvals: ApprovalActions | undefined; gates: Timeline["index"]["gates"] }>();
const item = computed(() => props.cell.item.value);
const agent = computed(() => item.value.delegation);
const scope = computed(() => agent.value?.subagentSessionId ?? "");
const plainZen = computed(() => props.mode === "zen");
const stepUserOpen = ref<boolean | null>(null);
const stepIsStreaming = computed(() => {
  const it = item.value;
  if (it.kind === "reasoning_block" || it.kind === "plan_checklist") return it.isComplete === false;
  if (it.kind === "subagent_delegation") return it.isComplete === false;
  return false;
});
const stepOpen = computed(() => stepUserOpen.value ?? Boolean(props.expanded || stepIsStreaming.value));
function toggleStepOpen() {
  stepUserOpen.value = !stepOpen.value;
}
watch(() => item.value.isComplete, (done, prev) => {
  if (done && prev === false) stepUserOpen.value = null;
});
watch([() => rowKey(item.value), () => props.mode, () => props.expanded], () => {
  stepUserOpen.value = null;
});
function review(event: Event, index: number) {
  const row = item.value;
  if (props.reviewFile) props.reviewFile(event, row, index);
  else props.openCard?.({ kind: "file", key: rowKey(row), sequence: row.lastItemEventSeq, index }, event.currentTarget);
}
const stats = computed(() => diffStats(item.value.fileDiff?.files ?? []));
const patchTotals = computed(() => countPatchLines(item.value.fileDiff?.files ?? []));
const references = computed(() => props.canLocate && item.value.kind === "user_prompt" &&
  item.value.subagentSessionId == null ? messageReferences(item.value.text) : []);
const emit = defineEmits<{ locate: [path: string, origin: EventTarget | null]; fork: [origin: EventTarget | null]; inspect: [key: string, origin: HTMLElement] }>();
const source = ref<HTMLElement>();
const menu = ref<HTMLButtonElement>();
const open = ref(false);
const menuPos = ref({ left: 16, top: 16 });

function splitRefSpec(refSpec: string) {
  const m = refSpec.match(/^(.*?)(:L\d+(?:-L?\d+)?)$/);
  return m ? { name: m[1]!, range: m[2]! } : { name: refSpec, range: "" };
}

function splitFilePath(path: string) {
  const normalized = path.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  if (idx < 0) return { name: normalized || "本轮补丁", dir: "" };
  return { name: normalized.slice(idx + 1) || normalized, dir: normalized.slice(0, idx) };
}

function fileKindClass(kind: string | null | undefined) {
  const k = (kind ?? "").toLowerCase();
  if (k === "add" || k === "added" || k === "create" || k === "created") return "is-added";
  if (k === "delete" || k === "deleted" || k === "remove" || k === "removed") return "is-deleted";
  return "is-modified";
}

function agentDotClass() {
  const a = agent.value;
  if (!a) return "muted";
  if (props.gates.pendingApprovalCountBySubagent[scope.value] || props.gates.pendingElicitationCountBySubagent[scope.value]) {
    return "warn pulse";
  }
  if (a.status === "running" || props.running?.has(scope.value)) return "online pulse";
  return "muted";
}

function showMenu(event?: Event) {
  if (props.readonlyDetail) return;
  const maxX = Math.max(8, window.innerWidth - 190);
  const maxY = Math.max(8, window.innerHeight - 56);
  if (event instanceof MouseEvent && (event.clientX || event.clientY)) {
    menuPos.value = { left: Math.min(event.clientX, maxX), top: Math.min(event.clientY, maxY) };
  } else {
    const rect = source.value?.getBoundingClientRect();
    menuPos.value = {
      left: Math.min(Math.max(8, (rect?.left ?? 16) + 12), maxX),
      top: Math.min(Math.max(8, (rect?.top ?? 16) + 8), maxY),
    };
  }
  open.value = true;
  void nextTick(() => menu.value?.focus());
}
function closeMenu() {
  open.value = false;
  source.value?.focus();
}
function inspect() {
  if (source.value) emit("inspect", rowKey(item.value), source.value);
  open.value = false;
}
const kinds: Record<string, string> = {
  user_prompt: "你", assistant_message: "助手", reasoning_block: "思考过程", tool_call: "工具调用",
  subagent_delegation: "子会话", approval_card: "审批", file_diff: "文件变更",
  plan_checklist: "任务", elicitation_card: "提问", diagnostic_notice: "诊断",
};
</script>

<template>
  <article ref="source" :aria-posinset="position === undefined ? undefined : position + 1" tabindex="0"
           :class="{
             mine: item.kind === 'user_prompt',
             compact: item.kind !== 'user_prompt' && item.kind !== 'assistant_message',
             'is-menu-open': open,
           }"
           @contextmenu.prevent="showMenu($event)" @keydown.shift.f10.self.prevent="showMenu($event)" @keydown.context-menu.self.prevent="showMenu($event)">
    <div v-if="open" class="msg-context-menu" :style="{ left: menuPos.left + 'px', top: menuPos.top + 'px' }">
      <button ref="menu" type="button" class="ctx-item" @mousedown.prevent @click="inspect" @blur="open = false"
              @keydown.esc.stop.prevent="closeMenu">
        <WorkbenchIcon name="bug" :size="13" />
        <span>检查消息数据</span>
      </button>
    </div>

    <div v-if="item.kind === 'diagnostic_notice' || item.diagnosticNotice" class="diag-card">
      <small class="diag-tag">诊断</small>
      <div class="body">{{ item.diagnosticNotice?.summary || "暂无诊断摘要" }}</div>
    </div>

    <GateCard v-else-if="item.kind === 'approval_card' || item.kind === 'elicitation_card'"
              :open-card="openCard" :key="item.lastItemEventSeq" :item="item" :actions="approvals" :gates="gates" />

    <ToolCard v-else-if="item.kind === 'tool_call'" :item="item" :read="readTool" :expanded="expanded" :mode="mode" :duration="duration" />

    <div v-else-if="item.kind === 'reasoning_block' && plainZen" class="tl-card think-card is-plain"
         :class="{ 'is-running': item.isComplete === false, 'is-error': item.isComplete !== false && isRunningOrErrorTimelineItem(item) }">
      <div class="tl-plain-head">
        <span class="step-spark"><WorkbenchIcon name="sparkles" :size="12" /></span>
        <span class="step-title">{{ kinds[item.kind] }}</span>
        <span v-if="item.isComplete === false || isRunningOrErrorTimelineItem(item) || duration" class="step-tail">
          <small v-if="item.isComplete === false" class="status-tag running">· 进行中</small>
          <small v-else-if="isRunningOrErrorTimelineItem(item)" class="status-tag gate">· 可能失败</small>
          <span v-if="duration" class="step-dur mono">{{ duration }}</span>
        </span>
      </div>
      <div class="tl-think-box">
        <MarkdownText :text="item.text" compact />
      </div>
    </div>

    <details :open="stepOpen" v-else-if="item.kind === 'reasoning_block'" class="tl-card think-card"
             :class="{ 'is-running': item.isComplete === false, 'is-error': item.isComplete !== false && isRunningOrErrorTimelineItem(item) }">
      <summary @click.prevent="toggleStepOpen">
        <span class="step-spark"><WorkbenchIcon name="sparkles" :size="12" /></span>
        <span class="step-title">{{ kinds[item.kind] }}</span>
        <WorkbenchIcon name="chevron-right" :size="11" class="step-caret" />
        <span v-if="item.isComplete === false || isRunningOrErrorTimelineItem(item) || duration" class="step-tail">
          <small v-if="item.isComplete === false" class="status-tag running">· 进行中</small>
          <small v-else-if="isRunningOrErrorTimelineItem(item)" class="status-tag gate">· 可能失败</small>
          <span v-if="duration" class="step-dur mono">{{ duration }}</span>
        </span>
      </summary>
      <div class="tl-think-box">
        <MarkdownText :text="item.text" compact />
      </div>
    </details>

    <details v-else-if="item.fileDiff" :open="expanded" class="diff-card">
      <summary class="tl-file-bar">
        <span class="tl-file-bar-left">
          <span class="file-bar-ico"><WorkbenchIcon name="code" :size="13" /></span>
          <span class="file-bar-title">本轮变更 · {{ item.fileDiff.files.length }} 个文件</span>
          <span v-if="patchTotals.add" class="stat-add mono">+{{ patchTotals.add }}</span>
          <span v-if="patchTotals.del" class="stat-del mono">-{{ patchTotals.del }}</span>
          <span class="diff-summary-meta">{{ stats }}</span>
        </span>
        <span class="tl-file-action" aria-hidden="true">
          <span class="act-expand">展开</span>
          <span class="act-collapse">收起</span>
        </span>
      </summary>
      <div class="tl-file-list">
        <p v-if="item.text" class="body diff-note">{{ item.text }}</p>
        <div v-for="{ file, index: i, key } in keyedFiles(item.fileDiff.files)" :key="key" class="diff-file-entry">
          <button v-if="openCard || reviewFile" type="button" class="tl-file-item" :class="fileKindClass(file.kind)"
                  :aria-label="'审阅快照 · ' + (file.path || '本轮补丁')"
                  :title="'查看本轮只读快照 · ' + (file.path || '本轮补丁')"
                  @click="review($event, i)">
            <span class="tl-file-item-left">
              <span class="tl-file-item-icon"><WorkbenchIcon name="file" :size="14" /></span>
              <span class="tl-file-item-name">{{ splitFilePath(file.path).name }}</span>
              <span v-if="splitFilePath(file.path).dir" class="tl-file-item-dir">{{ splitFilePath(file.path).dir }}</span>
            </span>
            <span class="ft-file-tail mono">
              <span v-if="item.fileDiff.files.length > 1" class="sr-only">{{ diffStats([file]) }}</span>
              <span v-if="countPatchLines([file]).add" class="stat-add">+{{ countPatchLines([file]).add }}</span>
              <span v-if="countPatchLines([file]).del" class="stat-del">-{{ countPatchLines([file]).del }}</span>
            </span>
          </button>
          <div v-else class="tl-file-item is-static" :class="fileKindClass(file.kind)">
            <span class="tl-file-item-left">
              <span class="tl-file-item-icon"><WorkbenchIcon name="file" :size="14" /></span>
              <span class="tl-file-item-name">{{ splitFilePath(file.path).name }}</span>
              <span v-if="splitFilePath(file.path).dir" class="tl-file-item-dir">{{ splitFilePath(file.path).dir }}</span>
            </span>
            <span class="ft-file-tail mono">
              <span v-if="item.fileDiff.files.length > 1" class="sr-only">{{ diffStats([file]) }}</span>
              <span v-if="countPatchLines([file]).add" class="stat-add">+{{ countPatchLines([file]).add }}</span>
              <span v-if="countPatchLines([file]).del" class="stat-del">-{{ countPatchLines([file]).del }}</span>
            </span>
          </div>
          <pre v-if="file.preview" class="diff-preview">{{ file.preview }}</pre>
        </div>
      </div>
    </details>

    <div v-else-if="item.planChecklist && plainZen" class="tl-plan-card is-plain">
      <div class="tl-plan-head">
        <span class="tl-plan-head-left">
          <WorkbenchIcon name="list-checks" :size="12" />
          <span>{{ item.planChecklist.title || "本轮任务清单" }}</span>
          <span class="sr-only"> · {{ progress(item.planChecklist.items) }}</span>
        </span>
        <span class="tl-plan-tail">
          <span v-if="duration" class="step-dur mono">{{ duration }}</span>
          <span class="tl-plan-count mono" aria-hidden="true">{{ item.planChecklist.items.length ? item.planChecklist.items.filter(t => t.status === "completed").length + "/" + item.planChecklist.items.length : "0/0" }}</span>
        </span>
      </div>
      <div class="tl-plan-list">
        <p v-for="task in item.planChecklist.items" :key="task.id" class="tl-plan-row"
           :class="{ 'is-done': task.status === 'completed' }">
          <span class="status-dot" :class="task.status === 'completed' ? 'online' : task.status === 'in_progress' ? 'online pulse' : 'muted'" aria-hidden="true" />
          <span>{{ task.text }}<span class="plan-step-status"> · {{ stepStatus[task.status] || "未知" }}</span></span>
        </p>
      </div>
    </div>

    <details v-else-if="item.planChecklist" :open="stepOpen" class="tl-plan-card">
      <summary class="tl-plan-head" @click.prevent="toggleStepOpen">
        <span class="tl-plan-head-left">
          <WorkbenchIcon name="list-checks" :size="12" />
          <span>{{ item.planChecklist.title || "本轮任务清单" }}</span>
          <span class="sr-only"> · {{ progress(item.planChecklist.items) }}</span>
        </span>
        <span class="tl-plan-tail">
          <span v-if="duration" class="step-dur mono">{{ duration }}</span>
          <span class="tl-plan-count mono" aria-hidden="true">{{ item.planChecklist.items.length ? item.planChecklist.items.filter(t => t.status === "completed").length + "/" + item.planChecklist.items.length : "0/0" }}</span>
        </span>
      </summary>
      <div class="tl-plan-list">
        <p v-for="task in item.planChecklist.items" :key="task.id" class="tl-plan-row"
           :class="{ 'is-done': task.status === 'completed' }">
          <span class="status-dot" :class="task.status === 'completed' ? 'online' : task.status === 'in_progress' ? 'online pulse' : 'muted'" aria-hidden="true" />
          <span>{{ task.text }}<span class="plan-step-status"> · {{ stepStatus[task.status] || "未知" }}</span></span>
        </p>
      </div>
    </details>

    <div v-else-if="agent && plainZen" class="tl-card agent-card is-plain"
         :class="{ 'is-running': agent.status === 'running' || running?.has(scope) }">
      <div class="tl-plain-head">
        <span class="status-dot" :class="agentDotClass()" aria-hidden="true" />
        <span class="step-title">{{ agent.title || "未命名子代理" }} · {{ agentStatus[agent.status] || "未知" }}
          <span v-if="running?.has(scope)"> · 下级运行中</span>
          <span v-if="gates.pendingApprovalCountBySubagent[scope]" class="gate"> · 待审批 {{ gates.pendingApprovalCountBySubagent[scope] }}</span>
          <span v-if="gates.pendingElicitationCountBySubagent[scope]" class="gate"> · 待回答 {{ gates.pendingElicitationCountBySubagent[scope] }}</span>
        </span>
        <span v-if="duration" class="step-tail">
          <span class="step-dur mono">{{ duration }}</span>
        </span>
      </div>
      <div class="tl-step-detail agent-detail">
        <div class="agent-bar">
          <small v-if="!scope.trim() || !agent.delegationId?.trim()" class="muted-tag">标识不可用</small>
          <button v-else-if="openCard" type="button" class="agent-btn" @click="openCard({ kind: 'agent', scope, delegation: agent.delegationId }, $event.currentTarget)">查看子代理</button>
        </div>
        <div v-if="item.text" class="agent-text">{{ item.text }}</div>
      </div>
    </div>

    <details v-else-if="agent" :open="stepOpen" class="tl-card agent-card"
             :class="{ 'is-running': agent.status === 'running' || running?.has(scope) }">
      <summary @click.prevent="toggleStepOpen">
        <span class="status-dot" :class="agentDotClass()" aria-hidden="true" />
        <span class="step-title">{{ agent.title || "未命名子代理" }} · {{ agentStatus[agent.status] || "未知" }}
          <span v-if="running?.has(scope)"> · 下级运行中</span>
          <span v-if="gates.pendingApprovalCountBySubagent[scope]" class="gate"> · 待审批 {{ gates.pendingApprovalCountBySubagent[scope] }}</span>
          <span v-if="gates.pendingElicitationCountBySubagent[scope]" class="gate"> · 待回答 {{ gates.pendingElicitationCountBySubagent[scope] }}</span>
        </span>
        <WorkbenchIcon name="chevron-right" :size="12" class="step-caret" />
        <span v-if="duration" class="step-tail">
          <span class="step-dur mono">{{ duration }}</span>
        </span>
      </summary>
      <div class="tl-step-detail agent-detail">
        <div class="agent-bar">
          <small v-if="!scope.trim() || !agent.delegationId?.trim()" class="muted-tag">标识不可用</small>
          <button v-else-if="openCard" type="button" class="agent-btn" @click="openCard({ kind: 'agent', scope, delegation: agent.delegationId }, $event.currentTarget)">查看子代理</button>
        </div>
        <div v-if="item.text" class="agent-text">{{ item.text }}</div>
      </div>
    </details>

    <div v-else-if="item.kind === 'user_prompt'" class="msg-row is-user">
      <div class="msg-col is-user">
        <div v-if="item.promptStatus === 'cancelled_queued'" class="msg-cancelled-head">
          <span class="msg-cancelled-badge">已取消（未派发）</span>
          <button v-if="turn && item.subagentSessionId == null && (item.text.trim() || messageReference(item))" type="button"
                  class="msg-refill-btn" :disabled="!turn.canRefill(item)"
                  aria-label="重新编辑未发送消息" @click="turn.refill(item)">
            <WorkbenchIcon name="rotate-ccw" :size="11" /><span>重新编辑</span>
          </button>
        </div>
        <div class="msg-bubble user" :class="{ 'is-cancelled': item.promptStatus === 'cancelled_queued' }">
          <div v-if="references.length" class="msg-refs-row">
            <button v-for="path of references" :key="path" type="button" class="ref-chip"
                    :aria-label="'定位工作区文件 @' + path" :title="path"
                    @click="emit('locate', path, $event.currentTarget)">
              <span class="chip-ref-name">@{{ splitRefSpec(path).name }}</span>
              <span v-if="splitRefSpec(path).range" class="chip-ref-range">{{ splitRefSpec(path).range }}</span>
            </button>
          </div>
          <div class="body">{{ item.text }}</div>
        </div>
        <MessageActions :detail="detail" :item="item" :turn="turn" :revision-block="revisionBlock" :model="model"
                        :forkable="forkable" align-end @fork="emit('fork', $event)" />
      </div>
    </div>

    <div v-else class="msg-row is-assistant">
      <div class="msg-col is-assistant">
        <div class="msg-bubble agent">
          <div class="msg-agent-body">
            <small v-if="item.kind !== 'assistant_message'" class="kind-label">{{ kinds[item.kind] ?? "其他记录" }}</small>
            <MarkdownText v-if="item.kind === 'assistant_message'" :text="item.text" />
            <div v-else class="body">{{ item.text }}</div>
          </div>
        </div>
        <MessageActions :detail="detail" v-if="item.kind === 'assistant_message' && item.isComplete"
                        :item="item" :turn="turn" :revision-block="revisionBlock" :model="model"
                        :forkable="forkable" :interim="interim" @fork="emit('fork', $event)" />
      </div>
    </div>
    <HistoryDetail :item="item" :read="detail?.read" />
  </article>
</template>

<style scoped>
@media (hover: hover) and (pointer: fine) {
  article:not(:hover):not(:focus-within):not(.is-menu-open) {
    --msg-actions-opacity: 0;
  }
}

article {
  width: 100%;
  margin: 0;
  overflow-wrap: anywhere;
  outline: none;
}

article:focus-visible {
  border-radius: var(--radius-md);
  outline: 2px solid var(--focus-ring);
  outline-offset: 2px;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

/* 右键消息上下文浮层（对齐原型 .popover + .pop-item） */
.msg-context-menu {
  position: fixed;
  z-index: var(--level-nested);
  width: 180px;
  min-width: 180px;
  padding: 6px;
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
}

.ctx-item {
  width: 100%;
  text-align: left;
  padding: 7px 9px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: var(--text-primary);
  transition: background 110ms ease;
}
.ctx-item:hover,
.ctx-item:focus-visible {
  background: var(--bg-surface-hover);
}

.body {
  font-size: 14px;
  line-height: 1.65;
  white-space: pre-wrap;
  word-break: break-word;
  user-select: text;
}

/* ==================== 非对称消息行（用户右对齐 / 助手左对齐） ==================== */
.msg-row {
  display: flex;
  width: 100%;
}
.msg-row.is-user {
  justify-content: flex-end;
}
.msg-row.is-assistant {
  justify-content: flex-start;
}

.msg-col {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.msg-col.is-user {
  align-items: flex-end;
  max-width: min(78%, 560px);
}
.msg-col.is-assistant {
  align-items: flex-start;
  width: 100%;
  max-width: 100%;
}

.msg-cancelled-head {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  justify-content: flex-end;
}

.msg-cancelled-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 22px;
  padding: 1px 8px;
  border-radius: var(--radius-pill);
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-surface-subtle);
  border: 1px dashed var(--border-strong);
}

.msg-refill-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 24px;
  padding: 1px 8px;
  border-radius: var(--radius-pill);
  font-size: 11px;
  font-weight: 600;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  color: var(--accent-text);
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}
.msg-refill-btn:hover:not(:disabled) {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-primary);
}

.msg-bubble {
  padding: 10px 14px;
  border-radius: 12px;
  font-size: 14px;
  line-height: 1.65;
  color: var(--text-primary);
  word-break: break-word;
}
.msg-bubble.user {
  background: var(--msg-user-bg);
  border: 1px solid var(--msg-user-border);
  border-bottom-right-radius: 4px;
  max-width: 100%;
}
.msg-bubble.user.is-cancelled {
  background: var(--bg-surface-subtle);
  border: 1.5px dashed var(--border-strong);
  color: var(--text-secondary);
}
.msg-bubble.agent {
  width: 100%;
  padding: 0;
}

.msg-agent-body {
  padding: 4px 6px 2px;
  font-size: 14px;
  line-height: 1.65;
  color: var(--text-primary);
  word-break: break-word;
}

.msg-refs-row {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-bottom: 6px;
}

.ref-chip {
  display: inline-flex;
  align-items: center;
  gap: 0;
  min-height: 24px;
  max-width: min(280px, 100%);
  min-width: 0;
  padding: 2px 8px;
  border-radius: 6px;
  background: var(--bg-chrome);
  border: 1px solid var(--border-strong);
  color: var(--accent-text);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: nowrap;
  transition: border-color 120ms ease, background 120ms ease;
}
.ref-chip:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
}
.chip-ref-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
.chip-ref-range {
  flex-shrink: 0;
  white-space: nowrap;
  color: var(--accent-text);
  font-weight: 600;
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

/* ==================== 极简过程步骤条（对齐原型 .tl-step-btn / .tl-think-box） ==================== */
.tl-card {
  border-radius: 7px;
  border: 0;
  background: transparent;
}

.tl-card > summary,
.tl-plain-head {
  list-style: none;
  width: 100%;
  text-align: left;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  font-size: 12px;
  color: var(--text-secondary);
  user-select: none;
  display: flex;
  align-items: center;
  gap: 7px;
  transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}
.tl-card > summary {
  cursor: pointer;
}
.tl-card > summary::-webkit-details-marker {
  display: none;
}
.tl-card > summary:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.tl-card.is-running > summary,
.tl-card.is-running > .tl-plain-head {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--text-primary);
}

.tl-card.is-error > summary,
.tl-card.is-error > .tl-plain-head {
  background: var(--rose-soft);
  border-color: var(--rose-border);
  color: var(--danger-text);
}

.step-spark {
  color: var(--accent);
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.step-title {
  min-width: 0;
  overflow-wrap: anywhere;
}

.step-tail,
.tl-plan-tail {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.status-tag {
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
}
.status-tag.running {
  color: var(--accent-text);
}

.step-dur {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}
.tl-card.is-running .step-dur {
  color: var(--accent-text);
}

.step-caret {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease;
}
.tl-card[open] > summary .step-caret {
  transform: rotate(90deg);
}

.tl-think-box {
  margin: 2px 6px 4px 24px;
  padding: 7px 10px;
  border-radius: 8px;
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-secondary);
}

.tl-step-detail {
  margin: 2px 6px 4px 24px;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-secondary);
}

/* ==================== 本轮文件变更（对齐原型 .tl-file-bar / .tl-file-list / .tl-file-item） ==================== */
.diff-card {
  width: 100%;
}

.tl-file-bar {
  list-style: none;
  width: 100%;
  padding: 5px 6px;
  border-radius: var(--radius-sm);
  background: transparent;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
  user-select: none;
  transition: background 120ms ease, color 120ms ease;
}
.tl-file-bar::-webkit-details-marker {
  display: none;
}
.tl-file-bar:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.tl-file-bar-left {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.file-bar-ico {
  color: var(--accent);
  display: flex;
  flex-shrink: 0;
}

.file-bar-title {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.diff-summary-meta {
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.stat-add {
  color: var(--diff-add-text);
  font-weight: 600;
  flex-shrink: 0;
}
.stat-del {
  color: var(--diff-del-text);
  font-weight: 600;
  flex-shrink: 0;
}

.tl-file-action {
  color: var(--accent-text);
  font-weight: 600;
  flex-shrink: 0;
}
.diff-card .act-collapse {
  display: none;
}
.diff-card[open] .act-expand {
  display: none;
}
.diff-card[open] .act-collapse {
  display: inline;
}

.tl-file-list {
  display: flex;
  flex-direction: column;
  padding: 4px 10px 8px;
  gap: 2px;
  border-top: 1px solid var(--border-hairline);
  background: var(--bg-surface-subtle);
}

.diff-note {
  margin: 2px 8px 6px;
  font-size: 12px;
  color: var(--text-secondary);
}

.diff-file-entry {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.tl-file-item {
  width: 100%;
  min-height: 28px;
  padding: 3px 8px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
  text-align: left;
  transition: background 110ms ease;
}
button.tl-file-item:hover {
  background: var(--bg-surface-hover);
}

.tl-file-item-left {
  display: grid;
  grid-template-columns: 14px minmax(0, max-content) minmax(min(30%, 160px), 1fr);
  align-items: center;
  gap: 2px 8px;
  min-width: 0;
  flex: 1;
}

.tl-file-item-icon {
  display: inline-flex;
  color: var(--file-modified);
}
.tl-file-item.is-added .tl-file-item-icon {
  color: var(--file-added);
}
.tl-file-item.is-deleted .tl-file-item-icon {
  color: var(--rose);
}

.tl-file-item-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}
.tl-file-item.is-deleted .tl-file-item-name {
  color: var(--text-muted);
  text-decoration: line-through;
}

.tl-file-item-dir {
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

@container conversation (max-width: 560px) {
  .tl-file-item-left {
    grid-template-columns: 14px minmax(0, 1fr);
  }
  .tl-file-item-dir {
    grid-column: 2;
  }
  .tl-file-item {
    padding-block: 6px;
  }
}

.ft-file-tail {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  flex-shrink: 0;
}

.diff-preview {
  margin: 0 8px 4px 28px;
  max-height: 160px;
  overflow: auto;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  white-space: pre-wrap;
  font: 11px/1.5 var(--font-mono);
  color: var(--text-secondary);
  user-select: text;
}

/* ==================== 本轮任务清单（对齐原型 .tl-plan-card / .tl-plan-head / .tl-plan-row） ==================== */
.tl-plan-card {
  margin: 3px 6px 2px;
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
}

.tl-plan-head {
  list-style: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-primary);
  cursor: pointer;
  user-select: none;
}
.tl-plan-head::-webkit-details-marker {
  display: none;
}

.tl-plan-head-left {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.tl-plan-count {
  font-size: 11px;
  font-weight: 500;
  color: var(--text-muted);
  flex-shrink: 0;
}

.tl-plan-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
  margin-top: 6px;
}

.tl-plan-row {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 11.5px;
  color: var(--text-secondary);
}
.tl-plan-row.is-done {
  color: var(--text-muted);
}

.plan-step-status {
  color: var(--text-muted);
  font-size: 11px;
}

/* ==================== 子代理展开详情 ==================== */
.agent-detail {
  background: var(--bg-chrome);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.agent-bar {
  display: flex;
  align-items: center;
  gap: 8px;
}

.muted-tag {
  font-size: 11.5px;
  color: var(--text-muted);
}

.agent-btn {
  height: 26px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  display: inline-flex;
  align-items: center;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
  transition: background 120ms ease;
}
.agent-btn:hover {
  background: var(--bg-surface-hover);
}

.agent-text {
  font-size: 12px;
  line-height: 1.55;
  white-space: pre-wrap;
  user-select: text;
}

.gate {
  color: var(--amber-text);
  font-weight: 600;
}
</style>
