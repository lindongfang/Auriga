/**
 * L2-1 跨桌面 WebView（Blink + WebKit）样式与三平台安全区契约。
 *
 * 分层约束：本目录位于桌面工作台最底层，严禁反向导入 `components/` 或 `workbench/`。
 */

/** 支持的三大桌面 Tauri 运行宿主标识（注入至 <html data-platform="...">）。 */
export type DesktopPlatformTag = "tauri-windows" | "tauri-macos" | "tauri-linux";

/** 支持的明暗主题模式。 */
export type ThemeScheme = "light" | "dark";

/** 在文档根节点注入桌面宿主平台与主题标识，激活对应的安全区与密度 Token。 */
export function applyDesktopThemeAttributes(
  root: HTMLElement,
  platform: DesktopPlatformTag,
  theme: ThemeScheme,
): void {
  root.dataset["platform"] = platform;
  root.dataset["theme"] = theme;
}
