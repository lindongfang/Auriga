<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { X } from "@lucide/vue";
import { settingsSections } from "../../shared/settings";
import type { Settings } from "../../actions/system";
import type { DirectoryNode } from "../../shared/directory";
import { restoreHint, windowsPath } from "../../shared/system";
import type { NodeActions } from "../../actions/nodes";
import WorkbenchPanel from "./WorkbenchPanel.vue";
import AppearancePanel from "./AppearancePanel.vue";
import NodesPanel from "./NodesPanel.vue";
import GatewayPanel from "./GatewayPanel.vue";
import DriversPanel from "./DriversPanel.vue";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ node: DirectoryNode; nodes: readonly DirectoryNode[]; actions: Settings; connections: NodeActions }>();
const emit = defineEmits<{ close: []; switch: [node: DirectoryNode]; toggleWorktree: [] }>();
const s = computed(() => props.actions.state);
const path = ref("");
const trigger = ref<HTMLButtonElement>();
const local = computed(() => props.node.settings === "local");
const basic = computed(() => props.node.settings === "basic");
const sections = computed(() => settingsSections(props.node.settings));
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
  <ModalFrame wide flush title="设置" @cancel="emit('close')">
    <div class="settings">
      <nav class="st-nav" aria-label="设置分组">
        <div class="st-brand" aria-hidden="true">
          <HarnessIcon brand :size="15" />
          <span>设置中心</span>
        </div>
        <template v-for="group in sections" :key="group.name">
          <div v-if="group.tabs.length" class="st-group">
            <h3>{{ group.name }}</h3>
            <button v-for="tab in group.tabs" :key="tab" :aria-current="s.tab === tab" @click="actions.select(tab)">{{ tab }}</button>
          </div>
        </template>
      </nav>

      <div class="st-main">
        <header class="st-header">
          <h2>{{ s.tab }}</h2>
          <div class="st-header-right">
            <div class="nodes st-seg" aria-label="设置目标">
              <button v-for="target in nodes.filter(n => n.settings)" :key="target.nodeId" class="st-seg-btn"
                      :aria-pressed="target.nodeId === node.nodeId" @click="emit('switch', target)">{{ target.label }}</button>
            </div>
            <button class="close-btn" aria-label="关闭设置" title="关闭设置" @click="emit('close')">
              <X :size="15" /><span>关闭设置</span>
            </button>
          </div>
        </header>

        <div class="page">
          <p v-if="s.notice" class="st-alert" role="alert">{{ s.notice }}</p>
          <p v-if="s.busy" class="st-status" role="status">正在处理…</p>

          <GatewayPanel v-if="local && (s.tab === '网关服务' || s.tab === '信任设备')" :key="s.tab"
                        :devices="s.tab === '信任设备'" :actions="actions.gateway" />

          <AppearancePanel v-else-if="s.tab === '外观'" />

          <DriversPanel v-else-if="s.tab === '智能体驱动' && local" :actions="actions.drivers" />

          <template v-else-if="s.tab === '存储空间' && !basic">
            <div class="st-toolbar">
              <button class="btn-secondary" :disabled="s.busy" @click="actions.refresh">刷新账单</button>
              <button ref="trigger" class="btn-primary" :disabled="s.busy || !s.stats" @click="ask">冷态压缩瘦身</button>
            </div>
            <p v-if="s.compacted" class="st-status" role="status">
              已瘦身 {{ s.compacted.sessions }} 个会话、{{ s.compacted.agents }} 个子代理、{{ s.compacted.items }} 条记录。
              释放逻辑空间 {{ bytes(s.compacted.logical) }}，清理 {{ s.compacted.files }} 个文件（{{ bytes(s.compacted.bytes) }}），
              回收 {{ s.compacted.pages }} 页，跳过 {{ s.compacted.skipped }} 个活跃会话。
            </p>
            <template v-if="s.stats">
              <p v-for="(warning, i) in s.stats.warnings" :key="i" class="st-alert" role="alert">
                {{ warning.kind }} · 当前 {{ bytes(warning.actual) }}，阈值 {{ bytes(warning.threshold) }}
              </p>
              <div class="st-card">
                <div class="st-card-head">
                  <h3>受管空间 · {{ bytes(s.stats.total) }}</h3>
                  <span class="mono muted-meta">磁盘可用 {{ s.stats.available === null ? "未知" : bytes(s.stats.available) }}</span>
                </div>
                <dl class="st-dl">
                  <div v-for="metric in s.stats.metrics" :key="metric.label">
                    <dt>{{ metric.label }}</dt><dd class="mono">{{ bytes(metric.bytes) }}</dd>
                  </div>
                  <div><dt>空闲页 / 总页数</dt><dd class="mono">{{ s.stats.free }} / {{ s.stats.pages }}</dd></div>
                  <div><dt>子代理占比</dt><dd class="mono">{{ s.stats.share }}%</dd></div>
                </dl>
                <p class="st-foot-note">可折叠归档会话 {{ s.stats.archived }} 个，已结束子代理 {{ s.stats.settled }} 个。
                  已折叠 {{ s.stats.compacted }} 条，自动瘦身{{ s.stats.auto ? "已启用" : "已关闭" }}。</p>
              </div>

              <div v-if="s.stats.dirs.length" class="st-card">
                <div class="st-card-head"><h3>驱动原生目录</h3></div>
                <div v-for="(dir, i) in s.stats.dirs" :key="i" class="st-dir-row">
                  <span>{{ dir.name }} · {{ dir.count }} 个文件 · <strong class="mono">{{ bytes(dir.bytes) }}</strong> {{ dir.truncated ? "（已截断）" : "" }}</span>
                  <span v-if="local" class="dir-path mono">{{ dir.path }}</span>
                </div>
              </div>
            </template>
          </template>

          <template v-else-if="s.tab === '运行诊断' && local">
            <div class="st-toolbar">
              <button class="btn-primary" :disabled="s.busy" @click="actions.doctor">运行健康自检</button>
            </div>
            <div v-if="s.report" class="st-card">
              <div class="st-card-head">
                <h3 class="mono">{{ s.report.os }} · {{ s.report.arch }}</h3>
              </div>
              <div class="st-diag-list">
                <p>数据目录{{ s.report.dataDir ? "存在" : "不可用" }} · PATH 目录数 {{ s.report.paths }}</p>
                <p>密钥环{{ s.report.keyring ? "可用" : "不可用" }} · {{ s.report.protection }}
                  {{ s.report.degraded ? "保护已降级" : "" }} · 信任异常 {{ s.report.trust }}</p>
                <p>日志级别 {{ s.report.level }} {{ s.report.elevated ? "已提升" : "" }}</p>
              </div>
              <div v-if="s.report.drivers.length" class="st-driver-probes">
                <p v-for="(driver, i) in s.report.drivers" :key="i" class="probe-row">
                  <span class="mono">{{ driver.id }}</span> · {{ driver.enabled ? "已启用" : "已停用" }} · {{ driver.found ? "已发现程序" : "未发现程序" }} · {{ driver.probe }}
                </p>
              </div>
            </div>
          </template>

          <template v-else-if="s.tab === '数据备份' && local">
            <div class="st-card">
              <p class="st-desc">输入本机备份文件的绝对路径。恢复操作需要在终端中确认。</p>
              <div class="backup-bar">
                <input v-model="path" class="st-input mono" @input="s.backup = null; s.notice = ''" :disabled="s.busy" aria-label="备份路径" autocomplete="off" placeholder="备份文件路径（.auribak）" />
                <button class="btn-primary" :disabled="s.busy" @click="actions.backup(path)">生成备份</button>
              </div>
            </div>
            <div v-if="s.backup" class="st-card">
              <div class="st-card-head"><h3>备份已生成</h3></div>
              <div class="st-diag-list">
                <p class="mono">{{ s.backup.path }} · {{ bytes(s.backup.bytes) }} · 数据版本 {{ s.backup.schema }}</p>
                <p class="mono">身份指纹 {{ s.backup.fingerprint }}</p>
                <p class="mono">SHA-256 {{ s.backup.hash }}</p>
                <p>{{ windowsPath(s.backup.path) ? "PowerShell" : "Shell" }} 恢复命令</p>
                <code class="st-code mono">{{ restoreHint(s.backup.path) }}</code>
              </div>
            </div>
          </template>

          <template v-else-if="s.tab === '节点连接' && !basic">
            <div v-if="local" class="st-card">
              <div class="st-card-head">
                <h3>本机宿主 · <span class="mono">{{ node.nodeId }}</span></h3>
                <button ref="trigger" class="btn-danger" :disabled="s.busy || actions.stopping()" @click="ask">
                  {{ actions.stopping() ? "等待宿主断开" : "停止本机宿主" }}
                </button>
              </div>
              <p v-if="node.host" class="st-foot-note">活跃会话 {{ node.host.active }} · 信任异常 {{ node.host.tampered }}
                {{ node.host.degraded ? "密钥保护已降级" : "" }}</p>
              <p v-else class="st-foot-note">尚无宿主状态摘要</p>
            </div>
            <NodesPanel :actions="connections" :nodes="nodes" />
          </template>

          <WorkbenchPanel v-else :key="JSON.stringify([node.nodeId, node.epoch, s.tab])"
                          :tab="s.tab" :node="node" :version="actions.version" @toggle-worktree="emit('toggleWorktree')" />
        </div>
      </div>
    </div>

    <ModalFrame v-if="s.confirmation && local && s.tab === '节点连接'" nested title="确认停止本机宿主" @cancel="s.confirmation = false">
      <p class="confirm-body">目标节点 {{ node.nodeId }}。停机将关闭本机后台服务，影响正在运行的任务和连接。之后可显式重新连接宿主。</p>
      <div class="confirm-foot">
        <button class="btn-secondary" @click="s.confirmation = false">取消</button>
        <button class="btn-danger" @click="actions.shutdown">确认停机</button>
      </div>
    </ModalFrame>

    <ModalFrame v-if="s.confirmation && s.tab === '存储空间'" nested title="确认冷态瘦身" @cancel="s.confirmation = false">
      <p class="confirm-body">目标节点 {{ node.label }}（{{ node.nodeId }}）。仅折叠冷态过程，保留主对话和图像附件。折叠的过程不可恢复。</p>
      <div class="confirm-foot">
        <button class="btn-secondary" @click="s.confirmation = false">取消</button>
        <button class="btn-primary" @click="actions.confirm">确认瘦身</button>
      </div>
    </ModalFrame>
  </ModalFrame>
