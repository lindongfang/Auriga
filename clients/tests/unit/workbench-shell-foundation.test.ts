import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";
import { stripJsComments } from "../support/source-scan.mjs";
import {
  ICON_DEFINITIONS,
  ICON_NAMES,
  resolveDriverIconName,
} from "../../apps/desktop-workbench/src/components/ui/icon-paths.js";
import {
  DEFAULT_THEME_SCHEME,
  THEME_METADATA,
  THEME_SCHEMES,
  applyDesktopThemeAttributes,
  formatShortcutHint,
  isDarkThemeScheme,
  normalizeThemeScheme,
} from "../../apps/desktop-workbench/src/styles/theme.js";
import {
  ESCAPE_PASS_THROUGH,
  LEFT_SIDEBAR_DEFAULT_WIDTH,
  LEFT_SIDEBAR_MAX_WIDTH,
  LEFT_SIDEBAR_MIN_WIDTH,
  RIGHT_PANEL_DEFAULT_WIDTH,
  RIGHT_PANEL_MAX_WIDTH,
  RIGHT_PANEL_MIN_WIDTH,
  clampLeftSidebarWidth,
  clampRightPanelWidth,
  classifyViewportMode,
  computeDragWidth,
  createEscapeStack,
  isRestrictedNotifierScope,
  reconcilePaneVisibilityOnResize,
  resolveInitialPaneVisibility,
} from "../../apps/desktop-workbench/src/workbench/shell.js";

const APP_ROOT = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../apps/desktop-workbench",
);

describe("F-01 三主题设计与平台提示", () => {
  it("归一化三套规范主题并兼容 dark/light 旧别名", () => {
    expect(DEFAULT_THEME_SCHEME).toBe("obsidian");
    expect(THEME_SCHEMES).toEqual(["obsidian", "slate", "daylight"]);

    expect(normalizeThemeScheme("obsidian")).toBe("obsidian");
    expect(normalizeThemeScheme("slate")).toBe("slate");
    expect(normalizeThemeScheme("daylight")).toBe("daylight");
    expect(normalizeThemeScheme("dark")).toBe("obsidian");
    expect(normalizeThemeScheme("light")).toBe("daylight");
    expect(normalizeThemeScheme("unknown")).toBe("obsidian");
    expect(normalizeThemeScheme(null)).toBe("obsidian");
    expect(normalizeThemeScheme(undefined)).toBe("obsidian");

    expect(isDarkThemeScheme("obsidian")).toBe(true);
    expect(isDarkThemeScheme("slate")).toBe(true);
    expect(isDarkThemeScheme("dark")).toBe(true);
    expect(isDarkThemeScheme("daylight")).toBe(false);
    expect(isDarkThemeScheme("light")).toBe(false);
    expect(THEME_METADATA.daylight.label).toBe("Daylight");
  });

  it("在根节点注入平台与归一化主题属性并生成平台快捷键标签", () => {
    const fakeRoot = { dataset: {} as DOMStringMap } as unknown as HTMLElement;
    const applied = applyDesktopThemeAttributes(fakeRoot, "tauri-macos", "dark");
    expect(applied).toBe("obsidian");
    expect(fakeRoot.dataset["platform"]).toBe("tauri-macos");
    expect(fakeRoot.dataset["theme"]).toBe("obsidian");

    expect(formatShortcutHint("tauri-macos", "K")).toBe("⌘K");
    expect(formatShortcutHint("tauri-windows", "K")).toBe("Ctrl+K");
    expect(formatShortcutHint("tauri-linux", "J")).toBe("Ctrl+J");
  });
});

