# Tasks

## 1. 桌面工作台 `session_review` 原生内联代码审查入口实现

- [x] 1.1 `WP1` 新增 `clients/apps/desktop-workbench/src/workbench/modals/session-review-model.ts`（门控矩阵与四类 `ReviewTargetWire` 负载校验）及受控弹窗 `SessionReviewModal.tsx`（`@kobalte/core/dialog` + `EscapeStack` + 受控单选胶囊组），并在 `modals/index.ts` 导出；完成判据：纯模型编译零错误且覆盖全部 4 类目标与 9 类门控状态。
- [x] 1.2 `WP1` 扩展 `InspectorPanel.tsx`（文件页「启动代码审查」入口行）、`command-center-model.ts` / `CommandCenterModal.tsx`（`act:review` 命令条目）、`styles/inspector.css` 与 `styles/sidebar.css`（语义样式类，零硬编码色值与零模糊），并在 `DesktopWorkbenchApp.tsx` 完成状态联动与 `session_review` 指令派发；完成判据：`npm --prefix clients run check:static` 退出码 `0`。
- [x] 1.3 `WP1` 增强 `mock-transport.ts` 中 `case "session_review"` 的归档/忙碌/空白参数互斥校验与合成审查时间线增量（兼容既有 `workbench-store.test.ts`），新增单元测试 `clients/tests/unit/workbench-session-review.test.ts`；完成判据：Vitest 全量单元测试通过。
- [x] 1.4 `WP1` 新增 Playwright `chromium` + `webkit` 双内核（含 `1280×800` 与 `390×600` 双视口）端到端测试 `clients/tests/e2e/workbench-session-review.spec.ts`；完成判据：`npm run check:web` 与 `npm run check:spec` 退出码 `0`。

## 2. 集成验收与交付检视

- [ ] 2.1 `WP2` 锁定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成集成验收（`WKBN-044`）与交付审查；完成判据：`Code Review` 两道门禁均标为 `passed` 且精简验收摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将增量 `specs/desktop-workbench/spec.md` 合并至 `openspec/specs/desktop-workbench/spec.md`；② 回填 `plan.md`/`tasks.md` 并将 `openspec/changes/workbench-session-review-352/` 移至 `openspec/changes/archive/2026-12-08-workbench-session-review-352/`（补齐外部相对链接一层 `../`）；③ 将 `WKBN-044` 正文合入 `testing/suites/desktop-workbench/tests.md`，同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表；④ 运行 `npm run check:spec` 与 `git diff --check` 确保全绿。