</template>

<style scoped>
.settings {
  display: grid;
  grid-template-columns: 188px minmax(0, 1fr);
  height: min(640px, calc(100dvh - 48px));
  min-height: 0;
  background: var(--bg-canvas);
}

/* ==================== 左侧分组导航 ==================== */
.st-nav {
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border-hairline);
  padding: 14px 10px;
  overflow-y: auto;
  overflow-x: hidden;
  min-height: 0;
}

.st-brand {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 2px 8px 10px;
  margin-bottom: 6px;
  border-bottom: 1px solid var(--border-hairline);
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text-primary);
}

.st-group + .st-group {
  margin-top: 12px;
}

.st-nav h3 {
  margin: 0 0 4px;
  padding: 0 8px;
  font-size: 10.5px;
  font-weight: 650;
  letter-spacing: 0.04em;
  color: var(--text-muted);
}

.st-nav button {
  display: flex;
  align-items: center;
  width: 100%;
  height: 30px;
  padding: 0 10px;
  margin-top: 1px;
  border-radius: 7px;
  text-align: left;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-secondary);
  position: relative;
  transition: background 110ms ease, color 110ms ease;
}
.st-nav button:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}
.st-nav button[aria-current="true"] {
  background: var(--accent-soft);
  color: var(--accent-text);
  font-weight: 620;
}
.st-nav button[aria-current="true"]::before {
  content: "";
  position: absolute;
  left: 2px;
  top: 7px;
  bottom: 7px;
  width: 2.5px;
  border-radius: 9999px;
  background: var(--accent);
}

