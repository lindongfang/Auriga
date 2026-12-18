<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { Management } from "../../actions/management";
import { hasOptions } from "../../shared/native-options";
import NativeOptions from "../../ui/NativeOptions.vue";
import HarnessIcon from "../../ui/HarnessIcon.vue";
import ModalFrame from "../../ui/ModalFrame.vue";

const { actions } = defineProps<{ actions: Management["external"] }>();
const s = actions.state;
const picker = ref<HTMLInputElement>();
const optionList = ref<HTMLDivElement>();

function showInvalidated() {
  if (s.invalidated.size && optionList.value) optionList.value.scrollTop = 0;
}

// 首次失效时显示移除入口。逐项重选时保留滚动位置。
watch(() => s.invalidated.size > 0, showInvalidated, { flush: "post" });

const extHeader = ref<HTMLElement>();
watch(extHeader, (header, _, onCleanup) => {
  const host = header?.closest<HTMLElement>("#workbench");
  if (!header || !host || document.documentElement.dataset.platform !== "tauri-windows") return;
  const observer = new ResizeObserver(([entry]) => {
    const height = entry?.borderBoxSize[0]?.blockSize;
    if (height) host.style.setProperty("--chat-header-height", height + "px");
  });
  observer.observe(header, { box: "border-box" });
  onCleanup(() => {
    observer.disconnect();
    host.style.removeProperty("--chat-header-height");
  });
}, { flush: "post" });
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
  <ModalFrame v-if="!s.selected" medium title="浏览外部会话" @cancel="actions.close">
    <div class="ext-modal">
      <p class="dir-pill mono">{{ s.directory }}</p>

      <div class="buttons driver-tabs">
        <button v-for="d in s.drivers" :key="d.id" class="drv-pill" :aria-pressed="d === s.driver" @click="actions.query(d.id)">
          <HarnessIcon :harness="d.id" :size="13" />{{ d.name }}
        </button>
      </div>

      <small v-if="s.driver" class="cap-hint">
        列举{{ s.driver.list ? "已支持" : "未声明" }} · 预览{{ s.driver.preview ? "已支持" : "未声明" }}
        · 恢复{{ s.driver.resume ? "已支持" : "未声明" }}
      </small>

      <p v-if="s.notice" class="ext-alert" role="alert">{{ s.notice }}</p>
      <p v-if="s.loading" class="ext-status" role="status">正在读取…</p>
      <p v-else-if="!s.notice && !choices.length" class="ext-empty">暂无可接管的外部会话</p>

      <div v-if="choices.length" class="native-list">
        <button v-for="row in choices" :key="row.nativeSessionId" class="native" @click="actions.preview(row)">
          <span class="native-title">{{ row.title || row.nativeSessionId }}</span>
          <small class="st-badge muted">只读预览</small>
        </button>
      </div>

      <button v-if="s.cursor" class="btn-secondary more-btn" :disabled="s.loading" @click="actions.query(s.driver!.id, true)">加载更多</button>

      <div v-if="registered.length" class="reg-list">
        <p v-for="item in registered" :key="item.nativeSessionId" class="mono">已登记 · {{ item.registeredSessionId }}</p>
      </div>

      <div class="modal-foot">
        <button class="btn-secondary" @click="actions.close">关闭</button>
      </div>
    </div>
  </ModalFrame>

  <div v-else class="preview">
    <header ref="extHeader" class="ext-header">
      <button class="btn-secondary" @click="actions.close">返回列表</button>
      <strong>外部会话 · 只读预览</strong>
      <span v-if="s.driver" class="st-badge accent">{{ s.driver.name }}</span>
    </header>

    <div class="ext-subbar">
      <span class="ext-session-title">{{ s.selected.title || s.selected.nativeSessionId }}</span>
      <span v-if="s.preview?.truncated" class="st-badge warn">内容已截断，仅显示部分历史。</span>
    </div>

    <p v-if="s.loading" class="ext-loading">正在读取预览…</p>

    <div class="history" tabindex="0">
      <article v-for="(item, i) in s.preview?.items" :key="i" :class="{ mine: item.kind === 'user_prompt' }">
        <small>{{ item.kind === "user_prompt" ? "你" : item.kind === "assistant_message" ? "助手" : item.kind }}</small>
        <p>{{ item.text }}</p>
      </article>
    </div>

    <div class="adopt-area">
      <div class="adopt-box">
        <p v-if="s.notice || s.invalidatedNames.length" class="ext-alert" role="alert" aria-atomic="true"
           :tabindex="s.invalidatedNames.length ? 0 : undefined">
          {{ s.notice }}
          <span v-if="s.invalidatedNames.length">失效项
            <template v-for="(item, index) in s.invalidatedNames" :key="item.key">
              {{ index ? "、" : "" }}<bdi>{{ item.label }}</bdi>
            </template>
          </span>
        </p>
        <div v-if="s.needsCheck" class="check-bar">
          <p v-if="!s.uncertain" class="ext-alert" role="alert">上次接管结果未知，请核对后再提交。</p>
          <button class="btn-secondary" @click="actions.checked">已核对会话列表</button>
        </div>

        <template v-if="s.preview">
          <div v-if="s.attachments.length || s.uploading" class="buttons attach-row">
            <button v-for="a in s.attachments" :key="a.blobId" class="att-chip" :disabled="s.locked" @click="actions.remove(a.blobId)">
              {{ a.lease === 'unconfirmed' ? '需重新选择 · ' : '' }}{{ a.name }} · 移除
            </button>
            <small v-if="s.uploading">正在上传…</small>
          </div>
          <textarea v-model="s.text" class="adopt-input" rows="2" aria-label="接管消息正文" placeholder="输入消息后发送并接管"
                    :disabled="s.locked" @paste="paste" />
          <p v-if="s.attachments.length && !s.text.trim()" class="adopt-hint">请补充消息正文后再接管</p>
          <details v-if="hasOptions(s.driver?.options?.descriptors, 'turn') || Object.keys(s.turnOptions).length"
                   class="adopt-options" @toggle="showInvalidated">
            <summary>单轮选项</summary>
            <div ref="optionList" class="adopt-fields">
              <NativeOptions :model-value="s.turnOptions" scope="turn" label="单轮选项" :disabled="s.locked"
                             :descriptors="s.driver?.options?.descriptors" :invalidated="s.invalidated"
                             @update:model-value="actions.pickOption" />
            </div>
          </details>
          <div class="buttons adopt-tools">
            <input ref="picker" type="file" multiple hidden aria-label="选择接管附件"
                   @change="add(picker?.files); picker!.value = ''" />
            <button class="btn-secondary" :disabled="s.locked" @click="picker?.click()">添加附件</button>
            <button v-for="effort in s.driver?.options?.efforts" :key="effort" class="effort-pill mono" :disabled="s.locked"
                    :aria-pressed="s.effort === effort" @click="s.effort = s.effort === effort ? '' : effort">
              推理 · {{ effort }}
            </button>
            <div class="adopt-submit">
              <button class="btn-secondary" :disabled="s.locked || s.needsCheck || !!s.uploading || !!s.text || !!s.attachments.length || !!s.effort || !!Object.keys(s.turnOptions).length"
                      @click="actions.adopt(false)">登记并接管</button>
              <button class="btn-primary" :disabled="s.locked || s.needsCheck || !!s.uploading || !s.text.trim() ||
                s.needsReselection || !!s.invalidated.size" @click="actions.adopt(true)">发送并接管</button>
            </div>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ext-modal {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.dir-pill {
  margin: 0;
  padding: 6px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  font-size: 12px;
  color: var(--text-secondary);
}

.adopt-options {
  font-size: var(--font-size-sm);
  color: var(--text-secondary);
}
.adopt-fields {
  max-height: min(18vh, 152px);
  overflow-y: auto;
}
.adopt-options summary {
  cursor: pointer;
  padding-block: 6px;
}

.buttons {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.drv-pill,
.effort-pill {
  height: 29px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--font-size-sm);
  font-weight: 550;
  color: var(--text-secondary);
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
}
.drv-pill[aria-pressed="true"],
.effort-pill[aria-pressed="true"] {
  background: var(--accent-soft);
  border-color: var(--accent-border);
  color: var(--accent-text);
  font-weight: 620;
}

.cap-hint {
  font-size: 11.5px;
  color: var(--text-muted);
}

.ext-alert,
.ext-status {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  font-size: 12px;
}
.ext-alert {
  color: var(--amber-text);
  background: var(--amber-soft);
  border: 1px solid var(--amber-border);
}
.ext-status {
  color: var(--accent-text);
  background: var(--accent-soft);
}

.ext-empty {
  margin: 0;
  padding: 18px 10px;
  text-align: center;
  font-size: 12.5px;
  color: var(--text-muted);
}

.native-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  min-height: 0;
  max-height: 36dvh;
  overflow: auto;
}

