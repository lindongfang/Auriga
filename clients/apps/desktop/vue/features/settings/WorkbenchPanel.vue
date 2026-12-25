<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useSessionDefaults } from "../../models";
import type { DirectoryNode } from "../../shared/directory";
import { isMacPlatform, shortcutList, versionInfo } from "../../shared/settings";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import WorkbenchIcon from "../../ui/WorkbenchIcon.vue";
import { useClipboard } from "../../ui/clipboard";

const props = defineProps<{ tab: string; node: DirectoryNode; version: string; platform?: string | undefined }>();
const defaults = useSessionDefaults();
const emit = defineEmits<{ toggleWorktree: [] }>();
const writable = computed(() => props.node.status === "ready" && props.node.settings !== "basic");
const shortcuts = computed(() =>
  shortcutList(writable.value, isMacPlatform(props.platform || document.documentElement.dataset.platform, navigator.userAgent)));
const versions = computed(() => versionInfo(import.meta.env.AURIGA_UI_VERSION, props.version));
const clipboard = useClipboard();
const result = ref("");
const failed = ref(false);
const copying = ref(false);
let copyTicket = 0;
function resetCopy() {
  copyTicket++;
  copying.value = false;
  failed.value = false;
  result.value = "";
}
watch(() => [props.node.nodeId, props.node.epoch, props.version, props.tab] as const, resetCopy);
onBeforeUnmount(resetCopy);
async function copy() {
  if (copying.value) return;
  const current = ++copyTicket;
  const text = versions.value.map(([label, value]) => label + " · " + value).join("\n");
  copying.value = true;
  failed.value = false;
  result.value = "";
  try {
    await clipboard.writeText(text);
    if (current === copyTicket) {
      failed.value = false;
      result.value = "版本信息已复制";
    }
  } catch {
    if (current === copyTicket) {
      failed.value = true;
      result.value = "复制失败，请手动选择版本信息";
    }
  } finally {
    if (current === copyTicket) copying.value = false;
  }
}
</script>

<template>
  <div v-if="tab === '通用'" class="panel">
    <div class="ui-card">
      <h3>新建会话</h3>
      <div v-if="writable" class="item">
        <div>
          <strong>默认使用独立 Git 工作树</strong>
          <p>仅为当前窗口的此节点预选。每次仍需填写分支并确认，非 Git 目录请取消勾选。</p>
        </div>
        <button class="switch" role="switch" aria-label="默认使用独立 Git 工作树"
                :aria-checked="defaults.enabled(node)" @click="emit('toggleWorktree')"><span /></button>
      </div>
      <p v-else class="card-note">此连接没有新建会话的权限。</p>
    </div>

    <div class="ui-card">
      <h3>本机电源</h3>
      <div class="item">
        <strong>防休眠</strong>
        <span class="st-badge muted">当前桌面端不可用</span>
      </div>
    </div>
  </div>

  <div v-else-if="tab === '通知'" class="panel">
    <div class="ui-card">
      <h3>桌面系统通知</h3>
      <p v-if="node.settings === 'basic'" class="card-note">此设备仅可转发通知，无法查看或操作会话。</p>
      <p class="card-note">当前桌面端未接入系统通知，无法请求权限或发送通知预览。</p>
      <div class="item"><strong>系统通知权限</strong><span class="st-badge muted">无法读取</span></div>
      <div class="item"><strong>前台查看时免打扰</strong><span class="st-badge muted">当前不可用</span></div>
    </div>
  </div>

  <div v-else-if="tab === '快捷键'" class="panel">
    <div v-for="group in shortcuts" :key="group.name" class="ui-card">
      <h3>{{ group.name }}</h3>
      <div v-for="[key, action] in group.items" :key="key" class="item">
        <span>{{ action }}</span><kbd class="mono">{{ key }}</kbd>
      </div>
    </div>
  </div>

  <div v-else-if="tab === '关于'" class="panel">
    <div class="ui-card">
      <div class="item brand-row">
        <div class="about-brand">
          <div class="about-logo" aria-hidden="true"><HarnessIcon brand :size="18" /></div>
          <strong>Auriga</strong>
        </div>
        <button class="btn-secondary copy" :disabled="copying" @click="copy"><WorkbenchIcon name="copy" :size="13" />复制信息</button>
      </div>
      <p v-if="result" class="copy-toast" :class="{ 'is-error': failed }" role="status">{{ result }}</p>
      <dl class="about-dl">
        <div v-for="[label, value] in versions" :key="label" class="item">
          <dt>{{ label }}</dt><dd class="mono">{{ value }}</dd>
        </div>
      </dl>
    </div>
  </div>
</template>

<style scoped>
.panel {
  display: flex;
  flex-direction: column;
  gap: 12px;
  font-size: 13px;
  line-height: 1.55;
}

.panel .ui-card {
  margin-bottom: 0;
}

h3 {
  margin: 0;
  padding: 10px 14px;
  font-size: var(--font-size-base);
  font-weight: 600;
  color: var(--text-primary);
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-hairline);
}

.card-note {
  margin: 0;
  padding: 10px 14px;
  font-size: 12px;
  color: var(--text-muted);
  border-bottom: 1px solid var(--border-hairline);
}
.card-note:last-child {
  border-bottom: 0;
}

.item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 11px 14px;
  border-bottom: 1px solid var(--border-hairline);
}
.item:last-child {
  border-bottom: 0;
}
.item > * {
  min-width: 0;
}

strong {
  font-weight: 600;
  color: var(--text-primary);
}

.item p {
  margin: 3px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

.switch {
  flex: none;
  width: 38px;
  height: 22px;
  border-radius: 9999px;
  padding: 2px;
  background: var(--border-strong);
  display: flex;
  align-items: center;
  transition: background 120ms ease;
}
.switch span {
  display: block;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--switch-knob);
  box-shadow: var(--shadow-card);
}
.switch[aria-checked="true"] {
  background: var(--accent-solid);
}
.switch[aria-checked="true"] span {
  margin-left: auto;
}

kbd {
  flex: none;
  padding: 2px 8px;
  border-radius: 5px;
  font-size: 11.5px;
  color: var(--text-secondary);
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-card);
}

.brand-row {
  background: var(--bg-elevated);
}

.about-brand {
  display: flex;
  align-items: center;
  gap: 9px;
}

.about-logo {
  width: 32px;
  height: 32px;
  border-radius: 9px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--brand-bg);
  border: 1px solid var(--brand-border);
  color: var(--brand-fg);
}

.copy {
  height: 28px;
  font-size: 12px;
}

.copy-toast {
  margin: 0;
  padding: 8px 14px;
  font-size: 12px;
  color: var(--emerald-text);
  background: var(--emerald-soft);
  border-bottom: 1px solid var(--emerald-border);
}
.copy-toast.is-error {
  color: var(--danger-text);
  background: var(--rose-soft);
  border-bottom-color: var(--rose-border);
}

.about-dl {
  margin: 0;
}
dt {
  color: var(--text-secondary);
}
dd {
  margin: 0;
  color: var(--text-primary);
  user-select: text;
}
</style>