/* ==================== 右侧主面板 ==================== */
.st-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--bg-canvas);
}

.st-header {
  min-height: 52px;
  padding: 8px 18px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  border-bottom: 1px solid var(--border-hairline);
  flex-shrink: 0;
}

.st-header h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 650;
  color: var(--text-primary);
}

.st-header-right {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.close-btn {
  height: 28px;
  padding: 0 9px;
  border-radius: 7px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
  background: var(--bg-chrome);
  border: 1px solid var(--border-hairline);
}
.close-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.page {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 16px 20px 22px;
}

.st-alert,
.st-status {
  margin: 0 0 12px;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  line-height: 1.55;
}
.st-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.st-status {
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}

.st-toolbar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 12px;
}

.st-card {
  margin-bottom: 12px;
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
  overflow: hidden;
}

.st-card-head {
  padding: 11px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  border-bottom: 1px solid var(--border-hairline);
  background: var(--bg-elevated);
}

.st-card-head h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
}

.muted-meta {
  font-size: 11.5px;
  color: var(--text-muted);
}

.st-dl {
  margin: 0;
}
.st-dl div {
  padding: 9px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12.5px;
  border-bottom: 1px solid var(--border-hairline);
}
.st-dl dt {
  color: var(--text-secondary);
}
.st-dl dd {
  margin: 0;
  font-weight: 550;
  color: var(--text-primary);
}

