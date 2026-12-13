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
  <div @click.capture="focus">
    <button :disabled="disabled" @click="actions.refresh">刷新状态</button>
    <p v-if="s.notice" role="alert">{{ s.notice }}</p>
    <p v-if="s.result" role="status">{{ s.result }}</p>
    <p v-if="s.busy" role="status">正在处理…</p>
    <template v-if="devices && !s.failed">
      <h3>信任设备 · {{ s.devices.length }}</h3>
      <p>客户端 {{ s.devices.filter(d => d.role === "client").length }} · 仅通知 {{ s.devices.filter(d => d.role === "notifier").length }}</p>
      <article v-for="d in s.devices" :key="d.device">
        <strong>{{ label(d.device) }}</strong>
        <p v-if="d.role === 'client'">客户端 · 推送{{ d.bound === null ? "状态未知" : d.bound ? "已绑定" : "未绑定" }}</p>
        <p v-else>仅通知 · 受管推送目标 {{ d.count ?? "未知" }}</p>
        <p>公钥指纹 <code>{{ grouped(d.fingerprint) }}</code></p>
        <button :disabled="disabled" @click="actions.revoke(d)">撤销授权</button>
      </article>
    </template>
    <template v-else-if="g">
      <h3>网关{{ g.enabled ? "已开启" : "已关闭" }}</h3>
      <p v-if="g.enabled">监听地址 {{ g.address }} · 远程连接 {{ g.connections }} · 配对窗口 {{ g.windows }}</p>
      <label v-else>监听地址<input v-model="listen" autocomplete="off" /></label>
      <p>TLS · {{ g.mode || "未知" }}</p>
      <p>公钥指纹 <code>{{ grouped(g.fingerprint) }}</code></p>
      <button :disabled="disabled" @click="actions.toggle(listen)">{{ g.enabled ? "关闭网关" : "开启网关" }}</button>
      <template v-if="g.enabled">
        <h3>短期配对码</h3>
        <p>请确认目标设备能访问监听地址。回环地址仅限本机使用。配对码仅供受信任的设备使用。</p>
        <button :disabled="disabled || !g.mode || !g.fingerprint || !g.address" @click="actions.issue">生成配对码</button>
        <template v-if="s.seconds">
          <button :disabled="disabled" @click="copy">复制配对码</button>
          <p>剩余 {{ s.seconds }} 秒</p>
        </template>
      </template>
      <h3>待审配对 · {{ s.pending.length }}</h3>
      <article v-for="p in s.pending" :key="p.id">
        <strong>{{ label(p.device) }} · {{ p.role === "client" ? "客户端" : "仅通知" }}</strong>
        <p>请求 {{ label(p.id) }} · 有效至 {{ new Date(p.expires).toLocaleString() }}</p>
        <p>公钥指纹 <code>{{ grouped(p.fingerprint) }}</code></p>
        <button :disabled="disabled" @click="decide(p, true)">审批</button>
        <button :disabled="disabled" @click="decide(p, false)">拒绝</button>
      </article>
    </template>
  </div>
  <ModalFrame v-if="confirm" title="核对远程接入" @cancel="actions.cancel">
    <template v-if="confirm.kind === 'toggle'">
      <p>{{ confirm.gateway.enabled ? "关闭后将断开远程连接" : "请核对本机监听配置" }}</p>
      <p>监听地址 {{ confirm.gateway.address }}</p>
      <p>TLS · {{ confirm.gateway.mode }}</p>
      <p>公钥指纹 <code>{{ grouped(confirm.gateway.fingerprint) }}</code></p>
    </template>
    <template v-else>
      <p>{{ label(confirm.item.device) }} · {{ confirm.item.role === "client" ? "客户端" : "仅通知" }}</p>
      <p>公钥指纹 <code>{{ grouped(confirm.item.fingerprint) }}</code></p>
      <template v-if="confirm.kind === 'decide'">
        <p>请求 {{ label(confirm.item.id) }} · 有效至 {{ new Date(confirm.item.expires).toLocaleString() }}</p>
        <template v-if="confirm.approve">
          <label v-if="confirm.item.role === 'client'"><input v-model="grant" type="radio" value="client" /> 客户端</label>
          <label><input v-model="grant" type="radio" value="notifier" /> 仅通知</label>
          <p v-if="grant === 'notifier'" role="alert">仅通知角色只能接收受限提醒，不能读取或操作会话。仅通知申请不可提级。</p>
        </template>
      </template>
      <p v-else role="alert">{{ confirm.item.role === "client" ? "将断开客户端并清除推送公钥与绑定。" :
        "将断开通知中继并清除受管推送目标，关联客户端的绑定将失效。" }}</p>
    </template>
    <button @click="actions.cancel">取消</button>
    <button :disabled="disabled" @click="actions.confirm(grant)">确认{{ confirm.kind === "toggle" ?
      confirm.gateway.enabled ? "关闭" : "开启" : confirm.kind === "revoke" ? "撤销" : confirm.approve ? "批准" : "拒绝" }}</button>
  </ModalFrame>
</template>

<style scoped>
article { border-top: 1px solid var(--divider); padding: 12px 0; }
h3, strong { font-size: 14px; font-weight: 600; }
h3 { margin: 20px 0 10px; }
p, label { display: block; margin-block: 8px; font-size: 13px; line-height: 1.6; }
code { user-select: text; color: var(--text-muted); }
input:not([type]) { display: block; width: 100%; padding: 9px; background: var(--bg-input); border-radius: 8px; user-select: text; }
button { padding: 8px 12px; border-radius: 8px; border: 1px solid var(--divider); font-size: 13px; }
button:hover { background: var(--row-hover); }
button:disabled { opacity: .5; }
[role=alert] { color: var(--warning); }
</style>