.native {
  width: 100%;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  text-align: left;
  background: var(--bg-surface-subtle);
  border: 1px solid var(--border-default);
}

@media (hover: hover) and (pointer: fine) {
  .drv-pill:hover,
  .effort-pill:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
  .native:hover {
    background: var(--bg-surface-hover);
    border-color: var(--accent-border);
  }
}
.native-title {
  font-size: 12.5px;
  font-weight: 550;
  color: var(--text-primary);
}

.more-btn {
  width: 100%;
}

.reg-list {
  padding-top: 6px;
  border-top: 1px solid var(--border-hairline);
}
.reg-list p {
  margin: 2px 0;
  font-size: 11.5px;
  color: var(--text-muted);
}

.modal-foot {
  display: flex;
  justify-content: flex-end;
}

/* ==================== 外部会话只读预览面板 ==================== */
.preview {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  flex: 1;
}

.ext-header {
  min-height: 48px;
  padding: 6px 14px;
  display: flex;
  align-items: center;
  gap: 10px;
  border-bottom: 1px solid var(--border-hairline);
  flex-shrink: 0;
}
.ext-header strong {
  font-size: 14px;
  font-weight: 650;
}

.ext-subbar {
  padding: 6px 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  background: var(--bg-surface-subtle);
  border-bottom: 1px solid var(--border-hairline);
  font-size: 12.5px;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.ext-loading {
  margin: 0;
  padding: 8px 16px;
  font-size: 12px;
  color: var(--text-muted);
}

.history {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 16px clamp(12px, 4vw, 52px);
  user-select: text;
}

article {
  max-width: var(--reading-width);
  margin: 12px auto;
}
article small {
  display: block;
  margin-bottom: 4px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
}
article p {
  margin: 0;
  white-space: pre-wrap;
  font-size: 13.5px;
  line-height: 1.65;
}
article.mine p {
  padding: 10px 14px;
  border-radius: var(--radius-md);
  background: var(--msg-user-bg);
  border: 1px solid var(--msg-user-border);
}

.adopt-area {
  padding: 8px clamp(12px, 4vw, 52px) 14px;
  flex-shrink: 0;
}

.adopt-box {
  max-width: var(--reading-width);
  margin: 0 auto;
  padding: 10px 12px;
  border-radius: var(--radius-lg);
  background: var(--bg-composer);
  border: 1px solid var(--border-strong);
  box-shadow: var(--shadow-composer);
  display: flex;
  flex-direction: column;
  gap: 8px;
  transition: border-color var(--duration-fast) ease, box-shadow var(--duration-fast) ease;
}
.adopt-box > .ext-alert {
  max-height: min(15vh, 120px);
  overflow: auto;
  overflow-wrap: anywhere;
}
.adopt-box:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--accent-soft);
}

.check-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}

.att-chip {
  height: 24px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--accent-text);
  background: var(--accent-soft);
  border: 1px solid var(--accent-border);
}

.adopt-input {
  width: 100%;
  resize: none;
  padding: 4px 2px;
  background: transparent;
  border: 0;
  font-size: 13.5px;
  line-height: 1.6;
  outline: none;
}

.adopt-hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--amber-text);
}

.adopt-tools {
  padding-top: 6px;
  border-top: 1px solid var(--border-hairline);
}

.adopt-submit {
  margin-left: auto;
  display: inline-flex;
  gap: 6px;
}
</style>
