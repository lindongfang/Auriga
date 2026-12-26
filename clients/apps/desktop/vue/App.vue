<script setup lang="ts">
import { themes, themeNames, useAppearance } from "./models";
import { usePreferenceRuntime } from "./models/preferences";
import { useWorktreeToggle } from "./models/sessionDefaults";
import { isMacPlatform, settingsSections } from "./shared/settings";
import HarnessIcon from "./ui/HarnessIcon.vue";
import ModalFrame from "./ui/ModalFrame.vue";
import WindowControls from "./ui/WindowControls.vue";
import WorkbenchIcon, { type WorkbenchIconName } from "./ui/WorkbenchIcon.vue";
import { provideClipboardWriter } from "./ui/clipboard";
import { windowLifecycle } from "./app/runtime/lifecycle";
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { nodeActions } from "./actions/nodes";
import { NodesPanel, SettingsCenter } from "./features/settings";
import { settingsActions, type Settings as SettingsModel } from "./actions/system";
import { sessionActions, type Management } from "./actions/management";
import { windowStreams } from "./actions/streams";
import { windowTurns } from "./actions/turn";
import { approvalsFor } from "./actions/approval";
import { sameRegistration, type DirectoryNode } from "./shared/directory";
import NodeSwitcher from "./shell/NodeSwitcher.vue";
import SessionWorkspace from "./shell/SessionWorkspace.vue";
import WorkbenchLayout from "./shell/layout/WorkbenchLayout.vue";
import { defaultWidths, sizes } from "./shell/layout/sizing";
import { desktopBridge } from "./backend/desktop";
import { startDirectory } from "./app/runtime/directory";
import { createWindowControls, detectInitialPlatform } from "./services/window";

const nodeStates: Record<DirectoryNode["status"], string> = {
  connecting: "连接中",
  disconnected: "已断开",
  loading: "正在加载会话",
  restricted: "无会话读取权限",
  ready: "在线",
  failed: "会话同步失败",
};
const rightIcons: readonly { name: string; icon: WorkbenchIconName }[] = [
  { name: "文件", icon: "folder" },
  { name: "任务", icon: "list-checks" },
  { name: "子代理", icon: "bot" },
];
type ThemeName = (typeof themes)[number];
const themeIcons: Record<ThemeName, WorkbenchIconName> = {
  daylight: "theme-daylight",
  obsidian: "theme-obsidian",
  slate: "theme-slate",
};
const preferences = usePreferenceRuntime();
preferences.restore(() => window.localStorage);
const appearance = useAppearance();
const root = document.documentElement;
appearance.selectTheme(themes.find(id => id === root.dataset.theme) ?? "daylight");
watch(() => appearance.theme, theme => { root.dataset.theme = theme; }, { immediate: true });
watch(() => appearance.width, width => { root.dataset.reading = String(width); }, { immediate: true });

const initialPlatform = detectInitialPlatform();
if (initialPlatform) root.dataset.platform = initialPlatform;
const platform = shallowRef(initialPlatform);
const modHint = computed(() =>
  isMacPlatform(platform.value || root.dataset.platform, navigator.userAgent) ? "⌘ + " : "Ctrl + ");
const maximized = shallowRef(false);
const winControls = createWindowControls();
let stopMaximized: (() => void) | undefined = initialPlatform === "tauri-windows"
  ? winControls.observeMaximized(value => { maximized.value = value; })
  : undefined;
async function toggleMaximize() {
  const next = await winControls.toggleMaximize();
  maximized.value = typeof next === "boolean" ? next : !maximized.value;
}