describe("F-01 三栏宽度边界钳位与断点响应式模型", () => {
  it("准确钳位左右两栏宽度及拖拽方向增量", () => {
    expect(LEFT_SIDEBAR_DEFAULT_WIDTH).toBe(276);
    expect(RIGHT_PANEL_DEFAULT_WIDTH).toBe(288);

    expect(clampLeftSidebarWidth(100)).toBe(LEFT_SIDEBAR_MIN_WIDTH);
    expect(clampLeftSidebarWidth(276)).toBe(276);
    expect(clampLeftSidebarWidth(999)).toBe(LEFT_SIDEBAR_MAX_WIDTH);
    expect(clampLeftSidebarWidth(Number.NaN)).toBe(LEFT_SIDEBAR_DEFAULT_WIDTH);

    expect(clampRightPanelWidth(120)).toBe(RIGHT_PANEL_MIN_WIDTH);
    expect(clampRightPanelWidth(400)).toBe(400);
    expect(clampRightPanelWidth(900)).toBe(RIGHT_PANEL_MAX_WIDTH);
    expect(clampRightPanelWidth(Number.POSITIVE_INFINITY)).toBe(RIGHT_PANEL_DEFAULT_WIDTH);

    // 左栏向右拖（deltaX > 0）加宽，右栏向左拖（deltaX < 0）加宽
    expect(computeDragWidth("left", 276, 40)).toBe(316);
    expect(computeDragWidth("left", 276, 200)).toBe(360);
    expect(computeDragWidth("left", 276, -120)).toBe(240);

    expect(computeDragWidth("right", 288, -100)).toBe(388);
    expect(computeDragWidth("right", 288, -500)).toBe(640);
    expect(computeDragWidth("right", 288, 120)).toBe(240);
  });

  it("按 1140px 与 768px 断点分类并在 resize 跨越断点时收敛栏状态", () => {
    expect(classifyViewportMode(1280)).toBe("wide");
    expect(classifyViewportMode(1140)).toBe("wide");
    expect(classifyViewportMode(1139)).toBe("compact");
    expect(classifyViewportMode(768)).toBe("compact");
    expect(classifyViewportMode(767)).toBe("narrow");

    expect(resolveInitialPaneVisibility(1280)).toEqual({ leftOpen: true, rightOpen: true });
    expect(resolveInitialPaneVisibility(1000)).toEqual({ leftOpen: true, rightOpen: false });
    expect(resolveInitialPaneVisibility(390)).toEqual({ leftOpen: false, rightOpen: false });

    expect(
      reconcilePaneVisibilityOnResize({ leftOpen: true, rightOpen: true }, 1280, 1024),
    ).toEqual({ leftOpen: true, rightOpen: false });

    expect(
      reconcilePaneVisibilityOnResize({ leftOpen: true, rightOpen: false }, 1024, 390),
    ).toEqual({ leftOpen: false, rightOpen: false });

    expect(
      reconcilePaneVisibilityOnResize({ leftOpen: false, rightOpen: false }, 390, 1280),
    ).toEqual({ leftOpen: true, rightOpen: false });

    expect(isRestrictedNotifierScope("remote_notifier")).toBe(true);
    expect(isRestrictedNotifierScope("remote_client")).toBe(false);
    expect(isRestrictedNotifierScope("local_owner")).toBe(false);
  });
});

