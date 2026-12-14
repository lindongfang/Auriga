<script setup lang="ts">
import { usePreferences, useSessionDefaults } from "../../models";
import { computed, ref, watch } from "vue";
import type { Management } from "../../actions/management";
import { managedPath, nativeFork, worktree } from "../../shared/worktree";
import type { DirectoryNode } from "../../shared/directory";
import FolderPicker from "./FolderPicker.vue";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import ModalFrame from "../../ui/ModalFrame.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { RunOptions } from "../conversation";

const props = defineProps<{ node: DirectoryNode; actions: Management; origin: HTMLElement | null }>();
const s = props.actions.state;
const browsing = ref(false);
const browseButton = ref<HTMLButtonElement>();
const editor = computed(() => s.editor!);
const { kind, target, directory } = editor.value;
const titles = { create: "新建会话", fork: "派生会话", rename: "重命名", archive: "归档会话", restore: "恢复会话", delete: "彻底删除" };
const recent = kind === "create" ? usePreferences().recent(props.node) : [];
const fork = kind === "fork";
const creating = fork || kind === "create";
const form = ref({
  title: fork ? "" : target?.title ?? "", path: target?.workspacePath ?? directory,
  driver: "", model: "", permissionMode: "", isolated: fork || (kind === "create" && useSessionDefaults().enabled(props.node)), branch: "",
  base: fork ? target?.gitBranch ?? "" : "", cleanup: false,
});
watch(() => s.editor?.drivers, drivers => {
  if (fork && drivers && target?.harnessId && drivers.some(d => d.id === target.harnessId)) {
    form.value.driver = target.harnessId;
  }
}, { immediate: true });
const native = computed(() => fork && target && nativeFork(target, form.value.driver));
const options = computed(() => editor.value.drivers?.find(d => d.id === form.value.driver)?.options);
const cleanupPath = target && (kind === "delete" || kind === "archive") ? managedPath(target) : null;
const treeError = computed(() => {
  if (!form.value.isolated) return "";
  const result = worktree(form.value.path, form.value.base, form.value.branch, props.node.sessions);
  return typeof result === "string" ? result : "";
});
function selectDriver(driver: string) {
  if (form.value.driver !== driver) Object.assign(form.value, { driver, model: "", permissionMode: "" });
}
</script>

