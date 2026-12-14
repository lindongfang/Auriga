<script setup lang="ts">
import { onMounted, ref } from "vue";
import ModalFrame from "../../../ui/ModalFrame.vue";
import WorkbenchIcon from "../../../ui/WorkbenchIcon.vue";

const props = defineProps<{ file: File; image: boolean }>();
defineEmits<{ close: [] }>();
const canvas = ref<HTMLCanvasElement>();
const text = ref("");
const notice = ref("正在读取附件…");
const textLimit = 128 * 1024;

async function drawImage(file: File) {
  if (!/^image\/(png|jpeg|gif|webp|avif|bmp)$/i.test(file.type)) {
    notice.value = "暂不支持预览此图片格式。";
    return;
  }
  const bitmap = await createImageBitmap(file);
  try {
    const surface = canvas.value;
    if (!surface) return;
    const scale = Math.min(1, 2048 / Math.max(bitmap.width, bitmap.height));
    surface.width = Math.max(1, Math.round(bitmap.width * scale));
    surface.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = surface.getContext("2d");
    if (!context) {
      notice.value = "当前环境无法显示图片。";
      return;
    }
    context.drawImage(bitmap, 0, 0, surface.width, surface.height);
    notice.value = "";
  } finally {
    bitmap.close();
  }
}

onMounted(async () => {
  const file = props.file;
  try {
    if (props.image) return await drawImage(file);
    const bytes = await file.slice(0, textLimit).arrayBuffer();
    if (new Uint8Array(bytes).includes(0)) {
      notice.value = "暂不支持预览此二进制文件。";
      return;
    }
    const truncated = file.size > textLimit;
    text.value = new TextDecoder("utf-8", { fatal: true }).decode(bytes, { stream: truncated });
    notice.value = truncated ? "仅预览前 128 KiB，发送时仍使用完整附件。" : "";
  } catch {
    notice.value = "无法读取附件或格式不支持，附件已保留。";
  }
});
</script>

<template>
  <ModalFrame title="附件预览" wide @cancel="$emit('close')">
    <button type="button" class="icon-btn close" aria-label="关闭附件预览" @click="$emit('close')">
      <WorkbenchIcon name="x" :size="16" />
    </button>
    <div class="metadata">
      <strong>{{ file.name }}</strong>
      <span>{{ file.size.toLocaleString() }} 字节</span>
    </div>
    <p v-if="notice" role="status">{{ notice }}</p>
    <canvas v-if="image" v-show="!notice" ref="canvas" role="img" :aria-label="file.name" />
    <pre v-else-if="text" class="mono" tabindex="0">{{ text }}</pre>
  </ModalFrame>
</template>

<style scoped>
.close { position: absolute; top: 12px; right: 12px; }
.metadata {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 6px 12px;
  font-size: 12px;
  color: var(--text-secondary);
}
.metadata strong { min-width: 0; overflow-wrap: anywhere; }
.metadata span, p { font-size: 12px; color: var(--text-muted); }
canvas {
  display: block;
  max-width: 100%;
  max-height: 65dvh;
  margin: 14px auto 0;
  object-fit: contain;
}
pre {
  margin: 14px 0 0;
  padding: 12px;
  max-height: 60dvh;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--bg-code);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  font-size: 12px;
  line-height: 1.6;
}
</style>
