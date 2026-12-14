<script setup lang="ts">
import { computed, ref } from "vue";
import type { Settings } from "../../actions/system";
import { grouped, label, type Role, type Request } from "../../shared/gateway";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ devices: boolean; actions: Settings["gateway"] }>();
const s = computed(() => props.actions.state);
const g = computed(() => s.value.gateway);
const confirm = computed(() => s.value.confirm);
const disabled = computed(() => s.value.busy || s.value.polling);
const listen = ref("127.0.0.1:48443");
const grant = ref<Role>("notifier");
function decide(item: Request, approve: boolean) {
  grant.value = item.role;
  props.actions.decide(item, approve);
}
function copy() { void props.actions.copy(value => navigator.clipboard.writeText(value)); }
function focus(event: MouseEvent) {
  if (event.target instanceof HTMLButtonElement) event.target.focus();
}
</script>

<template>
  <div class="gw-root" @click.capture="focus">
    <div class="gw-toolbar">
      <button class="btn-secondary" :disabled="disabled" @click="actions.refresh">刷新状态</button>
    </div>

    <p v-if="s.notice" class="gw-alert" role="alert">{{ s.notice }}</p>
    <p v-if="s.result" class="gw-status" role="status">{{ s.result }}</p>
    <p v-if="s.busy" class="gw-status" role="status">正在处理…</p>

    <template v-if="devices && !s.failed">
      <div class="gw-card">
        <div class="gw-head">
          <h3>信任设备 · {{ s.devices.length }}</h3>
          <span class="gw-meta">客户端 {{ s.devices.filter(d => d.role === "client").length }} · 仅通知 {{ s.devices.filter(d => d.role === "notifier").length }}</span>
        </div>
        <p v-if="!s.devices.length" class="gw-empty">暂无已信任的远程设备</p>
        <article v-for="d in s.devices" :key="d.device" class="gw-row">
          <div class="gw-info">
            <strong class="mono">{{ label(d.device) }}</strong>
            <p v-if="d.role === 'client'">客户端 · 推送{{ d.bound === null ? "状态未知" : d.bound ? "已绑定" : "未绑定" }}</p>
            <p v-else>仅通知 · 受管推送目标 {{ d.count ?? "未知" }}</p>
            <p>公钥指纹 <code class="mono">{{ grouped(d.fingerprint) }}</code></p>
          </div>
          <button class="btn-danger" :disabled="disabled" @click="actions.revoke(d)">撤销授权</button>
        </article>
      </div>
    </template>

    <template v-else-if="g">
      <div class="gw-card">
        <div class="gw-head">
          <div class="gw-state">
            <span class="status-dot" :class="g.enabled ? 'online pulse' : 'muted'" aria-hidden="true" />
            <h3>网关{{ g.enabled ? "已开启" : "已关闭" }}</h3>
          </div>
          <button :class="g.enabled ? 'btn-danger' : 'btn-primary'" :disabled="disabled" @click="actions.toggle(listen)">
            {{ g.enabled ? "关闭网关" : "开启网关" }}
          </button>
        </div>
        <div class="gw-body">
          <p v-if="g.enabled">监听地址 <strong class="mono">{{ g.address }}</strong> · 远程连接 {{ g.connections }} · 配对窗口 {{ g.windows }}</p>
          <label v-else class="field-label">监听地址<input v-model="listen" class="gw-input mono" autocomplete="off" /></label>
          <p>TLS · {{ g.mode || "未知" }}</p>
          <p>公钥指纹 <code class="mono">{{ grouped(g.fingerprint) }}</code></p>
        </div>
      </div>

      <div v-if="g.enabled" class="gw-card">
        <div class="gw-head"><h3>短期配对码</h3></div>
        <div class="gw-body">
          <p>请确认目标设备能访问监听地址。回环地址仅限本机使用。配对码仅供受信任的设备使用。</p>
          <div class="pair-actions">
            <button class="btn-primary" :disabled="disabled || !g.mode || !g.fingerprint || !g.address" @click="actions.issue">生成配对码</button>
            <template v-if="s.seconds">
              <button class="btn-secondary" :disabled="disabled" @click="copy">复制配对码</button>
              <span class="st-badge warn mono">剩余 {{ s.seconds }} 秒</span>
            </template>
          </div>
        </div>
      </div>

      <div class="gw-card">
        <div class="gw-head"><h3>待审配对 · {{ s.pending.length }}</h3></div>
        <p v-if="!s.pending.length" class="gw-empty">暂无待审配对请求</p>
        <article v-for="p in s.pending" :key="p.id" class="gw-row">
          <div class="gw-info">
            <strong>{{ label(p.device) }} · {{ p.role === "client" ? "客户端" : "仅通知" }}</strong>
            <p>请求 {{ label(p.id) }} · 有效至 {{ new Date(p.expires).toLocaleString() }}</p>
            <p>公钥指纹 <code class="mono">{{ grouped(p.fingerprint) }}</code></p>
          </div>
          <div class="pair-actions">
            <button class="btn-primary" :disabled="disabled" @click="decide(p, true)">审批</button>
            <button class="btn-danger" :disabled="disabled" @click="decide(p, false)">拒绝</button>
          </div>
        </article>
      </div>
    </template>
  </div>

  <ModalFrame v-if="confirm" nested title="核对远程接入" @cancel="actions.cancel">
    <div class="confirm-box">
      <template v-if="confirm.kind === 'toggle'">
        <p>{{ confirm.gateway.enabled ? "关闭后将断开远程连接" : "请核对本机监听配置" }}</p>
        <p class="mono">监听地址 {{ confirm.gateway.address }}</p>
        <p>TLS · {{ confirm.gateway.mode }}</p>
        <p>公钥指纹 <code class="mono">{{ grouped(confirm.gateway.fingerprint) }}</code></p>
      </template>
      <template v-else>
        <p><strong>{{ label(confirm.item.device) }} · {{ confirm.item.role === "client" ? "客户端" : "仅通知" }}</strong></p>
        <p>公钥指纹 <code class="mono">{{ grouped(confirm.item.fingerprint) }}</code></p>
        <template v-if="confirm.kind === 'decide'">
          <p>请求 {{ label(confirm.item.id) }} · 有效至 {{ new Date(confirm.item.expires).toLocaleString() }}</p>
          <div v-if="confirm.approve" class="role-radios">
            <label v-if="confirm.item.role === 'client'" class="radio-row"><input v-model="grant" type="radio" value="client" /> 客户端</label>
            <label class="radio-row"><input v-model="grant" type="radio" value="notifier" /> 仅通知</label>
            <p v-if="grant === 'notifier'" class="gw-alert" role="alert">仅通知角色只能接收受限提醒，不能读取或操作会话。仅通知申请不可提级。</p>
          </div>
        </template>
        <p v-else class="gw-alert" role="alert">{{ confirm.item.role === "client" ? "将断开客户端并清除推送公钥与绑定。" :
          "将断开通知中继并清除受管推送目标，关联客户端的绑定将失效。" }}</p>
      </template>
    </div>
    <div class="modal-foot">
      <button class="btn-secondary" @click="actions.cancel">取消</button>
      <button class="btn-primary" :disabled="disabled" @click="actions.confirm(grant)">确认{{ confirm.kind === "toggle" ?
        confirm.gateway.enabled ? "关闭" : "开启" : confirm.kind === "revoke" ? "撤销" : confirm.approve ? "批准" : "拒绝" }}</button>
    </div>
  </ModalFrame>
