<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { Settings } from "../../actions/system";
import type { DirectoryNode } from "../../shared/directory";
import { restoreHint, windowsPath } from "../../shared/system";
import type { NodeActions } from "../../actions/nodes";
import AppearancePanel from "./AppearancePanel.vue";
import NodesPanel from "./NodesPanel.vue";
import GatewayPanel from "./GatewayPanel.vue";
import DriversPanel from "./DriversPanel.vue";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ node: DirectoryNode; nodes: readonly DirectoryNode[]; actions: Settings; connections: NodeActions }>();
const emit = defineEmits<{ close: []; switch: [node: DirectoryNode] }>();
const s = computed(() => props.actions.state);
const path = ref("");
const trigger = ref<HTMLButtonElement>();
const modifier = /Macintosh|Mac OS X/.test(navigator.userAgent) ? "⌘" : "Ctrl";
const local = computed(() => props.node.settings === "local");
const basic = computed(() => props.node.settings === "basic");
const sections = computed(() => [
  { name: "工作台", tabs: [...(basic.value ? [] : ["通用"]), "外观", "通知", "快捷键"] },
  { name: "运行环境", tabs: local.value ? ["节点连接", "智能体驱动"] : basic.value ? [] : ["节点连接"] },
  { name: "远程接入", tabs: local.value ? ["网关服务", "信任设备"] : [] },
  { name: "系统", tabs: local.value ? ["存储空间", "数据备份", "运行诊断", "关于"] :
    basic.value ? ["关于"] : ["存储空间", "关于"] },
]);
function bytes(n: number) {
  if (n < 1024) return n + " B";
  const unit = Math.min(4, Math.floor(Math.log2(n) / 10));
  return (n / 1024 ** unit).toFixed(2) + " " + ["B", "KiB", "MiB", "GiB", "TiB"][unit];
}
function ask() {
  trigger.value?.focus();
  s.value.confirmation = true;
}
watch(() => props.actions, () => { path.value = ""; });
</script>

