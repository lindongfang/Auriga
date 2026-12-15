<script setup lang="ts">
import { modeMeta, modes, themes, useAppearance, usePreferences, widths } from "../../models";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";

const preferences = usePreferences();
const appearance = useAppearance();
const labels = { daylight: "日光", obsidian: "黑曜石", slate: "岩灰" };
</script>

<template>
  <p class="app-hint">阅读宽度保存在本机。主题和对话过程仅在当前窗口生效。</p>
  <p v-if="preferences.notice" class="app-alert" role="alert">{{ preferences.notice }}</p>

  <fieldset class="app-card">
    <legend>主题</legend>
    <div class="theme-grid">
      <button v-for="id in themes" :key="id" class="theme-card" :class="'swatch-' + id" :aria-pressed="appearance.theme === id"
              @click="appearance.selectTheme(id)">
        <span class="swatch-preview" aria-hidden="true">
          <span class="sw-rail" />
          <span class="sw-canvas">
            <span class="sw-bar" />
            <span class="sw-pill" />
          </span>
        </span>
        <span class="theme-name">{{ labels[id] }}</span>
      </button>
    </div>
  </fieldset>

  <fieldset class="app-card row-card">
    <div class="row-info">
      <legend>阅读宽度</legend>
      <span class="row-sub">限制主对话流与底部输入坞的最大阅读列宽</span>
    </div>
    <div class="st-seg">
      <button v-for="size in widths" :key="size" class="st-seg-btn mono" :aria-pressed="appearance.width === size"
              @click="appearance.selectWidth(size)">{{ size }} px</button>
    </div>
  </fieldset>

  <fieldset class="app-card">
    <legend>执行过程显示模式</legend>
    <p class="card-sub">设置对话中执行过程的显示方式。显示模式仅影响对话展示，不会删除执行记录。</p>
    <div class="density-grid">
      <button v-for="[id, title] in modes" :key="id" type="button" class="density-card"
              :aria-label="title" :aria-pressed="appearance.mode === id"
              @click="appearance.selectMode(id)">
        <span class="density-card-head">
          <span class="density-card-title">{{ title }} · {{ modeMeta[id].label }}</span>
          <WorkbenchIcon v-if="appearance.mode === id" name="check" :size="13" class="density-check" />
        </span>
        <span class="density-card-desc">{{ modeMeta[id].desc }}</span>
      </button>
    </div>
  </fieldset>
</template>

<style scoped>
.app-hint {
  margin: 0 0 12px;
  font-size: 12px;
  color: var(--text-muted);
}

.app-alert {
  margin: 0 0 12px;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}

.app-card {
  min-width: 0;
  margin: 0 0 12px;
  padding: 13px 14px;
  border-radius: var(--radius-md);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
}

legend {
  float: left;
  width: 100%;
  padding: 0;
  margin-bottom: 10px;
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
}

.theme-grid {
  clear: both;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
  gap: 10px;
}

.theme-card {
  padding: 8px;
  border-radius: var(--radius-md);
  background: var(--bg-elevated);
  border: 1.5px solid var(--border-default);
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  transition: border-color 120ms ease, background 120ms ease;
}
.theme-card:hover {
  border-color: var(--accent-border);
}
.theme-card[aria-pressed="true"] {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.swatch-preview {
  height: 52px;
  border-radius: 6px;
  border: 1px solid var(--border-default);
  overflow: hidden;
  display: grid;
  grid-template-columns: 24% 1fr;
}

.sw-canvas {
  padding: 8px;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
}
.sw-bar {
  display: block;
  width: 65%;
  height: 5px;
  border-radius: 9999px;
  opacity: 0.35;
  background: currentColor;
}
.sw-pill {
  align-self: flex-end;
  display: block;
  width: 42%;
  height: 9px;
  border-radius: 4px;
}

.theme-card.swatch-daylight .sw-rail { background: var(--swatch-daylight-rail); }
.theme-card.swatch-daylight .sw-canvas { background: var(--swatch-daylight-canvas); color: var(--swatch-obsidian-rail); }
.theme-card.swatch-daylight .sw-pill { background: var(--swatch-daylight-accent); }

.theme-card.swatch-obsidian .sw-rail { background: var(--swatch-obsidian-rail); }
.theme-card.swatch-obsidian .sw-canvas { background: var(--swatch-obsidian-canvas); color: var(--swatch-daylight-canvas); }
.theme-card.swatch-obsidian .sw-pill { background: var(--swatch-obsidian-accent); }

.theme-card.swatch-slate .sw-rail { background: var(--swatch-slate-rail); }
.theme-card.swatch-slate .sw-canvas { background: var(--swatch-slate-canvas); color: var(--swatch-daylight-canvas); }
.theme-card.swatch-slate .sw-pill { background: var(--swatch-slate-accent); }

.theme-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-primary);
  text-align: center;
}
.theme-card[aria-pressed="true"] .theme-name {
  color: var(--accent-text);
}

.row-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 14px;
}

.row-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.row-info legend {
  float: none;
  margin-bottom: 0;
}
.row-sub {
  font-size: 11.5px;
  color: var(--text-muted);
}

.card-sub {
  clear: both;
  margin: -4px 0 10px;
  font-size: 11.5px;
  color: var(--text-muted);
}

.density-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
@media (max-width: 560px) {
  .density-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

.density-card {
  padding: 10px 11px;
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
  border: 1.5px solid var(--border-default);
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 4px;
  text-align: left;
  transition: border-color 120ms ease, background 120ms ease;
}
.density-card:hover {
  border-color: var(--accent-border);
}
.density-card[aria-pressed="true"] {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.density-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.density-card-title {
  font-size: 12px;
  font-weight: 650;
  color: var(--text-primary);
}
.density-card[aria-pressed="true"] .density-card-title {
  color: var(--accent-text);
}

.density-check {
  color: var(--accent);
  flex-shrink: 0;
}

.density-card-desc {
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-muted);
}
</style>
