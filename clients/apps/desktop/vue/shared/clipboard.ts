/**
 * 前端公共剪贴板只写封装（零业务依赖、零框架依赖、零剪贴板读取）。
 *
 * 真实 Windows Tauri 窗口由 `backend/desktop.ts` 注入原生只写通道并在 `App.vue` 装配；
 * 非 Windows 桌面、只读预览、独立单测与浏览器替身自动走标准浏览器写入路径。
 * 无论任何路径，底层异常与待复制正文均严禁向界面、返回值或日志泄漏。
 */

export type ClipboardWriteReason = "unfocused" | "busy" | "too_large" | "unavailable" | "failed";

export type ClipboardWriter = (text: string) => Promise<void>;

const KNOWN_CODES: Readonly<Record<string, ClipboardWriteReason>> = {
  clipboard_unfocused: "unfocused",
  clipboard_busy: "busy",
  clipboard_too_large: "too_large",
  clipboard_unavailable: "unavailable",
  clipboard_unsupported: "unavailable",
  clipboard_write_failed: "failed",
  clipboard_failed: "failed",
};

/** 脱敏剪贴板写入错误：仅携带固定枚举分类，绝不保留原始异常详情或正文。 */
export class ClipboardWriteError extends Error {
  readonly reason: ClipboardWriteReason;

  constructor(reason: ClipboardWriteReason) {
    super("clipboard_" + reason);
    this.name = "ClipboardWriteError";
    this.reason = reason;
  }
}

/** 将宿主或浏览器异常归一化为固定脱敏分类，阻断原始异常消息外泄。 */
export function classifyClipboardError(error: unknown): ClipboardWriteReason {
  if (error instanceof ClipboardWriteError) return error.reason;
  if (typeof error === "string") {
    return KNOWN_CODES[error.trim()] ?? "failed";
  }
  if (error && typeof error === "object") {
    const maybeMessage = "message" in error && typeof error.message === "string"
      ? error.message.trim()
      : "";
    if (maybeMessage && Object.hasOwn(KNOWN_CODES, maybeMessage)) {
      return KNOWN_CODES[maybeMessage]!;
    }
    const maybeName = "name" in error && typeof error.name === "string" ? error.name : "";
    if (maybeName === "NotAllowedError") return "unfocused";
  }
  return "failed";
}

/** 通过浏览器标准 Async Clipboard API 执行一次只写操作，并将异常完全脱敏。 */
export async function writeBrowserClipboardText(text: string): Promise<void> {
  if (typeof navigator === "undefined" || typeof navigator.clipboard?.writeText !== "function") {
    throw new ClipboardWriteError("unavailable");
  }
  try {
    await navigator.clipboard.writeText(text);
  } catch (error) {
    throw new ClipboardWriteError(classifyClipboardError(error));
  }
}

/** 统一剪贴板写入入口：优先使用窗口装配的受控写手，否则回退标准浏览器写入。 */
export async function writeClipboardText(text: string, writer?: ClipboardWriter): Promise<void> {
  if (!writer) {
    await writeBrowserClipboardText(text);
    return;
  }
  try {
    await writer(text);
  } catch (error) {
    throw new ClipboardWriteError(classifyClipboardError(error));
  }
}
