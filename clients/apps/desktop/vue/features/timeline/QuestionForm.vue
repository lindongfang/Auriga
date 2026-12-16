<script setup lang="ts">
import { computed, ref } from "vue";
import type { Message } from "../../models";
import { answer, defaults } from "../../shared/questions";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const props = defineProps<{ card: NonNullable<Message["elicitationCard"]>; editable: boolean; locked: boolean }>();
const emit = defineEmits<{ answer: [string[][], string]; skip: [] }>();
const choices = ref(defaults(props.card));
const confirmed = ref(new Set<number>());
const current = ref(0);
const all = ref(false);
const note = ref("");
const ready = computed(() => answer(props.card, choices.value, note.value));
const selected = (qIndex: number, id: string) => choices.value[qIndex]?.includes(id) ?? false;
function toggle(qIndex: number, id: string) {
  if (!props.editable || props.locked) return;
  const prev = choices.value[qIndex]!;
  choices.value[qIndex] = selected(qIndex, id) ? prev.filter(x => x !== id) : props.card.questions[qIndex]?.multiSelect ? [...prev, id] : [id];
  if (choices.value[qIndex]?.length) confirmed.value.add(qIndex);
  else confirmed.value.delete(qIndex);
}
function labels(i: number) {
  const q = props.card.questions[i]!;
  const ids = props.card.submittedAnswer?.answers.find(entry => entry.questionId === q.id)?.selectedOptionIds ?? [];
  return ids.map(id => q.options.find(o => o.id === id)?.label || id).join("、") || "未选择选项";
}
</script>

<template>
  <div class="gate-card-head">
    <span class="gate-title">
      <span v-if="!editable && (card.status === 'submitted' || card.status === 'cancelled')" class="gate-icon-badge is-emerald" aria-hidden="true">
        <WorkbenchIcon name="check" :size="13" />
      </span>
      <span>{{ editable ? "待回答" : card.status === "submitted" ? "已回答" : card.status === "cancelled" ? "已跳过" : "当前只读" }}</span>
      <span v-if="editable" class="gate-progress" aria-live="polite">已确认 {{ confirmed.size }}/{{ card.questions.length }}</span>
    </span>
    <div v-if="card.questions.length > 1" class="gate-page">
      <button type="button" class="gate-ghost-link" :aria-expanded="all" @click="all = !all">
        {{ editable ? (all ? "分步查看" : "展开全部") : (all ? "逐题查看" : "全部对照") }}
      </button>
      <span>{{ all ? "共 " + card.questions.length + " 题" : "第 " + (current + 1) + "/" + card.questions.length + " 题" }}</span>
    </div>
  </div>

  <div class="gate-body">
    <div v-if="!all && card.questions.length > 1" class="q-step-tabs" role="group" aria-label="题目导航">
      <button v-for="(q, i) in card.questions" :key="q.id" type="button" class="q-step-tab"
              :aria-pressed="current === i" :aria-current="current === i ? 'step' : undefined"
              :aria-label="'第 ' + (i + 1) + ' 题'" @click="current = i">
        <span>第 {{ i + 1 }} 题</span>
        <WorkbenchIcon v-if="editable && confirmed.has(i)" name="check" :size="12" />
      </button>
    </div>

    <template v-for="(q, i) in card.questions" :key="q.id">
      <div v-if="all || current === i" class="q-block" :class="{ 'is-resolved-block': !editable }">
        <div class="q-prompt">{{ all ? (i + 1) + ". " : "" }}{{ q.prompt }}<span v-if="editable && q.multiSelect" class="q-multi-tag">可多选</span></div>
        <template v-if="editable">
          <div class="q-options" role="group" :aria-label="q.prompt">
            <button v-for="o in q.options" :key="o.id" type="button" class="option" :disabled="locked"
                    :aria-pressed="selected(i, o.id)"
                    :title="selected(i, o.id) ? '再次点击可取消选中' : '点击选择此项'"
                    @click="toggle(i, o.id)">
              {{ o.label }}<span v-if="o.recommended" class="rec-pill">推荐</span>
              <WorkbenchIcon v-if="selected(i, o.id)" name="check" :size="14" class="opt-check" />
              <small v-if="o.description" class="opt-desc">{{ o.description }}</small>
            </button>
          </div>
        </template>
        <div v-else-if="card.status === 'submitted'" class="q-resolved-answer">{{ labels(i) }}</div>
      </div>
    </template>

    <template v-if="editable && card.allowCustomInput === true">
      <textarea v-model="note" class="q-custom-note" aria-label="补充说明" placeholder="补充说明（选填）" rows="1" :disabled="locked" />
      <small v-if="note.trim() && !ready" class="note-err">补充说明不能超过 16 KiB</small>
    </template>
    <div v-else-if="card.status === 'submitted' && card.allowCustomInput && card.submittedAnswer?.customNote" class="q-resolved-note">
      <strong>补充说明：</strong>{{ card.submittedAnswer.customNote }}
    </div>
  </div>

  <div v-if="editable || (!all && card.questions.length > 1)" class="gate-footer">
    <div v-if="editable" class="gate-actions-left">
      <button type="button" class="btn-secondary" :disabled="locked" @click="emit('skip')">跳过</button>
    </div>
    <div class="gate-actions-right">
      <template v-if="!all && card.questions.length > 1">
        <button type="button" class="btn-secondary" :disabled="!current" @click="current--">上一题</button>
        <button type="button" class="btn-secondary" :disabled="current + 1 >= card.questions.length" @click="current++">下一题</button>
      </template>
      <button v-if="editable" type="button" class="btn-primary" :disabled="locked || !ready" @click="emit('answer', choices, note)">提交回答</button>
    </div>
  </div>
