<script setup lang="ts">
import { computed, ref } from "vue";
import type { Settings } from "../../actions/system";
import { draftFor, type Driver } from "../../shared/drivers";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import ModalFrame from "../../ui/ModalFrame.vue";

const props = defineProps<{ actions: Settings["drivers"] }>();
const state = computed(() => props.actions.state);
const editor = ref(false);
const row = ref<Driver>();
const draft = ref(draftFor());
const error = ref("");

function edit(event: Event, driver?: Driver) {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  row.value = driver;
  draft.value = draftFor(driver);
  error.value = "";
  editor.value = true;
}
function close() {
  row.value = undefined;
  draft.value = draftFor();
  editor.value = false;
}
function save() {
  error.value = props.actions.save(draft.value, row.value?.id) ?? "";
  if (!error.value) close();
}
function ask(event: Event, id: string) {
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus();
  props.actions.ask(id);
}
function driverTitle(item: { id: string; name?: string | null | undefined }): string {
  return typeof item.name === "string" && item.name.trim() ? item.name.trim() : item.id;
}
</script>

<template>
  <div class="toolbar top-bar">
    <button class="btn-secondary" :disabled="state.busy" @click="actions.refresh">刷新驱动</button>
    <button class="btn-secondary" :disabled="!state.list" @click="actions.reload">重载环境并平滑重启</button>
    <button v-if="state.list" class="btn-primary add-custom" @click="edit($event)">添加自定义驱动</button>
  </div>

  <p v-if="state.busy" class="ui-status" role="status">正在处理…</p>
  <p v-if="state.result" class="ui-status" role="status">{{ state.result }}</p>
  <p v-if="state.notice" class="ui-alert" role="alert">{{ state.notice }}</p>

  <template v-if="state.list">
    <div class="ui-card">
      <div class="ui-card-head">
        <h3>已集成 · {{ state.list.rows.length }}</h3>
      </div>
      <article v-for="item in state.list.rows" :key="item.id" class="drv-row">
        <div class="drv-info">
          <div class="drv-title">
            <span class="drv-glyph" aria-hidden="true"><HarnessIcon :harness="item.id" :size="15" /></span>
            <strong>{{ driverTitle(item) }}</strong>
            <span v-if="item.custom" class="st-badge accent">自定义</span>
            <span class="st-badge" :class="item.enabled ? 'ok' : 'muted'">{{ item.enabled ? "已启用" : "已停用" }}</span>
          </div>
          <p class="drv-sub mono">{{ item.id }} · {{ item.enabled ? "已启用" : "已停用" }}</p>
          <p class="drv-path mono">{{ item.program || item.detected || "未检测到程序" }}</p>
        </div>
        <div class="toolbar">
          <button class="btn-secondary" :aria-label="'编辑 ' + item.id" @click="edit($event, item)">编辑</button>
          <button v-if="item.removable" class="btn-danger" :aria-label="'移除 ' + item.id" @click="ask($event, item.id)">移除</button>
        </div>
      </article>
    </div>

    <div class="ui-card">
      <div class="ui-card-head">
        <h3>可用目录 · {{ state.list.catalog.length }}</h3>
      </div>
      <p class="catalog-hint">请按驱动官方说明安装原生程序并完成登录。安装后可重载环境，或编辑程序路径。</p>
      <article v-for="item in state.list.catalog" :key="item.id" class="drv-row">
        <div class="drv-info">
          <div class="drv-title">
            <span class="drv-glyph" aria-hidden="true"><HarnessIcon :harness="item.id" :size="15" /></span>
            <strong>{{ driverTitle(item) }}</strong>
            <span class="mono muted-id">· {{ item.id }}</span>
          </div>
          <p class="drv-sub">{{ item.installed ? "已安装" : "未检测到程序" }}</p>
        </div>
        <button class="btn-secondary" :aria-label="'添加 ' + item.id" @click="actions.add(item.id)">添加</button>
      </article>
    </div>
  </template>

  <ModalFrame v-if="state.removing" nested title="确认移除驱动" @cancel="state.removing = ''">
    <p class="confirm-text">从本机集成列表移除 {{ state.removing }}？</p>
    <div class="ui-modal-foot">
      <button class="btn-secondary" @click="state.removing = ''">取消</button>
      <button class="btn-danger" @click="actions.confirm">确认移除</button>
    </div>
  </ModalFrame>

  <ModalFrame v-if="editor" nested :title="row ? '编辑驱动' : '添加自定义驱动'" @cancel="close">
    <form class="drv-form" @submit.prevent="save">
      <label class="field-label">驱动标识<input v-model="draft.id" class="ui-input field-input mono" :readonly="!!row" autocomplete="off" /></label>
      <label v-if="!row || row.custom" class="field-label">显示名称<input v-model="draft.name" class="ui-input field-input" autocomplete="off" /></label>
      <label class="check-label"><input v-model="draft.enabled" type="checkbox" /> 启用驱动</label>
      <label class="field-label">程序路径<input v-model="draft.program" class="ui-input field-input mono" autocomplete="off" :placeholder="row?.detected || '留空使用 PATH'" /></label>
      <label v-if="!row || row.args" class="field-label">启动参数（JSON 字符串数组）
        <textarea v-model="draft.args" class="ui-textarea field-area mono" rows="3" spellcheck="false" autocomplete="off" />
      </label>
      <fieldset v-if="row && (row.modes.length || row.permission)" class="perm-set">
        <legend>默认权限</legend>
        <label class="radio-row"><input v-model="draft.permission" type="radio" value="" /><span class="radio-copy"><strong>遵循原生默认</strong></span></label>
        <label v-for="mode in row.modes" :key="mode.id" class="radio-row">
          <input v-model="draft.permission" type="radio" :value="mode.id" />
          <span class="radio-copy">
            <span class="radio-head">
              <strong>{{ mode.label }}</strong>
              <span v-if="mode.dangerous" class="risk">高危，可能免确认执行操作</span>
            </span>
            <span v-if="mode.description" class="radio-desc">{{ mode.description }}</span>
          </span>
        </label>
      </fieldset>
      <p v-if="error" class="ui-alert drv-form-alert" role="alert">{{ error }}</p>
      <div class="ui-modal-foot drv-foot">
        <button type="button" class="btn-secondary" @click="close">取消</button>
        <button type="submit" class="btn-primary">保存驱动</button>
      </div>
    </form>
  </ModalFrame>
