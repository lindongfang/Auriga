# Tasks: 对齐纯粹对接原则精简桌面工作台设置中心与输入坞（FE-01）

## 1. 前端设置中心与输入坞精简工作包

- [x] 1.1 WP1 物理删除 `clients/apps/desktop-workbench/src/workbench/settings/CircuitBreakerBanner.tsx` 并更新 `settings/{index.ts,settings-helpers.ts,HarnessesTab.tsx,SettingsModal.tsx,SettingsCenterPreview.tsx}`（含缺失 `PATH` 预览开关与模拟旧熔断刷新辅助桩）、`ops-helpers.ts`（精简 `formatDoctorReportText` 并保留过渡期 `ALLOWED_HARNESS_DOCTOR_KEYS`）与 `styles/settings.css`（收敛 `.aw-top-banner*`，移除 `.aw-stepper*`），使「Harness」标签页收敛为四要素极简卡片并同步更新 `clients/tests/unit/workbench-settings-command.test.ts` 与 `workbench-ops-inspector.test.ts`（诊断格式化部分）；完成判据：对应 Vitest 单测通过且零残留并发池、熔断横幅与网关合规提醒控件。
- [x] 1.2 WP2 物理删除 `clients/apps/desktop-workbench/src/workbench/composer/prewarm-controller.ts`，移除 `composer/{index.ts,ComposerDock.tsx,ComposerPreview.tsx}`、`ops-helpers.ts` 预热辅助导出与 `DesktopWorkbenchApp.tsx` 中全部 `session_prewarm`、全局并发池及熔断横幅状态与副作用（保留断连重连、只读作用域与状态通知横幅），并同步更新 `clients/tests/unit/workbench-composer.test.ts` 与 `workbench-ops-inspector.test.ts`（移除已删预热辅助旧单测）；完成判据：`npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` 全绿，且全前端源码与 `dist/` 零残留已删模块引用。
- [x] 1.3 WP3 同步更新双内核 E2E 套件 `clients/tests/e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts` 校验四要素极简 Harness 卡片、精简 `host_doctor` 回显与新建/冷切换/聚焦/键入草稿全程 `session_prewarm === 0`，在本地执行全套 8 个双内核 E2E 套件回归并锁定干净的受测集成 `commit SHA`；完成判据：`npm run check:spec && npm run check:web` 100% 通过，且 `git diff --name-only origin/main` 严格位于 Issue #339 独占写范围内。

## 2. 集成验收与交付检视

- [ ] 2.1 WP1 WP2 WP3 锁定本地功能分支 `refactor/fe01-workbench-simplify` 受测集成 `commit SHA`，由不继承开发对话的独立 `tester`（执行 `tests.md` 中 `WKBN-031`、`WKBN-034`、`WKBN-036`、`WKBN-038`、`WKBN-039` 并将原始日志保存至 `testing/runs/workbench-simplify-fe01/`）与独立 `reviewer`（按 `[Lens-Frontend]`、`[Lens-Security]`、`[Lens-Governance]` 执行受控两步收敛检视）并行完成集成交付门禁；完成判据：全部适用用例通过、有效高危问题归零闭环，且 `plan.md` `Verification Results` 与 `Code Review` 更新完毕。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将增量 `specs/desktop-workbench/spec.md`（含 `ADDED`、`MODIFIED` 与 `REMOVED`）同步合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-07-workbench-simplify-fe01/` 并修正变更内相对链接层级 → ③ 将修订后的 `WKBN-031`、`WKBN-034`、`WKBN-036`、`WKBN-038`、`WKBN-039` 合入 `testing/suites/desktop-workbench/tests.md`，同步清理已无引用的废弃用例 `WKBN-015`、`WKBN-016` 及其独占 `Source definitions`，按日期升序追加本次归档 `Source definitions` 并更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿并核对 `git diff <tested-sha>..HEAD` 零产品/测试代码改动。
