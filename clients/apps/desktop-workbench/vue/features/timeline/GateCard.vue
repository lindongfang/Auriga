<script setup lang="ts">
import { computed, ref } from "vue";
import type { OpenCard } from "../../shared/cards";
import type { Message, Timeline } from "../../models";
import type { ApprovalActions } from "../../actions/approval";
import { validForm } from "../../shared/questions";
import QuestionForm from "./QuestionForm.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ item: Message; openCard?: OpenCard | undefined; actions: ApprovalActions | undefined; gates: Timeline["index"]["gates"] }>();
const a = computed(() => props.item.approvalCard);
const e = computed(() => props.item.elicitationCard);
const source = computed(() => a.value?.subagentSessionId ?? e.value?.subagentSessionId ?? props.item.subagentSessionId);
const conflict = computed(() => !!props.item.subagentSessionId && source.value !== props.item.subagentSessionId);
const canAct = computed(() => props.actions?.eligible(props.item, props.gates) === true);
const pending = computed(() => (a.value ?? e.value)?.status === "pending");
const status = computed(() => pending.value && props.actions?.progress(props.item));
const locked = computed(() => !!status.value && !["rejected", "opened"].includes(status.value));
const notices = {
  pending: "正在提交…", accepted: "已受理，等待更新或重新读取会话。", opened: "已请求打开浏览器，请在授权完成后确认。",
  rejected: "宿主拒绝了操作，请核对会话状态。", unknown: "结果未知，请重新读取会话核对。",
};
const more = ref(false);
const order = ["allow_once", "allow_always", "neutral", "reject_once", "reject_always"];
function rank(kind: string | null) {
  const n = order.indexOf(kind?.trim().toLowerCase() ?? "");
  return n < 0 ? 2 : n;
}
function optionClass(kind: string | null) {
  const r = rank(kind);
  if (r === 0) return "tone-allow";
  if (r === 1) return "tone-always";
  if (r === 3) return "tone-reject-once";
  if (r === 4) return "tone-reject-always";
  return "tone-neutral";
}
const options = computed(() => [...(a.value?.options ?? [])].sort((x, y) => rank(x.kind) - rank(y.kind)));
const selected = computed(() => options.value.find(o => o.optionId === a.value?.selectedOptionId));
const patch = computed(() => props.item.fileDiff?.files.length || /^(?:diff --git |@@ |--- |\*\*\* Begin Patch)/m.test(props.item.text));
const submit = (action: Parameters<ApprovalActions["submit"]>[1]) => props.actions?.submit(props.item, action);
</script>

<template>
  <section class="decision" :class="{ 'is-pending': pending, 'is-resolved': !pending }" tabindex="-1">
    <div v-if="source != null" class="source-bar">
      <small v-if="source" class="source-tag mono"><WorkbenchIcon name="bot" :size="11" /><span>子会话 · {{ source }}</span></small>
      <small v-if="!source.trim() || conflict" class="source-warn">来源标识不可用</small>
      <button v-else-if="source && openCard" class="source-link" @click="openCard({ kind: 'agent', scope: source }, $event.currentTarget)">查看来源子代理</button>
    </div>

    <template v-if="a && !e && item.kind === 'approval_card'">
      <div class="gate-head">
        <span class="gate-icon-badge" :class="pending ? 'is-amber' : a.status === 'approved' ? 'is-emerald' : 'is-muted'" aria-hidden="true">
          <WorkbenchIcon :name="pending ? 'shield' : a.status === 'approved' ? 'check' : 'x'" :size="13" />
        </span>
        <strong>{{ patch ? "补丁审批" : "权限审批" }} · <code class="mono">{{ a.toolName }}</code></strong>
      </div>
      <div v-if="item.text" class="gate-cmd-box">
        <span v-if="!patch" class="gate-cmd-prompt mono" aria-hidden="true">$</span>
        <pre>{{ item.text }}</pre>
      </div>
      <div v-for="file in item.fileDiff?.files" :key="file.path" class="patch-block">
        <b class="mono">{{ file.path }}</b>
        <pre class="patch-pre">{{ file.preview }}</pre>
      </div>
      <div v-if="canAct" class="actions">
        <button v-for="o in more ? options : options.slice(0, 4)" :key="o.optionId"
                :class="optionClass(o.kind)"
                :disabled="locked" @click="submit({ type: 'choose', optionId: o.optionId })">
          <WorkbenchIcon v-if="optionClass(o.kind) === 'tone-allow'" name="check" :size="12" />
          <span>{{ o.label?.trim() || o.optionId }}</span>
          <small v-if="o.label && options.some(other => other !== o && other.label === o.label)" class="opt-id mono">{{ o.optionId }}</small>
        </button>
        <button v-if="options.length > 4" class="tone-neutral" :aria-expanded="more" @click="more = !more">
          {{ more ? "收起选项" : "更多选项" }}
        </button>
        <button class="tone-cancel" :disabled="locked" @click="submit({ type: 'cancel' })">取消本轮</button>
      </div>
      <p v-else-if="a.status === 'approved'" class="gate-result ok">已裁决 · {{ selected?.label || a.selectedOptionId }}</p>
      <p v-else class="gate-result">{{ a.status === "cancelled" ? "已取消" : pending ? "待审批 · 当前只读" : "审批状态未知" }}</p>
    </template>

    <template v-else-if="e && !a && item.kind === 'elicitation_card'">
      <template v-if="e.mode === 'url' && e.urlAuth?.displayHost && e.questions?.length === 0">
        <div class="gate-head">
          <span class="gate-icon-badge" :class="pending ? 'is-amber' : e.status === 'submitted' ? 'is-emerald' : 'is-muted'" aria-hidden="true">
            <WorkbenchIcon :name="e.status === 'submitted' ? 'check' : 'lock'" :size="13" />
          </span>
          <strong>网页授权</strong>
        </div>
        <p v-if="!actions?.local" class="url-note">请在宿主本机处理网页授权。</p>
        <template v-else>
          <p class="url-host mono">{{ e.urlAuth.displayHost.split(/[?#]/)[0] }}{{ e.urlAuth.displayPath?.split(/[?#]/)[0] }}</p>
          <p v-if="e.urlAuth.hasQueryParams" class="url-note">授权参数由宿主保管。</p>
          <p v-if="e.urlAuth.browserOpened" class="url-opened">系统浏览器已打开</p>
          <div v-if="canAct" class="actions">
            <button class="tone-always" :disabled="locked || status === 'opened'" @click="submit({ type: 'open' })">打开系统浏览器</button>
            <button class="tone-allow" :disabled="locked" @click="submit({ type: 'complete' })">完成授权</button>
            <button class="tone-cancel" :disabled="locked" @click="submit({ type: 'cancel' })">取消授权</button>
          </div>
        </template>
        <p v-if="!pending" class="gate-result">{{ e.status === "submitted" ? "授权已完成" : e.status === "cancelled" ? "授权已取消" : "状态未知" }}</p>
      </template>
      <QuestionForm v-else-if="e.mode === 'form' && !e.urlAuth && validForm(e)" :card="e" :editable="canAct"
                    :locked="locked" @answer="(choices, note) => submit({ type: 'answer', choices, note })"
                    @skip="submit({ type: 'cancel' })" />
      <p v-else class="gate-result">提问内容不完整或模式不支持，当前只读。</p>
    </template>

    <p v-else class="gate-result">无法识别此请求，当前只读。</p>
    <p v-if="status" class="submit-notice" role="status">{{ notices[status] }}</p>
  </section>
</template>

<style scoped>
.decision {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 11px;
  padding: 15px 16px;
  border-radius: 10px;
  background: var(--gate-bg);
  border: 1px solid var(--border-default);
  box-shadow: var(--shadow-card);
  font-size: 13px;
  outline: none;
}

.decision.is-pending {
  border-color: var(--gate-approval-border);
}

.decision.is-resolved {
  padding: 10px 14px;
  gap: 8px;
  background: var(--bg-surface);
  border-color: var(--border-hairline);
}

.decision:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 2px;
}

.source-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border-hairline);
}

.source-tag {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--text-muted);
}

