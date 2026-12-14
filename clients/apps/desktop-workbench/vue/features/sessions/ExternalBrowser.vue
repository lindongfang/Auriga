<script setup lang="ts">
import { computed, ref } from "vue";
import type { Management } from "../../actions/management";
import ModalFrame from "../../ui/ModalFrame.vue";

const { actions } = defineProps<{ actions: Management["external"] }>();
const s = actions.state;
const picker = ref<HTMLInputElement>();
const registered = computed(() => s.rows.filter(row => row.registeredSessionId));
const choices = computed(() => s.rows.filter(row => !row.registeredSessionId));
function add(files: FileList | null | undefined) {
  for (const file of Array.from(files ?? [])) void actions.attach(file);
}
function paste(event: ClipboardEvent) {
  if (!event.clipboardData?.files.length) return;
  event.preventDefault();
  add(event.clipboardData.files);
}
</script>

<template>
  <ModalFrame v-if="!s.selected" title="浏览外部会话" @cancel="actions.close">
    <p>{{ s.directory }}</p>
    <div class="buttons">
      <button v-for="d in s.drivers" :key="d.id" :aria-pressed="d === s.driver" @click="actions.query(d.id)">
        {{ d.name }}
      </button>
    </div>
    <small v-if="s.driver">
      列举{{ s.driver.list ? "已支持" : "未声明" }} · 预览{{ s.driver.preview ? "已支持" : "未声明" }}
      · 恢复{{ s.driver.resume ? "已支持" : "未声明" }}
    </small>
    <p v-if="s.notice" role="alert">{{ s.notice }}</p>
    <p v-if="s.loading" role="status">正在读取…</p>
    <p v-else-if="!s.notice && !choices.length">暂无可接管的外部会话</p>
    <button v-for="row in choices" :key="row.nativeSessionId" class="native" @click="actions.preview(row)">
      {{ row.title || row.nativeSessionId }}<small>只读预览</small>
    </button>
    <button v-if="s.cursor" :disabled="s.loading" @click="actions.query(s.driver!.id, true)">加载更多</button>
    <p v-for="item in registered" :key="item.nativeSessionId">已登记 · {{ item.registeredSessionId }}</p>
    <button @click="actions.close">关闭</button>
  </ModalFrame>
  <div v-else class="preview">
    <div class="buttons">
      <button @click="actions.close">返回列表</button>
      <strong>外部会话 · 只读预览</strong>
      <span>{{ s.driver?.name }}</span>
    </div>
    <p>{{ s.selected.title || s.selected.nativeSessionId }}</p>
    <p v-if="s.loading">正在读取预览…</p>
    <p v-if="s.preview?.truncated">内容已截断，仅显示部分历史。</p>
    <div class="history" tabindex="0">
      <article v-for="(item, i) in s.preview?.items" :key="i">
        <small>{{ item.kind === "user_prompt" ? "你" : item.kind === "assistant_message" ? "助手" : item.kind }}</small>
        <p>{{ item.text }}</p>
      </article>
    </div>
    <p v-if="s.notice" role="alert">{{ s.notice }}</p>
    <template v-if="s.needsCheck">
      <p v-if="!s.uncertain" role="alert">上次接管结果未知，请核对后再提交。</p>
      <button @click="actions.checked">已核对会话列表</button>
    </template>
    <template v-if="s.preview">
      <div class="buttons">
        <button v-for="a in s.attachments" :key="a.blobId" :disabled="s.locked" @click="actions.remove(a.blobId)">
          {{ a.name }} · 移除
        </button>
        <small v-if="s.uploading">正在上传…</small>
      </div>
      <textarea v-model="s.text" rows="2" aria-label="接管消息正文" placeholder="输入消息后发送并接管"
                :disabled="s.locked" @paste="paste" />
      <p v-if="s.attachments.length && !s.text.trim()">请补充消息正文后再接管</p>
      <div class="buttons">
        <input ref="picker" type="file" multiple hidden aria-label="选择接管附件"
               @change="add(picker?.files); picker!.value = ''" />
        <button :disabled="s.locked" @click="picker?.click()">添加附件</button>
        <button v-for="effort in s.driver?.options?.efforts" :key="effort" :disabled="s.locked"
                :aria-pressed="s.effort === effort" @click="s.effort = s.effort === effort ? '' : effort">
          推理 · {{ effort }}
        </button>
        <button :disabled="s.locked || s.needsCheck || !!s.uploading || !!s.text || !!s.attachments.length || !!s.effort"
                @click="actions.adopt(false)">登记并接管</button>
        <button class="send" :disabled="s.locked || s.needsCheck || !!s.uploading || !s.text.trim()" @click="actions.adopt(true)">发送并接管</button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.preview { display: flex; flex-direction: column; gap: 8px; min-height: 0; overflow: auto; flex: 1; }
.history { flex: 1; overflow: auto; min-height: 100px; user-select: text; }
article { margin-block: 14px; }
article p { white-space: pre-wrap; }
.buttons, .native { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.native { width: 100%; justify-content: space-between; text-align: left; margin-block: 8px; }
small { color: var(--text-muted); }
p { margin-block: 6px; }
button, textarea { max-width: 100%; overflow-wrap: anywhere; border-radius: 8px; padding: 8px 10px; background: var(--bg-input); }
button:hover { background: var(--row-hover); }
button[aria-pressed=true] { color: var(--accent); background: var(--accent-soft); }
button:disabled { opacity: .55; }
.send { background: var(--accent); color: var(--on-accent); }
[role=alert] { color: var(--warning); }
</style>
