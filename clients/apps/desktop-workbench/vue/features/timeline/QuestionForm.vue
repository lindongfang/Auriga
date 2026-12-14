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
const selected = (id: string) => choices.value[current.value]?.includes(id);
function toggle(id: string) {
  if (!props.editable || props.locked) return;
  const i = current.value;
  const prev = choices.value[i]!;
  choices.value[i] = selected(id) ? prev.filter(x => x !== id) : props.card.questions[i]?.multiSelect ? [...prev, id] : [id];
  if (choices.value[i]?.length) confirmed.value.add(i);
  else confirmed.value.delete(i);
}
function labels(i: number) {
  const q = props.card.questions[i]!;
  const ids = props.card.submittedAnswer?.answers.find(entry => entry.questionId === q.id)?.selectedOptionIds ?? [];
  return ids.map(id => q.options.find(o => o.id === id)?.label || id).join("、") || "未选择选项";
}
</script>

<template>
  <div class="bar top-bar">
    <strong v-if="editable" class="q-progress">已确认 {{ confirmed.size }}/{{ card.questions.length }}</strong>
    <strong v-else class="q-progress">{{ card.status === "submitted" ? "已回答" : card.status === "cancelled" ? "已跳过" : "当前只读" }}</strong>
    <button v-if="!editable && card.questions.length > 1" class="step-toggle" @click="all = !all">{{ all ? "逐题查看" : "全部对照" }}</button>
    <div v-if="!all" class="q-steps">
      <button v-for="(q, i) in card.questions" :key="q.id" class="step-btn mono" :aria-pressed="current === i"
              :aria-label="'第 ' + (i + 1) + ' 题'" @click="current = i">{{ i + 1 }}</button>
    </div>
  </div>

  <template v-for="(q, i) in card.questions" :key="q.id">
    <div v-if="all || current === i" class="q-section">
      <strong class="q-prompt">{{ q.prompt }}</strong>
      <template v-if="editable">
        <small class="q-hint">{{ q.multiSelect ? "可多选" : "单选" }} · 再次点击取消选择</small>
        <div class="q-options">
          <button v-for="o in q.options" :key="o.id" class="option" :disabled="locked"
                  :aria-pressed="selected(o.id)" @click="toggle(o.id)">
            {{ o.label }} <span v-if="o.recommended" class="rec-pill">推荐</span>
            <WorkbenchIcon v-if="selected(o.id)" name="check" :size="14" class="opt-check" />
            <small v-if="o.description" class="opt-desc">{{ o.description }}</small>
          </button>
        </div>
      </template>
      <p v-else-if="card.status === 'submitted'" class="q-answer">{{ labels(i) }}</p>
    </div>
  </template>

  <template v-if="editable && card.allowCustomInput === true">
    <textarea v-model="note" aria-label="补充说明" placeholder="补充说明（整组问题共用）" rows="2" :disabled="locked" />
    <small v-if="note.trim() && !ready" class="note-err">补充说明不能超过 16 KiB</small>
  </template>
  <p v-else-if="card.status === 'submitted' && card.allowCustomInput && card.submittedAnswer?.customNote" class="q-answer">
    补充说明 · {{ card.submittedAnswer.customNote }}
  </p>

  <div class="bar foot-bar">
    <template v-if="!all && card.questions.length > 1">
      <button class="btn-secondary" :disabled="!current" @click="current--">上一题</button>
      <button class="btn-secondary" :disabled="current + 1 >= card.questions.length" @click="current++">下一题</button>
    </template>
    <div v-if="editable" class="foot-submit">
      <button class="btn-secondary" :disabled="locked" @click="emit('skip')">跳过</button>
      <button class="btn-primary" :disabled="locked || !ready" @click="emit('answer', choices, note)">提交回答</button>
    </div>
  </div>
</template>

<style scoped>
.bar {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  align-items: center;
}

.top-bar {
  justify-content: space-between;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border-hairline);
}

.q-progress {
  font-size: 12px;
  font-weight: 600;
  color: var(--accent-text);
}

.q-steps {
  display: inline-flex;
  gap: 4px;
}

.step-btn,
.step-toggle {
  height: 24px;
  min-width: 24px;
  padding: 0 7px;
  border-radius: 6px;
  font-size: 11.5px;
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
}
.step-btn:hover,
.step-toggle:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}
.step-btn[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 650;
}

.q-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.q-prompt {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-primary);
}

.q-hint {
  font-size: 11.5px;
  color: var(--text-muted);
}

.q-options {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.option {
  position: relative;
  width: 100%;
  padding: 8px 30px 8px 11px;
  border-radius: 8px;
  text-align: left;
  font-size: 13px;
  font-weight: 550;
  color: var(--text-primary);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  transition: background 110ms ease, border-color 110ms ease;
}
.option:hover:not(:disabled) {
  border-color: var(--border-strong);
}
.option[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent);
}

.opt-check {
  position: absolute;
  right: 10px;
  top: 10px;
  color: var(--accent-text);
}

.rec-pill {
  display: inline-block;
  margin-left: 5px;
  padding: 0 6px;
  border-radius: 4px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--accent-text);
  background: var(--accent-soft);
}

.opt-desc {
  display: block;
  margin-top: 3px;
  font-size: 12px;
  font-weight: 400;
  color: var(--text-muted);
}

textarea {
  width: 100%;
  resize: vertical;
  padding: 8px 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-default);
  color: var(--text-primary);
  font-size: 12.5px;
  outline: none;
}
textarea:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.note-err {
  font-size: 11.5px;
  color: var(--danger-text);
}

.q-answer {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  font-size: 12.5px;
  color: var(--text-primary);
  white-space: pre-wrap;
  user-select: text;
}

.foot-bar {
  padding-top: 4px;
}

.foot-submit {
  margin-left: auto;
  display: inline-flex;
  gap: 7px;
}
</style>