</template>

<style scoped>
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

.gate-icon-badge {
  width: 26px;
  height: 26px;
  border-radius: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.gate-icon-badge.is-emerald {
  background: var(--emerald-soft);
  color: var(--emerald);
}

.gate-progress,
.gate-page {
  font-size: 12px;
  font-weight: 400;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
}

.gate-progress {
  border-left: 1px solid var(--border-strong);
  padding-left: 10px;
}

.gate-page {
  display: inline-flex;
  align-items: center;
  gap: 8px;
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

.q-step-tabs {
  display: flex;
  gap: 4px;
  flex-wrap: wrap;
}

.q-step-tab {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  min-height: 26px;
  padding: 4px 10px;
  border-radius: 6px;
  background: var(--bg-chrome);
  color: var(--text-muted);
  border: 1px solid transparent;
  transition: background var(--duration-fast) ease, color var(--duration-fast) ease, border-color var(--duration-fast) ease;
}
.q-step-tab[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent-text);
  border-color: var(--accent-border);
  font-weight: 600;
}
.q-step-tab svg {
  color: var(--emerald-text);
}

.q-block,
.q-options {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.q-block + .q-block {
  padding-top: 12px;
  border-top: 1px solid var(--border-hairline);
}

.q-prompt {
  font-size: 14px;
  font-weight: 600;
  line-height: 1.55;
  color: var(--text-primary);
}

.is-resolved-block .q-prompt {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.q-multi-tag {
  display: inline-block;
  margin-left: 6px;
  font-size: 11px;
  font-weight: 500;
  color: var(--text-muted);
}

.option {
  width: 100%;
  text-align: left;
  padding: 7px 10px;
  border-radius: 8px;
  background: var(--q-opt-bg);
  border: 1px solid var(--border-hairline);
  color: var(--text-primary);
  font-size: 13px;
  font-weight: 600;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  row-gap: 2px;
  column-gap: 6px;
  transition: border-color var(--duration-fast) ease, background var(--duration-fast) ease;
}
.option[aria-pressed="true"] {
  background: var(--q-opt-selected-bg);
  border-color: var(--accent);
}

@media (hover: hover) and (pointer: fine) {
  .gate-ghost-link:hover,
  .q-step-tab:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .option:hover:not(:disabled) {
    border-color: var(--border-strong);
  }
}

.opt-check {
  margin-left: auto;
  color: var(--accent-text);
  flex-shrink: 0;
}

.rec-pill {
  display: inline-block;
  padding: 0 5px;
  border-radius: 4px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--accent-text);
  background: var(--accent-soft);
}

.opt-desc {
  flex: 1 0 100%;
  font-size: 12px;
  font-weight: 400;
  line-height: 1.5;
  color: var(--text-secondary);
}

.q-custom-note {
  width: 100%;
  min-height: 32px;
  padding: 6px 10px;
  border-radius: 8px;
  border: 1px solid var(--border-hairline);
  background: var(--bg-input);
  color: var(--text-primary);
  font-size: var(--font-size-sm);
  line-height: 1.5;
  resize: none;
  outline: none;
}
.q-custom-note::placeholder {
  color: var(--text-muted);
}
.q-custom-note:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.note-err {
  font-size: 11.5px;
  color: var(--danger-text);
}

.q-resolved-answer,
.q-resolved-note {
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-secondary);
  white-space: pre-wrap;
  user-select: text;
}
.q-resolved-note {
  color: var(--text-muted);
}

.gate-footer {
  padding: 2px 0 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.gate-actions-left {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.gate-actions-right {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
  flex-wrap: wrap;
}

.gate-footer .btn-secondary {
  height: 30px;
  padding: 0 12px;
  border-radius: 8px;
  font-size: 12px;
}

.gate-footer .btn-primary {
  height: 32px;
  padding: 0 14px;
  border-radius: 8px;
  font-size: 13px;
}

@container conversation (max-width: 420px) {
  .gate-page > span {
    display: none;
  }
  .gate-body {
    gap: 6px;
  }
  .gate-footer,
  .gate-actions-right {
    gap: 4px;
  }
  .gate-footer .btn-primary,
  .gate-footer .btn-secondary {
    padding-inline: 7px;
  }
}
</style>
