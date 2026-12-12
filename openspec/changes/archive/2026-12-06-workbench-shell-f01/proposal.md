# Proposal: 建立三主题设计令牌、平台中立三栏可拖拽壳层与 LIFO Escape 焦点栈（F-01）

## Why

基于封板桌面工作台原型（`docs/prototypes/auriga_agent.html`），为让后续 `F-03..F-07` 五路桌面前端模块分支能够零合并冲突并行推进，需要作为 **Wave 0 前端重构底座单（Track F 1/7，对应 GitHub Issue #308）**，先建立三套语义化设计令牌、物理分模块 CSS 样式隔离边界、全套受控单色 SVG 图标库、平台中立可拖拽三栏弹性插槽壳层及全局 LIFO `Escape` 焦点栈控制器，并在不破坏性替换既有入口的前提下提供独立双内核验证入口（最终根入口切换统一由 `#316` `I-01` 收口）。

## Success Criteria

- **SC1（三主题设计令牌与旧别名兼容及无模糊性能红线）**：落地 `Obsidian`（默认深空黑）、`Slate`（深海蓝灰）、`Daylight`（高对比浅色）三套三层语义 CSS Tokens（含 Diff 增删对比色阶、语法高亮色阶、`--modal-mask` 与自适应阴影），扩展 `ThemeScheme` 并兼容 `"dark" -> "obsidian"`、`"light" -> "daylight"` 映射；保持 `<html data-platform="tauri-windows | tauri-macos | tauri-linux">` 与 `--safe-*` 契约，且所有模态与抽屉遮罩统一采用实色半透明 `var(--modal-mask)`（严禁 `backdrop-filter: blur()`）。
- **SC2（物理分模块样式隔离与受控单色矢量图标库）**：将 `tokens.css` 聚焦于全局 Reset、五道样式防线与语义变量（保留旧工作台兼容类名），新建 `shell.css` 承载新壳层布局，并预留 `sidebar.css` / `timeline.css` / `composer.css` / `inspector.css` / `settings.css` 五个独立样式边界；在 `src/components/ui/` 内联封装 35+ 线性单色 SVG 图标、`auriga-brand` 品牌图标及 `codex` / `agy` / `pi` 专属单色驱动矢量图标（默认 `aria-hidden="true"`、零外部 CDN、零 `innerHTML`）。
- **SC3（平台中立可拖拽三栏插槽壳层与窄视口零溢出）**：导出插槽式 `WorkbenchShell`（承载顶栏横幅、左栏、主画布、右栏、全局模态层与外围守护标准挂接区），实现无边框拖拽顶栏（仅保留左栏开关、品牌标识、居中 `⌘K`/`Ctrl+K` 搜索触发器与右栏开关 `⌘J`/`Ctrl+J`）；支持左栏 `240..=360px`（默认 `276px`）、右栏 `240..=640px`（默认 `288px`）拖拽调宽与双击复位；`<1140px` 自动收起右栏、`<768px` 左栏转为带实色遮罩浮层抽屉，确保 `1280×800` 与 `390×600` 双视口零溢出。
- **SC4（全局 LIFO `Escape` 焦点栈与外围守护标准挂接）**：抽出统一的 LIFO `Escape` 焦点栈控制器（按 `floating_menu -> modal_substate -> modal -> inline_edit` 逐层剥离，栈空时仅使可编辑输入控件失焦，绝不误杀后台运行回合）；提供 `StartupModeDialog`、活跃回合关窗守卫（`CloseGuard`）、`RemoteNotifier` 受限视图分流与 `RawInspectorDrawer` 的标准挂载插槽。
- **SC5（防冲突文件边界、静态门禁、单元测试与双内核 E2E 零退化）**：严守零 `crates/*`、零 `@auriga/contract-client` 改动，不破坏性改写旧 `DesktopWorkbenchApp.tsx`；全仓静态门禁通过（原生 `<select>` 为 `0`、零 `innerHTML`、遵守 `styles -> components -> workbench` 单向导入）；Vitest 单测覆盖主题映射、宽度钳位/断点与 LIFO `Escape` 焦点栈；Playwright `chromium` + `webkit` 双内核验证新壳层预览视图（`/?shell-preview=1`）全项及既有 `/?smoke=1` 与 `/` 桌面 E2E 保持全绿。