<template>
  <ModalFrame wide title="设置" @cancel="emit('close')">
    <div class="settings">
      <nav aria-label="设置分组">
        <template v-for="group in sections" :key="group.name">
          <div v-if="group.tabs.length">
            <h3>{{ group.name }}</h3>
            <button v-for="tab in group.tabs" :key="tab" :aria-current="s.tab === tab" @click="actions.select(tab)">{{ tab }}</button>
          </div>
        </template>
      </nav>
      <div class="page">
        <header>
          <h2>{{ s.tab }}</h2>
          <button @click="emit('close')">关闭设置</button>
        </header>
        <div class="nodes" aria-label="设置目标">
          <button v-for="target in nodes.filter(n => n.settings)" :key="target.nodeId"
                  :aria-pressed="target.nodeId === node.nodeId" @click="emit('switch', target)">{{ target.label }}</button>
        </div>
        <p v-if="s.notice" role="alert">{{ s.notice }}</p>
        <p v-if="s.busy" role="status">正在处理…</p>
        <GatewayPanel v-if="local && (s.tab === '网关服务' || s.tab === '信任设备')" :key="s.tab"
                      :devices="s.tab === '信任设备'" :actions="actions.gateway" />
        <AppearancePanel v-else-if="s.tab === '外观'" />
        <DriversPanel v-else-if="s.tab === '智能体驱动' && local" :actions="actions.drivers" />
        <template v-else-if="s.tab === '存储空间' && !basic">
          <div class="nodes">
            <button :disabled="s.busy" @click="actions.refresh">刷新账单</button>
            <button ref="trigger" :disabled="s.busy || !s.stats" @click="ask">冷态压缩瘦身</button>
          </div>
          <p v-if="s.compacted" role="status">
            已瘦身 {{ s.compacted.sessions }} 个会话、{{ s.compacted.agents }} 个子代理、{{ s.compacted.items }} 条记录。
            释放逻辑空间 {{ bytes(s.compacted.logical) }}，清理 {{ s.compacted.files }} 个文件（{{ bytes(s.compacted.bytes) }}），
            回收 {{ s.compacted.pages }} 页，跳过 {{ s.compacted.skipped }} 个活跃会话。
          </p>
          <template v-if="s.stats">
            <p v-for="(warning, i) in s.stats.warnings" :key="i" role="alert">
              {{ warning.kind }} · 当前 {{ bytes(warning.actual) }}，阈值 {{ bytes(warning.threshold) }}
            </p>
            <h3>受管空间 · {{ bytes(s.stats.total) }}</h3>
            <p>磁盘可用 {{ s.stats.available === null ? "未知" : bytes(s.stats.available) }}</p>
            <dl>
              <div v-for="metric in s.stats.metrics" :key="metric.label">
                <dt>{{ metric.label }}</dt><dd>{{ bytes(metric.bytes) }}</dd>
              </div>
              <div><dt>空闲页 / 总页数</dt><dd>{{ s.stats.free }} / {{ s.stats.pages }}</dd></div>
              <div><dt>子代理占比</dt><dd>{{ s.stats.share }}%</dd></div>
            </dl>
            <p>可折叠归档会话 {{ s.stats.archived }} 个，已结束子代理 {{ s.stats.settled }} 个。
              已折叠 {{ s.stats.compacted }} 条，自动瘦身{{ s.stats.auto ? "已启用" : "已关闭" }}。</p>
            <h3 v-if="s.stats.dirs.length">驱动原生目录</h3>
            <p v-for="(dir, i) in s.stats.dirs" :key="i">
              {{ dir.name }} · {{ dir.count }} 个文件 · {{ bytes(dir.bytes) }} {{ dir.truncated ? "（已截断）" : "" }}
              <span v-if="local">{{ dir.path }}</span>
            </p>
          </template>
        </template>
        <template v-else-if="s.tab === '运行诊断' && local">
          <button :disabled="s.busy" @click="actions.doctor">运行健康自检</button>
          <template v-if="s.report">
            <h3>{{ s.report.os }} · {{ s.report.arch }}</h3>
            <p>数据目录{{ s.report.dataDir ? "存在" : "不可用" }} · PATH 目录数 {{ s.report.paths }}</p>
            <p>密钥环{{ s.report.keyring ? "可用" : "不可用" }} · {{ s.report.protection }}
              {{ s.report.degraded ? "保护已降级" : "" }} · 信任异常 {{ s.report.trust }}</p>
            <p>日志级别 {{ s.report.level }} {{ s.report.elevated ? "已提升" : "" }}</p>
            <p v-for="(driver, i) in s.report.drivers" :key="i">
              {{ driver.id }} · {{ driver.enabled ? "已启用" : "已停用" }} · {{ driver.found ? "已发现程序" : "未发现程序" }} · {{ driver.probe }}
            </p>
          </template>
        </template>
        <template v-else-if="s.tab === '数据备份' && local">
          <p>输入本机备份文件的绝对路径。恢复操作需要在终端中确认。</p>
          <input v-model="path" @input="s.backup = null; s.notice = ''" :disabled="s.busy" aria-label="备份路径" autocomplete="off" placeholder="备份文件路径（.auribak）" />
          <button :disabled="s.busy" @click="actions.backup(path)">生成备份</button>
          <template v-if="s.backup">
            <h3>备份已生成</h3>
            <p>{{ s.backup.path }} · {{ bytes(s.backup.bytes) }} · 数据版本 {{ s.backup.schema }}</p>
            <p>身份指纹 {{ s.backup.fingerprint }}</p>
            <p>SHA-256 {{ s.backup.hash }}</p>
            <p>{{ windowsPath(s.backup.path) ? "PowerShell" : "Shell" }} 恢复命令</p>
            <code>{{ restoreHint(s.backup.path) }}</code>
          </template>
        </template>
        <template v-else-if="s.tab === '关于'">
          <h3>Auriga</h3><p>宿主版本 · {{ actions.version }}</p>
        </template>
        <template v-else-if="s.tab === '快捷键'">
          <p>{{ modifier }} + , 打开设置</p><p>Esc 逐层返回</p>
          <p>@ 引用工作区文件</p><p>{{ modifier }} + F 搜索审阅代码</p>
        </template>
        <template v-else-if="s.tab === '节点连接' && !basic">
          <template v-if="local">
            <h3>本机宿主 · {{ node.nodeId }}</h3>
            <p v-if="node.host">活跃会话 {{ node.host.active }} · 信任异常 {{ node.host.tampered }}
              {{ node.host.degraded ? "密钥保护已降级" : "" }}</p>
            <p v-else>尚无宿主状态摘要</p>
            <button ref="trigger" :disabled="s.busy || actions.stopping()" @click="ask">
              {{ actions.stopping() ? "等待宿主断开" : "停止本机宿主" }}
            </button>
          </template>
          <NodesPanel :actions="connections" :nodes="nodes" />
        </template>
        <template v-else>
          <p v-if="s.tab === '通用'">全局用量不可用，当前宿主未提供完整统计。</p>
          <p>{{ s.tab }}设置尚未迁移</p>
        </template>
      </div>
    </div>
    <ModalFrame v-if="s.confirmation && local && s.tab === '节点连接'" title="确认停止本机宿主" @cancel="s.confirmation = false">
      <p>目标节点 {{ node.nodeId }}。停机将关闭本机后台服务，影响正在运行的任务和连接。之后可显式重新连接宿主。</p>
      <button @click="s.confirmation = false">取消</button>
      <button @click="actions.shutdown">确认停机</button>
    </ModalFrame>
    <ModalFrame v-if="s.confirmation && s.tab === '存储空间'" title="确认冷态瘦身" @cancel="s.confirmation = false">
      <p>目标节点 {{ node.label }}（{{ node.nodeId }}）。仅折叠冷态过程，保留主对话和图像附件。折叠的过程不可恢复。</p>
      <button @click="s.confirmation = false">取消</button>
      <button @click="actions.confirm">确认瘦身</button>
    </ModalFrame>
  </ModalFrame>
