<script setup lang="ts">
import { usePreferences, useSessionDefaults } from "../../models";
import { computed, ref, watch } from "vue";
import type { Management } from "../../actions/management";
import { managedPath, nativeFork, worktree } from "../../shared/worktree";
import type { DirectoryNode } from "../../shared/directory";
import FolderPicker from "./FolderPicker.vue";
import ModalFrame from "../../ui/ModalFrame.vue";
import { RunOptions } from "../conversation";

const props = defineProps<{ node: DirectoryNode; actions: Management; origin: HTMLElement | null }>();
const s = props.actions.state;
const browsing = ref(false);
const browseButton = ref<HTMLButtonElement>();
const editor = computed(() => s.editor!);
const { kind, target, directory } = editor.value;
const titles = { create: "新建会话", fork: "派生会话", rename: "重命名", archive: "归档会话", restore: "恢复会话", delete: "彻底删除" };
const recent = kind === "create" ? usePreferences().recent(props.node.nodeId) : [];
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
  <ModalFrame :title="titles[kind]" :return-to="origin" @cancel="actions.cancel">
    <form @submit.prevent="actions.submit(form)">
      <p>{{ node.label }}<template v-if="target"> · {{ target.title || "未命名会话" }}（{{ target.sessionId }}）</template></p>
      <p v-if="editor.error" role="alert">{{ editor.error }}</p>
      <template v-if="creating">
        <p>临时会话仅在原上下文存续时可续聊，空闲回收或退出后可能需要新建，历史仍可查看。</p>
        <p v-if="fork">派生当前会话 · {{ form.path }}</p>
        <div v-else class="path">
          <label>工作目录<input v-model="form.path" placeholder="~/ 或绝对路径" required autocomplete="off" :disabled="s.submitting" /></label>
          <button ref="browseButton" type="button" :disabled="s.submitting" @click="browsing = true">浏览文件夹</button>
        </div>
        <details v-if="recent.length" class="recent">
          <summary>最近工作目录</summary>
          <button v-for="path in recent" :key="path" type="button" :disabled="s.submitting"
                  @click="form.path = path">{{ path }}</button>
        </details>
        <fieldset :disabled="s.submitting">
          <legend>驱动</legend>
          <p v-if="!editor.drivers">正在读取配置…</p>
          <p v-else-if="!editor.drivers.length && !editor.error">此节点没有已启用的驱动。</p>
          <button v-for="driver in editor.drivers" :key="driver.id" type="button"
                  :aria-pressed="form.driver === driver.id" @click="selectDriver(driver.id)">{{ driver.name }}</button>
        </fieldset>
        <p v-if="fork && form.driver" role="status">{{ native ? "原生派生，继承当前会话历史" : "新建空白会话，不继承历史" }}，使用独立工作树。</p>
        <RunOptions v-if="!fork && options" :key="form.driver" creating :options="options" :disabled="s.submitting"
                    :model="form.model" :permission="form.permissionMode" @change="(key, value) => form[key] = value" />
        <label v-if="!fork"><input v-model="form.isolated" type="checkbox" :disabled="s.submitting" /> 使用独立工作树</label>
        <template v-if="form.isolated">
          <label>基准分支<input v-model="form.base" placeholder="留空使用当前分支" :disabled="s.submitting" /></label>
          <label>新分支<input v-model="form.branch" required placeholder="例如 feature/new-task" :disabled="s.submitting" /></label>
          <p v-if="treeError" role="status">{{ treeError }}</p>
        </template>
      </template>
      <label v-if="kind === 'create' || kind === 'rename' || (fork && !native && form.driver)">会话标题<input v-model="form.title" :disabled="s.submitting" /></label>
      <p v-if="kind === 'delete'" class="danger">此操作不可撤销，可能同时删除原生会话记录。</p>
      <p v-if="kind === 'archive'">归档后可从已归档列表恢复。</p>
      <template v-if="cleanupPath">
        <label><input v-model="form.cleanup" type="checkbox" :disabled="s.submitting" /> 同时清理受管工作树</label>
        <p :class="{ danger: form.cleanup }">{{ cleanupPath }} · {{ form.cleanup ? "请求删除此目录及其内容，可能丢失未提交的更改，不可撤销。" : "保留工作树。" }}</p>
      </template>
      <footer>
        <button type="button" :disabled="s.submitting" @click="actions.cancel">取消</button>
        <button type="submit" class="primary" :disabled="s.submitting || !!treeError ||
          (kind === 'rename' && !form.title.trim()) || (creating && (!form.path.trim() || !form.driver))">
          {{ s.submitting ? "提交中…" : "确认" + titles[kind] }}
        </button>
      </footer>
    </form>
  </ModalFrame>
  <FolderPicker v-if="browsing" :folders="actions.folders" :node="node.label" :initial="form.path"
                :origin="browseButton ?? null" @close="browsing = false" @choose="form.path = $event; browsing = false" />
</template>

<style scoped>
.path { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: end; gap: 6px; }
.path button { margin: 0; }
.recent summary { cursor: pointer; }
.recent button { display: block; max-width: 100%; margin-inline: 0; text-align: left; overflow-wrap: anywhere; }
form { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; font-size: 14px; }
input:not([type="checkbox"]) { display: block; width: 100%; margin-top: 6px; border: 1px solid var(--divider); border-radius: 6px; padding: 8px; }
fieldset { min-width: 0; }
button { padding: 7px 10px; border-radius: 8px; background: var(--bg-sidebar); margin: 4px; }
button[aria-pressed="true"] { background: var(--row-selected); color: var(--accent); }
button:disabled { opacity: .55; }
.primary { background: var(--accent); color: var(--on-accent); }
p { color: var(--text-muted); font-size: 13px; }
.danger, [role="alert"] { color: var(--warning); }
footer { text-align: right; }
</style>
