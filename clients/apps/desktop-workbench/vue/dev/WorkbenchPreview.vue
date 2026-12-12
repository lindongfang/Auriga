<script setup lang="ts">
import { onUnmounted, readonly } from "vue";
import WorkbenchShell from "../shell/WorkbenchShell.vue";
import { bindWindow } from "../app/runtime/bind";
import { useSessions } from "../models/sessions";
import { keyOf, type Entry } from "../models";
import { createExampleSource, entries, workspace } from "./fixtures";
import SessionPicker from "./SessionPicker.vue";

const events = new EventTarget();
const params = new URLSearchParams(location.search);
const source = createExampleSource();
const sessions = useSessions();
const release = bindWindow(source.subscribe, sessions);
const queries = {
  draft: (entry: Entry) => sessions.drafts[keyOf(entry)] ?? "",
  messages: (entry: Entry) => readonly(sessions.messages[keyOf(entry)] ?? []),
};
onUnmounted(release);
const rows = entries.map((entry) => ({ ...entry, time: entry.node }));
function send(entry: Entry, text: string) {
  const { node, id } = entry;
  source.publish({ node, id, text, mine: true });
  sessions.edit(entry, "");
}
</script>

<template>
  <WorkbenchShell :workspace="workspace" :entries="entries" :initial-theme="params.get('theme') ?? ''" :queries="queries" @edit="sessions.edit" @send="send">
    <template #picker="{ choose, dismiss }">
      <SessionPicker :sessions="rows" :events="events" @dismiss="dismiss"
                     @choose="(_, index) => entries[index] && choose(entries[index])" />
    </template>
  </WorkbenchShell>
</template>