## What Changes

- **三主题令牌与分模块 CSS（`clients/apps/desktop-workbench/src/styles/`）**：
  - 扩展 `theme.ts`（`CanonicalThemeScheme`、`normalizeThemeScheme`、`isDarkThemeScheme`、`applyDesktopThemeAttributes`、`getPlatformShortcutModifier`、`formatShortcutHint`）；
  - 更新 `tokens.css` 落地 `Obsidian` / `Slate` / `Daylight` 三套语义变量与兼容别名；
  - 新增 `shell.css` 与预留独立边界样式文件 `sidebar.css`、`timeline.css`、`composer.css`、`inspector.css`、`settings.css`。
- **受控单色矢量图标库（`clients/apps/desktop-workbench/src/components/ui/`）**：
  - 新增 `icon-paths.ts`、`Icon.tsx`（含 `<Icon />` 与 `<DriverIcon />`）与 `index.ts`，内联 86 个受控 SVG 图标定义，零外部 CDN。
- **LIFO `Escape` 焦点栈、三栏可拖拽壳层与独立预览入口（`clients/apps/desktop-workbench/src/workbench/layout/`、`shell.ts`、`app.tsx`、`tsconfig.json`）**：
  - 新增 `escape-stack.ts`、`escape-context.tsx`、`layout-model.ts`、`WorkbenchShell.tsx`、`WorkbenchShellPreview.tsx` 与 `index.ts`；
  - 在 `shell.ts` 重新导出 `layout-model` 与 `escape-stack` 纯模型能力；在 `app.tsx` 引入全部分模块 CSS 并增加 `/?shell-preview=1` 独立预览路由（保留 `/?smoke=1` 与 `/` 不变）。
- **自动化验证资产（`clients/tests/`）**：
  - 新增单元测试 `clients/tests/unit/workbench-shell-foundation.test.ts` 与 Playwright 双内核端到端用例 `clients/tests/e2e/workbench-shell.spec.ts`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 扩展桌面工作台的三套语义主题（`Obsidian` / `Slate` / `Daylight`）与旧别名映射、分模块样式边界、受控单色矢量图标体系、无边框可拖拽三栏插槽壳层与窄视口抽屉响应式规则，以及全局 LIFO `Escape` 焦点栈与外围守护标准挂接行为。

## Impact

- 受影响前端应用：`clients/apps/desktop-workbench`（严格限定于 `src/styles/`、`src/components/ui/`、`src/workbench/shell.ts`、`src/workbench/layout/`、`src/app.tsx` 与 `tsconfig.json`）。
- 受影响测试资产：`clients/tests/unit/workbench-shell-foundation.test.ts`、`clients/tests/e2e/workbench-shell.spec.ts`。
- 零修改边界：不修改 `crates/*`、不修改 `clients/packages/contract-client/*`、不修改 `DesktopWorkbenchApp.tsx` / `DesktopSmokeApp.tsx` / `RawInspectorDrawer.tsx`，不新增第三方运行时或构建依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#308`（`[F-01]`）规格边界、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及后续前端并行单 `#309`–`#314`、`#316`（`I-01`）的防冲突插槽约定；所有底座文件写范围与边界已对齐。
- **规格与用例编号核查**：已核查 [desktop-workbench 长期规格](../../../../openspec/specs/desktop-workbench/spec.md) 现存 12 条 Requirement 与 [desktop-workbench 长期测试套件](../../../../testing/suites/desktop-workbench/tests.md) 现有 `WKBN-001..WKBN-018` 用例编号，本次新增用例从 `WKBN-019` 起编（`WKBN-019`、`WKBN-020`）。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有五道跨桌面 WebView 样式防线、零 `innerHTML` 与零原生 `<select>` 约束，无需新增术语或 ADR。
