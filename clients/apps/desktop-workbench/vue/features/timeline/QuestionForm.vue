<script setup lang="ts">
import { computed, ref } from "vue";
import type { Message } from "../../models";
import { answer, defaults } from "../../shared/questions";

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
  <div class="bar">
    <strong v-if="editable">已确认 {{ confirmed.size }}/{{ card.questions.length }}</strong>
    <strong v-else>{{ card.status === "submitted" ? "已回答" : card.status === "cancelled" ? "已跳过" : "当前只读" }}</strong>
    <button v-if="!editable && card.questions.length > 1" @click="all = !all">{{ all ? "逐题查看" : "全部对照" }}</button>
    <template v-if="!all">
      <button v-for="(q, i) in card.questions" :key="q.id" :aria-pressed="current === i"
              :aria-label="'第 ' + (i + 1) + ' 题'" @click="current = i">{{ i + 1 }}</button>
    </template>
  </div>
  <template v-for="(q, i) in card.questions" :key="q.id">
    <template v-if="all || current === i">
      <strong>{{ q.prompt }}</strong>
      <template v-if="editable">
        <small>{{ q.multiSelect ? "可多选" : "单选" }} · 再次点击取消选择</small>
        <button v-for="o in q.options" :key="o.id" class="option" :disabled="locked"
                :aria-pressed="selected(o.id)" @click="toggle(o.id)">
          {{ o.label }} <span v-if="o.recommended">推荐</span>
          <small v-if="o.description">{{ o.description }}</small>
        </button>
      </template>
      <p v-else-if="card.status === 'submitted'">{{ labels(i) }}</p>
    </template>
  </template>
  <template v-if="editable && card.allowCustomInput === true">
    <textarea v-model="note" aria-label="补充说明" placeholder="补充说明（整组问题共用）" rows="2" :disabled="locked" />
    <small v-if="note.trim() && !ready">补充说明不能超过 16 KiB</small>
  </template>
  <p v-else-if="card.status === 'submitted' && card.allowCustomInput && card.submittedAnswer?.customNote">补充说明 · {{ card.submittedAnswer.customNote }}</p>
  <div class="bar">
    <template v-if="!all && card.questions.length > 1">
      <button :disabled="!current" @click="current--">上一题</button>
      <button :disabled="current + 1 >= card.questions.length" @click="current++">下一题</button>
    </template>
    <template v-if="editable">
      <button :disabled="locked" @click="emit('skip')">跳过</button>
      <button class="primary" :disabled="locked || !ready" @click="emit('answer', choices, note)">提交回答</button>
    </template>
  </div>
</template>

<style scoped>
.bar { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
button, textarea { max-width: 100%; padding: 7px 10px; border-radius: 8px; background: var(--bg-input); }
textarea { width: 100%; resize: vertical; }
button:hover { background: var(--row-hover); }
button:disabled { opacity: .6; cursor: default; }
.option { text-align: left; }
small { display: block; }
button[aria-pressed=true] { background: var(--row-selected); color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
.primary { background: var(--accent); color: var(--on-accent); margin-left: auto; }
p { white-space: pre-wrap; user-select: text; }
</style>
