<script setup lang="ts">
import { themes, useAppearance } from "./models";
import { usePreferenceRuntime } from "./models/preferences";
import { useWorktreeToggle } from "./models/sessionDefaults";
import { settingsSections } from "./shared/settings";
import ModalFrame from "./ui/ModalFrame.vue";
import { windowLifecycle } from "./app/runtime/lifecycle";
import { computed, nextTick, onBeforeUnmount, onMounted, shallowRef, watch } from "vue";
import { nodeActions } from "./actions/nodes";
import { SettingsCenter } from "./features/settings";
import { settingsActions, type Settings } from "./actions/system";
import { sessionActions, type Management } from "./actions/management";
import { windowStreams } from "./actions/streams";
import { windowTurns } from "./actions/turn";
import { approvalsFor } from "./actions/approval";
import type { DirectoryNode } from "./shared/directory";
import SessionWorkspace from "./shell/SessionWorkspace.vue";
import { desktopBridge } from "./backend/desktop";
import { startDirectory } from "./app/runtime/directory";
import SessionDirectory from "./shell/SessionDirectory.vue";

const preferences = usePreferenceRuntime();
preferences.restore(() => window.localStorage);
const appearance = useAppearance();
const root = document.documentElement;
appearance.selectTheme(themes.find(id => id === root.dataset.theme) ?? "daylight");
watch(() => appearance.theme, theme => { root.dataset.theme = theme; }, { immediate: true });
watch(() => appearance.width, width => { root.dataset.reading = String(width); }, { immediate: true });

const bridge = desktopBridge(platform => { root.dataset.platform = platform; });
const { nodes, error, dispose, sessions, system, nodeApi, reconnect } = startDirectory(bridge);
const lifecycle = windowLifecycle(bridge, reconnect);
const win = lifecycle.state;
const offline = computed(() => nodes.value.find(n => n.local && (n.status === "disconnected" || n.status === "failed")));
const streams = windowStreams();
const turns = windowTurns();
const active = shallowRef<{ node: DirectoryNode; actions: Management } | null>(null);
const connections = nodeActions(nodeApi, id => {
  const workspace = active.value?.node.nodeId === id ? active.value.actions : null;
  const external = workspace?.external;
  if (workspace?.state.submitting || external?.state.uploading || external?.state.pending || !turns.releaseDrafts(id)) return false;
  for (const file of external?.state.attachments ?? []) external?.remove(file.blobId);
  return true;
});
const notice = shallowRef("");
const operationNotice = shallowRef("");
let opener: HTMLElement | null = null;

const settings = shallowRef<{ node: DirectoryNode; actions: Settings }>();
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
  const target = active.value?.node ?? nodes.value.find(n => n.settings);
  if (target) {
    e.preventDefault();
    configure(target);
  }
}
function visible() {
  if (document.visibilityState === "visible") connections.probe();
}
onMounted(() => {
  window.addEventListener("keydown", keydown);
  window.addEventListener("online", connections.probe);
  window.addEventListener("focus", connections.probe);
  document.addEventListener("visibilitychange", visible);
});

function enter(node: DirectoryNode) {
  const api = sessions(node.nodeId, node.epoch);
  if (!api || node.status !== "ready") return;
  notice.value = "";
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const feeds = streams.sync(node, api);
  active.value = { node, actions: sessionActions(node.nodeId, api, () => active.value?.node.sessions ?? [],
    feeds, turns.sync(node, api, feeds), (_, path) => preferences.remember(node, path)) };
}

function leave() {
  if (active.value?.actions.state.submitting || active.value?.actions.external.state.pending) notice.value = "连接已变更，操作结果未知，请核对会话列表。";
  active.value?.actions.dispose();
  active.value = null;
  void nextTick(() => opener?.focus());
}

watch(nodes, (rows, previous) => {
  preferences.syncFolders(rows);
  for (const old of previous) {
    if (old.local && rows.some(n => n.local && n.nodeId === old.nodeId)) continue;
    const next = rows.find(n => n.nodeId === old.nodeId);
    if (!next || old.remote?.added !== next.remote?.added) {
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
    if (!next || next.epoch !== panel.node.epoch || next.settings !== panel.node.settings) dismiss();
    else settings.value = { ...panel, node: next };
  }
  const current = active.value;
  if (!current) return;
  const node = rows.find(row => row.nodeId === current.node.nodeId);
  if (!node || node.status !== "ready" || node.epoch !== current.node.epoch) return leave();
  active.value = { ...current, node };
  current.actions.reconcile();
}, { flush: "sync" });
onBeforeUnmount(() => {
  window.removeEventListener("keydown", keydown);
  window.removeEventListener("online", connections.probe);
  window.removeEventListener("focus", connections.probe);
  document.removeEventListener("visibilitychange", visible);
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
  <p v-if="win.listenerFailed && error !== 'host'" role="alert">无法监听窗口关闭确认</p>
  <div v-if="offline" role="alert" class="offline">
    {{ offline.status === "failed" ? "本机会话同步失败。" : "本机宿主已断开。" }}重连可能重新启动宿主。{{ win.connectError }}
    <button data-testid="composer-reconnect-btn" :disabled="win.connecting" @click="lifecycle.connect">{{ win.connecting ? "重连中…" : "重新连接宿主" }}</button>
  </div>
  <p v-if="operationNotice" role="alert">{{ operationNotice }} <button @click="operationNotice = ''">知道了</button></p>
  <p v-if="preferences.notice" role="alert">{{ preferences.notice }} <button @click="preferences.dismiss">知道了</button></p>
  <p v-if="notice" role="alert">{{ notice }}</p>
  <SessionDirectory v-show="!active" :nodes="nodes" :error="error" @manage="enter" @settings="configure" />
  <SessionWorkspace v-if="active" :node="active.node" :actions="active.actions" @leave="leave" @settings="configure" />
  <SettingsCenter v-if="settings" :connections="connections" :node="settings.node" :actions="settings.actions" :nodes="nodes"
                  @close="dismiss" @switch="configure" @toggle-worktree="toggleWorktree(settings.node)" />
  <ModalFrame v-if="win.guard" title="确认关闭窗口" @cancel="lifecycle.cancel">
    <p>{{ win.guard }}</p>
    <p v-if="win.closeError" role="alert">{{ win.closeError }}</p>
    <button :disabled="win.closing" @click="lifecycle.cancel">取消</button>
    <button :disabled="win.closing" @click="lifecycle.close">确认关闭</button>
  </ModalFrame>
</template>

<style scoped>
.offline { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 8px; padding: 8px; font-size: 14px; }
button { padding: 8px 12px; border-radius: 8px; color: var(--accent); }
button:hover { background: var(--row-hover); }
</style>
