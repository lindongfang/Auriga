# Tasks

## 1. 三主题设计令牌、单色图标库与三栏可拖拽壳层实现

- [x] 1.1 WP1 在 `src/styles/` 扩展 `theme.ts`（`obsidian` / `slate` / `daylight` 与 `"dark"` / `"light"` 兼容映射、平台快捷键修饰符辅助）与 `tokens.css`（三套语义令牌、Diff/语法色阶、`--modal-mask` 与三平台安全区），并新建 `shell.css` 及 `sidebar.css` / `timeline.css` / `composer.css` / `inspector.css` / `settings.css` 分模块边界；完成判据：`npm --prefix clients run check:static` 与样式文件零 `backdrop-filter` / 7 模块顺序导入单测通过
- [x] 1.2 WP2 在 `src/components/ui/` 实现 `icon-paths.ts`、`Icon.tsx`（含 `<Icon />` 与 `<DriverIcon />`）及 `index.ts`，内联封装 35+ 常用线性单色 SVG 图标与 `codex` / `agy` / `pi` 驱动图标；完成判据：默认 `aria-hidden="true"`、零外部 CDN、零 `innerHTML` 且 `npm --prefix clients run check:static` 与对应单测通过
- [x] 1.3 WP3 在 `src/workbench/layout/` 实现 `escape-stack.ts`（4 级 LIFO + `ESCAPE_PASS_THROUGH`）、`escape-context.tsx`、`layout-model.ts`、`WorkbenchShell.tsx`（含 Kobalte 弹出层协同放行、`remote_notifier` 门控 `rawInspector` 与窄视口隐藏右栏按钮）、`WorkbenchShellPreview.tsx` 并更新 `shell.ts`、`app.tsx` 与 `tsconfig.json`，补齐单元测试 `workbench-shell-foundation.test.ts` 与 Playwright 双内核 E2E `workbench-shell.spec.ts`；完成判据：`npm run check:spec` 与 `npm run check:web` 退出码为 `0`

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定本地分支 `feat/f01-workbench-shell` 干净的受测集成 `commit SHA`，运行全量 `npm run check:spec` 与 `npm run check:web` 并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将 `specs/desktop-workbench/spec.md` 增量合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-workbench-shell-f01/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `WKBN-019`、`WKBN-020` 合入 `testing/suites/desktop-workbench/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不直接推送 `main`）。