</template>

<style scoped>
.gw-root {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.gw-toolbar,
.pair-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.gw-alert,
.gw-status {
  margin: 0;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
}
.gw-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.gw-status {
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}

.gw-card {
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
  overflow: hidden;
}

.gw-head {
  padding: 10px 14px;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}
.gw-head h3 {
  margin: 0;
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text-primary);
}

.gw-state {
  display: flex;
  align-items: center;
  gap: 7px;
}

.gw-meta {
  font-size: 11.5px;
  color: var(--text-muted);
}

.gw-body {
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.gw-body p {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.gw-empty {
  margin: 0;
  padding: 16px 14px;
  font-size: 12.5px;
  color: var(--text-muted);
}

.gw-row {
  padding: 12px 14px;
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}
.gw-row:last-child {
  border-bottom: 0;
}

.gw-info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.gw-info p {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

code {
  user-select: text;
  color: var(--text-muted);
}

.field-label {
  display: block;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.gw-input {
  display: block;
  width: 100%;
  height: 33px;
  margin-top: 5px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 12.5px;
  user-select: text;
  outline: none;
}
.gw-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.confirm-box {
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.confirm-box p {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--text-secondary);
}

.role-radios {
  margin-top: 4px;
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.radio-row {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  color: var(--text-primary);
}
input[type="radio"] {
  appearance: auto;
  -webkit-appearance: auto;
  accent-color: var(--accent-solid);
}

.modal-foot {
  margin-top: 16px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
