<script setup lang="ts">
import { computed, ref } from "vue";
import type { OpenCard } from "../../shared/cards";
import type { Message, Timeline } from "../../models";
import type { ApprovalActions } from "../../actions/approval";
import { validForm } from "../../shared/questions";
import QuestionForm from "./QuestionForm.vue";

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
const options = computed(() => [...(a.value?.options ?? [])].sort((x, y) => rank(x.kind) - rank(y.kind)));
const selected = computed(() => options.value.find(o => o.optionId === a.value?.selectedOptionId));
const patch = computed(() => props.item.fileDiff?.files.length || /^(?:diff --git |@@ |--- |\*\*\* Begin Patch)/m.test(props.item.text));
const submit = (action: Parameters<ApprovalActions["submit"]>[1]) => props.actions?.submit(props.item, action);
</script>

<template>
  <section class="decision" tabindex="-1">
    <small v-if="source">子会话 · {{ source }}</small>
    <small v-if="source != null && (!source.trim() || conflict)">来源标识不可用</small>
    <button v-else-if="source && openCard" @click="openCard({ kind: 'agent', scope: source }, $event.currentTarget)">查看来源子代理</button>
    <template v-if="a && !e && item.kind === 'approval_card'">
      <strong>{{ patch ? "补丁审批" : "权限审批" }} · {{ a.toolName }}</strong>
      <pre v-if="item.text">{{ item.text }}</pre>
      <div v-for="file in item.fileDiff?.files" :key="file.path">
        <b>{{ file.path }}</b><pre>{{ file.preview }}</pre>
      </div>
      <div v-if="canAct" class="actions">
        <button v-for="o in more ? options : options.slice(0, 4)" :key="o.optionId"
                :class="{ positive: rank(o.kind) === 0, caution: rank(o.kind) === 1 || rank(o.kind) > 2 }"
                :disabled="locked" @click="submit({ type: 'choose', optionId: o.optionId })">
          {{ o.label?.trim() || o.optionId }}
          <small v-if="o.label && options.some(other => other !== o && other.label === o.label)">{{ o.optionId }}</small>
        </button>
        <button v-if="options.length > 4" :aria-expanded="more" @click="more = !more">
          {{ more ? "收起选项" : "更多选项" }}
        </button>
        <button :disabled="locked" @click="submit({ type: 'cancel' })">取消本轮</button>
      </div>
      <p v-else-if="a.status === 'approved'">已裁决 · {{ selected?.label || a.selectedOptionId }}</p>
      <p v-else>{{ a.status === "cancelled" ? "已取消" : pending ? "待审批 · 当前只读" : "审批状态未知" }}</p>
    </template>
    <template v-else-if="e && !a && item.kind === 'elicitation_card'">
      <template v-if="e.mode === 'url' && e.urlAuth?.displayHost && e.questions?.length === 0">
        <strong>网页授权</strong>
        <p v-if="!actions?.local">请在宿主本机处理网页授权。</p>
        <template v-else>
          <p>{{ e.urlAuth.displayHost.split(/[?#]/)[0] }}{{ e.urlAuth.displayPath?.split(/[?#]/)[0] }}</p>
          <p v-if="e.urlAuth.hasQueryParams">授权参数由宿主保管。</p>
          <p v-if="e.urlAuth.browserOpened">系统浏览器已打开</p>
          <div v-if="canAct" class="actions">
            <button :disabled="locked || status === 'opened'" @click="submit({ type: 'open' })">打开系统浏览器</button>
            <button :disabled="locked" @click="submit({ type: 'complete' })">完成授权</button>
            <button :disabled="locked" @click="submit({ type: 'cancel' })">取消授权</button>
          </div>
        </template>
        <p v-if="!pending">{{ e.status === "submitted" ? "授权已完成" : e.status === "cancelled" ? "授权已取消" : "状态未知" }}</p>
      </template>
      <QuestionForm v-else-if="e.mode === 'form' && !e.urlAuth && validForm(e)" :card="e" :editable="canAct"
                    :locked="locked" @answer="(choices, note) => submit({ type: 'answer', choices, note })"
                    @skip="submit({ type: 'cancel' })" />
      <p v-else>提问内容不完整或模式不支持，当前只读。</p>
    </template>
    <p v-else>无法识别此请求，当前只读。</p>
    <p v-if="status" role="status">{{ notices[status] }}</p>
  </section>
</template>

<style scoped>
.decision { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; padding: 14px;
  border: 1px solid var(--divider); border-radius: 12px; background: var(--bg-elevated); font-size: 13px; }
pre { font: 13px/1.6 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; background: var(--bg-code);
  padding: 10px; border-radius: 8px; max-height: 196px; overflow: auto; user-select: text; }
.actions { display: flex; flex-wrap: wrap; gap: 6px; }
button { padding: 7px 10px; background: var(--bg-input); border-radius: 8px; max-width: 100%; }
button:hover { background: var(--row-hover); }
button:disabled { opacity: .65; cursor: default; }
.positive { color: var(--positive); }
.caution, [role="status"] { color: var(--warning); }
</style>