<template>
  <ModalFrame :medium="creating" :title="titles[kind]" :return-to="origin" @cancel="actions.cancel">
    <form class="ed-form" @submit.prevent="actions.submit(form)">
      <p class="ed-target">{{ node.label }}<template v-if="target"> · {{ target.title || "未命名会话" }}（{{ target.sessionId }}）</template></p>
      <p v-if="editor.error" class="ed-alert" role="alert">{{ editor.error }}</p>

      <template v-if="creating">
        <p class="ed-hint">临时会话仅在原上下文存续时可续聊，空闲回收或退出后可能需要新建，历史仍可查看。</p>
        <p v-if="fork" class="fork-path mono">派生当前会话 · {{ form.path }}</p>
        <div v-else class="path">
          <label class="field-label">工作目录<input v-model="form.path" class="field-input mono" placeholder="~/ 或绝对路径" required autocomplete="off" :disabled="s.submitting" /></label>
          <button ref="browseButton" type="button" class="btn-secondary browse-btn" :disabled="s.submitting" @click="browsing = true">
            <WorkbenchIcon name="folder" :size="13" />浏览文件夹
          </button>
        </div>

        <details v-if="recent.length" class="recent">
          <summary>最近工作目录</summary>
          <div class="recent-list">
            <button v-for="path in recent" :key="path" type="button" class="mono" :disabled="s.submitting"
                    @click="form.path = path">{{ path }}</button>
          </div>
        </details>

        <fieldset class="driver-set" :disabled="s.submitting">
          <legend>驱动</legend>
          <p v-if="!editor.drivers" class="ed-hint">正在读取配置…</p>
          <p v-else-if="!editor.drivers.length && !editor.error" class="ed-hint">此节点没有已启用的驱动。</p>
          <div v-else class="driver-grid">
            <button v-for="driver in editor.drivers" :key="driver.id" type="button" class="driver-pill"
                    :aria-pressed="form.driver === driver.id" @click="selectDriver(driver.id)">
              <HarnessIcon :harness="driver.id" :size="14" />{{ driver.name }}
            </button>
          </div>
        </fieldset>

        <p v-if="fork && form.driver" class="ed-status" role="status">{{ native ? "原生派生，继承当前会话历史" : "新建空白会话，不继承历史" }}，使用独立工作树。</p>

        <RunOptions v-if="!fork && options" :key="form.driver" creating :options="options" :disabled="s.submitting"
                    :model="form.model" :permission="form.permissionMode" @change="(key, value) => form[key] = value" />

        <label v-if="!fork" class="check-row"><input v-model="form.isolated" type="checkbox" :disabled="s.submitting" /> 使用独立工作树</label>

        <div v-if="form.isolated" class="wt-box">
          <label class="field-label">基准分支<input v-model="form.base" class="field-input mono" placeholder="留空使用当前分支" :disabled="s.submitting" /></label>
          <label class="field-label">新分支<input v-model="form.branch" class="field-input mono" required placeholder="例如 feature/new-task" :disabled="s.submitting" /></label>
          <p v-if="treeError" class="ed-alert" role="status">{{ treeError }}</p>
        </div>
      </template>

      <label v-if="kind === 'create' || kind === 'rename' || (fork && !native && form.driver)" class="field-label">
        会话标题<input v-model="form.title" class="field-input" :disabled="s.submitting" />
      </label>

      <p v-if="kind === 'delete'" class="ed-danger">此操作不可撤销，可能同时删除原生会话记录。</p>
      <p v-if="kind === 'archive'" class="ed-hint">归档后可从已归档列表恢复。</p>

      <div v-if="cleanupPath" class="cleanup-box">
        <label class="check-row"><input v-model="form.cleanup" type="checkbox" :disabled="s.submitting" /> 同时清理受管工作树</label>
        <p :class="form.cleanup ? 'ed-danger' : 'ed-hint'" class="mono">{{ cleanupPath }} · {{ form.cleanup ? "请求删除此目录及其内容，可能丢失未提交的更改，不可撤销。" : "保留工作树。" }}</p>
      </div>

      <footer>
        <button type="button" class="btn-secondary" :disabled="s.submitting" @click="actions.cancel">取消</button>
        <button type="submit" :class="kind === 'delete' ? 'btn-danger' : 'btn-primary'" :disabled="s.submitting || !!treeError ||
          (kind === 'rename' && !form.title.trim()) || (creating && (!form.path.trim() || !form.driver))">
          {{ s.submitting ? "提交中…" : "确认" + titles[kind] }}
        </button>
      </footer>
    </form>
  </ModalFrame>
  <FolderPicker v-if="browsing" :folders="actions.folders" :node="node.label" :local-node="node.local" :recent="recent"
                :initial="form.path" :origin="browseButton ?? null" @close="browsing = false"
                @choose="form.path = $event; browsing = false" />
</template>

<style scoped>
.ed-form {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  font-size: 13px;
}

.ed-target {
  margin: 0;
  padding: 6px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  font-weight: 550;
  color: var(--text-secondary);
}

.ed-hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-muted);
}

.fork-path {
  margin: 0;
  padding: 7px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  color: var(--text-primary);
}

.ed-alert,
.ed-status,
.ed-danger {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  line-height: 1.55;
}
.ed-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.ed-status {
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}
.ed-danger {
  color: var(--danger-text);
  background: var(--rose-soft);
  border: 1px solid var(--rose-border);
}

.path {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: end;
  gap: 8px;
}

.browse-btn {
  height: 34px;
}

.field-label {
  display: block;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.field-input {
  display: block;
  width: 100%;
  height: 34px;
  margin-top: 5px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 12.5px;
  outline: none;
}
.field-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.recent {
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  padding: 6px 10px;
}
.recent summary {
  cursor: pointer;
  font-size: 12px;
  font-weight: 550;
  color: var(--text-secondary);
}
.recent-list {
  margin-top: 6px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.recent-list button {
  width: 100%;
  padding: 5px 8px;
  border-radius: 5px;
  text-align: left;
  font-size: 11.5px;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}
.recent-list button:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--accent-text);
}

.driver-set {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
.driver-set legend {
  margin-bottom: 6px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.driver-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.driver-pill {
  height: 32px;
  padding: 0 11px;
  border-radius: var(--radius-sm);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
}
.driver-pill:hover:not(:disabled) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}
.driver-pill[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 620;
}

.check-row {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-primary);
}
input[type="checkbox"] {
  appearance: auto;
  -webkit-appearance: auto;
  accent-color: var(--accent-solid);
}

.wt-box,
.cleanup-box {
  padding: 10px 12px;
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

footer {
  margin-top: 4px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