const bridge = desktopBridge(detected => {
  root.dataset.platform = detected;
  platform.value = detected;
  stopMaximized?.();
  stopMaximized = detected === "tauri-windows"
    ? winControls.observeMaximized(value => { maximized.value = value; })
    : undefined;
});
if (bridge.writeClipboard) provideClipboardWriter(bridge.writeClipboard);
const { nodes, selected, select, enumerated, error, dispose, sessions, system, nodeApi, reconnect } = startDirectory(bridge);
const lifecycle = windowLifecycle(bridge, reconnect);
const win = lifecycle.state;
const offline = computed(() => nodes.value.find(n => n.local && (n.status === "disconnected" || n.status === "failed")));
const missingLocal = computed(() => enumerated.value && !nodes.value.some(n => n.local));
const streams = windowStreams();
const turns = windowTurns();
const active = shallowRef<{ node: DirectoryNode; actions: Management } | null>(null);
const managingConnections = shallowRef(false);
const nodeMenuOpen = shallowRef(false);
const currentNode = computed<DirectoryNode | null>(() =>
  selected.value ?? nodes.value.find(n => n.local) ?? nodes.value[0] ?? null);
const readyFallback = computed<DirectoryNode | null>(() =>
  nodes.value.find(n => n.status === "ready" && n !== selected.value) ?? null);

const shellWidth = ref(window.innerWidth);
const shellLeft = ref<number>(defaultWidths.sidebar);
const shellGeometry = computed(() => sizes(shellWidth.value, shellLeft.value, defaultWidths.stage, true, false));
function onResize() { shellWidth.value = window.innerWidth; }

const connections = nodeActions(nodeApi, id => {
  const workspace = active.value?.node.nodeId === id ? active.value.actions : null;
  const external = workspace?.external;
  if (workspace?.state.submitting || external?.state.uploading || external?.state.pending || !turns.releaseDrafts(id)) return false;
  for (const file of external?.state.attachments ?? []) external?.remove(file.blobId);
  return true;
});
const notice = shallowRef("");
const operationNotice = shallowRef("");

const settings = shallowRef<{ node: DirectoryNode; actions: SettingsModel }>();
const toggleWorktree = useWorktreeToggle();
function dismiss() {
  settings.value?.actions.dispose();
  settings.value = undefined;
}
function configure(node: DirectoryNode, target?: EventTarget | null, requested?: string) {
  if (!node.settings || settings.value?.node === node) return;
  if (target instanceof HTMLElement) target.focus();
  const api = system(node.nodeId, node.epoch);
  if (!api && node.settings !== "basic") return;
  const tab = settings.value?.actions.state.tab;
  dismiss();
  const actions = settingsActions(api, scope => {
    operationNotice.value = scope + "操作结果未知，请重新打开设置核对。";
  });
  settings.value = { node, actions };
  if (requested && settingsSections(node.settings).some(group => group.tabs.includes(requested))) actions.select(requested);
  else if (node.settings === "basic") actions.select("外观");
  else if (tab === "存储空间") void actions.select(tab);
}
function keydown(e: KeyboardEvent) {
  if (e.isComposing || e.key !== "," || !(e.ctrlKey || e.metaKey) || e.repeat ||
      settings.value || document.querySelector('[role="dialog"]')) return;
  const target = active.value?.node ?? currentNode.value ?? nodes.value.find(n => n.settings);
  if (target?.settings) {
    e.preventDefault();
    configure(target);
  }
}
function visible() {
  if (document.visibilityState === "visible") connections.probe();
}
onMounted(() => {
  window.addEventListener("resize", onResize);
  window.addEventListener("keydown", keydown);
  window.addEventListener("online", connections.probe);
  window.addEventListener("focus", connections.probe);
  document.addEventListener("visibilitychange", visible);
});

function releaseActive() {
  if (!active.value) return;
  if (active.value.actions.pendingWrite || active.value.actions.external.state.pending) {
    notice.value = "连接已变更，操作结果未知，请核对会话列表。";
  } else if (active.value.actions.state.submitting) {
    notice.value = "连接已变更，操作尚未发送。";
  }
  active.value.actions.dispose();
  active.value = null;
}

function choose(node: DirectoryNode) {
  const current = select(node);
  if (!current) return;
  notice.value = "";
  enter(current);
}