describe("F-01 全局 LIFO Escape 焦点栈", () => {
  it("严格按 浮动菜单 -> 模态内子态 -> 顶层模态 -> 行内编辑 逐层剥离", () => {
    const stack = createEscapeStack();
    const trace: string[] = [];

    let menuOpen = true;
    let substateOpen = true;
    let modalOpen = true;
    let inlineOpen = true;

    stack.push({
      id: "inline",
      tier: "inline_edit",
      isActive: () => inlineOpen,
      onEscape: () => {
        inlineOpen = false;
        trace.push("inline");
      },
    });
    stack.push({
      id: "modal",
      tier: "modal",
      isActive: () => modalOpen,
      onEscape: () => {
        modalOpen = false;
        trace.push("modal");
      },
    });
    stack.push({
      id: "substate",
      tier: "modal_substate",
      isActive: () => substateOpen,
      onEscape: () => {
        substateOpen = false;
        trace.push("substate");
      },
    });
    stack.push({
      id: "menu",
      tier: "floating_menu",
      isActive: () => menuOpen,
      onEscape: () => {
        menuOpen = false;
        trace.push("menu");
      },
    });

    expect(stack.dispatch()).toMatchObject({ handled: true, entryId: "menu", tier: "floating_menu" });
    expect(stack.dispatch()).toMatchObject({ handled: true, entryId: "substate", tier: "modal_substate" });
    expect(stack.dispatch()).toMatchObject({ handled: true, entryId: "modal", tier: "modal" });
    expect(stack.dispatch()).toMatchObject({ handled: true, entryId: "inline", tier: "inline_edit" });
    expect(stack.dispatch()).toEqual({ handled: false, kind: "none" });
    expect(trace).toEqual(["menu", "substate", "modal", "inline"]);
  });

  it("同层级遵循 LIFO、同 ID 重压刷新置顶、支持 ESCAPE_PASS_THROUGH 透传且不被 setter 返回 false 误透传", () => {
    const stack = createEscapeStack();
    const closed: string[] = [];

    stack.push({
      id: "modal-a",
      tier: "modal",
      onEscape: () => {
        closed.push("modal-a");
      },
    });
    stack.push({
      id: "modal-b",
      tier: "modal",
      onEscape: () => ESCAPE_PASS_THROUGH,
    });

    const res = stack.dispatch();
    expect(res).toMatchObject({ handled: true, entryId: "modal-a" });
    expect(closed).toEqual(["modal-a"]);

    stack.push({
      id: "modal-setter-false",
      tier: "modal",
      onEscape: () => {
        closed.push("modal-setter-false");
        return false;
      },
    });
    const resSetter = stack.dispatch();
    expect(resSetter).toMatchObject({ handled: true, entryId: "modal-setter-false" });
    expect(closed).toEqual(["modal-a", "modal-setter-false"]);
    stack.remove("modal-setter-false");

    const unregC = stack.push({
      id: "modal-c",
      tier: "modal",
      onEscape: () => {
        closed.push("modal-c");
      },
    });
    const unregA2 = stack.push({
      id: "modal-a",
      tier: "modal",
      onEscape: () => {
        closed.push("modal-a-refreshed");
      },
    });

    expect(stack.snapshot().map((item) => item.id)).toEqual(["modal-a", "modal-c", "modal-b"]);
    expect(stack.dispatch()).toMatchObject({ handled: true, entryId: "modal-a" });
    unregA2();
    unregA2();
    unregC();
    expect(stack.snapshot().map((item) => item.id)).toEqual(["modal-b"]);
  });

  it("命中栈项时阻断事件传播、忽略组词态，栈空时仅失焦且不触发冒泡层运行取消", () => {
    const stack = createEscapeStack();
    const onModalEscape = vi.fn();
    stack.push({
      id: "top-modal",
      tier: "modal",
      onEscape: onModalEscape,
    });

    // 组词阶段（IME）按 Escape 不触发也不拦截传播
    const imePrevent = vi.fn();
    const imeStop = vi.fn();
    const imeImmediate = vi.fn();
    const imeBlur = vi.fn();
    const imeResult = stack.handleKeyDown({
      key: "Escape",
      isComposing: true,
      target: { tagName: "TEXTAREA", blur: imeBlur },
      preventDefault: imePrevent,
      stopPropagation: imeStop,
      stopImmediatePropagation: imeImmediate,
    });
    expect(imeResult).toEqual({ handled: false, kind: "none" });
    expect(onModalEscape).not.toHaveBeenCalled();
    expect(imePrevent).not.toHaveBeenCalled();
    expect(imeStop).not.toHaveBeenCalled();
    expect(imeImmediate).not.toHaveBeenCalled();
    expect(imeBlur).not.toHaveBeenCalled();

    // 命中栈顶条目：必须调用 preventDefault + stopPropagation + stopImmediatePropagation
    const hitPrevent = vi.fn();
    const hitStop = vi.fn();
    const hitImmediate = vi.fn();
    const hitResult = stack.handleKeyDown({
      key: "Escape",
      isComposing: false,
      target: { tagName: "DIV" },
      preventDefault: hitPrevent,
      stopPropagation: hitStop,
      stopImmediatePropagation: hitImmediate,
    });
    expect(hitResult).toEqual({ handled: true, kind: "entry", entryId: "top-modal", tier: "modal" });
    expect(onModalEscape).toHaveBeenCalledTimes(1);
    expect(hitPrevent).toHaveBeenCalledTimes(1);
    expect(hitStop).toHaveBeenCalledTimes(1);
    expect(hitImmediate).toHaveBeenCalledTimes(1);

    // 清空栈后模拟“输入聚焦时按 Escape”：仅调用 blur() 与 preventDefault()，外围监听若尊重 defaultPrevented 绝不误取消
    stack.clear();
    const externalBubbleHandler = vi.fn((ev: { defaultPrevented: boolean }) => {
      if (!ev.defaultPrevented) {
        throw new Error("should not cancel background turn");
      }
    });
    let prevented = false;
    const textBlur = vi.fn();
    const blurResult = stack.handleKeyDown({
      key: "Escape",
      isComposing: false,
      target: { tagName: "TEXTAREA", blur: textBlur },
      preventDefault: () => {
        prevented = true;
      },
    });
    externalBubbleHandler({ defaultPrevented: prevented });
    expect(blurResult).toEqual({ handled: true, kind: "blur" });
    expect(textBlur).toHaveBeenCalledTimes(1);
    expect(prevented).toBe(true);

    // 栈空且焦点不在输入控件上：不消费也不触发任何取消逻辑
    const idlePrevent = vi.fn();
    const idleResult = stack.handleKeyDown({
      key: "Escape",
      target: { tagName: "DIV" },
      preventDefault: idlePrevent,
    });
    expect(idleResult).toEqual({ handled: false, kind: "none" });
    expect(idlePrevent).not.toHaveBeenCalled();
  });

  it("Issue #394: dismissTier('floating_menu') 仅关闭底层浮动菜单而保留顶层模态，随后首次 Escape 关闭模态", () => {
    const stack = createEscapeStack();
    const closed: string[] = [];

    let atMentionOpen = true;
    let commandCenterOpen = false;
    let inlineOpen = true;

    stack.push({
      id: "inline-edit",
      tier: "inline_edit",
      isActive: () => inlineOpen,
      onEscape: () => {
        inlineOpen = false;
        closed.push("inline-edit");
      },
    });
    stack.push({
      id: "composer-at-mention-popover",
      tier: "floating_menu",
      isActive: () => atMentionOpen,
      onEscape: () => {
        atMentionOpen = false;
        closed.push("composer-at-mention-popover");
      },
    });

    // 打开 CommandCenterModal 前互斥关闭 floating_menu 层级
    const dismissed = stack.dismissTier("floating_menu");
    expect(dismissed).toBe(1);
    expect(atMentionOpen).toBe(false);
    expect(inlineOpen).toBe(true);
    expect(closed).toEqual(["composer-at-mention-popover"]);

    commandCenterOpen = true;
    stack.push({
      id: "command-center-modal",
      tier: "modal",
      isActive: () => commandCenterOpen,
      onEscape: () => {
        commandCenterOpen = false;
        closed.push("command-center-modal");
      },
    });

    // 首次按 Escape 必须直接关闭顶层 CommandCenterModal
    const firstEsc = stack.dispatch();
    expect(firstEsc).toMatchObject({
      handled: true,
      entryId: "command-center-modal",
      tier: "modal",
    });
    expect(commandCenterOpen).toBe(false);
    expect(closed).toEqual(["composer-at-mention-popover", "command-center-modal"]);
  });
});