.source-warn {
  font-size: 11px;
  color: var(--amber-text);
}

.source-link {
  height: 22px;
  padding: 0 8px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 550;
  color: var(--accent-text);
  background: var(--accent-soft);
}
.source-link:hover {
  background: var(--bg-surface-hover);
}

.gate-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.gate-icon-badge {
  width: 26px;
  height: 26px;
  border-radius: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  background: var(--accent-soft);
  color: var(--accent-text);
}
.gate-icon-badge.is-amber {
  background: var(--amber-soft);
  color: var(--amber);
}
.gate-icon-badge.is-emerald {
  background: var(--emerald-soft);
  color: var(--emerald);
}
.gate-icon-badge.is-muted {
  background: var(--bg-chrome);
  color: var(--text-muted);
}

.gate-head strong {
  font-size: 14px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
}
.gate-head code {
  font-size: 12.5px;
  color: var(--accent-text);
}

.gate-cmd-box {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 9px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
}

.gate-cmd-prompt {
  color: var(--text-muted);
  opacity: 0.7;
  user-select: none;
  font-size: 12px;
  line-height: 1.6;
  flex-shrink: 0;
}

.gate-cmd-box pre {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
}

.patch-block {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.patch-block b {
  font-size: 12px;
  color: var(--text-secondary);
}

pre {
  margin: 0;
  font: 12px/1.6 var(--font-mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  max-height: 196px;
  overflow: auto;
  user-select: text;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding-top: 2px;
}

.actions button {
  flex: 1 1 auto;
  min-height: 33px;
  padding: 5px 11px;
  border-radius: 9px;
  font-size: 12px;
  font-weight: 550;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  max-width: 100%;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface-subtle);
  color: var(--text-primary);
  transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
}

.actions button.tone-allow {
  background: var(--accent-solid);
  border-color: transparent;
  color: var(--on-accent);
  font-weight: 600;
}
.actions button.tone-allow:hover:not(:disabled) {
  background: var(--accent-solid-hover);
}

.actions button.tone-always:hover:not(:disabled),
.actions button.tone-neutral:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  border-color: var(--text-muted);
}

.actions button.tone-reject-once {
  background: var(--reject-once-bg);
  border-color: var(--reject-once-border);
  color: var(--amber-text);
}
.actions button.tone-reject-once:hover:not(:disabled) {
  background: var(--amber-soft);
}

.actions button.tone-reject-always,
.actions button.tone-cancel {
  background: var(--reject-always-bg);
  border-color: var(--reject-always-border);
  color: var(--danger-text);
}
.actions button.tone-reject-always:hover:not(:disabled),
.actions button.tone-cancel:hover:not(:disabled) {
  background: var(--rose-soft);
}

.opt-id {
  font-size: 11px;
  opacity: 0.8;
}

.url-host {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  color: var(--text-primary);
}

.url-note {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.url-opened {
  margin: 0;
  font-size: 12px;
  font-weight: 550;
  color: var(--emerald-text);
}

.gate-result {
  margin: 0;
  font-size: 12px;
  font-weight: 550;
  color: var(--text-muted);
}
.gate-result.ok {
  color: var(--emerald-text);
}

.submit-notice {
  margin: 0;
  font-size: 12px;
  color: var(--amber-text);
}
</style>