function enter(node: DirectoryNode) {
  if (active.value?.node.nodeId === node.nodeId && active.value.node.epoch === node.epoch && node.status === "ready") {
    active.value = { ...active.value, node };
    return;
  }
  releaseActive();
  const api = sessions(node.nodeId, node.epoch);
  if (!api || node.status !== "ready") return;
  const feeds = streams.sync(node, api);
  active.value = {
    node,
    actions: sessionActions(
      node.nodeId,
      api,
      () => active.value?.node.sessions ?? [],
      feeds,
      turns.sync(node, api, feeds),
      (_, path) => preferences.remember(node, path),
    ),
  };
}

watch(nodes, (rows, previous) => {
  if (!offline.value?.canManageConnections) managingConnections.value = false;
  preferences.syncFolders(rows);
  for (const old of previous) {
    if (!rows.some(n => sameRegistration(old, n))) {
      const removed = { ...old, status: "restricted" as const, sessions: [] };
      turns.sync(removed);
      streams.sync(removed);
    }
  }
  rows.forEach((node, i) => {
    if (node === previous[i]) return;
    const api = sessions(node.nodeId, node.epoch);
    if (api) approvalsFor(api).retain(new Set(node.sessions.map(row => row.sessionId)));
    turns.sync(node, api, streams.sync(node, api));
  });
  const panel = settings.value;
  if (panel) {
    const next = rows.find(n => n.nodeId === panel.node.nodeId);
    if (!next || !sameRegistration(panel.node, next) || next.epoch !== panel.node.epoch || next.settings !== panel.node.settings) dismiss();
    else settings.value = { ...panel, node: next };
  }
  const current = active.value;
  const node = selected.value;
  if (current && node?.status === "ready" && sameRegistration(current.node, node) && node.epoch === current.node.epoch) {
    active.value = { ...current, node };
    current.actions.reconcile();
    return;
  }
  releaseActive();
  if (node?.status === "ready") enter(node);
}, { flush: "sync" });

onBeforeUnmount(() => {
  window.removeEventListener("resize", onResize);
  window.removeEventListener("keydown", keydown);
  window.removeEventListener("online", connections.probe);
  window.removeEventListener("focus", connections.probe);
  document.removeEventListener("visibilitychange", visible);
  stopMaximized?.();
  lifecycle.dispose();
  preferences.syncFolders([]);
  connections.dispose();
  dismiss();
  active.value?.actions.dispose();
  turns.dispose();
  streams.dispose();
  dispose();
});
</script>