</template>

<style scoped>
.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.top-bar {
  margin-bottom: 12px;
}

.add-custom {
  margin-left: auto;
}

.catalog-hint {
  margin: 0;
  padding: 10px 14px;
  font-size: 12px;
  color: var(--text-muted);
  border-bottom: 1px solid var(--border-hairline);
}

.drv-row {
  padding: 11px 14px;
  border-bottom: 1px solid var(--border-hairline);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}
.drv-row:last-child {
  border-bottom: 0;
}

.drv-info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.drv-title {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.drv-glyph {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-elevated);
  border: 1px solid var(--border-hairline);
  color: var(--text-primary);
  flex-shrink: 0;
}

.muted-id {
  font-size: 12px;
  color: var(--text-muted);
}

.drv-sub,
.drv-path {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
}

.drv-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.field-label {
  display: block;
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-secondary);
}

.field-input,
.field-area {
  margin-top: 5px;
}

.check-label,
.radio-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: var(--font-size-sm);
  color: var(--text-primary);
  cursor: pointer;
}

.check-label input[type="checkbox"],
.radio-row input[type="radio"] {
  margin-top: 2px;
}

.radio-copy {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  line-height: 1.45;
}

.radio-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.radio-head strong {
  font-weight: 600;
  color: var(--text-primary);
}

.radio-desc {
  font-size: var(--font-size-xs);
  color: var(--text-muted);
}

.perm-set {
  min-width: 0;
  margin: 2px 0 0;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-hairline);
  display: flex;
  flex-direction: column;
  gap: 9px;
}
.perm-set legend {
  padding: 0 4px;
  font-size: var(--font-size-sm);
  font-weight: 600;
  color: var(--text-secondary);
}

.risk {
  color: var(--danger-text);
  font-size: var(--font-size-xs);
  font-weight: 600;
}

.drv-form-alert {
  margin-bottom: 0;
}

.confirm-text {
  margin: 0;
  font-size: var(--font-size-base);
  color: var(--text-secondary);
}

.drv-foot {
  margin-top: 4px;
}
</style>
