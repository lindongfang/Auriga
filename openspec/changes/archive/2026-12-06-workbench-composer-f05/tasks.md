# Tasks

## 1. 弹性输入坞样式、纯逻辑模型、UI 组件与双内核测试实现

- [x] 1.1 WP1 在 `clients/apps/desktop-workbench/src/styles/composer.css` 落地 `.awc-*` 弹性输入坞三主题语义样式（零硬编码色值、零 `backdrop-filter`），并在 `src/workbench/composer/` 实现 `composer-model.ts`（`HarnessCapabilities` 门控、`PlanChecklist` 摘要、`@` 过滤/选中剥离/手打提取与 Monorepo 同名消歧、`16 MiB` 附件校验、出站载荷构造与动作按钮状态机）与 `prewarm-controller.ts`；完成判据：`npm --prefix clients run check:static` 与对应纯逻辑单测通过
- [x] 1.2 WP2 在 `src/workbench/composer/` 实现 `ComposerStatusStack.tsx`、`CapabilitySelectors.tsx`、`DriverForkPopover.tsx`、`AtMentionPopover.tsx`、`ComposerChipsBar.tsx`、`ComposerActionGroup.tsx`、`ComposerDock.tsx`、`ComposerPreview.tsx` 与 `index.ts`，并在 `src/app.tsx` 挂载 `/?composer-preview=1` 独立预览路由（零触碰 `DesktopWorkbenchApp.tsx` 与其他并行目录）；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run build` 通过，零原生 `<select>` 与零 `innerHTML`
- [x] 1.3 WP3 在 `clients/tests/unit/workbench-composer.test.ts` 与 `clients/tests/e2e/workbench-composer.spec.ts` 补齐 `WKBN-023`、`WKBN-024` 全部单测、源码扫描与 `720px`/`390×600` 双内核 E2E 断言，执行核心不变量 Red Check 并运行 `npm run check:spec` 与 `npm run check:web`（或拆分全量等价命令）全绿通过；完成判据：全部单测、静态门禁及 Chromium/WebKit 双内核全量 E2E 通过，无跳过项

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定本地分支 `issue311_auriga_progress` 干净的受测集成 `commit SHA`，运行全量 `npm run check:spec` 与 `npm run check:web` 并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将 `specs/desktop-workbench/spec.md` 增量合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-workbench-composer-f05/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `WKBN-023`、`WKBN-024` 合入 `testing/suites/desktop-workbench/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不直接推送 `main`）。
