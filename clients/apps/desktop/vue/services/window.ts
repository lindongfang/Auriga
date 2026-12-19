import { getCurrentWindow } from "@tauri-apps/api/window";

function hasWindowMetadata(): boolean {
  if (import.meta.env.MODE === "preview" || typeof window === "undefined") return false;
  const internals = (window as Window & { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__;
  return typeof internals?.metadata?.currentWindow?.label === "string";
}

/**
 * 在真实 Tauri 主窗口刷新或首帧挂载时同步识别宿主平台，避免右上角窗口控制栏闪烁或延迟缺失。
 * 模拟桥与纯浏览器测试环境无原生窗口元数据，返回空串以保持交由 bootstrap 显式驱动。
 */
export function detectInitialPlatform(): string {
  if (!hasWindowMetadata() || typeof navigator === "undefined") return "";
  const ua = navigator.userAgent;
  if (/Windows/i.test(ua)) return "tauri-windows";
  if (/Macintosh|Mac OS X/i.test(ua)) return "tauri-macos";
  if (/Linux/i.test(ua)) return "tauri-linux";
  return "";
}

/**
 * 创建面向 Tauri 无边框桌面窗口的控制适配器。
 * 关闭操作固定走原生 close() 以触发 CloseRequested 与活跃任务关窗守卫。
 */
export function createWindowControls() {
  return {
    async minimize(): Promise<void> {
      try {
        await getCurrentWindow().minimize();
      } catch {
        // 非原生窗口或受限测试环境下静默降级
      }
    },
    async toggleMaximize(): Promise<boolean | undefined> {
      try {
        const win = getCurrentWindow();
        await win.toggleMaximize();
        return await win.isMaximized();
      } catch {
        return undefined;
      }
    },
    async close(): Promise<void> {
      try {
        await getCurrentWindow().close();
      } catch {
        // 非原生窗口或受限测试环境下静默降级
      }
    },
    observeMaximized(onChange: (maximized: boolean) => void): () => void {
      if (!hasWindowMetadata()) return () => {};
      let disposed = false;
      let unlisten: (() => void) | undefined;
      const sync = async () => {
        try {
          const maximized = await getCurrentWindow().isMaximized();
          if (!disposed && typeof maximized === "boolean") onChange(maximized);
        } catch {
          // 忽略非桌面宿主环境异常
        }
      };
      void sync();
      void (async () => {
        try {
          const stop = await getCurrentWindow().onResized(() => { void sync(); });
          if (disposed) stop();
          else unlisten = stop;
        } catch {
          // 忽略尺寸事件监听降级
        }
      })();
      return () => {
        disposed = true;
        unlisten?.();
      };
    },
  };
}
