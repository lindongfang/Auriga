/**
 * L2-1 跨桌面 WebView（Blink + WebKit）样式、三套主题令牌与三平台安全区契约。
 *
 * 分层约束：本目录位于桌面工作台最底层，严禁反向导入 `components/` 或 `workbench/`。
 */

/** 支持的三大桌面 Tauri 运行宿主标识（注入至 <html data-platform="...">）。 */
export type DesktopPlatformTag = "tauri-windows" | "tauri-macos" | "tauri-linux";

/** 规范三套设计主题标识：`Obsidian`（默认深空黑）、`Slate`（深海蓝灰）、`Daylight`（高对比浅色）。 */
export type CanonicalThemeScheme = "obsidian" | "slate" | "daylight";

/** 兼容既有工作台版本的旧版主题标识（`"dark" -> "obsidian"`、`"light" -> "daylight"`）。 */
export type LegacyThemeScheme = "dark" | "light";

/** 支持的主题模式（含规范三套与旧版兼容别名）。 */
export type ThemeScheme = CanonicalThemeScheme | LegacyThemeScheme;

/** 主题元信息描述，供外观切换器与测试读取。 */
export interface ThemeSchemeMeta {
  readonly id: CanonicalThemeScheme;
  readonly label: string;
  readonly description: string;
  readonly dark: boolean;
}

/** 工作台默认主题标识（Obsidian 深空黑）。 */
export const DEFAULT_THEME_SCHEME: CanonicalThemeScheme = "obsidian";

/** 三套规范主题的有序列表。 */
export const THEME_SCHEMES: readonly CanonicalThemeScheme[] = [
  "obsidian",
  "slate",
  "daylight",
];

/** 三套规范主题的元数据映射。 */
export const THEME_METADATA: Readonly<Record<CanonicalThemeScheme, ThemeSchemeMeta>> = {
  obsidian: {
    id: "obsidian",
    label: "Obsidian",
    description: "默认深空黑高对比界面",
    dark: true,
  },
  slate: {
    id: "slate",
    label: "Slate",
    description: "深海蓝灰沉浸式夜间界面",
    dark: true,
  },
  daylight: {
    id: "daylight",
    label: "Daylight",
    description: "高对比日间浅色界面",
    dark: false,
  },
};

/**
 * 将任意主题字符串（含旧版 `"dark"` / `"light"` 别名与未知回退值）归一化为规范主题标识。
 */
export function normalizeThemeScheme(theme: string | null | undefined): CanonicalThemeScheme {
  switch (theme) {
    case "obsidian":
    case "dark":
      return "obsidian";
    case "slate":
      return "slate";
    case "daylight":
    case "light":
      return "daylight";
    default:
      return DEFAULT_THEME_SCHEME;
  }
}

/** 判断指定主题是否属于暗色系（启用抗锯齿字体渲染与暗色系统滚动条）。 */
export function isDarkThemeScheme(theme: ThemeScheme): boolean {
  return THEME_METADATA[normalizeThemeScheme(theme)].dark;
}

/**
 * 在文档根节点注入桌面宿主平台与归一化后的主题标识，激活对应的安全区与语义 Token；
 * 返回实际写入 DOM 的规范主题标识。
 */
export function applyDesktopThemeAttributes(
  root: HTMLElement,
  platform: DesktopPlatformTag,
  theme: ThemeScheme,
): CanonicalThemeScheme {
  const canonical = normalizeThemeScheme(theme);
  root.dataset["platform"] = platform;
  root.dataset["theme"] = canonical;
  return canonical;
}

/** 根据运行平台返回快捷键修饰符标签（macOS 为 `⌘`，Windows/Linux 为 `Ctrl+`）。 */
export function getPlatformShortcutModifier(platform: DesktopPlatformTag): "⌘" | "Ctrl+" {
  return platform === "tauri-macos" ? "⌘" : "Ctrl+";
}

/** 格式化平台自适应快捷键提示文本（如 `⌘K` / `Ctrl+K`）。 */
export function formatShortcutHint(platform: DesktopPlatformTag, key: string): string {
  return `${getPlatformShortcutModifier(platform)}${key}`;
}
