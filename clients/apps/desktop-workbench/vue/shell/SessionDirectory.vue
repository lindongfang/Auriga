<script setup lang="ts">
import { Monitor, Server, MessagesSquare } from "@lucide/vue";
import type { DirectoryNode } from "../shared/directory";
defineEmits<{ manage: [node: DirectoryNode]; settings: [node: DirectoryNode, origin: EventTarget | null] }>();

defineProps<{ nodes: readonly DirectoryNode[]; error: "host" | "remotes" | null }>();
const states = {
  connecting: "连接中", disconnected: "已断开", loading: "正在加载会话",
  restricted: "无会话读取权限", ready: "在线", failed: "会话同步失败",
};
</script>

<template>
  <div class="directory">
    <header><MessagesSquare :size="20" /><h1>会话</h1><span>只读</span></header>
    <p v-if="error" role="alert">{{ error === "host" ? "桌面宿主不可用" : "无法获取远程节点列表" }}</p>
    <p v-else-if="!nodes.length" role="status">正在连接桌面宿主</p>
    <section v-for="node in nodes" :key="node.nodeId" :aria-label="node.label">
      <h2>
        <component :is="node.local ? Monitor : Server" :size="16" />
        {{ node.label }}
        <span role="status" :aria-label="states[node.status]" :class="node.status">{{ states[node.status] }}</span>
        <button v-if="node.settings" @click="$emit('settings', node, $event.currentTarget)">设置</button>
        <button v-if="node.status === 'ready'" type="button" @click="$emit('manage', node)">管理会话</button>
      </h2>
      <ul v-if="node.sessions.length">
        <li v-for="row in node.sessions" :key="row.sessionId">
          <span>{{ row.title || "未命名会话" }}</span>
          <small v-if="row.isRunning">运行中</small>
        </li>
      </ul>
      <p v-else-if="node.status === 'ready'">暂无会话</p>
    </section>
  </div>
</template>

<style scoped>
.directory {
  max-width: 840px;
  margin-inline: auto;
  padding: 48px clamp(16px, 5vw, 56px);
  overflow-wrap: anywhere;
  font-family: var(--font-sans);
}
header, h2, li { display: flex; gap: 10px; align-items: center; }
header { margin-bottom: 28px; color: var(--accent); }
header svg { color: currentColor; }
h1 { font-size: 22px; font-weight: 600; color: var(--text-primary); }
header span { background: var(--accent-soft); padding: 2px 8px; border-radius: 6px; font-size: 12px; }
section { margin-block: 20px; }
h2 { flex-wrap: wrap; font-weight: 600; padding: 10px 14px; background: var(--bg-sidebar); border-radius: 8px; }
h2 span, small { margin-left: auto; white-space: nowrap; font-size: 12px; font-weight: 400; color: var(--text-muted); }
.ready, small { color: var(--positive); }
button { flex-shrink: 0; font-size: 13px; color: var(--accent); border-radius: 6px; padding: 5px 8px; }
.failed, [role="alert"] { color: var(--warning); }
li, p { padding: 14px; }
li + li { border-top: 1px solid var(--divider); }
p { color: var(--text-muted); }
</style>
