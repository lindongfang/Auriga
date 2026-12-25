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
  <section class="decision"
           :class="{
             'is-approval': item.kind === 'approval_card',
             'is-pending': pending,
             'is-resolved': !pending,
           }"
           tabindex="-1">
    <template v-if="a && !e && item.kind === 'approval_card'">
      <div class="gate-card-head">
        <span class="gate-title">
          <span class="gate-icon-badge" :class="pending ? 'is-amber' : a.status === 'approved' ? 'is-emerald' : 'is-muted'" aria-hidden="true">
            <WorkbenchIcon :name="pending ? 'shield' : a.status === 'approved' ? 'check' : 'x'" :size="13" />
          </span>
          <span>{{ patch ? "补丁审批" : "权限审批" }} · <code class="mono">{{ a.toolName }}</code></span>
          <span v-if="source" class="st-badge accent mono">
            <WorkbenchIcon name="bot" :size="10" />
            <span>子会话 · {{ source }}</span>
          </span>
          <small v-if="source != null && (!source.trim() || conflict)" class="source-warn">来源标识不可用</small>
        </span>
        <button v-if="source && source.trim() && !conflict && openCard" type="button" class="gate-ghost-link"
                @click="openCard({ kind: 'agent', scope: source }, $event.currentTarget)">
          <span>查看来源子代理</span>
          <WorkbenchIcon name="chevron-right" :size="12" />
        </button>
      </div>
      <div v-if="item.text || item.fileDiff?.files.length" class="gate-body">
        <div v-if="item.text" class="gate-cmd-box">
          <span v-if="!patch" class="gate-cmd-prompt mono" aria-hidden="true">$</span>
          <pre>{{ item.text }}</pre>
        </div>
        <div v-for="file in item.fileDiff?.files" :key="file.path" class="patch-block">
          <b class="mono">{{ file.path }}</b>
          <pre class="patch-pre">{{ file.preview }}</pre>
        </div>
      </div>
      <div v-if="canAct" class="actions">
        <button v-for="o in more ? options : options.slice(0, 4)" :key="o.optionId"
                type="button"
                :class="optionClass(o.kind)"
                :disabled="locked" @click="submit({ type: 'choose', optionId: o.optionId })">
          <WorkbenchIcon v-if="optionClass(o.kind) === 'tone-allow'" name="check" :size="12" />
          <span>{{ o.label?.trim() || o.optionId }}</span>
          <small v-if="o.label && options.some(other => other !== o && other.label === o.label)" class="opt-id mono">{{ o.optionId }}</small>
        </button>
        <button v-if="options.length > 4" type="button" class="tone-neutral" :aria-expanded="more" @click="more = !more">
          <span>{{ more ? "收起选项" : "更多选项" }}</span>
          <WorkbenchIcon :name="more ? 'chevron-up' : 'chevron-down'" :size="11" />
        </button>
        <button type="button" class="tone-cancel" :disabled="locked" @click="submit({ type: 'cancel' })">
          <span>取消本轮</span>
        </button>
      </div>
      <p v-else-if="a.status === 'approved'" class="gate-result ok">已裁决 · {{ selected?.label || a.selectedOptionId }}</p>
      <p v-else class="gate-result">{{ a.status === "cancelled" ? "已取消" : pending ? "待审批 · 当前只读" : "审批状态未知" }}</p>
    </template>

    <template v-else-if="e && !a && item.kind === 'elicitation_card'">
      <div v-if="source != null" class="source-bar">
        <span v-if="source" class="st-badge accent mono">
          <WorkbenchIcon name="bot" :size="10" />
          <span>子会话 · {{ source }}</span>
        </span>
        <small v-if="!source.trim() || conflict" class="source-warn">来源标识不可用</small>
        <button v-else-if="source && openCard" type="button" class="gate-ghost-link"
                @click="openCard({ kind: 'agent', scope: source }, $event.currentTarget)">
          <span>查看来源子代理</span>
          <WorkbenchIcon name="chevron-right" :size="12" />
        </button>
      </div>
      <template v-if="e.mode === 'url' && e.urlAuth?.displayHost && e.questions?.length === 0">
        <div class="gate-card-head">
          <span class="gate-title">
            <span class="gate-icon-badge" :class="pending ? 'is-amber' : e.status === 'submitted' ? 'is-emerald' : 'is-muted'" aria-hidden="true">
              <WorkbenchIcon :name="e.status === 'submitted' ? 'check' : 'lock'" :size="13" />
            </span>
            <span>网页授权</span>
          </span>
        </div>
        <div class="gate-body">
          <p v-if="!actions?.local" class="gate-context">请在宿主本机处理网页授权。</p>
          <template v-else>
            <p class="url-host mono">{{ e.urlAuth.displayHost.split(/[?#]/)[0] }}{{ e.urlAuth.displayPath?.split(/[?#]/)[0] }}</p>
            <p v-if="e.urlAuth.hasQueryParams" class="gate-context">授权参数由宿主保管。</p>
            <p v-if="e.urlAuth.browserOpened" class="url-opened">系统浏览器已打开</p>
            <div v-if="canAct" class="actions">
              <button type="button" class="tone-always" :disabled="locked || status === 'opened'" @click="submit({ type: 'open' })"><span>打开系统浏览器</span></button>
              <button type="button" class="tone-allow" :disabled="locked" @click="submit({ type: 'complete' })"><span>完成授权</span></button>
              <button type="button" class="tone-cancel" :disabled="locked" @click="submit({ type: 'cancel' })"><span>取消授权</span></button>
            </div>
          </template>
        </div>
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
  position: relative;
  width: 100%;
  border-radius: 10px;
  background: var(--gate-bg);
  border: 1px solid var(--border-default);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-wrap: anywhere;
  overflow: hidden;
  outline: none;
  transition: box-shadow 220ms ease, border-color 160ms ease;
}

.decision.is-approval {
  border-color: var(--gate-approval-border);
}

.decision.is-resolved {
  padding: 10px 14px;
  gap: 8px;
  background: var(--bg-surface);
  border-color: var(--border-hairline);
}

.decision.highlight-flash {
  box-shadow: 0 0 0 2px var(--amber), 0 0 24px var(--amber-soft);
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
}

.source-warn {
  font-size: 11px;
  font-weight: 500;
  color: var(--amber-text);
}

.gate-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 4px 10px;
}

.gate-title {
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex-wrap: wrap;
}

.gate-title code {
  font-size: 13px;
  color: var(--accent-text);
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
  color: var(--accent);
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

.gate-ghost-link {
  height: 26px;
  padding: 0 8px;
  border-radius: 7px;
  background: transparent;
  color: var(--text-muted);
  font-size: 11.5px;
  font-weight: 550;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.gate-body {
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.gate-context {
  margin: 0;
  font-size: 12px;
  font-weight: 400;
  line-height: 1.6;
  color: var(--text-secondary);
}

.gate-cmd-box {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 11px 13px;
  border-radius: 10px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
}

.gate-cmd-prompt {
  color: var(--text-muted);
  opacity: var(--cmd-prompt-opacity);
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
  font-weight: 400;
  color: var(--text-primary);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  word-break: normal;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  padding: 11px 13px;
  border-radius: 10px;
  max-height: 196px;
  overflow: auto;
  user-select: text;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  width: 100%;
}

.actions button {
  flex: 1 1 calc((100% - 24px) / 4);
  min-width: 96px;
  max-width: 100%;
  height: 34px;
  padding: 0 10px;
  border-radius: 9px;
  font-size: 12px;
  font-weight: 550;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface-subtle);
  color: var(--text-primary);
  transition: background 140ms ease, border-color 140ms ease, color 140ms ease, transform 80ms ease;
}

.actions button > span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.actions button:active:not(:disabled) {
  transform: translateY(0.5px);
}

@container conversation (max-width: 540px) {
  .decision {
    padding: 10px 12px;
  }
  .actions button {
    flex: 1 1 calc((100% - 8px) / 2);
    min-width: 108px;
  }
}

@container conversation (max-width: 420px) {
  .decision,
  .gate-body {
    gap: 6px;
  }
}

.actions button.tone-allow {
  background: var(--accent-solid);
  border-color: transparent;
  color: var(--on-accent);
  font-weight: 600;
}

.actions button.tone-reject-once {
  background: var(--reject-once-bg);
  border-color: var(--reject-once-border);
  color: var(--amber-text);
}

.actions button.tone-reject-always,
.actions button.tone-cancel {
  background: var(--reject-always-bg);
  border-color: var(--reject-always-border);
  color: var(--danger-text);
}

@media (hover: hover) and (pointer: fine) {
  .gate-ghost-link:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .actions button.tone-allow:hover:not(:disabled) {
    background: var(--accent-solid-hover);
  }
  .actions button.tone-always:hover:not(:disabled),
  .actions button.tone-neutral:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--text-muted);
  }
  .actions button.tone-reject-once:hover:not(:disabled) {
    background: var(--amber-soft);
    border-color: var(--amber);
  }
  .actions button.tone-reject-always:hover:not(:disabled),
  .actions button.tone-cancel:hover:not(:disabled) {
    background: var(--rose-soft);
    border-color: var(--reject-always-hover-border);
  }
}

.opt-id {
  font-size: 11px;
  opacity: 0.8;
  flex-shrink: 0;
}

.url-host {
  margin: 0;
  padding: 11px 13px;
  border-radius: 10px;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  color: var(--text-primary);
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
