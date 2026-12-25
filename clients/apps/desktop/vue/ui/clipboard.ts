import { inject, provide, type InjectionKey } from "vue";
import { writeClipboardText, type ClipboardWriter } from "../shared/clipboard";

const clipboardWriterKey: InjectionKey<ClipboardWriter> = Symbol("auriga.clipboard.writer");

/** 在窗口根装配层注册当前窗口的受控剪贴板只写实现。 */
export function provideClipboardWriter(writer: ClipboardWriter): void {
  provide(clipboardWriterKey, writer);
}

/** 供通用 UI 与功能组件获取当前窗口的公共剪贴板只写入口。 */
export function useClipboard() {
  const writer = inject(clipboardWriterKey, undefined);
  return {
    writeText(text: string): Promise<void> {
      return writeClipboardText(text, writer);
    },
  };
}
