<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import type { NodeActions } from "../../actions/nodes";
import type { DirectoryNode } from "../../shared/directory";
import { grouped, label } from "../../shared/gateway";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ actions: NodeActions; nodes: readonly DirectoryNode[] }>();
const state = computed(() => props.actions.state);
const name = ref("");
function paste(event: ClipboardEvent) {
  name.value = "";
  props.actions.paste(event.clipboardData?.getData("text/plain") ?? "");
}
function remove(event: Event, node: DirectoryNode) {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  props.actions.ask(node);
}
onBeforeUnmount(() => props.actions.cancel());
</script>

<template>
  <h3>添加远程节点</h3>
  <input type="password" aria-label="粘贴配对码" autocomplete="off" placeholder="在此粘贴短期配对码" :disabled="state.busy"
         spellcheck="false" @paste.prevent="paste" @beforeinput.prevent @drop.prevent @input="($event.target as HTMLInputElement).value = ''" />
  <p v-if="state.notice" role="alert">{{ state.notice }}</p>
  <p v-if="state.progress" role="status">{{ state.progress }}</p>
  <h3>当前桌面保存的节点</h3>
  <p v-if="!nodes.some(n => n.remote)">尚未保存远程节点</p>
  <template v-for="n in nodes" :key="n.nodeId">
    <article v-if="n.remote">
      <strong>{{ n.label }}</strong> · {{ label(n.nodeId) }}
      <p>{{ n.remote.status === "connected" ? "在线" : n.remote.status === "connecting" ? "连接中" : n.remote.reason }}</p>
      <p v-if="n.remote.fingerprint">公钥指纹 <code>{{ grouped(n.remote.fingerprint) }}</code></p>
      <button v-if="n.remote.status === 'disconnected'" :disabled="state.busy" @click="actions.connect(n)">重新连接</button>
      <button v-else :disabled="state.busy" @click="actions.disconnect(n)">断开连接</button>
      <button :disabled="state.busy" @click="remove($event, n)">移除节点</button>
    </article>
  </template>
  <ModalFrame v-if="state.preview" title="核对配对目标" @cancel="actions.cancel">
    <p v-if="state.notice" role="alert">{{ state.notice }}</p>
    <p>目标节点 {{ label(state.preview.node) }}</p>
    <p>{{ state.preview.url }}</p>
    <p>请与远端核对公钥指纹</p>
    <code>{{ grouped(state.preview.fingerprint) }}</code>
    <p>有效至 {{ new Date(state.preview.expires).toLocaleString() }}</p>
    <label>节点备注<input v-model="name" maxlength="100" autocomplete="off" placeholder="可选" /></label>
    <button @click="actions.cancel">取消</button>
    <button @click="actions.pair(name)">确认配对</button>
  </ModalFrame>
  <ModalFrame v-if="state.removing" title="确认移除节点" @cancel="actions.cancel">
    <p>仅删除当前桌面保存的 {{ state.removing.label }}（{{ label(state.removing.nodeId) }}）连接记录，释放暂存附件、清除本窗口对应草稿并断开连接。
      不会撤销对端信任或删除远端会话。</p>
    <button @click="actions.cancel">取消</button>
    <button @click="actions.remove">确认移除</button>
  </ModalFrame>
</template>

<style scoped>
article { padding: 12px 0; border-top: 1px solid var(--divider); }
h3, strong { font-size: 14px; font-weight: 600; }
h3 { margin: 16px 0 10px; }
p, label { display: block; font-size: 13px; line-height: 1.6; margin-block: 8px; }
code { user-select: text; color: var(--text-muted); }
input { display: block; width: 100%; padding: 10px; margin: 6px 0; background: var(--bg-input); border-radius: 8px; user-select: text; }
button { padding: 8px 12px; border-radius: 8px; border: 1px solid var(--divider); font-size: 13px; }
button:hover { background: var(--row-hover); }
button:disabled { opacity: .5; }
[role=alert] { color: var(--warning); }
</style>
