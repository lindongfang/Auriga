import type { RunOptions } from "./directory";

export interface Driver {
  id: string;
  name: string;
  options?: RunOptions | undefined;
  images: boolean;
  list: boolean;
  preview: boolean;
  resume: boolean;
}
export interface NativeRow {
  workspacePath: string;
  harnessId: string;
  nativeSessionId: string;
  title?: string | null;
  registeredSessionId?: string | null;
}

const documentTypes = ".pdf,.log,.txt,.json,.csv,.md";

// 文件选择器仅提供格式提示。拖放、粘贴和选择仍须逐个校验实际文件。
export function attachmentAccept(images: boolean | undefined) {
  return images ? "image/*," + documentTypes : documentTypes;
}

export function checkAttachment(file: File, images: boolean) {
  const image = /^image\//i.test(file.type) || /\.(png|jpe?g|webp|bmp|svg|gif|ico|avif|heic|heif|tiff?)$/i.test(file.name.trim());
  if (!file.size || file.size > 16 * 1024 ** 2) return "请选择非空且不超过 16 MiB 的文件。";
  if (image && !images) return "当前会话未声明支持图片。";
  return { image };
}
