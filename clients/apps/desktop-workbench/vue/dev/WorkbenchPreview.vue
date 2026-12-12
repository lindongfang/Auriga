<script setup lang="ts">
import { onUnmounted } from "vue";
import WorkbenchShell from "../shell/WorkbenchShell.vue";
import { bindWindow } from "../app/runtime/bind";
import { useSessions } from "../models/sessions";
import type { Entry } from "../shared/entry";
import { createExampleSource, entries } from "./fixtures";
import SessionPicker from "./SessionPicker.vue";

const events = new EventTarget();
const params = new URLSearchParams(location.search);
const source = createExampleSource();
const release = bindWindow(source.subscribe, useSessions());
onUnmounted(release);
const rows = entries.map((entry) => ({ ...entry, time: entry.node }));
function send({ node, id }: Entry, text: string) {
  source.publish({ node, id, text, mine: true });
}
</script>

<template>
  <WorkbenchShell :entries="entries" :initial-theme="params.get('theme') ?? ''" @send="send">
    <template #picker="{ choose, dismiss }">
      <SessionPicker :sessions="rows" :events="events" @dismiss="dismiss"
                     @choose="(_, index) => entries[index] && choose(entries[index])" />
    </template>
  </WorkbenchShell>
</template>
