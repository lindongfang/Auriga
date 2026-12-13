<script setup lang="ts">
import { ref } from "vue";
import type { Turn } from "../../actions/turn";
import { targets, type ReviewForm } from "../../shared/native-review";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ turn: Turn; blocked: string; origin: HTMLElement | null }>();
const emit = defineEmits<{ close: [] }>();
const form = ref<ReviewForm>({ kind: "uncommittedChanges", branch: "", sha: "", title: "", instructions: "" });
const error = ref("");
function submit() {
  error.value = props.turn.review(form.value);
  if (!error.value) emit("close");
}
</script>

<template>
  <ModalFrame title="代码审查" :return-to="origin" @cancel="emit('close')">
    <form @submit.prevent="submit">
      <p>审查结果将显示在当前会话中。</p>
      <fieldset>
        <legend>审查目标</legend>
        <button v-for="[kind, text] in targets" :key="kind" type="button" :aria-pressed="form.kind === kind"
                @click="form.kind = kind; error = ''">{{ text }}</button>
      </fieldset>
      <p v-if="form.kind === 'uncommittedChanges'">检查当前工作树中已暂存、未暂存和未跟踪的改动。</p>
      <label v-if="form.kind === 'baseBranch'">基准分支<input v-model="form.branch" /></label>
      <template v-if="form.kind === 'commit'">
        <label>提交哈希<input v-model="form.sha" /></label>
        <label>提交标题（可选）<input v-model="form.title" /></label>
      </template>
      <label v-if="form.kind === 'custom'">审查指令<textarea v-model="form.instructions" rows="5" /></label>
      <p v-if="blocked || error" role="alert">{{ blocked || error }}</p>
      <footer>
        <button type="button" @click="emit('close')">取消</button>
        <button type="submit" :disabled="!!blocked">开始审查</button>
      </footer>
    </form>
  </ModalFrame>
</template>

<style scoped>
form { display: grid; gap: 16px; font-size: 14px; }
p { color: var(--text-muted); }
[role="alert"] { color: var(--warning); }
fieldset, label { min-width: 0; }
input, textarea { display: block; width: 100%; margin-top: 6px; border: 1px solid var(--divider); border-radius: 8px; padding: 8px; }
button { padding: 8px 12px; border-radius: 8px; margin: 6px 5px 0 0; background: var(--bg-sidebar); }
button[aria-pressed="true"] { color: var(--accent); background: var(--accent-soft); }
button[type="submit"] { background: var(--accent); color: var(--on-accent); }
button:disabled { opacity: .55; }
footer { text-align: right; }
</style>
