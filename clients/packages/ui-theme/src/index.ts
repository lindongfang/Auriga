/**
 * Auriga 跨端样式与宿主平台归一化契约（@auriga/ui-theme）。
 *
 * 抹平 Windows WebView2 (Blink)、macOS/iOS WKWebView (WebKit)、Linux WebKitGTK
 * 与外部移动/桌面浏览器的安全区、标题栏避让与明暗主题切换。
 */

/** 支持的运行宿主环境标识（注入至 <html data-platform="...">）。 */
export type HostPlatformTag =
  | "tauri-windows"
  | "tauri-macos"
  | "tauri-linux"
  | "tauri-mobile"
  | "browser";

/** 支持的主题模式。 */
export type ThemeScheme = "light" | "dark";

/** 在文档根节点注入宿主平台与主题标识，激活对应的安全区与密度 CSS Token。 */
export function applyHostThemeAttributes(
  root: HTMLElement,
  platform: HostPlatformTag,
  theme: ThemeScheme,
): void {
  root.dataset["platform"] = platform;
  root.dataset["theme"] = theme;
}
