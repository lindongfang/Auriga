<script setup lang="ts">
import { computed, ref } from "vue";
import { Copy } from "@lucide/vue";
import { useSessionDefaults } from "../../models";
import type { DirectoryNode } from "../../shared/directory";
import { shortcutList, versionInfo } from "../../shared/settings";

const props = defineProps<{ tab: string; node: DirectoryNode; version: string }>();
const defaults = useSessionDefaults();
const emit = defineEmits<{ toggleWorktree: [] }>();
const writable = computed(() => props.node.status === "ready" && props.node.settings !== "basic");
const shortcuts = computed(() => shortcutList(writable.value, /Macintosh|Mac OS X/.test(navigator.userAgent)));
const versions = computed(() => versionInfo(import.meta.env.AURIGA_UI_VERSION, props.version));
const result = ref("");
const copying = ref(false);
async function copy() {
  if (copying.value) return;
  copying.value = true;
  try {
    await navigator.clipboard.writeText(versions.value.map(([label, value]) => label + " · " + value).join("\n"));
    result.value = "版本信息已复制";
  } catch {
    result.value = "复制失败，请手动选择版本信息";
  } finally { copying.value = false; }
}
</script>

<template>
  <div v-if="tab === '通用'" class="panel">
    <h3>新建会话</h3>
    <div v-if="writable" class="item">
      <div>
        <strong>默认使用独立 Git 工作树</strong>
        <p>仅为当前窗口的此节点预选。每次仍需填写分支并确认，非 Git 目录请取消勾选。</p>
      </div>
      <button class="switch" role="switch" aria-label="默认使用独立 Git 工作树"
              :aria-checked="defaults.enabled(node)" @click="emit('toggleWorktree')"><span /></button>
    </div>
    <p v-else>此连接没有新建会话的权限。</p>
    <h3>本机电源</h3>
    <div class="item"><strong>防休眠</strong><span>当前桌面端不可用</span></div>
    <h3>用量</h3>
    <p>全局用量不可用，当前宿主未提供完整统计。</p>
  </div>
  <div v-else-if="tab === '通知'" class="panel">
    <h3>桌面系统通知</h3>
    <p v-if="node.settings === 'basic'">此设备仅可转发通知，无法查看或操作会话。</p>
    <p>当前桌面端未接入系统通知，无法请求权限或发送通知预览。</p>
    <div class="item"><strong>系统通知权限</strong><span>无法读取</span></div>
    <div class="item"><strong>前台查看时免打扰</strong><span>当前不可用</span></div>
  </div>
  <div v-else-if="tab === '快捷键'" class="panel">
    <template v-for="group in shortcuts" :key="group.name">
      <h3>{{ group.name }}</h3>
      <div v-for="[key, action] in group.items" :key="key" class="item">
        <span>{{ action }}</span><kbd>{{ key }}</kbd>
      </div>
    </template>
  </div>
  <div v-else-if="tab === '关于'" class="panel">
    <div class="item">
      <strong>Auriga</strong>
      <button class="copy" :disabled="copying" @click="copy"><Copy :size="14" />复制信息</button>
    </div>
    <p v-if="result" role="status">{{ result }}</p>
    <dl>
      <div v-for="[label, value] in versions" :key="label" class="item">
        <dt>{{ label }}</dt><dd>{{ value }}</dd>
      </div>
    </dl>
  </div>
</template>

<style scoped>
.panel { padding: 0 8px; font-size: 14px; line-height: 1.6; }
h3 { font-size: 13px; font-weight: 600; margin: 22px 0 8px; color: var(--text-muted); }
.item { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 0; border-bottom: 1px solid var(--divider); }
.item > * { min-width: 0; }
strong { font-weight: 600; }
p, .item strong + span { color: var(--text-muted); font-size: 13px; }
p { margin-top: 4px; }
.switch { flex: none; width: 38px; border-radius: 18px; padding: 3px; background: var(--text-muted); }
.switch span { display: block; width: 16px; height: 16px; border-radius: 50%; background: var(--bg-elevated); }
.switch[aria-checked="true"] { background: var(--accent); }
.switch[aria-checked="true"] span { margin-left: auto; background: var(--on-accent); }
.copy, kbd { padding: 4px 8px; border-radius: 6px; background: var(--bg-sidebar); border: 1px solid var(--divider); }
.copy { display: inline-flex; gap: 6px; align-items: center; }
kbd { flex: none; font: 12px var(--font-mono); }
dd { user-select: text; }
</style>
