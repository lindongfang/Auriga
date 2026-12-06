# Tasks: 弹窗式设置中心与 ⌘K 全局命令面板（F-07）

## 1. 设置中心、风控熔断横幅与命令中心实现

- [x] 1.1 WP1 实现纯逻辑权限裁剪、安全校验器与命令中心索引模型（`settings-helpers.ts`、`command-center-model.ts`）；完成判据：`clients/tests/unit/workbench-settings-command.test.ts` 全部通过且 `npm --prefix clients run check:static` 零错误。
- [x] 1.2 WP2 实现双栏弹窗式设置中心六标签页、熔断横幅与独占样式表（`SettingsModal.tsx`、`EnvironmentsTab.tsx`、`PairingDrawer.tsx`、`LocalGatewaySection.tsx`、`HarnessesTab.tsx`、`PolicyTab.tsx`、`AppearanceTab.tsx`、`ShortcutsTab.tsx`、`DiagnosticsTab.tsx`、`CircuitBreakerBanner.tsx`、`settings.css`）；完成判据：零原生 `<select>`、零 `innerHTML`、遵守 `styles -> components -> workbench` 单向分层且 `npm --prefix clients run check:static && npm --prefix clients run build` 全绿。
- [x] 1.3 WP3 实现 `CommandCenterModal.tsx`、`SettingsCenterPreview.tsx`（`app.tsx` `?settings-preview=1` 接入）及 Playwright 双内核端到端验收测试（`clients/tests/e2e/workbench-settings-command.spec.ts`）；完成判据：`npm --prefix clients run check`（含 `chromium` + `webkit` 双内核全量新旧 E2E）与 `npm run check:spec` 全绿。

## 2. 集成验收与交付检视

- [ ] 2.1 WP1 WP2 WP3 固定本地分支干净集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视；完成判据：`WKBN-023`–`WKBN-027` 及既有回归全量通过、阻断问题闭环且完整结果摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾：① 同步增量规范至 `openspec/specs/desktop-workbench/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-06-workbench-settings-command-f07/` 并为外部相对链接补齐一层 `../` → ③ 合并 `WKBN-023`–`WKBN-027` 及 `Source definitions` 至 `testing/suites/desktop-workbench/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
