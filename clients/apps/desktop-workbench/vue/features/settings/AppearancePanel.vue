<script setup lang="ts">
import { modes, themes, useAppearance, usePreferences, widths } from "../../models";

const preferences = usePreferences();
const appearance = useAppearance();
const labels = { daylight: "日光", obsidian: "黑曜石", slate: "岩灰" };
</script>

<template>
  <p>阅读宽度保存在本机。主题和对话过程仅在当前窗口生效。</p>
  <p v-if="preferences.notice" role="alert">{{ preferences.notice }}</p>
  <fieldset>
    <legend>主题</legend>
    <button v-for="id in themes" :key="id" :aria-pressed="appearance.theme === id"
            @click="appearance.selectTheme(id)">{{ labels[id] }}</button>
  </fieldset>
  <fieldset>
    <legend>阅读宽度</legend>
    <button v-for="size in widths" :key="size" :aria-pressed="appearance.width === size"
            @click="appearance.selectWidth(size)">{{ size }} px</button>
  </fieldset>
  <fieldset>
    <legend>对话过程</legend>
    <button v-for="[id, title] in modes" :key="id" :aria-pressed="appearance.mode === id"
            @click="appearance.selectMode(id)">{{ title }}</button>
  </fieldset>
</template>

<style scoped>
p { color: var(--text-muted); }
fieldset { margin-top: 24px; min-width: 0; }
legend { font-weight: 600; margin-bottom: 8px; }
button { margin: 0 6px 6px 0; padding: 7px 12px; border-radius: 8px; background: var(--bg-sidebar); }
button:hover { background: var(--row-hover); }
button[aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); }
</style>
