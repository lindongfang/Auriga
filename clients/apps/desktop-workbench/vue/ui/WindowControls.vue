<script setup lang="ts">
defineProps<{ maximized: boolean }>();
defineEmits<{ minimize: []; toggleMaximize: []; close: [] }>();
</script>

<template>
  <div class="win-controls-dock" role="group" aria-label="窗口控制" data-tauri-drag-region="false">
    <button type="button" class="win-btn" aria-label="最小化窗口" title="最小化" @click="$emit('minimize')">
      <svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true">
        <path d="M1 5h8" stroke="currentColor" stroke-width="1" fill="none" />
      </svg>
    </button>
    <button type="button" class="win-btn" :aria-label="maximized ? '还原窗口' : '最大化窗口'"
            :title="maximized ? '向下还原' : '最大化'" @click="$emit('toggleMaximize')">
      <svg v-if="maximized" viewBox="0 0 10 10" width="10" height="10" aria-hidden="true">
        <path d="M2.5 3.5h5v5h-5z" stroke="currentColor" stroke-width="1" fill="none" />
        <path d="M3.5 3.5v-1.5h5v5h-1.5" stroke="currentColor" stroke-width="1" fill="none" />
      </svg>
      <svg v-else viewBox="0 0 10 10" width="10" height="10" aria-hidden="true">
        <rect x="1.5" y="1.5" width="7" height="7" stroke="currentColor" stroke-width="1" fill="none" />
      </svg>
    </button>
    <button type="button" class="win-btn win-close" aria-label="关闭窗口" title="关闭" @click="$emit('close')">
      <svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true">
        <path d="M1.5 1.5l7 7M8.5 1.5l-7 7" stroke="currentColor" stroke-width="1.1" fill="none" />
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
  z-index: var(--level-nested);
  display: flex;
  align-items: stretch;
  pointer-events: auto;
}

.win-btn {
  width: 34px;
  height: 100%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  background: transparent;
  border-radius: 0;
  transition: background 100ms ease, color 100ms ease;
}

.win-btn svg {
  width: 10px;
  height: 10px;
  flex-shrink: 0;
}

.win-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.win-btn.win-close:hover {
  background: var(--rose-solid);
  color: var(--on-rose);
}
</style>
