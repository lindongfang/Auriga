<script setup lang="ts">
import { ref, watch } from "vue";
import OptionPopover from "../../../ui/OptionPopover.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

const props = defineProps<{ driver: string; forkable: boolean }>();
const emit = defineEmits<{ fork: [origin: HTMLElement] }>();
const open = ref(false);
const trigger = ref<HTMLButtonElement>();
watch(() => props.forkable, allowed => { if (!allowed) open.value = false; });

function fork() {
  const origin = trigger.value;
  if (!props.forkable || !open.value || !origin?.isConnected) return;
  open.value = false;
  emit("fork", origin);
}
</script>

<template>
  <div class="session-actions">
    <span class="locked-driver" role="img" :aria-label="'已锁定驱动 · ' + driver" :title="'已锁定驱动 · ' + driver">
      <WorkbenchIcon name="lock" :size="12" />
      <span>{{ driver }}</span>
    </span>
    <OptionPopover v-if="forkable" v-model:open="open" label="分叉菜单">
      <template #trigger>
        <button ref="trigger" type="button" aria-label="分叉菜单" title="分叉菜单" class="fork-trigger"
                @keydown.down.prevent="open = true" @keydown.up.prevent="open = true">
          <WorkbenchIcon name="git-fork" :size="13" />
          <WorkbenchIcon name="chevron-down" :size="11" />
        </button>
      </template>
      <div class="fork-menu" role="menu" aria-label="分叉菜单">
        <button type="button" role="menuitem" @click="fork">
          <WorkbenchIcon name="git-fork" :size="14" />从当前会话分叉
        </button>
      </div>
    </OptionPopover>
  </div>
</template>

<style scoped>
.session-actions,
.locked-driver,
.fork-trigger,
.fork-menu button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.session-actions {
  max-width: 100%;
  gap: 0;
  border-radius: 6px;
  border: 1px solid var(--border-hairline);
  color: var(--text-secondary);
  background: var(--bg-surface);
}

.locked-driver {
  height: 24px;
  padding: 0 7px;
}

.locked-driver span {
  max-width: 10em;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.fork-trigger {
  flex-shrink: 0;
  height: 24px;
  padding: 0 5px;
  gap: 2px;
  border-left: 1px solid var(--border-hairline);
  border-radius: 0 5px 5px 0;
}

.fork-menu {
  max-width: calc(100vw - 16px);
  padding: 4px;
  background: var(--bg-elevated);
  color: var(--text-primary);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow-popover);
  font-size: 13px;
}

.fork-menu button {
  padding: 6px 9px;
  border-radius: 5px;
}

.fork-trigger[aria-expanded="true"],
.fork-menu button:focus-visible {
  background: var(--bg-surface-active);
}

@media (hover: hover) and (pointer: fine) {
  .fork-trigger:hover,
  .fork-menu button:hover {
    background: var(--bg-surface-hover);
  }
}
</style>
