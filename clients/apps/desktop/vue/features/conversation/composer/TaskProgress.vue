<script setup lang="ts">
import { ref, useId } from "vue";
import type { Message } from "../../../models";
import { stepStatus } from "../../../shared/cards";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

defineProps<{ plan: NonNullable<Message["planChecklist"]>; done: number }>();
const listId = useId();
const expanded = ref(false);
</script>

<template>
  <div class="task-progress" :class="{ expanded }">
    <button type="button" class="task-toggle" :aria-expanded="expanded" :aria-controls="expanded ? listId : undefined"
            @click="expanded = !expanded">
      <WorkbenchIcon name="list-checks" :size="14" />
      <span>任务进度</span>
      <span class="task-title" :title="plan.title ?? undefined">{{ plan.title }}</span>
      <span class="task-count">{{ done }}/{{ plan.items.length }}</span>
      <WorkbenchIcon :name="expanded ? 'chevron-up' : 'chevron-down'" :size="13" />
    </button>
    <div role="progressbar" aria-label="已完成任务" :aria-valuenow="done" :aria-valuemax="plan.items.length" class="task-track">
      <div :style="{ width: (100 * done / plan.items.length) + '%' }" />
    </div>
    <ol v-if="expanded" :id="listId" class="task-list" aria-label="任务清单" tabindex="0">
      <li v-for="(item, position) in plan.items" :key="position">
        <span class="task-status" :class="{ active: item.status === 'in_progress' }">{{ stepStatus[item.status] ?? stepStatus.unknown }}</span>
        <span class="selectable-content">{{ item.text }}</span>
      </li>
    </ol>
  </div>
</template>

<style scoped>
.task-progress {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 35px;
  padding: 4px 12px 0;
  color: var(--text-secondary);
  font-size: 12px;
}

.task-progress.expanded {
  min-height: 70px;
}

.task-toggle {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  width: 100%;
  min-height: 28px;
  gap: 6px;
  border-radius: var(--radius-sm);
  white-space: nowrap;
  font-weight: 550;
}

.task-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: start;
  color: var(--text-muted);
  font-weight: 400;
}

.task-count {
  font-variant-numeric: tabular-nums;
}

.task-track {
  flex-shrink: 0;
  height: 3px;
  border-radius: 3px;
  background: var(--border-hairline);
}

.task-track > div {
  height: 100%;
  border-radius: inherit;
  background: var(--accent);
}

.task-list {
  min-width: 0;
  min-height: 0;
  max-height: min(140px, 16dvh);
  overflow: auto;
  overscroll-behavior: contain;
  margin: 4px 0 0;
  padding: 0;
}

.task-list li {
  display: grid;
  grid-template-columns: 3.5em minmax(0, 1fr);
  gap: 6px;
  padding: 3px 0;
  overflow-wrap: anywhere;
  line-height: 1.5;
}

.task-status {
  color: var(--text-muted);
}

.task-status.active {
  color: var(--accent-text);
}

@media (hover: hover) and (pointer: fine) {
  .task-toggle:hover {
    color: var(--accent-text);
    background: var(--bg-surface-hover);
  }
}
</style>