.st-foot-note,
.st-desc {
  margin: 0;
  padding: 10px 14px;
  font-size: 12px;
  line-height: 1.55;
  color: var(--text-muted);
}

.st-dir-row {
  padding: 9px 14px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12.5px;
  border-bottom: 1px solid var(--border-hairline);
}
.st-dir-row:last-child {
  border-bottom: 0;
}
.dir-path {
  font-size: 11.5px;
  color: var(--text-muted);
  user-select: text;
}

.st-diag-list {
  padding: 10px 14px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.st-diag-list p {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--text-secondary);
}

.st-driver-probes {
  border-top: 1px solid var(--border-hairline);
  padding: 8px 14px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.probe-row {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.backup-bar {
  padding: 0 14px 12px;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.st-input {
  flex: 1;
  min-width: 180px;
  height: 32px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  color: var(--text-primary);
  font-size: 12.5px;
  outline: none;
  user-select: text;
}
.st-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.st-code {
  display: block;
  padding: 9px 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--border-default);
  font-size: 12px;
  color: var(--text-primary);
  user-select: text;
}

.confirm-body {
  margin: 0 0 16px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.confirm-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

@media (max-width: 640px) {
  .settings {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
    height: min(640px, calc(100dvh - 32px));
  }
  .st-brand {
    display: none;
  }
  .st-nav {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-right: 0;
    border-bottom: 1px solid var(--border-hairline);
    overflow-x: auto;
    overflow-y: hidden;
  }
  .st-group {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }
  .st-group + .st-group {
    margin-top: 0;
    padding-left: 6px;
    border-left: 1px solid var(--border-hairline);
  }
  .st-nav h3 {
    margin: 0;
    padding: 0 4px;
    white-space: nowrap;
  }
  .st-nav button {
    width: auto;
    height: 27px;
    padding: 0 9px;
    white-space: nowrap;
  }
  .st-nav button[aria-current="true"]::before {
    display: none;
  }
  .st-header {
    padding: 8px 12px;
  }
  .close-btn span {
    display: none;
  }
  .page {
    padding: 12px 14px 16px;
  }
}
</style>
