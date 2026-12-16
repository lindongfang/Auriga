<script setup lang="ts">
defineProps<{ maximized: boolean }>();
defineEmits<{ minimize: []; toggleMaximize: []; close: [] }>();
</script>

<template>
  <div class="win-controls-dock" role="group" aria-label="窗口控制" data-tauri-drag-region="false">
    <button type="button" class="win-btn" aria-label="最小化窗口" title="最小化" @click="$emit('minimize')">
      <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <line x1="5" y1="12" x2="19" y2="12" />
      </svg>
    </button>
    <button type="button" class="win-btn" :aria-label="maximized ? '还原窗口' : '最大化窗口'"
            :title="maximized ? '向下还原' : '最大化'" @click="$emit('toggleMaximize')">
      <svg v-if="maximized" viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="4.5" y="7.5" width="12" height="12" rx="1.8" />
        <path d="M8.5 7.5V6a1.8 1.8 0 0 1 1.8-1.8h7.4A1.8 1.8 0 0 1 19.5 6v7.4a1.8 1.8 0 0 1-1.8 1.8h-1.2" />
      </svg>
      <svg v-else viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="4.5" y="4.5" width="15" height="15" rx="2" />
      </svg>
    </button>
    <button type="button" class="win-btn win-close" aria-label="关闭窗口" title="关闭" @click="$emit('close')">
      <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M18 6 6 18M6 6l12 12" />
      </svg>
    </button>
  </div>
</template>

<style scoped>
.win-controls-dock {
  position: fixed;
  top: 0;
  right: 0;
  width: 102px;
  height: var(--window-controls-height, 38px);
  padding: 0 8px 0 10px;
  z-index: var(--level-nested);
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 3px;
  pointer-events: auto;
}

.win-controls-dock::before {
  content: "";
  position: absolute;
  left: 0;
  top: 50%;
  transform: translateY(-50%);
  width: 1px;
  height: 14px;
  background: var(--border-hairline);
  pointer-events: none;
}

.win-btn {
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--radius-control);
  flex-shrink: 0;
  transition: background var(--duration-fast) ease, border-color var(--duration-fast) ease, color var(--duration-fast) ease;
}

.win-btn svg {
  flex-shrink: 0;
}

@media (hover: hover) and (pointer: fine) {
  .win-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-hairline);
    color: var(--text-primary);
  }

  .win-btn.win-close:hover {
    background: var(--rose-solid);
    border-color: var(--rose-solid);
    color: var(--on-rose);
  }
}
</style>