</template>

<style scoped>
.settings { display: grid; grid-template-columns: 168px minmax(0, 1fr); height: min(620px, 74dvh); gap: 20px; }
nav, .page { overflow: auto; min-height: 0; padding: 4px; }
nav { background: var(--bg-sidebar); border-radius: 12px; padding: 10px; }
nav button { display: block; width: 100%; text-align: left; }
button { padding: 8px 12px; border-radius: 8px; font-size: 13px; }
button:hover { background: var(--row-hover); }
button[aria-current=true], button[aria-pressed=true] { color: var(--accent); background: var(--accent-soft); }
button:disabled { opacity: .5; }
h2, h3 { font-weight: 600; }
h3 { margin: 12px 8px 6px; font-size: 13px; color: var(--text-muted); }
header, .nodes, dl div { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
.nodes { justify-content: start; margin-block: 12px; }
p, dl div { padding: 10px 8px; line-height: 1.6; font-size: 14px; }
dl div { border-bottom: 1px solid var(--divider); }
dd { font-variant-numeric: tabular-nums; }
input, code { display: block; background: var(--bg-input); padding: 10px; border-radius: 7px; width: 100%; user-select: text; }
.page button { border: 1px solid var(--divider); max-width: 100%; }
[role=alert] { color: var(--warning); }
@media (max-width: 640px) {
  .settings { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); gap: 6px; }
  nav, nav div { display: flex; flex: none; align-items: center; white-space: nowrap; }
  nav { padding: 4px; }
  nav h3 { margin: 0 4px; }
}
</style>
