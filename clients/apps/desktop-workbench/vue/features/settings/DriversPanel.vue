<script setup lang="ts">
import { computed, ref } from "vue";
import type { Settings } from "../../actions/system";
import { draftFor, type Driver } from "../../shared/drivers";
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
</script>

<template>
  <div class="toolbar">
    <button :disabled="state.busy" @click="actions.refresh">刷新驱动</button>
    <button :disabled="!state.list" @click="actions.reload">重载环境并平滑重启</button>
  </div>
  <p v-if="state.busy" role="status">正在处理…</p>
  <p v-if="state.result" role="status">{{ state.result }}</p>
  <p v-if="state.notice" role="alert">{{ state.notice }}</p>
  <template v-if="state.list">
    <h3>已集成 · {{ state.list.rows.length }}</h3>
    <article v-for="item in state.list.rows" :key="item.id">
      <div>
        <strong>{{ item.name || item.id }}</strong> {{ item.custom ? "自定义" : "" }}
        <p>{{ item.id }} · {{ item.enabled ? "已启用" : "已停用" }}</p>
        <p>{{ item.program || item.detected || "未检测到程序" }}</p>
      </div>
      <div class="toolbar">
        <button :aria-label="'编辑 ' + item.id" @click="edit($event, item)">编辑</button>
        <button v-if="item.removable" :aria-label="'移除 ' + item.id" @click="ask($event, item.id)">移除</button>
      </div>
    </article>
    <h3>可用目录 · {{ state.list.catalog.length }}</h3>
    <p>请按驱动官方说明安装原生程序并完成登录。安装后可重载环境，或编辑程序路径。</p>
    <article v-for="item in state.list.catalog" :key="item.id">
      <div>{{ item.name }} · {{ item.id }}<p>{{ item.installed ? "已安装" : "未检测到程序" }}</p></div>
      <button :aria-label="'添加 ' + item.id" @click="actions.add(item.id)">添加</button>
    </article>
    <button @click="edit($event)">添加自定义驱动</button>
  </template>
  <ModalFrame v-if="state.removing" title="确认移除驱动" @cancel="state.removing = ''">
    <p>从本机集成列表移除 {{ state.removing }}？</p>
    <button @click="state.removing = ''">取消</button>
    <button @click="actions.confirm">确认移除</button>
  </ModalFrame>
  <ModalFrame v-if="editor" :title="row ? '编辑驱动' : '添加自定义驱动'" @cancel="close">
    <form @submit.prevent="save">
      <label>驱动标识<input v-model="draft.id" :readonly="!!row" autocomplete="off" /></label>
      <label v-if="!row || row.custom">显示名称<input v-model="draft.name" autocomplete="off" /></label>
      <label><input v-model="draft.enabled" type="checkbox" /> 启用驱动</label>
      <label>程序路径<input v-model="draft.program" autocomplete="off" :placeholder="row?.detected || '留空使用 PATH'" /></label>
      <label v-if="!row || row.args">启动参数（JSON 字符串数组）
        <textarea v-model="draft.args" rows="3" spellcheck="false" autocomplete="off" />
      </label>
      <fieldset v-if="row && (row.modes.length || row.permission)">
        <legend>默认权限</legend>
        <label><input v-model="draft.permission" type="radio" value="" /> 遵循原生默认</label>
        <label v-for="mode in row.modes" :key="mode.id">
          <input v-model="draft.permission" type="radio" :value="mode.id" />
          {{ mode.label }} {{ mode.description }}
          <span v-if="mode.dangerous" class="risk">高危，可能免确认执行操作</span>
        </label>
      </fieldset>
      <p v-if="error" role="alert">{{ error }}</p>
      <button type="button" @click="close">取消</button>
      <button type="submit">保存驱动</button>
    </form>
  </ModalFrame>
</template>

<style scoped>
article, .toolbar { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
article { justify-content: space-between; padding: 12px 0; border-top: 1px solid var(--divider); }
article div { min-width: 0; }
button { padding: 8px 12px; border: 1px solid var(--divider); border-radius: 8px; font-size: 13px; }
button:not(:disabled):hover { background: var(--row-hover); }
button:disabled { opacity: .5; }
h3, strong { font-weight: 600; font-size: 14px; }
h3 { margin-block: 18px 10px; }
p, label, legend { font-size: 13px; line-height: 1.6; }
p { color: var(--text-muted); margin-block: 6px; }
.risk, [role=alert] { color: var(--warning); }
label { display: block; margin-block: 10px; }
textarea, input:not([type]) {
  display: block; width: 100%; padding: 9px; margin-top: 4px; border-radius: 8px;
  background: var(--bg-input); color: var(--text-primary); user-select: text;
}
fieldset { min-width: 0; }
</style>
