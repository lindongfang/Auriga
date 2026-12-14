<script setup lang="ts">
import { ref } from "vue";
import { Folder } from "@lucide/vue";
import { modes, useAppearance } from "../../models";
import type { SessionRow } from "../../shared/directory";
import ModalFrame from "../../ui/ModalFrame.vue";

defineProps<{ row: SessionRow; forkable: boolean }>();
defineEmits<{ fork: [origin: HTMLElement | undefined] }>();
const appearance = useAppearance();
const open = ref(false);
const trigger = ref<HTMLButtonElement>();
</script>

<template>
  <button ref="trigger" class="workspace-info" aria-label="工作区详情" aria-haspopup="dialog"
          :title="row.workspacePath" @click="open = true">
    <Folder /><span>{{ row.gitBranch || "工作区" }}</span>
  </button>
  <ModalFrame v-if="open" title="工作区详情" :return-to="trigger ?? null" @cancel="open = false">
    <dl>
      <dt>工作目录</dt><dd>{{ row.workspacePath || "未提供" }}</dd>
      <dt>分支</dt><dd>{{ row.gitBranch || "未提供" }}</dd>
      <dt>工作树</dt>
      <dd>{{ row.worktreeCleaned ? "已清理" : row.isWorktree === false ? "未使用独立工作树" : row.worktreePath || "未提供" }}</dd>
      <dt>模型</dt><dd>{{ row.model || "未提供" }}</dd>
    </dl>
    <p>{{ row.supportsNativeResume ? "工具声明支持原生恢复，实际结果以本次执行为准。" :
      "恢复能力未知。临时会话在空闲回收或退出后可能需要新建，历史仍可查看。" }}</p>
    <div role="group" aria-label="展示模式">
      <button v-for="[id, label] of modes" :key="id" :aria-pressed="appearance.mode === id"
              @click="appearance.selectMode(id)">{{ label }}</button>
    </div>
    <footer>
      <button v-if="forkable" @click="open = false; $emit('fork', trigger)">派生会话</button>
      <button @click="open = false">关闭</button>
    </footer>
  </ModalFrame>
</template>

<style scoped>
button, footer, [role="group"] { display: flex; align-items: center; gap: 6px; }
button { padding: 6px 8px; border-radius: 8px; font-size: 13px; }
.workspace-info { max-width: 30%; min-width: 0; color: var(--text-muted); }
svg { width: 16px; height: 16px; flex: none; }
span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 10px; font-size: 14px; }
dd { user-select: text; }
dt, p { color: var(--text-muted); }
p { margin-block: 14px; font-size: 13px; }
footer, [role="group"] { flex-wrap: wrap; }
footer { margin-top: 16px; justify-content: flex-end; }
button:hover, [aria-pressed="true"] { background: var(--row-selected); color: var(--accent); }
</style>