<template>
  <WindowControls v-if="platform === 'tauri-windows'" :maximized="maximized"
                  @minimize="winControls.minimize" @toggle-maximize="toggleMaximize" @close="winControls.close" />

  <div v-if="error === 'host'" role="alert" class="host-error">桌面宿主不可用</div>
  <template v-else>
    <div v-if="win.listenerFailed" role="alert" class="app-banner" data-tauri-drag-region>
      <span>无法监听窗口关闭确认</span>
    </div>
    <div v-if="offline || missingLocal" role="alert" class="app-banner offline" data-tauri-drag-region>
      <span class="status-dot warn pulse" aria-hidden="true" />
      <span>{{ missingLocal ? "未获取本机节点。" : offline?.status === "failed" ? "本机会话同步失败。" : "本机宿主已断开。" }}重连可能重新启动宿主。{{ win.connectError }}</span>
      <button class="btn-secondary" :disabled="win.connecting" @click="lifecycle.connect">{{ win.connecting ? "重连中…" : "重新连接宿主" }}</button>
    </div>
    <div v-if="operationNotice" role="alert" class="app-banner" data-tauri-drag-region>
      <span>{{ operationNotice }}</span>
      <button class="btn-ghost" @click="operationNotice = ''">知道了</button>
    </div>
    <div v-if="preferences.notice" role="alert" class="app-banner" data-tauri-drag-region>
      <span>{{ preferences.notice }}</span>
      <button class="btn-ghost" @click="preferences.dismiss">知道了</button>
    </div>
    <div v-if="notice" role="alert" class="app-banner" data-tauri-drag-region>
      <span>{{ notice }}</span>
      <button class="btn-ghost" @click="notice = ''">知道了</button>
    </div>

    <div class="app-viewport">
      <SessionWorkspace v-if="active" :key="active.node.nodeId + ':' + active.node.epoch"
                        v-model:node-menu-open="nodeMenuOpen"
                        :node="active.node" :nodes="nodes" :remote-error="error === 'remotes'" :platform="platform"
                        :actions="active.actions" @select-node="choose" @settings="configure" />

      <div v-else class="workspace standby">
        <WorkbenchLayout :geometry="shellGeometry" sidebar :stage="false" :list-only="!shellGeometry.dockLeft"
                         @left="shellLeft = $event">
          <template #rail>
            <div class="brand-anchor" aria-label="Auriga"
                 :data-rail-tip="'Auriga · ' + (currentNode ? currentNode.label + '（' + nodeStates[currentNode.status] + '）' : '正在连接桌面宿主')">
              <HarnessIcon brand :size="18" />
              <span class="brand-online-dot" :class="'status-' + (currentNode?.status ?? 'connecting')" aria-hidden="true" />
            </div>
            <div class="rail-divider" aria-hidden="true" />
            <div class="rail-group">
              <button class="icon" aria-label="目录" data-rail-tip="目录视图（目录 → 会话）" :data-rail-kbd="modHint + 'B'" disabled>
                <WorkbenchIcon name="folders" :size="17" />
              </button>
              <button class="icon" aria-label="会话" data-rail-tip="会话视图（按待处理 / 运行中 / 空闲分组）" disabled>
                <WorkbenchIcon name="messages" :size="17" />
              </button>
              <div class="rail-sub-divider" aria-hidden="true" />
              <button class="icon" aria-label="归档" data-rail-tip="归档箱（只读历史快照）" disabled>
                <WorkbenchIcon name="archive" :size="16" />
              </button>
            </div>

            <div class="rail-spacer" data-tauri-drag-region aria-hidden="true" />

            <div class="rail-group">
              <button class="icon" :aria-label="'切换主题 · ' + appearance.theme"
                      :data-rail-tip="'切换主题 · ' + themeNames[appearance.theme]"
                      @click="appearance.cycleTheme">
                <WorkbenchIcon :name="themeIcons[appearance.theme]" :size="16" />
              </button>
              <button v-if="currentNode?.settings" class="icon" aria-label="设置"
                      data-rail-tip="设置" :data-rail-kbd="modHint + ','"
                      @click="configure(currentNode, $event.currentTarget)">
                <WorkbenchIcon name="settings" :size="16" />
              </button>
            </div>
          </template>

          <template #sidebar>
            <aside class="standby-sidebar">
              <header class="standby-top sidebar-top" data-tauri-drag-region>
                <span class="standby-mode-title" data-tauri-drag-region>目录</span>
                <NodeSwitcher v-model:open="nodeMenuOpen" :current="currentNode" :nodes="nodes" :remote-error="error === 'remotes'"
                              @select="choose" @settings="configure" />
              </header>
              <div v-if="error === 'remotes'" role="alert" class="standby-alert">无法获取远程节点列表</div>
              <div v-if="currentNode" role="region" :aria-label="currentNode.label" class="standby-state">
                <strong class="standby-node-name">{{ currentNode.label }}</strong>
                <span role="status">{{ nodeStates[currentNode.status] }}</span>
              </div>
              <div v-else class="standby-state" role="status">{{ missingLocal ? "没有在线会话节点" : "正在连接桌面宿主" }}</div>
              <div v-if="offline?.canManageConnections" class="standby-fallback">
                <button type="button" class="btn-secondary" @click="managingConnections = true">管理桌面连接</button>
              </div>
              <div v-if="readyFallback" class="standby-fallback">
                <button type="button" class="btn-secondary" @click="choose(readyFallback)">
                  切换至 {{ readyFallback.label }}
                </button>
              </div>
            </aside>
          </template>

          <div class="standby-canvas">
            <div class="canvas-drag-bar" data-tauri-drag-region aria-hidden="true" />
            <div class="standby-empty">
              <div class="standby-glyph" aria-hidden="true"><HarnessIcon brand :size="26" /></div>
              <strong class="standby-title">{{ currentNode ? currentNode.label + " · " + nodeStates[currentNode.status] : missingLocal ? "没有在线会话节点" : "正在连接桌面宿主" }}</strong>
              <p class="standby-hint">可通过左上角节点切换器选择在线节点，或在左下角打开设置管理连接。</p>
            </div>
          </div>

          <template #right>
            <div class="rail-group">
              <button v-for="tab in rightIcons" :key="tab.name" class="icon" :aria-label="tab.name"
                      :data-rail-tip="tab.name" :data-rail-kbd="tab.name === '文件' ? modHint + 'J' : undefined" disabled>
                <WorkbenchIcon :name="tab.icon" :size="16" />
              </button>
            </div>
          </template>
        </WorkbenchLayout>
      </div>
    </div>

    <ModalFrame v-if="managingConnections && offline?.canManageConnections" title="管理桌面连接" @cancel="managingConnections = false">
      <NodesPanel :actions="connections" :nodes="nodes" />
      <button class="btn-secondary" @click="managingConnections = false">关闭</button>
    </ModalFrame>
    <SettingsCenter v-if="settings" :connections="connections" :node="settings.node" :actions="settings.actions" :nodes="nodes"
                    :platform="platform" @close="dismiss" @switch="configure" @toggle-worktree="toggleWorktree(settings.node)" />
    <ModalFrame v-if="win.guard" title="确认关闭窗口" @cancel="lifecycle.cancel">
      <p class="guard-text">{{ win.guard }}</p>
      <p v-if="win.closeError" role="alert" class="guard-error">{{ win.closeError }}</p>
      <footer class="guard-foot">
        <button class="btn-secondary" :disabled="win.closing" @click="lifecycle.cancel">取消</button>
        <button class="btn-danger" :disabled="win.closing" @click="lifecycle.close">确认关闭</button>
      </footer>
    </ModalFrame>
  </template>
