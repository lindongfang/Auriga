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
  <div class="nd-card">
    <div class="nd-head"><h3>添加远程节点</h3></div>
    <div class="nd-body">
      <input type="password" class="nd-input" aria-label="粘贴配对码" autocomplete="off" placeholder="在此粘贴短期配对码" :disabled="state.busy"
             spellcheck="false" @paste.prevent="paste" @beforeinput.prevent @drop.prevent @input="($event.target as HTMLInputElement).value = ''" />
      <p v-if="state.notice" class="nd-alert" role="alert">{{ state.notice }}</p>
      <p v-if="state.progress" class="nd-status" role="status">{{ state.progress }}</p>
    </div>
  </div>

  <div class="nd-card">
    <div class="nd-head"><h3>当前桌面保存的节点</h3></div>
    <p v-if="!nodes.some(n => n.remote)" class="nd-empty">尚未保存远程节点</p>
    <template v-for="n in nodes" :key="n.nodeId">
      <article v-if="n.remote" class="nd-row">
        <div class="nd-main">
          <div class="nd-title">
            <span class="status-dot" :class="n.remote.status === 'connected' ? 'online' : n.remote.status === 'connecting' ? 'warn pulse' : 'muted'" aria-hidden="true" />
            <strong>{{ n.label }}</strong>
            <span class="nd-id mono">{{ " · " + label(n.nodeId) }}</span>
          </div>
          <p class="nd-sub">{{ n.remote.status === "connected" ? "在线" : n.remote.status === "connecting" ? "连接中" : n.remote.reason }}</p>
          <p v-if="n.remote.fingerprint" class="nd-fp">公钥指纹 <code class="mono">{{ grouped(n.remote.fingerprint) }}</code></p>
        </div>
        <div class="nd-actions">
          <button v-if="n.remote.status === 'disconnected'" class="btn-secondary" :disabled="state.busy" @click="actions.connect(n)">重新连接</button>
          <button v-else class="btn-secondary" :disabled="state.busy" @click="actions.disconnect(n)">断开连接</button>
          <button class="btn-danger" :disabled="state.busy" @click="remove($event, n)">移除节点</button>
        </div>
      </article>
    </template>
  </div>

  <ModalFrame v-if="state.preview" nested title="核对配对目标" @cancel="actions.cancel">
    <p v-if="state.notice" class="nd-alert" role="alert">{{ state.notice }}</p>
    <div class="pair-box">
      <p>目标节点 <strong class="mono">{{ label(state.preview.node) }}</strong></p>
      <p class="mono">{{ state.preview.url }}</p>
      <p>请与远端核对公钥指纹</p>
      <code class="fp-block mono">{{ grouped(state.preview.fingerprint) }}</code>
      <p class="muted-text">有效至 {{ new Date(state.preview.expires).toLocaleString() }}</p>
    </div>
    <label class="pair-label">节点备注<input v-model="name" class="nd-input" maxlength="100" autocomplete="off" placeholder="可选" /></label>
    <div class="modal-foot">
      <button class="btn-secondary" @click="actions.cancel">取消</button>
      <button class="btn-primary" @click="actions.pair(name)">确认配对</button>
    </div>
  </ModalFrame>

  <ModalFrame v-if="state.removing" nested title="确认移除节点" @cancel="actions.cancel">
    <p class="confirm-text">仅删除当前桌面保存的 {{ state.removing.label }}（{{ label(state.removing.nodeId) }}）连接记录，释放暂存附件、清除本窗口对应草稿并断开连接。
      不会撤销对端信任或删除远端会话。</p>
    <div class="modal-foot">
      <button class="btn-secondary" @click="actions.cancel">取消</button>
      <button class="btn-danger" @click="actions.remove">确认移除</button>
    </div>
  </ModalFrame>
</template>

<style scoped>
.nd-card {
  margin-bottom: 12px;
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
  overflow: hidden;
}

.nd-head {
  padding: 10px 14px;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-hairline);
}
.nd-head h3 {
  margin: 0;
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text-primary);
}

.nd-body {
  padding: 12px 14px;
}

.nd-input {
  display: block;
  width: 100%;
  height: 34px;
  padding: 0 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 12.5px;
  outline: none;
  user-select: text;
}
.nd-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.nd-alert,
.nd-status {
  margin: 8px 0 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
}
.nd-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.nd-status {
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}

.nd-empty {
  margin: 0;
  padding: 16px 14px;
  font-size: 12.5px;
  color: var(--text-muted);
}

.nd-row {
  padding: 12px 14px;
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}
.nd-row:last-child {
  border-bottom: 0;
}

.nd-main {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.nd-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
}
.nd-id {
  font-size: 12px;
  color: var(--text-muted);
}

.nd-sub,
.nd-fp {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}
.nd-fp code {
  color: var(--text-muted);
  user-select: text;
}

.nd-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.pair-box {
  padding: 10px 12px;
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.pair-box p {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.fp-block {
  display: block;
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--bg-code);
  border: 1px solid var(--border-default);
  font-size: 12px;
  color: var(--text-primary);
  user-select: text;
}

.muted-text {
  color: var(--text-muted);
}

.pair-label {
  display: block;
  margin-top: 12px;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}
.pair-label .nd-input {
  margin-top: 5px;
}

.confirm-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.modal-foot {
  margin-top: 16px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
