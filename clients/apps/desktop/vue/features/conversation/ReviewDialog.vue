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
    <form class="rev-form" @submit.prevent="submit">
      <p class="rev-hint">审查结果将显示在当前会话中。</p>

      <fieldset class="target-set">
        <legend>审查目标</legend>
        <div class="target-grid">
          <button v-for="[kind, text] in targets" :key="kind" type="button" class="target-btn" :aria-pressed="form.kind === kind"
                  @click="form.kind = kind; error = ''">{{ text }}</button>
        </div>
      </fieldset>

      <p v-if="form.kind === 'uncommittedChanges'" class="rev-desc">检查当前工作树中已暂存、未暂存和未跟踪的改动。</p>

      <label v-if="form.kind === 'baseBranch'" class="field-label">基准分支<input v-model="form.branch" class="ui-input field-input mono" /></label>

      <template v-if="form.kind === 'commit'">
        <label class="field-label">提交哈希<input v-model="form.sha" class="ui-input field-input mono" /></label>
        <label class="field-label">提交标题（可选）<input v-model="form.title" class="ui-input field-input" /></label>
      </template>

      <label v-if="form.kind === 'custom'" class="field-label">审查指令<textarea v-model="form.instructions" class="ui-textarea field-area" rows="5" /></label>

      <p v-if="blocked || error" class="ui-alert rev-alert" role="alert">{{ blocked || error }}</p>

      <footer class="ui-modal-foot rev-foot">
        <button type="button" class="btn-secondary" @click="emit('close')">取消</button>
        <button type="submit" class="btn-primary" :disabled="!!blocked">开始审查</button>
      </footer>
    </form>
  </ModalFrame>
</template>

<style scoped>
.rev-form {
  display: grid;
  gap: 12px;
  font-size: 13px;
}

.rev-hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.rev-desc {
  margin: 0;
  padding: 9px 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  font-size: 12.5px;
  color: var(--text-secondary);
}

.target-set {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
.target-set legend {
  margin-bottom: 6px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.target-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}

.target-btn {
  min-height: 33px;
  padding: 5px 10px;
  border-radius: var(--radius-sm);
  font-size: var(--font-size-sm);
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
}
.target-btn[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 620;
}

@media (hover: hover) and (pointer: fine) {
  .target-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
}

.field-label {
  display: block;
  min-width: 0;
  font-size: var(--font-size-sm);
  font-weight: 550;
  color: var(--text-secondary);
}

.field-input,
.field-area {
  margin-top: 5px;
}

.rev-alert {
  margin-bottom: 0;
}

.rev-foot {
  margin-top: 4px;
}
</style>