</template>

<style scoped>
.host-error {
  margin: auto;
  padding: 14px 20px;
  border-radius: var(--radius-md);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
  color: var(--amber-text);
  font-size: 13.5px;
  font-weight: 550;
}

.app-banner {
  flex: none;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 6px 14px;
  font-size: 12.5px;
  background: var(--amber-soft);
  border-bottom: 1px solid var(--amber-border);
  color: var(--amber-text);
}

[data-platform="tauri-windows"] .app-banner {
  padding-right: calc(var(--safe-right) + 12px);
}

[data-platform="tauri-windows"] .app-banner.offline {
  flex-wrap: nowrap;
}

.app-viewport {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.standby-sidebar,
.standby-canvas {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.standby-sidebar {
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border-hairline);
}

.standby-top {
  position: relative;
  min-height: 46px;
  padding: 10px 10px 8px;
  display: flex;
  align-items: center;
  gap: 6px;
  border-bottom: 1px solid var(--border-hairline);
}

.standby-mode-title {
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--text-primary);
  flex-shrink: 0;
}

.standby-alert {
  margin: 10px 10px 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.standby-state {
  margin: 12px 10px 6px;
  padding: 14px 12px;
  border-radius: var(--radius-md);
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  text-align: center;
  font-size: 12.5px;
  color: var(--text-muted);
}

.standby-node-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.standby-fallback {
  display: flex;
  justify-content: center;
  padding: 4px 12px;
}

.canvas-drag-bar {
  height: 36px;
  width: 100%;
  flex-shrink: 0;
}

.standby-empty {
  margin: auto;
  padding: 24px;
  max-width: 360px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  text-align: center;
}

.standby-glyph {
  width: 48px;
  height: 48px;
  border-radius: 14px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-surface);
  border: 1px solid var(--border-default);
  color: var(--accent-text);
  margin-bottom: 4px;
}

.standby-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.standby-hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--text-muted);
}

.guard-text {
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.guard-error {
  margin-top: 8px;
  font-size: 12.5px;
  color: var(--danger-text);
}

.guard-foot {
  margin-top: 16px;
  padding-top: 12px;
  border-top: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
}
</style>