describe("F-01 受控单色 SVG 图标库与源码/样式静态红线扫描", () => {
  it("包含 35+ 图标与品牌/驱动专属图标且无空路径定义", () => {
    expect(ICON_NAMES.length).toBeGreaterThanOrEqual(35);
    expect(ICON_NAMES).toContain("auriga-brand");
    expect(ICON_NAMES).toContain("driver-codex");
    expect(ICON_NAMES).toContain("driver-agy");
    expect(ICON_NAMES).toContain("driver-pi");
    expect(ICON_NAMES).toContain("panel-left");
    expect(ICON_NAMES).toContain("panel-right");
    expect(ICON_NAMES).toContain("window-minimize");
    expect(ICON_NAMES).toContain("window-maximize");
    expect(ICON_NAMES).toContain("window-restore");
    expect(ICON_NAMES).toContain("window-close");

    for (const name of ICON_NAMES) {
      const def = ICON_DEFINITIONS[name];
      expect(def.viewBox).toMatch(/^\d+ \d+ \d+ \d+$/);
      expect(def.primitives.length).toBeGreaterThan(0);
    }

    expect(resolveDriverIconName("codex")).toBe("driver-codex");
    expect(resolveDriverIconName("codex:work")).toBe("driver-codex");
    expect(resolveDriverIconName("agy")).toBe("driver-agy");
    expect(resolveDriverIconName("antigravity")).toBe("driver-agy");
    expect(resolveDriverIconName("pi")).toBe("driver-pi");
    expect(resolveDriverIconName(null)).toBe("driver-pi");
  });

  it("真实扫描 CSS 分文件隔离、零 backdrop-filter、零外部图标 CDN 与 tsconfig 零 TSX 污染", () => {
    const stylesDir = join(APP_ROOT, "src/styles");
    const requiredCssFiles = [
      "tokens.css",
      "shell.css",
      "sidebar.css",
      "timeline.css",
      "composer.css",
      "inspector.css",
      "settings.css",
    ];

    const appSource = readFileSync(join(APP_ROOT, "src/app.tsx"), "utf8");
    let prevImportIdx = -1;
    for (const cssName of requiredCssFiles) {
      const cssPath = join(stylesDir, cssName);
      expect(existsSync(cssPath), `缺少样式模块 ${cssName}`).toBe(true);

      // 去除 CSS 块注释后严禁出现 backdrop-filter
      const cssContent = readFileSync(cssPath, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
      expect(cssContent).not.toMatch(/backdrop-filter\s*:/i);
      if (cssName === "shell.css" || cssName === "sidebar.css") {
        expect(cssContent, `${cssName} 禁止硬编码十六进制色值`).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
      }

      // app.tsx 必须按顺序导入全部 7 个分模块样式
      const importToken = `./styles/${cssName}`;
      const idx = appSource.indexOf(importToken);
      expect(idx, `app.tsx 未导入 ${importToken}`).toBeGreaterThan(prevImportIdx);
      prevImportIdx = idx;
    }

    // 图标库不得引用任何外部 http(s):// CDN 资源
    const uiDir = join(APP_ROOT, "src/components/ui");
    for (const entry of readdirSync(uiDir)) {
      const cleaned = stripJsComments(readFileSync(join(uiDir, entry), "utf8"));
      expect(cleaned).not.toMatch(/https?:\/\//i);
    }

    // F-01 新增前端文件（去注释后）绝不含原生 <select> 或 innerHTML
    const layoutDir = join(APP_ROOT, "src/workbench/layout");
    const nativeSelectRe = new RegExp("<select(?:\\s|>)", "i");
    const htmlSinkRe = new RegExp("\\b(?:innerHTML|outerHTML)\\b");
    for (const dir of [uiDir, layoutDir]) {
      for (const entry of readdirSync(dir)) {
        const cleaned = stripJsComments(readFileSync(join(dir, entry), "utf8"));
        expect(cleaned).not.toMatch(nativeSelectRe);
        expect(cleaned).not.toMatch(htmlSinkRe);
      }
    }

    // desktop-workbench/tsconfig.json（无 JSX 纯 Node 入口）不得误收 .tsx 或 barrel
    const pkgTsConfig = JSON.parse(readFileSync(join(APP_ROOT, "tsconfig.json"), "utf8")) as {
      include?: string[];
    };
    for (const pattern of pkgTsConfig.include ?? []) {
      expect(pattern).not.toContain(".tsx");
      expect(pattern).not.toBe("src/components/**/*.ts");
      expect(pattern).not.toBe("src/workbench/layout/**/*.ts");
    }
  });
});
