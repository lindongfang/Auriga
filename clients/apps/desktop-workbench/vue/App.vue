<script setup lang="ts">
import { nextTick, onBeforeUnmount, shallowRef, watch } from "vue";
import { sessionActions, type Management } from "./actions/management";
import { windowStreams } from "./actions/streams";
import { windowTurns } from "./actions/turn";
import { approvalsFor } from "./actions/approval";
import type { DirectoryNode } from "./shared/directory";
import SessionWorkspace from "./shell/SessionWorkspace.vue";
import { desktopBridge } from "./backend/desktop";
import { startDirectory } from "./app/runtime/directory";
import SessionDirectory from "./shell/SessionDirectory.vue";

const { nodes, error, dispose, sessions } = startDirectory(desktopBridge());
const streams = windowStreams();
const turns = windowTurns();
const active = shallowRef<{ node: DirectoryNode; actions: Management } | null>(null);
const notice = shallowRef("");
let opener: HTMLElement | null = null;

function enter(node: DirectoryNode) {
  const api = sessions(node.nodeId, node.epoch);
  if (!api || node.status !== "ready") return;
  notice.value = "";
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const feeds = streams.sync(node, api);
  active.value = { node, actions: sessionActions(node.nodeId, api, () => active.value?.node.sessions ?? [],
    feeds, turns.sync(node, api, feeds)) };
}

function leave() {
  if (active.value?.actions.state.submitting || active.value?.actions.external.state.pending) notice.value = "连接已变更，操作结果未知，请核对会话列表。";
  active.value?.actions.dispose();
  active.value = null;
  void nextTick(() => opener?.focus());
}

watch(nodes, (rows, previous) => {
  rows.forEach((node, i) => {
    if (node === previous[i]) return;
    const api = sessions(node.nodeId, node.epoch);
    if (api) approvalsFor(api).retain(new Set(node.sessions.map(row => row.sessionId)));
    turns.sync(node, api, streams.sync(node, api));
  });
  const current = active.value;
  if (!current) return;
  const node = rows.find(row => row.nodeId === current.node.nodeId);
  if (!node || node.status !== "ready" || node.epoch !== current.node.epoch) return leave();
  active.value = { ...current, node };
  current.actions.reconcile();
}, { flush: "sync" });
onBeforeUnmount(() => {
  active.value?.actions.dispose();
  turns.dispose();
  streams.dispose();
  dispose();
});
</script>

<template>
  <p v-if="notice" role="alert">{{ notice }}</p>
  <SessionDirectory v-show="!active" :nodes="nodes" :error="error" @manage="enter" />
  <SessionWorkspace v-if="active" :node="active.node" :actions="active.actions" @leave="leave" />
</template>
