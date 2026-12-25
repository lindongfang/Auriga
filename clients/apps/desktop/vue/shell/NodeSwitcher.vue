<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import type { DirectoryNode } from "../shared/directory";
import WorkbenchIcon from "../ui/WorkbenchIcon.vue";

const props = defineProps<{
  current: DirectoryNode | null;
  nodes: readonly DirectoryNode[];
  remoteError?: boolean;
  disabled?: boolean;
}>();

const emit = defineEmits<{
  select: [node: DirectoryNode];
  settings: [node: DirectoryNode, origin: EventTarget | null];
}>();

const states: Record<DirectoryNode["status"], string> = {
  connecting: "连接中",
  disconnected: "已断开",
  loading: "正在加载会话",
  restricted: "无会话读取权限",
  ready: "在线",
  failed: "会话同步失败",
};

const open = defineModel<boolean>("open", { default: false });
const box = ref<HTMLElement>();
const trigger = ref<HTMLButtonElement>();

function dotClass(status?: DirectoryNode["status"]) {
  if (status === "ready") return "online";
  if (status === "connecting" || status === "loading") return "warn pulse";
  if (status === "failed") return "danger";
  return "muted";
}

function toggle() {
  if (props.disabled) return;
  open.value = !open.value;
}

function closeMenu(restoreFocus = false) {
  if (!open.value) return;
  open.value = false;
  if (restoreFocus) void nextTick(() => trigger.value?.focus());
}

function pick(node: DirectoryNode) {
  if (node.status !== "ready" || props.disabled) return;
  open.value = false;
  emit("select", node);
}

function configure(node: DirectoryNode, event: Event) {
  const origin = event.currentTarget;
  open.value = false;
  emit("settings", node, origin ?? trigger.value ?? null);
}

function onPointerDown(event: PointerEvent) {
  if (!open.value) return;
  if (event.target instanceof Node && !box.value?.contains(event.target)) {
    open.value = false;
  }
}

onMounted(() => document.addEventListener("pointerdown", onPointerDown));
onBeforeUnmount(() => document.removeEventListener("pointerdown", onPointerDown));
defineExpose({ focus: () => trigger.value?.focus() });
</script>

<template>
  <div ref="box" class="node-switcher" @keydown.esc.stop.prevent="closeMenu(true)">
    <button ref="trigger" type="button" class="node-chip" :class="{ open, filtered: current }"
            aria-label="切换节点" title="切换运行环境节点"
            :aria-expanded="open" :disabled="disabled || !nodes.length" @click="toggle">
      <span class="status-dot tiny" :class="dotClass(current?.status)" aria-hidden="true" />
      <span class="node-chip-label">{{ current?.label ?? "连接中…" }}</span>
      <WorkbenchIcon name="chevron-down" :size="10" class="node-caret" />
    </button>

    <div v-if="open" class="node-popover" aria-label="节点列表">
      <div class="node-popover-head">筛选运行环境节点</div>
      <div v-if="remoteError" role="alert" class="node-error">无法获取远程节点列表</div>
      <div v-for="item in nodes" :key="item.nodeId" role="region" :aria-label="item.label"
           class="node-entry" :class="{ current: item.nodeId === current?.nodeId }">
        <component :is="item.status === 'ready' ? 'button' : 'div'" class="node-pick"
                   :type="item.status === 'ready' ? 'button' : undefined"
                   :aria-label="item.label" :aria-current="item.nodeId === current?.nodeId" @click="pick(item)">
          <span class="node-label">
            <span class="status-dot" :class="dotClass(item.status)" aria-hidden="true" />
            <span class="node-name">{{ item.label }}</span>
            <span v-if="item.local" class="node-local-tag">本地</span>
          </span>
          <span role="status" :aria-label="states[item.status]" class="node-state" :class="{ unavailable: item.status !== 'ready' }">
            {{ item.status === "ready" ? item.sessions.length : states[item.status] }}
          </span>
        </component>
        <button v-if="item.settings" type="button" class="icon-btn node-cfg" aria-label="设置" title="节点设置"
                @click="configure(item, $event)">
          <WorkbenchIcon name="settings" :size="13" />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.node-switcher {
  position: static;
  min-width: 0;
  flex-shrink: 1;
  display: inline-flex;
  align-items: center;
}

.node-chip {
  height: 24px;
  padding: 0 8px;
  border-radius: 999px;
  background: transparent;
  border: 1px solid transparent;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--text-muted);
  min-width: 0;
  max-width: 116px;
  transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.node-chip.open {
  background: var(--bg-surface);
  color: var(--text-primary);
}

@media (hover: hover) and (pointer: fine) {
  .node-chip:hover:not(:disabled) {
    background: var(--bg-surface);
    color: var(--text-primary);
  }
}

.node-chip.filtered {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 550;
}

.status-dot.tiny {
  width: 5.5px;
  height: 5.5px;
}

.node-chip-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.node-caret { flex-shrink: 0; }

.node-popover {
  position: absolute;
  top: calc(100% + 2px);
  left: 0;
  right: 0;
  width: auto;
  min-width: 0;
  max-height: min(360px, 65vh);
  overflow-y: auto;
  overflow-x: hidden;
  padding: 6px;
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popover);
  z-index: var(--level-popover);
}

.node-popover-head {
  padding: 4px 8px 6px;
  font-size: 11px;
  color: var(--text-muted);
}

.node-error {
  padding: 6px 8px;
  border-radius: 7px;
  font-size: 11.5px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.node-entry {
  position: relative;
  border-radius: 6px;
  color: var(--text-primary);
  font-size: 12px;
}

.node-entry.current {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 600;
}

.node-pick {
  width: 100%;
  padding: 7px 9px;
  border-radius: inherit;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font: inherit;
  color: inherit;
  text-align: left;
}

.node-label {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}

.node-name,
.node-state {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.node-local-tag {
  flex-shrink: 0;
  padding: 0 5px;
  height: 18px;
  line-height: 16px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
}

.node-state {
  flex-shrink: 0;
  max-width: 55%;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}

.node-state.unavailable { color: var(--amber); }

.node-cfg {
  position: absolute;
  right: 4px;
  top: 50%;
  transform: translateY(-50%);
  width: 24px;
  height: 24px;
  opacity: 0.65;
  transition: opacity var(--duration-fast) ease, background var(--duration-fast) ease, color var(--duration-fast) ease;
}

.node-entry:has(.node-cfg) .node-pick { padding-right: 32px; }

.node-entry:focus-within .node-cfg { opacity: 1; }

@media (hover: hover) and (pointer: fine) {
  .node-entry:not(.current):hover { background: var(--bg-surface-hover); }
  .node-entry:hover .node-cfg { opacity: 1; }
}
</style>
